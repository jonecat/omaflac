use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::SystemTime;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DynamicRangeRatingCategory {
    Audiophile,
    Great,
    Moderate,
    Compressed,
    Severe,
}

impl DynamicRangeRatingCategory {
    pub fn for_score(score: u32) -> Self {
        match score {
            14.. => Self::Audiophile,
            11..=13 => Self::Great,
            8..=10 => Self::Moderate,
            5..=7 => Self::Compressed,
            _ => Self::Severe,
        }
    }

    pub fn title(&self) -> &'static str {
        match self {
            Self::Audiophile => "Audiophile Master",
            Self::Great => "Great Dynamic Range",
            Self::Moderate => "Moderate Dynamic Range",
            Self::Compressed => "Compressed (Loudness War)",
            Self::Severe => "Severely Compressed",
        }
    }

    pub fn color_hex(&self) -> &'static str {
        match self {
            Self::Audiophile => "#9ec66a", // Omarchy accent green
            Self::Great => "#7dcfff",      // Cyan / Blue
            Self::Moderate => "#e0af68",   // Amber / Yellow
            Self::Compressed => "#ff9e64", // Orange
            Self::Severe => "#f7768e",     // Danger red
        }
    }

    pub fn css_class(&self) -> &'static str {
        match self {
            Self::Audiophile => "dr-audiophile",
            Self::Great => "dr-great",
            Self::Moderate => "dr-moderate",
            Self::Compressed => "dr-compressed",
            Self::Severe => "dr-severe",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DynamicRangeResult {
    pub score: u32,
    pub overall_dr: f64,
    pub channel_drs: Vec<f64>,
    pub peak_db: f64,
    pub channel_peak_dbs: Vec<f64>,
    pub rms_db: f64,
    pub channel_rms_dbs: Vec<f64>,
    pub sample_rate: u32,
    pub channels: u32,
    pub calculated_at_secs: u64,
}

impl DynamicRangeResult {
    pub fn simple(score: u32) -> Self {
        Self {
            score,
            overall_dr: score as f64,
            channel_drs: vec![score as f64, score as f64],
            peak_db: 0.0,
            channel_peak_dbs: vec![0.0, 0.0],
            rms_db: -(score as f64) - 3.0,
            channel_rms_dbs: vec![-(score as f64) - 3.0, -(score as f64) - 3.0],
            sample_rate: 44100,
            channels: 2,
            calculated_at_secs: 0,
        }
    }

    pub fn rating_category(&self) -> DynamicRangeRatingCategory {
        DynamicRangeRatingCategory::for_score(self.score)
    }

    pub fn display_label(&self) -> String {
        format!("DR{}", self.score)
    }

    pub fn tooltip_text(&self) -> String {
        let cat = self.rating_category();
        let mut lines = vec![
            format!("Dynamic Range: DR{}", self.score),
            format!("Rating: {}", cat.title()),
            "Standard: Pleasurize TT DR Meter".to_string(),
        ];

        let mut stats = Vec::new();
        if self.overall_dr > 0.0 {
            let mut dr_text = format!("• Track DR: {:.1} dB", self.overall_dr);
            if self.channel_drs.len() > 1 {
                let ch_drs: Vec<String> = self.channel_drs
                    .iter()
                    .enumerate()
                    .map(|(i, &d)| format!("Ch {}: {:.1} dB", i + 1, d))
                    .collect();
                dr_text.push_str(&format!("\n  {}", ch_drs.join("  |  ")));
            }
            stats.push(dr_text);
        }

        if self.peak_db != 0.0 || self.rms_db != 0.0 {
            let mut peak_text = format!("• Peak Level: {:.2} dBFS", self.peak_db);
            if self.channel_peak_dbs.len() > 1 {
                let ch_peaks: Vec<String> = self.channel_peak_dbs
                    .iter()
                    .enumerate()
                    .map(|(i, &p)| format!("Ch {}: {:.2} dBFS", i + 1, p))
                    .collect();
                peak_text.push_str(&format!("\n  {}", ch_peaks.join("  |  ")));
            }
            stats.push(peak_text);

            let mut rms_text = format!("• RMS Loudness (Top 20%): {:.2} dBFS", self.rms_db);
            if self.channel_rms_dbs.len() > 1 {
                let ch_rms: Vec<String> = self.channel_rms_dbs
                    .iter()
                    .enumerate()
                    .map(|(i, &r)| format!("Ch {}: {:.2} dBFS", i + 1, r))
                    .collect();
                rms_text.push_str(&format!("\n  {}", ch_rms.join("  |  ")));
            }
            stats.push(rms_text);
        }

        if !stats.is_empty() {
            lines.push("".to_string());
            lines.push(stats.join("\n\n"));
        }

        lines.push("".to_string());
        lines.push("Click badge to recalculate.".to_string());
        lines.join("\n")
    }
}

pub struct DynamicRangeManager {
    store: RwLock<HashMap<String, DynamicRangeResult>>,
    db_path: PathBuf,
}

impl Default for DynamicRangeManager {
    fn default() -> Self {
        Self::new()
    }
}

impl DynamicRangeManager {
    pub fn db_path() -> PathBuf {
        let mut dir = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        dir.push("omaflac");
        let _ = fs::create_dir_all(&dir);
        dir.push("dynamic_range_db.json");
        dir
    }

    pub fn path_hash(path: &Path) -> String {
        let p_str = path.to_string_lossy();
        let mut hasher = Sha256::new();
        hasher.update(p_str.as_bytes());
        hex::encode(hasher.finalize())
    }

    pub fn new() -> Self {
        let db_path = Self::db_path();
        let store = if db_path.exists() {
            if let Ok(data) = fs::read_to_string(&db_path) {
                serde_json::from_str::<HashMap<String, DynamicRangeResult>>(&data).unwrap_or_default()
            } else {
                HashMap::new()
            }
        } else {
            HashMap::new()
        };

        Self {
            store: RwLock::new(store),
            db_path,
        }
    }

    pub fn shared() -> Arc<Self> {
        static SHARED: std::sync::OnceLock<Arc<DynamicRangeManager>> = std::sync::OnceLock::new();
        Arc::clone(SHARED.get_or_init(|| Arc::new(Self::new())))
    }

    pub fn get(&self, track_id: &str, track_path: &Path) -> Option<DynamicRangeResult> {
        let lock = self.store.read().ok()?;
        if let Some(res) = lock.get(track_id) {
            return Some(res.clone());
        }
        let hash = Self::path_hash(track_path);
        lock.get(&hash).cloned()
    }

    pub fn insert_in_memory(&self, track_id: &str, track_path: &Path, result: DynamicRangeResult) {
        if let Ok(mut lock) = self.store.write() {
            let hash = Self::path_hash(track_path);
            lock.insert(track_id.to_string(), result.clone());
            lock.insert(hash, result);
        }
    }

    pub fn insert(&self, track_id: &str, track_path: &Path, result: DynamicRangeResult) {
        self.insert_in_memory(track_id, track_path, result);
        self.save();
    }

    pub fn insert_async(&self, track_id: &str, track_path: &Path, result: DynamicRangeResult) {
        self.insert_in_memory(track_id, track_path, result);
        self.save_async();
    }

    pub fn save(&self) {
        if let Ok(lock) = self.store.read() {
            let tmp_path = self.db_path.with_extension("json.tmp");
            if let Ok(file) = File::create(&tmp_path) {
                let mut writer = std::io::BufWriter::with_capacity(32 * 1024, file);
                if serde_json::to_writer_pretty(&mut writer, &*lock).is_ok() {
                    use std::io::Write;
                    if writer.flush().is_ok() {
                        let _ = fs::rename(&tmp_path, &self.db_path);
                    }
                }
            }
        }
    }

    pub fn save_async(&self) {
        let snapshot = match self.store.read() {
            Ok(lock) => lock.clone(),
            Err(_) => return,
        };
        let db_path = self.db_path.clone();
        std::thread::Builder::new()
            .name("omaflac-dr-save".into())
            .spawn(move || {
                let tmp_path = db_path.with_extension("json.tmp");
                if let Ok(file) = File::create(&tmp_path) {
                    let mut writer = std::io::BufWriter::with_capacity(32 * 1024, file);
                    if serde_json::to_writer_pretty(&mut writer, &snapshot).is_ok() {
                        use std::io::Write;
                        if writer.flush().is_ok() {
                            let _ = fs::rename(&tmp_path, &db_path);
                        }
                    }
                }
            })
            .ok();
    }

    pub fn all_scores(&self) -> HashMap<String, u32> {
        if let Ok(lock) = self.store.read() {
            lock.iter().map(|(k, v)| (k.clone(), v.score)).collect()
        } else {
            HashMap::new()
        }
    }
}

/// Official Pleasurize Music Foundation (TT DR Meter) Algorithm
/// Chunked decoding via Symphonia, 3.0-second RMS & Peak windows,
/// 2nd-highest peak block outlier rejection, top 20% loudest RMS energy.
pub fn compute_dynamic_range(
    path: &Path,
    cancel_token: Arc<AtomicBool>,
) -> Option<DynamicRangeResult> {
    let actual_path = crate::audio::decoder::playable_pcm_path(path).unwrap_or_else(|_| path.to_path_buf());
    let file = File::open(&actual_path).ok()?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    let hint_ext = if crate::audio::decoder::is_custom_format(path) {
        "wav"
    } else {
        path.extension().and_then(|e| e.to_str()).unwrap_or("")
    };
    if !hint_ext.is_empty() {
        hint.with_extension(hint_ext);
    }

    let meta_opts: MetadataOptions = Default::default();
    let fmt_opts: FormatOptions = Default::default();
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &fmt_opts, &meta_opts)
        .ok()?;

    let mut format = probed.format;
    let dec_opts: DecoderOptions = Default::default();
    let track = format
        .tracks()
        .iter()
        .find(|t| {
            t.codec_params.codec != symphonia::core::codecs::CODEC_TYPE_NULL
                && symphonia::default::get_codecs()
                    .make(&t.codec_params, &dec_opts)
                    .is_ok()
        })
        .or_else(|| format.default_track())?;
    let track_id = track.id;

    let mut sample_rate = track.codec_params.sample_rate.unwrap_or(44100);
    let mut channels = track.codec_params.channels.map(|c| c.count() as u32).unwrap_or(2);
    if sample_rate == 0 {
        sample_rate = 44100;
    }
    if channels == 0 {
        channels = 2;
    }

    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &dec_opts)
        .ok()?;

    // Official PMF adjustment for 44.1kHz: 132480 samples per 3-second window
    let delta_fs: u64 = if sample_rate == 44100 { 60 } else { 0 };
    let mut block_samples = ((sample_rate as u64 + delta_fs) * 3).max(1) as usize;

    let mut analysis_channels = (channels as usize).clamp(1, 2);
    let mut block_peaks: Vec<Vec<f32>> = vec![Vec::new(); analysis_channels];
    let mut block_rms: Vec<Vec<f32>> = vec![Vec::new(); analysis_channels];
    let mut total_sum_sq: Vec<f64> = vec![0.0; analysis_channels];
    let mut total_samples_read: u64 = 0;

    let mut current_block_samples: Vec<Vec<f32>> =
        vec![Vec::with_capacity(block_samples); analysis_channels];
    let mut sample_buf: Option<SampleBuffer<f32>> = None;
    let mut initialized_from_spec = false;

    while !cancel_token.load(Ordering::Relaxed) {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(symphonia::core::errors::Error::IoError(err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(symphonia::core::errors::Error::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(_) => break,
        };

        if packet.track_id() != track_id {
            continue;
        }

        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                let pkt_channels = spec.channels.count().max(1);
                if !initialized_from_spec {
                    initialized_from_spec = true;
                    if spec.rate > 0 && spec.rate != sample_rate {
                        sample_rate = spec.rate;
                        let dfs: u64 = if sample_rate == 44100 { 60 } else { 0 };
                        block_samples = ((sample_rate as u64 + dfs) * 3).max(1) as usize;
                    }
                    channels = pkt_channels as u32;
                    let new_analysis_ch = pkt_channels.clamp(1, 2);
                    if new_analysis_ch != analysis_channels {
                        analysis_channels = new_analysis_ch;
                        block_peaks = vec![Vec::new(); analysis_channels];
                        block_rms = vec![Vec::new(); analysis_channels];
                        total_sum_sq = vec![0.0; analysis_channels];
                        current_block_samples =
                            vec![Vec::with_capacity(block_samples); analysis_channels];
                    }
                }

                if sample_buf
                    .as_ref()
                    .map(|b| b.capacity() < decoded.capacity() * pkt_channels)
                    .unwrap_or(true)
                {
                    let duration = decoded.capacity() as u64;
                    sample_buf = Some(SampleBuffer::new(duration, spec));
                }

                if let Some(buf) = sample_buf.as_mut() {
                    buf.copy_interleaved_ref(decoded);
                    let samples = buf.samples();
                    let frame_count = samples.len() / pkt_channels;
                    if frame_count == 0 {
                        continue;
                    }

                    for f in 0..frame_count {
                        for ch in 0..analysis_channels {
                            let src_ch = ch.min(pkt_channels - 1);
                            let s = samples[f * pkt_channels + src_ch];
                            current_block_samples[ch].push(s);
                        }

                        if current_block_samples[0].len() >= block_samples {
                            // Process completed 3-second PMF block
                            for ch in 0..analysis_channels {
                                let ch_samples = &current_block_samples[ch];
                                let mut peak = 0.0f32;
                                let mut sum_sq = 0.0f64;
                                for &s in ch_samples {
                                    let abs = s.abs();
                                    if abs > peak {
                                        peak = abs;
                                    }
                                    sum_sq += (s as f64) * (s as f64);
                                }
                                total_sum_sq[ch] += sum_sq;
                                total_samples_read += ch_samples.len() as u64;

                                // AES-17 sine wave reference (+3.01 dB = factor of 2.0 under sqrt)
                                let rms = (2.0 * sum_sq / ch_samples.len() as f64).sqrt();
                                block_peaks[ch].push(peak);
                                block_rms[ch].push(rms as f32);
                                current_block_samples[ch].clear();
                            }
                        }
                    }
                }
            }
            Err(symphonia::core::errors::Error::DecodeError(_)) => continue,
            Err(symphonia::core::errors::Error::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(_) => break,
        }
    }

    if cancel_token.load(Ordering::Relaxed) {
        return None;
    }

    // Process any remaining tail block if it has at least 1 second of audio (or if track is < 3s)
    let tail_len = current_block_samples[0].len();
    if tail_len >= sample_rate as usize || (tail_len > 0 && block_rms[0].is_empty()) {
        for ch in 0..analysis_channels {
            let ch_samples = &current_block_samples[ch];
            let mut peak = 0.0f32;
            let mut sum_sq = 0.0f64;
            for &s in ch_samples {
                let abs = s.abs();
                if abs > peak {
                    peak = abs;
                }
                sum_sq += (s as f64) * (s as f64);
            }
            total_sum_sq[ch] += sum_sq;
            total_samples_read += ch_samples.len() as u64;

            let rms = (2.0 * sum_sq / ch_samples.len() as f64).sqrt();
            block_peaks[ch].push(peak);
            block_rms[ch].push(rms as f32);
        }
    }

    if block_rms.is_empty() || block_rms[0].is_empty() {
        return None;
    }

    let actual_segs = block_rms[0].len();
    let cut_best_bins = 0.2;
    let n_blk = ((actual_segs as f64 * cut_best_bins).floor() as usize).max(1);

    let mut ch_dr = Vec::new();
    let mut ch_peak_db = Vec::new();
    let mut ch_rms_db = Vec::new();

    for ch in 0..analysis_channels {
        let mut sorted_peaks = block_peaks[ch].clone();
        sorted_peaks.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        let mut sorted_rms = block_rms[ch].clone();
        sorted_rms.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        // The official TT DR meter uses the 2nd highest peak block to reject digital overs/spikes
        let peak_index = actual_segs.saturating_sub(2);
        let second_peak = sorted_peaks.get(peak_index).copied().unwrap_or(sorted_peaks.last().copied().unwrap_or(1.0));
        let max_peak = sorted_peaks.last().copied().unwrap_or(1.0);
        let peak_db = 20.0 * (max_peak as f64).max(1e-9).log10();
        ch_peak_db.push(peak_db.min(0.0));

        // Top 20% loudest RMS blocks
        let top_start = actual_segs.saturating_sub(n_blk);
        let top_rms = &sorted_rms[top_start..];
        let mut top_sum_sq = 0.0f64;
        for &r in top_rms {
            top_sum_sq += (r as f64) * (r as f64);
        }
        let top_mean_rms = (top_sum_sq / n_blk as f64).sqrt();

        // DR = -20 * log10(topMeanRms / secondPeak)
        let dr = -20.0 * (top_mean_rms / (second_peak as f64).max(1e-9)).max(1e-9).log10();
        ch_dr.push(dr.max(0.0));

        let track_rms = (2.0 * total_sum_sq[ch] / total_samples_read.max(1) as f64).sqrt();
        let track_rms_db = 20.0 * track_rms.max(1e-9).log10();
        ch_rms_db.push(track_rms_db);
    }

    let overall_dr = ch_dr.iter().sum::<f64>() / ch_dr.len() as f64;
    let rounded_dr = (overall_dr.round() as u32).max(1);
    let max_peak_db = ch_peak_db.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let overall_rms_db = ch_rms_db.iter().sum::<f64>() / ch_rms_db.len() as f64;

    let now_secs = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    Some(DynamicRangeResult {
        score: rounded_dr,
        overall_dr,
        channel_drs: ch_dr,
        peak_db: max_peak_db,
        channel_peak_dbs: ch_peak_db,
        rms_db: overall_rms_db,
        channel_rms_dbs: ch_rms_db,
        sample_rate,
        channels,
        calculated_at_secs: now_secs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rating_categories() {
        assert_eq!(DynamicRangeRatingCategory::for_score(20), DynamicRangeRatingCategory::Audiophile);
        assert_eq!(DynamicRangeRatingCategory::for_score(14), DynamicRangeRatingCategory::Audiophile);
        assert_eq!(DynamicRangeRatingCategory::for_score(13), DynamicRangeRatingCategory::Great);
        assert_eq!(DynamicRangeRatingCategory::for_score(11), DynamicRangeRatingCategory::Great);
        assert_eq!(DynamicRangeRatingCategory::for_score(10), DynamicRangeRatingCategory::Moderate);
        assert_eq!(DynamicRangeRatingCategory::for_score(8), DynamicRangeRatingCategory::Moderate);
        assert_eq!(DynamicRangeRatingCategory::for_score(7), DynamicRangeRatingCategory::Compressed);
        assert_eq!(DynamicRangeRatingCategory::for_score(5), DynamicRangeRatingCategory::Compressed);
        assert_eq!(DynamicRangeRatingCategory::for_score(4), DynamicRangeRatingCategory::Severe);
        assert_eq!(DynamicRangeRatingCategory::for_score(1), DynamicRangeRatingCategory::Severe);

        assert_eq!(DynamicRangeRatingCategory::Audiophile.css_class(), "dr-audiophile");
        assert_eq!(DynamicRangeRatingCategory::Great.css_class(), "dr-great");
        assert_eq!(DynamicRangeRatingCategory::Moderate.css_class(), "dr-moderate");
        assert_eq!(DynamicRangeRatingCategory::Compressed.css_class(), "dr-compressed");
        assert_eq!(DynamicRangeRatingCategory::Severe.css_class(), "dr-severe");
    }

    #[test]
    fn test_dynamic_range_result_display() {
        let res = DynamicRangeResult::simple(14);
        assert_eq!(res.score, 14);
        assert_eq!(res.display_label(), "DR14");
        assert_eq!(res.rating_category(), DynamicRangeRatingCategory::Audiophile);

        let tooltip = res.tooltip_text();
        assert!(tooltip.contains("DR14"));
        assert!(tooltip.contains("Audiophile Master"));
        assert!(tooltip.contains("TT DR Meter"));
    }

    #[test]
    fn test_dynamic_range_manager_in_memory() {
        let temp_dir = std::env::temp_dir();
        let db_file = temp_dir.join(format!("dr_test_{}.json", SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos()));

        let manager = DynamicRangeManager {
            store: RwLock::new(HashMap::new()),
            db_path: db_file.clone(),
        };

        let dummy_path = PathBuf::from("/test/music/song.flac");
        let track_id = "test-track-123";
        let res = DynamicRangeResult::simple(12);

        assert!(manager.get(track_id, &dummy_path).is_none());

        manager.insert(track_id, &dummy_path, res.clone());

        // Lookup by ID
        let found = manager.get(track_id, &dummy_path).expect("Track should be found by ID");
        assert_eq!(found.score, 12);

        // Lookup by path hash (simulating different ID e.g. re-imported)
        let found_by_path = manager.get("different-id", &dummy_path).expect("Track should be found by path hash");
        assert_eq!(found_by_path.score, 12);

        // Save and reload
        manager.save();
        assert!(db_file.exists());

        let loaded_manager = DynamicRangeManager {
            store: RwLock::new({
                let data = fs::read_to_string(&db_file).unwrap();
                serde_json::from_str(&data).unwrap()
            }),
            db_path: db_file.clone(),
        };

        assert_eq!(loaded_manager.get(track_id, &dummy_path).unwrap().score, 12);
        let _ = fs::remove_file(&db_file);
    }
}
