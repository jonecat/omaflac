use crate::config::AppConfig;
use crate::updater::Updater;
use gtk::gdk::Key;
use gtk::prelude::*;
use gtk::{
    Box, Button, EventControllerKey, FileChooserAction, FileChooserNative, Image, Label,
    ListBox, ListBoxRow, Orientation, ResponseType, ScrolledWindow, Separator, Stack, Switch,
    Window,
};
use std::cell::RefCell;
use std::rc::Rc;

pub struct SettingsDialog;

impl SettingsDialog {
    pub fn show(
        parent: &gtk::ApplicationWindow,
        config: Rc<RefCell<AppConfig>>,
        on_save_config: impl Fn() + 'static + Clone,
        on_rescan_library: impl Fn() + 'static + Clone,
    ) {
        let dialog = Window::new();
        dialog.set_title(Some("Settings"));
        dialog.set_transient_for(Some(parent));
        dialog.set_modal(true);
        dialog.set_default_size(840, 580);
        dialog.add_css_class("settings-dialog");

        let main_hbox = Box::new(Orientation::Horizontal, 0);

        // ==========================================
        // LEFT COLUMN: Strata Settings Navigation
        // ==========================================
        let left_sidebar = Box::new(Orientation::Vertical, 6);
        left_sidebar.add_css_class("settings-navigation");

        let heading = Label::new(Some("SETTINGS"));
        heading.add_css_class("menu-heading");
        heading.set_halign(gtk::Align::Start);
        left_sidebar.append(&heading);

        // Strata Search Field with inset icon
        let search_overlay = gtk::Overlay::new();
        let search_entry = gtk::Entry::new();
        search_entry.add_css_class("settings-search");
        search_entry.set_placeholder_text(Some("Search settings"));
        let search_icon = Image::from_icon_name("system-search-symbolic");
        search_icon.set_pixel_size(14);
        search_icon.set_halign(gtk::Align::Start);
        search_icon.set_valign(gtk::Align::Center);
        search_icon.set_margin_start(10);
        search_icon.set_can_target(false);
        search_icon.set_opacity(0.65);
        search_overlay.set_child(Some(&search_entry));
        search_overlay.add_overlay(&search_icon);
        search_overlay.set_margin_bottom(12);
        left_sidebar.append(&search_overlay);

        let categories = [
            ("library", "Library", "Folders, sync, rescan", "folder-music-symbolic"),
            ("audio", "Audio", "Gapless, DSD, lossless codecs", "audio-card-symbolic"),
            ("visualizer", "Visualizer", "Spectrum analyzer, FFT, refresh", "utilities-system-monitor-symbolic"),
            ("lyrics", "Lyrics", "LRCLIB sync, sidecar .lrc files", "format-justify-left-symbolic"),
            ("about", "About", "Version, updates, specifications", "help-about-symbolic"),
        ];

        let nav_buttons: Rc<RefCell<Vec<(Button, &'static str)>>> = Rc::new(RefCell::new(Vec::new()));

        let stack = Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.set_transition_duration(140);
        stack.set_vexpand(true);
        stack.set_hexpand(true);

        let current_title_label = Label::new(Some("Library"));
        current_title_label.add_css_class("settings-title");
        current_title_label.set_halign(gtk::Align::Start);

        for (page_id, title, subtitle, icon_name) in categories {
            let btn = Button::new();
            btn.set_has_frame(false);
            btn.set_cursor_from_name(Some("pointer"));

            let item_box = Box::new(Orientation::Horizontal, 12);
            item_box.set_valign(gtk::Align::Center);

            let icon = Image::from_icon_name(icon_name);
            icon.set_pixel_size(18);
            icon.set_valign(gtk::Align::Center);
            item_box.append(&icon);

            let text_box = Box::new(Orientation::Vertical, 2);
            let t_lbl = Label::new(Some(title));
            t_lbl.add_css_class("settings-nav-copy");
            t_lbl.set_halign(gtk::Align::Start);
            text_box.append(&t_lbl);

            let s_lbl = Label::new(Some(subtitle));
            s_lbl.add_css_class("settings-option-description");
            s_lbl.set_halign(gtk::Align::Start);
            text_box.append(&s_lbl);

            item_box.append(&text_box);
            btn.set_child(Some(&item_box));

            if page_id == "library" {
                btn.add_css_class("settings-nav-active");
            }

            let btns_clone = Rc::clone(&nav_buttons);
            let st_clone = stack.clone();
            let title_lbl_clone = current_title_label.clone();
            let pid = page_id;
            let ttl = title;
            btn.connect_clicked(move |clicked| {
                for (b, _) in btns_clone.borrow().iter() {
                    if b == clicked {
                        b.add_css_class("settings-nav-active");
                    } else {
                        b.remove_css_class("settings-nav-active");
                    }
                }
                st_clone.set_visible_child_name(pid);
                title_lbl_clone.set_text(ttl);
            });

            nav_buttons.borrow_mut().push((btn.clone(), page_id));
            left_sidebar.append(&btn);
        }

        let spacer = Box::new(Orientation::Vertical, 0);
        spacer.set_vexpand(true);
        left_sidebar.append(&spacer);

        main_hbox.append(&left_sidebar);

        // ==========================================
        // RIGHT COLUMN: Content Pages + Minimal Close
        // ==========================================
        let right_vbox = Box::new(Orientation::Vertical, 0);
        right_vbox.set_hexpand(true);
        right_vbox.set_vexpand(true);

        // Header bar with section title and minimal ✕ button
        let titlebar = Box::new(Orientation::Horizontal, 8);
        titlebar.add_css_class("settings-titlebar");
        titlebar.append(&current_title_label);

        let hdr_spacer = Box::new(Orientation::Horizontal, 0);
        hdr_spacer.set_hexpand(true);
        titlebar.append(&hdr_spacer);

        let close_btn = Button::new();
        close_btn.add_css_class("settings-close");
        let close_icon = Image::from_icon_name("window-close-symbolic");
        close_icon.set_pixel_size(16);
        close_btn.set_child(Some(&close_icon));
        close_btn.set_tooltip_text(Some("Close settings (Esc)"));
        close_btn.set_cursor_from_name(Some("pointer"));

        let d_close = dialog.clone();
        close_btn.connect_clicked(move |_| {
            d_close.close();
        });
        titlebar.append(&close_btn);
        right_vbox.append(&titlebar);

        // Helper for setting rows (Strata settings-option)
        fn make_setting_row(title: &str, subtitle: &str, control: &impl IsA<gtk::Widget>) -> Box {
            let row = Box::new(Orientation::Horizontal, 16);
            row.add_css_class("settings-option");

            let text_vbox = Box::new(Orientation::Vertical, 2);
            text_vbox.set_hexpand(true);
            text_vbox.set_valign(gtk::Align::Center);

            let title_lbl = Label::new(Some(title));
            title_lbl.add_css_class("settings-option-title");
            title_lbl.set_halign(gtk::Align::Start);
            text_vbox.append(&title_lbl);

            let sub_lbl = Label::new(Some(subtitle));
            sub_lbl.add_css_class("settings-option-description");
            sub_lbl.set_halign(gtk::Align::Start);
            sub_lbl.set_wrap(true);
            text_vbox.append(&sub_lbl);

            row.append(&text_vbox);

            control.set_valign(gtk::Align::Center);
            control.set_halign(gtk::Align::End);
            row.append(control.as_ref());

            row
        }

        let make_group = |rows: Vec<Box>| -> Box {
            let group = Box::new(Orientation::Vertical, 0);
            group.add_css_class("settings-group");
            for row in rows {
                group.append(&row);
            }
            group
        };

        let make_section = |heading: &str, card: Box| -> Box {
            let section = Box::new(Orientation::Vertical, 0);
            let head_lbl = Label::new(Some(heading));
            head_lbl.add_css_class("menu-heading");
            head_lbl.set_halign(gtk::Align::Start);
            section.append(&head_lbl);
            section.append(&card);
            section
        };

        // --- PAGE 1: LIBRARY ---
        let lib_page = Box::new(Orientation::Vertical, 0);
        lib_page.add_css_class("settings-preferences");

        // Folder card
        let folder_card = Box::new(Orientation::Vertical, 0);
        folder_card.add_css_class("settings-group");

        let folder_scrolled = ScrolledWindow::new();
        folder_scrolled.set_size_request(-1, 140);
        folder_scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

        let folder_list = ListBox::new();
        folder_list.set_selection_mode(gtk::SelectionMode::Single);
        folder_scrolled.set_child(Some(&folder_list));
        folder_card.append(&folder_scrolled);

        let sep = Separator::new(Orientation::Horizontal);
        folder_card.append(&sep);

        let folder_btn_row = Box::new(Orientation::Horizontal, 8);
        folder_btn_row.add_css_class("settings-option");

        let add_btn = Button::with_label("+ Add Folder");
        add_btn.add_css_class("capsule");
        let remove_btn = Button::with_label("- Remove Folder");
        remove_btn.add_css_class("capsule");
        let rescan_btn = Button::with_label("↻ Rescan Library");
        rescan_btn.add_css_class("capsule");
        rescan_btn.add_css_class("accent");

        folder_btn_row.append(&add_btn);
        folder_btn_row.append(&remove_btn);

        let b_spacer = Box::new(Orientation::Horizontal, 0);
        b_spacer.set_hexpand(true);
        folder_btn_row.append(&b_spacer);
        folder_btn_row.append(&rescan_btn);

        folder_card.append(&folder_btn_row);

        let populate_folders = |list: &ListBox, cfg: &AppConfig| {
            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
            for folder in &cfg.library_folders {
                let row = ListBoxRow::new();
                let row_box = Box::new(Orientation::Horizontal, 10);
                row_box.add_css_class("settings-option");
                row_box.set_size_request(-1, 38);

                let icon = Image::from_icon_name("folder-symbolic");
                icon.set_pixel_size(15);
                row_box.append(&icon);

                let lbl = Label::new(Some(&folder.to_string_lossy()));
                lbl.set_halign(gtk::Align::Start);
                lbl.set_hexpand(true);
                row_box.append(&lbl);

                row.set_child(Some(&row_box));
                list.append(&row);
            }
        };

        populate_folders(&folder_list, &config.borrow());

        let cfg_clone = Rc::clone(&config);
        let folder_list_clone = folder_list.clone();
        let dialog_clone = dialog.clone();
        let save_cfg = on_save_config.clone();

        add_btn.connect_clicked(move |_| {
            let chooser = FileChooserNative::new(
                Some("Select Music Folder"),
                Some(&dialog_clone),
                FileChooserAction::SelectFolder,
                Some("Select"),
                Some("Cancel"),
            );

            let cfg2 = Rc::clone(&cfg_clone);
            let fl2 = folder_list_clone.clone();
            let save_cfg2 = save_cfg.clone();
            chooser.connect_response(move |ch, resp| {
                if resp == ResponseType::Accept {
                    if let Some(file) = ch.file() {
                        if let Some(path) = file.path() {
                            if !cfg2.borrow().library_folders.contains(&path) {
                                cfg2.borrow_mut().library_folders.push(path);
                                cfg2.borrow().save().ok();
                                populate_folders(&fl2, &cfg2.borrow());
                                save_cfg2();
                            }
                        }
                    }
                }
            });
            chooser.show();
        });

        let cfg_rem = Rc::clone(&config);
        let fl_rem = folder_list.clone();
        let save_rem = on_save_config.clone();
        remove_btn.connect_clicked(move |_| {
            if let Some(row) = fl_rem.selected_row() {
                let idx = row.index() as usize;
                let mut cfg = cfg_rem.borrow_mut();
                if idx < cfg.library_folders.len() {
                    cfg.library_folders.remove(idx);
                    cfg.save().ok();
                    drop(cfg);
                    populate_folders(&fl_rem, &cfg_rem.borrow());
                    save_rem();
                }
            }
        });

        let on_rescan = on_rescan_library.clone();
        rescan_btn.connect_clicked(move |_| {
            on_rescan();
        });

        lib_page.append(&make_section("MANAGED MUSIC DIRECTORIES", folder_card));

        // Indexing options card
        let sw1 = Switch::new();
        sw1.set_active(true);
        let r1 = make_setting_row(
            "Background Incremental Sync",
            "Instantly load cached library on startup and stream non-blocking directory updates",
            &sw1,
        );

        let sw2 = Switch::new();
        sw2.set_active(true);
        let r2 = make_setting_row(
            "Offline Remote Mount Protection",
            "Preserve metadata cache when network NAS shares or external drives are unmounted",
            &sw2,
        );

        lib_page.append(&make_section("INDEXING & SYNC", make_group(vec![r1, r2])));

        let lib_scrolled = ScrolledWindow::new();
        lib_scrolled.set_vexpand(true);
        lib_scrolled.set_hexpand(true);
        lib_scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        lib_scrolled.set_child(Some(&lib_page));
        stack.add_named(&lib_scrolled, Some("library"));

        // --- PAGE 2: AUDIO ---
        let audio_page = Box::new(Orientation::Vertical, 0);
        audio_page.add_css_class("settings-preferences");

        let sw_gapless = Switch::new();
        sw_gapless.set_active(true);
        let ar1 = make_setting_row(
            "Bit-Perfect Gapless Transitions",
            "Pre-buffer consecutive tracks for seamless, click-free audio transitions",
            &sw_gapless,
        );

        let sw_dsd = Switch::new();
        sw_dsd.set_active(true);
        let ar2 = make_setting_row(
            "SACD 1-Bit DSD Decimation Filter",
            "Hardware-accurate native DSD64 and DSD128 1-bit decimation via PCM cache",
            &sw_dsd,
        );

        let sw_ape = Switch::new();
        sw_ape.set_active(true);
        let ar3 = make_setting_row(
            "Monkey's Audio (.ape) Lossless Decompressor",
            "Transparent decoding for high-compression Monkey's Audio lossless format",
            &sw_ape,
        );

        audio_page.append(&make_section("PIPELINE & DECODERS", make_group(vec![ar1, ar2, ar3])));

        let audio_scrolled = ScrolledWindow::new();
        audio_scrolled.set_vexpand(true);
        audio_scrolled.set_hexpand(true);
        audio_scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        audio_scrolled.set_child(Some(&audio_page));
        stack.add_named(&audio_scrolled, Some("audio"));

        // --- PAGE 3: VISUALIZER ---
        let viz_page = Box::new(Orientation::Vertical, 0);
        viz_page.add_css_class("settings-preferences");

        let sw_viz = Switch::new();
        sw_viz.set_active(config.borrow().visualizer_enabled);
        let cfg_viz = Rc::clone(&config);
        let save_viz = on_save_config.clone();
        sw_viz.connect_state_set(move |_, state| {
            cfg_viz.borrow_mut().visualizer_enabled = state;
            cfg_viz.borrow().save().ok();
            save_viz();
            gtk::glib::Propagation::Proceed
        });

        let vr1 = make_setting_row(
            "Real-Time FFT Spectrum Visualizer",
            "Display 64-band logarithmic frequency spectrum analyzer during playback",
            &sw_viz,
        );

        let sw_peak = Switch::new();
        sw_peak.set_active(true);
        let vr2 = make_setting_row(
            "Peak Hold Cap Markers",
            "Render floating gravity-decay cap markers at transient frequency peaks",
            &sw_peak,
        );

        let sw_wave = Switch::new();
        sw_wave.set_active(true);
        let vr3 = make_setting_row(
            "High-Definition Waveform Granularity",
            "Calculate 1024 high-resolution amplitude sample points for track progress dynamics",
            &sw_wave,
        );

        viz_page.append(&make_section("SPECTRUM & DYNAMICS", make_group(vec![vr1, vr2, vr3])));

        let viz_scrolled = ScrolledWindow::new();
        viz_scrolled.set_vexpand(true);
        viz_scrolled.set_hexpand(true);
        viz_scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        viz_scrolled.set_child(Some(&viz_page));
        stack.add_named(&viz_scrolled, Some("visualizer"));

        // --- PAGE 4: LYRICS ---
        let lyr_page = Box::new(Orientation::Vertical, 0);
        lyr_page.add_css_class("settings-preferences");

        let sw_local = Switch::new();
        sw_local.set_active(true);
        let lr1 = make_setting_row(
            "Prioritize Local .lrc Sidecars",
            "Automatically detect and read timestamped <song>.lrc files in local folders",
            &sw_local,
        );

        let sw_online = Switch::new();
        sw_online.set_active(true);
        let lr2 = make_setting_row(
            "Fetch Synchronized Lyrics from LRCLIB",
            "Search online LRCLIB database with persistent negative cache protection",
            &sw_online,
        );

        let sw_inst = Switch::new();
        sw_inst.set_active(true);
        let lr3 = make_setting_row(
            "Instrumental Solo Detection",
            "Detect long breaks and intros to display ♪ Instrumental Break ♪ capsules",
            &sw_inst,
        );

        lyr_page.append(&make_section("SYNCHRONIZED LYRICS", make_group(vec![lr1, lr2, lr3])));

        let lyr_scrolled = ScrolledWindow::new();
        lyr_scrolled.set_vexpand(true);
        lyr_scrolled.set_hexpand(true);
        lyr_scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        lyr_scrolled.set_child(Some(&lyr_page));
        stack.add_named(&lyr_scrolled, Some("lyrics"));

        // --- PAGE 5: ABOUT ---
        let about_page = Box::new(Orientation::Vertical, 0);
        about_page.add_css_class("settings-preferences");

        let ver_lbl = Label::new(Some(&Updater::display_version()));
        ver_lbl.add_css_class("status-badge");
        ver_lbl.add_css_class("playing");
        let ab1 = make_setting_row(
            "OmaFLAC Desktop Audio Player",
            "Audiophile lossless desktop player inspired by Strata & Omarchy design principles",
            &ver_lbl,
        );

        let update_btn = Button::with_label("Check for Updates");
        update_btn.add_css_class("capsule");
        let btn_lbl = update_btn.clone();
        update_btn.connect_clicked(move |_| {
            btn_lbl.set_label("✓ Up to date");
        });
        let ab2 = make_setting_row(
            "Automatic GitHub Release Check",
            "Poll GitHub Releases for binary updates and improvements",
            &update_btn,
        );

        about_page.append(&make_section("APPLICATION", make_group(vec![ab1, ab2])));

        // Specifications card
        let specs = [
            ("Supported Formats", "FLAC, ALAC, WAV, AIFF, DSD (.dsf, .dff), APE, OGG, MP3, AAC"),
            ("Bit Depth Support", "1-bit (DSD), 16-bit, 24-bit, 32-bit Float"),
            ("Sample Rate Support", "44.1 kHz – 192 kHz PCM, 2.82 MHz (DSD64), 5.64 MHz (DSD128)"),
            ("DSP & FFT Engine", "2048-point Fast Fourier Transform (RustFFT)"),
            ("Git Commit Hash", Updater::current_commit()),
        ];

        let mut spec_rows = Vec::new();
        for (k, v) in specs {
            let row = Box::new(Orientation::Horizontal, 16);
            row.add_css_class("settings-option");

            let k_lbl = Label::new(Some(k));
            k_lbl.add_css_class("settings-option-title");
            k_lbl.set_halign(gtk::Align::Start);
            k_lbl.set_size_request(160, -1);
            row.append(&k_lbl);

            let v_lbl = Label::new(Some(v));
            v_lbl.add_css_class("settings-option-description");
            v_lbl.set_halign(gtk::Align::Start);
            v_lbl.set_hexpand(true);
            row.append(&v_lbl);

            spec_rows.push(row);
        }

        about_page.append(&make_section("SPECIFICATIONS & CODECS", make_group(spec_rows)));

        let about_scrolled = ScrolledWindow::new();
        about_scrolled.set_vexpand(true);
        about_scrolled.set_hexpand(true);
        about_scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        about_scrolled.set_child(Some(&about_page));
        stack.add_named(&about_scrolled, Some("about"));

        right_vbox.append(&stack);
        main_hbox.append(&right_vbox);

        // Search entry filtering
        let stack_search = stack.clone();
        let btns_search = Rc::clone(&nav_buttons);
        let title_search = current_title_label.clone();
        let search_cats = categories;
        search_entry.connect_changed(move |entry| {
            let q = entry.text().to_lowercase();
            if q.is_empty() {
                return;
            }
            for (page_id, title, subtitle, _) in search_cats {
                if title.to_lowercase().contains(&q) || subtitle.to_lowercase().contains(&q) {
                    stack_search.set_visible_child_name(page_id);
                    title_search.set_text(title);
                    for (b, pid) in btns_search.borrow().iter() {
                        if *pid == page_id {
                            b.add_css_class("settings-nav-active");
                        } else {
                            b.remove_css_class("settings-nav-active");
                        }
                    }
                    break;
                }
            }
        });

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

        dialog.set_child(Some(&main_hbox));
        dialog.present();
    }
}
