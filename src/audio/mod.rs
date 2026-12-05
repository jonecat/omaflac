pub mod decoder;
pub mod dynamic_range;
pub mod player;
pub mod visualizer;
pub mod waveform;

use crate::library::track::Track;
pub use dynamic_range::{DynamicRangeManager, DynamicRangeRatingCategory, DynamicRangeResult};
pub use player::{PlaybackState, PlayerEvent, PlayerHandle};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use visualizer::VisualizerBridge;
use waveform::WaveformData;

/// Serializes background full-file analysis decoders (`waveform-scanner` and `dr-meter`)
/// so concurrent analysis passes do not saturate network shares (CIFS/SMB/NFS) during playback.
pub fn background_analysis_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

pub struct AudioEngine {
    player: PlayerHandle,
    current_waveform: Arc<Mutex<Option<Arc<WaveformData>>>>,
    waveform_cancel_token: Mutex<Arc<AtomicBool>>,
    waveform_cache: Arc<Mutex<HashMap<PathBuf, Vec<f32>>>>,
    dynamic_range_manager: Arc<DynamicRangeManager>,
}

impl AudioEngine {
    pub fn new() -> anyhow::Result<Self> {
        let player = PlayerHandle::new()?;
        Ok(Self {
            player,
            current_waveform: Arc::new(Mutex::new(None)),
            waveform_cancel_token: Mutex::new(Arc::new(AtomicBool::new(false))),
            waveform_cache: Arc::new(Mutex::new(HashMap::new())),
            dynamic_range_manager: DynamicRangeManager::shared(),
        })
    }

    fn start_waveform_for_track(&self, track: &Track) {
        // Cancel any in-flight waveform scanner thread and install a fresh token
        let cancel_token = Arc::new(AtomicBool::new(false));
        if let Ok(mut guard) = self.waveform_cancel_token.lock() {
            guard.store(true, Ordering::Relaxed);
            *guard = Arc::clone(&cancel_token);
        }

        // Check in-memory accurate waveform cache first
        if let Ok(cache) = self.waveform_cache.lock() {
            if let Some(peaks) = cache.get(&track.path) {
                if let Ok(mut wf) = self.current_waveform.lock() {
                    *wf = Some(Arc::new(WaveformData {
                        path: track.path.clone(),
                        peaks: peaks.clone(),
                        is_complete: true,
                    }));
                }
                return;
            }
        }

        // Immediately set estimated waveform
        let fast_waveform = WaveformData::generate_fast_estimate(track.path.clone(), track.duration_secs);
        if let Ok(mut wf) = self.current_waveform.lock() {
            *wf = Some(Arc::new(fast_waveform));
        }

        // Spawn background task to compute accurate waveform
        let track_path = track.path.clone();
        let wf_target = Arc::clone(&self.current_waveform);
        let wf_cache = Arc::clone(&self.waveform_cache);
        let cancel_clone = Arc::clone(&cancel_token);

        std::thread::Builder::new()
            .name("waveform-scanner".into())
            .spawn(move || {
                let _analysis_guard = background_analysis_lock().lock().ok();
                if cancel_clone.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(peaks) = WaveformData::compute_accurate(
                    &track_path,
                    waveform::DEFAULT_WAVEFORM_BINS,
                    Arc::clone(&cancel_clone),
                ) {
                    if cancel_clone.load(Ordering::Relaxed) {
                        return;
                    }
                    if let Ok(mut cache) = wf_cache.lock() {
                        if cache.len() >= 64 {
                            cache.clear();
                        }
                        cache.insert(track_path.clone(), peaks.clone());
                    }
                    if let Ok(mut wf) = wf_target.lock() {
                        if !cancel_clone.load(Ordering::Relaxed) {
                            *wf = Some(Arc::new(WaveformData {
                                path: track_path,
                                peaks,
                                is_complete: true,
                            }));
                        }
                    }
                }
            })
            .ok();
    }

    pub fn play_track(&self, track: Track) {
        self.start_waveform_for_track(&track);
        self.player.play(track);
    }

    pub fn set_next_track(&self, track: Option<Track>) {
        self.player.set_next_track(track);
    }

    pub fn on_track_transitioned(&self, track: &Track) {
        self.start_waveform_for_track(track);
    }

    pub fn pause(&self) {
        self.player.pause();
    }

    pub fn resume(&self) {
        self.player.resume();
    }

    pub fn toggle_pause(&self) {
        self.player.toggle_pause();
    }

    pub fn stop(&self) {
        if let Ok(guard) = self.waveform_cancel_token.lock() {
            guard.store(true, Ordering::Relaxed);
        }
        self.player.stop();
        if let Ok(mut wf) = self.current_waveform.lock() {
            *wf = None;
        }
    }

    pub fn seek_to(&self, duration: Duration) {
        self.player.seek_to(duration);
    }

    pub fn seek_relative(&self, secs: i64) {
        self.player.seek_relative(secs);
    }

    pub fn set_volume(&self, vol: f32) {
        self.player.set_volume(vol);
    }

    pub fn volume(&self) -> f32 {
        self.player.volume()
    }

    pub fn state(&self) -> PlaybackState {
        self.player.state()
    }

    pub fn current_track(&self) -> Option<Track> {
        self.player.current_track()
    }

    pub fn elapsed(&self) -> Duration {
        self.player.elapsed()
    }

    pub fn total_duration(&self) -> Duration {
        self.player.total_duration()
    }

    pub fn total_duration_secs(&self) -> u64 {
        self.total_duration().as_secs()
    }

    pub fn visualizer(&self) -> &VisualizerBridge {
        self.player.visualizer()
    }

    pub fn current_waveform(&self) -> Option<Arc<WaveformData>> {
        self.current_waveform.lock().ok().and_then(|w| w.clone())
    }

    pub fn dynamic_range_manager(&self) -> &Arc<DynamicRangeManager> {
        &self.dynamic_range_manager
    }

    pub fn try_recv_event(&self) -> Option<PlayerEvent> {
        self.player.try_recv_event()
    }
}
