pub mod health;
pub mod playlist;
pub mod scanner;
pub mod tagger;
pub mod track;

use scanner::Scanner;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use track::Track;

static LIB_SAVE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Library {
    pub tracks: Vec<Track>,
    #[serde(skip)]
    pub scanned_at: Option<std::time::SystemTime>,
}

impl Library {
    pub fn library_path() -> PathBuf {
        let mut path = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        path.push("omaflac");
        std::fs::create_dir_all(&path).ok();
        path.push("library.json");
        path
    }

    pub fn strip_leading_the(name: &str) -> &str {
        let trimmed = name.trim();
        if trimmed.len() > 4 && trimmed.as_bytes()[..4].eq_ignore_ascii_case(b"the ") {
            trimmed[4..].trim_start()
        } else {
            trimmed
        }
    }

    pub fn compare_artist_names(a: &str, b: &str) -> std::cmp::Ordering {
        let key_a = Self::strip_leading_the(a);
        let key_b = Self::strip_leading_the(b);
        key_a
            .to_lowercase()
            .cmp(&key_b.to_lowercase())
            .then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
            .then_with(|| a.cmp(b))
    }

    pub fn sync_dr_scores(&mut self) -> bool {
        let dr_mgr = crate::audio::dynamic_range::DynamicRangeManager::shared();
        let scores = dr_mgr.all_scores();
        if scores.is_empty() {
            return false;
        }
        let mut changed = false;
        for t in &mut self.tracks {
            if t.dynamic_range.filter(|&d| d > 0).is_none() {
                if let Some(&s) = scores.get(&t.id) {
                    if s > 0 {
                        t.dynamic_range = Some(s);
                        changed = true;
                    }
                } else {
                    let hash =
                        crate::audio::dynamic_range::DynamicRangeManager::path_hash(&t.path);
                    if let Some(&s) = scores.get(&hash) {
                        if s > 0 {
                            t.dynamic_range = Some(s);
                            changed = true;
                        }
                    }
                }
            }
        }
        changed
    }

    pub fn load() -> Self {
        let path = Self::library_path();
        if let Ok(file) = std::fs::File::open(&path) {
            let reader = std::io::BufReader::with_capacity(64 * 1024, file);
            if let Ok(mut lib) = serde_json::from_reader::<_, Self>(reader) {
                lib.sync_dr_scores();
                lib.sort_tracks();
                return lib;
            }
        }
        Self::default()
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let _guard = LIB_SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let path = Self::library_path();
        let tmp_path = path.with_extension("json.tmp");
        let file = std::fs::File::create(&tmp_path)?;
        let mut writer = BufWriter::with_capacity(64 * 1024, file);
        serde_json::to_writer_pretty(&mut writer, self)?;
        writer.flush()?;
        std::fs::rename(&tmp_path, &path)?;
        Ok(())
    }

    pub fn save_async(&self) {
        let clone = self.clone();
        std::thread::Builder::new()
            .name("omaflac-lib-save".into())
            .spawn(move || {
                let _ = clone.save();
            })
            .ok();
    }

    pub fn sort_tracks(&mut self) {
        self.tracks.sort_by(|a, b| {
            Self::compare_artist_names(a.display_artist(), b.display_artist())
                .then_with(|| a.album.to_lowercase().cmp(&b.album.to_lowercase()))
                .then_with(|| a.album.cmp(&b.album))
                .then_with(|| a.disc_number.cmp(&b.disc_number))
                .then_with(|| a.track_number.cmp(&b.track_number))
                .then_with(|| a.title.cmp(&b.title))
        });
    }

    /// Merges a batch of new or updated tracks into the library without wiping existing tracks.
    /// Returns `(added_count, updated_count)`.
    pub fn upsert_tracks(&mut self, batch: Vec<Track>) -> (usize, usize) {
        if batch.is_empty() {
            return (0, 0);
        }
        let mut path_to_idx: HashMap<PathBuf, usize> = self
            .tracks
            .iter()
            .enumerate()
            .map(|(i, t)| (t.path.clone(), i))
            .collect();
        let mut added = 0usize;
        let mut updated = 0usize;
        for mut track in batch {
            if let Some(&idx) = path_to_idx.get(&track.path) {
                if track.dynamic_range.is_none() {
                    track.dynamic_range = self.tracks[idx].dynamic_range;
                }
                if self.tracks[idx] != track {
                    self.tracks[idx] = track;
                    updated += 1;
                }
            } else {
                let idx = self.tracks.len();
                path_to_idx.insert(track.path.clone(), idx);
                self.tracks.push(track);
                added += 1;
            }
        }
        if added > 0 || updated > 0 {
            self.sort_tracks();
        }
        (added, updated)
    }

    /// Removes tracks matching any of `removed_paths`. Returns the number of tracks removed.
    pub fn remove_tracks_by_path(&mut self, removed_paths: &[PathBuf]) -> usize {
        if removed_paths.is_empty() {
            return 0;
        }
        let set: std::collections::HashSet<&PathBuf> = removed_paths.iter().collect();
        let before = self.tracks.len();
        self.tracks.retain(|t| !set.contains(&t.path));
        before.saturating_sub(self.tracks.len())
    }

    /// Updates `file_size` and `modified_secs` in-place on existing tracks.
    pub fn backfill_stats(&mut self, stats: &[(PathBuf, Option<u64>, Option<u64>)]) -> bool {
        if stats.is_empty() {
            return false;
        }
        let map: std::collections::HashMap<&PathBuf, (Option<u64>, Option<u64>)> = stats
            .iter()
            .map(|(p, sz, mt)| (p, (*sz, *mt)))
            .collect();
        let mut changed = false;
        for track in &mut self.tracks {
            if let Some(&(sz, mt)) = map.get(&track.path) {
                if track.file_size != sz || track.modified_secs != mt {
                    track.file_size = sz;
                    track.modified_secs = mt;
                    changed = true;
                }
            }
        }
        changed
    }

    pub fn scan(&mut self, directories: &[PathBuf]) {
        self.tracks = Scanner::scan_directories(directories);
        self.scanned_at = Some(std::time::SystemTime::now());
        self.save().ok();
    }

    pub fn get_track(&self, id: &str) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }

    pub fn get_track_by_path(&self, path: &Path) -> Option<&Track> {
        self.tracks.iter().find(|t| t.path == path)
    }

    pub fn artists(&self) -> Vec<String> {
        let mut set = BTreeSet::new();
        for track in &self.tracks {
            set.insert(track.display_artist().to_string());
        }
        let mut list: Vec<String> = set.into_iter().collect();
        list.sort_by(|a, b| Self::compare_artist_names(a, b));
        list
    }

    pub fn albums_by_artist(&self, artist: &str) -> Vec<String> {
        let mut set = BTreeSet::new();
        for track in &self.tracks {
            if track.display_artist().eq_ignore_ascii_case(artist) {
                set.insert(track.display_album().to_string());
            }
        }
        set.into_iter().collect()
    }

    pub fn tracks_by_artist(&self, artist: &str) -> Vec<&Track> {
        self.tracks
            .iter()
            .filter(|t| t.display_artist().eq_ignore_ascii_case(artist))
            .collect()
    }

    pub fn tracks_by_artist_and_album(&self, artist: &str, album: &str) -> Vec<&Track> {
        self.tracks
            .iter()
            .filter(|t| {
                t.display_artist().eq_ignore_ascii_case(artist)
                    && t.display_album().eq_ignore_ascii_case(album)
            })
            .collect()
    }

    fn resolve_album_artist_in_bucket(track: &Track, album_bucket: &[&Track]) -> String {
        // 1. Direct explicit album_artist on this track
        if let Some(ref aa) = track.album_artist {
            let trimmed = aa.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }

        // 2. Check sibling tracks sharing the same parent directory (or matching artist)
        // that have an explicit album_artist for this album
        for &sibling in album_bucket {
            let same_dir = match (track.path.parent(), sibling.path.parent()) {
                (Some(p1), Some(p2)) => p1 == p2,
                _ => false,
            };
            let same_artist = sibling
                .display_artist()
                .eq_ignore_ascii_case(track.display_artist());
            if same_dir || same_artist {
                if let Some(ref aa) = sibling.album_artist {
                    let trimmed = aa.trim();
                    if !trimmed.is_empty() {
                        return trimmed.to_string();
                    }
                }
            }
        }

        // 3. Majority artist heuristic on tracks of the same album
        if !album_bucket.is_empty() {
            let by_dir: Vec<&Track> = album_bucket
                .iter()
                .copied()
                .filter(|t| match (track.path.parent(), t.path.parent()) {
                    (Some(p1), Some(p2)) => p1 == p2 || p1.parent() == p2.parent(),
                    _ => false,
                })
                .collect();
            let scope: &[&Track] = if !by_dir.is_empty() {
                &by_dir
            } else {
                album_bucket
            };

            let mut counts: HashMap<&str, usize> = HashMap::with_capacity(scope.len());
            for t in scope {
                *counts.entry(t.display_artist()).or_insert(0) += 1;
            }
            if let Some((&majority_artist, &count)) = counts.iter().max_by_key(|(_, &c)| c) {
                if count * 2 >= scope.len() {
                    return majority_artist.to_string();
                }
            }
            // If multiple diverse artists and at least 3 tracks, treat as "Various Artists"
            if counts.len() >= 3 {
                return "Various Artists".to_string();
            }
        }

        // 4. Fallback to track's own display_artist
        track.display_artist().to_string()
    }

    /// Determines the album artist for a track using explicit tags and smart heuristics.
    pub fn track_album_artist(&self, track: &Track) -> String {
        if let Some(ref aa) = track.album_artist {
            let trimmed = aa.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        let target_album = track.display_album();
        let bucket: Vec<&Track> = self
            .tracks
            .iter()
            .filter(|t| t.display_album().eq_ignore_ascii_case(target_album))
            .collect();
        Self::resolve_album_artist_in_bucket(track, &bucket)
    }

    pub fn all_albums(&self) -> Vec<AlbumSummary> {
        let mut album_buckets: HashMap<String, Vec<&Track>> = HashMap::new();
        for track in &self.tracks {
            album_buckets
                .entry(track.display_album().to_lowercase())
                .or_default()
                .push(track);
        }

        let mut albums: Vec<AlbumSummary> = Vec::new();
        let mut key_index: HashMap<(String, String), usize> = HashMap::new();

        for track in &self.tracks {
            let album_name = track.display_album();
            let album_key = album_name.to_lowercase();
            let bucket = album_buckets
                .get(&album_key)
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            let album_artist = Self::resolve_album_artist_in_bucket(track, bucket);
            let key = (album_artist.to_lowercase(), album_key);

            if let Some(&idx) = key_index.get(&key) {
                let existing = &mut albums[idx];
                existing.track_count += 1;
                existing.total_duration_secs += track.duration_secs;
                if existing.year.is_none() && track.year.is_some() {
                    existing.year = track.year;
                }
                if track.has_cover_art {
                    existing.has_cover_art = true;
                }
            } else {
                let idx = albums.len();
                key_index.insert(key, idx);
                albums.push(AlbumSummary {
                    artist: album_artist,
                    album: album_name.to_string(),
                    track_count: 1,
                    total_duration_secs: track.duration_secs,
                    year: track.year,
                    has_cover_art: track.has_cover_art,
                });
            }
        }

        albums.sort_by(|a, b| {
            Self::compare_artist_names(&a.artist, &b.artist)
                .then_with(|| a.album.to_lowercase().cmp(&b.album.to_lowercase()))
                .then_with(|| a.album.cmp(&b.album))
        });

        albums
    }

    /// Single-pass O(N) album grouping that returns sorted `(AlbumSummary, sorted Vec<Track>)` pairs.
    pub fn albums_with_tracks(&self) -> Vec<(AlbumSummary, Vec<Track>)> {
        let mut album_buckets: HashMap<String, Vec<&Track>> = HashMap::new();
        for track in &self.tracks {
            album_buckets
                .entry(track.display_album().to_lowercase())
                .or_default()
                .push(track);
        }

        let mut albums: Vec<(AlbumSummary, Vec<Track>)> = Vec::new();
        let mut key_index: HashMap<(String, String), usize> = HashMap::new();

        for track in &self.tracks {
            let album_name = track.display_album();
            let album_key = album_name.to_lowercase();
            let bucket = album_buckets
                .get(&album_key)
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            let album_artist = Self::resolve_album_artist_in_bucket(track, bucket);
            let key = (album_artist.to_lowercase(), album_key);

            if let Some(&idx) = key_index.get(&key) {
                let (existing, tracks_vec) = &mut albums[idx];
                existing.track_count += 1;
                existing.total_duration_secs += track.duration_secs;
                if existing.year.is_none() && track.year.is_some() {
                    existing.year = track.year;
                }
                if track.has_cover_art {
                    existing.has_cover_art = true;
                }
                tracks_vec.push(track.clone());
            } else {
                let idx = albums.len();
                key_index.insert(key, idx);
                albums.push((
                    AlbumSummary {
                        artist: album_artist,
                        album: album_name.to_string(),
                        track_count: 1,
                        total_duration_secs: track.duration_secs,
                        year: track.year,
                        has_cover_art: track.has_cover_art,
                    },
                    vec![track.clone()],
                ));
            }
        }

        for (_, tracks_vec) in &mut albums {
            tracks_vec.sort_by(|a, b| {
                a.disc_number
                    .unwrap_or(1)
                    .cmp(&b.disc_number.unwrap_or(1))
                    .then_with(|| {
                        a.track_number
                            .unwrap_or(u32::MAX)
                            .cmp(&b.track_number.unwrap_or(u32::MAX))
                    })
                    .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
                    .then_with(|| a.title.cmp(&b.title))
            });
        }

        albums.sort_by(|(a, _), (b, _)| {
            Self::compare_artist_names(&a.artist, &b.artist)
                .then_with(|| a.album.to_lowercase().cmp(&b.album.to_lowercase()))
                .then_with(|| a.album.cmp(&b.album))
        });

        albums
    }

    /// Single-pass O(N) artist -> albums -> songs hierarchy for the Miller columns view.
    pub fn artists_hierarchy(&self) -> Vec<ArtistHierarchyEntry> {
        struct Builder {
            name: String,
            albums: BTreeMap<String, Vec<Track>>,
            all_tracks: Vec<Track>,
        }

        let mut map: HashMap<String, Builder> = HashMap::new();
        for track in &self.tracks {
            let artist_disp = track.display_artist();
            let artist_key = artist_disp.to_ascii_lowercase();
            let entry = map.entry(artist_key).or_insert_with(|| Builder {
                name: artist_disp.to_string(),
                albums: BTreeMap::new(),
                all_tracks: Vec::new(),
            });
            entry.all_tracks.push(track.clone());
            entry
                .albums
                .entry(track.display_album().to_string())
                .or_default()
                .push(track.clone());
        }

        let mut list: Vec<ArtistHierarchyEntry> = map
            .into_values()
            .map(|b| ArtistHierarchyEntry {
                name: b.name,
                albums: b.albums.into_iter().collect(),
                all_tracks: b.all_tracks,
            })
            .collect();

        list.sort_by(|a, b| Self::compare_artist_names(&a.name, &b.name));
        list
    }

    pub fn tracks_by_album(&self, album_artist: &str, album: &str) -> Vec<&Track> {
        let bucket: Vec<&Track> = self
            .tracks
            .iter()
            .filter(|t| t.display_album().eq_ignore_ascii_case(album))
            .collect();

        let mut tracks: Vec<&Track> = bucket
            .iter()
            .copied()
            .filter(|t| {
                let resolved_aa = Self::resolve_album_artist_in_bucket(t, &bucket);
                resolved_aa.eq_ignore_ascii_case(album_artist)
                    || t.display_artist().eq_ignore_ascii_case(album_artist)
                    || t.album_artist
                        .as_deref()
                        .map(|aa| aa.trim().eq_ignore_ascii_case(album_artist))
                        .unwrap_or(false)
            })
            .collect();

        tracks.sort_by(|a, b| {
            a.disc_number
                .unwrap_or(1)
                .cmp(&b.disc_number.unwrap_or(1))
                .then_with(|| {
                    a.track_number
                        .unwrap_or(u32::MAX)
                        .cmp(&b.track_number.unwrap_or(u32::MAX))
                })
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
                .then_with(|| a.title.cmp(&b.title))
        });

        tracks
    }

    pub fn search(&self, query: &str) -> Vec<&Track> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return self.tracks.iter().collect();
        }
        let q_lower = trimmed.to_lowercase();
        self.tracks
            .iter()
            .filter(|t| t.matches_lowercase_query(&q_lower))
            .collect()
    }

    pub fn search_artists(&self, query: &str) -> Vec<ArtistSummary> {
        let q = query.trim().to_lowercase();
        self.artists_hierarchy()
            .into_iter()
            .filter(|entry| q.is_empty() || entry.name.to_lowercase().contains(&q))
            .map(|entry| ArtistSummary {
                name: entry.name,
                album_count: entry.albums.len(),
                track_count: entry.all_tracks.len(),
            })
            .collect()
    }

    pub fn search_albums(&self, query: &str) -> Vec<AlbumSummary> {
        let q = query.trim().to_lowercase();
        self.all_albums()
            .into_iter()
            .filter(|a| {
                q.is_empty()
                    || a.album.to_lowercase().contains(&q)
                    || a.artist.to_lowercase().contains(&q)
            })
            .collect()
    }

    pub fn search_tracks(&self, query: &str) -> Vec<&Track> {
        self.search(query)
    }

    pub fn tracks_for_playlist<'a>(
        &'a self,
        track_ids: &[String],
    ) -> Vec<&'a Track> {
        track_ids
            .iter()
            .filter_map(|id| self.get_track(id))
            .collect()
    }
}

#[derive(Debug, Clone)]
pub struct ArtistHierarchyEntry {
    pub name: String,
    pub albums: Vec<(String, Vec<Track>)>,
    pub all_tracks: Vec<Track>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtistSummary {
    pub name: String,
    pub album_count: usize,
    pub track_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumSummary {
    pub artist: String,
    pub album: String,
    pub track_count: usize,
    pub total_duration_secs: u64,
    pub year: Option<u32>,
    pub has_cover_art: bool,
}

impl AlbumSummary {
    pub fn formatted_duration(&self) -> String {
        let mins = self.total_duration_secs / 60;
        let secs = self.total_duration_secs % 60;
        format!("{:02}:{:02}", mins, secs)
    }
}
