use crate::audio::player::PlaybackState;
use crate::audio::visualizer::{VisualizerBridge, NUM_BANDS};
use crate::audio::AudioEngine;
use crate::ui::theme::ThemeManager;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use std::cell::{Cell, OnceCell};
use std::sync::Arc;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct SpectrumCanvas {
        pub bridge: OnceCell<VisualizerBridge>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SpectrumCanvas {
        const NAME: &'static str = "OmaflacSpectrumCanvas";
        type Type = super::SpectrumCanvas;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for SpectrumCanvas {}

    impl WidgetImpl for SpectrumCanvas {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            match orientation {
                gtk::Orientation::Horizontal => (160, 320, -1, -1),
                gtk::Orientation::Vertical => (160, 220, -1, -1),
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
            if let Some(bridge) = self.bridge.get() {
                super::SpectrumWidget::snapshot_bars(bridge, snapshot, width, height);
            }
        }
    }
}

glib::wrapper! {
    pub struct SpectrumCanvas(ObjectSubclass<imp::SpectrumCanvas>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

pub struct SpectrumWidget {
    widget: SpectrumCanvas,
}

impl SpectrumWidget {
    pub fn new(audio: Arc<AudioEngine>) -> Self {
        let widget: SpectrumCanvas = glib::Object::new();
        widget.set_vexpand(true);
        widget.set_hexpand(true);

        let visualizer = audio.visualizer().clone();
        let _ = widget.imp().bridge.set(visualizer.clone());

        // Frame-synchronized redraw ticker via GTK4 frame clock (throttled to target FPS & idle when silent)
        let last_frame_us = Cell::new(0i64);
        let settled_silent = Cell::new(false);
        widget.add_tick_callback(move |area, clock| {
            if !area.is_mapped() || area.width() <= 0 || area.height() <= 0 {
                return glib::ControlFlow::Continue;
            }
            let is_playing = audio.state() == PlaybackState::Playing;
            let is_silent = visualizer.is_silent();
            if !is_playing && is_silent {
                if !settled_silent.get() {
                    settled_silent.set(true);
                    area.queue_draw();
                }
                return glib::ControlFlow::Continue;
            }
            settled_silent.set(false);

            let fps = visualizer.fps().clamp(10, 240) as i64;
            let min_interval_us = 1_000_000 / fps;
            let now_us = clock.frame_time();
            if now_us - last_frame_us.get() >= min_interval_us {
                last_frame_us.set(now_us);
                area.queue_draw();
            }
            glib::ControlFlow::Continue
        });

        Self { widget }
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.widget.upcast_ref()
    }

    /// Emits pure GPU `GskColorNode` quads directly into the GSK scene graph with zero Cairo CPU surfaces.
    fn snapshot_bars(
        bridge: &VisualizerBridge,
        snapshot: &gtk::Snapshot,
        width: f32,
        height: f32,
    ) {
        let mut bands = [0.0f32; NUM_BANDS];
        let mut peaks = [0.0f32; NUM_BANDS];
        bridge.read_bands(&mut bands, &mut peaks);

        let num_bars = NUM_BANDS;
        let spacing = 2.0f32;
        let total_spacing = spacing * (num_bars - 1) as f32;
        let bar_width = ((width - total_spacing) / num_bars as f32).max(1.0);

        // Get dynamic Omarchy accent color
        let (r, g, b) = ThemeManager::get_accent_rgb();
        let bar_color = gtk::gdk::RGBA::new(r as f32, g as f32, b as f32, 0.85);
        let peak_color = gtk::gdk::RGBA::new(1.0, 1.0, 1.0, 0.85);

        for i in 0..num_bars {
            let val = bands[i];
            let peak = peaks[i];
            let x = i as f32 * (bar_width + spacing);
            let bar_h = (val * height * 0.94).max(2.0);
            let y = height - bar_h;

            // Bar fill
            snapshot.append_color(&bar_color, &gtk::graphene::Rect::new(x, y, bar_width, bar_h));

            // Falling peak hold cap (light / white matching AudioFile)
            let peak_h = (peak * height * 0.94).max(2.0);
            let peak_y = (height - peak_h - 2.5).max(0.0);
            snapshot.append_color(&peak_color, &gtk::graphene::Rect::new(x, peak_y, bar_width, 2.0));
        }
    }
}
