use crate::audio::AudioEngine;
use crate::ui::theme::ThemeManager;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::GestureClick;
use std::cell::{Cell, OnceCell};
use std::sync::Arc;
use std::time::Duration;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct WaveformCanvas {
        pub audio: OnceCell<Arc<AudioEngine>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for WaveformCanvas {
        const NAME: &'static str = "OmaflacWaveformCanvas";
        type Type = super::WaveformCanvas;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for WaveformCanvas {}

    impl WidgetImpl for WaveformCanvas {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            match orientation {
                gtk::Orientation::Horizontal => (120, 240, -1, -1),
                gtk::Orientation::Vertical => (32, 32, -1, -1),
                _ => (0, 0, -1, -1),
            }
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let obj = self.obj();
            let width = obj.width() as f32;
            let height = obj.height() as f32;
            if width <= 1.0 || height <= 1.0 {
                return;
            }
            if let Some(audio) = self.audio.get() {
                super::WaveformWidget::snapshot_waveform(audio, snapshot, width, height);
            }
        }
    }
}

glib::wrapper! {
    pub struct WaveformCanvas(ObjectSubclass<imp::WaveformCanvas>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

pub struct WaveformWidget {
    widget: WaveformCanvas,
}

impl WaveformWidget {
    pub fn new(audio: Arc<AudioEngine>) -> Self {
        let widget: WaveformCanvas = glib::Object::new();
        widget.set_vexpand(false);
        widget.set_hexpand(true);
        widget.set_cursor_from_name(Some("pointer"));
        let _ = widget.imp().audio.set(Arc::clone(&audio));

        // Click to seek gesture
        let audio_seek = Arc::clone(&audio);
        let click_gesture = GestureClick::new();
        let area_weak = widget.downgrade();
        click_gesture.connect_pressed(move |_gesture, _n_press, x, _y| {
            if let Some(area) = area_weak.upgrade() {
                let w = area.width() as f64;
                if w > 0.0 {
                    let fraction = (x / w).clamp(0.0, 1.0);
                    let total_secs = audio_seek.total_duration_secs();
                    if total_secs > 0 {
                        let target_secs = fraction * total_secs as f64;
                        audio_seek.seek_to(Duration::from_secs_f64(target_secs));
                        area.queue_draw();
                    }
                }
            }
        });
        widget.add_controller(click_gesture);

        // Frame-synchronized redraw ticker for playback progress (throttled to ~20 FPS + state/waveform transitions)
        let audio_tick = Arc::clone(&audio);
        let last_draw_us = Cell::new(0i64);
        let last_wf_ptr = Cell::new(0usize);
        widget.add_tick_callback(move |area, clock| {
            if !area.is_mapped() || area.width() <= 0 || area.height() <= 0 {
                return glib::ControlFlow::Continue;
            }
            let cur_wf_ptr = audio_tick
                .current_waveform()
                .map(|w| Arc::as_ptr(&w) as usize)
                .unwrap_or(0);
            let wf_changed = cur_wf_ptr != last_wf_ptr.get();
            if wf_changed {
                last_wf_ptr.set(cur_wf_ptr);
                last_draw_us.set(clock.frame_time());
                area.queue_draw();
                return glib::ControlFlow::Continue;
            }
            if audio_tick.state() == crate::audio::player::PlaybackState::Playing {
                let now_us = clock.frame_time();
                if now_us - last_draw_us.get() >= 50_000 {
                    last_draw_us.set(now_us);
                    area.queue_draw();
                }
            }
            glib::ControlFlow::Continue
        });

        Self { widget }
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.widget.upcast_ref()
    }

    /// Emits pure GPU `GskColorNode` quads directly into the GSK scene graph with zero Cairo CPU surfaces.
    fn snapshot_waveform(
        audio: &AudioEngine,
        snapshot: &gtk::Snapshot,
        width: f32,
        height: f32,
    ) {
        let wf_opt = audio.current_waveform();
        let elapsed_secs = audio.elapsed().as_secs_f64();
        let total_secs = audio.total_duration_secs() as f64;
        let progress = if total_secs > 0.0 {
            (elapsed_secs / total_secs).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };

        let peaks: &[f32] = match wf_opt.as_ref() {
            Some(wf) => &wf.peaks,
            None => &[],
        };

        let (ar, ag, ab) = ThemeManager::get_accent_rgb();
        let (mr, mg, mb) = ThemeManager::get_muted_rgb();
        let (hr, hg, hb) = ThemeManager::get_highlight_rgb();

        if peaks.is_empty() {
            // Draw a subtle placeholder seek bar matching Omarchy theme
            let track_color = gtk::gdk::RGBA::new(hr as f32, hg as f32, hb as f32, 0.6);
            snapshot.append_color(
                &track_color,
                &gtk::graphene::Rect::new(0.0, height * 0.5 - 1.5, width, 3.0),
            );

            if progress > 0.0 {
                let fill_color = gtk::gdk::RGBA::new(ar as f32, ag as f32, ab as f32, 0.92);
                snapshot.append_color(
                    &fill_color,
                    &gtk::graphene::Rect::new(0.0, height * 0.5 - 1.5, width * progress, 3.0),
                );
            }
            return;
        }

        let played_color = gtk::gdk::RGBA::new(ar as f32, ag as f32, ab as f32, 0.95);
        let unplayed_color = gtk::gdk::RGBA::new(mr as f32, mg as f32, mb as f32, 0.40);

        let bar_width = 1.5f32;
        let spacing = 1.0f32;
        let pitch = bar_width + spacing;
        let num_bars = ((width / pitch).floor() as usize).max(20);
        let actual_spacing = if num_bars > 1 {
            (width - (num_bars as f32 * bar_width)) / (num_bars as f32 - 1.0)
        } else {
            spacing
        };

        for i in 0..num_bars {
            let t = i as f64 / (num_bars - 1).max(1) as f64;
            let peak_idx = ((t * (peaks.len() - 1) as f64).round() as usize).min(peaks.len() - 1);
            let val = peaks[peak_idx];
            let bar_h = (val * (height - 4.0)).max(2.0);
            let x = i as f32 * (bar_width + actual_spacing);
            let y = (height - bar_h) * 0.5;

            let color = if (x / width) <= progress {
                &played_color
            } else {
                &unplayed_color
            };
            snapshot.append_color(color, &gtk::graphene::Rect::new(x, y, bar_width, bar_h));
        }
    }
}
