use crate::library::playlist::PlaylistsManager;
use crate::library::track::Track;
use crate::ui::components::track_menu::TrackMenu;
use gtk::prelude::*;
use gtk::{
    Box, Button, GestureClick, Image, Label, ListItem, ListView, Orientation, ScrolledWindow,
    SignalListItemFactory, SingleSelection, StringList,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

struct SongsCallbacks {
    playlists: Rc<RefCell<PlaylistsManager>>,
    on_play_track: Rc<dyn Fn(Track, Rc<Vec<Track>>)>,
    on_play_next: Rc<dyn Fn(Track)>,
    on_add_queue: Rc<dyn Fn(Track)>,
    on_toggle_favorite: Rc<dyn Fn(String)>,
    on_refresh_playlists: Rc<dyn Fn()>,
    on_prompt_new_playlist: Rc<dyn Fn(String)>,
    on_edit_metadata: Rc<dyn Fn(Track)>,
}

#[derive(Clone)]
struct SongRowSlot {
    row_box: Box,
    fav_btn: Button,
    play_icon: Image,
    num_lbl: Label,
    title_lbl: Label,
    art_lbl: Label,
    alb_lbl: Label,
    dr_lbl: Label,
    fmt_lbl: Label,
    dur_lbl: Label,
    bound_track: Rc<RefCell<Option<Track>>>,
}

impl SongRowSlot {
    fn apply_playing(&self, is_playing: bool) {
        if is_playing {
            self.row_box.add_css_class("playing");
            self.title_lbl.add_css_class("playing");
            self.play_icon.set_visible(true);
            self.num_lbl.set_visible(false);
        } else {
            self.row_box.remove_css_class("playing");
            self.title_lbl.remove_css_class("playing");
            self.play_icon.set_visible(false);
            self.num_lbl.set_visible(true);
        }
    }

    fn apply_favorite(&self, is_fav: bool) {
        if is_fav {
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

    fn apply_dr(&self, score: Option<u32>, is_calculating: bool) {
        self.dr_lbl.remove_css_class("time-readout");
        self.dr_lbl.remove_css_class("dr-badge");
        self.dr_lbl.remove_css_class("dr-audiophile");
        self.dr_lbl.remove_css_class("dr-great");
        self.dr_lbl.remove_css_class("dr-moderate");
        self.dr_lbl.remove_css_class("dr-compressed");
        self.dr_lbl.remove_css_class("dr-severe");
        self.dr_lbl.remove_css_class("dr-calculating");

        if is_calculating {
            self.dr_lbl.set_text("DR⋯");
            self.dr_lbl.add_css_class("dr-badge");
            self.dr_lbl.add_css_class("dr-calculating");
        } else if let Some(s) = score {
            let cat = crate::audio::dynamic_range::DynamicRangeRatingCategory::for_score(s);
            self.dr_lbl.set_text(&format!("DR{}", s));
            self.dr_lbl.add_css_class("dr-badge");
            self.dr_lbl.add_css_class(cat.css_class());
        } else {
            self.dr_lbl.set_text("—");
            self.dr_lbl.add_css_class("time-readout");
        }
    }
}

pub struct SongsView {
    container: Box,
    model: StringList,
    total_count_label: Label,
    tracks_data: Rc<RefCell<Rc<Vec<Track>>>>,
    callbacks: Rc<RefCell<Option<SongsCallbacks>>>,
    current_playing_id: Rc<RefCell<Option<String>>>,
    favorite_ids: Rc<RefCell<HashSet<String>>>,
    dr_overrides: Rc<RefCell<HashMap<String, u32>>>,
    dr_calculating: Rc<RefCell<HashSet<String>>>,
    bound_rows: Rc<RefCell<HashMap<String, SongRowSlot>>>,
}

impl SongsView {
    pub fn new() -> Self {
        let container = Box::new(Orientation::Vertical, 0);
        container.set_vexpand(true);
        container.set_hexpand(true);

        // View Header (Title + Track Count)
        let top_bar = Box::new(Orientation::Horizontal, 12);
        top_bar.add_css_class("songs-view-header");
        top_bar.set_margin_start(20);
        top_bar.set_margin_end(20);
        top_bar.set_margin_top(16);
        top_bar.set_margin_bottom(12);

        let title_vbox = Box::new(Orientation::Vertical, 2);
        let title_label = Label::new(Some("Songs"));
        title_label.add_css_class("title");
        title_label.set_halign(gtk::Align::Start);
        title_vbox.append(&title_label);

        let total_count_label = Label::new(Some("0 tracks"));
        total_count_label.add_css_class("sidebar-count");
        total_count_label.set_halign(gtk::Align::Start);
        title_vbox.append(&total_count_label);

        top_bar.append(&title_vbox);
        container.append(&top_bar);

        // Table Header
        let header = Box::new(Orientation::Horizontal, 12);
        header.add_css_class("song-table-header");

        // Fav header
        let fav_h = Image::from_icon_name("starred-symbolic");
        fav_h.set_pixel_size(14);
        fav_h.set_size_request(32, -1);
        header.append(&fav_h);

        // Track number header
        let num_h = Label::new(Some("#"));
        num_h.add_css_class("miller-col-title");
        num_h.set_size_request(28, -1);
        num_h.set_halign(gtk::Align::Center);
        header.append(&num_h);

        // Title header
        let title_h = Label::new(Some("TITLE"));
        title_h.add_css_class("miller-col-title");
        title_h.set_halign(gtk::Align::Fill);
        title_h.set_xalign(0.0);
        title_h.set_hexpand(true);
        header.append(&title_h);

        // Artist header
        let art_h = Label::new(Some("ARTIST"));
        art_h.add_css_class("miller-col-title");
        art_h.set_halign(gtk::Align::Start);
        art_h.set_size_request(180, -1);
        art_h.set_max_width_chars(1);
        header.append(&art_h);

        // Album header
        let alb_h = Label::new(Some("ALBUM"));
        alb_h.add_css_class("miller-col-title");
        alb_h.set_halign(gtk::Align::Start);
        alb_h.set_size_request(180, -1);
        alb_h.set_max_width_chars(1);
        header.append(&alb_h);

        // DR header
        let dr_h = Label::new(Some("DR"));
        dr_h.add_css_class("miller-col-title");
        dr_h.set_halign(gtk::Align::Center);
        dr_h.set_size_request(45, -1);
        header.append(&dr_h);

        // Format header
        let fmt_h = Label::new(Some("FORMAT"));
        fmt_h.add_css_class("miller-col-title");
        fmt_h.set_halign(gtk::Align::Center);
        fmt_h.set_size_request(64, -1);
        header.append(&fmt_h);

        // Duration header
        let dur_h = Label::new(Some("TIME"));
        dur_h.add_css_class("miller-col-title");
        dur_h.set_halign(gtk::Align::End);
        dur_h.set_size_request(55, -1);
        header.append(&dur_h);

        let kebab_h = Box::new(Orientation::Horizontal, 0);
        kebab_h.set_size_request(32, -1);
        header.append(&kebab_h);

        container.append(&header);

        // Virtualized Scrollable Table Body
        let scrolled = ScrolledWindow::new();
        scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scrolled.set_vexpand(true);
        scrolled.set_hexpand(true);

        let model = StringList::new(&[]);
        let selection = SingleSelection::new(Some(model.clone()));
        selection.set_autoselect(false);
        selection.set_can_unselect(true);

        let tracks_data: Rc<RefCell<Rc<Vec<Track>>>> = Rc::new(RefCell::new(Rc::new(Vec::new())));
        let callbacks: Rc<RefCell<Option<SongsCallbacks>>> = Rc::new(RefCell::new(None));
        let current_playing_id: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let favorite_ids: Rc<RefCell<HashSet<String>>> = Rc::new(RefCell::new(HashSet::new()));
        let dr_overrides: Rc<RefCell<HashMap<String, u32>>> = Rc::new(RefCell::new(HashMap::new()));
        let dr_calculating: Rc<RefCell<HashSet<String>>> = Rc::new(RefCell::new(HashSet::new()));
        let bound_rows: Rc<RefCell<HashMap<String, SongRowSlot>>> =
            Rc::new(RefCell::new(HashMap::new()));
        let item_slots: Rc<RefCell<HashMap<usize, SongRowSlot>>> =
            Rc::new(RefCell::new(HashMap::new()));

        let factory = SignalListItemFactory::new();

        // Setup recycled row widgets once
        let cbs_setup = Rc::clone(&callbacks);
        let tracks_setup = Rc::clone(&tracks_data);
        let slots_setup = Rc::clone(&item_slots);
        factory.connect_setup(move |_, obj| {
            let list_item = match obj.downcast_ref::<ListItem>() {
                Some(li) => li,
                None => return,
            };

            let row_box = Box::new(Orientation::Horizontal, 12);
            row_box.add_css_class("song-row");

            let fav_btn = Button::from_icon_name("non-starred-symbolic");
            fav_btn.add_css_class("flat");
            fav_btn.add_css_class("star-btn");
            fav_btn.set_size_request(32, -1);
            row_box.append(&fav_btn);

            let num_box = Box::new(Orientation::Horizontal, 0);
            num_box.set_size_request(28, -1);
            num_box.set_hexpand(false);

            let play_icon = Image::from_icon_name("media-playback-start-symbolic");
            play_icon.set_pixel_size(14);
            play_icon.set_size_request(28, -1);
            play_icon.set_halign(gtk::Align::Center);
            play_icon.set_hexpand(false);
            play_icon.set_visible(false);
            num_box.append(&play_icon);

            let num_lbl = Label::new(Some("--"));
            num_lbl.add_css_class("time-readout");
            num_lbl.set_size_request(28, -1);
            num_lbl.set_halign(gtk::Align::Center);
            num_lbl.set_hexpand(false);
            num_box.append(&num_lbl);

            row_box.append(&num_box);

            let title_lbl = Label::new(None);
            title_lbl.set_halign(gtk::Align::Fill);
            title_lbl.set_xalign(0.0);
            title_lbl.set_hexpand(true);
            title_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
            row_box.append(&title_lbl);

            let art_lbl = Label::new(None);
            art_lbl.set_halign(gtk::Align::Start);
            art_lbl.set_size_request(180, -1);
            art_lbl.set_max_width_chars(1);
            art_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
            art_lbl.add_css_class("player-artist");
            row_box.append(&art_lbl);

            let alb_lbl = Label::new(None);
            alb_lbl.set_halign(gtk::Align::Start);
            alb_lbl.set_size_request(180, -1);
            alb_lbl.set_max_width_chars(1);
            alb_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
            alb_lbl.add_css_class("time-readout");
            row_box.append(&alb_lbl);

            let dr_lbl = Label::new(Some("—"));
            dr_lbl.add_css_class("time-readout");
            dr_lbl.set_halign(gtk::Align::Center);
            dr_lbl.set_size_request(45, -1);
            row_box.append(&dr_lbl);

            let fmt_lbl = Label::new(None);
            fmt_lbl.add_css_class("format-badge");
            fmt_lbl.set_halign(gtk::Align::Center);
            fmt_lbl.set_size_request(64, -1);
            row_box.append(&fmt_lbl);

            let dur_lbl = Label::new(None);
            dur_lbl.add_css_class("time-readout");
            dur_lbl.set_size_request(55, -1);
            dur_lbl.set_halign(gtk::Align::End);
            row_box.append(&dur_lbl);

            let kebab_btn = Button::new();
            kebab_btn.add_css_class("flat");
            kebab_btn.add_css_class("kebab-btn");
            let kebab_icon = Image::from_icon_name("view-more-symbolic");
            kebab_icon.set_pixel_size(14);
            kebab_btn.set_child(Some(&kebab_icon));
            kebab_btn.set_size_request(32, -1);
            kebab_btn.set_cursor_from_name(Some("pointer"));
            row_box.append(&kebab_btn);

            let bound_track: Rc<RefCell<Option<Track>>> = Rc::new(RefCell::new(None));

            // Favorite click
            let bt_fav = Rc::clone(&bound_track);
            let cbs_fav = Rc::clone(&cbs_setup);
            fav_btn.connect_clicked(move |_| {
                let tid = bt_fav.borrow().as_ref().map(|t| t.id.clone());
                if let Some(id) = tid {
                    let cb = cbs_fav
                        .borrow()
                        .as_ref()
                        .map(|c| Rc::clone(&c.on_toggle_favorite));
                    if let Some(f) = cb {
                        f(id);
                    }
                }
            });

            // Kebab menu click
            let bt_keb = Rc::clone(&bound_track);
            let cbs_keb = Rc::clone(&cbs_setup);
            let trks_keb = Rc::clone(&tracks_setup);
            let kb_anchor = kebab_btn.clone();
            kebab_btn.connect_clicked(move |_| {
                let track_opt = bt_keb.borrow().clone();
                if let Some(track) = track_opt {
                    let cbs_guard = cbs_keb.borrow();
                    if let Some(ref c) = *cbs_guard {
                        let queue = Rc::clone(&trks_keb.borrow());
                        let on_p = Rc::clone(&c.on_play_track);
                        let pm = Rc::clone(&c.playlists);
                        let on_n = Rc::clone(&c.on_play_next);
                        let on_q = Rc::clone(&c.on_add_queue);
                        let on_f = Rc::clone(&c.on_toggle_favorite);
                        let on_r = Rc::clone(&c.on_refresh_playlists);
                        let on_new = Rc::clone(&c.on_prompt_new_playlist);
                        let on_ed = Rc::clone(&c.on_edit_metadata);
                        drop(cbs_guard);

                        TrackMenu::popup_at_button(
                            &kb_anchor,
                            &track,
                            None,
                            pm,
                            move |t| on_p(t, Rc::clone(&queue)),
                            move |t| on_n(t),
                            move |t| on_q(t),
                            move |id| on_f(id),
                            move || on_r(),
                            None,
                            move |id| on_new(id),
                            move |t| on_ed(t),
                        );
                    }
                }
            });

            // Row secondary right-click menu
            let bt_rc = Rc::clone(&bound_track);
            let cbs_rc = Rc::clone(&cbs_setup);
            let trks_rc = Rc::clone(&tracks_setup);
            let row_anchor = row_box.clone();
            let right_click = GestureClick::new();
            right_click.set_button(3);
            right_click.connect_pressed(move |_, _, x, y| {
                let track_opt = bt_rc.borrow().clone();
                if let Some(track) = track_opt {
                    let cbs_guard = cbs_rc.borrow();
                    if let Some(ref c) = *cbs_guard {
                        let queue = Rc::clone(&trks_rc.borrow());
                        let on_p = Rc::clone(&c.on_play_track);
                        let pm = Rc::clone(&c.playlists);
                        let on_n = Rc::clone(&c.on_play_next);
                        let on_q = Rc::clone(&c.on_add_queue);
                        let on_f = Rc::clone(&c.on_toggle_favorite);
                        let on_r = Rc::clone(&c.on_refresh_playlists);
                        let on_new = Rc::clone(&c.on_prompt_new_playlist);
                        let on_ed = Rc::clone(&c.on_edit_metadata);
                        drop(cbs_guard);

                        TrackMenu::popup_at_point(
                            &row_anchor,
                            x,
                            y,
                            &track,
                            None,
                            pm,
                            move |t| on_p(t, Rc::clone(&queue)),
                            move |t| on_n(t),
                            move |t| on_q(t),
                            move |id| on_f(id),
                            move || on_r(),
                            None,
                            move |id| on_new(id),
                            move |t| on_ed(t),
                        );
                    }
                }
            });
            row_box.add_controller(right_click);

            list_item.set_child(Some(&row_box));

            let slot = SongRowSlot {
                row_box,
                fav_btn,
                play_icon,
                num_lbl,
                title_lbl,
                art_lbl,
                alb_lbl,
                dr_lbl,
                fmt_lbl,
                dur_lbl,
                bound_track,
            };
            slots_setup
                .borrow_mut()
                .insert(list_item.as_ptr() as usize, slot);
        });

        // Bind data to recycled row slot
        let tracks_bind = Rc::clone(&tracks_data);
        let playing_bind = Rc::clone(&current_playing_id);
        let favs_bind = Rc::clone(&favorite_ids);
        let dr_over_bind = Rc::clone(&dr_overrides);
        let dr_calc_bind = Rc::clone(&dr_calculating);
        let bound_bind = Rc::clone(&bound_rows);
        let slots_bind = Rc::clone(&item_slots);
        factory.connect_bind(move |_, obj| {
            let list_item = match obj.downcast_ref::<ListItem>() {
                Some(li) => li,
                None => return,
            };
            let idx = list_item
                .item()
                .and_downcast::<gtk::StringObject>()
                .and_then(|so| so.string().parse::<usize>().ok());
            let slot_opt = slots_bind
                .borrow()
                .get(&(list_item.as_ptr() as usize))
                .cloned();

            if let (Some(i), Some(slot)) = (idx, slot_opt) {
                let tracks_guard = tracks_bind.borrow();
                if let Some(track) = tracks_guard.get(i) {
                    *slot.bound_track.borrow_mut() = Some(track.clone());

                    let is_playing = playing_bind.borrow().as_deref() == Some(track.id.as_str());
                    let is_fav = favs_bind.borrow().contains(&track.id);
                    let num = track
                        .track_number
                        .map(|n| format!("{:02}", n))
                        .unwrap_or_else(|| "--".to_string());
                    slot.num_lbl.set_text(&num);
                    slot.title_lbl.set_text(track.display_title());
                    slot.art_lbl.set_text(track.display_artist());
                    slot.alb_lbl.set_text(track.display_album());
                    slot.dur_lbl.set_text(&track.formatted_duration());

                    slot.apply_playing(is_playing);
                    slot.apply_favorite(is_fav);

                    let score = dr_over_bind
                        .borrow()
                        .get(&track.id)
                        .copied()
                        .or(track.dynamic_range);
                    let is_calc = dr_calc_bind.borrow().contains(&track.id);
                    slot.apply_dr(score, is_calc);

                    let fmt_text = track.dsd_tier_label().unwrap_or(&track.format).to_uppercase();
                    slot.fmt_lbl.set_text(&fmt_text);
                    slot.fmt_lbl.remove_css_class("dsd");
                    slot.fmt_lbl.remove_css_class("lossy");
                    if track.dsd_tier_label().is_some() {
                        slot.fmt_lbl.add_css_class("dsd");
                    } else if !track.is_lossless() {
                        slot.fmt_lbl.add_css_class("lossy");
                    }

                    bound_bind.borrow_mut().insert(track.id.clone(), slot);
                }
            }
        });

        let bound_unbind = Rc::clone(&bound_rows);
        let slots_unbind = Rc::clone(&item_slots);
        factory.connect_unbind(move |_, obj| {
            let list_item = match obj.downcast_ref::<ListItem>() {
                Some(li) => li,
                None => return,
            };
            let slot_opt = slots_unbind
                .borrow()
                .get(&(list_item.as_ptr() as usize))
                .cloned();
            if let Some(slot) = slot_opt {
                if let Some(prev) = slot.bound_track.borrow_mut().take() {
                    bound_unbind.borrow_mut().remove(&prev.id);
                }
            }
        });

        let slots_teardown = Rc::clone(&item_slots);
        factory.connect_teardown(move |_, obj| {
            if let Some(li) = obj.downcast_ref::<ListItem>() {
                slots_teardown.borrow_mut().remove(&(li.as_ptr() as usize));
            }
        });

        let list_view = ListView::new(Some(selection), Some(factory));
        list_view.set_single_click_activate(true);
        list_view.set_vexpand(true);
        list_view.set_hexpand(true);

        let tracks_act = Rc::clone(&tracks_data);
        let cbs_act = Rc::clone(&callbacks);
        list_view.connect_activate(move |_, pos| {
            let queue = Rc::clone(&tracks_act.borrow());
            if let Some(track) = queue.get(pos as usize).cloned() {
                let on_p = cbs_act
                    .borrow()
                    .as_ref()
                    .map(|c| Rc::clone(&c.on_play_track));
                if let Some(f) = on_p {
                    f(track, queue);
                }
            }
        });

        scrolled.set_child(Some(&list_view));
        container.append(&scrolled);

        Self {
            container,
            model,
            total_count_label,
            tracks_data,
            callbacks,
            current_playing_id,
            favorite_ids,
            dr_overrides,
            dr_calculating,
            bound_rows,
        }
    }

    pub fn widget(&self) -> &Box {
        &self.container
    }

    pub fn set_playing_id(&self, id: Option<String>) {
        let prev = self.current_playing_id.borrow_mut().take();
        if let Some(ref old_id) = prev {
            if let Some(slot) = self.bound_rows.borrow().get(old_id) {
                slot.apply_playing(false);
            }
        }
        if let Some(ref new_id) = id {
            if let Some(slot) = self.bound_rows.borrow().get(new_id) {
                slot.apply_playing(true);
            }
        }
        *self.current_playing_id.borrow_mut() = id;
    }

    pub fn update_track_dr(&self, track_id: &str, score: u32) {
        self.dr_calculating.borrow_mut().remove(track_id);
        self.dr_overrides
            .borrow_mut()
            .insert(track_id.to_string(), score);
        if let Some(slot) = self.bound_rows.borrow().get(track_id) {
            slot.apply_dr(Some(score), false);
        }
    }

    pub fn set_dr_calculating(&self, track_id: &str) {
        self.dr_calculating
            .borrow_mut()
            .insert(track_id.to_string());
        if let Some(slot) = self.bound_rows.borrow().get(track_id) {
            slot.apply_dr(None, true);
        }
    }

    pub fn clear_dr_calculating(&self, track_id: &str) {
        self.dr_calculating.borrow_mut().remove(track_id);
        let score = self.dr_overrides.borrow().get(track_id).copied();
        if let Some(slot) = self.bound_rows.borrow().get(track_id) {
            slot.apply_dr(score, false);
        }
    }

    pub fn set_favorite_state(&self, track_id: &str, is_fav: bool) {
        if is_fav {
            self.favorite_ids.borrow_mut().insert(track_id.to_string());
        } else {
            self.favorite_ids.borrow_mut().remove(track_id);
        }
        if let Some(slot) = self.bound_rows.borrow().get(track_id) {
            slot.apply_favorite(is_fav);
        }
    }

    pub fn update(
        &self,
        tracks: &[Track],
        favorite_ids: &[String],
        playlists: Rc<RefCell<PlaylistsManager>>,
        on_play_track: impl Fn(Track, Rc<Vec<Track>>) + 'static + Clone,
        on_play_next: impl Fn(Track) + 'static + Clone,
        on_add_queue: impl Fn(Track) + 'static + Clone,
        on_toggle_favorite: impl Fn(String) + 'static + Clone,
        on_refresh_playlists: impl Fn() + 'static + Clone,
        on_prompt_new_playlist: impl Fn(String) + 'static + Clone,
        on_edit_metadata: impl Fn(Track) + 'static + Clone,
    ) {
        self.total_count_label
            .set_text(&format!("{} tracks", tracks.len()));

        *self.favorite_ids.borrow_mut() = favorite_ids.iter().cloned().collect();
        self.dr_overrides.borrow_mut().clear();
        *self.tracks_data.borrow_mut() = Rc::new(tracks.to_vec());

        *self.callbacks.borrow_mut() = Some(SongsCallbacks {
            playlists,
            on_play_track: Rc::new(on_play_track),
            on_play_next: Rc::new(on_play_next),
            on_add_queue: Rc::new(on_add_queue),
            on_toggle_favorite: Rc::new(on_toggle_favorite),
            on_refresh_playlists: Rc::new(on_refresh_playlists),
            on_prompt_new_playlist: Rc::new(on_prompt_new_playlist),
            on_edit_metadata: Rc::new(on_edit_metadata),
        });

        let idx_strings: Vec<String> = (0..tracks.len()).map(|i| i.to_string()).collect();
        let idx_refs: Vec<&str> = idx_strings.iter().map(|s| s.as_str()).collect();
        self.model.splice(0, self.model.n_items(), &idx_refs);
    }
}
