use crate::library::health::{HealthIssue, HealthIssueCategory};
use crate::library::tagger;
use crate::library::track::Track;
use crate::ui::artwork::ArtworkManager;
use gtk::prelude::*;
use gtk::{
    Box, Button, DropDown, GestureClick, Image, Label, ListBox, ListBoxRow, Orientation,
    ScrolledWindow, StringList,
};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

const PAGE_BATCH_SIZE: usize = 100;

pub struct HealthView {
    container: Box,
    issues_list: ListBox,
    score_label: Label,
    summary_label: Label,
    section_title: Label,
    apply_mode_box: Box,
    find_fixes_btn: Button,
    approve_all_btn: Button,
    approve_all_icon: Image,
    approve_all_lbl: Label,
    category_cards: Vec<(HealthIssueCategory, Box, Label)>,
    selected_category: Rc<RefCell<HealthIssueCategory>>,
    all_issues: Rc<RefCell<Vec<HealthIssue>>>,
    measuring_dr_ids: Rc<RefCell<HashSet<String>>>,
    write_to_file_mode: Rc<RefCell<bool>>,
    visible_limit: Rc<RefCell<usize>>,
    dr_refresh_pending: Rc<Cell<bool>>,
    on_scan: Rc<dyn Fn()>,
    on_play: Rc<dyn Fn(Track)>,
    on_edit: Rc<dyn Fn(Track)>,
    on_update: Rc<dyn Fn(Vec<Track>)>,
    on_measure_dr: Rc<dyn Fn(Vec<Track>)>,
}

impl HealthView {
    pub fn new(
        on_scan: impl Fn() + 'static + Clone,
        on_play_track: impl Fn(Track) + 'static + Clone,
        on_edit_track: impl Fn(Track) + 'static + Clone,
        on_tracks_updated: impl Fn(Vec<Track>) + 'static + Clone,
        on_measure_dr_batch: impl Fn(Vec<Track>) + 'static + Clone,
    ) -> Self {
        let container = Box::new(Orientation::Vertical, 16);
        container.set_vexpand(true);
        container.set_hexpand(true);
        container.set_margin_start(24);
        container.set_margin_end(24);
        container.set_margin_top(20);
        container.set_margin_bottom(20);

        // 1. Top Health Score Card (Gauge + Overview + Analyze Button)
        let score_card = Box::new(Orientation::Horizontal, 20);
        score_card.add_css_class("health-score-card");
        score_card.set_valign(gtk::Align::Center);

        // Circular Health Gauge
        let gauge_box = Box::new(Orientation::Vertical, 2);
        gauge_box.add_css_class("health-gauge-box");
        gauge_box.set_valign(gtk::Align::Center);
        gauge_box.set_halign(gtk::Align::Center);

        let score_label = Label::new(Some("100%"));
        score_label.add_css_class("health-gauge-val");
        gauge_box.append(&score_label);

        let gauge_sub = Label::new(Some("HEALTH"));
        gauge_sub.add_css_class("sidebar-count");
        gauge_box.append(&gauge_sub);

        score_card.append(&gauge_box);

        // Overview info
        let info_vbox = Box::new(Orientation::Vertical, 4);
        info_vbox.set_valign(gtk::Align::Center);
        info_vbox.set_hexpand(true);

        let title = Label::new(Some("LIBRARY HEALTH & DIAGNOSTICS"));
        title.add_css_class("title");
        title.set_halign(gtk::Align::Start);
        info_vbox.append(&title);

        let summary_label =
            Label::new(Some("All audio tracks verified bit-perfect and cleanly tagged"));
        summary_label.add_css_class("player-artist");
        summary_label.set_halign(gtk::Align::Start);
        info_vbox.append(&summary_label);

        score_card.append(&info_vbox);

        // Re-check Library Button
        let scan_btn = Button::new();
        let scan_btn_box = Box::new(Orientation::Horizontal, 8);
        let scan_icon = Image::from_icon_name("view-refresh-symbolic");
        scan_icon.set_pixel_size(14);
        scan_btn_box.append(&scan_icon);
        let scan_lbl = Label::new(Some("Re-check Library"));
        scan_btn_box.append(&scan_lbl);
        scan_btn.set_child(Some(&scan_btn_box));
        scan_btn.add_css_class("capsule");
        scan_btn.add_css_class("accent");
        scan_btn.set_valign(gtk::Align::Center);

        let on_s = on_scan.clone();
        scan_btn.connect_clicked(move |_| {
            on_s();
        });
        score_card.append(&scan_btn);

        container.append(&score_card);

        // 2. 4 Category Cards Grid
        let cards_hbox = Box::new(Orientation::Horizontal, 12);
        cards_hbox.set_homogeneous(true);

        let selected_category = Rc::new(RefCell::new(HealthIssueCategory::MissingInfo));
        let mut category_cards = Vec::new();

        let categories = HealthIssueCategory::all();
        for &cat in categories {
            let card_box = Box::new(Orientation::Vertical, 6);
            card_box.add_css_class("health-cat-card");
            if cat == HealthIssueCategory::MissingInfo {
                card_box.add_css_class("active");
            }

            let top_row = Box::new(Orientation::Horizontal, 8);
            let icon = Image::from_icon_name(cat.icon_name());
            top_row.append(&icon);

            let spacer = Box::new(Orientation::Horizontal, 0);
            spacer.set_hexpand(true);
            top_row.append(&spacer);

            let count_lbl = Label::new(Some("0"));
            count_lbl.add_css_class("health-cat-count");
            top_row.append(&count_lbl);

            card_box.append(&top_row);

            let cat_title = Label::new(Some(cat.title()));
            cat_title.add_css_class("health-cat-title");
            cat_title.set_halign(gtk::Align::Start);
            card_box.append(&cat_title);

            let cat_sub = Label::new(Some(cat.subtitle()));
            cat_sub.add_css_class("health-cat-sub");
            cat_sub.set_halign(gtk::Align::Start);
            cat_sub.set_ellipsize(gtk::pango::EllipsizeMode::End);
            cat_sub.set_lines(1);
            card_box.append(&cat_sub);

            cards_hbox.append(&card_box);
            category_cards.push((cat, card_box, count_lbl));
        }
        container.append(&cards_hbox);

        // 3. Section Controls Toolbar
        let section_toolbar = Box::new(Orientation::Horizontal, 12);
        section_toolbar.set_margin_top(4);
        section_toolbar.set_margin_bottom(4);
        section_toolbar.set_valign(gtk::Align::Center);

        let section_title = Label::new(Some("MISSING INFO • 0 items"));
        section_title.add_css_class("sidebar-heading");
        section_title.set_halign(gtk::Align::Start);
        section_toolbar.append(&section_title);

        let tool_spacer = Box::new(Orientation::Horizontal, 0);
        tool_spacer.set_hexpand(true);
        section_toolbar.append(&tool_spacer);

        // Apply Mode Dropdown (Safe Mode vs Write to Audio Files)
        let apply_mode_box = Box::new(Orientation::Horizontal, 6);
        apply_mode_box.set_valign(gtk::Align::Center);
        let mode_lbl = Label::new(Some("Apply Mode:"));
        mode_lbl.add_css_class("time-readout");
        apply_mode_box.append(&mode_lbl);

        let mode_model = StringList::new(&["Write Tags to Audio Files", "Safe Mode (Library Only)"]);
        let mode_dropdown = DropDown::new(Some(mode_model), gtk::Expression::NONE);
        mode_dropdown.set_selected(0);
        let write_to_file_mode = Rc::new(RefCell::new(true));
        let w_mode_clone = Rc::clone(&write_to_file_mode);
        mode_dropdown.connect_selected_notify(move |dd| {
            *w_mode_clone.borrow_mut() = dd.selected() == 0;
        });
        apply_mode_box.append(&mode_dropdown);
        section_toolbar.append(&apply_mode_box);

        // Find Fixes Button
        let find_fixes_btn = Button::new();
        let ff_box = Box::new(Orientation::Horizontal, 6);
        let ff_icon = Image::from_icon_name("emblem-default-symbolic");
        ff_icon.set_pixel_size(12);
        ff_box.append(&ff_icon);
        let ff_lbl = Label::new(Some("Find Fixes"));
        ff_box.append(&ff_lbl);
        find_fixes_btn.set_child(Some(&ff_box));
        find_fixes_btn.add_css_class("flat");
        find_fixes_btn.set_valign(gtk::Align::Center);
        section_toolbar.append(&find_fixes_btn);

        // Approve All / Measure All DR Button
        let approve_all_btn = Button::new();
        let app_all_box = Box::new(Orientation::Horizontal, 6);
        let approve_all_icon = Image::from_icon_name("emblem-ok-symbolic");
        approve_all_icon.set_pixel_size(12);
        app_all_box.append(&approve_all_icon);
        let approve_all_lbl = Label::new(Some("Approve All"));
        app_all_box.append(&approve_all_lbl);
        approve_all_btn.set_child(Some(&app_all_box));
        approve_all_btn.add_css_class("capsule");
        approve_all_btn.add_css_class("accent");
        approve_all_btn.set_valign(gtk::Align::Center);
        section_toolbar.append(&approve_all_btn);

        container.append(&section_toolbar);

        // 4. Scrollable Issues List
        let scrolled = ScrolledWindow::new();
        scrolled.set_vexpand(true);
        scrolled.set_hexpand(true);
        scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

        let issues_list = ListBox::new();
        issues_list.set_selection_mode(gtk::SelectionMode::None);
        scrolled.set_child(Some(&issues_list));

        container.append(&scrolled);

        let all_issues = Rc::new(RefCell::new(Vec::new()));
        let measuring_dr_ids = Rc::new(RefCell::new(HashSet::new()));
        let visible_limit = Rc::new(RefCell::new(PAGE_BATCH_SIZE));
        let dr_refresh_pending = Rc::new(Cell::new(false));

        let on_scan_rc: Rc<dyn Fn()> = Rc::new(on_scan);
        let on_play: Rc<dyn Fn(Track)> = Rc::new(on_play_track);
        let on_edit: Rc<dyn Fn(Track)> = Rc::new(on_edit_track);
        let on_update: Rc<dyn Fn(Vec<Track>)> = Rc::new(on_tracks_updated);
        let on_measure_dr: Rc<dyn Fn(Vec<Track>)> = Rc::new(on_measure_dr_batch);

        let view = Self {
            container,
            issues_list,
            score_label,
            summary_label,
            section_title,
            apply_mode_box,
            find_fixes_btn,
            approve_all_btn,
            approve_all_icon,
            approve_all_lbl,
            category_cards,
            selected_category,
            all_issues,
            measuring_dr_ids,
            write_to_file_mode,
            visible_limit,
            dr_refresh_pending,
            on_scan: on_scan_rc,
            on_play,
            on_edit,
            on_update,
            on_measure_dr,
        };

        let view_rc = view.clone_refs();

        // Wire Category Card Clicks
        for (cat, card_box, _) in &view.category_cards {
            let cat_val = *cat;
            let sel_rc = Rc::clone(&view.selected_category);
            let card_clone = card_box.clone();
            let all_cards: Vec<Box> =
                view.category_cards.iter().map(|(_, b, _)| b.clone()).collect();
            let vr = view_rc.clone();

            let click = GestureClick::new();
            click.connect_pressed(move |_, _, _, _| {
                *sel_rc.borrow_mut() = cat_val;
                for b in &all_cards {
                    b.remove_css_class("active");
                }
                card_clone.add_css_class("active");
                *vr.visible_limit.borrow_mut() = PAGE_BATCH_SIZE;

                vr.refresh_ui();
            });
            card_box.add_controller(click);
        }

        // Wire Find Fixes button (searches fixes for current category)
        let view_rc2 = view.clone_refs();
        view.find_fixes_btn.connect_clicked(move |_| {
            let cur_cat = *view_rc2.selected_category.borrow();
            if cur_cat == HealthIssueCategory::DynamicRange {
                (view_rc2.on_scan)();
                return;
            }
            let mut issues = view_rc2.all_issues.borrow_mut();
            for issue in issues.iter_mut() {
                if issue.category == cur_cat {
                    // Generate clean proposed tags
                    if cur_cat == HealthIssueCategory::MissingInfo {
                        if issue.primary_track.title.is_empty()
                            || issue.primary_track.title.to_lowercase() == "unknown"
                        {
                            let stem = issue
                                .primary_track
                                .path
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or("");
                            issue.proposed_summary = format!("Set title to \"{}\"", stem);
                        }
                    } else if cur_cat == HealthIssueCategory::MissingLyrics {
                        issue.proposed_summary =
                            "Synchronized lyrics ready to download".to_string();
                    } else if cur_cat == HealthIssueCategory::MissingArtwork {
                        issue.proposed_summary =
                            "Check folder for album cover or embed artwork".to_string();
                    }
                }
            }
            drop(issues);
            view_rc2.refresh_ui();
        });

        // Wire Approve All / Measure All DR button
        let view_rc3 = view.clone_refs();
        view.approve_all_btn.connect_clicked(move |btn| {
            let cur_cat = *view_rc3.selected_category.borrow();

            if cur_cat == HealthIssueCategory::DynamicRange {
                let mut dr_tracks = Vec::new();
                {
                    let issues = view_rc3.all_issues.borrow();
                    let mut measuring = view_rc3.measuring_dr_ids.borrow_mut();
                    for issue in issues.iter() {
                        if issue.category == HealthIssueCategory::DynamicRange {
                            if measuring.insert(issue.primary_track.id.clone()) {
                                dr_tracks.push(issue.primary_track.clone());
                            }
                        }
                    }
                }
                view_rc3.refresh_ui();
                if !dr_tracks.is_empty() {
                    (view_rc3.on_measure_dr)(dr_tracks);
                }
                return;
            }

            let mut to_apply = Vec::new();
            {
                let mut issues = view_rc3.all_issues.borrow_mut();
                issues.retain(|i| {
                    if i.category == cur_cat {
                        to_apply.push(i.clone());
                        false
                    } else {
                        true
                    }
                });
            }
            view_rc3.refresh_ui();

            if to_apply.is_empty() {
                return;
            }

            let write_file = *view_rc3.write_to_file_mode.borrow();
            let btn_ref = btn.clone();
            btn_ref.set_sensitive(false);
            let on_done_cb = Rc::clone(&view_rc3.on_update);

            crate::ui::artwork::spawn_blocking_ui(
                move || {
                    to_apply
                        .into_iter()
                        .map(|issue| Self::prepare_and_write_fix(&issue, write_file))
                        .collect::<Vec<Track>>()
                },
                move |updated_tracks| {
                    btn_ref.set_sensitive(true);
                    for t in &updated_tracks {
                        ArtworkManager::invalidate_track(&t.id, &t.path);
                    }
                    on_done_cb(updated_tracks);
                },
            );
        });

        view
    }

    fn clone_refs(&self) -> ViewRefs {
        ViewRefs {
            issues_list: self.issues_list.clone(),
            score_label: self.score_label.clone(),
            summary_label: self.summary_label.clone(),
            section_title: self.section_title.clone(),
            apply_mode_box: self.apply_mode_box.clone(),
            find_fixes_btn: self.find_fixes_btn.clone(),
            approve_all_btn: self.approve_all_btn.clone(),
            approve_all_icon: self.approve_all_icon.clone(),
            approve_all_lbl: self.approve_all_lbl.clone(),
            category_cards: self.category_cards.clone(),
            selected_category: Rc::clone(&self.selected_category),
            all_issues: Rc::clone(&self.all_issues),
            measuring_dr_ids: Rc::clone(&self.measuring_dr_ids),
            write_to_file_mode: Rc::clone(&self.write_to_file_mode),
            visible_limit: Rc::clone(&self.visible_limit),
            dr_refresh_pending: Rc::clone(&self.dr_refresh_pending),
            on_scan: Rc::clone(&self.on_scan),
            on_play: Rc::clone(&self.on_play),
            on_edit: Rc::clone(&self.on_edit),
            on_update: Rc::clone(&self.on_update),
            on_measure_dr: Rc::clone(&self.on_measure_dr),
        }
    }

    pub fn widget(&self) -> &Box {
        &self.container
    }

    pub fn set_issues(&self, issues: Vec<HealthIssue>) {
        {
            let active_dr_ids: HashSet<String> = issues
                .iter()
                .filter(|i| i.category == HealthIssueCategory::DynamicRange)
                .map(|i| i.primary_track.id.clone())
                .collect();
            self.measuring_dr_ids
                .borrow_mut()
                .retain(|id| active_dr_ids.contains(id));
        }
        *self.all_issues.borrow_mut() = issues;
        *self.visible_limit.borrow_mut() = PAGE_BATCH_SIZE;
        let refs = self.clone_refs();
        refs.refresh_ui();
    }

    pub fn on_track_dr_measured(&self, track_id: &str, succeeded: bool) {
        self.measuring_dr_ids.borrow_mut().remove(track_id);
        if succeeded {
            self.all_issues.borrow_mut().retain(|i| {
                !(i.category == HealthIssueCategory::DynamicRange && i.primary_track.id == track_id)
            });
        } else {
            let mut issues = self.all_issues.borrow_mut();
            for i in issues.iter_mut() {
                if i.category == HealthIssueCategory::DynamicRange && i.primary_track.id == track_id
                {
                    i.proposed_summary =
                        "Could not decode audio stream for DR analysis".to_string();
                }
            }
        }

        let refs = self.clone_refs();
        refs.update_header_counts_only();

        if !self.dr_refresh_pending.get() {
            self.dr_refresh_pending.set(true);
            let refs_delayed = self.clone_refs();
            glib::timeout_add_local_once(Duration::from_millis(200), move || {
                refs_delayed.dr_refresh_pending.set(false);
                refs_delayed.refresh_ui();
            });
        }
    }

    fn prepare_and_write_fix(issue: &HealthIssue, write_to_file: bool) -> Track {
        let mut track = issue.primary_track.clone();

        match issue.category {
            HealthIssueCategory::MissingInfo => {
                if track.title.trim().is_empty() || track.title.to_lowercase() == "unknown" {
                    if let Some(stem) = track.path.file_stem().and_then(|s| s.to_str()) {
                        track.title = stem.to_string();
                    }
                }
                if track.artist.trim().is_empty()
                    || track.artist.to_lowercase() == "unknown artist"
                {
                    if let Some(parent) = track.path.parent().and_then(|p| p.file_name()) {
                        track.artist = parent.to_string_lossy().to_string();
                    }
                }
                if track.album.trim().is_empty() || track.album.to_lowercase() == "unknown album" {
                    if let Some(parent) = track.path.parent().and_then(|p| p.file_name()) {
                        track.album = parent.to_string_lossy().to_string();
                    }
                }
            }
            HealthIssueCategory::MissingLyrics => {
                let res = crate::lyrics::client::LyricsClient::fetch_remote(
                    &track.artist,
                    &track.title,
                    &track.album,
                    track.duration_secs,
                );
                crate::lyrics::client::LyricsClient::write_cache(&track.artist, &track.title, &res);
                if write_to_file {
                    if let crate::lyrics::client::FetchResult::Found(ref lrc) = res {
                        let sidecar = track.path.with_extension("lrc");
                        let _ = std::fs::write(sidecar, lrc);
                    }
                }
                return track;
            }
            _ => {}
        }

        if write_to_file && track.path.exists() {
            let _ = tagger::write_tags_to_file(&track);
            if let Ok(meta) = std::fs::metadata(&track.path) {
                track.file_size = Some(meta.len());
                track.modified_secs = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs());
            }
        }

        track
    }
}

#[derive(Clone)]
struct ViewRefs {
    issues_list: ListBox,
    score_label: Label,
    summary_label: Label,
    section_title: Label,
    apply_mode_box: Box,
    find_fixes_btn: Button,
    approve_all_btn: Button,
    approve_all_icon: Image,
    approve_all_lbl: Label,
    category_cards: Vec<(HealthIssueCategory, Box, Label)>,
    selected_category: Rc<RefCell<HealthIssueCategory>>,
    all_issues: Rc<RefCell<Vec<HealthIssue>>>,
    measuring_dr_ids: Rc<RefCell<HashSet<String>>>,
    write_to_file_mode: Rc<RefCell<bool>>,
    visible_limit: Rc<RefCell<usize>>,
    dr_refresh_pending: Rc<Cell<bool>>,
    on_scan: Rc<dyn Fn()>,
    on_play: Rc<dyn Fn(Track)>,
    on_edit: Rc<dyn Fn(Track)>,
    on_update: Rc<dyn Fn(Vec<Track>)>,
    on_measure_dr: Rc<dyn Fn(Vec<Track>)>,
}

impl ViewRefs {
    fn update_header_counts_only(&self) {
        let all = self.all_issues.borrow();
        let total_issues = all.len();

        let score = if total_issues == 0 {
            100
        } else {
            100usize.saturating_sub(total_issues * 3).max(10)
        };
        self.score_label.set_text(&format!("{}%", score));

        if total_issues == 0 {
            self.summary_label
                .set_text("Perfect health! No issues found across your audio library.");
        } else {
            self.summary_label.set_text(&format!(
                "Discovered {} actionable metadata, artwork, or dynamic range improvements",
                total_issues
            ));
        }

        let cur_cat = *self.selected_category.borrow();
        let mut cur_cat_count = 0usize;
        let mut cat_counts: Vec<(HealthIssueCategory, usize)> = self
            .category_cards
            .iter()
            .map(|(c, _, _)| (*c, 0usize))
            .collect();

        for issue in all.iter() {
            if let Some((_, cnt)) = cat_counts.iter_mut().find(|(c, _)| *c == issue.category) {
                *cnt += 1;
            }
            if issue.category == cur_cat {
                cur_cat_count += 1;
            }
        }
        drop(all);

        for ((_, _, count_lbl), (_, cat_count)) in self.category_cards.iter().zip(cat_counts.iter())
        {
            count_lbl.set_text(&cat_count.to_string());
            if *cat_count > 0 {
                count_lbl.add_css_class("nonzero");
            } else {
                count_lbl.remove_css_class("nonzero");
            }
        }

        let measuring_count = self.measuring_dr_ids.borrow().len();
        if cur_cat == HealthIssueCategory::DynamicRange && measuring_count > 0 {
            self.section_title.set_text(&format!(
                "{} • {} {} (Measuring {}…)",
                cur_cat.title().to_uppercase(),
                cur_cat_count,
                if cur_cat_count == 1 { "item" } else { "items" },
                measuring_count
            ));
        } else {
            self.section_title.set_text(&format!(
                "{} • {} {}",
                cur_cat.title().to_uppercase(),
                cur_cat_count,
                if cur_cat_count == 1 { "item" } else { "items" }
            ));
        }
    }

    fn refresh_ui(&self) {
        let all = self.all_issues.borrow();
        let total_issues = all.len();

        // 1. Update score
        let score = if total_issues == 0 {
            100
        } else {
            100usize.saturating_sub(total_issues * 3).max(10)
        };
        self.score_label.set_text(&format!("{}%", score));

        if total_issues == 0 {
            self.summary_label
                .set_text("Perfect health! No issues found across your audio library.");
        } else {
            self.summary_label.set_text(&format!(
                "Discovered {} actionable metadata, artwork, or dynamic range improvements",
                total_issues
            ));
        }

        // 2. Single-pass category counts + filtered slice
        let cur_cat = *self.selected_category.borrow();
        let mut filtered: Vec<HealthIssue> = Vec::new();
        let mut cat_counts: Vec<(HealthIssueCategory, usize)> = self
            .category_cards
            .iter()
            .map(|(c, _, _)| (*c, 0usize))
            .collect();

        for issue in all.iter() {
            if let Some((_, cnt)) = cat_counts.iter_mut().find(|(c, _)| *c == issue.category) {
                *cnt += 1;
            }
            if issue.category == cur_cat {
                filtered.push(issue.clone());
            }
        }
        drop(all);

        for ((_, _, count_lbl), (_, cat_count)) in self.category_cards.iter().zip(cat_counts.iter())
        {
            count_lbl.set_text(&cat_count.to_string());
            if *cat_count > 0 {
                count_lbl.add_css_class("nonzero");
            } else {
                count_lbl.remove_css_class("nonzero");
            }
        }

        // 3. Update toolbar controls
        let measuring_count = self.measuring_dr_ids.borrow().len();
        if cur_cat == HealthIssueCategory::DynamicRange && measuring_count > 0 {
            self.section_title.set_text(&format!(
                "{} • {} {} (Measuring {}…)",
                cur_cat.title().to_uppercase(),
                filtered.len(),
                if filtered.len() == 1 { "item" } else { "items" },
                measuring_count
            ));
        } else {
            self.section_title.set_text(&format!(
                "{} • {} {}",
                cur_cat.title().to_uppercase(),
                filtered.len(),
                if filtered.len() == 1 { "item" } else { "items" }
            ));
        }

        let is_tag_cat = matches!(cur_cat, HealthIssueCategory::MissingInfo);
        let is_dr_cat = cur_cat == HealthIssueCategory::DynamicRange;
        self.apply_mode_box
            .set_visible(is_tag_cat && !filtered.is_empty());
        self.find_fixes_btn
            .set_visible(!is_dr_cat && !filtered.is_empty());
        self.approve_all_btn.set_visible(!filtered.is_empty());

        if is_dr_cat {
            self.approve_all_icon
                .set_icon_name(Some("utilities-system-monitor-symbolic"));
            let all_queued = !filtered.is_empty() && measuring_count >= filtered.len();
            if all_queued {
                self.approve_all_lbl
                    .set_text(&format!("Measuring DR ({})…", measuring_count));
                self.approve_all_btn.set_sensitive(false);
            } else {
                self.approve_all_lbl
                    .set_text(&format!("Measure All DR ({})", filtered.len()));
                self.approve_all_btn.set_sensitive(true);
            }
        } else {
            self.approve_all_icon.set_icon_name(Some("emblem-ok-symbolic"));
            self.approve_all_lbl.set_text("Approve All");
            self.approve_all_btn.set_sensitive(true);
        }

        // 4. Populate list safely (paged batch to prevent UI hanging)
        while let Some(child) = self.issues_list.first_child() {
            self.issues_list.remove(&child);
        }

        if filtered.is_empty() {
            let empty_row = ListBoxRow::new();
            let empty_box = Box::new(Orientation::Vertical, 8);
            empty_box.set_margin_top(48);
            empty_box.set_margin_bottom(48);
            empty_box.set_halign(gtk::Align::Center);

            let ok_icon = Image::from_icon_name("emblem-ok-symbolic");
            ok_icon.set_pixel_size(32);
            empty_box.append(&ok_icon);

            let check_lbl = Label::new(Some(&format!("No {} issues found", cur_cat.title())));
            check_lbl.add_css_class("title");
            empty_box.append(&check_lbl);

            let sub_lbl = Label::new(Some(cur_cat.subtitle()));
            sub_lbl.add_css_class("time-readout");
            empty_box.append(&sub_lbl);

            empty_row.set_child(Some(&empty_box));
            self.issues_list.append(&empty_row);
            return;
        }

        let limit = *self.visible_limit.borrow();
        let batch_count = filtered.len().min(limit);
        let measuring_set = self.measuring_dr_ids.borrow().clone();

        for issue in filtered.iter().take(batch_count) {
            let row = ListBoxRow::new();
            let row_box = Box::new(Orientation::Horizontal, 14);
            row_box.add_css_class("song-row");

            // Async cover thumbnail (non-blocking)
            let thumb = Image::new();
            thumb.add_css_class("miller-row-thumb");
            thumb.set_size_request(36, 36);
            ArtworkManager::load_into_image_async(
                &thumb,
                &issue.primary_track,
                36,
                36,
                "media-optical-cd-audio-symbolic",
                22,
                false,
            );
            row_box.append(&thumb);

            // Issue Info text
            let text_vbox = Box::new(Orientation::Vertical, 3);
            text_vbox.set_hexpand(true);
            text_vbox.set_valign(gtk::Align::Center);

            let title_box = Box::new(Orientation::Horizontal, 8);
            let title_lbl = Label::new(Some(issue.primary_track.display_title()));
            title_lbl.add_css_class("player-title");
            title_lbl.set_halign(gtk::Align::Start);
            title_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
            title_box.append(&title_lbl);

            let fmt_badge = Label::new(Some(
                issue.primary_track.dsd_tier_label().unwrap_or(&issue.primary_track.format),
            ));
            fmt_badge.add_css_class("format-badge");
            title_box.append(&fmt_badge);

            let issue_badge = Label::new(Some(&issue.issue_description));
            issue_badge.add_css_class("format-badge");
            issue_badge.add_css_class("issue");
            title_box.append(&issue_badge);

            text_vbox.append(&title_box);

            let cur_lbl = Label::new(Some(&format!("Current: {}", issue.current_summary)));
            cur_lbl.add_css_class("time-readout");
            cur_lbl.set_halign(gtk::Align::Start);
            cur_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
            text_vbox.append(&cur_lbl);

            let is_dr = issue.category == HealthIssueCategory::DynamicRange;
            let is_measuring_this = is_dr && measuring_set.contains(&issue.primary_track.id);
            let prop_text = if is_measuring_this {
                "Status: Queued / Measuring TT DR dynamic range score…".to_string()
            } else {
                format!("Proposed: {}", issue.proposed_summary)
            };
            let prop_lbl = Label::new(Some(&prop_text));
            prop_lbl.add_css_class("player-artist");
            prop_lbl.set_halign(gtk::Align::Start);
            prop_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
            text_vbox.append(&prop_lbl);

            row_box.append(&text_vbox);

            // Action Buttons
            let actions_box = Box::new(Orientation::Horizontal, 8);
            actions_box.set_valign(gtk::Align::Center);

            // 1. Play preview button
            let play_btn = Button::from_icon_name("media-playback-start-symbolic");
            play_btn.add_css_class("flat");
            play_btn.set_tooltip_text(Some("Preview Track"));
            let t_play = issue.primary_track.clone();
            let op_p = Rc::clone(&self.on_play);
            play_btn.connect_clicked(move |_| {
                op_p(t_play.clone());
            });
            actions_box.append(&play_btn);

            // 2. Edit button
            let edit_btn = Button::with_label("Edit…");
            edit_btn.add_css_class("flat");
            edit_btn.set_tooltip_text(Some("Edit metadata tags"));
            let t_edit = issue.primary_track.clone();
            let op_e = Rc::clone(&self.on_edit);
            edit_btn.connect_clicked(move |_| {
                op_e(t_edit.clone());
            });
            actions_box.append(&edit_btn);

            // 3. Approve / Measure DR button
            let approve_btn = Button::new();
            let app_hbox = Box::new(Orientation::Horizontal, 4);
            let app_icon = Image::from_icon_name(if is_dr {
                "utilities-system-monitor-symbolic"
            } else {
                "emblem-ok-symbolic"
            });
            app_icon.set_pixel_size(12);
            app_hbox.append(&app_icon);
            let app_lbl = Label::new(Some(if is_measuring_this {
                "Measuring…"
            } else if is_dr {
                "Measure DR"
            } else {
                "Approve"
            }));
            app_hbox.append(&app_lbl);
            approve_btn.set_child(Some(&app_hbox));
            approve_btn.add_css_class("capsule");
            approve_btn.add_css_class("accent");
            approve_btn.set_sensitive(!is_measuring_this);

            let issue_id = issue.id.clone();
            let issue_clone = issue.clone();
            let vr = self.clone();
            approve_btn.connect_clicked(move |_| {
                if issue_clone.category == HealthIssueCategory::DynamicRange {
                    vr.measuring_dr_ids
                        .borrow_mut()
                        .insert(issue_clone.primary_track.id.clone());
                    vr.refresh_ui();
                    (vr.on_measure_dr)(vec![issue_clone.primary_track.clone()]);
                    return;
                }

                vr.all_issues.borrow_mut().retain(|i| i.id != issue_id);
                vr.refresh_ui();

                let write_file = *vr.write_to_file_mode.borrow();
                let op_up = Rc::clone(&vr.on_update);
                let issue_for_bg = issue_clone.clone();
                crate::ui::artwork::spawn_blocking_ui(
                    move || HealthView::prepare_and_write_fix(&issue_for_bg, write_file),
                    move |updated| {
                        ArtworkManager::invalidate_track(&updated.id, &updated.path);
                        op_up(vec![updated]);
                    },
                );
            });
            actions_box.append(&approve_btn);

            // 4. Dismiss button
            let dismiss_btn = Button::from_icon_name("window-close-symbolic");
            dismiss_btn.add_css_class("flat");
            dismiss_btn.set_tooltip_text(Some("Dismiss Issue"));

            let issue_id2 = issue.id.clone();
            let track_id2 = issue.primary_track.id.clone();
            let vr2 = self.clone();
            dismiss_btn.connect_clicked(move |_| {
                vr2.measuring_dr_ids.borrow_mut().remove(&track_id2);
                vr2.all_issues.borrow_mut().retain(|i| i.id != issue_id2);
                vr2.refresh_ui();
            });
            actions_box.append(&dismiss_btn);

            row_box.append(&actions_box);
            row.set_child(Some(&row_box));
            self.issues_list.append(&row);
        }

        // Show More / Show All Buttons if there are remaining issues in batch
        if filtered.len() > limit {
            let more_row = ListBoxRow::new();
            let more_box = Box::new(Orientation::Horizontal, 12);
            more_box.set_halign(gtk::Align::Center);
            more_box.set_margin_top(12);
            more_box.set_margin_bottom(12);

            let remaining = filtered.len() - limit;
            let next_step = remaining.min(PAGE_BATCH_SIZE);
            let more_btn = Button::with_label(&format!(
                "Show Next {} Items ({} remaining)",
                next_step, remaining
            ));
            more_btn.add_css_class("capsule");

            let vr_more = self.clone();
            more_btn.connect_clicked(move |_| {
                *vr_more.visible_limit.borrow_mut() += PAGE_BATCH_SIZE;
                vr_more.refresh_ui();
            });
            more_box.append(&more_btn);

            if remaining > PAGE_BATCH_SIZE {
                let total_len = filtered.len();
                let all_btn = Button::with_label(&format!("Show All ({} items)", total_len));
                all_btn.add_css_class("capsule");
                let vr_all = self.clone();
                all_btn.connect_clicked(move |_| {
                    *vr_all.visible_limit.borrow_mut() = usize::MAX;
                    vr_all.refresh_ui();
                });
                more_box.append(&all_btn);
            }

            more_row.set_child(Some(&more_box));
            self.issues_list.append(&more_row);
        }
    }
}
