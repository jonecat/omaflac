use crate::audio::player::PlaybackState;
use crate::audio::AudioEngine;
use crate::config::RepeatMode;
use crate::library::track::Track;
use crate::ui::artwork::ArtworkManager;
use crate::ui::waveform_widget::WaveformWidget;
use gtk::prelude::*;
use gtk::{Adjustment, Box, Button, Label, Orientation, Picture, Scale, ScrolledWindow};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
enum MarqueeState {
    StartWait(u32),
    ScrollForward,
    EndWait(u32),
    ScrollBackward,
}

#[allow(dead_code)]
pub struct PlayerBar {
    container: Box,
    cover_image: Picture,
    title_label: Label,
    artist_label: Label,
    format_badge: Label,
    dr_badge: Button,
    fav_btn: Button,
    play_pause_btn: Button,
    elapsed_label: Label,
    remaining_label: Label,
    repeat_btn: Button,
    shuffle_btn: Button,
    volume_btn: Button,
    volume_scale: Scale,
    title_adjustment: Adjustment,
    marquee_state: Rc<RefCell<MarqueeState>>,
    current_track_id: Rc<RefCell<Option<String>>>,
}


impl PlayerBar {
    pub fn new(
        audio: Arc<AudioEngine>,
        on_toggle_play: impl Fn() + 'static,
        on_prev: impl Fn() + 'static,
        on_next: impl Fn() + 'static,
        on_toggle_repeat: impl Fn() + 'static,
        on_toggle_shuffle: impl Fn() + 'static,
        on_open_visualizer: impl Fn() + 'static,
        on_toggle_favorite: impl Fn(String) + 'static + Clone,
        on_measure_dr: impl Fn(String) + 'static + Clone,
    ) -> Self {
        // Outer floating deck container
        let outer_container = Box::new(Orientation::Horizontal, 0);
        outer_container.add_css_class("player-deck-container");
        outer_container.set_hexpand(true);

        // Inner floating deck card
        let deck = Box::new(Orientation::Horizontal, 16);
        deck.add_css_class("player-bar");
        deck.set_hexpand(true);

        // 1. Left metadata block
        let left_box = Box::new(Orientation::Horizontal, 12);
        left_box.set_hexpand(false);
        left_box.set_halign(gtk::Align::Start);
        left_box.set_valign(gtk::Align::Center);

        let cover_image = Picture::new();
        cover_image.set_size_request(58, 58);
        cover_image.set_can_shrink(true);
        cover_image.add_css_class("player-thumb");
        left_box.append(&cover_image);

        // Clicking artwork or track info opens the Visualizer
        let on_viz = on_open_visualizer;
        let cover_click = gtk::GestureClick::new();
        cover_click.connect_released(move |_, _, _, _| {
            on_viz();
        });
        left_box.add_controller(cover_click);
        left_box.set_cursor_from_name(Some("pointer"));

        let meta_vbox = Box::new(Orientation::Vertical, 2);
        meta_vbox.set_valign(gtk::Align::Center);

        // Smooth back-and-forth marquee scroller for track title
        let title_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_width(false)
            .width_request(210)
            .build();

        let title_label = Label::new(Some("No Track Playing"));
        title_label.add_css_class("player-title");
        title_label.set_halign(gtk::Align::Start);
        title_label.set_single_line_mode(true);
        title_scroll.set_child(Some(&title_label));
        meta_vbox.append(&title_scroll);

        let title_adj = title_scroll.hadjustment();
        let marquee_state = Rc::new(RefCell::new(MarqueeState::StartWait(40)));

        let hadj_timer = title_adj.clone();
        let marquee_timer = Rc::clone(&marquee_state);
        let scroll_weak = title_scroll.downgrade();
        glib::timeout_add_local(Duration::from_millis(40), move || {
            let Some(ts) = scroll_weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if !ts.is_mapped() {
                return glib::ControlFlow::Continue;
            }
            let upper = hadj_timer.upper();
            let page = hadj_timer.page_size();
            let max_scroll = (upper - page).max(0.0);
            if max_scroll <= 1.0 {
                if hadj_timer.value() != 0.0 {
                    hadj_timer.set_value(0.0);
                    *marquee_timer.borrow_mut() = MarqueeState::StartWait(40);
                }
                return glib::ControlFlow::Continue;
            }

            let mut state = marquee_timer.borrow_mut();
            match *state {
                MarqueeState::StartWait(n) => {
                    if hadj_timer.value() != 0.0 {
                        hadj_timer.set_value(0.0);
                    }
                    if n > 0 {
                        *state = MarqueeState::StartWait(n - 1);
                    } else {
                        *state = MarqueeState::ScrollForward;
                    }
                }
                MarqueeState::ScrollForward => {
                    let next = hadj_timer.value() + 0.6;
                    if next >= max_scroll {
                        hadj_timer.set_value(max_scroll);
                        *state = MarqueeState::EndWait(40);
                    } else {
                        hadj_timer.set_value(next);
                    }
                }
                MarqueeState::EndWait(n) => {
                    if n > 0 {
                        *state = MarqueeState::EndWait(n - 1);
                    } else {
                        *state = MarqueeState::ScrollBackward;
                    }
                }
                MarqueeState::ScrollBackward => {
                    let next = hadj_timer.value() - 0.6;
                    if next <= 0.0 {
                        hadj_timer.set_value(0.0);
                        *state = MarqueeState::StartWait(40);
                    } else {
                        hadj_timer.set_value(next);
                    }
                }
            }
            glib::ControlFlow::Continue
        });

        let current_track_id = Rc::new(RefCell::new(None::<String>));

        let sub_hbox = Box::new(Orientation::Horizontal, 8);
        let artist_label = Label::new(Some(""));
        artist_label.add_css_class("player-artist");
        artist_label.set_halign(gtk::Align::Start);
        artist_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        artist_label.set_max_width_chars(22);
        sub_hbox.append(&artist_label);

        let dr_badge = Button::with_label("DR");
        dr_badge.add_css_class("flat");
        dr_badge.add_css_class("dr-badge");
        dr_badge.set_visible(false);
        dr_badge.set_valign(gtk::Align::Center);
        dr_badge.set_cursor_from_name(Some("pointer"));
        let cur_id_dr = Rc::clone(&current_track_id);
        let on_dr_click = on_measure_dr.clone();
        dr_badge.connect_clicked(move |_| {
            if let Some(ref id) = *cur_id_dr.borrow() {
                on_dr_click(id.clone());
            }
        });
        sub_hbox.append(&dr_badge);

        let format_badge = Label::new(None);
        format_badge.add_css_class("format-badge");
        format_badge.set_visible(false);
        sub_hbox.append(&format_badge);

        meta_vbox.append(&sub_hbox);
        left_box.append(&meta_vbox);

        let fav_btn = Button::from_icon_name("non-starred-symbolic");
        fav_btn.add_css_class("flat");
        fav_btn.add_css_class("star-btn");
        fav_btn.set_tooltip_text(Some("Favorite"));
        fav_btn.set_valign(gtk::Align::Center);
        fav_btn.set_cursor_from_name(Some("pointer"));
        fav_btn.set_visible(false);

        let cur_id_clone = Rc::clone(&current_track_id);
        let on_fav = on_toggle_favorite.clone();
        fav_btn.connect_clicked(move |_| {
            if let Some(ref id) = *cur_id_clone.borrow() {
                on_fav(id.clone());
            }
        });
        left_box.append(&fav_btn);

        deck.append(&left_box);

        // 2. Center controls & waveform scrubber block
        let center_vbox = Box::new(Orientation::Vertical, 4);
        center_vbox.set_hexpand(true);
        center_vbox.set_halign(gtk::Align::Fill);
        center_vbox.set_valign(gtk::Align::Center);

        // Transport buttons
        let controls_hbox = Box::new(Orientation::Horizontal, 8);
        controls_hbox.set_halign(gtk::Align::Center);

        let shuffle_btn = Button::from_icon_name("media-playlist-shuffle-symbolic");
        shuffle_btn.add_css_class("transport-btn");
        shuffle_btn.set_tooltip_text(Some("Toggle Queue Shuffle (Z)"));
        shuffle_btn.connect_clicked(move |_| on_toggle_shuffle());
        controls_hbox.append(&shuffle_btn);

        let prev_btn = Button::from_icon_name("media-skip-backward-symbolic");
        prev_btn.add_css_class("transport-btn");
        prev_btn.set_tooltip_text(Some("Previous Track"));
        prev_btn.connect_clicked(move |_| on_prev());
        controls_hbox.append(&prev_btn);

        let play_pause_btn = Button::from_icon_name("media-playback-start-symbolic");
        play_pause_btn.add_css_class("transport-btn");
        play_pause_btn.add_css_class("play-pause");
        play_pause_btn.set_tooltip_text(Some("Play / Pause (Space)"));
        play_pause_btn.connect_clicked(move |_| on_toggle_play());
        controls_hbox.append(&play_pause_btn);

        let next_btn = Button::from_icon_name("media-skip-forward-symbolic");
        next_btn.add_css_class("transport-btn");
        next_btn.set_tooltip_text(Some("Next Track"));
        next_btn.connect_clicked(move |_| on_next());
        controls_hbox.append(&next_btn);

        let repeat_btn = Button::from_icon_name("media-playlist-repeat-symbolic");
        repeat_btn.add_css_class("transport-btn");
        repeat_btn.set_tooltip_text(Some("Cycle Repeat Mode (R)"));
        repeat_btn.connect_clicked(move |_| on_toggle_repeat());
        controls_hbox.append(&repeat_btn);

        center_vbox.append(&controls_hbox);

        // Scrubber Row: 00:00 [ Waveform ] -00:00
        let scrubber_hbox = Box::new(Orientation::Horizontal, 10);
        scrubber_hbox.set_hexpand(true);
        scrubber_hbox.set_valign(gtk::Align::Center);

        let elapsed_label = Label::new(Some("00:00"));
        elapsed_label.add_css_class("time-readout");
        scrubber_hbox.append(&elapsed_label);

        let waveform_widget = WaveformWidget::new(Arc::clone(&audio));
        waveform_widget.widget().set_hexpand(true);
        scrubber_hbox.append(waveform_widget.widget());

        let remaining_label = Label::new(Some("-00:00"));
        remaining_label.add_css_class("time-readout");
        scrubber_hbox.append(&remaining_label);

        center_vbox.append(&scrubber_hbox);
        deck.append(&center_vbox);

        // 3. Right deck: Volume slider & Visualizer switch
        let right_box = Box::new(Orientation::Horizontal, 8);
        right_box.set_hexpand(false);
        right_box.set_halign(gtk::Align::End);
        right_box.set_valign(gtk::Align::Center);

        let volume_btn = Button::from_icon_name("audio-volume-high-symbolic");
        volume_btn.add_css_class("flat");
        volume_btn.set_tooltip_text(Some("Mute / Unmute (M)"));

        let audio_mute = Arc::clone(&audio);
        let is_muted = Rc::new(RefCell::new(false));
        let prev_vol = Rc::new(RefCell::new(0.8f32));

        let volume_scale = Scale::with_range(Orientation::Horizontal, 0.0, 1.5, 0.05);
        volume_scale.set_value(audio.volume() as f64);
        volume_scale.set_size_request(85, -1);
        volume_scale.set_tooltip_text(Some("Volume (Boost up to 150%)"));

        let audio_vol = Arc::clone(&audio);
        volume_scale.connect_value_changed(move |scale| {
            let v = scale.value() as f32;
            audio_vol.set_volume(v);
        });

        let vol_btn_clone = volume_btn.clone();
        let scale_clone = volume_scale.clone();
        let is_muted_clone = Rc::clone(&is_muted);
        let prev_vol_clone = Rc::clone(&prev_vol);
        volume_btn.connect_clicked(move |_| {
            let mut muted = is_muted_clone.borrow_mut();
            if *muted {
                *muted = false;
                let restored = *prev_vol_clone.borrow();
                audio_mute.set_volume(restored);
                scale_clone.set_value(restored as f64);
                vol_btn_clone.set_icon_name("audio-volume-high-symbolic");
            } else {
                *muted = true;
                *prev_vol_clone.borrow_mut() = audio_mute.volume();
                audio_mute.set_volume(0.0);
                scale_clone.set_value(0.0);
                vol_btn_clone.set_icon_name("audio-volume-muted-symbolic");
            }
        });

        right_box.append(&volume_btn);
        right_box.append(&volume_scale);

        deck.append(&right_box);
        outer_container.append(&deck);

        // 200ms ticker for scrubber times and play/pause icon (mutates widgets only when values change)
        let audio_poll = Arc::clone(&audio);
        let el_weak = elapsed_label.downgrade();
        let rem_weak = remaining_label.downgrade();
        let play_weak = play_pause_btn.downgrade();
        let last_elapsed = std::cell::Cell::new(u64::MAX);
        let last_total = std::cell::Cell::new(u64::MAX);
        let last_playing = std::cell::Cell::new(None::<bool>);
        glib::timeout_add_local(Duration::from_millis(200), move || {
            if let (Some(el_lbl), Some(rem_lbl), Some(p_btn)) =
                (el_weak.upgrade(), rem_weak.upgrade(), play_weak.upgrade())
            {
                let elapsed = audio_poll.elapsed().as_secs();
                let total = audio_poll.total_duration_secs();

                if elapsed != last_elapsed.get() || total != last_total.get() {
                    last_elapsed.set(elapsed);
                    last_total.set(total);

                    let el_min = elapsed / 60;
                    let el_sec = elapsed % 60;
                    el_lbl.set_text(&format!("{:02}:{:02}", el_min, el_sec));

                    if total >= elapsed {
                        let rem = total - elapsed;
                        let rem_min = rem / 60;
                        let rem_sec = rem % 60;
                        rem_lbl.set_text(&format!("-{:02}:{:02}", rem_min, rem_sec));
                    } else {
                        let tot_min = total / 60;
                        let tot_sec = total % 60;
                        rem_lbl.set_text(&format!("{:02}:{:02}", tot_min, tot_sec));
                    }
                }

                let is_playing = audio_poll.state() == PlaybackState::Playing;
                if last_playing.get() != Some(is_playing) {
                    last_playing.set(Some(is_playing));
                    if is_playing {
                        p_btn.set_icon_name("media-playback-pause-symbolic");
                    } else {
                        p_btn.set_icon_name("media-playback-start-symbolic");
                    }
                }
                glib::ControlFlow::Continue
            } else {
                glib::ControlFlow::Break
            }
        });

        Self {
            container: outer_container,
            cover_image,
            title_label,
            artist_label,
            format_badge,
            dr_badge,
            fav_btn,
            play_pause_btn,
            elapsed_label,
            remaining_label,
            repeat_btn,
            shuffle_btn,
            volume_btn,
            volume_scale,
            title_adjustment: title_adj,
            marquee_state,
            current_track_id,
        }
    }

    pub fn widget(&self) -> &Box {
        &self.container
    }

    pub fn set_favorite(&self, is_favorite: bool) {
        if is_favorite {
            self.fav_btn.set_icon_name("starred-symbolic");
            self.fav_btn.add_css_class("active");
            self.fav_btn.add_css_class("star-active");
            self.fav_btn.set_tooltip_text(Some("Remove Favorite"));
        } else {
            self.fav_btn.set_icon_name("non-starred-symbolic");
            self.fav_btn.remove_css_class("active");
            self.fav_btn.remove_css_class("star-active");
            self.fav_btn.set_tooltip_text(Some("Favorite"));
        }
    }

    pub fn update_track(&self, track: Option<&Track>, is_favorite: bool) {
        self.title_adjustment.set_value(0.0);
        *self.marquee_state.borrow_mut() = MarqueeState::StartWait(40);
        *self.current_track_id.borrow_mut() = track.map(|t| t.id.clone());

        if let Some(t) = track {
            self.title_label.set_text(t.display_title());
            self.artist_label.set_text(t.display_artist());
            self.format_badge.set_visible(true);
            self.fav_btn.set_visible(true);
            self.set_favorite(is_favorite);

            if let Some(tier) = t.dsd_tier_label() {
                self.format_badge.set_text(tier);
                self.format_badge.remove_css_class("lossy");
                self.format_badge.add_css_class("dsd");
            } else {
                self.format_badge.set_text(&t.format.to_uppercase());
                self.format_badge.remove_css_class("dsd");
                if t.is_lossless() {
                    self.format_badge.remove_css_class("lossy");
                } else {
                    self.format_badge.add_css_class("lossy");
                }
            }

            ArtworkManager::load_into_picture_async(&self.cover_image, t, 58, 58, true);

            if let Some(dr) = t.dynamic_range {
                self.update_dr(Some(&crate::audio::dynamic_range::DynamicRangeResult::simple(dr)), false);
            } else {
                self.update_dr(None, false);
            }
        } else {
            self.title_label.set_text("No Track Playing");
            self.artist_label.set_text("");
            self.format_badge.set_visible(false);
            self.dr_badge.set_visible(false);
            self.fav_btn.set_visible(false);
            self.cover_image.set_paintable(None::<&gdk4::Texture>);
        }
    }

    pub fn update_dr(&self, result: Option<&crate::audio::dynamic_range::DynamicRangeResult>, is_calculating: bool) {
        self.dr_badge.remove_css_class("dr-audiophile");
        self.dr_badge.remove_css_class("dr-great");
        self.dr_badge.remove_css_class("dr-moderate");
        self.dr_badge.remove_css_class("dr-compressed");
        self.dr_badge.remove_css_class("dr-severe");
        self.dr_badge.remove_css_class("dr-calculating");

        if is_calculating {
            self.dr_badge.set_label("DR…");
            self.dr_badge.add_css_class("dr-calculating");
            self.dr_badge.set_tooltip_text(Some("Dynamic Range: Measuring…\nAnalyzing audio stream (Peak vs RMS energy)."));
            self.dr_badge.set_visible(true);
        } else if let Some(res) = result {
            self.dr_badge.set_label(&res.display_label());
            self.dr_badge.add_css_class(res.rating_category().css_class());
            self.dr_badge.set_tooltip_text(Some(&res.tooltip_text()));
            self.dr_badge.set_visible(true);
        } else {
            self.dr_badge.set_label("DR");
            self.dr_badge.set_tooltip_text(Some("Dynamic Range: Not Measured Yet\nStandard: Pleasurize TT DR Meter\n\nClick to measure Dynamic Range on demand."));
            self.dr_badge.set_visible(self.current_track_id.borrow().is_some());
        }
    }

    pub fn update_repeat(&self, mode: RepeatMode) {
        match mode {
            RepeatMode::Off => {
                self.repeat_btn.set_icon_name("media-playlist-repeat-symbolic");
                self.repeat_btn.remove_css_class("active");
            }
            RepeatMode::All => {
                self.repeat_btn.set_icon_name("media-playlist-repeat-symbolic");
                self.repeat_btn.add_css_class("active");
            }
            RepeatMode::Track => {
                self.repeat_btn.set_icon_name("media-playlist-repeat-song-symbolic");
                self.repeat_btn.add_css_class("active");
            }
        }
    }

    pub fn update_shuffle(&self, active: bool) {
        if active {
            self.shuffle_btn.add_css_class("active");
        } else {
            self.shuffle_btn.remove_css_class("active");
        }
    }
}
