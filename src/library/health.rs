use crate::library::track::Track;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthIssueCategory {
    MissingInfo,
    MissingArtwork,
    MissingLyrics,
    DynamicRange,
}

impl HealthIssueCategory {
    pub fn all() -> &'static [HealthIssueCategory] {
        &[
            HealthIssueCategory::MissingInfo,
            HealthIssueCategory::MissingArtwork,
            HealthIssueCategory::MissingLyrics,
            HealthIssueCategory::DynamicRange,
        ]
    }

    pub fn title(&self) -> &'static str {
        match self {
            Self::MissingInfo => "Missing Info",
            Self::MissingArtwork => "Missing Artwork",
            Self::MissingLyrics => "Missing Lyrics",
            Self::DynamicRange => "Dynamic Range",
        }
    }

    pub fn subtitle(&self) -> &'static str {
        match self {
            Self::MissingInfo => "unclean title, missing artist, album or track #",
            Self::MissingArtwork => "albums or songs without cover art",
            Self::MissingLyrics => "songs without synced .lrc lyrics",
            Self::DynamicRange => "tracks without measured TT DR dynamic range score",
        }
    }

    pub fn icon(&self) -> &'static str {
        match self {
            Self::MissingInfo => "🏷",
            Self::MissingArtwork => "🖼",
            Self::MissingLyrics => "💬",
            Self::DynamicRange => "📊",
        }
    }

    pub fn icon_name(&self) -> &'static str {
        match self {
            Self::MissingInfo => "dialog-information-symbolic",
            Self::MissingArtwork => "image-x-generic-symbolic",
            Self::MissingLyrics => "format-justify-left-symbolic",
            Self::DynamicRange => "utilities-system-monitor-symbolic",
        }
    }
}

#[derive(Debug, Clone)]
pub struct HealthIssue {
    pub id: String,
    pub category: HealthIssueCategory,
    pub primary_track: Track,
    pub issue_description: String,
    pub current_summary: String,
    pub proposed_summary: String,
}

pub struct LibraryHealthManager;

impl LibraryHealthManager {
    pub fn analyze(tracks: &[Track]) -> Vec<HealthIssue> {
        let mut issues = Vec::new();

        // 1. Missing Info
        for track in tracks {
            let mut reasons = Vec::new();
            if track.title.trim().is_empty() || track.title.to_lowercase() == "unknown" {
                reasons.push("empty or unknown title");
            }
            if track.artist.trim().is_empty() || track.artist.to_lowercase() == "unknown artist" {
                reasons.push("missing artist");
            }
            if track.album.trim().is_empty() || track.album.to_lowercase() == "unknown album" {
                reasons.push("missing album");
            }
            if track.track_number.is_none() {
                reasons.push("missing track number");
            }

            if !reasons.is_empty() {
                let desc = reasons.join(", ");
                let current = format!("{} — {}", track.display_artist(), track.display_title());
                let proposed = format!("Set track metadata for {}", track.path.file_name().and_then(|f| f.to_str()).unwrap_or(""));
                issues.push(HealthIssue {
                    id: format!("info:{}", track.id),
                    category: HealthIssueCategory::MissingInfo,
                    primary_track: track.clone(),
                    issue_description: desc,
                    current_summary: current,
                    proposed_summary: proposed,
                });
            }
        }

        // 2. Missing Artwork
        for track in tracks {
            if !track.has_cover_art {
                issues.push(HealthIssue {
                    id: format!("art:{}", track.id),
                    category: HealthIssueCategory::MissingArtwork,
                    primary_track: track.clone(),
                    issue_description: "Missing album cover art".into(),
                    current_summary: format!("{} — {}", track.display_album(), track.display_artist()),
                    proposed_summary: "Fetch cover art from online catalog".into(),
                });
            }
        }

        // 3. Missing Lyrics (pre-index local lyrics cache & batch directory reads for CIFS/NFS shares)
        let cache_base = dirs::cache_dir().unwrap_or_else(|| PathBuf::from("/tmp"));
        let lyrics_dir = cache_base.join("omaflac").join("lyrics");
        let cached_lrc_names: HashSet<String> = fs::read_dir(&lyrics_dir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        let mut dir_lrc_cache: HashMap<PathBuf, HashSet<OsString>> = HashMap::new();

        for track in tracks {
            if !Self::has_lyrics_cached(track, &cached_lrc_names, &mut dir_lrc_cache) {
                issues.push(HealthIssue {
                    id: format!("lyrics:{}", track.id),
                    category: HealthIssueCategory::MissingLyrics,
                    primary_track: track.clone(),
                    issue_description: "No local or cached .lrc lyrics found".into(),
                    current_summary: format!("{} — {}", track.display_artist(), track.display_title()),
                    proposed_summary: "Search LRCLIB for synchronized lyrics".into(),
                });
            }
        }

        // 4. Dynamic Range
        for track in tracks {
            if track.dynamic_range.filter(|&dr| dr > 0).is_none() {
                issues.push(HealthIssue {
                    id: format!("dr:{}", track.id),
                    category: HealthIssueCategory::DynamicRange,
                    primary_track: track.clone(),
                    issue_description: "Missing Dynamic Range score".into(),
                    current_summary: format!("{} — {}", track.display_artist(), track.display_title()),
                    proposed_summary: "Measure TT DR dynamic range score".into(),
                });
            }
        }

        issues
    }

    fn has_lyrics_cached(
        track: &Track,
        cached_lrc_names: &HashSet<String>,
        dir_lrc_cache: &mut HashMap<PathBuf, HashSet<OsString>>,
    ) -> bool {
        let safe_artist: String = track
            .artist
            .chars()
            .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-')
            .collect();
        let safe_title: String = track
            .title
            .chars()
            .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-')
            .collect();
        let filename = format!("{}_{}.lrc", safe_artist.trim(), safe_title.trim());
        if cached_lrc_names.contains(&filename) {
            return true;
        }

        let sidecar = track.path.with_extension("lrc");
        let (Some(parent), Some(sidecar_name)) = (sidecar.parent(), sidecar.file_name()) else {
            return false;
        };

        let entries = dir_lrc_cache
            .entry(parent.to_path_buf())
            .or_insert_with(|| {
                fs::read_dir(parent)
                    .ok()
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|e| e.file_name())
                    .collect()
            });
        entries.contains(sidecar_name)
    }
}
