use crate::audio::AudioEngine;
use crate::library::track::Track;
use crate::lyrics::client::LyricsClient;
use crate::lyrics::lrc::SyncedLyrics;
use crate::ui::artwork::ArtworkManager;
use crate::ui::spectrum_widget::SpectrumWidget;
use gtk::prelude::*;
use gtk::{
    ApplicationWindow, Box, Button, GestureClick, Image, Label, Orientation, Picture, Scale,
    ScrolledWindow, Window,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LyricsUiState {
    Idle,
    Loading,
    Loaded,
    Instrumental,
    Unavailable,
}

#[allow(dead_code)]
pub struct NowPlayingView {
    container: ScrolledWindow,
    cover_image: Picture,
    title_label: Label,
    artist_label: Label,
    album_label: Label,
    format_badge: Label,
    dr_badge: Button,
    sample_rate_badge: Label,
    prev5_label: Label,
    prev4_label: Label,
    prev3_label: Label,
    prev2_label: Label,
    prev1_label: Label,
    curr_label: Label,
    next1_label: Label,
    next2_label: Label,
    next3_label: Label,
    next4_label: Label,
    next5_label: Label,
    instrumental_label: Label,
    scale_slider: Scale,
    lyrics_header_box: Box,
    lyrics_card: Box,
    spec_head_box: Box,
    spectrum_card: Box,
    current_track: Rc<RefCell<Option<Track>>>,
    synced_lyrics: Rc<RefCell<Option<SyncedLyrics>>>,
    lyrics_state: Rc<Cell<LyricsUiState>>,
    lyrics_epoch: Rc<Cell<u64>>,
    is_viz_active: Rc<RefCell<bool>>,
}

impl NowPlayingView {
    pub fn new(
        audio: Arc<AudioEngine>,
        parent_window: &ApplicationWindow,
        on_measure_dr: impl Fn(String) + 'static + Clone,
    ) -> Self {
        let scroll_container = ScrolledWindow::new();
        scroll_container.set_vexpand(true);
        scroll_container.set_hexpand(true);
        scroll_container.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

        let main_vbox = Box::new(Orientation::Vertical, 16);
        main_vbox.set_vexpand(true);
        main_vbox.set_hexpand(true);
        main_vbox.set_margin_start(24);
        main_vbox.set_margin_end(24);
        main_vbox.set_margin_top(20);
        main_vbox.set_margin_bottom(20);

        // 1. TOP ROW: Hero Track Header (Artwork ~200x200 + Expanded Metadata + Right View Pills)
        let top_hbox = Box::new(Orientation::Horizontal, 20);
        top_hbox.set_valign(gtk::Align::Center);
        top_hbox.set_hexpand(true);

        // Artwork (200x200 rounded thumbnail with zoom on click - double the previous 100x100 size)
        let cover_image = Picture::new();
        cover_image.set_size_request(200, 200);
        cover_image.set_can_shrink(true);
        cover_image.add_css_class("album-card-thumb");

        let parent_clone = parent_window.clone();
        let current_track = Rc::new(RefCell::new(None::<Track>));
        let cur_track_zoom_clone = Rc::clone(&current_track);

        let cover_gesture = GestureClick::new();
        cover_gesture.connect_pressed(move |_g, _n, _x, _y| {
            if let Some(ref t) = *cur_track_zoom_clone.borrow() {
                Self::open_artwork_zoom_modal(&parent_clone, t);
            }
        });
        cover_image.add_controller(cover_gesture);
        cover_image.set_cursor_from_name(Some("pointer"));
        top_hbox.append(&cover_image);

        // Metadata VBox (Prominently enlarged song title and track information)
        let meta_vbox = Box::new(Orientation::Vertical, 6);
        meta_vbox.set_valign(gtk::Align::Center);
        meta_vbox.set_hexpand(true);

        let title_label = Label::new(Some("No Track Playing"));
        title_label.add_css_class("hero-track-title");
        title_label.set_halign(gtk::Align::Start);
        title_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        meta_vbox.append(&title_label);

        let artist_label = Label::new(Some(""));
        artist_label.add_css_class("hero-track-artist");
        artist_label.set_halign(gtk::Align::Start);
        artist_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        meta_vbox.append(&artist_label);

        let album_label = Label::new(Some(""));
        album_label.add_css_class("hero-track-album");
        album_label.set_halign(gtk::Align::Start);
        album_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        meta_vbox.append(&album_label);

        let badges_hbox = Box::new(Orientation::Horizontal, 8);
        badges_hbox.set_margin_top(4);

        let dr_badge = Button::with_label("DR");
        dr_badge.add_css_class("flat");
        dr_badge.add_css_class("dr-badge");
        dr_badge.set_visible(false);
        dr_badge.set_valign(gtk::Align::Center);
        dr_badge.set_cursor_from_name(Some("pointer"));

        let cur_track_dr = Rc::clone(&current_track);
        let on_dr_click = on_measure_dr.clone();
        dr_badge.connect_clicked(move |_| {
            if let Some(ref t) = *cur_track_dr.borrow() {
                on_dr_click(t.id.clone());
            }
        });
        badges_hbox.append(&dr_badge);

        let format_badge = Label::new(None);
        format_badge.add_css_class("format-badge");
        format_badge.set_visible(false);
        badges_hbox.append(&format_badge);

        let sample_rate_badge = Label::new(None);
        sample_rate_badge.add_css_class("time-readout");
        sample_rate_badge.set_visible(false);
        badges_hbox.append(&sample_rate_badge);

        meta_vbox.append(&badges_hbox);
        top_hbox.append(&meta_vbox);

        // Right toggles: [💬 Lyrics] [📊 Visualizer]
        let toggles_hbox = Box::new(Orientation::Horizontal, 8);
        toggles_hbox.set_valign(gtk::Align::Start);

        let lyrics_toggle_btn = Button::new();
        let l_box = Box::new(Orientation::Horizontal, 6);
        let l_icon = Image::from_icon_name("format-justify-left-symbolic");
        l_box.append(&l_icon);
        let l_lbl = Label::new(Some("Lyrics"));
        l_box.append(&l_lbl);
        lyrics_toggle_btn.set_child(Some(&l_box));
        lyrics_toggle_btn.add_css_class("capsule");
        lyrics_toggle_btn.add_css_class("accent");
        toggles_hbox.append(&lyrics_toggle_btn);

        let viz_toggle_btn = Button::new();
        let v_box = Box::new(Orientation::Horizontal, 6);
        let v_icon = Image::from_icon_name("utilities-system-monitor-symbolic");
        v_box.append(&v_icon);
        let v_lbl = Label::new(Some("Visualizer"));
        v_box.append(&v_lbl);
        viz_toggle_btn.set_child(Some(&v_box));
        viz_toggle_btn.add_css_class("capsule");
        viz_toggle_btn.add_css_class("accent");
        toggles_hbox.append(&viz_toggle_btn);

        top_hbox.append(&toggles_hbox);
        main_vbox.append(&top_hbox);

        // 2. LYRICS SECTION
        // Heading box placed OUTSIDE the card, with text size slider
        let lyrics_header_box = Box::new(Orientation::Horizontal, 8);
        lyrics_header_box.set_valign(gtk::Align::Center);
        lyrics_header_box.set_margin_top(12);
        lyrics_header_box.set_margin_bottom(4);

        let lyrics_head_icon = Image::from_icon_name("format-justify-left-symbolic");
        lyrics_head_icon.set_pixel_size(14);
        lyrics_head_icon.set_valign(gtk::Align::Center);
        lyrics_header_box.append(&lyrics_head_icon);

        let lyrics_heading = Label::new(Some("SYNCHRONIZED LYRICS"));
        lyrics_heading.add_css_class("viz-section-heading");
        lyrics_heading.set_valign(gtk::Align::Center);
        lyrics_heading.set_halign(gtk::Align::Start);
        lyrics_header_box.append(&lyrics_heading);

        let lyr_spacer = Box::new(Orientation::Horizontal, 0);
        lyr_spacer.set_hexpand(true);
        lyrics_header_box.append(&lyr_spacer);

        // Font scale: small A ──●── large bold A (intuitive size indicators)
        let small_a = Label::new(None);
        small_a.set_markup("<span font='10px' color='#7a88cf'>A</span>");
        small_a.set_valign(gtk::Align::Center);
        lyrics_header_box.append(&small_a);

        let scale_slider = Scale::with_range(Orientation::Horizontal, 0.75, 2.2, 0.05);
        scale_slider.set_value(1.0);
        scale_slider.set_size_request(90, -1);
        scale_slider.set_valign(gtk::Align::Center);
        scale_slider.set_tooltip_text(Some("Adjust lyrics font size"));
        lyrics_header_box.append(&scale_slider);

        let big_a = Label::new(None);
        big_a.set_markup("<span font='17px' weight='bold' color='#c0caf5'>A</span>");
        big_a.set_valign(gtk::Align::Center);
        lyrics_header_box.append(&big_a);

        main_vbox.append(&lyrics_header_box);

        // Lyrics Card
        let lyrics_card = Box::new(Orientation::Vertical, 6);
        lyrics_card.add_css_class("lyrics-card");
        lyrics_card.set_hexpand(true);

        // Dynamic text size CSS provider (priority 800)
        let lyr_css_provider = gtk::CssProvider::new();
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &lyr_css_provider,
                gtk::STYLE_PROVIDER_PRIORITY_USER + 50,
            );
        }
        scale_slider.connect_value_changed(move |sl| {
            let val = sl.value();
            let base = 14.0 * val;
            let active = 20.0 * val;
            let far = 12.0 * val;
            let css = format!(
                ".lyric-line {{ font-size: {:.1}px; }} .lyric-line.active {{ font-size: {:.1}px; }} .lyric-line.far {{ font-size: {:.1}px; }}",
                base, active, far
            );
            lyr_css_provider.load_from_string(&css);
        });

        // Lyrics lines container (11 lines total for expanded mode; 5 in compact mode)
        let lyrics_content = Box::new(Orientation::Vertical, 4);
        lyrics_content.set_margin_top(8);
        lyrics_content.set_margin_bottom(8);
        lyrics_content.set_hexpand(true);

        let make_lyric_line = |initial: Option<&str>, extra_class: Option<&str>, visible: bool| {
            let lbl = Label::new(initial);
            lbl.add_css_class("lyric-line");
            if let Some(cls) = extra_class {
                lbl.add_css_class(cls);
            }
            lbl.set_halign(gtk::Align::Fill);
            lbl.set_hexpand(true);
            lbl.set_xalign(0.5);
            lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
            lbl.set_single_line_mode(true);
            lbl.set_visible(visible);
            lbl
        };

        let prev5_label = make_lyric_line(None, Some("far"), false);
        lyrics_content.append(&prev5_label);

        let prev4_label = make_lyric_line(None, Some("far"), false);
        lyrics_content.append(&prev4_label);

        let prev3_label = make_lyric_line(None, Some("far"), false);
        lyrics_content.append(&prev3_label);

        let prev2_label = make_lyric_line(None, None, true);
        lyrics_content.append(&prev2_label);

        let prev1_label = make_lyric_line(None, Some("near"), true);
        lyrics_content.append(&prev1_label);

        let curr_label = make_lyric_line(Some("♪ ♪ ♪"), Some("active"), true);
        lyrics_content.append(&curr_label);

        let instrumental_label = Label::new(Some("♪ Instrumental Break ♪"));
        instrumental_label.add_css_class("instrumental-badge");
        instrumental_label.set_halign(gtk::Align::Center);
        instrumental_label.set_opacity(0.0);
        lyrics_content.append(&instrumental_label);

        let next1_label = make_lyric_line(None, Some("near"), true);
        lyrics_content.append(&next1_label);

        let next2_label = make_lyric_line(None, None, true);
        lyrics_content.append(&next2_label);

        let next3_label = make_lyric_line(None, Some("far"), false);
        lyrics_content.append(&next3_label);

        let next4_label = make_lyric_line(None, Some("far"), false);
        lyrics_content.append(&next4_label);

        let next5_label = make_lyric_line(None, Some("far"), false);
        lyrics_content.append(&next5_label);

        lyrics_card.append(&lyrics_content);
        main_vbox.append(&lyrics_card);

        // 3. SPECTRUM BARS SECTION
        // Heading box placed OUTSIDE the card
        let spec_head_box = Box::new(Orientation::Horizontal, 8);
        spec_head_box.set_valign(gtk::Align::Center);
        spec_head_box.set_margin_top(14);
        spec_head_box.set_margin_bottom(4);

        let spec_icon = Image::from_icon_name("utilities-system-monitor-symbolic");
        spec_icon.set_pixel_size(14);
        spec_icon.set_valign(gtk::Align::Center);
        spec_head_box.append(&spec_icon);

        let spec_heading = Label::new(Some("REAL-TIME FFT SPECTRUM BARS"));
        spec_heading.add_css_class("viz-section-heading");
        spec_heading.set_valign(gtk::Align::Center);
        spec_heading.set_halign(gtk::Align::Start);
        spec_head_box.append(&spec_heading);

        main_vbox.append(&spec_head_box);

        // Spectrum Analyzer Card
        let spectrum_card = Box::new(Orientation::Vertical, 8);
        spectrum_card.add_css_class("spectrum-card");
        spectrum_card.set_hexpand(true);
        spectrum_card.set_vexpand(true);

        let spectrum_widget = SpectrumWidget::new(Arc::clone(&audio));
        spectrum_card.append(spectrum_widget.widget());

        main_vbox.append(&spectrum_card);
        scroll_container.set_child(Some(&main_vbox));

        // Visualizer active state tracker
        let is_viz_active = Rc::new(RefCell::new(true));

        // Connect toggle pills to show/hide cards and adjust expansion & line count
        let l_head_clone = lyrics_header_box.clone();
        let l_card_clone = lyrics_card.clone();
        let s_card_clone1 = spectrum_card.clone();
        lyrics_toggle_btn.connect_clicked(move |btn| {
            let vis = !l_card_clone.is_visible();
            l_card_clone.set_visible(vis);
            l_head_clone.set_visible(vis);
            if vis {
                btn.add_css_class("accent");
            } else {
                btn.remove_css_class("accent");
                s_card_clone1.set_vexpand(true);
            }
        });

        let s_head_clone = spec_head_box.clone();
        let s_card_clone = spectrum_card.clone();
        let l_card_clone2 = lyrics_card.clone();
        let is_viz_clone = Rc::clone(&is_viz_active);
        let p5_c = prev5_label.clone();
        let p4_c = prev4_label.clone();
        let p3_c = prev3_label.clone();
        let n3_c = next3_label.clone();
        let n4_c = next4_label.clone();
        let n5_c = next5_label.clone();

        viz_toggle_btn.connect_clicked(move |btn| {
            let mut active = is_viz_clone.borrow_mut();
            *active = !*active;
            let vis = *active;
            s_head_clone.set_visible(vis);
            s_card_clone.set_visible(vis);

            if vis {
                btn.add_css_class("accent");
                s_card_clone.set_vexpand(true);
                l_card_clone2.set_vexpand(false);
                // Compact mode: hide extended lines
                p5_c.set_visible(false);
                p4_c.set_visible(false);
                p3_c.set_visible(false);
                n3_c.set_visible(false);
                n4_c.set_visible(false);
                n5_c.set_visible(false);
            } else {
                btn.remove_css_class("accent");
                // Expanded mode: lyrics takes entire remaining height with all 11 lines
                l_card_clone2.set_vexpand(true);
                p5_c.set_visible(true);
                p4_c.set_visible(true);
                p3_c.set_visible(true);
                n3_c.set_visible(true);
                n4_c.set_visible(true);
                n5_c.set_visible(true);
            }
        });

        let synced_lyrics = Rc::new(RefCell::new(None::<SyncedLyrics>));
        let lyrics_state = Rc::new(Cell::new(LyricsUiState::Idle));
        let lyrics_epoch = Rc::new(Cell::new(1u64));

        // Connect lyrics ticker (20 FPS update, idle when unmapped and deduplicated per active line)
        let audio_poll = Arc::clone(&audio);
        let lyrics_rc = Rc::clone(&synced_lyrics);
        let state_poll = Rc::clone(&lyrics_state);
        let epoch_poll = Rc::clone(&lyrics_epoch);
        let is_viz_poll = Rc::clone(&is_viz_active);
        let scroll_weak = scroll_container.downgrade();
        let lcard_weak = lyrics_card.downgrade();

        let p5_weak = prev5_label.downgrade();
        let p4_weak = prev4_label.downgrade();
        let p3_weak = prev3_label.downgrade();
        let p2_weak = prev2_label.downgrade();
        let p1_weak = prev1_label.downgrade();
        let c_weak = curr_label.downgrade();
        let n1_weak = next1_label.downgrade();
        let n2_weak = next2_label.downgrade();
        let n3_weak = next3_label.downgrade();
        let n4_weak = next4_label.downgrade();
        let n5_weak = next5_label.downgrade();
        let inst_weak = instrumental_label.downgrade();

        // (epoch, ui_state, curr_ptr, is_gap, viz_active)
        let last_rendered: Cell<(u64, LyricsUiState, usize, bool, bool)> =
            Cell::new((0, LyricsUiState::Idle, usize::MAX, false, true));

        glib::timeout_add_local(Duration::from_millis(50), move || {
            let (Some(sc), Some(lc)) = (scroll_weak.upgrade(), lcard_weak.upgrade()) else {
                return glib::ControlFlow::Break;
            };
            if !sc.is_mapped() || !lc.is_visible() {
                return glib::ControlFlow::Continue;
            }

            if let (
                Some(p5),
                Some(p4),
                Some(p3),
                Some(p2),
                Some(p1),
                Some(c),
                Some(n1),
                Some(n2),
                Some(n3),
                Some(n4),
                Some(n5),
                Some(inst),
            ) = (
                p5_weak.upgrade(),
                p4_weak.upgrade(),
                p3_weak.upgrade(),
                p2_weak.upgrade(),
                p1_weak.upgrade(),
                c_weak.upgrade(),
                n1_weak.upgrade(),
                n2_weak.upgrade(),
                n3_weak.upgrade(),
                n4_weak.upgrade(),
                n5_weak.upgrade(),
                inst_weak.upgrade(),
            ) {
                let epoch = epoch_poll.get();
                let ui_state = state_poll.get();
                let viz_active = *is_viz_poll.borrow();

                if let Some(ref lyrics) = *lyrics_rc.borrow() {
                    let elapsed = audio_poll.elapsed();

                    if !viz_active {
                        let window11 = lyrics.get_window_11(elapsed);
                        let curr_ptr = window11
                            .curr
                            .map(|l| l as *const _ as usize)
                            .unwrap_or(0);
                        let state_key = (
                            epoch,
                            LyricsUiState::Loaded,
                            curr_ptr,
                            window11.is_instrumental_gap,
                            viz_active,
                        );
                        if last_rendered.get() != state_key {
                            last_rendered.set(state_key);
                            p5.set_text(window11.prev5.map(|l| l.text.as_str()).unwrap_or(""));
                            p4.set_text(window11.prev4.map(|l| l.text.as_str()).unwrap_or(""));
                            p3.set_text(window11.prev3.map(|l| l.text.as_str()).unwrap_or(""));
                            p2.set_text(window11.prev2.map(|l| l.text.as_str()).unwrap_or(""));
                            p1.set_text(window11.prev1.map(|l| l.text.as_str()).unwrap_or(""));
                            c.set_text(window11.curr.map(|l| l.text.as_str()).unwrap_or("♪ ♪ ♪"));
                            n1.set_text(window11.next1.map(|l| l.text.as_str()).unwrap_or(""));
                            n2.set_text(window11.next2.map(|l| l.text.as_str()).unwrap_or(""));
                            n3.set_text(window11.next3.map(|l| l.text.as_str()).unwrap_or(""));
                            n4.set_text(window11.next4.map(|l| l.text.as_str()).unwrap_or(""));
                            n5.set_text(window11.next5.map(|l| l.text.as_str()).unwrap_or(""));

                            inst.set_opacity(if window11.is_instrumental_gap { 1.0 } else { 0.0 });
                        }
                    } else {
                        let window = lyrics.get_window_5(elapsed);
                        let curr_ptr = window
                            .curr
                            .map(|l| l as *const _ as usize)
                            .unwrap_or(0);
                        let state_key = (
                            epoch,
                            LyricsUiState::Loaded,
                            curr_ptr,
                            window.is_instrumental_gap,
                            viz_active,
                        );
                        if last_rendered.get() != state_key {
                            last_rendered.set(state_key);
                            p2.set_text(window.prev2.map(|l| l.text.as_str()).unwrap_or(""));
                            p1.set_text(window.prev1.map(|l| l.text.as_str()).unwrap_or(""));
                            c.set_text(window.curr.map(|l| l.text.as_str()).unwrap_or("♪ ♪ ♪"));
                            n1.set_text(window.next1.map(|l| l.text.as_str()).unwrap_or(""));
                            n2.set_text(window.next2.map(|l| l.text.as_str()).unwrap_or(""));

                            inst.set_opacity(if window.is_instrumental_gap { 1.0 } else { 0.0 });
                        }
                    }
                } else {
                    let state_key = (epoch, ui_state, 0, false, viz_active);
                    if last_rendered.get() != state_key {
                        last_rendered.set(state_key);
                        p5.set_text("");
                        p4.set_text("");
                        p3.set_text("");
                        p2.set_text("");
                        p1.set_text("");
                        c.set_text(match ui_state {
                            LyricsUiState::Loading => "Loading lyrics…",
                            LyricsUiState::Instrumental => "♪ Instrumental ♪",
                            LyricsUiState::Idle
                            | LyricsUiState::Loaded
                            | LyricsUiState::Unavailable => "♪ ♪ ♪",
                        });
                        n1.set_text("");
                        n2.set_text("");
                        n3.set_text("");
                        n4.set_text("");
                        n5.set_text("");
                        inst.set_opacity(0.0);
                    }
                }
                glib::ControlFlow::Continue
            } else {
                glib::ControlFlow::Break
            }
        });

        Self {
            container: scroll_container,
            cover_image,
            title_label,
            artist_label,
            album_label,
            format_badge,
            dr_badge,
            sample_rate_badge,
            prev5_label,
            prev4_label,
            prev3_label,
            prev2_label,
            prev1_label,
            curr_label,
            next1_label,
            next2_label,
            next3_label,
            next4_label,
            next5_label,
            instrumental_label,
            scale_slider,
            lyrics_header_box,
            lyrics_card,
            spec_head_box,
            spectrum_card,
            current_track,
            synced_lyrics,
            lyrics_state,
            lyrics_epoch,
            is_viz_active,
        }
    }

    pub fn widget(&self) -> &ScrolledWindow {
        &self.container
    }

    pub fn update_track(&self, track: Option<&Track>) {
        *self.current_track.borrow_mut() = track.cloned();

        if let Some(t) = track {
            self.title_label.set_text(t.display_title());
            self.artist_label.set_text(t.display_artist());
            let album_str = if let Some(year) = t.formatted_year() {
                format!("{} ({})", t.display_album(), year)
            } else {
                t.display_album().to_string()
            };
            self.album_label.set_text(&album_str);

            self.format_badge.set_visible(true);
            if let Some(tier) = t.dsd_tier_label() {
                self.format_badge.set_text(tier);
                self.format_badge.remove_css_class("lossy");
                self.format_badge.add_css_class("dsd");
            } else if t.is_lossless() {
                self.format_badge.set_text(&t.format.to_uppercase());
                self.format_badge.remove_css_class("lossy");
                self.format_badge.remove_css_class("dsd");
            } else {
                self.format_badge.set_text(&t.format.to_uppercase());
                self.format_badge.add_css_class("lossy");
                self.format_badge.remove_css_class("dsd");
            }

            let quality_desc = t.short_quality_description().unwrap_or_else(|| {
                t.formatted_sample_rate().unwrap_or_default()
            });
            if !quality_desc.is_empty() {
                self.sample_rate_badge.set_text(&quality_desc);
                self.sample_rate_badge.set_visible(true);
            } else {
                self.sample_rate_badge.set_visible(false);
            }

            // Load high-resolution 200x200 artwork asynchronously
            ArtworkManager::load_into_picture_async(&self.cover_image, t, 200, 200, true);

            // Load lyrics
            self.load_lyrics_for_track(t);

            if let Some(dr) = t.dynamic_range {
                self.update_dr(Some(&crate::audio::dynamic_range::DynamicRangeResult::simple(dr)), false);
            } else {
                self.update_dr(None, false);
            }
        } else {
            self.title_label.set_text("No Track Playing");
            self.artist_label.set_text("");
            self.album_label.set_text("");
            self.format_badge.set_visible(false);
            self.dr_badge.set_visible(false);
            self.sample_rate_badge.set_visible(false);
            self.cover_image.set_paintable(None::<&gdk4::Texture>);
            *self.synced_lyrics.borrow_mut() = None;
            self.lyrics_state.set(LyricsUiState::Idle);
            self.lyrics_epoch.set(self.lyrics_epoch.get().wrapping_add(1));
            self.curr_label.set_text("♪ ♪ ♪");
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
            self.dr_badge.set_visible(self.current_track.borrow().is_some());
        }
    }

    fn load_lyrics_for_track(&self, track: &Track) {
        *self.synced_lyrics.borrow_mut() = None;
        self.lyrics_state.set(LyricsUiState::Loading);
        self.lyrics_epoch.set(self.lyrics_epoch.get().wrapping_add(1));

        let expected_id = track.id.clone();
        let track_path = track.path.clone();
        let artist = track.artist.clone();
        let title = track.title.clone();
        let album = track.album.clone();
        let duration_secs = track.duration_secs;

        let lyrics_cell = Rc::clone(&self.synced_lyrics);
        let state_cell = Rc::clone(&self.lyrics_state);
        let epoch_cell = Rc::clone(&self.lyrics_epoch);
        let cur_track_cell = Rc::clone(&self.current_track);

        crate::ui::artwork::spawn_blocking_ui(
            move || -> (Option<SyncedLyrics>, LyricsUiState) {
                use crate::lyrics::client::FetchResult;

                // 1. Try local .lrc sidecar
                if let Some(FetchResult::Found(content)) =
                    LyricsClient::check_local_file(&track_path)
                {
                    if let Some(synced) = SyncedLyrics::from_lrc(&content) {
                        return (Some(synced), LyricsUiState::Loaded);
                    }
                }

                // 2. Check local NVMe disk cache (~/.cache/omaflac/lyrics/)
                if let Some(cached) = LyricsClient::read_cache(&artist, &title) {
                    return match cached {
                        FetchResult::Found(content) => match SyncedLyrics::from_lrc(&content) {
                            Some(synced) => (Some(synced), LyricsUiState::Loaded),
                            None => (None, LyricsUiState::Unavailable),
                        },
                        FetchResult::Instrumental => (None, LyricsUiState::Instrumental),
                        FetchResult::NotFound | FetchResult::TransientError => {
                            (None, LyricsUiState::Unavailable)
                        }
                    };
                }

                // 3. Check embedded LRC tags inside the audio file
                if let Some(FetchResult::Found(content)) =
                    LyricsClient::check_embedded_lyrics(&track_path)
                {
                    if let Some(synced) = SyncedLyrics::from_lrc(&content) {
                        LyricsClient::write_cache(&artist, &title, &FetchResult::Found(content));
                        return (Some(synced), LyricsUiState::Loaded);
                    }
                }

                // 4. Remote fetch (LRCLIB primary -> NetEase synced LRC automatic failover)
                let res = LyricsClient::fetch_remote(&artist, &title, &album, duration_secs);
                LyricsClient::write_cache(&artist, &title, &res);
                match res {
                    FetchResult::Found(content) => match SyncedLyrics::from_lrc(&content) {
                        Some(synced) => (Some(synced), LyricsUiState::Loaded),
                        None => (None, LyricsUiState::Unavailable),
                    },
                    FetchResult::Instrumental => (None, LyricsUiState::Instrumental),
                    FetchResult::NotFound | FetchResult::TransientError => {
                        (None, LyricsUiState::Unavailable)
                    }
                }
            },
            move |(opt_synced, new_state)| {
                let still_current = cur_track_cell
                    .borrow()
                    .as_ref()
                    .map(|t| t.id == expected_id)
                    .unwrap_or(false);
                if still_current {
                    *lyrics_cell.borrow_mut() = opt_synced;
                    state_cell.set(new_state);
                    epoch_cell.set(epoch_cell.get().wrapping_add(1));
                }
            },
        );
    }

    fn open_artwork_zoom_modal(parent: &ApplicationWindow, track: &Track) {
        let dialog = Window::new();
        dialog.set_title(Some(&format!("Artwork — {}", track.display_title())));
        dialog.set_transient_for(Some(parent));
        dialog.set_modal(true);
        dialog.set_default_size(600, 600);

        let vbox = Box::new(Orientation::Vertical, 12);
        vbox.set_margin_start(16);
        vbox.set_margin_end(16);
        vbox.set_margin_top(16);
        vbox.set_margin_bottom(16);

        let picture = Picture::new();
        picture.set_vexpand(true);
        picture.set_hexpand(true);
        picture.set_can_shrink(true);

        ArtworkManager::load_into_picture_async(&picture, track, 600, 600, true);

        vbox.append(&picture);

        let close_btn = Button::with_label("Close");
        close_btn.add_css_class("capsule");
        let d_close = dialog.clone();
        close_btn.connect_clicked(move |_| {
            d_close.close();
        });
        vbox.append(&close_btn);

        dialog.set_child(Some(&vbox));
        dialog.present();
    }
}
