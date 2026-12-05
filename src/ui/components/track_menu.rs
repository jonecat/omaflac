use crate::library::playlist::PlaylistsManager;
use crate::library::track::Track;
use gtk::prelude::*;
use gtk::{Box, Button, GestureClick, Image, Label, ListBoxRow, Orientation, Popover, Separator};
use std::cell::RefCell;
use std::path::Path;
use std::process::Command;
use std::rc::Rc;

pub struct TrackMenu;

impl TrackMenu {
    pub fn build(
        track: &Track,
        playlist_context: Option<&str>, // If currently viewing a custom playlist
        playlists: Rc<RefCell<PlaylistsManager>>,
        on_play: impl Fn(Track) + 'static + Clone,
        on_play_next: impl Fn(Track) + 'static + Clone,
        on_add_queue: impl Fn(Track) + 'static + Clone,
        on_toggle_favorite: impl Fn(String) + 'static + Clone,
        on_refresh_playlists: impl Fn() + 'static + Clone,
        on_remove_from_playlist: Option<Rc<dyn Fn(String, String)>>, // (playlist_id, track_id)
        on_prompt_new_playlist_with_track: impl Fn(String) + 'static + Clone, // track_id
        on_edit_metadata: impl Fn(Track) + 'static + Clone,
    ) -> Popover {
        let popover = Popover::new();
        popover.add_css_class("column-popover");
        popover.set_has_arrow(false);

        let menu_vbox = Box::new(Orientation::Vertical, 2);
        menu_vbox.add_css_class("column-menu");

        let make_item = |icon_name: &str, label_text: &str| -> (Button, Box) {
            let btn = Button::new();
            btn.add_css_class("column-menu-option");
            let hbox = Box::new(Orientation::Horizontal, 8);
            let icon = Image::from_icon_name(icon_name);
            icon.set_pixel_size(14);
            hbox.append(&icon);
            let lbl = Label::new(Some(label_text));
            lbl.set_halign(gtk::Align::Start);
            lbl.set_hexpand(true);
            hbox.append(&lbl);
            btn.set_child(Some(&hbox));
            (btn, hbox)
        };

        // 1. Play
        let (play_btn, _) = make_item("media-playback-start-symbolic", "Play");
        let t_play = track.clone();
        let p_pop = popover.clone();
        let op = on_play.clone();
        play_btn.connect_clicked(move |_| {
            p_pop.popdown();
            op(t_play.clone());
        });
        menu_vbox.append(&play_btn);

        // 2. Play Next
        let (next_btn, _) = make_item("media-skip-forward-symbolic", "Play Next");
        let t_next = track.clone();
        let p_pop = popover.clone();
        let opn = on_play_next.clone();
        next_btn.connect_clicked(move |_| {
            p_pop.popdown();
            opn(t_next.clone());
        });
        menu_vbox.append(&next_btn);

        // 3. Add to Queue
        let (queue_btn, _) = make_item("list-add-symbolic", "Add to Queue");
        let t_q = track.clone();
        let p_pop = popover.clone();
        let oaq = on_add_queue.clone();
        queue_btn.connect_clicked(move |_| {
            p_pop.popdown();
            oaq(t_q.clone());
        });
        menu_vbox.append(&queue_btn);

        let sep1 = Separator::new(Orientation::Horizontal);
        menu_vbox.append(&sep1);

        // 4. Favorite / Remove Favorite
        let is_fav = playlists.borrow().is_favorite(&track.id);
        let fav_label = if is_fav {
            "Remove Favorite"
        } else {
            "Favorite"
        };
        let fav_icon = if is_fav {
            "starred-symbolic"
        } else {
            "non-starred-symbolic"
        };
        let (fav_btn, _) = make_item(fav_icon, fav_label);
        let tid_fav = track.id.clone();
        let p_pop = popover.clone();
        let otf = on_toggle_favorite.clone();
        fav_btn.connect_clicked(move |_| {
            p_pop.popdown();
            otf(tid_fav.clone());
        });
        menu_vbox.append(&fav_btn);

        // 5. Add to Playlist (expands/shows list)
        let pl_list = playlists.borrow().playlists.clone();
        let (pl_btn, pl_box) = make_item("folder-music-symbolic", "Add to Playlist");
        let chevron = Label::new(Some("▾"));
        chevron.add_css_class("miller-chevron");
        pl_box.append(&chevron);

        let pl_subbox = Box::new(Orientation::Vertical, 2);
        pl_subbox.set_margin_start(16);
        pl_subbox.set_visible(false);

        for pl in &pl_list {
            let (sub_btn, _) = make_item("audio-x-generic-symbolic", &pl.name);
            let pid = pl.id.clone();
            let tid = track.id.clone();
            let pm = Rc::clone(&playlists);
            let p_pop = popover.clone();
            let on_ref = on_refresh_playlists.clone();
            sub_btn.connect_clicked(move |_| {
                pm.borrow_mut().add_track(&pid, &tid);
                on_ref();
                p_pop.popdown();
            });
            pl_subbox.append(&sub_btn);
        }

        let (new_pl_btn, _) = make_item("list-add-symbolic", "New Playlist…");
        let tid_new = track.id.clone();
        let p_pop = popover.clone();
        let on_new = on_prompt_new_playlist_with_track.clone();
        new_pl_btn.connect_clicked(move |_| {
            p_pop.popdown();
            on_new(tid_new.clone());
        });
        pl_subbox.append(&new_pl_btn);

        let pl_subbox_clone = pl_subbox.clone();
        pl_btn.connect_clicked(move |_| {
            let vis = pl_subbox_clone.is_visible();
            pl_subbox_clone.set_visible(!vis);
        });

        menu_vbox.append(&pl_btn);
        menu_vbox.append(&pl_subbox);

        // 6. Remove from Playlist (only if viewing custom playlist)
        if let (Some(cur_pl_id), Some(rem_fn)) = (playlist_context, on_remove_from_playlist) {
            let (rem_btn, _) = make_item("edit-delete-symbolic", "Remove from Playlist");
            let c_pid = cur_pl_id.to_string();
            let t_id = track.id.clone();
            let p_pop = popover.clone();
            rem_btn.connect_clicked(move |_| {
                p_pop.popdown();
                rem_fn(c_pid.clone(), t_id.clone());
            });
            menu_vbox.append(&rem_btn);
        }

        let sep2 = Separator::new(Orientation::Horizontal);
        menu_vbox.append(&sep2);

        // 7. View / Edit Metadata
        let (edit_btn, _) = make_item("document-properties-symbolic", "View / Edit Metadata…");
        let t_edit = track.clone();
        let p_pop = popover.clone();
        let oed = on_edit_metadata.clone();
        edit_btn.connect_clicked(move |_| {
            p_pop.popdown();
            oed(t_edit.clone());
        });
        menu_vbox.append(&edit_btn);

        // 8. Show in File Manager
        let (file_btn, _) = make_item("system-file-manager-symbolic", "Show in File Manager");
        let track_path = track.path.clone();
        let p_pop = popover.clone();
        file_btn.connect_clicked(move |_| {
            p_pop.popdown();
            if let Some(parent) = Path::new(&track_path).parent() {
                let _ = Command::new("xdg-open").arg(parent).spawn();
            }
        });
        menu_vbox.append(&file_btn);

        popover.set_child(Some(&menu_vbox));
        popover
    }

    pub fn popup_at_button(
        kebab_btn: &Button,
        track: &Track,
        playlist_context: Option<&str>,
        playlists: Rc<RefCell<PlaylistsManager>>,
        on_play: impl Fn(Track) + 'static + Clone,
        on_play_next: impl Fn(Track) + 'static + Clone,
        on_add_queue: impl Fn(Track) + 'static + Clone,
        on_toggle_favorite: impl Fn(String) + 'static + Clone,
        on_refresh_playlists: impl Fn() + 'static + Clone,
        on_remove_from_playlist: Option<Rc<dyn Fn(String, String)>>,
        on_prompt_new_playlist_with_track: impl Fn(String) + 'static + Clone,
        on_edit_metadata: impl Fn(Track) + 'static + Clone,
    ) {
        let pop = Self::build(
            track,
            playlist_context,
            playlists,
            on_play,
            on_play_next,
            on_add_queue,
            on_toggle_favorite,
            on_refresh_playlists,
            on_remove_from_playlist,
            on_prompt_new_playlist_with_track,
            on_edit_metadata,
        );
        pop.set_parent(kebab_btn);
        pop.connect_closed(|p| {
            p.unparent();
        });
        pop.set_pointing_to(None);
        pop.popup();
    }

    pub fn popup_at_point(
        anchor: &impl IsA<gtk::Widget>,
        x: f64,
        y: f64,
        track: &Track,
        playlist_context: Option<&str>,
        playlists: Rc<RefCell<PlaylistsManager>>,
        on_play: impl Fn(Track) + 'static + Clone,
        on_play_next: impl Fn(Track) + 'static + Clone,
        on_add_queue: impl Fn(Track) + 'static + Clone,
        on_toggle_favorite: impl Fn(String) + 'static + Clone,
        on_refresh_playlists: impl Fn() + 'static + Clone,
        on_remove_from_playlist: Option<Rc<dyn Fn(String, String)>>,
        on_prompt_new_playlist_with_track: impl Fn(String) + 'static + Clone,
        on_edit_metadata: impl Fn(Track) + 'static + Clone,
    ) {
        let pop = Self::build(
            track,
            playlist_context,
            playlists,
            on_play,
            on_play_next,
            on_add_queue,
            on_toggle_favorite,
            on_refresh_playlists,
            on_remove_from_playlist,
            on_prompt_new_playlist_with_track,
            on_edit_metadata,
        );
        pop.set_parent(anchor);
        pop.connect_closed(|p| {
            p.unparent();
        });
        let rect = gdk4::Rectangle::new(x as i32, y as i32, 1, 1);
        pop.set_pointing_to(Some(&rect));
        pop.popup();
    }

    pub fn attach(
        row: &ListBoxRow,
        kebab_btn: &Button,
        track: &Track,
        playlist_context: Option<&str>,
        playlists: Rc<RefCell<PlaylistsManager>>,
        on_play: impl Fn(Track) + 'static + Clone,
        on_play_next: impl Fn(Track) + 'static + Clone,
        on_add_queue: impl Fn(Track) + 'static + Clone,
        on_toggle_favorite: impl Fn(String) + 'static + Clone,
        on_refresh_playlists: impl Fn() + 'static + Clone,
        on_remove_from_playlist: Option<Rc<dyn Fn(String, String)>>,
        on_prompt_new_playlist_with_track: impl Fn(String) + 'static + Clone,
        on_edit_metadata: impl Fn(Track) + 'static + Clone,
    ) {
        // Build popover ON DEMAND for Kebab button click (anchored directly to kebab)
        let t_kebab = track.clone();
        let pl_ctx_k = playlist_context.map(|s| s.to_string());
        let pm_k = Rc::clone(&playlists);
        let op_m_k = on_play.clone();
        let op_n_k = on_play_next.clone();
        let op_q_k = on_add_queue.clone();
        let op_f_k = on_toggle_favorite.clone();
        let op_r_k = on_refresh_playlists.clone();
        let op_rem_k = on_remove_from_playlist.clone();
        let op_new_k = on_prompt_new_playlist_with_track.clone();
        let op_ed_k = on_edit_metadata.clone();
        let kb_clone = kebab_btn.clone();

        kebab_btn.connect_clicked(move |_| {
            let pop = Self::build(
                &t_kebab,
                pl_ctx_k.as_deref(),
                Rc::clone(&pm_k),
                op_m_k.clone(),
                op_n_k.clone(),
                op_q_k.clone(),
                op_f_k.clone(),
                op_r_k.clone(),
                op_rem_k.clone(),
                op_new_k.clone(),
                op_ed_k.clone(),
            );
            pop.set_parent(&kb_clone);
            pop.connect_closed(|p| {
                p.unparent();
            });
            pop.set_pointing_to(None);
            pop.popup();
        });

        // Build popover ON DEMAND for row Right-Click (anchored to cursor position x, y)
        let t_row = track.clone();
        let pl_ctx_r = playlist_context.map(|s| s.to_string());
        let pm_r = playlists;
        let op_m_r = on_play;
        let op_n_r = on_play_next;
        let op_q_r = on_add_queue;
        let op_f_r = on_toggle_favorite;
        let op_r_r = on_refresh_playlists;
        let op_rem_r = on_remove_from_playlist;
        let op_new_r = on_prompt_new_playlist_with_track;
        let op_ed_r = on_edit_metadata;
        let row_anchor = row.clone();

        let right_click = GestureClick::new();
        right_click.set_button(3); // Secondary click
        right_click.connect_pressed(move |_, _, x, y| {
            let pop = Self::build(
                &t_row,
                pl_ctx_r.as_deref(),
                Rc::clone(&pm_r),
                op_m_r.clone(),
                op_n_r.clone(),
                op_q_r.clone(),
                op_f_r.clone(),
                op_r_r.clone(),
                op_rem_r.clone(),
                op_new_r.clone(),
                op_ed_r.clone(),
            );
            pop.set_parent(&row_anchor);
            pop.connect_closed(|p| {
                p.unparent();
            });
            let rect = gdk4::Rectangle::new(x as i32, y as i32, 1, 1);
            pop.set_pointing_to(Some(&rect));
            pop.popup();
        });
        row.add_controller(right_click);
    }
}
