use omaflac::audio::decoder;
use omaflac::library::health::{HealthIssueCategory, LibraryHealthManager};
use omaflac::library::playlist::PlaylistsManager;
use omaflac::library::track::Track;
use omaflac::library::Library;
use omaflac::lyrics::lrc::SyncedLyrics;
use std::path::PathBuf;
use std::time::Duration;

fn create_sample_library() -> Library {
    let t1 = Track {
        id: "1".into(),
        path: PathBuf::from("/music/floyd/time.flac"),
        title: "Time".into(),
        artist: "Pink Floyd".into(),
        album: "The Dark Side of the Moon".into(),
        album_artist: Some("Pink Floyd".into()),
        genre: Some("Progressive Rock".into()),
        year: Some(1973),
        release_date: Some("1973-03-24".into()),
        track_number: Some(4),
        disc_number: Some(1),
        duration_secs: 425,
        format: "FLAC".into(),
        sample_rate: Some(96000),
        bit_depth: Some(24),
        bitrate_kbps: Some(2800),
        has_cover_art: true,
        file_size: Some(45_000_000),
        modified_secs: Some(1_700_000_000),
        dynamic_range: None,
    };

    let t2 = Track {
        id: "2".into(),
        path: PathBuf::from("/music/floyd/money.flac"),
        title: "Money".into(),
        artist: "Pink Floyd".into(),
        album: "The Dark Side of the Moon".into(),
        album_artist: Some("Pink Floyd".into()),
        genre: Some("Progressive Rock".into()),
        year: Some(1973),
        release_date: Some("1973-03-24".into()),
        track_number: Some(6),
        disc_number: Some(1),
        duration_secs: 382,
        format: "FLAC".into(),
        sample_rate: Some(96000),
        bit_depth: Some(24),
        bitrate_kbps: Some(2850),
        has_cover_art: true,
        file_size: Some(42_000_000),
        modified_secs: Some(1_700_000_000),
        dynamic_range: None,
    };

    let t3 = Track {
        id: "3".into(),
        path: PathBuf::from("/music/radiohead/karma.flac"),
        title: "Karma Police".into(),
        artist: "Radiohead".into(),
        album: "OK Computer".into(),
        album_artist: Some("Radiohead".into()),
        genre: Some("Alternative Rock".into()),
        year: Some(1997),
        release_date: Some("1997-05-21".into()),
        track_number: Some(6),
        disc_number: Some(1),
        duration_secs: 261,
        format: "FLAC".into(),
        sample_rate: Some(44100),
        bit_depth: Some(16),
        bitrate_kbps: Some(920),
        has_cover_art: true,
        file_size: Some(28_000_000),
        modified_secs: Some(1_700_000_000),
        dynamic_range: None,
    };

    let mut lib = Library::default();
    lib.tracks = vec![t1, t2, t3];
    lib
}

#[test]
fn test_search_matches_query() {
    let lib = create_sample_library();

    let floyd_matches = lib.search("Floyd");
    assert_eq!(floyd_matches.len(), 2);

    let karma_matches = lib.search("Karma");
    assert_eq!(karma_matches.len(), 1);
    assert_eq!(karma_matches[0].title, "Karma Police");

    let artists = lib.search_artists("Radio");
    assert_eq!(artists.len(), 1);
    assert_eq!(artists[0].name, "Radiohead");

    let albums = lib.search_albums("Dark");
    assert_eq!(albums.len(), 1);
    assert_eq!(albums[0].album, "The Dark Side of the Moon");
}

#[test]
fn test_dsd_and_ape_file_support() {
    let dsd_track = Track {
        id: "dsd1".into(),
        path: PathBuf::from("/music/sacd/track.dsf"),
        title: "DSD Track".into(),
        artist: "SACD Artist".into(),
        album: "SACD Album".into(),
        album_artist: None,
        genre: None,
        year: Some(2020),
        release_date: None,
        track_number: Some(1),
        disc_number: Some(1),
        duration_secs: 180,
        format: "DSD".into(),
        sample_rate: Some(2_822_400), // 2.82 MHz
        bit_depth: Some(1),
        bitrate_kbps: Some(5644),
        has_cover_art: true,
        file_size: Some(120_000_000),
        modified_secs: Some(1_700_000_000),
        dynamic_range: None,
    };

    assert!(dsd_track.is_lossless());
    assert_eq!(dsd_track.dsd_tier_label(), Some("DSD64"));
    assert_eq!(
        dsd_track.formatted_sample_rate(),
        Some("2.82 MHz (DSD64)".to_string())
    );
    assert!(dsd_track.quality_info().contains("DSD64"));

    let ape_track = Track {
        id: "ape1".into(),
        path: PathBuf::from("/music/monkeys/song.ape"),
        title: "Monkey Song".into(),
        artist: "APE Artist".into(),
        album: "APE Album".into(),
        album_artist: None,
        genre: None,
        year: Some(2015),
        release_date: None,
        track_number: Some(2),
        disc_number: Some(1),
        duration_secs: 210,
        format: "APE".into(),
        sample_rate: Some(96000),
        bit_depth: Some(24),
        bitrate_kbps: Some(2400),
        has_cover_art: false,
        file_size: Some(60_000_000),
        modified_secs: Some(1_700_000_000),
        dynamic_range: None,
    };

    assert!(ape_track.is_lossless());
    assert_eq!(ape_track.dsd_tier_label(), None);
    assert!(ape_track.quality_info().contains("24-bit"));
    assert!(ape_track.quality_info().contains("96 kHz"));
    assert!(ape_track.quality_info().contains("Lossless"));

    // Verify custom format detection
    assert!(decoder::is_custom_format(&dsd_track.path));
    assert!(decoder::is_custom_format(&ape_track.path));
    assert!(!decoder::is_custom_format(&PathBuf::from("/music/song.flac")));

    // Verify cache key generation
    let key1 = decoder::cache_key_for_path(&dsd_track.path);
    let key2 = decoder::cache_key_for_path(&ape_track.path);
    assert!(!key1.is_empty());
    assert_ne!(key1, key2);
}

#[test]
fn test_library_health_analysis() {
    let t_healthy = Track {
        id: "h1".into(),
        path: PathBuf::from("/music/a/1.flac"),
        title: "Song 1".into(),
        artist: "Good Artist".into(),
        album: "Good Album".into(),
        album_artist: Some("Good Artist".into()),
        genre: Some("Rock".into()),
        year: Some(2020),
        release_date: None,
        track_number: Some(1),
        disc_number: Some(1),
        duration_secs: 200,
        format: "FLAC".into(),
        sample_rate: Some(44100),
        bit_depth: Some(16),
        bitrate_kbps: Some(800),
        has_cover_art: true,
        file_size: None,
        modified_secs: None,
        dynamic_range: None,
    };

    let t_missing_info = Track {
        id: "m1".into(),
        path: PathBuf::from("/music/b/unknown.flac"),
        title: "".into(), // missing title
        artist: "".into(), // missing artist
        album: "".into(), // missing album
        album_artist: None,
        genre: None,
        year: None,
        release_date: None,
        track_number: None, // missing track number
        disc_number: None,
        duration_secs: 150,
        format: "FLAC".into(),
        sample_rate: None,
        bit_depth: None,
        bitrate_kbps: None,
        has_cover_art: false, // missing cover
        file_size: None,
        modified_secs: None,
        dynamic_range: None,
    };

    let mut t_with_dr = t_healthy.clone();
    t_with_dr.id = "h2".into();
    t_with_dr.dynamic_range = Some(14);

    let issues = LibraryHealthManager::analyze(&[
        t_healthy.clone(),
        t_missing_info.clone(),
        t_with_dr.clone(),
    ]);
    assert!(!issues.is_empty());

    assert_eq!(
        HealthIssueCategory::all(),
        &[
            HealthIssueCategory::MissingInfo,
            HealthIssueCategory::MissingArtwork,
            HealthIssueCategory::MissingLyrics,
            HealthIssueCategory::DynamicRange,
        ]
    );

    let has_missing_info = issues.iter().any(|i| i.category == HealthIssueCategory::MissingInfo);
    assert!(has_missing_info, "Should detect missing metadata");

    let has_missing_art = issues.iter().any(|i| i.category == HealthIssueCategory::MissingArtwork);
    assert!(has_missing_art, "Should detect missing artwork");

    let dr_issue_ids: Vec<&str> = issues
        .iter()
        .filter(|i| i.category == HealthIssueCategory::DynamicRange)
        .map(|i| i.primary_track.id.as_str())
        .collect();
    assert_eq!(
        dr_issue_ids,
        vec!["h1", "m1"],
        "Should detect all songs without a DR score and exclude songs with a DR score"
    );
}

#[test]
fn test_5_line_lyrics_window() {
    let sample = "\
[00:05.00] Line 1
[00:15.00] Line 2
[00:25.00] Line 3
[00:35.00] Line 4
[00:45.00] Line 5
";
    let synced = SyncedLyrics::from_lrc(sample).unwrap();
    assert_eq!(synced.lines.len(), 5);

    // At 27 seconds, Line 3 is active
    let win = synced.get_window_5(Duration::from_secs(27));
    assert_eq!(win.curr.unwrap().text, "Line 3");
    assert_eq!(win.prev1.unwrap().text, "Line 2");
    assert_eq!(win.prev2.unwrap().text, "Line 1");
    assert_eq!(win.next1.unwrap().text, "Line 4");
    assert_eq!(win.next2.unwrap().text, "Line 5");
    assert!(!win.is_instrumental_gap);
}

#[test]
fn test_playlists_manager_operations() {
    let mut pm = PlaylistsManager::default();

    // Favorites
    assert!(!pm.is_favorite("track_1"));
    let is_fav = pm.toggle_favorite("track_1");
    assert!(is_fav);
    assert!(pm.is_favorite("track_1"));
    let is_fav2 = pm.toggle_favorite("track_1");
    assert!(!is_fav2);
    assert!(!pm.is_favorite("track_1"));

    // Recently Played
    pm.add_recently_played("track_A");
    pm.add_recently_played("track_B");
    assert_eq!(pm.recently_played, vec!["track_B", "track_A"]);

    // Custom Playlists
    let id = pm.create_playlist("Acoustic Vibes");
    pm.add_track(&id, "track_A");
    pm.add_track(&id, "track_B");
    assert_eq!(pm.get_playlist(&id).unwrap().track_ids.len(), 2);

    pm.remove_track(&id, 0);
    assert_eq!(pm.get_playlist(&id).unwrap().track_ids, vec!["track_B"]);

    pm.delete_playlist(&id);
    assert!(pm.get_playlist(&id).is_none());
}

#[test]
fn test_artist_sorting_ignores_leading_the() {
    let mut lib = create_sample_library();
    let make_track = |id: &str, artist: &str, album: &str, title: &str| Track {
        id: id.into(),
        path: PathBuf::from(format!("/music/{}/{}/{}.flac", artist, album, title)),
        title: title.into(),
        artist: artist.into(),
        album: album.into(),
        album_artist: Some(artist.into()),
        genre: Some("Rock".into()),
        year: Some(1970),
        release_date: Some("1970-01-01".into()),
        track_number: Some(1),
        disc_number: Some(1),
        duration_secs: 180,
        format: "FLAC".into(),
        sample_rate: Some(44100),
        bit_depth: Some(16),
        bitrate_kbps: Some(900),
        has_cover_art: true,
        file_size: Some(20_000_000),
        modified_secs: Some(1_700_000_000),
        dynamic_range: None,
    };

    lib.tracks.push(make_track("4", "The Beatles", "Abbey Road", "Come Together"));
    lib.tracks.push(make_track("5", "The Doors", "L.A. Woman", "Riders on the Storm"));
    lib.tracks.push(make_track("6", "Aerosmith", "Toys in the Attic", "Sweet Emotion"));

    let artists = lib.artists();
    // "The Beatles" should sort under 'B', "The Doors" under 'D', "Pink Floyd" under 'P', "Radiohead" under 'R'
    assert_eq!(
        artists,
        vec![
            "Aerosmith",
            "The Beatles",
            "The Doors",
            "Pink Floyd",
            "Radiohead"
        ]
    );
}

#[test]
fn test_albums_view_card_sizing_and_truncation() {
    if gtk::init().is_err() {
        return;
    }
    use gtk::prelude::*;
    use omaflac::ui::views::albums_view::AlbumsView;
    use std::cell::RefCell;
    use std::rc::Rc;

    let mut lib = Library::default();
    let track_long = Track {
        id: "100".into(),
        path: PathBuf::from("/music/beatles/sgt.flac"),
        title: "Sgt. Pepper's Lonely Hearts Club Band".into(),
        artist: "The Beatles".into(),
        album: "Sgt. Pepper's Lonely Hearts Club Band (Super Deluxe 50th Anniversary Edition Remastered 2017)".into(),
        album_artist: Some("The Beatles".into()),
        genre: Some("Rock".into()),
        year: Some(1967),
        release_date: Some("1967-05-26".into()),
        track_number: Some(1),
        disc_number: Some(1),
        duration_secs: 122,
        format: "FLAC".into(),
        sample_rate: Some(96000),
        bit_depth: Some(24),
        bitrate_kbps: Some(2500),
        has_cover_art: false,
        file_size: Some(30_000_000),
        modified_secs: Some(1_700_000_000),
        dynamic_range: None,
    };
    lib.tracks.push(track_long);

    let albums_view = AlbumsView::new();
    let parent_win = gtk::ApplicationWindow::builder().build();
    let playlists = Rc::new(RefCell::new(PlaylistsManager::default()));

    albums_view.update(
        &lib,
        playlists,
        &parent_win,
        |_t, _q| {},
        |_t| {},
        |_t| {},
        |_id| {},
        || {},
        |_id| {},
        |_t| {},
    );

    // Get the child FlowBoxChild
    let scrolled = albums_view.widget();
    let viewport = scrolled.child().unwrap().downcast::<gtk::Viewport>().unwrap();
    let flow_box = viewport.child().unwrap().downcast::<gtk::FlowBox>().unwrap();
    let child = flow_box.first_child().expect("Should have at least 1 FlowBoxChild");

    // Measure the FlowBoxChild horizontal natural width
    let (_min, nat, _, _) = child.measure(gtk::Orientation::Horizontal, -1);
    // FlowBoxChild is at most 166px without CSS (160px inner card + 6px default FlowBoxChild margin/padding)
    assert!(nat <= 166, "FlowBoxChild natural width should be ~160px, got {}", nat);

    // The child's inner card Box
    let card = child.first_child().expect("Should have inner card").downcast::<gtk::Box>().unwrap();
    let (_c_min, c_nat, _, _) = card.measure(gtk::Orientation::Horizontal, -1);
    assert_eq!(c_nat, 160, "Inner card natural width should be exactly 160px");

    // Verify title label has ellipsize End and max_width_chars 1
    let cover = card.first_child().unwrap();
    let title_label = cover.next_sibling().unwrap().downcast::<gtk::Label>().unwrap();
    assert_eq!(title_label.ellipsize(), gtk::pango::EllipsizeMode::End);
    assert_eq!(title_label.max_width_chars(), 1);
    assert_eq!(title_label.lines(), 1);

    // Verify Sidebar single-click (ListBox::row-activated) and keyboard (ListBoxRow::activate) navigation
    use omaflac::ui::components::sidebar::{NavigationTarget, Sidebar};
    let navigated: Rc<RefCell<Vec<NavigationTarget>>> = Rc::new(RefCell::new(Vec::new()));
    let refresh_count = Rc::new(RefCell::new(0usize));

    let nav_sink = Rc::clone(&navigated);
    let rf_sink = Rc::clone(&refresh_count);
    let sidebar = Sidebar::new(
        move |target| nav_sink.borrow_mut().push(target),
        || {},
        move || *rf_sink.borrow_mut() += 1,
    );
    parent_win.set_child(Some(sidebar.widget()));

    let sb_viewport = sidebar
        .widget()
        .child()
        .unwrap()
        .downcast::<gtk::Viewport>()
        .unwrap();
    let sb_vbox = sb_viewport
        .child()
        .unwrap()
        .downcast::<gtk::Box>()
        .unwrap();

    let mut nav_lists: Vec<gtk::ListBox> = Vec::new();
    let mut footer_list_opt: Option<gtk::ListBox> = None;
    let mut cur = sb_vbox.first_child();
    while let Some(w) = cur {
        if let Ok(lb) = w.clone().downcast::<gtk::ListBox>() {
            nav_lists.push(lb);
        } else if w.has_css_class("sidebar-footer") {
            if let Ok(fb) = w.clone().downcast::<gtk::Box>() {
                if let Some(fc) = fb.first_child() {
                    if let Ok(flb) = fc.downcast::<gtk::ListBox>() {
                        footer_list_opt = Some(flb);
                    }
                }
            }
        }
        cur = w.next_sibling();
    }

    assert_eq!(nav_lists.len(), 3, "Expected Library, Now Playing, and Playlists ListBoxes");
    for lb in &nav_lists {
        assert!(lb.activates_on_single_click());
        let mut idx = 0;
        while let Some(row) = lb.row_at_index(idx) {
            lb.emit_by_name::<()>("row-activated", &[&row]);
            idx += 1;
        }
    }

    assert_eq!(
        *navigated.borrow(),
        vec![
            NavigationTarget::Artists,
            NavigationTarget::Albums,
            NavigationTarget::Songs,
            NavigationTarget::Health,
            NavigationTarget::Visualizer,
            NavigationTarget::Favorites,
            NavigationTarget::RecentlyPlayed,
        ]
    );

    let footer_lb = footer_list_opt.expect("Expected footer ListBox for Refresh Library");
    assert!(footer_lb.activates_on_single_click());
    let refresh_row = footer_lb.row_at_index(0).expect("Expected Refresh Library row");
    footer_lb.emit_by_name::<()>("row-activated", &[&refresh_row]);
    assert_eq!(*refresh_count.borrow(), 1);

    // Keyboard activation on a focused ListBoxRow should delegate to row-activated once (not twice)
    navigated.borrow_mut().clear();
    let albums_row = nav_lists[0].row_at_index(1).unwrap();
    WidgetExt::activate(&albums_row);
    assert_eq!(*navigated.borrow(), vec![NavigationTarget::Albums]);

    WidgetExt::activate(&refresh_row);
    assert_eq!(*refresh_count.borrow(), 2);
}

#[test]
fn test_instant_volume_adjustment() {
    use omaflac::audio::AudioEngine;

    if let Ok(audio) = AudioEngine::new() {
        // Initial volume is 0.8
        assert!((audio.volume() - 0.8).abs() < 0.001);

        // Immediate volume change to 0.42
        audio.set_volume(0.42);
        assert!((audio.volume() - 0.42).abs() < 0.001);

        // Mute to 0.0
        audio.set_volume(0.0);
        assert_eq!(audio.volume(), 0.0);

        // Boost clamped to 1.5
        audio.set_volume(2.0);
        assert_eq!(audio.volume(), 1.5);

        // Negative clamped to 0.0
        audio.set_volume(-0.5);
        assert_eq!(audio.volume(), 0.0);
    }
}

#[test]
fn test_dynamic_range_scores_and_ratings() {
    use omaflac::audio::dynamic_range::{DynamicRangeRatingCategory, DynamicRangeResult};

    let audiophile_res = DynamicRangeResult::simple(15);
    assert_eq!(audiophile_res.rating_category(), DynamicRangeRatingCategory::Audiophile);
    assert_eq!(audiophile_res.rating_category().title(), "Audiophile Master");
    assert_eq!(audiophile_res.rating_category().css_class(), "dr-audiophile");

    let compressed_res = DynamicRangeResult::simple(6);
    assert_eq!(compressed_res.rating_category(), DynamicRangeRatingCategory::Compressed);
    assert_eq!(compressed_res.rating_category().title(), "Compressed (Loudness War)");
    assert_eq!(compressed_res.rating_category().css_class(), "dr-compressed");

    let severe_res = DynamicRangeResult::simple(3);
    assert_eq!(severe_res.rating_category(), DynamicRangeRatingCategory::Severe);
    assert_eq!(severe_res.rating_category().title(), "Severely Compressed");
    assert_eq!(severe_res.rating_category().css_class(), "dr-severe");
}

#[test]
fn test_songs_view_table_instantiation_and_update() {
    let _ = gtk::init();
    use omaflac::ui::views::songs_view::SongsView;
    let view = SongsView::new();
    let library = create_sample_library();
    let pm = std::rc::Rc::new(std::cell::RefCell::new(PlaylistsManager::default()));
    view.update(
        &library.tracks,
        &[],
        pm,
        |_, _| {},
        |_| {},
        |_| {},
        |_| {},
        || {},
        |_| {},
        |_| {},
    );
    view.set_playing_id(Some("1".to_string()));
    view.set_favorite_state("1", true);
    view.update_track_dr("1", 14);
}

