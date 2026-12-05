use crate::library::tagger;
use crate::library::track::Track;
use crate::ui::artwork::ArtworkManager;
use gtk::prelude::*;
use gtk::{
    Box, Button, DropDown, Entry, Image, Label, Orientation, Picture, ScrolledWindow, Separator,
    StringList, Window,
};
use std::path::Path;
use std::process::Command;
use std::rc::Rc;

pub struct MetadataDialog;

impl MetadataDialog {
    pub fn show(
        parent: &impl IsA<Window>,
        track: &Track,
        on_saved: impl Fn(Track) + 'static,
    ) {
        let on_saved_rc: Rc<dyn Fn(Track)> = Rc::new(on_saved);
        let dialog = Window::new();
        dialog.set_transient_for(Some(parent));
        dialog.set_modal(true);
        dialog.set_title(Some("Track Information & Metadata"));
        dialog.set_default_size(540, 680);
        dialog.add_css_class("settings-window");

        let scroll = ScrolledWindow::new();
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

        let content = Box::new(Orientation::Vertical, 16);
        content.set_margin_start(24);
        content.set_margin_end(24);
        content.set_margin_top(20);
        content.set_margin_bottom(20);

        // 1. Header: Artwork + Summary
        let header_box = Box::new(Orientation::Horizontal, 16);
        header_box.add_css_class("health-score-card");
        header_box.set_valign(gtk::Align::Center);

        let cover = Picture::new();
        cover.set_size_request(68, 68);
        cover.set_can_shrink(true);
        cover.add_css_class("album-card-thumb");
        ArtworkManager::load_into_picture_async(&cover, track, 68, 68, true);
        header_box.append(&cover);

        let meta_vbox = Box::new(Orientation::Vertical, 4);
        meta_vbox.set_valign(gtk::Align::Center);
        meta_vbox.set_hexpand(true);

        let title_lbl = Label::new(Some(track.display_title()));
        title_lbl.add_css_class("title");
        title_lbl.set_halign(gtk::Align::Start);
        title_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
        meta_vbox.append(&title_lbl);

        let artist_album = format!("{} • {}", track.display_artist(), track.display_album());
        let sub_lbl = Label::new(Some(&artist_album));
        sub_lbl.add_css_class("player-artist");
        sub_lbl.set_halign(gtk::Align::Start);
        sub_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
        meta_vbox.append(&sub_lbl);

        let badge_row = Box::new(Orientation::Horizontal, 8);
        let fmt_pill = Label::new(Some(track.dsd_tier_label().unwrap_or(&track.format)));
        fmt_pill.add_css_class("format-badge");
        if track.dsd_tier_label().is_some() {
            fmt_pill.add_css_class("dsd");
        } else if !track.is_lossless() {
            fmt_pill.add_css_class("lossy");
        }
        badge_row.append(&fmt_pill);

        let tech_lbl = Label::new(Some(&track.quality_info()));
        tech_lbl.add_css_class("time-readout");
        badge_row.append(&tech_lbl);

        meta_vbox.append(&badge_row);
        header_box.append(&meta_vbox);
        content.append(&header_box);

        // 2. Editable Metadata Section
        let sec_hdr = Label::new(Some("METADATA TAGS"));
        sec_hdr.add_css_class("sidebar-heading");
        sec_hdr.set_halign(gtk::Align::Start);
        content.append(&sec_hdr);

        let form_grid = gtk::Grid::new();
        form_grid.set_column_spacing(12);
        form_grid.set_row_spacing(10);

        let make_label = |text: &str| {
            let l = Label::new(Some(text));
            l.add_css_class("player-artist");
            l.set_halign(gtk::Align::End);
            l.set_size_request(90, -1);
            l
        };

        // Title
        let l_title = make_label("Title:");
        let entry_title = Entry::new();
        entry_title.set_text(&track.title);
        entry_title.set_hexpand(true);
        form_grid.attach(&l_title, 0, 0, 1, 1);
        form_grid.attach(&entry_title, 1, 0, 1, 1);

        // Artist
        let l_artist = make_label("Artist:");
        let entry_artist = Entry::new();
        entry_artist.set_text(&track.artist);
        entry_artist.set_hexpand(true);
        form_grid.attach(&l_artist, 0, 1, 1, 1);
        form_grid.attach(&entry_artist, 1, 1, 1, 1);

        // Album
        let l_album = make_label("Album:");
        let entry_album = Entry::new();
        entry_album.set_text(&track.album);
        entry_album.set_hexpand(true);
        form_grid.attach(&l_album, 0, 2, 1, 1);
        form_grid.attach(&entry_album, 1, 2, 1, 1);

        // Album Artist
        let l_album_art = make_label("Album Artist:");
        let entry_album_art = Entry::new();
        entry_album_art.set_text(track.album_artist.as_deref().unwrap_or(""));
        entry_album_art.set_hexpand(true);
        form_grid.attach(&l_album_art, 0, 3, 1, 1);
        form_grid.attach(&entry_album_art, 1, 3, 1, 1);

        // Genre
        let l_genre = make_label("Genre:");
        let entry_genre = Entry::new();
        entry_genre.set_text(track.genre.as_deref().unwrap_or(""));
        entry_genre.set_hexpand(true);
        form_grid.attach(&l_genre, 0, 4, 1, 1);
        form_grid.attach(&entry_genre, 1, 4, 1, 1);

        // Numbers row (Track, Disc, Year)
        let l_nums = make_label("Track #:");
        let nums_hbox = Box::new(Orientation::Horizontal, 12);

        let entry_track_num = Entry::new();
        entry_track_num.set_width_chars(6);
        entry_track_num.set_text(&track.track_number.map(|n| n.to_string()).unwrap_or_default());
        nums_hbox.append(&entry_track_num);

        let l_disc = Label::new(Some("Disc #:"));
        l_disc.add_css_class("player-artist");
        nums_hbox.append(&l_disc);

        let entry_disc_num = Entry::new();
        entry_disc_num.set_width_chars(6);
        entry_disc_num.set_text(&track.disc_number.map(|n| n.to_string()).unwrap_or_default());
        nums_hbox.append(&entry_disc_num);

        let l_year = Label::new(Some("Year:"));
        l_year.add_css_class("player-artist");
        nums_hbox.append(&l_year);

        let entry_year = Entry::new();
        entry_year.set_width_chars(8);
        entry_year.set_text(&track.year.map(|y| y.to_string()).unwrap_or_default());
        nums_hbox.append(&entry_year);

        form_grid.attach(&l_nums, 0, 5, 1, 1);
        form_grid.attach(&nums_hbox, 1, 5, 1, 1);

        content.append(&form_grid);

        let sep = Separator::new(Orientation::Horizontal);
        content.append(&sep);

        // 3. Technical Audio & File Information
        let tech_hdr = Label::new(Some("AUDIO & FILE DETAILS"));
        tech_hdr.add_css_class("sidebar-heading");
        tech_hdr.set_halign(gtk::Align::Start);
        content.append(&tech_hdr);

        let tech_box = Box::new(Orientation::Vertical, 8);
        tech_box.add_css_class("album-card");
        tech_box.set_margin_bottom(4);

        let tech_grid = gtk::Grid::new();
        tech_grid.set_column_spacing(24);
        tech_grid.set_row_spacing(6);

        let add_tech = |grid: &gtk::Grid, label: &str, val: &str, col: i32, row: i32| {
            let vb = Box::new(Orientation::Vertical, 2);
            let l = Label::new(Some(label));
            l.add_css_class("sidebar-count");
            l.set_halign(gtk::Align::Start);
            vb.append(&l);
            let v = Label::new(Some(val));
            v.add_css_class("time-readout");
            v.set_halign(gtk::Align::Start);
            vb.append(&v);
            grid.attach(&vb, col, row, 1, 1);
        };

        add_tech(
            &tech_grid,
            "Format",
            &format!("{} ({})", track.format.to_uppercase(), if track.is_lossless() { "Lossless" } else { "Lossy" }),
            0,
            0,
        );
        add_tech(
            &tech_grid,
            "Sample Rate",
            track.formatted_sample_rate().as_deref().unwrap_or("N/A"),
            1,
            0,
        );
        add_tech(
            &tech_grid,
            "Bit Depth",
            &track.bit_depth.map(|b| format!("{}-bit", b)).unwrap_or_else(|| "N/A".into()),
            2,
            0,
        );

        add_tech(
            &tech_grid,
            "Bitrate",
            &track.bitrate_kbps.map(|b| format!("{} kbps", b)).unwrap_or_else(|| "N/A".into()),
            0,
            1,
        );
        add_tech(
            &tech_grid,
            "Duration",
            &track.formatted_duration(),
            1,
            1,
        );
        add_tech(
            &tech_grid,
            "File Size",
            &track.formatted_file_size(),
            2,
            1,
        );

        tech_box.append(&tech_grid);

        // Path row + Show in File Manager
        let path_hbox = Box::new(Orientation::Horizontal, 8);
        path_hbox.set_margin_top(4);

        let folder_icon = Image::from_icon_name("folder-symbolic");
        folder_icon.set_pixel_size(14);
        path_hbox.append(&folder_icon);

        let path_lbl = Label::new(Some(&track.path.to_string_lossy()));
        path_lbl.add_css_class("time-readout");
        path_lbl.set_halign(gtk::Align::Start);
        path_lbl.set_hexpand(true);
        path_lbl.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        path_lbl.set_selectable(true);
        path_hbox.append(&path_lbl);

        let reveal_btn = Button::new();
        let rev_box = Box::new(Orientation::Horizontal, 4);
        let rev_icon = Image::from_icon_name("system-file-manager-symbolic");
        rev_icon.set_pixel_size(12);
        rev_box.append(&rev_icon);
        let rev_lbl = Label::new(Some("Show in Files"));
        rev_box.append(&rev_lbl);
        reveal_btn.set_child(Some(&rev_box));
        reveal_btn.add_css_class("flat");

        let p_track = track.path.clone();
        reveal_btn.connect_clicked(move |_| {
            if let Some(parent) = Path::new(&p_track).parent() {
                let _ = Command::new("xdg-open").arg(parent).spawn();
            }
        });
        path_hbox.append(&reveal_btn);

        tech_box.append(&path_hbox);
        content.append(&tech_box);

        let sep2 = Separator::new(Orientation::Horizontal);
        content.append(&sep2);

        // 4. Footer: Save Mode + Actions
        let footer = Box::new(Orientation::Horizontal, 12);
        footer.set_valign(gtk::Align::Center);

        let mode_lbl = Label::new(Some("Save Mode:"));
        mode_lbl.add_css_class("player-artist");
        footer.append(&mode_lbl);

        let mode_model = StringList::new(&["Write Tags to Audio Files", "Safe Mode (Library Only)"]);
        let mode_dropdown = DropDown::new(Some(mode_model), gtk::Expression::NONE);
        mode_dropdown.set_selected(0);
        footer.append(&mode_dropdown);

        let spacer = Box::new(Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        footer.append(&spacer);

        let cancel_btn = Button::with_label("Cancel");
        cancel_btn.add_css_class("flat");
        let d_cancel = dialog.clone();
        cancel_btn.connect_clicked(move |_| {
            d_cancel.close();
        });
        footer.append(&cancel_btn);

        let save_btn = Button::with_label("Save Metadata");
        save_btn.add_css_class("capsule");
        save_btn.add_css_class("accent");

        let original_track = track.clone();
        let d_save = dialog.clone();
        let cancel_btn_ref = cancel_btn.clone();
        let save_btn_ref = save_btn.clone();
        save_btn.connect_clicked(move |_| {
            save_btn_ref.set_sensitive(false);
            cancel_btn_ref.set_sensitive(false);
            save_btn_ref.set_label("Saving…");

            let mut updated = original_track.clone();
            updated.title = entry_title.text().trim().to_string();
            updated.artist = entry_artist.text().trim().to_string();
            updated.album = entry_album.text().trim().to_string();

            let a_art = entry_album_art.text().trim().to_string();
            updated.album_artist = if a_art.is_empty() { None } else { Some(a_art) };

            let gen = entry_genre.text().trim().to_string();
            updated.genre = if gen.is_empty() { None } else { Some(gen) };

            updated.track_number = entry_track_num.text().trim().parse::<u32>().ok();
            updated.disc_number = entry_disc_num.text().trim().parse::<u32>().ok();
            updated.year = entry_year.text().trim().parse::<u32>().ok();

            let write_to_file = mode_dropdown.selected() == 0;
            let d_done = d_save.clone();
            let on_saved_cb = Rc::clone(&on_saved_rc);

            crate::ui::artwork::spawn_blocking_ui(
                move || {
                    if write_to_file && updated.path.exists() {
                        if let Err(e) = tagger::write_tags_to_file(&updated) {
                            eprintln!("Warning: Failed to write audio tags: {}", e);
                        } else if let Ok(meta) = std::fs::metadata(&updated.path) {
                            updated.file_size = Some(meta.len());
                            if let Ok(mod_time) = meta.modified() {
                                if let Ok(dur) = mod_time.duration_since(std::time::UNIX_EPOCH) {
                                    updated.modified_secs = Some(dur.as_secs());
                                }
                            }
                        }
                    }
                    updated
                },
                move |saved_track| {
                    ArtworkManager::invalidate_track(&saved_track.id, &saved_track.path);
                    d_done.close();
                    on_saved_cb(saved_track);
                },
            );
        });
        footer.append(&save_btn);

        content.append(&footer);

        scroll.set_child(Some(&content));
        dialog.set_child(Some(&scroll));
        dialog.present();
    }
}
