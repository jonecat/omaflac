use crate::library::playlist::PlaylistsManager;
use crate::library::track::Track;
use crate::ui::artwork::ArtworkManager;
use crate::ui::components::track_menu::TrackMenu;
use gtk::prelude::*;
use gtk::{
    Box, Button, GestureClick, Image, Label, ListItem, ListView, Orientation, ScrolledWindow,
    SignalListItemFactory, SingleSelection, StringList,
};
use rand::seq::SliceRandom;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

struct PlaylistCallbacks {
    playlist_id: Option<String>,
    is_custom: bool,
    playlists: Rc<RefCell<PlaylistsManager>>,
    on_play_track: Rc<dyn Fn(Track, Rc<Vec<Track>>)>,
    on_play_next: Rc<dyn Fn(Track)>,
    on_add_queue: Rc<dyn Fn(Track)>,
    on_toggle_favorite: Rc<dyn Fn(String)>,
    on_refresh_playlists: Rc<dyn Fn()>,
    on_remove_from_playlist: Rc<dyn Fn(String, String)>,
    on_prompt_new_playlist: Rc<dyn Fn(String)>,
    on_edit_metadata: Rc<dyn Fn(Track)>,
}

#[derive(Clone)]
struct PlaylistRowSlot {
    fav_btn: Button,
    num_lbl: Label,
    thumb_img: Image,
    title_lbl: Label,
    art_lbl: Label,
    fmt_lbl: Label,
    dur_lbl: Label,
    bound_track: Rc<RefCell<Option<Track>>>,
}

impl PlaylistRowSlot {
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
}

#[allow(dead_code)]
pub struct PlaylistsView {
    container: Box,
    title_label: Label,
    meta_label: Label,
    shuffle_btn: Button,
    rename_btn: Button,
    delete_btn: Button,
    model: StringList,
    tracks_data: Rc<RefCell<Rc<Vec<Track>>>>,
    callbacks: Rc<RefCell<Option<PlaylistCallbacks>>>,
    current_playlist_id: Rc<RefCell<Option<String>>>,
    favorite_ids: Rc<RefCell<HashSet<String>>>,
    bound_rows: Rc<RefCell<HashMap<String, PlaylistRowSlot>>>,
}

impl PlaylistsView {
    pub fn new(
        _on_play_track: impl Fn(Track) + 'static + Clone,
        on_rename_playlist: impl Fn(String, String) + 'static + Clone,
        on_delete_playlist: impl Fn(String) + 'static + Clone,
    ) -> Self {
        let container = Box::new(Orientation::Vertical, 16);
        container.set_vexpand(true);
        container.set_hexpand(true);
        container.set_margin_start(20);
        container.set_margin_end(20);
        container.set_margin_top(16);
        container.set_margin_bottom(16);

        // Header info & action buttons
        let header_hbox = Box::new(Orientation::Horizontal, 12);

        let title_vbox = Box::new(Orientation::Vertical, 2);
        let title_label = Label::new(Some("Playlist"));
        title_label.add_css_class("title");
        title_label.set_halign(gtk::Align::Start);
        title_vbox.append(&title_label);

        let meta_label = Label::new(Some("0 tracks"));
        meta_label.add_css_class("sidebar-count");
        meta_label.set_halign(gtk::Align::Start);
        title_vbox.append(&meta_label);

        header_hbox.append(&title_vbox);

        let spacer = Box::new(Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        header_hbox.append(&spacer);

        let tracks_data: Rc<RefCell<Rc<Vec<Track>>>> = Rc::new(RefCell::new(Rc::new(Vec::new())));
        let callbacks: Rc<RefCell<Option<PlaylistCallbacks>>> = Rc::new(RefCell::new(None));

        // Shuffle button with monochromatic icon
        let shuffle_btn = Button::new();
        let shuf_box = Box::new(Orientation::Horizontal, 6);
        let shuf_icon = Image::from_icon_name("media-playlist-shuffle-symbolic");
        shuf_box.append(&shuf_icon);
        let shuf_lbl = Label::new(Some("Shuffle Playlist"));
        shuf_box.append(&shuf_lbl);
        shuffle_btn.set_child(Some(&shuf_box));
        shuffle_btn.add_css_class("capsule");

        let trks_shuf = Rc::clone(&tracks_data);
        let cbs_shuf = Rc::clone(&callbacks);
        shuffle_btn.connect_clicked(move |_| {
            let mut list = (**trks_shuf.borrow()).clone();
            if !list.is_empty() {
                list.shuffle(&mut rand::thread_rng());
                let first = list[0].clone();
                let on_p = cbs_shuf
                    .borrow()
                    .as_ref()
                    .map(|c| Rc::clone(&c.on_play_track));
                if let Some(f) = on_p {
                    f(first, Rc::new(list));
                }
            }
        });
        header_hbox.append(&shuffle_btn);

        // Rename button
        let rename_btn = Button::new();
        let ren_box = Box::new(Orientation::Horizontal, 6);
        let ren_icon = Image::from_icon_name("document-edit-symbolic");
        ren_icon.set_pixel_size(14);
        ren_box.append(&ren_icon);
        let ren_lbl = Label::new(Some("Rename"));
        ren_box.append(&ren_lbl);
        rename_btn.set_child(Some(&ren_box));
        rename_btn.add_css_class("capsule");
        rename_btn.set_visible(false);

        let current_pl = Rc::new(RefCell::new(None::<String>));
        let cur_pl_ren = Rc::clone(&current_pl);
        let title_lbl_ren = title_label.clone();
        let on_ren = on_rename_playlist;
        rename_btn.connect_clicked(move |_| {
            if let Some(ref id) = *cur_pl_ren.borrow() {
                on_ren(id.clone(), title_lbl_ren.text().to_string());
            }
        });
        header_hbox.append(&rename_btn);

        // Delete button with monochromatic icon
        let delete_btn = Button::new();
        let del_box = Box::new(Orientation::Horizontal, 6);
        let del_icon = Image::from_icon_name("edit-delete-symbolic");
        del_icon.set_pixel_size(14);
        del_box.append(&del_icon);
        let del_lbl = Label::new(Some("Delete"));
        del_box.append(&del_lbl);
        delete_btn.set_child(Some(&del_box));
        delete_btn.add_css_class("flat");
        delete_btn.set_visible(false);

        let cur_pl_clone = Rc::clone(&current_pl);
        let on_del = on_delete_playlist;
        delete_btn.connect_clicked(move |_| {
            if let Some(ref id) = *cur_pl_clone.borrow() {
                on_del(id.clone());
            }
        });
        header_hbox.append(&delete_btn);

        container.append(&header_hbox);

        // Virtualized Tracks List
        let scrolled = ScrolledWindow::new();
        scrolled.set_vexpand(true);
        scrolled.set_hexpand(true);
        scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

        let model = StringList::new(&[]);
        let selection = SingleSelection::new(Some(model.clone()));
        selection.set_autoselect(false);
        selection.set_can_unselect(true);

        let favorite_ids: Rc<RefCell<HashSet<String>>> = Rc::new(RefCell::new(HashSet::new()));
        let bound_rows: Rc<RefCell<HashMap<String, PlaylistRowSlot>>> =
            Rc::new(RefCell::new(HashMap::new()));
        let item_slots: Rc<RefCell<HashMap<usize, PlaylistRowSlot>>> =
            Rc::new(RefCell::new(HashMap::new()));

        let factory = SignalListItemFactory::new();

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
            fav_btn.set_size_request(28, -1);
            row_box.append(&fav_btn);

            let num_lbl = Label::new(Some("01"));
            num_lbl.add_css_class("time-readout");
            num_lbl.set_size_request(28, -1);
            row_box.append(&num_lbl);

            let thumb_img = Image::from_icon_name("media-optical-cd-audio-symbolic");
            thumb_img.add_css_class("miller-row-thumb");
            thumb_img.set_pixel_size(18);
            thumb_img.set_size_request(28, 28);
            row_box.append(&thumb_img);

            let title_lbl = Label::new(None);
            title_lbl.set_halign(gtk::Align::Start);
            title_lbl.set_hexpand(true);
            title_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
            row_box.append(&title_lbl);

            let art_lbl = Label::new(None);
            art_lbl.set_halign(gtk::Align::Start);
            art_lbl.set_size_request(160, -1);
            art_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
            art_lbl.add_css_class("player-artist");
            row_box.append(&art_lbl);

            let fmt_lbl = Label::new(None);
            fmt_lbl.add_css_class("format-badge");
            row_box.append(&fmt_lbl);

            let dur_lbl = Label::new(None);
            dur_lbl.add_css_class("time-readout");
            row_box.append(&dur_lbl);

            let kebab_btn = Button::new();
            kebab_btn.add_css_class("flat");
            let kebab_icon = Image::from_icon_name("view-more-symbolic");
            kebab_icon.set_pixel_size(14);
            kebab_btn.set_child(Some(&kebab_icon));
            kebab_btn.set_size_request(30, -1);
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

            // Kebab button click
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
                        let pl_ctx = c.playlist_id.clone();
                        let rem_cb: Option<Rc<dyn Fn(String, String)>> = if c.is_custom {
                            let op_rem = Rc::clone(&c.on_remove_from_playlist);
                            Some(Rc::new(move |p, t| op_rem(p, t)))
                        } else {
                            None
                        };
                        let pm = Rc::clone(&c.playlists);
                        let on_p = Rc::clone(&c.on_play_track);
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
                            pl_ctx.as_deref(),
                            pm,
                            move |t| on_p(t, Rc::clone(&queue)),
                            move |t| on_n(t),
                            move |t| on_q(t),
                            move |id| on_f(id),
                            move || on_r(),
                            rem_cb,
                            move |id| on_new(id),
                            move |t| on_ed(t),
                        );
                    }
                }
            });

            // Secondary right-click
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
                        let pl_ctx = c.playlist_id.clone();
                        let rem_cb: Option<Rc<dyn Fn(String, String)>> = if c.is_custom {
                            let op_rem = Rc::clone(&c.on_remove_from_playlist);
                            Some(Rc::new(move |p, t| op_rem(p, t)))
                        } else {
                            None
                        };
                        let pm = Rc::clone(&c.playlists);
                        let on_p = Rc::clone(&c.on_play_track);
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
                            pl_ctx.as_deref(),
                            pm,
                            move |t| on_p(t, Rc::clone(&queue)),
                            move |t| on_n(t),
                            move |t| on_q(t),
                            move |id| on_f(id),
                            move || on_r(),
                            rem_cb,
                            move |id| on_new(id),
                            move |t| on_ed(t),
                        );
                    }
                }
            });
            row_box.add_controller(right_click);

            list_item.set_child(Some(&row_box));

            let slot = PlaylistRowSlot {
                fav_btn,
                num_lbl,
                thumb_img,
                title_lbl,
                art_lbl,
                fmt_lbl,
                dur_lbl,
                bound_track,
            };
            slots_setup
                .borrow_mut()
                .insert(list_item.as_ptr() as usize, slot);
        });

        let tracks_bind = Rc::clone(&tracks_data);
        let favs_bind = Rc::clone(&favorite_ids);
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

                    let is_fav = favs_bind.borrow().contains(&track.id);
                    slot.apply_favorite(is_fav);
                    slot.num_lbl.set_text(&format!("{:02}", i + 1));
                    slot.title_lbl.set_text(track.display_title());
                    slot.art_lbl.set_text(track.display_artist());
                    slot.dur_lbl.set_text(&track.formatted_duration());

                    slot.fmt_lbl
                        .set_text(track.dsd_tier_label().unwrap_or(&track.format));
                    slot.fmt_lbl.remove_css_class("dsd");
                    slot.fmt_lbl.remove_css_class("lossy");
                    if track.dsd_tier_label().is_some() {
                        slot.fmt_lbl.add_css_class("dsd");
                    } else if !track.is_lossless() {
                        slot.fmt_lbl.add_css_class("lossy");
                    }

                    ArtworkManager::load_into_image_async(
                        &slot.thumb_img,
                        track,
                        28,
                        28,
                        "media-optical-cd-audio-symbolic",
                        18,
                        false,
                    );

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

        let tracks_list = ListView::new(Some(selection), Some(factory));
        tracks_list.set_single_click_activate(true);
        tracks_list.set_vexpand(true);
        tracks_list.set_hexpand(true);

        let tracks_act = Rc::clone(&tracks_data);
        let cbs_act = Rc::clone(&callbacks);
        tracks_list.connect_activate(move |_, pos| {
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

        scrolled.set_child(Some(&tracks_list));
        container.append(&scrolled);

        Self {
            container,
            title_label,
            meta_label,
            shuffle_btn,
            rename_btn,
            delete_btn,
            model,
            tracks_data,
            callbacks,
            current_playlist_id: current_pl,
            favorite_ids,
            bound_rows,
        }
    }

    pub fn widget(&self) -> &Box {
        &self.container
    }

    pub fn is_viewing_favorites(&self) -> bool {
        self.title_label.text().as_str() == "Favorites"
    }

    pub fn current_playlist_id(&self) -> Option<String> {
        self.current_playlist_id.borrow().clone()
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
        title: &str,
        playlist_id: Option<&str>,
        tracks: &[Track],
        is_custom: bool,
        playlists: Rc<RefCell<PlaylistsManager>>,
        on_play_track: impl Fn(Track, Rc<Vec<Track>>) + 'static + Clone,
        on_play_next: impl Fn(Track) + 'static + Clone,
        on_add_queue: impl Fn(Track) + 'static + Clone,
        on_toggle_favorite: impl Fn(String) + 'static + Clone,
        on_refresh_playlists: impl Fn() + 'static + Clone,
        on_remove_from_playlist: impl Fn(String, String) + 'static + Clone,
        on_prompt_new_playlist: impl Fn(String) + 'static + Clone,
        on_edit_metadata: impl Fn(Track) + 'static + Clone,
    ) {
        self.title_label.set_text(title);
        *self.current_playlist_id.borrow_mut() = playlist_id.map(|s| s.to_string());
        self.rename_btn.set_visible(is_custom);
        self.delete_btn.set_visible(is_custom);

        let total_secs: u64 = tracks.iter().map(|t| t.duration_secs).sum();
        let mins = total_secs / 60;
        let secs = total_secs % 60;
        self.meta_label.set_text(&format!(
            "{} tracks • {:02}:{:02}",
            tracks.len(),
            mins,
            secs
        ));

        *self.favorite_ids.borrow_mut() = playlists.borrow().favorites.iter().cloned().collect();
        *self.tracks_data.borrow_mut() = Rc::new(tracks.to_vec());

        *self.callbacks.borrow_mut() = Some(PlaylistCallbacks {
            playlist_id: playlist_id.map(|s| s.to_string()),
            is_custom,
            playlists,
            on_play_track: Rc::new(on_play_track),
            on_play_next: Rc::new(on_play_next),
            on_add_queue: Rc::new(on_add_queue),
            on_toggle_favorite: Rc::new(on_toggle_favorite),
            on_refresh_playlists: Rc::new(on_refresh_playlists),
            on_remove_from_playlist: Rc::new(on_remove_from_playlist),
            on_prompt_new_playlist: Rc::new(on_prompt_new_playlist),
            on_edit_metadata: Rc::new(on_edit_metadata),
        });

        let idx_strings: Vec<String> = (0..tracks.len()).map(|i| i.to_string()).collect();
        let idx_refs: Vec<&str> = idx_strings.iter().map(|s| s.as_str()).collect();
        self.model.splice(0, self.model.n_items(), &idx_refs);
    }
}
