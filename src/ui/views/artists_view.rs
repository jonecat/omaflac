use crate::library::playlist::PlaylistsManager;
use crate::library::track::Track;
use crate::library::Library;
use crate::ui::artwork::ArtworkManager;
use crate::ui::components::track_menu::TrackMenu;
use gtk::prelude::*;
use gtk::{
    Box, Button, GestureClick, Image, Label, ListBox, ListBoxRow, ListItem, ListView, Orientation,
    Paned, ScrolledWindow, SignalListItemFactory, SingleSelection, StringList,
};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

struct ArtistNode {
    name: String,
    albums: Vec<(String, Rc<Vec<Track>>)>,
    all_tracks: Rc<Vec<Track>>,
}

struct ArtistsCallbacks {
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
struct ArtistRowSlot {
    thumb_img: Image,
    name_lbl: Label,
    count_lbl: Label,
}

#[derive(Clone)]
struct MillerSongRowSlot {
    fav_btn: Button,
    num_lbl: Label,
    thumb_img: Image,
    title_lbl: Label,
    dr_lbl: Label,
    fmt_lbl: Label,
    dur_lbl: Label,
    bound_track: Rc<RefCell<Option<Track>>>,
}

impl MillerSongRowSlot {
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

    fn apply_dr(&self, score: Option<u32>) {
        self.dr_lbl.remove_css_class("dr-audiophile");
        self.dr_lbl.remove_css_class("dr-great");
        self.dr_lbl.remove_css_class("dr-moderate");
        self.dr_lbl.remove_css_class("dr-compressed");
        self.dr_lbl.remove_css_class("dr-severe");

        if let Some(s) = score {
            let cat = crate::audio::dynamic_range::DynamicRangeRatingCategory::for_score(s);
            self.dr_lbl.set_text(&format!("DR{}", s));
            self.dr_lbl.add_css_class(cat.css_class());
            self.dr_lbl.set_visible(true);
        } else {
            self.dr_lbl.set_visible(false);
        }
    }
}

pub struct ArtistsView {
    container: Paned,
    artists_model: StringList,
    artists_selection: SingleSelection,
    albums_list: ListBox,
    songs_model: StringList,
    artists_count: Label,
    albums_count: Label,
    songs_count: Label,
    hierarchy_data: Rc<RefCell<Vec<ArtistNode>>>,
    active_artist_idx: Rc<Cell<Option<usize>>>,
    songs_tracks_data: Rc<RefCell<Rc<Vec<Track>>>>,
    callbacks: Rc<RefCell<Option<ArtistsCallbacks>>>,
    is_updating: Rc<Cell<bool>>,
    current_artist: Rc<RefCell<Option<String>>>,
    current_album: Rc<RefCell<Option<String>>>,
    favorite_ids: Rc<RefCell<HashSet<String>>>,
    dr_overrides: Rc<RefCell<HashMap<String, u32>>>,
    bound_song_rows: Rc<RefCell<HashMap<String, MillerSongRowSlot>>>,
}

impl ArtistsView {
    pub fn new(
        artists_width: i32,
        albums_width: i32,
        on_columns_resized: impl Fn(i32, i32) + 'static + Clone,
    ) -> Self {
        // Outer paned: Column 1 (Artists) vs (Column 2 (Albums) + Column 3 (Songs))
        let paned_outer = Paned::new(Orientation::Horizontal);
        paned_outer.set_position(artists_width);
        paned_outer.set_vexpand(true);
        paned_outer.set_hexpand(true);
        paned_outer.set_resize_start_child(false);
        paned_outer.set_shrink_start_child(true);
        paned_outer.set_resize_end_child(true);
        paned_outer.set_shrink_end_child(true);

        let paned_inner = Paned::new(Orientation::Horizontal);
        paned_inner.set_position(albums_width);
        paned_inner.set_vexpand(true);
        paned_inner.set_hexpand(true);
        paned_inner.set_resize_start_child(false);
        paned_inner.set_shrink_start_child(true);
        paned_inner.set_resize_end_child(true);
        paned_inner.set_shrink_end_child(true);

        let pi_c1 = paned_inner.clone();
        let cb1 = on_columns_resized.clone();
        paned_outer.connect_notify_local(Some("position"), move |p, _| {
            cb1(p.position(), pi_c1.position());
        });

        let po_c2 = paned_outer.clone();
        let cb2 = on_columns_resized;
        paned_inner.connect_notify_local(Some("position"), move |p, _| {
            cb2(po_c2.position(), p.position());
        });

        let make_column_shell = |icon_name: &str, title: &str| {
            let col_box = Box::new(Orientation::Vertical, 0);
            col_box.set_vexpand(true);
            col_box.set_hexpand(true);

            let header = Box::new(Orientation::Horizontal, 8);
            header.add_css_class("miller-col-header");

            let icon = Image::from_icon_name(icon_name);
            header.append(&icon);

            let heading = Label::new(Some(title));
            heading.add_css_class("miller-col-title");
            heading.set_halign(gtk::Align::Start);
            heading.set_hexpand(true);
            header.append(&heading);

            let count_lbl = Label::new(Some("0"));
            count_lbl.add_css_class("sidebar-count");
            header.append(&count_lbl);

            col_box.append(&header);

            let scrolled = ScrolledWindow::new();
            scrolled.set_vexpand(true);
            scrolled.set_hexpand(true);
            scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
            col_box.append(&scrolled);

            (col_box, scrolled, count_lbl)
        };

        let (col1, artists_scroll, artists_count) =
            make_column_shell("avatar-default-symbolic", "ARTISTS");
        let (col2, albums_scroll, albums_count) =
            make_column_shell("media-optical-cd-audio-symbolic", "ALBUMS");
        let (col3, songs_scroll, songs_count) =
            make_column_shell("audio-x-generic-symbolic", "SONGS");

        let hierarchy_data: Rc<RefCell<Vec<ArtistNode>>> = Rc::new(RefCell::new(Vec::new()));
        let active_artist_idx: Rc<Cell<Option<usize>>> = Rc::new(Cell::new(None));
        let songs_tracks_data: Rc<RefCell<Rc<Vec<Track>>>> =
            Rc::new(RefCell::new(Rc::new(Vec::new())));
        let callbacks: Rc<RefCell<Option<ArtistsCallbacks>>> = Rc::new(RefCell::new(None));
        let is_updating = Rc::new(Cell::new(false));
        let current_artist: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let current_album: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let favorite_ids: Rc<RefCell<HashSet<String>>> = Rc::new(RefCell::new(HashSet::new()));
        let dr_overrides: Rc<RefCell<HashMap<String, u32>>> = Rc::new(RefCell::new(HashMap::new()));
        let bound_song_rows: Rc<RefCell<HashMap<String, MillerSongRowSlot>>> =
            Rc::new(RefCell::new(HashMap::new()));

        // Column 1: Virtualized Artists ListView
        let artists_model = StringList::new(&[]);
        let artists_selection = SingleSelection::new(Some(artists_model.clone()));
        artists_selection.set_autoselect(false);
        artists_selection.set_can_unselect(false);

        let artist_slots: Rc<RefCell<HashMap<usize, ArtistRowSlot>>> =
            Rc::new(RefCell::new(HashMap::new()));
        let artists_factory = SignalListItemFactory::new();

        let art_slots_setup = Rc::clone(&artist_slots);
        artists_factory.connect_setup(move |_, obj| {
            let list_item = match obj.downcast_ref::<ListItem>() {
                Some(li) => li,
                None => return,
            };
            let row_box = Box::new(Orientation::Horizontal, 10);
            row_box.add_css_class("miller-row");

            let thumb_img = Image::from_icon_name("avatar-default-symbolic");
            thumb_img.add_css_class("miller-row-thumb");
            thumb_img.set_pixel_size(20);
            thumb_img.set_size_request(32, 32);
            row_box.append(&thumb_img);

            let name_lbl = Label::new(None);
            name_lbl.set_halign(gtk::Align::Start);
            name_lbl.set_hexpand(true);
            name_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
            row_box.append(&name_lbl);

            let count_lbl = Label::new(Some("0"));
            count_lbl.add_css_class("sidebar-count");
            row_box.append(&count_lbl);

            let chevron = Label::new(Some("›"));
            chevron.add_css_class("miller-chevron");
            row_box.append(&chevron);

            list_item.set_child(Some(&row_box));
            art_slots_setup.borrow_mut().insert(
                list_item.as_ptr() as usize,
                ArtistRowSlot {
                    thumb_img,
                    name_lbl,
                    count_lbl,
                },
            );
        });

        let hier_bind = Rc::clone(&hierarchy_data);
        let art_slots_bind = Rc::clone(&artist_slots);
        artists_factory.connect_bind(move |_, obj| {
            let list_item = match obj.downcast_ref::<ListItem>() {
                Some(li) => li,
                None => return,
            };
            let idx = list_item
                .item()
                .and_downcast::<gtk::StringObject>()
                .and_then(|so| so.string().parse::<usize>().ok());
            let slot_opt = art_slots_bind
                .borrow()
                .get(&(list_item.as_ptr() as usize))
                .cloned();
            if let (Some(i), Some(slot)) = (idx, slot_opt) {
                let guard = hier_bind.borrow();
                if let Some(artist) = guard.get(i) {
                    slot.name_lbl.set_text(&artist.name);
                    slot.count_lbl
                        .set_text(&artist.all_tracks.len().to_string());
                    if let Some(first_t) = artist.all_tracks.first() {
                        ArtworkManager::load_into_image_async(
                            &slot.thumb_img,
                            first_t,
                            32,
                            32,
                            "avatar-default-symbolic",
                            20,
                            false,
                        );
                    } else {
                        slot.thumb_img
                            .set_icon_name(Some("avatar-default-symbolic"));
                        slot.thumb_img.set_pixel_size(20);
                    }
                }
            }
        });

        let art_slots_teardown = Rc::clone(&artist_slots);
        artists_factory.connect_teardown(move |_, obj| {
            if let Some(li) = obj.downcast_ref::<ListItem>() {
                art_slots_teardown
                    .borrow_mut()
                    .remove(&(li.as_ptr() as usize));
            }
        });

        let artists_lv = ListView::new(Some(artists_selection.clone()), Some(artists_factory));
        artists_lv.set_vexpand(true);
        artists_lv.set_hexpand(true);
        artists_scroll.set_child(Some(&artists_lv));

        // Column 2: Albums ListBox (single artist's albums, supports blank-area deselection)
        let albums_list = ListBox::new();
        albums_list.set_selection_mode(gtk::SelectionMode::Single);
        albums_list.set_activate_on_single_click(true);
        albums_scroll.set_child(Some(&albums_list));

        // Column 3: Virtualized Songs ListView
        let songs_model = StringList::new(&[]);
        let songs_selection = SingleSelection::new(Some(songs_model.clone()));
        songs_selection.set_autoselect(false);
        songs_selection.set_can_unselect(true);

        let song_slots: Rc<RefCell<HashMap<usize, MillerSongRowSlot>>> =
            Rc::new(RefCell::new(HashMap::new()));
        let songs_factory = SignalListItemFactory::new();

        let cbs_setup = Rc::clone(&callbacks);
        let trks_setup = Rc::clone(&songs_tracks_data);
        let s_slots_setup = Rc::clone(&song_slots);
        songs_factory.connect_setup(move |_, obj| {
            let list_item = match obj.downcast_ref::<ListItem>() {
                Some(li) => li,
                None => return,
            };

            let s_box = Box::new(Orientation::Horizontal, 10);
            s_box.add_css_class("miller-row");

            let fav_btn = Button::from_icon_name("non-starred-symbolic");
            fav_btn.add_css_class("flat");
            fav_btn.add_css_class("star-btn");
            fav_btn.set_size_request(24, -1);
            s_box.append(&fav_btn);

            let num_lbl = Label::new(Some("--"));
            num_lbl.add_css_class("time-readout");
            num_lbl.set_size_request(24, -1);
            s_box.append(&num_lbl);

            let thumb_img = Image::from_icon_name("audio-x-generic-symbolic");
            thumb_img.add_css_class("miller-row-thumb");
            thumb_img.set_pixel_size(20);
            thumb_img.set_size_request(32, 32);
            s_box.append(&thumb_img);

            let title_lbl = Label::new(None);
            title_lbl.set_halign(gtk::Align::Start);
            title_lbl.set_hexpand(true);
            title_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
            s_box.append(&title_lbl);

            let dr_lbl = Label::new(None);
            dr_lbl.add_css_class("dr-badge");
            dr_lbl.set_visible(false);
            s_box.append(&dr_lbl);

            let fmt_lbl = Label::new(None);
            fmt_lbl.add_css_class("format-badge");
            s_box.append(&fmt_lbl);

            let dur_lbl = Label::new(None);
            dur_lbl.add_css_class("time-readout");
            s_box.append(&dur_lbl);

            let kebab_btn = Button::new();
            kebab_btn.add_css_class("flat");
            let kebab_icon = Image::from_icon_name("view-more-symbolic");
            kebab_icon.set_pixel_size(14);
            kebab_btn.set_child(Some(&kebab_icon));
            kebab_btn.set_cursor_from_name(Some("pointer"));
            s_box.append(&kebab_btn);

            let bound_track: Rc<RefCell<Option<Track>>> = Rc::new(RefCell::new(None));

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

            let bt_keb = Rc::clone(&bound_track);
            let cbs_keb = Rc::clone(&cbs_setup);
            let trks_keb = Rc::clone(&trks_setup);
            let kb_anchor = kebab_btn.clone();
            kebab_btn.connect_clicked(move |_| {
                let track_opt = bt_keb.borrow().clone();
                if let Some(track) = track_opt {
                    let cbs_guard = cbs_keb.borrow();
                    if let Some(ref c) = *cbs_guard {
                        let queue = Rc::clone(&trks_keb.borrow());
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

            let bt_rc = Rc::clone(&bound_track);
            let cbs_rc = Rc::clone(&cbs_setup);
            let trks_rc = Rc::clone(&trks_setup);
            let row_anchor = s_box.clone();
            let right_click = GestureClick::new();
            right_click.set_button(3);
            right_click.connect_pressed(move |_, _, x, y| {
                let track_opt = bt_rc.borrow().clone();
                if let Some(track) = track_opt {
                    let cbs_guard = cbs_rc.borrow();
                    if let Some(ref c) = *cbs_guard {
                        let queue = Rc::clone(&trks_rc.borrow());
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
            s_box.add_controller(right_click);

            list_item.set_child(Some(&s_box));
            s_slots_setup.borrow_mut().insert(
                list_item.as_ptr() as usize,
                MillerSongRowSlot {
                    fav_btn,
                    num_lbl,
                    thumb_img,
                    title_lbl,
                    dr_lbl,
                    fmt_lbl,
                    dur_lbl,
                    bound_track,
                },
            );
        });

        let trks_bind = Rc::clone(&songs_tracks_data);
        let favs_bind = Rc::clone(&favorite_ids);
        let dr_bind = Rc::clone(&dr_overrides);
        let bound_bind = Rc::clone(&bound_song_rows);
        let s_slots_bind = Rc::clone(&song_slots);
        songs_factory.connect_bind(move |_, obj| {
            let list_item = match obj.downcast_ref::<ListItem>() {
                Some(li) => li,
                None => return,
            };
            let idx = list_item
                .item()
                .and_downcast::<gtk::StringObject>()
                .and_then(|so| so.string().parse::<usize>().ok());
            let slot_opt = s_slots_bind
                .borrow()
                .get(&(list_item.as_ptr() as usize))
                .cloned();
            if let (Some(i), Some(slot)) = (idx, slot_opt) {
                let guard = trks_bind.borrow();
                if let Some(track) = guard.get(i) {
                    *slot.bound_track.borrow_mut() = Some(track.clone());

                    let is_fav = favs_bind.borrow().contains(&track.id);
                    slot.apply_favorite(is_fav);

                    let num = track
                        .track_number
                        .map(|n| format!("{:02}", n))
                        .unwrap_or_else(|| "--".to_string());
                    slot.num_lbl.set_text(&num);
                    slot.title_lbl.set_text(track.display_title());
                    slot.dur_lbl.set_text(&track.formatted_duration());

                    let dr_score = dr_bind
                        .borrow()
                        .get(&track.id)
                        .copied()
                        .or(track.dynamic_range);
                    slot.apply_dr(dr_score);

                    let fmt_text = track.dsd_tier_label().unwrap_or(&track.format).to_uppercase();
                    slot.fmt_lbl.set_text(&fmt_text);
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
                        32,
                        32,
                        "audio-x-generic-symbolic",
                        20,
                        false,
                    );

                    bound_bind.borrow_mut().insert(track.id.clone(), slot);
                }
            }
        });

        let bound_unbind = Rc::clone(&bound_song_rows);
        let s_slots_unbind = Rc::clone(&song_slots);
        songs_factory.connect_unbind(move |_, obj| {
            let list_item = match obj.downcast_ref::<ListItem>() {
                Some(li) => li,
                None => return,
            };
            let slot_opt = s_slots_unbind
                .borrow()
                .get(&(list_item.as_ptr() as usize))
                .cloned();
            if let Some(slot) = slot_opt {
                if let Some(prev) = slot.bound_track.borrow_mut().take() {
                    bound_unbind.borrow_mut().remove(&prev.id);
                }
            }
        });

        let s_slots_teardown = Rc::clone(&song_slots);
        songs_factory.connect_teardown(move |_, obj| {
            if let Some(li) = obj.downcast_ref::<ListItem>() {
                s_slots_teardown
                    .borrow_mut()
                    .remove(&(li.as_ptr() as usize));
            }
        });

        let songs_lv = ListView::new(Some(songs_selection), Some(songs_factory));
        songs_lv.set_single_click_activate(true);
        songs_lv.set_vexpand(true);
        songs_lv.set_hexpand(true);

        let trks_act = Rc::clone(&songs_tracks_data);
        let cbs_act = Rc::clone(&callbacks);
        songs_lv.connect_activate(move |_, pos| {
            let queue = Rc::clone(&trks_act.borrow());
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

        songs_scroll.set_child(Some(&songs_lv));

        // Album selection handler (fires once per single click)
        let hier_alb = Rc::clone(&hierarchy_data);
        let act_art_alb = Rc::clone(&active_artist_idx);
        let cur_alb_sel = Rc::clone(&current_album);
        let s_model_alb = songs_model.clone();
        let s_trks_alb = Rc::clone(&songs_tracks_data);
        let s_cnt_alb = songs_count.clone();
        let is_upd_alb = Rc::clone(&is_updating);
        albums_list.connect_row_activated(move |_, row| {
            if is_upd_alb.get() {
                return;
            }
            let alb_idx = row.index() as usize;
            if let Some(art_idx) = act_art_alb.get() {
                let guard = hier_alb.borrow();
                if let Some(artist) = guard.get(art_idx) {
                    if let Some((alb_name, alb_tracks)) = artist.albums.get(alb_idx) {
                        *cur_alb_sel.borrow_mut() = Some(alb_name.clone());
                        Self::set_songs_slice(&s_model_alb, &s_trks_alb, &s_cnt_alb, alb_tracks);
                    }
                }
            }
        });

        // Blank-area click on albums list (attached ONCE, never leaked across updates)
        let blank_click = GestureClick::new();
        let alb_l_blank = albums_list.clone();
        let hier_blank = Rc::clone(&hierarchy_data);
        let act_art_blank = Rc::clone(&active_artist_idx);
        let cur_alb_blank = Rc::clone(&current_album);
        let s_model_blank = songs_model.clone();
        let s_trks_blank = Rc::clone(&songs_tracks_data);
        let s_cnt_blank = songs_count.clone();
        blank_click.connect_released(move |_, _, _, y| {
            if alb_l_blank.row_at_y(y as i32).is_none() {
                alb_l_blank.unselect_all();
                *cur_alb_blank.borrow_mut() = None;
                if let Some(art_idx) = act_art_blank.get() {
                    let guard = hier_blank.borrow();
                    if let Some(artist) = guard.get(art_idx) {
                        Self::set_songs_slice(
                            &s_model_blank,
                            &s_trks_blank,
                            &s_cnt_blank,
                            &artist.all_tracks,
                        );
                    }
                }
            }
        });
        albums_list.add_controller(blank_click);

        // Artist selection change handler
        let is_upd_sel = Rc::clone(&is_updating);
        let hier_sel = Rc::clone(&hierarchy_data);
        let act_art_sel = Rc::clone(&active_artist_idx);
        let cur_art_sel = Rc::clone(&current_artist);
        let cur_alb_for_art = Rc::clone(&current_album);
        let alb_list_sel = albums_list.clone();
        let alb_cnt_sel = albums_count.clone();
        let s_model_sel = songs_model.clone();
        let s_trks_sel = Rc::clone(&songs_tracks_data);
        let s_cnt_sel = songs_count.clone();
        artists_selection.connect_selected_notify(move |sel| {
            if is_upd_sel.get() {
                return;
            }
            let pos = sel.selected();
            if pos == gtk::INVALID_LIST_POSITION {
                return;
            }
            *cur_alb_for_art.borrow_mut() = None;
            Self::populate_artist_columns(
                pos as usize,
                None,
                &hier_sel,
                &act_art_sel,
                &cur_art_sel,
                &cur_alb_for_art,
                &is_upd_sel,
                &alb_list_sel,
                &alb_cnt_sel,
                &s_model_sel,
                &s_trks_sel,
                &s_cnt_sel,
            );
        });

        paned_inner.set_start_child(Some(&col2));
        paned_inner.set_end_child(Some(&col3));

        paned_outer.set_start_child(Some(&col1));
        paned_outer.set_end_child(Some(&paned_inner));

        Self {
            container: paned_outer,
            artists_model,
            artists_selection,
            albums_list,
            songs_model,
            artists_count,
            albums_count,
            songs_count,
            hierarchy_data,
            active_artist_idx,
            songs_tracks_data,
            callbacks,
            is_updating,
            current_artist,
            current_album,
            favorite_ids,
            dr_overrides,
            bound_song_rows,
        }
    }

    fn set_songs_slice(
        songs_model: &StringList,
        songs_tracks_data: &Rc<RefCell<Rc<Vec<Track>>>>,
        songs_count: &Label,
        tracks: &Rc<Vec<Track>>,
    ) {
        songs_count.set_text(&tracks.len().to_string());
        *songs_tracks_data.borrow_mut() = Rc::clone(tracks);
        let idx_strings: Vec<String> = (0..tracks.len()).map(|i| i.to_string()).collect();
        let idx_refs: Vec<&str> = idx_strings.iter().map(|s| s.as_str()).collect();
        songs_model.splice(0, songs_model.n_items(), &idx_refs);
    }

    #[allow(clippy::too_many_arguments)]
    fn populate_artist_columns(
        art_idx: usize,
        restore_album: Option<String>,
        hierarchy_data: &Rc<RefCell<Vec<ArtistNode>>>,
        active_artist_idx: &Rc<Cell<Option<usize>>>,
        current_artist: &Rc<RefCell<Option<String>>>,
        current_album: &Rc<RefCell<Option<String>>>,
        is_updating: &Rc<Cell<bool>>,
        albums_list: &ListBox,
        albums_count: &Label,
        songs_model: &StringList,
        songs_tracks_data: &Rc<RefCell<Rc<Vec<Track>>>>,
        songs_count: &Label,
    ) {
        let prev_upd = is_updating.get();
        is_updating.set(true);

        while let Some(child) = albums_list.first_child() {
            albums_list.remove(&child);
        }

        let guard = hierarchy_data.borrow();
        let Some(artist) = guard.get(art_idx) else {
            active_artist_idx.set(None);
            albums_count.set_text("0");
            let empty = Rc::new(Vec::new());
            Self::set_songs_slice(songs_model, songs_tracks_data, songs_count, &empty);
            is_updating.set(prev_upd);
            return;
        };

        active_artist_idx.set(Some(art_idx));
        *current_artist.borrow_mut() = Some(artist.name.clone());
        albums_count.set_text(&artist.albums.len().to_string());

        let mut restore_row: Option<(ListBoxRow, String, Rc<Vec<Track>>)> = None;

        for (album_name, album_tracks) in &artist.albums {
            let a_row = ListBoxRow::new();
            let a_box = Box::new(Orientation::Horizontal, 10);
            a_box.add_css_class("miller-row");

            let thumb = Image::from_icon_name("media-optical-cd-audio-symbolic");
            thumb.add_css_class("miller-row-thumb");
            thumb.set_pixel_size(20);
            thumb.set_size_request(32, 32);
            if let Some(first_t) = album_tracks.first() {
                ArtworkManager::load_into_image_async(
                    &thumb,
                    first_t,
                    32,
                    32,
                    "media-optical-cd-audio-symbolic",
                    20,
                    false,
                );
            }
            a_box.append(&thumb);

            let a_label = Label::new(Some(album_name));
            a_label.set_halign(gtk::Align::Start);
            a_label.set_hexpand(true);
            a_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            a_box.append(&a_label);

            let a_count = Label::new(Some(&album_tracks.len().to_string()));
            a_count.add_css_class("sidebar-count");
            a_box.append(&a_count);

            let a_chev = Label::new(Some("›"));
            a_chev.add_css_class("miller-chevron");
            a_box.append(&a_chev);

            a_row.set_child(Some(&a_box));

            if restore_album.as_deref() == Some(album_name.as_str()) {
                restore_row = Some((a_row.clone(), album_name.clone(), Rc::clone(album_tracks)));
            }

            albums_list.append(&a_row);
        }

        let all_tracks = Rc::clone(&artist.all_tracks);
        drop(guard);

        if let Some((row, alb_name, alb_tracks)) = restore_row {
            albums_list.select_row(Some(&row));
            *current_album.borrow_mut() = Some(alb_name);
            Self::set_songs_slice(songs_model, songs_tracks_data, songs_count, &alb_tracks);
        } else {
            albums_list.unselect_all();
            *current_album.borrow_mut() = None;
            Self::set_songs_slice(songs_model, songs_tracks_data, songs_count, &all_tracks);
        }

        is_updating.set(prev_upd);
    }

    pub fn widget(&self) -> &Paned {
        &self.container
    }

    pub fn set_favorite_state(&self, track_id: &str, is_fav: bool) {
        if is_fav {
            self.favorite_ids.borrow_mut().insert(track_id.to_string());
        } else {
            self.favorite_ids.borrow_mut().remove(track_id);
        }
        if let Some(slot) = self.bound_song_rows.borrow().get(track_id) {
            slot.apply_favorite(is_fav);
        }
    }

    pub fn update_track_dr(&self, track_id: &str, score: u32) {
        self.dr_overrides
            .borrow_mut()
            .insert(track_id.to_string(), score);
        if let Some(slot) = self.bound_song_rows.borrow().get(track_id) {
            slot.apply_dr(Some(score));
        }
    }

    pub fn update(
        &self,
        library: &Library,
        playlists: Rc<RefCell<PlaylistsManager>>,
        on_play_track: impl Fn(Track, Rc<Vec<Track>>) + 'static + Clone,
        on_play_next: impl Fn(Track) + 'static + Clone,
        on_add_queue: impl Fn(Track) + 'static + Clone,
        on_toggle_favorite: impl Fn(String) + 'static + Clone,
        on_refresh_playlists: impl Fn() + 'static + Clone,
        on_prompt_new_playlist_with_track: impl Fn(String) + 'static + Clone,
        on_edit_metadata: impl Fn(Track) + 'static + Clone,
    ) {
        let saved_artist = self.current_artist.borrow().clone();
        let saved_album = self.current_album.borrow().clone();

        *self.favorite_ids.borrow_mut() = playlists.borrow().favorites.iter().cloned().collect();
        self.dr_overrides.borrow_mut().clear();

        *self.callbacks.borrow_mut() = Some(ArtistsCallbacks {
            playlists,
            on_play_track: Rc::new(on_play_track),
            on_play_next: Rc::new(on_play_next),
            on_add_queue: Rc::new(on_add_queue),
            on_toggle_favorite: Rc::new(on_toggle_favorite),
            on_refresh_playlists: Rc::new(on_refresh_playlists),
            on_prompt_new_playlist: Rc::new(on_prompt_new_playlist_with_track),
            on_edit_metadata: Rc::new(on_edit_metadata),
        });

        let nodes: Vec<ArtistNode> = library
            .artists_hierarchy()
            .into_iter()
            .map(|entry| ArtistNode {
                name: entry.name,
                albums: entry
                    .albums
                    .into_iter()
                    .map(|(alb, trks)| (alb, Rc::new(trks)))
                    .collect(),
                all_tracks: Rc::new(entry.all_tracks),
            })
            .collect();

        let artist_len = nodes.len();
        self.artists_count.set_text(&artist_len.to_string());

        let target_idx = if let Some(ref sa) = saved_artist {
            nodes
                .iter()
                .position(|n| n.name.eq_ignore_ascii_case(sa))
                .map(|idx| (idx, saved_album))
        } else {
            None
        }
        .or_else(|| if artist_len > 0 { Some((0, None)) } else { None });

        *self.hierarchy_data.borrow_mut() = nodes;

        self.is_updating.set(true);
        let idx_strings: Vec<String> = (0..artist_len).map(|i| i.to_string()).collect();
        let idx_refs: Vec<&str> = idx_strings.iter().map(|s| s.as_str()).collect();
        self.artists_model
            .splice(0, self.artists_model.n_items(), &idx_refs);

        if let Some((idx, restore_alb)) = target_idx {
            self.artists_selection.set_selected(idx as u32);
            Self::populate_artist_columns(
                idx,
                restore_alb,
                &self.hierarchy_data,
                &self.active_artist_idx,
                &self.current_artist,
                &self.current_album,
                &self.is_updating,
                &self.albums_list,
                &self.albums_count,
                &self.songs_model,
                &self.songs_tracks_data,
                &self.songs_count,
            );
        } else {
            self.artists_selection
                .set_selected(gtk::INVALID_LIST_POSITION);
            self.active_artist_idx.set(None);
            while let Some(child) = self.albums_list.first_child() {
                self.albums_list.remove(&child);
            }
            self.albums_count.set_text("0");
            let empty = Rc::new(Vec::new());
            Self::set_songs_slice(
                &self.songs_model,
                &self.songs_tracks_data,
                &self.songs_count,
                &empty,
            );
        }
        self.is_updating.set(false);
    }
}
