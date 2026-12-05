use crate::lyrics::lrc::SyncedLyrics;
use lofty::file::TaggedFileExt;
use lofty::probe::Probe;
use lofty::tag::ItemKey;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

pub const LRCLIB_GET_URL: &str = "https://lrclib.net/api/get";
pub const LRCLIB_SEARCH_URL: &str = "https://lrclib.net/api/search";
pub const NETEASE_SEARCH_URL: &str = "https://music.163.com/api/search/get";
pub const NETEASE_LYRIC_URL: &str = "https://music.163.com/api/song/lyric";

const USER_AGENT: &str = "OmaFLAC/0.2.0 (https://github.com/jonecat/omaflac)";
const NEGATIVE_MARKER_INSTRUMENTAL: &str = "[omaflac:instrumental]";
const NEGATIVE_MARKER_NOT_FOUND: &str = "[omaflac:not_found]";
const NEGATIVE_CACHE_TTL: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchResult {
    Found(String),
    Instrumental,
    NotFound,
    /// Network timeout or upstream 5xx/429 error — never negatively cached to disk.
    TransientError,
}

pub struct LyricsClient;

impl LyricsClient {
    pub fn cache_dir() -> PathBuf {
        let mut dir = dirs::cache_dir().unwrap_or_else(|| PathBuf::from("."));
        dir.push("omaflac");
        dir.push("lyrics");
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    /// Generate safe filename for disk caching based on artist and title
    pub fn cache_path(artist: &str, title: &str) -> PathBuf {
        let clean_artist: String = artist
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == ' ' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let clean_title: String = title
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == ' ' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();

        let base = format!("{}_{}", clean_artist.trim(), clean_title.trim());
        let filename = if base.trim().is_empty() || base == "_" {
            "unknown.lrc".to_string()
        } else {
            format!("{}.lrc", base)
        };
        Self::cache_dir().join(filename)
    }

    /// Check if a local .lrc sidecar file exists next to the audio file
    pub fn check_local_file(track_path: &Path) -> Option<FetchResult> {
        let lrc_path = track_path.with_extension("lrc");
        if lrc_path.exists() && lrc_path.is_file() {
            if let Ok(content) = std::fs::read_to_string(&lrc_path) {
                if !content.trim().is_empty() {
                    return Some(FetchResult::Found(content));
                }
            }
        }
        None
    }

    /// Check if the audio file embeds synchronized LRC lyrics in its metadata tags
    pub fn check_embedded_lyrics(track_path: &Path) -> Option<FetchResult> {
        let tagged = Probe::open(track_path).ok()?.read().ok()?;
        for tag in tagged.tags() {
            if let Some(raw) = tag.get_string(&ItemKey::Lyrics) {
                let cleaned = Self::clean_synced_lrc(raw);
                if SyncedLyrics::from_lrc(&cleaned).is_some() {
                    return Some(FetchResult::Found(cleaned));
                }
            }
        }
        None
    }

    /// Check local disk cache (~/.cache/omaflac/lyrics/)
    pub fn read_cache(artist: &str, title: &str) -> Option<FetchResult> {
        let path = Self::cache_path(artist, title);
        if !path.exists() {
            return None;
        }

        let content = std::fs::read_to_string(&path).ok()?;
        let trimmed = content.trim();

        if trimmed == NEGATIVE_MARKER_INSTRUMENTAL {
            Some(FetchResult::Instrumental)
        } else if trimmed == NEGATIVE_MARKER_NOT_FOUND {
            // Expire negative cache markers after 24 hours so newly added community lyrics
            // or past provider hiccups self-heal automatically.
            if let Ok(meta) = std::fs::metadata(&path) {
                if let Ok(modified) = meta.modified() {
                    if let Ok(age) = SystemTime::now().duration_since(modified) {
                        if age > NEGATIVE_CACHE_TTL {
                            return None;
                        }
                    }
                }
            }
            Some(FetchResult::NotFound)
        } else if !trimmed.is_empty() {
            Some(FetchResult::Found(content))
        } else {
            None
        }
    }

    /// Write result to local disk cache (never writes transient network/server errors)
    pub fn write_cache(artist: &str, title: &str, result: &FetchResult) {
        let path = Self::cache_path(artist, title);
        match result {
            FetchResult::Found(content) => {
                let _ = std::fs::write(&path, content);
            }
            FetchResult::Instrumental => {
                let _ = std::fs::write(&path, NEGATIVE_MARKER_INSTRUMENTAL);
            }
            FetchResult::NotFound => {
                let _ = std::fs::write(&path, NEGATIVE_MARKER_NOT_FOUND);
            }
            FetchResult::TransientError => {}
        }
    }

    /// Fetch synchronized lyrics from LRCLIB with automatic failover to NetEase synced LRC API
    pub fn fetch_remote(
        artist: &str,
        title: &str,
        album: &str,
        duration_secs: u64,
    ) -> FetchResult {
        if artist.trim().is_empty() && title.trim().is_empty() {
            return FetchResult::NotFound;
        }

        let (lrc_res, lrc_transient) = Self::fetch_lrclib(artist, title, album, duration_secs);
        if let Some(found) = lrc_res {
            return found;
        }

        let (ne_res, ne_transient) = Self::fetch_netease(artist, title, album, duration_secs);
        if let Some(found) = ne_res {
            return found;
        }

        if lrc_transient || ne_transient {
            FetchResult::TransientError
        } else {
            FetchResult::NotFound
        }
    }

    fn run_curl_with_status(cmd: &mut Command) -> Option<(u16, String)> {
        cmd.args(["-w", "\n%{http_code}"]);
        cmd.stdin(Stdio::null());
        cmd.stderr(Stdio::null());

        let output = cmd.output().ok()?;
        let text = String::from_utf8(output.stdout).ok()?;
        let (body, code_str) = text.rsplit_once('\n')?;
        let status = code_str.trim().parse::<u16>().unwrap_or(0);
        if status == 0 && !output.status.success() {
            return None;
        }
        Some((status, body.to_string()))
    }

    fn is_transient_http(status: u16) -> bool {
        status == 0 || status == 408 || status == 429 || (500..=599).contains(&status)
    }

    fn fetch_lrclib(
        artist: &str,
        title: &str,
        album: &str,
        duration_secs: u64,
    ) -> (Option<FetchResult>, bool) {
        let mut cmd = Command::new("curl");
        cmd.args([
            "-sSL",
            "--max-time",
            "3",
            "-A",
            USER_AGENT,
            "-G",
            LRCLIB_GET_URL,
            "--data-urlencode",
            &format!("artist_name={}", artist),
            "--data-urlencode",
            &format!("track_name={}", title),
        ]);

        if !album.trim().is_empty() {
            cmd.args(["--data-urlencode", &format!("album_name={}", album)]);
        }
        if duration_secs > 0 {
            cmd.args(["--data-urlencode", &format!("duration={}", duration_secs)]);
        }

        match Self::run_curl_with_status(&mut cmd) {
            Some((status, body)) if (200..=299).contains(&status) => {
                if let Some(res) = Self::parse_lrclib_single(&body) {
                    return (Some(res), false);
                }
            }
            Some((status, _)) if Self::is_transient_http(status) => {
                // Fast failover when LRCLIB is down (e.g. Cloudflare 502/503)
                return (None, true);
            }
            None => {
                return (None, true);
            }
            _ => {}
        }

        let mut search_cmd = Command::new("curl");
        search_cmd.args([
            "-sSL",
            "--max-time",
            "3",
            "-A",
            USER_AGENT,
            "-G",
            LRCLIB_SEARCH_URL,
            "--data-urlencode",
            &format!("artist_name={}", artist),
            "--data-urlencode",
            &format!("track_name={}", title),
        ]);

        match Self::run_curl_with_status(&mut search_cmd) {
            Some((status, body)) if (200..=299).contains(&status) => {
                if let Some(res) = Self::parse_lrclib_search_list(&body) {
                    return (Some(res), false);
                }
                (None, false)
            }
            Some((status, _)) if Self::is_transient_http(status) => (None, true),
            None => (None, true),
            _ => (None, false),
        }
    }

    fn fetch_netease(
        artist: &str,
        title: &str,
        album: &str,
        duration_secs: u64,
    ) -> (Option<FetchResult>, bool) {
        let query = if artist.trim().is_empty() {
            title.trim().to_string()
        } else {
            format!("{} {}", artist.trim(), title.trim())
        };

        let mut search_cmd = Command::new("curl");
        search_cmd.args([
            "-sSL",
            "--max-time",
            "4",
            "-A",
            USER_AGENT,
            "-X",
            "POST",
            NETEASE_SEARCH_URL,
            "--data-urlencode",
            &format!("s={}", query),
            "-d",
            "type=1&limit=8&offset=0",
        ]);

        let (status, search_body) = match Self::run_curl_with_status(&mut search_cmd) {
            Some(pair) => pair,
            None => return (None, true),
        };
        if Self::is_transient_http(status) {
            return (None, true);
        }
        if !(200..=299).contains(&status) {
            return (None, false);
        }

        let candidates =
            Self::select_netease_candidates(&search_body, artist, title, album, duration_secs);
        if candidates.is_empty() {
            return (None, false);
        }

        let mut had_transient = false;
        for (song_id, score) in candidates.into_iter().take(2) {
            let mut lrc_cmd = Command::new("curl");
            lrc_cmd.args([
                "-sSL",
                "--max-time",
                "4",
                "-A",
                USER_AGENT,
                &format!("{}?id={}&lv=1", NETEASE_LYRIC_URL, song_id),
            ]);

            match Self::run_curl_with_status(&mut lrc_cmd) {
                Some((st, body)) if (200..=299).contains(&st) => {
                    if let Some(res) = Self::parse_netease_lyric(&body, score >= 90) {
                        return (Some(res), false);
                    }
                }
                Some((st, _)) if Self::is_transient_http(st) => {
                    had_transient = true;
                }
                None => {
                    had_transient = true;
                }
                _ => {}
            }
        }

        (None, had_transient)
    }

    fn normalize_key(s: &str, strip_qualifiers: bool) -> String {
        let mut base = s.trim();
        if strip_qualifiers {
            for sep in [" (", " [", " - "] {
                if let Some((prefix, _)) = base.split_once(sep) {
                    if !prefix.trim().is_empty() {
                        base = prefix;
                    }
                }
            }
        }
        let mut out = String::with_capacity(base.len());
        let mut prev_space = true;
        for c in base.chars() {
            if c.is_alphanumeric() {
                for lc in c.to_lowercase() {
                    out.push(lc);
                }
                prev_space = false;
            } else if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        }
        out.trim().to_string()
    }

    fn keys_match(a: &str, b: &str) -> bool {
        if a.is_empty() || b.is_empty() {
            return false;
        }
        if a == b {
            return true;
        }
        let min_len = a.len().min(b.len());
        min_len >= 3 && (a.contains(b) || b.contains(a))
    }

    /// Select and score matching NetEase song IDs `(song_id, score)` sorted best-first
    pub fn select_netease_candidates(
        json_str: &str,
        artist: &str,
        title: &str,
        album: &str,
        duration_secs: u64,
    ) -> Vec<(u64, i32)> {
        let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str) else {
            return Vec::new();
        };
        let Some(songs) = val
            .get("result")
            .and_then(|r| r.get("songs"))
            .and_then(|s| s.as_array())
        else {
            return Vec::new();
        };

        let target_title_full = Self::normalize_key(title, false);
        let target_title_base = Self::normalize_key(title, true);
        let target_artist = Self::normalize_key(artist, true);
        let target_album = Self::normalize_key(album, true);

        let mut scored = Vec::new();
        for song in songs {
            let Some(song_id) = song.get("id").and_then(|v| v.as_u64()) else {
                continue;
            };
            if song_id == 0 {
                continue;
            }
            let cand_name = song.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let cand_title_full = Self::normalize_key(cand_name, false);
            let cand_title_base = Self::normalize_key(cand_name, true);

            let title_exact = !target_title_base.is_empty()
                && (cand_title_base == target_title_base || cand_title_full == target_title_full);
            let title_fuzzy = Self::keys_match(&cand_title_base, &target_title_base)
                || Self::keys_match(&cand_title_full, &target_title_full);
            if !title_exact && !title_fuzzy {
                continue;
            }

            let mut artist_exact = target_artist.is_empty();
            let mut artist_fuzzy = target_artist.is_empty();
            if let Some(artists_arr) = song.get("artists").and_then(|a| a.as_array()) {
                for art_obj in artists_arr {
                    if let Some(aname) = art_obj.get("name").and_then(|n| n.as_str()) {
                        let norm_a = Self::normalize_key(aname, true);
                        if norm_a == target_artist {
                            artist_exact = true;
                            artist_fuzzy = true;
                            break;
                        } else if Self::keys_match(&norm_a, &target_artist) {
                            artist_fuzzy = true;
                        }
                    }
                }
            }
            if !artist_fuzzy {
                continue;
            }

            let mut score: i32 = 0;
            score += if title_exact { 50 } else { 25 };
            score += if artist_exact { 40 } else { 20 };

            if duration_secs > 0 {
                if let Some(dur_ms) = song.get("duration").and_then(|d| d.as_u64()) {
                    let cand_secs = dur_ms / 1000;
                    let diff = cand_secs.abs_diff(duration_secs);
                    if diff <= 3 {
                        score += 35;
                    } else if diff <= 10 {
                        score += 20;
                    } else if diff <= 25 {
                        score += 5;
                    } else if diff > 45 {
                        score -= 30;
                    }
                }
            }

            if !target_album.is_empty() {
                if let Some(alb_name) = song
                    .get("album")
                    .and_then(|a| a.get("name"))
                    .and_then(|n| n.as_str())
                {
                    let cand_alb = Self::normalize_key(alb_name, true);
                    if Self::keys_match(&cand_alb, &target_album) {
                        score += 15;
                    }
                }
            }

            scored.push((song_id, score));
        }

        scored.sort_by(|a, b| b.1.cmp(&a.1));
        scored
    }

    /// Strip provider credit lines (e.g. `作词 :`, `作曲 :`, `编曲 :`, `制作人 :`) and normalize whitespace
    pub fn clean_synced_lrc(raw: &str) -> String {
        const CREDIT_PREFIXES: &[&str] = &[
            "作词",
            "作曲",
            "编曲",
            "制作人",
            "制作 :",
            "制作:",
            "词 :",
            "词:",
            "曲 :",
            "曲:",
            "混音",
            "母带",
            "录音",
            "监制",
            "出品",
            "发行",
            "OP :",
            "OP:",
            "SP :",
            "SP:",
        ];

        let mut cleaned_lines = Vec::new();
        for raw_line in raw.lines() {
            let normalized = raw_line.replace('\u{a0}', " ").replace('\u{3000}', " ");
            let trimmed = normalized.trim();
            if trimmed.is_empty() {
                continue;
            }

            // Inspect text portion after leading [mm:ss...] tags
            let mut rest = trimmed;
            while rest.starts_with('[') {
                if let Some(close) = rest.find(']') {
                    rest = rest[close + 1..].trim_start();
                } else {
                    break;
                }
            }

            if CREDIT_PREFIXES.iter().any(|p| rest.starts_with(p)) {
                continue;
            }

            cleaned_lines.push(trimmed.to_string());
        }
        cleaned_lines.join("\n")
    }

    pub fn parse_netease_lyric(json_str: &str, allow_instrumental: bool) -> Option<FetchResult> {
        let val: serde_json::Value = serde_json::from_str(json_str).ok()?;

        if allow_instrumental
            && val
                .get("nolyric")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
        {
            return Some(FetchResult::Instrumental);
        }

        let raw_lrc = val
            .get("lrc")
            .and_then(|l| l.get("lyric"))
            .and_then(|v| v.as_str())?;
        let cleaned = Self::clean_synced_lrc(raw_lrc);
        if cleaned.is_empty() {
            return None;
        }

        let parsed = SyncedLyrics::from_lrc(&cleaned)?;
        if parsed.lines.len() >= 2 {
            Some(FetchResult::Found(cleaned))
        } else {
            None
        }
    }

    fn parse_lrclib_single(json_str: &str) -> Option<FetchResult> {
        let val: serde_json::Value = serde_json::from_str(json_str).ok()?;

        if let Some(status) = val.get("statusCode").and_then(|s| s.as_u64()) {
            if status == 404 {
                return None;
            }
        }

        if val
            .get("instrumental")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            return Some(FetchResult::Instrumental);
        }

        if let Some(synced) = val.get("syncedLyrics").and_then(|v| v.as_str()) {
            let cleaned = Self::clean_synced_lrc(synced);
            if SyncedLyrics::from_lrc(&cleaned).is_some() {
                return Some(FetchResult::Found(cleaned));
            }
        }

        None
    }

    fn parse_lrclib_search_list(json_str: &str) -> Option<FetchResult> {
        let val: serde_json::Value = serde_json::from_str(json_str).ok()?;
        let list = val.as_array()?;

        for item in list {
            if item
                .get("instrumental")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                return Some(FetchResult::Instrumental);
            }
            if let Some(synced) = item.get("syncedLyrics").and_then(|v| v.as_str()) {
                let cleaned = Self::clean_synced_lrc(synced);
                if SyncedLyrics::from_lrc(&cleaned).is_some() {
                    return Some(FetchResult::Found(cleaned));
                }
            }
        }

        None
    }
}
