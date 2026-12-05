use crate::audio::dynamic_range::DynamicRangeResult;
use crate::audio::player::{PlaybackState, PlayerEvent};
use crate::audio::AudioEngine;
use crate::config::{AppConfig, RepeatMode};
use crate::library::health::LibraryHealthManager;
use crate::library::playlist::PlaylistsManager;
use crate::library::scanner::{ScanUpdate, Scanner};
use crate::library::track::Track;
use crate::library::Library;
use crate::ui::components::header::Header;
use crate::ui::components::player_bar::PlayerBar;
use crate::ui::components::sidebar::{NavigationTarget, Sidebar};
use crate::ui::components::toast::ToastOverlay;
use crate::ui::views::albums_view::AlbumsView;
use crate::ui::views::artists_view::ArtistsView;
use crate::ui::views::health_view::HealthView;
use crate::ui::views::now_playing_view::NowPlayingView;
use crate::ui::views::playlists_view::PlaylistsView;
use crate::ui::views::settings_dialog::SettingsDialog;
use crate::ui::views::songs_view::SongsView;
use gtk::gdk::Key;
use gtk::prelude::*;
use gtk::{
    Application, ApplicationWindow, Box, Button, EventControllerKey, Label, Orientation, Overlay,
    Paned, Stack,
};
use rand::seq::SliceRandom;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

static NEXT_WIN_ID: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static DR_RESULT_HANDLERS: RefCell<HashMap<u64, std::boxed::Box<dyn Fn()>>> = RefCell::new(HashMap::new());
}

struct DrJob {
    track: Track,
    cancel_token: Arc<AtomicBool>,
    force: bool,
}

#[derive(Default)]
struct DrWorkQueue {
    high_priority: VecDeque<DrJob>,
    batch: VecDeque<DrJob>,
    queued_batch_ids: HashSet<String>,
    closed: bool,
}

struct SyncDelta {
    upserted: Vec<Track>,
    removed_paths: Vec<PathBuf>,
    backfilled_stats: Vec<(PathBuf, Option<u64>, Option<u64>)>,
    replaced_all: Option<Vec<Track>>,
}

pub struct MainWindow {
    win_id: u64,
    window: ApplicationWindow,
    audio: Arc<AudioEngine>,
    library: Rc<RefCell<Library>>,
    config: Rc<RefCell<AppConfig>>,
    playlists: Rc<RefCell<PlaylistsManager>>,
    header: Rc<Header>,
    sidebar: Rc<Sidebar>,
    player_bar: Rc<PlayerBar>,
    toast: ToastOverlay,
    stack: Stack,
    artists_view: Rc<ArtistsView>,
    albums_view: Rc<AlbumsView>,
    songs_view: Rc<SongsView>,
    now_playing_view: Rc<NowPlayingView>,
    health_view: Rc<HealthView>,
    playlists_view: Rc<PlaylistsView>,
    current_track: Rc<RefCell<Option<Track>>>,
    queue: Rc<RefCell<Vec<Track>>>,
    queue_index: Rc<RefCell<usize>>,
    is_library_shuffle: Rc<RefCell<bool>>,
    refresh_pending: Cell<bool>,
    is_syncing: Cell<bool>,
    artists_dirty: Cell<bool>,
    albums_dirty: Cell<bool>,
    songs_dirty: Cell<bool>,
    health_dirty: Cell<bool>,
    health_gen: Cell<u64>,
    resize_save_source: RefCell<Option<glib::SourceId>>,
    lib_save_source: RefCell<Option<glib::SourceId>>,
    dr_save_source: RefCell<Option<glib::SourceId>>,
    search_debounce: RefCell<Option<glib::SourceId>>,
    current_dr_cancel: RefCell<Option<Arc<AtomicBool>>>,
    dr_worker_state: Arc<(Mutex<DrWorkQueue>, Condvar)>,
}

impl Drop for MainWindow {
    fn drop(&mut self) {
        if let Ok(mut q) = self.dr_worker_state.0.lock() {
            q.closed = true;
            self.dr_worker_state.1.notify_all();
        }
        if let Some(cancel) = self.current_dr_cancel.borrow_mut().take() {
            cancel.store(true, Ordering::Relaxed);
        }
        let win_id = self.win_id;
        DR_RESULT_HANDLERS.with(|map| {
            map.borrow_mut().remove(&win_id);
        });
    }
}

impl MainWindow {
    pub fn new(app: &Application) -> Rc<Self> {
        let win_id = NEXT_WIN_ID.fetch_add(1, Ordering::Relaxed);

        let window = ApplicationWindow::builder()
            .application(app)
            .title("OmaFLAC")
            .icon_name("omaflac")
            .default_width(1120)
            .default_height(740)
            .build();

        let audio = Arc::new(AudioEngine::new().expect("Failed to initialize AudioEngine"));
        let config = Rc::new(RefCell::new(AppConfig::load()));
        audio.visualizer().set_fps(config.borrow().visualizer_fps);

        let library = Rc::new(RefCell::new(Library::load()));
        let playlists = Rc::new(RefCell::new(PlaylistsManager::load()));

        let current_track = Rc::new(RefCell::new(None));
        let queue = Rc::new(RefCell::new(Vec::new()));
        let queue_index = Rc::new(RefCell::new(0));
        let is_library_shuffle = Rc::new(RefCell::new(false));

        let toast = ToastOverlay::new();

        // Overlay holds main layout + floating toast
        let overlay = Overlay::new();
        overlay.set_vexpand(true);
        overlay.set_hexpand(true);

        // Weak reference container for circular UI event dispatching
        let weak_win: Rc<RefCell<Option<Weak<MainWindow>>>> = Rc::new(RefCell::new(None));

        // Views Stack
        let stack = Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.set_transition_duration(150);
        stack.set_vexpand(true);
        stack.set_hexpand(true);

        let parent_win = window.clone();
        let w = Rc::clone(&weak_win);
        let on_measure_dr_np = move |tid: String| {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.measure_track_dynamic_range(&tid, true);
            }
        };
        let now_playing_view = Rc::new(NowPlayingView::new(
            Arc::clone(&audio),
            &parent_win,
            on_measure_dr_np,
        ));

        let w = Rc::clone(&weak_win);
        let on_columns_resized = move |art_w: i32, alb_w: i32| {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                let mut cfg = win.config.borrow_mut();
                if cfg.artists_col_width != art_w || cfg.albums_col_width != alb_w {
                    cfg.artists_col_width = art_w;
                    cfg.albums_col_width = alb_w;
                    drop(cfg);
                    win.schedule_config_save();
                }
            }
        };
        let artists_view = Rc::new(ArtistsView::new(
            config.borrow().artists_col_width,
            config.borrow().albums_col_width,
            on_columns_resized,
        ));
        let albums_view = Rc::new(AlbumsView::new());
        let songs_view = Rc::new(SongsView::new());

        let w = Rc::clone(&weak_win);
        let on_health_scan = move || {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.recheck_library_health();
            }
        };
        let w = Rc::clone(&weak_win);
        let on_health_play = move |track: Track| {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.play_track_immediate(track);
            }
        };
        let w = Rc::clone(&weak_win);
        let on_health_edit = move |track: Track| {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.open_metadata_dialog(track);
            }
        };
        let w = Rc::clone(&weak_win);
        let on_health_updated = move |tracks: Vec<Track>| {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.handle_tracks_updated_batch(tracks);
            }
        };
        let w = Rc::clone(&weak_win);
        let on_health_measure_dr = move |tracks: Vec<Track>| {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.enqueue_batch_dynamic_range(tracks);
            }
        };
        let health_view = Rc::new(HealthView::new(
            on_health_scan,
            on_health_play,
            on_health_edit,
            on_health_updated,
            on_health_measure_dr,
        ));

        let w = Rc::clone(&weak_win);
        let on_play_pl = move |track: Track| {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.play_track_immediate(track);
            }
        };
        let w = Rc::clone(&weak_win);
        let on_rename_pl = move |id: String, cur_name: String| {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.prompt_rename_playlist(id, cur_name);
            }
        };
        let w = Rc::clone(&weak_win);
        let on_del_pl = move |id: String| {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.playlists.borrow_mut().delete_playlist(&id);
                win.sidebar
                    .update_playlists(&win.playlists.borrow(), win.make_nav_handler());
                win.navigate_to(NavigationTarget::Artists);
            }
        };
        let playlists_view = Rc::new(PlaylistsView::new(on_play_pl, on_rename_pl, on_del_pl));

        stack.add_named(artists_view.widget(), Some("artists"));
        stack.add_named(albums_view.widget(), Some("albums"));
        stack.add_named(songs_view.widget(), Some("songs"));
        stack.add_named(now_playing_view.widget(), Some("visualizer"));
        stack.add_named(health_view.widget(), Some("health"));
        stack.add_named(playlists_view.widget(), Some("playlists"));
        stack.set_visible_child_name("artists");

        // Header
        let w = Rc::clone(&weak_win);
        let on_toggle_shuffle_all = move || {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.toggle_continuous_library_shuffle();
            }
        };
        let w = Rc::clone(&weak_win);
        let on_search = move |query: String| {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.handle_search(query);
            }
        };
        let w = Rc::clone(&weak_win);
        let on_open_settings = move || {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.open_settings_dialog();
            }
        };
        let w = Rc::clone(&weak_win);
        let on_close_window = move || {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.window.close();
            }
        };

        let header = Rc::new(Header::new(
            on_toggle_shuffle_all,
            on_search,
            on_open_settings,
            on_close_window,
        ));
        window.set_titlebar(Some(header.widget()));

        // Sidebar Navigation
        let w = Rc::clone(&weak_win);
        let on_navigate = move |target: NavigationTarget| {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.navigate_to(target);
            }
        };
        let w = Rc::clone(&weak_win);
        let on_new_playlist = move || {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.prompt_new_playlist();
            }
        };
        let w = Rc::clone(&weak_win);
        let on_refresh_sidebar = move || {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.start_library_sync(true);
            }
        };
        let sidebar = Rc::new(Sidebar::new(on_navigate, on_new_playlist, on_refresh_sidebar));

        // Player Bar (placed only over the content area)
        let w = Rc::clone(&weak_win);
        let on_play_pause = move || {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.toggle_play_pause();
            }
        };
        let w = Rc::clone(&weak_win);
        let on_prev = move || {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.play_previous();
            }
        };
        let w = Rc::clone(&weak_win);
        let on_next = move || {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.play_next();
            }
        };
        let w = Rc::clone(&weak_win);
        let on_repeat = move || {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.cycle_repeat();
            }
        };
        let w = Rc::clone(&weak_win);
        let on_shuffle = move || {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.toggle_queue_shuffle();
            }
        };
        let w = Rc::clone(&weak_win);
        let on_open_visualizer = move || {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.navigate_to(NavigationTarget::Visualizer);
            }
        };

        let w = Rc::clone(&weak_win);
        let on_fav_player = move |tid: String| {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.toggle_favorite_by_id(&tid);
            }
        };

        let w = Rc::clone(&weak_win);
        let on_measure_dr_player = move |tid: String| {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                win.measure_track_dynamic_range(&tid, true);
            }
        };

        let player_bar = Rc::new(PlayerBar::new(
            Arc::clone(&audio),
            on_play_pause,
            on_prev,
            on_next,
            on_repeat,
            on_shuffle,
            on_open_visualizer,
            on_fav_player,
            on_measure_dr_player,
        ));
        player_bar.update_repeat(config.borrow().repeat_mode);
        player_bar.update_shuffle(config.borrow().shuffle);

        // Content Area VBox: Stack on top + Player Bar pinned to the bottom of the content area
        let content_vbox = Box::new(Orientation::Vertical, 0);
        content_vbox.set_vexpand(true);
        content_vbox.set_hexpand(true);
        content_vbox.append(&stack);
        content_vbox.append(player_bar.widget());

        // Center Paned: Sidebar (extends to bottom of window) vs Content Area
        let center_paned = Paned::new(Orientation::Horizontal);
        center_paned.set_position(config.borrow().sidebar_width);
        center_paned.set_vexpand(true);
        center_paned.set_hexpand(true);
        center_paned.set_resize_start_child(false);
        center_paned.set_shrink_start_child(false);
        center_paned.set_resize_end_child(true);
        center_paned.set_shrink_end_child(false);
        center_paned.set_start_child(Some(sidebar.widget()));
        center_paned.set_end_child(Some(&content_vbox));

        let w = Rc::clone(&weak_win);
        center_paned.connect_notify_local(Some("position"), move |p, _| {
            if let Some(Some(win)) = w.borrow().as_ref().map(|w| w.upgrade()) {
                let new_pos = p.position();
                let mut cfg = win.config.borrow_mut();
                if cfg.sidebar_width != new_pos {
                    cfg.sidebar_width = new_pos;
                    drop(cfg);
                    win.schedule_config_save();
                }
            }
        });

        overlay.set_child(Some(&center_paned));
        overlay.add_overlay(toast.widget());

        window.set_child(Some(&overlay));

        let dr_worker_state = Arc::new((Mutex::new(DrWorkQueue::default()), Condvar::new()));

        let main_win = Rc::new(Self {
            win_id,
            window,
            audio,
            library,
            config,
            playlists,
            header,
            sidebar,
            player_bar,
            toast,
            stack,
            artists_view,
            albums_view,
            songs_view,
            now_playing_view,
            health_view,
            playlists_view,
            current_track,
            queue,
            queue_index,
            is_library_shuffle,
            refresh_pending: Cell::new(false),
            is_syncing: Cell::new(false),
            artists_dirty: Cell::new(true),
            albums_dirty: Cell::new(true),
            songs_dirty: Cell::new(true),
            health_dirty: Cell::new(true),
            health_gen: Cell::new(0),
            resize_save_source: RefCell::new(None),
            lib_save_source: RefCell::new(None),
            dr_save_source: RefCell::new(None),
            search_debounce: RefCell::new(None),
            current_dr_cancel: RefCell::new(None),
            dr_worker_state,
        });

        *weak_win.borrow_mut() = Some(Rc::downgrade(&main_win));

        // Flush any pending debounced saves cleanly on window close
        let weak_close = Rc::downgrade(&main_win);
        main_win.window.connect_close_request(move |_| {
            if let Some(win) = weak_close.upgrade() {
                win.flush_pending_saves();
            }
            glib::Propagation::Proceed
        });

        main_win.start_dr_worker();
        main_win.setup_shortcuts();
        main_win.setup_background_events();
        main_win.refresh_all();

        if main_win.library.borrow().tracks.is_empty() {
            main_win.start_library_sync(false);
        } else {
            let weak_sync = Rc::downgrade(&main_win);
            glib::timeout_add_local_once(Duration::from_millis(2500), move || {
                if let Some(win) = weak_sync.upgrade() {
                    win.start_library_sync(false);
                }
            });
        }

        main_win
    }

    pub fn present(&self) {
        self.window.present();
    }

    fn flush_pending_saves(&self) {
        if let Some(id) = self.resize_save_source.borrow_mut().take() {
            id.remove();
            let _ = self.config.borrow().save();
        }
        if let Some(id) = self.lib_save_source.borrow_mut().take() {
            id.remove();
            let _ = self.library.borrow().save();
        }
        if let Some(id) = self.dr_save_source.borrow_mut().take() {
            id.remove();
            self.audio.dynamic_range_manager().save();
        }
        if let Some(id) = self.search_debounce.borrow_mut().take() {
            id.remove();
        }
    }

    fn schedule_config_save(self: &Rc<Self>) {
        if let Some(prev) = self.resize_save_source.borrow_mut().take() {
            prev.remove();
        }
        let win = Rc::clone(self);
        let id = glib::timeout_add_local_once(Duration::from_millis(400), move || {
            *win.resize_save_source.borrow_mut() = None;
            win.config.borrow().save_async();
        });
        *self.resize_save_source.borrow_mut() = Some(id);
    }

    fn schedule_library_save(self: &Rc<Self>) {
        if let Some(prev) = self.lib_save_source.borrow_mut().take() {
            prev.remove();
        }
        let win = Rc::clone(self);
        let id = glib::timeout_add_local_once(Duration::from_millis(450), move || {
            *win.lib_save_source.borrow_mut() = None;
            win.library.borrow().save_async();
        });
        *self.lib_save_source.borrow_mut() = Some(id);
    }

    fn schedule_dr_db_save(self: &Rc<Self>) {
        if let Some(prev) = self.dr_save_source.borrow_mut().take() {
            prev.remove();
        }
        let win = Rc::clone(self);
        let id = glib::timeout_add_local_once(Duration::from_millis(500), move || {
            *win.dr_save_source.borrow_mut() = None;
            win.audio.dynamic_range_manager().save_async();
        });
        *self.dr_save_source.borrow_mut() = Some(id);
    }

    /// Starts a bounded background worker pool for Dynamic Range calculations so batch operations
    /// process quickly without spawning unbounded decoder threads or idle GTK polling timers.
    fn start_dr_worker(self: &Rc<Self>) {
        let (res_tx, res_rx) =
            crossbeam_channel::unbounded::<(String, Option<DynamicRangeResult>)>();
        let notify_pending = Arc::new(AtomicBool::new(false));
        let notify_for_ui = Arc::clone(&notify_pending);
        let weak_win = Rc::downgrade(self);
        let win_id = self.win_id;

        DR_RESULT_HANDLERS.with(|map| {
            map.borrow_mut().insert(
                win_id,
                std::boxed::Box::new(move || {
                    notify_for_ui.store(false, Ordering::Release);
                    if let Some(win) = weak_win.upgrade() {
                        while let Ok((tid, res_opt)) = res_rx.try_recv() {
                            if let Some(res) = res_opt {
                                win.apply_computed_dr_result(&tid, res);
                            } else {
                                win.handle_failed_dr_result(&tid);
                            }
                        }
                    }
                }),
            );
        });

        let worker_count = std::thread::available_parallelism()
            .map(|n| (n.get() / 3).clamp(2, 4))
            .unwrap_or(2);

        for worker_idx in 0..worker_count {
            let state = Arc::clone(&self.dr_worker_state);
            let dr_mgr = crate::audio::dynamic_range::DynamicRangeManager::shared();
            let main_ctx = glib::MainContext::ref_thread_default();
            let res_tx = res_tx.clone();
            let notify_pending = Arc::clone(&notify_pending);

            std::thread::Builder::new()
                .name(format!("dr-meter-{}", worker_idx))
                .spawn(move || loop {
                    let (job, is_high_priority) = {
                        let (lock, cvar) = &*state;
                        let mut q = match lock.lock() {
                            Ok(g) => g,
                            Err(_) => return,
                        };
                        while !q.closed && q.high_priority.is_empty() && q.batch.is_empty() {
                            q = match cvar.wait(q) {
                                Ok(g) => g,
                                Err(_) => return,
                            };
                        }
                        if q.closed {
                            return;
                        }
                        if let Some(hi) = q.high_priority.pop_front() {
                            (hi, true)
                        } else if let Some(b) = q.batch.pop_front() {
                            q.queued_batch_ids.remove(&b.track.id);
                            (b, false)
                        } else {
                            continue;
                        }
                    };

                    if job.cancel_token.load(Ordering::Relaxed) {
                        continue;
                    }

                    if !job.force {
                        if let Some(cached) = dr_mgr.get(&job.track.id, &job.track.path) {
                            let _ = res_tx.send((job.track.id, Some(cached)));
                            if !notify_pending.swap(true, Ordering::AcqRel) {
                                main_ctx.invoke(move || {
                                    DR_RESULT_HANDLERS.with(|map| {
                                        if let Some(h) = map.borrow().get(&win_id) {
                                            h();
                                        }
                                    });
                                });
                            }
                            continue;
                        }
                    }

                    let _analysis_guard = if is_high_priority {
                        crate::audio::background_analysis_lock().lock().ok()
                    } else {
                        None
                    };
                    if job.cancel_token.load(Ordering::Relaxed) {
                        continue;
                    }

                    let computed = crate::audio::dynamic_range::compute_dynamic_range(
                        &job.track.path,
                        Arc::clone(&job.cancel_token),
                    );
                    if job.cancel_token.load(Ordering::Relaxed) {
                        continue;
                    }
                    let _ = res_tx.send((job.track.id, computed));
                    if !notify_pending.swap(true, Ordering::AcqRel) {
                        main_ctx.invoke(move || {
                            DR_RESULT_HANDLERS.with(|map| {
                                if let Some(h) = map.borrow().get(&win_id) {
                                    h();
                                }
                            });
                        });
                    }
                })
                .ok();
        }
    }

    fn navigate_to(self: &Rc<Self>, target: NavigationTarget) {
        self.sidebar.set_active_target(&target);
        match target {
            NavigationTarget::Artists => {
                self.ensure_view_fresh("artists");
                self.stack.set_visible_child_name("artists");
            }
            NavigationTarget::Albums => {
                self.ensure_view_fresh("albums");
                self.stack.set_visible_child_name("albums");
            }
            NavigationTarget::Songs => {
                self.ensure_view_fresh("songs");
                self.stack.set_visible_child_name("songs");
            }
            NavigationTarget::Visualizer => {
                self.stack.set_visible_child_name("visualizer");
            }
            NavigationTarget::Health => {
                self.health_dirty.set(true);
                self.ensure_view_fresh("health");
                self.stack.set_visible_child_name("health");
            }
            NavigationTarget::Favorites => {
                self.show_favorites_playlist();
            }
            NavigationTarget::RecentlyPlayed => {
                self.show_recently_played_playlist();
            }
            NavigationTarget::Playlist(id) => {
                self.show_custom_playlist(&id);
            }
        }
    }

    fn ensure_view_fresh(self: &Rc<Self>, view_name: &str) {
        match view_name {
            "artists" if self.artists_dirty.get() => {
                self.artists_dirty.set(false);
                let lib = self.library.borrow();
                let win_art = Rc::clone(self);
                let win_next = Rc::clone(self);
                let win_q = Rc::clone(self);
                let win_fav = Rc::clone(self);
                let win_ref = Rc::clone(self);
                let win_new = Rc::clone(self);
                let win_edit = Rc::clone(self);
                self.artists_view.update(
                    &lib,
                    Rc::clone(&self.playlists),
                    move |t, q| win_art.play_track_with_context(t, q),
                    move |t| win_next.play_next_insert(t),
                    move |t| win_q.add_to_queue_end(t),
                    move |tid| win_fav.toggle_favorite_by_id(&tid),
                    move || {
                        win_ref.toast.show("Added track to playlist");
                        win_ref.refresh_playlists();
                    },
                    move |tid| win_new.prompt_new_playlist_with_track(Some(tid)),
                    move |t| win_edit.open_metadata_dialog(t),
                );
            }
            "albums" if self.albums_dirty.get() => {
                self.albums_dirty.set(false);
                let lib = self.library.borrow();
                let win_alb = Rc::clone(self);
                let win_alb_next = Rc::clone(self);
                let win_alb_q = Rc::clone(self);
                let win_alb_fav = Rc::clone(self);
                let win_alb_ref = Rc::clone(self);
                let win_alb_new = Rc::clone(self);
                let win_alb_edit = Rc::clone(self);
                self.albums_view.update(
                    &lib,
                    Rc::clone(&self.playlists),
                    &self.window,
                    move |t, q| win_alb.play_track_with_context(t, q),
                    move |t| win_alb_next.play_next_insert(t),
                    move |t| win_alb_q.add_to_queue_end(t),
                    move |tid| win_alb_fav.toggle_favorite_by_id(&tid),
                    move || {
                        win_alb_ref.toast.show("Added track to playlist");
                        win_alb_ref.refresh_playlists();
                    },
                    move |tid| win_alb_new.prompt_new_playlist_with_track(Some(tid)),
                    move |t| win_alb_edit.open_metadata_dialog(t),
                );
            }
            "songs" if self.songs_dirty.get() => {
                self.songs_dirty.set(false);
                let lib = self.library.borrow();
                let win_sng = Rc::clone(self);
                let win_next2 = Rc::clone(self);
                let win_q2 = Rc::clone(self);
                let win_fav2 = Rc::clone(self);
                let win_ref2 = Rc::clone(self);
                let win_new2 = Rc::clone(self);
                let win_edit2 = Rc::clone(self);
                self.songs_view.update(
                    &lib.tracks,
                    &self.playlists.borrow().favorites,
                    Rc::clone(&self.playlists),
                    move |t, q| win_sng.play_track_with_context(t, q),
                    move |t| win_next2.play_next_insert(t),
                    move |t| win_q2.add_to_queue_end(t),
                    move |tid| win_fav2.toggle_favorite_by_id(&tid),
                    move || {
                        win_ref2.toast.show("Added track to playlist");
                        win_ref2.refresh_playlists();
                    },
                    move |tid| win_new2.prompt_new_playlist_with_track(Some(tid)),
                    move |t| win_edit2.open_metadata_dialog(t),
                );
            }
            "health" if self.health_dirty.get() => {
                self.health_dirty.set(false);
                if self.library.borrow_mut().sync_dr_scores() {
                    self.schedule_library_save();
                }
                let tracks_clone = self.library.borrow().tracks.clone();
                let gen = self.health_gen.get().wrapping_add(1);
                self.health_gen.set(gen);
                let win_health = Rc::clone(self);
                crate::ui::artwork::spawn_blocking_ui(
                    move || LibraryHealthManager::analyze(&tracks_clone),
                    move |issues| {
                        if win_health.health_gen.get() == gen {
                            win_health.health_view.set_issues(issues);
                        }
                    },
                );
            }
            _ => {}
        }
    }

    fn make_nav_handler(self: &Rc<Self>) -> impl Fn(NavigationTarget) + 'static + Clone {
        let win = Rc::clone(self);
        move |target: NavigationTarget| {
            win.navigate_to(target);
        }
    }

    fn setup_shortcuts(self: &Rc<Self>) {
        let key_controller = EventControllerKey::new();
        let win = Rc::clone(self);

        key_controller.connect_key_pressed(move |_ctrl, key, _code, state| {
            let ctrl = state.contains(gtk::gdk::ModifierType::CONTROL_MASK);
            let alt = state.contains(gtk::gdk::ModifierType::ALT_MASK);
            let shift = state.contains(gtk::gdk::ModifierType::SHIFT_MASK);

            match key {
                Key::space => {
                    win.toggle_play_pause();
                    gtk::glib::Propagation::Stop
                }
                Key::Escape => {
                    gtk::prelude::GtkWindowExt::set_focus(&win.window, None::<&gtk::Widget>);
                    gtk::glib::Propagation::Stop
                }
                Key::_1 if alt || ctrl => {
                    win.navigate_to(NavigationTarget::Artists);
                    gtk::glib::Propagation::Stop
                }
                Key::_2 if alt || ctrl => {
                    win.navigate_to(NavigationTarget::Albums);
                    gtk::glib::Propagation::Stop
                }
                Key::_3 if alt || ctrl => {
                    win.navigate_to(NavigationTarget::Songs);
                    gtk::glib::Propagation::Stop
                }
                Key::_4 if alt || ctrl => {
                    win.navigate_to(NavigationTarget::Visualizer);
                    gtk::glib::Propagation::Stop
                }
                Key::_5 if alt || ctrl => {
                    win.navigate_to(NavigationTarget::Favorites);
                    gtk::glib::Propagation::Stop
                }
                Key::_6 if alt || ctrl => {
                    win.navigate_to(NavigationTarget::RecentlyPlayed);
                    gtk::glib::Propagation::Stop
                }
                Key::f if ctrl => {
                    win.header.focus_search();
                    gtk::glib::Propagation::Stop
                }
                Key::f if !ctrl && !alt => {
                    win.toggle_favorite_current();
                    gtk::glib::Propagation::Stop
                }
                Key::s if shift && alt => {
                    win.toggle_continuous_library_shuffle();
                    gtk::glib::Propagation::Stop
                }
                Key::comma if ctrl => {
                    win.open_settings_dialog();
                    gtk::glib::Propagation::Stop
                }
                Key::m if !ctrl && !alt => {
                    win.audio.toggle_pause();
                    gtk::glib::Propagation::Stop
                }
                Key::Left if shift => {
                    win.audio.seek_relative(-5);
                    gtk::glib::Propagation::Stop
                }
                Key::Right if shift => {
                    win.audio.seek_relative(5);
                    gtk::glib::Propagation::Stop
                }
                _ => gtk::glib::Propagation::Proceed,
            }
        });

        self.window.add_controller(key_controller);
    }

    fn setup_background_events(self: &Rc<Self>) {
        let win = Rc::clone(self);
        let last_state: Rc<Cell<Option<PlaybackState>>> = Rc::new(Cell::new(None));

        glib::timeout_add_local(Duration::from_millis(150), move || {
            // Poll audio engine events
            while let Some(event) = win.audio.try_recv_event() {
                match event {
                    PlayerEvent::TrackFinished => {
                        win.handle_track_finished();
                    }
                    PlayerEvent::TrackTransitioned(next_track) => {
                        win.handle_track_transitioned(next_track);
                    }
                    PlayerEvent::Error(err) => {
                        win.toast.show(&format!("Error: {}", err));
                    }
                }
            }

            // Sync Header Status only when playback state changes
            let state = win.audio.state();
            if last_state.get() != Some(state) {
                last_state.set(Some(state));
                let is_playing = state == PlaybackState::Playing;
                let status = match state {
                    PlaybackState::Playing => "Playing",
                    PlaybackState::Paused => "Paused",
                    PlaybackState::Stopped => "Stopped",
                };
                win.header.set_status(status, is_playing);
            }

            glib::ControlFlow::Continue
        });
    }

    pub fn play_track_with_context(self: &Rc<Self>, track: Track, queue: Rc<Vec<Track>>) {
        let mut q = (*queue).clone();
        if self.config.borrow().shuffle && q.len() > 1 {
            q.retain(|t| t.id != track.id);
            q.shuffle(&mut rand::thread_rng());
            q.insert(0, track.clone());
            *self.queue.borrow_mut() = q;
            *self.queue_index.borrow_mut() = 0;
        } else if let Some(pos) = q.iter().position(|t| t.id == track.id) {
            *self.queue.borrow_mut() = q;
            *self.queue_index.borrow_mut() = pos;
        } else {
            *self.queue.borrow_mut() = vec![track.clone()];
            *self.queue_index.borrow_mut() = 0;
        }
        self.play_track_immediate(track);
    }

    pub fn play_track_immediate(self: &Rc<Self>, track: Track) {
        *self.current_track.borrow_mut() = Some(track.clone());
        self.playlists.borrow_mut().add_recently_played(&track.id);

        self.audio.play_track(track.clone());
        let is_fav = self.playlists.borrow().is_favorite(&track.id);
        self.player_bar.update_track(Some(&track), is_fav);
        self.now_playing_view.update_track(Some(&track));
        self.songs_view.set_playing_id(Some(track.id.clone()));

        // Preload next track for gapless playback
        self.update_gapless_next_track();

        // Check or measure Dynamic Range
        self.measure_track_dynamic_range(&track.id, false);
    }

    pub fn toggle_play_pause(self: &Rc<Self>) {
        if self.current_track.borrow().is_none() {
            if let Some(first) = self.library.borrow().tracks.first() {
                self.play_track_immediate(first.clone());
                return;
            }
        }
        self.audio.toggle_pause();
    }

    pub fn play_next_insert(self: &Rc<Self>, track: Track) {
        let cur_track = self.current_track.borrow().clone();
        let mut q = self.queue.borrow_mut();
        let cur_idx = *self.queue_index.borrow();
        if !q.is_empty() && cur_idx < q.len() {
            q.insert(cur_idx + 1, track.clone());
        } else if let Some(cur) = cur_track {
            if let Some(pos) = q.iter().position(|t| t.id == cur.id) {
                q.insert(pos + 1, track.clone());
            } else {
                q.push(track.clone());
            }
        } else {
            q.push(track.clone());
        }
        drop(q);
        self.toast
            .show(&format!("\"{}\" will play next", track.display_title()));
        self.update_gapless_next_track();
    }

    pub fn add_to_queue_end(self: &Rc<Self>, track: Track) {
        self.queue.borrow_mut().push(track.clone());
        self.toast
            .show(&format!("Added \"{}\" to queue", track.display_title()));
        self.update_gapless_next_track();
    }

    pub fn remove_track_from_playlist(self: &Rc<Self>, playlist_id: String, track_id: String) {
        let mut pl_mgr = self.playlists.borrow_mut();
        if let Some(pl) = pl_mgr.playlists.iter_mut().find(|p| p.id == playlist_id) {
            if let Some(pos) = pl.track_ids.iter().position(|id| id == &track_id) {
                pl.track_ids.remove(pos);
            }
        }
        pl_mgr.save_async();
        drop(pl_mgr);
        self.toast.show("Removed track from playlist");
        self.sidebar
            .update_playlists(&self.playlists.borrow(), self.make_nav_handler());
        self.show_custom_playlist(&playlist_id);
    }

    pub fn refresh_playlists(self: &Rc<Self>) {
        self.sidebar
            .update_playlists(&self.playlists.borrow(), self.make_nav_handler());
        if let Some(cur_id) = self.playlists_view.current_playlist_id() {
            self.show_custom_playlist(&cur_id);
        }
    }

    pub fn play_next(self: &Rc<Self>) {
        let mut idx = *self.queue_index.borrow();
        let q = self.queue.borrow();
        if !q.is_empty() {
            idx = (idx + 1) % q.len();
            *self.queue_index.borrow_mut() = idx;
            let next_t = q[idx].clone();
            drop(q);
            self.play_track_immediate(next_t);
        } else if let Some(ref cur) = *self.current_track.borrow() {
            let lib = self.library.borrow();
            if let Some(pos) = lib.tracks.iter().position(|t| t.id == cur.id) {
                let next_pos = (pos + 1) % lib.tracks.len();
                let next_t = lib.tracks[next_pos].clone();
                drop(lib);
                self.play_track_immediate(next_t);
            }
        }
    }

    pub fn play_previous(self: &Rc<Self>) {
        if self.audio.elapsed().as_secs() > 3 {
            self.audio.seek_to(Duration::from_secs(0));
            return;
        }

        let mut idx = *self.queue_index.borrow();
        let q = self.queue.borrow();
        if !q.is_empty() {
            idx = if idx == 0 { q.len() - 1 } else { idx - 1 };
            *self.queue_index.borrow_mut() = idx;
            let prev_t = q[idx].clone();
            drop(q);
            self.play_track_immediate(prev_t);
        } else if let Some(ref cur) = *self.current_track.borrow() {
            let lib = self.library.borrow();
            if let Some(pos) = lib.tracks.iter().position(|t| t.id == cur.id) {
                let prev_pos = if pos == 0 {
                    lib.tracks.len() - 1
                } else {
                    pos - 1
                };
                let prev_t = lib.tracks[prev_pos].clone();
                drop(lib);
                self.play_track_immediate(prev_t);
            }
        }
    }

    pub fn cycle_repeat(&self) {
        let mut cfg = self.config.borrow_mut();
        cfg.repeat_mode = cfg.repeat_mode.next();
        let mode = cfg.repeat_mode;
        cfg.save_async();
        drop(cfg);
        self.player_bar.update_repeat(mode);
        self.update_gapless_next_track();
        self.toast.show(&format!("Repeat: {}", mode.display()));
    }

    pub fn toggle_queue_shuffle(&self) {
        let mut cfg = self.config.borrow_mut();
        cfg.shuffle = !cfg.shuffle;
        let shuf = cfg.shuffle;
        cfg.save_async();
        drop(cfg);
        self.player_bar.update_shuffle(shuf);
        self.toast.show(if shuf {
            "Queue Shuffle: On"
        } else {
            "Queue Shuffle: Off"
        });
    }

    pub fn toggle_continuous_library_shuffle(self: &Rc<Self>) {
        let mut active = self.is_library_shuffle.borrow_mut();
        *active = !*active;
        let now_active = *active;
        self.header.set_shuffle_active(now_active);

        if now_active {
            let mut tracks = self.library.borrow().tracks.clone();
            let mut rng = rand::thread_rng();
            tracks.shuffle(&mut rng);

            if let Some(first) = tracks.first() {
                let first_t = first.clone();
                *self.queue.borrow_mut() = tracks;
                *self.queue_index.borrow_mut() = 0;
                self.toast.show("Continuous Library Shuffle started");
                drop(active);
                self.play_track_immediate(first_t);
            }
        } else {
            self.toast.show("Continuous Library Shuffle stopped");
        }
    }

    pub fn toggle_favorite_current(self: &Rc<Self>) {
        let cur_id = self.current_track.borrow().as_ref().map(|t| t.id.clone());
        if let Some(id) = cur_id {
            self.toggle_favorite_by_id(&id);
        }
    }

    fn update_gapless_next_track(&self) {
        let mode = self.config.borrow().repeat_mode;
        if mode == RepeatMode::Track {
            self.audio
                .set_next_track(self.current_track.borrow().clone());
            return;
        }

        let q = self.queue.borrow();
        let idx = *self.queue_index.borrow();
        if !q.is_empty() {
            if idx + 1 < q.len() {
                self.audio.set_next_track(Some(q[idx + 1].clone()));
            } else if mode == RepeatMode::All {
                self.audio.set_next_track(Some(q[0].clone()));
            } else {
                self.audio.set_next_track(None);
            }
        } else if let Some(ref cur) = *self.current_track.borrow() {
            let lib = self.library.borrow();
            if let Some(pos) = lib.tracks.iter().position(|t| t.id == cur.id) {
                if pos + 1 < lib.tracks.len() {
                    self.audio.set_next_track(Some(lib.tracks[pos + 1].clone()));
                } else if mode == RepeatMode::All && !lib.tracks.is_empty() {
                    self.audio.set_next_track(Some(lib.tracks[0].clone()));
                } else {
                    self.audio.set_next_track(None);
                }
            }
        }
    }

    fn handle_track_finished(self: &Rc<Self>) {
        let mode = self.config.borrow().repeat_mode;
        match mode {
            RepeatMode::Track => {
                let cur = self.current_track.borrow().clone();
                if let Some(t) = cur {
                    self.play_track_immediate(t);
                }
            }
            RepeatMode::Off => {
                let q_len = self.queue.borrow().len();
                let idx = *self.queue_index.borrow();
                if q_len > 0 && idx + 1 >= q_len {
                    self.audio.stop();
                } else {
                    self.play_next();
                }
            }
            RepeatMode::All => {
                self.play_next();
            }
        }
    }

    fn handle_track_transitioned(self: &Rc<Self>, next: Track) {
        {
            let q = self.queue.borrow();
            let cur_idx = *self.queue_index.borrow();
            if cur_idx + 1 < q.len() && q[cur_idx + 1].id == next.id {
                *self.queue_index.borrow_mut() = cur_idx + 1;
            } else if !q.is_empty() && cur_idx + 1 >= q.len() && q[0].id == next.id {
                *self.queue_index.borrow_mut() = 0;
            } else if let Some(pos) = q.iter().position(|t| t.id == next.id) {
                *self.queue_index.borrow_mut() = pos;
            }
        }

        self.audio.on_track_transitioned(&next);
        *self.current_track.borrow_mut() = Some(next.clone());
        self.playlists.borrow_mut().add_recently_played(&next.id);
        let is_fav = self.playlists.borrow().is_favorite(&next.id);
        self.player_bar.update_track(Some(&next), is_fav);
        self.now_playing_view.update_track(Some(&next));
        self.songs_view.set_playing_id(Some(next.id.clone()));
        self.update_gapless_next_track();
        self.measure_track_dynamic_range(&next.id, false);
    }

    pub fn toggle_favorite_by_id(self: &Rc<Self>, track_id: &str) {
        let is_fav = self.playlists.borrow_mut().toggle_favorite(track_id);
        if is_fav {
            self.toast.show("Added to Favorites");
        } else {
            self.toast.show("Removed from Favorites");
        }
        if let Some(ref cur) = *self.current_track.borrow() {
            if cur.id == track_id {
                self.player_bar.set_favorite(is_fav);
            }
        }
        self.sidebar
            .update_playlists(&self.playlists.borrow(), self.make_nav_handler());

        self.songs_view.set_favorite_state(track_id, is_fav);
        self.artists_view.set_favorite_state(track_id, is_fav);
        self.playlists_view.set_favorite_state(track_id, is_fav);

        if self.stack.visible_child_name().as_deref() == Some("playlists")
            && self.playlists_view.is_viewing_favorites()
        {
            let win = Rc::clone(self);
            glib::idle_add_local_once(move || {
                win.show_favorites_playlist();
            });
        }
    }

    pub fn handle_track_updated(self: &Rc<Self>, track: Track) {
        self.handle_tracks_updated_batch(vec![track]);
    }

    pub fn handle_tracks_updated_batch(self: &Rc<Self>, tracks: Vec<Track>) {
        if tracks.is_empty() {
            return;
        }

        {
            let mut lib = self.library.borrow_mut();
            let mut id_map: HashMap<String, usize> = HashMap::with_capacity(lib.tracks.len());
            let mut path_map: HashMap<PathBuf, usize> = HashMap::with_capacity(lib.tracks.len());
            for (idx, t) in lib.tracks.iter().enumerate() {
                id_map.insert(t.id.clone(), idx);
                path_map.insert(t.path.clone(), idx);
            }

            for updated in &tracks {
                if let Some(&idx) = id_map
                    .get(&updated.id)
                    .or_else(|| path_map.get(&updated.path))
                {
                    lib.tracks[idx] = updated.clone();
                }
            }
            lib.sort_tracks();
        }
        self.schedule_library_save();

        {
            let by_id: HashMap<&str, &Track> = tracks.iter().map(|t| (t.id.as_str(), t)).collect();
            let by_path: HashMap<&PathBuf, &Track> = tracks.iter().map(|t| (&t.path, t)).collect();

            let mut queue = self.queue.borrow_mut();
            for item in queue.iter_mut() {
                if let Some(&u) = by_id
                    .get(item.id.as_str())
                    .or_else(|| by_path.get(&item.path))
                {
                    *item = u.clone();
                }
            }

            if let Some(ref mut cur) = *self.current_track.borrow_mut() {
                if let Some(&u) = by_id
                    .get(cur.id.as_str())
                    .or_else(|| by_path.get(&cur.path))
                {
                    *cur = u.clone();
                    let is_fav = self.playlists.borrow().is_favorite(&u.id);
                    self.player_bar.update_track(Some(u), is_fav);
                    self.now_playing_view.update_track(Some(u));
                }
            }
        }

        if tracks.len() == 1 {
            self.toast.show(&format!(
                "Updated metadata for \"{}\"",
                tracks[0].display_title()
            ));
        } else {
            self.toast
                .show(&format!("Updated metadata for {} tracks", tracks.len()));
        }

        if !self.refresh_pending.get() {
            self.refresh_pending.set(true);
            let win = Rc::clone(self);
            glib::idle_add_local_once(move || {
                win.refresh_pending.set(false);
                win.refresh_all();
            });
        }
    }

    pub fn enqueue_batch_dynamic_range(self: &Rc<Self>, tracks: Vec<Track>) {
        if tracks.is_empty() {
            return;
        }
        let count = tracks.len();
        for t in &tracks {
            self.songs_view.set_dr_calculating(&t.id);
        }
        if let Ok(mut q) = self.dr_worker_state.0.lock() {
            for track in tracks {
                if q.queued_batch_ids.insert(track.id.clone()) {
                    q.batch.push_back(DrJob {
                        track,
                        cancel_token: Arc::new(AtomicBool::new(false)),
                        force: false,
                    });
                }
            }
            self.dr_worker_state.1.notify_all();
        }
        if count == 1 {
            self.toast.show("Measuring Dynamic Range…");
        } else {
            self.toast
                .show(&format!("Queued {} tracks for Dynamic Range analysis", count));
        }
    }

    pub fn measure_track_dynamic_range(self: &Rc<Self>, track_id: &str, force: bool) {
        let track = {
            let lib = self.library.borrow();
            if let Some(t) = lib.tracks.iter().find(|t| t.id == track_id) {
                Some(t.clone())
            } else if let Some(ref cur) = *self.current_track.borrow() {
                if cur.id == track_id {
                    Some(cur.clone())
                } else {
                    None
                }
            } else {
                None
            }
        };

        let Some(track) = track else {
            return;
        };

        let is_current = self
            .current_track
            .borrow()
            .as_ref()
            .map(|t| t.id == track.id)
            .unwrap_or(false);

        if !force {
            if let Some(res) = self.audio.dynamic_range_manager().get(&track.id, &track.path) {
                if is_current {
                    self.player_bar.update_dr(Some(&res), false);
                    self.now_playing_view.update_dr(Some(&res), false);
                }
                self.songs_view.update_track_dr(&track.id, res.score);
                self.artists_view.update_track_dr(&track.id, res.score);
                self.health_view.on_track_dr_measured(&track.id, true);

                if track.dynamic_range != Some(res.score) {
                    self.sync_track_dr_in_memory(&track.id, res.score);
                    self.schedule_library_save();
                }
                return;
            }
        }

        if is_current {
            self.player_bar.update_dr(None, true);
            self.now_playing_view.update_dr(None, true);
        }
        self.songs_view.set_dr_calculating(&track.id);

        let cancel_token = Arc::new(AtomicBool::new(false));
        if is_current {
            if let Some(prev) = self
                .current_dr_cancel
                .borrow_mut()
                .replace(Arc::clone(&cancel_token))
            {
                prev.store(true, Ordering::Relaxed);
            }
        }

        if let Ok(mut q) = self.dr_worker_state.0.lock() {
            q.high_priority.push_back(DrJob {
                track,
                cancel_token,
                force,
            });
            self.dr_worker_state.1.notify_one();
        }
    }

    fn sync_track_dr_in_memory(&self, track_id: &str, score: u32) -> (Option<PathBuf>, bool) {
        let mut track_path = None;
        let mut changed = false;

        {
            let mut lib = self.library.borrow_mut();
            if let Some(t) = lib.tracks.iter_mut().find(|t| t.id == track_id) {
                if t.dynamic_range != Some(score) {
                    t.dynamic_range = Some(score);
                    changed = true;
                }
                track_path = Some(t.path.clone());
            }
        }

        {
            let mut queue = self.queue.borrow_mut();
            for item in queue.iter_mut() {
                if item.id == track_id {
                    item.dynamic_range = Some(score);
                }
            }
        }

        if let Some(ref mut cur) = *self.current_track.borrow_mut() {
            if cur.id == track_id {
                cur.dynamic_range = Some(score);
                if track_path.is_none() {
                    track_path = Some(cur.path.clone());
                }
            }
        }

        (track_path, changed)
    }

    fn apply_computed_dr_result(self: &Rc<Self>, track_id: &str, result: DynamicRangeResult) {
        let (track_path, lib_changed) = self.sync_track_dr_in_memory(track_id, result.score);

        let is_current = self
            .current_track
            .borrow()
            .as_ref()
            .map(|t| t.id == track_id)
            .unwrap_or(false);
        if is_current {
            self.player_bar.update_dr(Some(&result), false);
            self.now_playing_view.update_dr(Some(&result), false);
        }

        if let Some(ref path) = track_path {
            self.audio
                .dynamic_range_manager()
                .insert_in_memory(track_id, path, result.clone());
            self.schedule_dr_db_save();
        }

        if lib_changed {
            self.schedule_library_save();
        }

        self.songs_view.update_track_dr(track_id, result.score);
        self.artists_view.update_track_dr(track_id, result.score);
        self.health_view.on_track_dr_measured(track_id, true);
    }

    fn handle_failed_dr_result(self: &Rc<Self>, track_id: &str) {
        let is_current = self
            .current_track
            .borrow()
            .as_ref()
            .map(|t| t.id == track_id)
            .unwrap_or(false);
        if is_current {
            self.player_bar.update_dr(None, false);
            self.now_playing_view.update_dr(None, false);
        }
        self.songs_view.clear_dr_calculating(track_id);
        self.health_view.on_track_dr_measured(track_id, false);
    }

    pub fn update_track_dr_result(self: &Rc<Self>, track_id: &str, result: DynamicRangeResult) {
        self.apply_computed_dr_result(track_id, result);
    }

    pub fn open_metadata_dialog(self: &Rc<Self>, track: Track) {
        let win = Rc::clone(self);
        crate::ui::components::metadata_dialog::MetadataDialog::show(
            &self.window,
            &track,
            move |updated_track| {
                win.handle_track_updated(updated_track);
            },
        );
    }

    pub fn handle_search(self: &Rc<Self>, query: String) {
        if let Some(prev) = self.search_debounce.borrow_mut().take() {
            prev.remove();
        }

        if query.trim().is_empty() {
            self.execute_search(query);
            return;
        }

        let win = Rc::clone(self);
        let id = glib::timeout_add_local_once(Duration::from_millis(80), move || {
            *win.search_debounce.borrow_mut() = None;
            win.execute_search(query);
        });
        *self.search_debounce.borrow_mut() = Some(id);
    }

    fn execute_search(self: &Rc<Self>, query: String) {
        let win_sng = Rc::clone(self);
        let win_next = Rc::clone(self);
        let win_q = Rc::clone(self);
        let win_fav = Rc::clone(self);
        let win_ref = Rc::clone(self);
        let win_new = Rc::clone(self);
        let win_edit = Rc::clone(self);

        let trimmed = query.trim();
        if trimmed.is_empty() {
            self.songs_dirty.set(false);
            self.songs_view.update(
                &self.library.borrow().tracks,
                &self.playlists.borrow().favorites,
                Rc::clone(&self.playlists),
                move |t, q| win_sng.play_track_with_context(t, q),
                move |t| win_next.play_next_insert(t),
                move |t| win_q.add_to_queue_end(t),
                move |tid| win_fav.toggle_favorite_by_id(&tid),
                move || {
                    win_ref.toast.show("Added track to playlist");
                    win_ref.refresh_playlists();
                },
                move |tid| win_new.prompt_new_playlist_with_track(Some(tid)),
                move |t| win_edit.open_metadata_dialog(t),
            );
            return;
        }

        let q_lower = trimmed.to_lowercase();
        let filtered: Vec<Track> = self
            .library
            .borrow()
            .tracks
            .iter()
            .filter(|t| t.matches_lowercase_query(&q_lower))
            .cloned()
            .collect();

        // Keep filtered search results displayed in SongsView until search is cleared or library refreshes
        self.songs_dirty.set(false);

        let win_edit2 = Rc::clone(self);
        self.songs_view.update(
            &filtered,
            &self.playlists.borrow().favorites,
            Rc::clone(&self.playlists),
            move |t, q| win_sng.play_track_with_context(t, q),
            move |t| win_next.play_next_insert(t),
            move |t| win_q.add_to_queue_end(t),
            move |tid| win_fav.toggle_favorite_by_id(&tid),
            move || {
                win_ref.toast.show("Added track to playlist");
                win_ref.refresh_playlists();
            },
            move |tid| win_new.prompt_new_playlist_with_track(Some(tid)),
            move |t| win_edit2.open_metadata_dialog(t),
        );
        self.sidebar.set_active_target(&NavigationTarget::Songs);
        self.stack.set_visible_child_name("songs");
    }

    fn resolve_playlist_tracks(&self, ids: &[String]) -> Vec<Track> {
        let lib = self.library.borrow();
        let lookup: HashMap<&str, &Track> =
            lib.tracks.iter().map(|t| (t.id.as_str(), t)).collect();
        ids.iter()
            .filter_map(|id| lookup.get(id.as_str()).map(|&t| t.clone()))
            .collect()
    }

    pub fn show_favorites_playlist(self: &Rc<Self>) {
        self.sidebar.set_active_target(&NavigationTarget::Favorites);
        let fav_ids = self.playlists.borrow().favorites.clone();
        let fav_tracks = self.resolve_playlist_tracks(&fav_ids);

        let win_pl = Rc::clone(self);
        let win_next = Rc::clone(self);
        let win_q = Rc::clone(self);
        let win_fav = Rc::clone(self);
        let win_ref = Rc::clone(self);
        let win_rem = Rc::clone(self);
        let win_new = Rc::clone(self);
        let win_edit = Rc::clone(self);

        self.playlists_view.update(
            "Favorites",
            None,
            &fav_tracks,
            false,
            Rc::clone(&self.playlists),
            move |t, q| win_pl.play_track_with_context(t, q),
            move |t| win_next.play_next_insert(t),
            move |t| win_q.add_to_queue_end(t),
            move |tid| win_fav.toggle_favorite_by_id(&tid),
            move || {
                win_ref.toast.show("Added track to playlist");
                win_ref.refresh_playlists();
            },
            move |pid, tid| win_rem.remove_track_from_playlist(pid, tid),
            move |tid| win_new.prompt_new_playlist_with_track(Some(tid)),
            move |t| win_edit.open_metadata_dialog(t),
        );
        self.stack.set_visible_child_name("playlists");
    }

    pub fn show_recently_played_playlist(self: &Rc<Self>) {
        self.sidebar
            .set_active_target(&NavigationTarget::RecentlyPlayed);
        let rec_ids = self.playlists.borrow().recently_played.clone();
        let rec_tracks = self.resolve_playlist_tracks(&rec_ids);

        let win_pl = Rc::clone(self);
        let win_next = Rc::clone(self);
        let win_q = Rc::clone(self);
        let win_fav = Rc::clone(self);
        let win_ref = Rc::clone(self);
        let win_rem = Rc::clone(self);
        let win_new = Rc::clone(self);
        let win_edit = Rc::clone(self);

        self.playlists_view.update(
            "Recently Played",
            None,
            &rec_tracks,
            false,
            Rc::clone(&self.playlists),
            move |t, q| win_pl.play_track_with_context(t, q),
            move |t| win_next.play_next_insert(t),
            move |t| win_q.add_to_queue_end(t),
            move |tid| win_fav.toggle_favorite_by_id(&tid),
            move || {
                win_ref.toast.show("Added track to playlist");
                win_ref.refresh_playlists();
            },
            move |pid, tid| win_rem.remove_track_from_playlist(pid, tid),
            move |tid| win_new.prompt_new_playlist_with_track(Some(tid)),
            move |t| win_edit.open_metadata_dialog(t),
        );
        self.stack.set_visible_child_name("playlists");
    }

    pub fn show_custom_playlist(self: &Rc<Self>, playlist_id: &str) {
        let pl_opt = self.playlists.borrow().get_playlist(playlist_id).cloned();
        if let Some(pl) = pl_opt {
            self.sidebar
                .set_active_target(&NavigationTarget::Playlist(playlist_id.to_string()));
            let pl_name = pl.name;
            let pl_id = pl.id;
            let tracks = self.resolve_playlist_tracks(&pl.track_ids);

            let win_pl = Rc::clone(self);
            let win_next = Rc::clone(self);
            let win_q = Rc::clone(self);
            let win_fav = Rc::clone(self);
            let win_ref = Rc::clone(self);
            let win_rem = Rc::clone(self);
            let win_new = Rc::clone(self);
            let win_edit = Rc::clone(self);

            self.playlists_view.update(
                &pl_name,
                Some(&pl_id),
                &tracks,
                true,
                Rc::clone(&self.playlists),
                move |t, q| win_pl.play_track_with_context(t, q),
                move |t| win_next.play_next_insert(t),
                move |t| win_q.add_to_queue_end(t),
                move |tid| win_fav.toggle_favorite_by_id(&tid),
                move || {
                    win_ref.toast.show("Added track to playlist");
                    win_ref.refresh_playlists();
                },
                move |pid, tid| win_rem.remove_track_from_playlist(pid, tid),
                move |tid| win_new.prompt_new_playlist_with_track(Some(tid)),
                move |t| win_edit.open_metadata_dialog(t),
            );
            self.stack.set_visible_child_name("playlists");
        }
    }

    pub fn prompt_new_playlist(self: &Rc<Self>) {
        self.prompt_new_playlist_with_track(None);
    }

    pub fn prompt_new_playlist_with_track(self: &Rc<Self>, track_id_to_add: Option<String>) {
        let count = self.playlists.borrow().playlists.len() + 1;
        let default_name = format!("Playlist {}", count);

        let dialog = gtk::Window::new();
        dialog.set_title(Some("New Playlist"));
        dialog.set_transient_for(Some(&self.window));
        dialog.set_modal(true);
        dialog.set_default_size(380, 160);
        dialog.add_css_class("prompt-dialog");

        let vbox = Box::new(Orientation::Vertical, 16);

        let title_lbl = Label::new(Some("New Playlist"));
        title_lbl.add_css_class("settings-title");
        title_lbl.set_halign(gtk::Align::Start);
        vbox.append(&title_lbl);

        let entry = gtk::Entry::new();
        entry.add_css_class("form-control");
        entry.set_text(&default_name);
        entry.select_region(0, -1);
        vbox.append(&entry);

        let btn_box = Box::new(Orientation::Horizontal, 8);
        let spacer = Box::new(Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        btn_box.append(&spacer);

        let cancel_btn = Button::with_label("Cancel");
        cancel_btn.add_css_class("capsule");
        let d_cancel = dialog.clone();
        cancel_btn.connect_clicked(move |_| {
            d_cancel.close();
        });
        btn_box.append(&cancel_btn);

        let create_btn = Button::with_label("Create");
        create_btn.add_css_class("capsule");
        create_btn.add_css_class("accent");

        let win_create = Rc::clone(self);
        let d_create = dialog.clone();
        let entry_create = entry.clone();
        let tid_create = track_id_to_add.clone();
        let def_name = default_name.clone();
        let on_create = move || {
            let raw = entry_create.text();
            let name = if raw.trim().is_empty() {
                def_name.clone()
            } else {
                raw.trim().to_string()
            };

            let id = win_create.playlists.borrow_mut().create_playlist(&name);
            if let Some(ref tid) = tid_create {
                win_create.playlists.borrow_mut().add_track(&id, tid);
            }
            win_create
                .toast
                .show(&format!("Created playlist \"{}\"", name));
            win_create.sidebar.update_playlists(
                &win_create.playlists.borrow(),
                win_create.make_nav_handler(),
            );
            win_create.show_custom_playlist(&id);
            d_create.close();
        };

        let oc1 = on_create.clone();
        create_btn.connect_clicked(move |_| {
            oc1();
        });
        btn_box.append(&create_btn);

        vbox.append(&btn_box);

        let oc2 = on_create.clone();
        entry.connect_activate(move |_| {
            oc2();
        });

        dialog.set_child(Some(&vbox));
        dialog.present();
    }

    pub fn prompt_rename_playlist(self: &Rc<Self>, id: String, current_name: String) {
        let dialog = gtk::Window::new();
        dialog.set_title(Some("Rename Playlist"));
        dialog.set_transient_for(Some(&self.window));
        dialog.set_modal(true);
        dialog.set_default_size(380, 160);
        dialog.add_css_class("prompt-dialog");

        let vbox = Box::new(Orientation::Vertical, 16);

        let title_lbl = Label::new(Some("Rename Playlist"));
        title_lbl.add_css_class("settings-title");
        title_lbl.set_halign(gtk::Align::Start);
        vbox.append(&title_lbl);

        let entry = gtk::Entry::new();
        entry.add_css_class("form-control");
        entry.set_text(&current_name);
        entry.select_region(0, -1);
        vbox.append(&entry);

        let btn_box = Box::new(Orientation::Horizontal, 8);
        let spacer = Box::new(Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        btn_box.append(&spacer);

        let cancel_btn = Button::with_label("Cancel");
        cancel_btn.add_css_class("capsule");
        let d_cancel = dialog.clone();
        cancel_btn.connect_clicked(move |_| {
            d_cancel.close();
        });
        btn_box.append(&cancel_btn);

        let save_btn = Button::with_label("Save");
        save_btn.add_css_class("capsule");
        save_btn.add_css_class("accent");

        let win_save = Rc::clone(self);
        let d_save = dialog.clone();
        let entry_save = entry.clone();
        let pl_id = id.clone();
        let cur_name = current_name.clone();
        let on_save = move || {
            let raw = entry_save.text();
            let name = if raw.trim().is_empty() {
                cur_name.clone()
            } else {
                raw.trim().to_string()
            };

            win_save.playlists.borrow_mut().rename_playlist(&pl_id, &name);
            win_save.toast.show(&format!("Renamed to \"{}\"", name));
            win_save
                .sidebar
                .update_playlists(&win_save.playlists.borrow(), win_save.make_nav_handler());
            win_save.show_custom_playlist(&pl_id);
            d_save.close();
        };

        let os1 = on_save.clone();
        save_btn.connect_clicked(move |_| {
            os1();
        });
        btn_box.append(&save_btn);

        vbox.append(&btn_box);

        let os2 = on_save.clone();
        entry.connect_activate(move |_| {
            os2();
        });

        dialog.set_child(Some(&vbox));
        dialog.present();
    }

    pub fn open_settings_dialog(self: &Rc<Self>) {
        let win = Rc::clone(self);
        SettingsDialog::show(
            &self.window,
            Rc::clone(&self.config),
            {
                let w = Rc::clone(&win);
                move || {
                    w.audio
                        .visualizer()
                        .set_fps(w.config.borrow().visualizer_fps);
                    w.toast.show("Settings saved");
                }
            },
            {
                let w = Rc::clone(&win);
                move || {
                    w.start_library_sync(true);
                }
            },
        );
    }

    pub fn recheck_library_health(self: &Rc<Self>) {
        self.health_dirty.set(true);
        self.ensure_view_fresh("health");
        self.start_library_sync(true);
    }

    pub fn start_library_sync(self: &Rc<Self>, force_full: bool) {
        if self.is_syncing.get() {
            if force_full {
                self.toast.show("Library scan already in progress…");
            }
            return;
        }

        let folders = self.config.borrow().library_folders.clone();
        if folders.is_empty() {
            return;
        }

        self.is_syncing.set(true);
        if force_full || self.library.borrow().tracks.is_empty() {
            self.toast.show("Scanning music library…");
        }

        let existing = self.library.borrow().tracks.clone();
        let win = Rc::clone(self);

        crate::ui::artwork::spawn_blocking_ui(
            move || {
                let (s_tx, s_rx) = crossbeam_channel::unbounded();
                Scanner::sync_directories_with_sender(&folders, existing, force_full, s_tx);

                let mut delta = SyncDelta {
                    upserted: Vec::new(),
                    removed_paths: Vec::new(),
                    backfilled_stats: Vec::new(),
                    replaced_all: None,
                };

                while let Ok(update) = s_rx.try_recv() {
                    match update {
                        ScanUpdate::UpsertBatch { tracks } => {
                            delta.upserted.extend(tracks);
                        }
                        ScanUpdate::RemoveTracks { removed_paths } => {
                            delta.removed_paths.extend(removed_paths);
                        }
                        ScanUpdate::BackfillStat { stats } => {
                            delta.backfilled_stats.extend(stats);
                        }
                        ScanUpdate::Completed { tracks } => {
                            delta.replaced_all = Some(tracks);
                        }
                        _ => {}
                    }
                }

                delta
            },
            move |delta| {
                win.is_syncing.set(false);
                let mut content_changed = false;
                let mut stats_changed = false;

                {
                    let mut lib = win.library.borrow_mut();
                    if let Some(tracks) = delta.replaced_all {
                        if lib.tracks != tracks {
                            lib.tracks = tracks;
                            lib.sort_tracks();
                            content_changed = true;
                        }
                    } else {
                        if lib.remove_tracks_by_path(&delta.removed_paths) > 0 {
                            content_changed = true;
                        }
                        let (added, updated) = lib.upsert_tracks(delta.upserted);
                        if added > 0 || updated > 0 {
                            content_changed = true;
                        }
                        if lib.backfill_stats(&delta.backfilled_stats) {
                            stats_changed = true;
                        }
                    }
                    if lib.sync_dr_scores() {
                        content_changed = true;
                    }
                }

                let count = win.library.borrow().tracks.len();
                if content_changed {
                    win.schedule_library_save();
                    win.refresh_all();
                    win.toast
                        .show(&format!("Library scan complete: {} tracks", count));
                } else {
                    if stats_changed {
                        win.schedule_library_save();
                    }
                    if force_full {
                        win.refresh_all();
                        win.toast
                            .show(&format!("Library up to date: {} tracks", count));
                    }
                }
            },
        );
    }

    pub fn refresh_all(self: &Rc<Self>) {
        let (art_count, alb_count, sng_count) = {
            let lib = self.library.borrow();
            (lib.artists().len(), lib.all_albums().len(), lib.tracks.len())
        };

        self.sidebar.update_counts(art_count, alb_count, sng_count);
        self.sidebar
            .update_playlists(&self.playlists.borrow(), self.make_nav_handler());

        if let Some(ref cur) = *self.current_track.borrow() {
            let is_fav = self.playlists.borrow().is_favorite(&cur.id);
            self.player_bar.set_favorite(is_fav);
        }

        // Mark all library & diagnostic views dirty and rebuild only the currently active view immediately;
        // hidden views refresh lazily on demand when navigated to.
        self.artists_dirty.set(true);
        self.albums_dirty.set(true);
        self.songs_dirty.set(true);
        self.health_dirty.set(true);

        let visible = self
            .stack
            .visible_child_name()
            .map(|s| s.to_string())
            .unwrap_or_else(|| "artists".to_string());

        match visible.as_str() {
            "artists" | "albums" | "songs" | "health" => {
                self.ensure_view_fresh(&visible);
            }
            "playlists" => {
                if self.playlists_view.is_viewing_favorites() {
                    self.show_favorites_playlist();
                } else if let Some(cid) = self.playlists_view.current_playlist_id() {
                    self.show_custom_playlist(&cid);
                } else {
                    self.show_recently_played_playlist();
                }
            }
            _ => {}
        }
    }
}
