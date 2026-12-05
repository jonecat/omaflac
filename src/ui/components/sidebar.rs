use crate::library::playlist::PlaylistsManager;
use gtk::prelude::*;
use gtk::{Box, Button, Image, Label, ListBox, ListBoxRow, Orientation, ScrolledWindow};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavigationTarget {
    Artists,
    Albums,
    Songs,
    Visualizer,
    Health,
    Favorites,
    RecentlyPlayed,
    Playlist(String),
}

pub struct Sidebar {
    container: ScrolledWindow,
    artists_count: Label,
    albums_count: Label,
    songs_count: Label,
    playlists_box: Box,
    selected_target: Rc<RefCell<NavigationTarget>>,
    rows: Vec<(NavigationTarget, ListBoxRow)>,
    playlist_buttons: Rc<RefCell<Vec<(String, Button)>>>,
}

impl Sidebar {
    pub fn new(
        on_navigate: impl Fn(NavigationTarget) + 'static + Clone,
        on_new_playlist: impl Fn() + 'static,
        on_refresh_library: impl Fn() + 'static + Clone,
    ) -> Self {
        let container = ScrolledWindow::new();
        container.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        container.set_size_request(200, -1);
        container.set_vexpand(true);
        container.set_hexpand(false);
        container.add_css_class("sidebar");

        let vbox = Box::new(Orientation::Vertical, 4);
        vbox.set_vexpand(true);

        let selected = Rc::new(RefCell::new(NavigationTarget::Artists));
        let mut rows = Vec::new();

        // Helper to construct a clean monochromatic row
        let make_item = |icon_name: &str, title: &str, count_widget: Option<&Label>, target: NavigationTarget| {
            let row = ListBoxRow::new();
            row.set_activatable(true);
            row.set_cursor_from_name(Some("pointer"));
            let row_box = Box::new(Orientation::Horizontal, 10);
            row_box.add_css_class("sidebar-item");

            let icon = Image::from_icon_name(icon_name);
            icon.set_pixel_size(15);
            row_box.append(&icon);

            let label = Label::new(Some(title));
            label.set_halign(gtk::Align::Start);
            label.set_hexpand(true);
            row_box.append(&label);

            if let Some(cw) = count_widget {
                row_box.append(cw);
            }

            row.set_child(Some(&row_box));

            (row, target)
        };

        // 1. LIBRARY Header
        let lib_heading = Label::new(Some("LIBRARY"));
        lib_heading.add_css_class("sidebar-heading");
        lib_heading.set_halign(gtk::Align::Start);
        vbox.append(&lib_heading);

        let list_box = ListBox::new();
        list_box.set_selection_mode(gtk::SelectionMode::None);
        list_box.set_activate_on_single_click(true);

        let artists_count = Label::new(Some("0"));
        artists_count.add_css_class("sidebar-count");
        let albums_count = Label::new(Some("0"));
        albums_count.add_css_class("sidebar-count");
        let songs_count = Label::new(Some("0"));
        songs_count.add_css_class("sidebar-count");

        let (row_art, t_art) = make_item("avatar-default-symbolic", "Artists", Some(&artists_count), NavigationTarget::Artists);
        list_box.append(&row_art);
        rows.push((t_art, row_art));

        let (row_alb, t_alb) = make_item("media-optical-cd-audio-symbolic", "Albums", Some(&albums_count), NavigationTarget::Albums);
        list_box.append(&row_alb);
        rows.push((t_alb, row_alb));

        let (row_sng, t_sng) = make_item("audio-x-generic-symbolic", "Songs", Some(&songs_count), NavigationTarget::Songs);
        list_box.append(&row_sng);
        rows.push((t_sng, row_sng));

        let (row_hlt, t_hlt) = make_item("emblem-default-symbolic", "Health", None, NavigationTarget::Health);
        list_box.append(&row_hlt);
        rows.push((t_hlt, row_hlt));

        let lib_targets = [
            NavigationTarget::Artists,
            NavigationTarget::Albums,
            NavigationTarget::Songs,
            NavigationTarget::Health,
        ];
        let nav_lib = on_navigate.clone();
        list_box.connect_row_activated(move |_, row| {
            let idx = row.index();
            if idx >= 0 {
                if let Some(target) = lib_targets.get(idx as usize) {
                    nav_lib(target.clone());
                }
            }
        });

        vbox.append(&list_box);

        // 2. NOW PLAYING Header
        let np_heading = Label::new(Some("NOW PLAYING"));
        np_heading.add_css_class("sidebar-heading");
        np_heading.set_halign(gtk::Align::Start);
        np_heading.set_margin_top(8);
        vbox.append(&np_heading);

        let np_list = ListBox::new();
        np_list.set_selection_mode(gtk::SelectionMode::None);
        np_list.set_activate_on_single_click(true);

        let (row_viz, t_viz) = make_item("utilities-system-monitor-symbolic", "Visualizer", None, NavigationTarget::Visualizer);
        np_list.append(&row_viz);
        rows.push((t_viz, row_viz));

        let nav_np = on_navigate.clone();
        np_list.connect_row_activated(move |_, row| {
            if row.index() == 0 {
                nav_np(NavigationTarget::Visualizer);
            }
        });

        vbox.append(&np_list);

        // 3. PLAYLISTS Header
        let pl_heading = Label::new(Some("PLAYLISTS"));
        pl_heading.add_css_class("sidebar-heading");
        pl_heading.set_halign(gtk::Align::Start);
        pl_heading.set_margin_top(8);
        vbox.append(&pl_heading);

        let pl_list = ListBox::new();
        pl_list.set_selection_mode(gtk::SelectionMode::None);
        pl_list.set_activate_on_single_click(true);

        let (row_fav, t_fav) = make_item("starred-symbolic", "Favorites", None, NavigationTarget::Favorites);
        pl_list.append(&row_fav);
        rows.push((t_fav, row_fav));

        let (row_rec, t_rec) = make_item("document-open-recent-symbolic", "Recently Played", None, NavigationTarget::RecentlyPlayed);
        pl_list.append(&row_rec);
        rows.push((t_rec, row_rec));

        let pl_targets = [
            NavigationTarget::Favorites,
            NavigationTarget::RecentlyPlayed,
        ];
        let nav_pl = on_navigate.clone();
        pl_list.connect_row_activated(move |_, row| {
            let idx = row.index();
            if idx >= 0 {
                if let Some(target) = pl_targets.get(idx as usize) {
                    nav_pl(target.clone());
                }
            }
        });

        vbox.append(&pl_list);

        let playlists_box = Box::new(Orientation::Vertical, 2);
        vbox.append(&playlists_box);

        let new_pl_btn = Button::new();
        new_pl_btn.add_css_class("flat");
        new_pl_btn.set_halign(gtk::Align::Start);
        new_pl_btn.set_margin_top(4);
        new_pl_btn.set_cursor_from_name(Some("pointer"));
        let npl_box = Box::new(Orientation::Horizontal, 8);
        let npl_icon = Image::from_icon_name("list-add-symbolic");
        npl_icon.set_pixel_size(13);
        npl_box.append(&npl_icon);
        let npl_lbl = Label::new(Some("New Playlist"));
        npl_box.append(&npl_lbl);
        new_pl_btn.set_child(Some(&npl_box));
        new_pl_btn.connect_clicked(move |_| on_new_playlist());
        vbox.append(&new_pl_btn);

        // Spacer pushes footer to the bottom
        let spacer = Box::new(Orientation::Vertical, 0);
        spacer.set_vexpand(true);
        vbox.append(&spacer);

        // Sidebar Footer (AudioFile & Strata style)
        let footer_box = Box::new(Orientation::Vertical, 2);
        footer_box.add_css_class("sidebar-footer");

        let footer_list = ListBox::new();
        footer_list.set_selection_mode(gtk::SelectionMode::None);
        footer_list.set_activate_on_single_click(true);
        footer_list.add_css_class("sidebar");

        let refresh_row = ListBoxRow::new();
        refresh_row.set_activatable(true);
        refresh_row.set_cursor_from_name(Some("pointer"));
        let rf_box = Box::new(Orientation::Horizontal, 10);
        rf_box.add_css_class("sidebar-item");

        let rf_icon = Image::from_icon_name("view-refresh-symbolic");
        rf_icon.set_pixel_size(15);
        rf_box.append(&rf_icon);

        let rf_lbl = Label::new(Some("Refresh Library"));
        rf_lbl.set_halign(gtk::Align::Start);
        rf_lbl.set_hexpand(true);
        rf_box.append(&rf_lbl);

        refresh_row.set_child(Some(&rf_box));

        footer_list.append(&refresh_row);
        let on_rf = on_refresh_library;
        footer_list.connect_row_activated(move |_, row| {
            if row.index() == 0 {
                on_rf();
            }
        });
        footer_box.append(&footer_list);

        vbox.append(&footer_box);

        container.set_child(Some(&vbox));

        let playlist_buttons = Rc::new(RefCell::new(Vec::new()));

        let sidebar = Self {
            container,
            artists_count,
            albums_count,
            songs_count,
            playlists_box,
            selected_target: selected,
            rows,
            playlist_buttons,
        };
        sidebar.set_active_target(&NavigationTarget::Artists);
        sidebar
    }

    pub fn widget(&self) -> &ScrolledWindow {
        &self.container
    }

    pub fn set_active_target(&self, target: &NavigationTarget) {
        *self.selected_target.borrow_mut() = target.clone();
        for (t, row) in &self.rows {
            if t == target {
                row.add_css_class("active");
            } else {
                row.remove_css_class("active");
            }
        }
        for (pid, btn) in self.playlist_buttons.borrow().iter() {
            if let NavigationTarget::Playlist(cur_pid) = target {
                if cur_pid == pid {
                    btn.add_css_class("active");
                } else {
                    btn.remove_css_class("active");
                }
            } else {
                btn.remove_css_class("active");
            }
        }
    }

    pub fn update_counts(&self, artists: usize, albums: usize, songs: usize) {
        self.artists_count.set_text(&artists.to_string());
        self.albums_count.set_text(&albums.to_string());
        self.songs_count.set_text(&songs.to_string());
    }

    pub fn update_playlists(
        &self,
        manager: &PlaylistsManager,
        on_navigate: impl Fn(NavigationTarget) + 'static + Clone,
    ) {
        while let Some(child) = self.playlists_box.first_child() {
            self.playlists_box.remove(&child);
        }
        self.playlist_buttons.borrow_mut().clear();

        for pl in &manager.playlists {
            let row_box = Box::new(Orientation::Horizontal, 8);
            row_box.add_css_class("sidebar-item");

            let icon = Image::from_icon_name("media-playlist-consecutive-symbolic");
            icon.set_pixel_size(14);
            row_box.append(&icon);

            let label = Label::new(Some(&pl.name));
            label.set_halign(gtk::Align::Start);
            label.set_hexpand(true);
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            row_box.append(&label);

            let count_label = Label::new(Some(&pl.track_ids.len().to_string()));
            count_label.add_css_class("sidebar-count");
            row_box.append(&count_label);

            let btn = Button::new();
            btn.add_css_class("flat");
            btn.set_cursor_from_name(Some("pointer"));
            btn.set_child(Some(&row_box));

            let nav = on_navigate.clone();
            let pl_id = pl.id.clone();
            btn.connect_clicked(move |_| {
                nav(NavigationTarget::Playlist(pl_id.clone()));
            });

            if let NavigationTarget::Playlist(ref cur_id) = *self.selected_target.borrow() {
                if cur_id == &pl.id {
                    btn.add_css_class("active");
                }
            }

            self.playlist_buttons.borrow_mut().push((pl.id.clone(), btn.clone()));
            self.playlists_box.append(&btn);
        }
    }
}
