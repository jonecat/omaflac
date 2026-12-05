use gtk::prelude::*;
use gtk::{Box, Button, HeaderBar, Image, Label, Orientation, SearchEntry};

pub struct Header {
    header_bar: HeaderBar,
    status_badge: Label,
    shuffle_btn: Button,
    search_entry: SearchEntry,
    breadcrumb_label: Label,
}

impl Header {
    pub fn new(
        on_toggle_shuffle_all: impl Fn() + 'static,
        on_search_changed: impl Fn(String) + 'static,
        on_open_settings: impl Fn() + 'static,
        on_close_window: impl Fn() + 'static,
    ) -> Self {
        let header_bar = HeaderBar::new();
        header_bar.set_show_title_buttons(false);

        // Left: App icon, Title, Breadcrumb, and live status badge
        let left_box = Box::new(Orientation::Horizontal, 10);
        left_box.set_valign(gtk::Align::Center);

        let icon = Image::from_icon_name("audio-x-generic-symbolic");
        icon.set_pixel_size(16);
        left_box.append(&icon);

        let title_label = Label::new(Some("OmaFLAC"));
        title_label.add_css_class("title");
        left_box.append(&title_label);

        let sep = Label::new(Some("/"));
        sep.add_css_class("breadcrumb-path");
        left_box.append(&sep);

        let breadcrumb_label = Label::new(Some("Library"));
        breadcrumb_label.add_css_class("breadcrumb-path");
        left_box.append(&breadcrumb_label);

        let status_badge = Label::new(Some("Ready"));
        status_badge.add_css_class("status-badge");
        left_box.append(&status_badge);

        header_bar.pack_start(&left_box);

        // Center: Sleek Search Entry
        let search_entry = SearchEntry::new();
        search_entry.set_placeholder_text(Some("Search artists, albums, songs… (Ctrl+F)"));
        search_entry.set_size_request(340, -1);
        search_entry.connect_search_changed(move |entry| {
            let text = entry.text().to_string();
            on_search_changed(text);
        });
        header_bar.set_title_widget(Some(&search_entry));

        // Right: Continuous Library Shuffle & Settings
        let right_box = Box::new(Orientation::Horizontal, 8);
        right_box.set_valign(gtk::Align::Center);

        let shuffle_btn = Button::new();
        shuffle_btn.add_css_class("capsule");
        let shuf_box = Box::new(Orientation::Horizontal, 6);
        let shuf_icon = Image::from_icon_name("media-playlist-shuffle-symbolic");
        shuf_icon.set_pixel_size(14);
        shuf_box.append(&shuf_icon);
        let shuf_lbl = Label::new(Some("Shuffle Library"));
        shuf_box.append(&shuf_lbl);
        shuffle_btn.set_child(Some(&shuf_box));
        shuffle_btn.set_tooltip_text(Some("Continuously Shuffle Entire Library (Shift+Alt+S)"));
        shuffle_btn.connect_clicked(move |_| {
            on_toggle_shuffle_all();
        });
        right_box.append(&shuffle_btn);

        let settings_btn = Button::new();
        settings_btn.add_css_class("flat");
        let set_icon = Image::from_icon_name("preferences-system-symbolic");
        set_icon.set_pixel_size(16);
        settings_btn.set_child(Some(&set_icon));
        settings_btn.set_tooltip_text(Some("Settings & About (Ctrl+,)"));
        settings_btn.connect_clicked(move |_| {
            on_open_settings();
        });
        right_box.append(&settings_btn);

        let close_btn = Button::new();
        close_btn.add_css_class("flat");
        close_btn.add_css_class("window-close-btn");
        let close_icon = Image::from_icon_name("window-close-symbolic");
        close_icon.set_pixel_size(14);
        close_btn.set_child(Some(&close_icon));
        close_btn.set_tooltip_text(Some("Close (Ctrl+Q)"));
        close_btn.connect_clicked(move |_| {
            on_close_window();
        });
        right_box.append(&close_btn);

        header_bar.pack_end(&right_box);

        Self {
            header_bar,
            status_badge,
            shuffle_btn,
            search_entry,
            breadcrumb_label,
        }
    }

    pub fn widget(&self) -> &HeaderBar {
        &self.header_bar
    }

    pub fn set_breadcrumb(&self, path: &str) {
        self.breadcrumb_label.set_text(path);
    }

    pub fn set_status(&self, text: &str, is_playing: bool) {
        self.status_badge.set_text(text);
        if is_playing {
            self.status_badge.add_css_class("playing");
        } else {
            self.status_badge.remove_css_class("playing");
        }
    }

    pub fn set_shuffle_active(&self, active: bool) {
        if active {
            self.shuffle_btn.add_css_class("active");
        } else {
            self.shuffle_btn.remove_css_class("active");
        }
    }

    pub fn focus_search(&self) {
        self.search_entry.grab_focus();
    }
}
