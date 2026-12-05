use crate::library::playlist::PlaylistsManager;
use crate::library::track::Track;
use crate::library::{AlbumSummary, Library};
use crate::ui::artwork::ArtworkManager;
use crate::ui::components::track_menu::TrackMenu;
use gtk::gdk::Key;
use gtk::prelude::*;
use gtk::{
    ApplicationWindow, Box, Button, EventControllerKey, FlowBox, FlowBoxChild, Image, Label,
    ListBox, ListBoxRow, Orientation, Picture, ScrolledWindow, Window,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const ALBUM_CARD_SIZE: i32 = 160;
const INITIAL_SYNC_CARDS: usize = 48;
const IDLE_CHUNK_CARDS: usize = 36;

pub struct AlbumsView {
    container: ScrolledWindow,
    flow_box: FlowBox,
    generation: Rc<Cell<u64>>,
}

impl AlbumsView {
    pub fn new() -> Self {
        let container = ScrolledWindow::new();
        container.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        container.set_vexpand(true);
        container.set_hexpand(true);

        let flow_box = FlowBox::new();
        flow_box.set_vexpand(true);
        flow_box.set_hexpand(true);
        flow_box.set_valign(gtk::Align::Start);
        flow_box.set_homogeneous(true);
        flow_box.set_max_children_per_line(12);
        flow_box.set_min_children_per_line(2);
        flow_box.set_selection_mode(gtk::SelectionMode::None);
        flow_box.set_activate_on_single_click(true);
        flow_box.set_column_spacing(20);
        flow_box.set_row_spacing(24);
        flow_box.set_margin_start(20);
        flow_box.set_margin_end(20);
        flow_box.set_margin_top(20);
        flow_box.set_margin_bottom(20);

        container.set_child(Some(&flow_box));

        Self {
            container,
            flow_box,
            generation: Rc::new(Cell::new(0)),
        }
    }

    pub fn widget(&self) -> &ScrolledWindow {
        &self.container
    }

    pub fn update(
        &self,
        library: &Library,
        playlists: Rc<RefCell<PlaylistsManager>>,
        parent_window: &ApplicationWindow,
        on_play_track: impl Fn(Track, Rc<Vec<Track>>) + 'static + Clone,
        on_play_next: impl Fn(Track) + 'static + Clone,
        on_add_queue: impl Fn(Track) + 'static + Clone,
        on_toggle_favorite: impl Fn(String) + 'static + Clone,
        on_refresh_playlists: impl Fn() + 'static + Clone,
        on_prompt_new_playlist_with_track: impl Fn(String) + 'static + Clone,
        on_edit_metadata: impl Fn(Track) + 'static + Clone,
    ) {
        let next_gen = self.generation.get().wrapping_add(1);
        self.generation.set(next_gen);

        // Clear children
        while let Some(child) = self.flow_box.first_child() {
            self.flow_box.remove(&child);
        }

        let albums: Vec<(AlbumSummary, Rc<Vec<Track>>)> = library
            .albums_with_tracks()
            .into_iter()
            .filter(|(_, tracks)| !tracks.is_empty())
            .map(|(summary, tracks)| (summary, Rc::new(tracks)))
            .collect();

        let sync_count = albums.len().min(INITIAL_SYNC_CARDS);
        for (album, tracks_rc) in albums.iter().take(sync_count) {
            let child = Self::build_album_card(
                album,
                Rc::clone(tracks_rc),
                &playlists,
                parent_window,
                &on_play_track,
                &on_play_next,
                &on_add_queue,
                &on_toggle_favorite,
                &on_refresh_playlists,
                &on_prompt_new_playlist_with_track,
                &on_edit_metadata,
            );
            self.flow_box.append(&child);
        }

        if albums.len() > sync_count {
            let remaining: Rc<RefCell<std::vec::IntoIter<(AlbumSummary, Rc<Vec<Track>>)>>> =
                Rc::new(RefCell::new(albums.into_iter().skip(sync_count).collect::<Vec<_>>().into_iter()));
            let fb_weak = self.flow_box.downgrade();
            let win_weak = parent_window.downgrade();
            let gen_cell = Rc::clone(&self.generation);

            gtk::glib::idle_add_local(move || {
                if gen_cell.get() != next_gen {
                    return gtk::glib::ControlFlow::Break;
                }
                let (Some(fb), Some(p_win)) = (fb_weak.upgrade(), win_weak.upgrade()) else {
                    return gtk::glib::ControlFlow::Break;
                };

                let mut iter = remaining.borrow_mut();
                let mut added = 0;
                while added < IDLE_CHUNK_CARDS {
                    if let Some((album, tracks_rc)) = iter.next() {
                        let child = Self::build_album_card(
                            &album,
                            tracks_rc,
                            &playlists,
                            &p_win,
                            &on_play_track,
                            &on_play_next,
                            &on_add_queue,
                            &on_toggle_favorite,
                            &on_refresh_playlists,
                            &on_prompt_new_playlist_with_track,
                            &on_edit_metadata,
                        );
                        fb.append(&child);
                        added += 1;
                    } else {
                        return gtk::glib::ControlFlow::Break;
                    }
                }
                gtk::glib::ControlFlow::Continue
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_album_card(
        album: &AlbumSummary,
        tracks: Rc<Vec<Track>>,
        playlists: &Rc<RefCell<PlaylistsManager>>,
        parent_window: &ApplicationWindow,
        on_play_track: &(impl Fn(Track, Rc<Vec<Track>>) + 'static + Clone),
        on_play_next: &(impl Fn(Track) + 'static + Clone),
        on_add_queue: &(impl Fn(Track) + 'static + Clone),
        on_toggle_favorite: &(impl Fn(String) + 'static + Clone),
        on_refresh_playlists: &(impl Fn() + 'static + Clone),
        on_prompt_new_playlist_with_track: &(impl Fn(String) + 'static + Clone),
        on_edit_metadata: &(impl Fn(Track) + 'static + Clone),
    ) -> FlowBoxChild {
        let first_track = &tracks[0];

        let card = Box::new(Orientation::Vertical, 2);
        card.add_css_class("album-card");
        card.set_size_request(ALBUM_CARD_SIZE, -1);
        card.set_halign(gtk::Align::Start);
        card.set_hexpand(false);

        let cover = Picture::new();
        cover.set_size_request(ALBUM_CARD_SIZE, ALBUM_CARD_SIZE);
        cover.set_can_shrink(false);
        cover.set_halign(gtk::Align::Center);
        cover.add_css_class("album-card-thumb");

        ArtworkManager::load_into_picture_async(
            &cover,
            first_track,
            ALBUM_CARD_SIZE,
            ALBUM_CARD_SIZE,
            true,
        );
        card.append(&cover);

        let title_label = Label::new(Some(&album.album));
        title_label.add_css_class("album-title");
        title_label.set_halign(gtk::Align::Fill);
        title_label.set_xalign(0.0);
        title_label.set_lines(1);
        title_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title_label.set_max_width_chars(1);
        title_label.set_hexpand(true);
        title_label.set_tooltip_text(Some(&album.album));
        card.append(&title_label);

        let artist_label = Label::new(Some(&album.artist));
        artist_label.add_css_class("album-artist");
        artist_label.set_halign(gtk::Align::Fill);
        artist_label.set_xalign(0.0);
        artist_label.set_lines(1);
        artist_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        artist_label.set_max_width_chars(1);
        artist_label.set_hexpand(true);
        artist_label.set_tooltip_text(Some(&album.artist));
        card.append(&artist_label);

        let sub_text = if let Some(y) = album.year {
            format!("{} • {} songs", y, album.track_count)
        } else {
            format!("{} songs", album.track_count)
        };
        let sub_label = Label::new(Some(&sub_text));
        sub_label.add_css_class("album-meta-text");
        sub_label.set_halign(gtk::Align::Fill);
        sub_label.set_xalign(0.0);
        sub_label.set_lines(1);
        sub_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        sub_label.set_max_width_chars(1);
        sub_label.set_hexpand(true);
        card.append(&sub_label);

        let child = FlowBoxChild::new();
        child.set_size_request(ALBUM_CARD_SIZE, -1);
        child.set_halign(gtk::Align::Start);
        child.set_valign(gtk::Align::Start);
        child.set_hexpand(false);
        child.set_cursor_from_name(Some("pointer"));
        child.set_child(Some(&card));

        let album_name = album.album.clone();
        let parent_win = parent_window.clone();
        let on_play = on_play_track.clone();
        let on_next = on_play_next.clone();
        let on_queue = on_add_queue.clone();
        let pl_mgr = Rc::clone(playlists);
        let op_fav = on_toggle_favorite.clone();
        let op_ref = on_refresh_playlists.clone();
        let op_new = on_prompt_new_playlist_with_track.clone();
        let op_edit = on_edit_metadata.clone();

        // Left click: Open Album Details sheet
        // Right click: Play entire album immediately
        let gesture = gtk::GestureClick::new();
        gesture.set_button(0);
        gesture.connect_released(move |g, _n, _x, _y| {
            let btn = g.current_button();
            if btn == 3 {
                if let Some(first) = tracks.first() {
                    on_play(first.clone(), Rc::clone(&tracks));
                }
            } else {
                Self::open_album_sheet(
                    &parent_win,
                    &album_name,
                    Rc::clone(&tracks),
                    Rc::clone(&pl_mgr),
                    on_play.clone(),
                    on_next.clone(),
                    on_queue.clone(),
                    op_fav.clone(),
                    op_ref.clone(),
                    op_new.clone(),
                    op_edit.clone(),
                );
            }
        });
        child.add_controller(gesture);

        child
    }

    #[allow(clippy::too_many_arguments)]
    fn open_album_sheet(
        parent: &ApplicationWindow,
        album_name: &str,
        tracks: Rc<Vec<Track>>,
        playlists: Rc<RefCell<PlaylistsManager>>,
        on_play_track: impl Fn(Track, Rc<Vec<Track>>) + 'static + Clone,
        on_play_next: impl Fn(Track) + 'static + Clone,
        on_add_queue: impl Fn(Track) + 'static + Clone,
        on_toggle_favorite: impl Fn(String) + 'static + Clone,
        on_refresh_playlists: impl Fn() + 'static + Clone,
        on_prompt_new_playlist: impl Fn(String) + 'static + Clone,
        on_edit_metadata: impl Fn(Track) + 'static + Clone,
    ) {
        let dialog = Window::new();
        dialog.set_title(Some(album_name));
        dialog.set_transient_for(Some(parent));
        dialog.set_modal(true);
        dialog.set_default_size(600, 540);

        let vbox = Box::new(Orientation::Vertical, 16);
        vbox.add_css_class("modal-box");
        vbox.set_margin_start(20);
        vbox.set_margin_end(20);
        vbox.set_margin_top(20);
        vbox.set_margin_bottom(20);

        // Header info
        let header_hbox = Box::new(Orientation::Horizontal, 16);
        header_hbox.set_valign(gtk::Align::Center);

        let cover = Picture::new();
        cover.set_size_request(96, 96);
        cover.add_css_class("album-card-thumb");
        if let Some(first) = tracks.first() {
            ArtworkManager::load_into_picture_async(&cover, first, 96, 96, true);
        }
        header_hbox.append(&cover);

        let info_vbox = Box::new(Orientation::Vertical, 4);
        info_vbox.set_hexpand(true);
        info_vbox.set_valign(gtk::Align::Center);

        let title_lbl = Label::new(Some(album_name));
        title_lbl.add_css_class("title");
        title_lbl.set_halign(gtk::Align::Start);
        info_vbox.append(&title_lbl);

        if let Some(first) = tracks.first() {
            let art_lbl = Label::new(Some(first.display_artist()));
            art_lbl.add_css_class("player-artist");
            art_lbl.set_halign(gtk::Align::Start);
            info_vbox.append(&art_lbl);
        }

        let meta_row = Box::new(Orientation::Horizontal, 8);
        let count_lbl = Label::new(Some(&format!("{} tracks", tracks.len())));
        count_lbl.add_css_class("sidebar-count");
        meta_row.append(&count_lbl);

        if let Some(first) = tracks.first() {
            let fmt_lbl = Label::new(Some(first.dsd_tier_label().unwrap_or(&first.format)));
            fmt_lbl.add_css_class("format-badge");
            if first.dsd_tier_label().is_some() {
                fmt_lbl.add_css_class("dsd");
            } else if !first.is_lossless() {
                fmt_lbl.add_css_class("lossy");
            }
            meta_row.append(&fmt_lbl);
        }
        info_vbox.append(&meta_row);

        header_hbox.append(&info_vbox);

        // "▶ Play Album" button
        let play_album_btn = Button::new();
        let btn_box = Box::new(Orientation::Horizontal, 8);
        let play_icon = Image::from_icon_name("media-playback-start-symbolic");
        play_icon.set_pixel_size(14);
        btn_box.append(&play_icon);
        let btn_lbl = Label::new(Some("Play Album"));
        btn_lbl.add_css_class("title");
        btn_box.append(&btn_lbl);
        play_album_btn.set_child(Some(&btn_box));
        play_album_btn.add_css_class("capsule");
        play_album_btn.add_css_class("accent");
        play_album_btn.set_valign(gtk::Align::Center);

        if let Some(first) = tracks.first() {
            let first_clone = first.clone();
            let tracks_all = Rc::clone(&tracks);
            let on_p_all = on_play_track.clone();
            play_album_btn.connect_clicked(move |_| {
                on_p_all(first_clone.clone(), Rc::clone(&tracks_all));
            });
        }
        header_hbox.append(&play_album_btn);

        vbox.append(&header_hbox);

        // Songs list
        let scrolled = ScrolledWindow::new();
        scrolled.set_vexpand(true);
        scrolled.set_hexpand(true);
        scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

        let list_box = ListBox::new();
        list_box.set_selection_mode(gtk::SelectionMode::Single);
        list_box.set_activate_on_single_click(true);

        let tracks_lookup = Rc::clone(&tracks);
        let on_p_row = on_play_track.clone();
        list_box.connect_row_activated(move |_lb, r| {
            let idx = r.index() as usize;
            if let Some(t) = tracks_lookup.get(idx) {
                on_p_row(t.clone(), Rc::clone(&tracks_lookup));
            }
        });

        for track in tracks.iter() {
            let row = ListBoxRow::new();
            let row_box = Box::new(Orientation::Horizontal, 10);
            row_box.add_css_class("song-row");

            // Track number
            let num = track
                .track_number
                .map(|n| format!("{:02}", n))
                .unwrap_or_else(|| "--".to_string());
            let num_lbl = Label::new(Some(&num));
            num_lbl.add_css_class("time-readout");
            num_lbl.set_size_request(24, -1);
            num_lbl.set_halign(gtk::Align::Center);
            row_box.append(&num_lbl);

            // Dedicated inline Play button
            let play_btn = Button::from_icon_name("media-playback-start-symbolic");
            play_btn.add_css_class("flat");
            play_btn.set_size_request(28, 28);
            let t_inline = track.clone();
            let q_inline = Rc::clone(&tracks);
            let on_p_inline = on_play_track.clone();
            play_btn.connect_clicked(move |_| {
                on_p_inline(t_inline.clone(), Rc::clone(&q_inline));
            });
            row_box.append(&play_btn);

            // Title
            let title_lbl = Label::new(Some(track.display_title()));
            title_lbl.set_halign(gtk::Align::Start);
            title_lbl.set_hexpand(true);
            title_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
            row_box.append(&title_lbl);

            // Favorite star badge if favorited
            let is_fav = playlists.borrow().is_favorite(&track.id);
            if is_fav {
                let star_img = Image::from_icon_name("starred-symbolic");
                star_img.add_css_class("star-active");
                star_img.set_pixel_size(13);
                star_img.set_tooltip_text(Some("Favorited"));
                row_box.append(&star_img);
            }

            // DR Badge (to the left of Format Pill)
            if let Some(score) = track.dynamic_range {
                let cat =
                    crate::audio::dynamic_range::DynamicRangeRatingCategory::for_score(score);
                let dr_lbl = Label::new(Some(&format!("DR{}", score)));
                dr_lbl.add_css_class("dr-badge");
                dr_lbl.add_css_class(cat.css_class());
                row_box.append(&dr_lbl);
            }

            // Format badge
            let fmt_lbl = Label::new(Some(track.dsd_tier_label().unwrap_or(&track.format)));
            fmt_lbl.add_css_class("format-badge");
            if track.dsd_tier_label().is_some() {
                fmt_lbl.add_css_class("dsd");
            } else if !track.is_lossless() {
                fmt_lbl.add_css_class("lossy");
            }
            row_box.append(&fmt_lbl);

            // Duration
            let dur_lbl = Label::new(Some(&track.formatted_duration()));
            dur_lbl.add_css_class("time-readout");
            dur_lbl.set_size_request(50, -1);
            dur_lbl.set_halign(gtk::Align::End);
            row_box.append(&dur_lbl);

            // Kebab button
            let kebab_btn = Button::new();
            kebab_btn.add_css_class("flat");
            kebab_btn.add_css_class("kebab-btn");
            let kebab_icon = Image::from_icon_name("view-more-symbolic");
            kebab_icon.set_pixel_size(14);
            kebab_btn.set_child(Some(&kebab_icon));
            kebab_btn.set_cursor_from_name(Some("pointer"));

            let q_play_for_menu = Rc::clone(&tracks);
            let on_p_for_menu = on_play_track.clone();
            let on_play_single = move |t| on_p_for_menu(t, Rc::clone(&q_play_for_menu));

            TrackMenu::attach(
                &row,
                &kebab_btn,
                track,
                None,
                Rc::clone(&playlists),
                on_play_single,
                on_play_next.clone(),
                on_add_queue.clone(),
                on_toggle_favorite.clone(),
                on_refresh_playlists.clone(),
                None,
                on_prompt_new_playlist.clone(),
                on_edit_metadata.clone(),
            );
            row_box.append(&kebab_btn);

            row.set_child(Some(&row_box));
            list_box.append(&row);
        }

        scrolled.set_child(Some(&list_box));
        vbox.append(&scrolled);

        // Footer with Close button
        let bottom_hbox = Box::new(Orientation::Horizontal, 8);
        bottom_hbox.set_halign(gtk::Align::End);

        let close_btn = Button::with_label("Close");
        close_btn.add_css_class("capsule");
        let d_close2 = dialog.clone();
        close_btn.connect_clicked(move |_| {
            d_close2.close();
        });
        bottom_hbox.append(&close_btn);
        vbox.append(&bottom_hbox);

        // Esc key closes dialog
        let key_ctrl = EventControllerKey::new();
        let d_esc = dialog.clone();
        key_ctrl.connect_key_pressed(move |_, keyval, _, _| {
            if keyval == Key::Escape {
                d_esc.close();
                gtk::glib::Propagation::Stop
            } else {
                gtk::glib::Propagation::Proceed
            }
        });
        dialog.add_controller(key_ctrl);

        dialog.set_child(Some(&vbox));
        dialog.present();
    }
}
