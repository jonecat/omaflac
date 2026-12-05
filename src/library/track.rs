use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Track {
    pub id: String,
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub year: Option<u32>,
    #[serde(default)]
    pub release_date: Option<String>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub duration_secs: u64,
    pub format: String,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u8>,
    pub bitrate_kbps: Option<u32>,
    pub has_cover_art: bool,
    #[serde(default)]
    pub file_size: Option<u64>,
    #[serde(default)]
    pub modified_secs: Option<u64>,
    #[serde(default)]
    pub dynamic_range: Option<u32>,
}

impl Track {
    pub fn dynamic_range_sort_key(&self) -> u32 {
        self.dynamic_range.unwrap_or(0)
    }
    pub fn duration(&self) -> Duration {
        Duration::from_secs(self.duration_secs)
    }

    pub fn formatted_duration(&self) -> String {
        let total_secs = self.duration_secs;
        let mins = total_secs / 60;
        let secs = total_secs % 60;
        format!("{:02}:{:02}", mins, secs)
    }

    pub fn formatted_file_size(&self) -> String {
        let bytes = self.file_size.unwrap_or_else(|| {
            std::fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0)
        });
        if bytes >= 1_000_000_000 {
            format!("{:.2} GB", bytes as f64 / 1_000_000_000.0)
        } else if bytes >= 1_000_000 {
            format!("{:.1} MB", bytes as f64 / 1_000_000.0)
        } else if bytes >= 1000 {
            format!("{:.0} KB", bytes as f64 / 1000.0)
        } else {
            format!("{} B", bytes)
        }
    }

    pub fn display_artist(&self) -> &str {
        if self.artist.is_empty() {
            "Unknown Artist"
        } else {
            &self.artist
        }
    }

    pub fn display_album_artist(&self) -> &str {
        if let Some(ref aa) = self.album_artist {
            let trimmed = aa.trim();
            if !trimmed.is_empty() {
                return trimmed;
            }
        }
        self.display_artist()
    }

    pub fn display_album(&self) -> &str {
        if self.album.is_empty() {
            "Unknown Album"
        } else {
            &self.album
        }
    }

    pub fn display_title(&self) -> &str {
        if self.title.is_empty() {
            self.path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Unknown Title")
        } else {
            &self.title
        }
    }

    pub fn is_lossless(&self) -> bool {
        let upper = self.format.to_uppercase();
        matches!(
            upper.as_str(),
            "FLAC" | "ALAC" | "WAV" | "AIFF" | "AIF" | "APE" | "DSD" | "DSF" | "DFF"
        )
    }

    pub fn dsd_tier_label(&self) -> Option<&'static str> {
        let upper = self.format.to_uppercase();
        if !matches!(upper.as_str(), "DSD" | "DSF" | "DFF") {
            return None;
        }
        let rate = self.sample_rate.unwrap_or(0);
        if rate < 2_000_000 {
            return Some("DSD");
        }
        let ratio = (rate as f64 / 44_100.0).round() as u32;
        match ratio {
            56..=72 => Some("DSD64"),
            112..=144 => Some("DSD128"),
            224..=288 => Some("DSD256"),
            448..=576 => Some("DSD512"),
            896..=1152 => Some("DSD1024"),
            _ => Some("DSD"),
        }
    }

    pub fn formatted_year(&self) -> Option<String> {
        self.year.map(|y| y.to_string())
    }

    pub fn formatted_sample_rate(&self) -> Option<String> {
        let rate = self.sample_rate?;
        if rate >= 1_000_000 {
            let mhz = rate as f64 / 1_000_000.0;
            if let Some(tier) = self.dsd_tier_label() {
                Some(format!("{:.2} MHz ({})", mhz, tier))
            } else {
                Some(format!("{:.2} MHz", mhz))
            }
        } else if rate >= 1000 {
            let khz = rate as f64 / 1000.0;
            if (khz.fract()).abs() < 0.05 {
                Some(format!("{:.0} kHz", khz))
            } else {
                Some(format!("{:.1} kHz", khz))
            }
        } else {
            Some(format!("{} Hz", rate))
        }
    }

    pub fn short_quality_description(&self) -> Option<String> {
        let depth = self.bit_depth?;
        let rate = self.sample_rate?;
        if rate >= 1_000_000 {
            let mhz = rate as f64 / 1_000_000.0;
            if let Some(tier) = self.dsd_tier_label() {
                Some(format!("{}-bit/{:.2}MHz ({})", depth, mhz, tier))
            } else {
                Some(format!("{}-bit/{:.2}MHz", depth, mhz))
            }
        } else {
            let khz = rate as f64 / 1000.0;
            if (khz.fract()).abs() < 0.05 {
                Some(format!("{}-bit/{:.0}kHz", depth, khz))
            } else {
                Some(format!("{}-bit/{:.1}kHz", depth, khz))
            }
        }
    }

    pub fn quality_info(&self) -> String {
        let mut parts = Vec::new();
        if let Some(tier) = self.dsd_tier_label() {
            parts.push(tier.to_string());
        } else {
            parts.push(self.format.to_uppercase());
        }

        if let Some(depth) = self.bit_depth {
            if depth > 1 {
                parts.push(format!("{}-bit", depth));
            }
        }

        if let Some(rate_str) = self.formatted_sample_rate() {
            parts.push(rate_str);
        } else if let Some(br) = self.bitrate_kbps {
            parts.push(format!("{} kbps", br));
        }

        if self.is_lossless() && self.dsd_tier_label().is_none() {
            parts.push("Lossless".to_string());
        }

        parts.join(" • ")
    }

    pub fn matches_query(&self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        self.matches_lowercase_query(&q)
    }

    /// Zero-allocation ASCII case-insensitive match (with full Unicode fallback) against a pre-lowercased query.
    pub fn matches_lowercase_query(&self, q_lower: &str) -> bool {
        if q_lower.is_empty() {
            return true;
        }
        Self::contains_lowercase(&self.title, q_lower)
            || Self::contains_lowercase(&self.artist, q_lower)
            || Self::contains_lowercase(&self.album, q_lower)
            || self
                .genre
                .as_deref()
                .map(|g| Self::contains_lowercase(g, q_lower))
                .unwrap_or(false)
            || self
                .path
                .to_str()
                .map(|p| Self::contains_lowercase(p, q_lower))
                .unwrap_or_else(|| self.path.to_string_lossy().to_lowercase().contains(q_lower))
    }

    #[inline]
    fn contains_lowercase(haystack: &str, needle_lower: &str) -> bool {
        if needle_lower.is_empty() {
            return true;
        }
        if haystack.len() < needle_lower.len() {
            return false;
        }
        if haystack.is_ascii() && needle_lower.is_ascii() {
            let n_bytes = needle_lower.as_bytes();
            let first = n_bytes[0];
            let first_upper = first.to_ascii_uppercase();
            let h_bytes = haystack.as_bytes();
            let max_start = h_bytes.len() - n_bytes.len();
            for i in 0..=max_start {
                let b = h_bytes[i];
                if (b == first || b == first_upper)
                    && h_bytes[i..i + n_bytes.len()].eq_ignore_ascii_case(n_bytes)
                {
                    return true;
                }
            }
            false
        } else {
            haystack.to_lowercase().contains(needle_lower)
        }
    }

    pub fn generate_id(path: &Path) -> String {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        path.to_string_lossy().hash(&mut hasher);
        format!("{:016x}", hasher.finish())
    }
}
