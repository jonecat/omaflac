use crate::library::track::Track;
use crossbeam_channel::Sender;
use gtk::prelude::*;
use lofty::file::TaggedFileExt;
use lofty::probe::Probe;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

type UiCallbackMap = HashMap<u64, Box<dyn FnOnce()>>;

thread_local! {
    static UI_CALLBACKS: RefCell<UiCallbackMap> = RefCell::new(HashMap::new());
    static TEXTURE_CACHE: RefCell<HashMap<(PathBuf, i32, i32), gdk4::Texture>> = RefCell::new(HashMap::new());
}

static NEXT_UI_CB_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_ART_REQ_ID: AtomicU64 = AtomicU64::new(1);

static CACHE_DIR_LOCK: OnceLock<PathBuf> = OnceLock::new();
static DIR_COVER_CACHE: OnceLock<RwLock<HashMap<PathBuf, Option<PathBuf>>>> = OnceLock::new();
static CACHED_JPG_IDS: OnceLock<RwLock<HashSet<String>>> = OnceLock::new();
static NO_ARTWORK_PATHS: OnceLock<RwLock<HashSet<PathBuf>>> = OnceLock::new();
static ACTIVE_ART_REQS: OnceLock<Mutex<HashMap<usize, u64>>> = OnceLock::new();
static ARTWORK_POOL: OnceLock<Sender<ArtworkJob>> = OnceLock::new();

enum MemoryPathLookup {
    Hit(PathBuf),
    KnownMissing,
    Unknown,
}

struct UiDispatchGuard {
    main_ctx: gtk::glib::MainContext,
    cb_id: u64,
}

impl Drop for UiDispatchGuard {
    fn drop(&mut self) {
        let cb_id = self.cb_id;
        self.main_ctx.invoke(move || {
            let cb = UI_CALLBACKS.with(|map| map.borrow_mut().remove(&cb_id));
            if let Some(f) = cb {
                f();
            }
        });
    }
}

/// Runs blocking work on a background thread and invokes a non-`Send` UI closure on the GTK main thread
/// upon completion with zero polling timers.
pub fn spawn_blocking_ui<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    on_done: impl FnOnce(T) + 'static,
) {
    let result_slot: Arc<Mutex<Option<T>>> = Arc::new(Mutex::new(None));
    let cb_id = NEXT_UI_CB_ID.fetch_add(1, Ordering::Relaxed);
    let slot_for_ui = Arc::clone(&result_slot);

    UI_CALLBACKS.with(|map| {
        map.borrow_mut().insert(
            cb_id,
            Box::new(move || {
                if let Ok(mut guard) = slot_for_ui.lock() {
                    if let Some(val) = guard.take() {
                        on_done(val);
                    }
                }
            }),
        );
    });

    let main_ctx = gtk::glib::MainContext::ref_thread_default();
    let spawn_res = std::thread::Builder::new()
        .name("omaflac-bg-task".into())
        .spawn(move || {
            let _dispatch = UiDispatchGuard { main_ctx, cb_id };
            let val = work();
            if let Ok(mut guard) = result_slot.lock() {
                *guard = Some(val);
            }
        });

    if spawn_res.is_err() {
        UI_CALLBACKS.with(|map| {
            map.borrow_mut().remove(&cb_id);
        });
    }
}

struct DecodedPixels {
    path: PathBuf,
    bytes: gtk::glib::Bytes,
    has_alpha: bool,
    bits_per_sample: i32,
    width: i32,
    height: i32,
    rowstride: i32,
}

impl DecodedPixels {
    fn from_pixbuf(path: PathBuf, pb: gdk_pixbuf::Pixbuf) -> Self {
        Self {
            path,
            bytes: pb.read_pixel_bytes(),
            has_alpha: pb.has_alpha(),
            bits_per_sample: pb.bits_per_sample(),
            width: pb.width(),
            height: pb.height(),
            rowstride: pb.rowstride(),
        }
    }

    fn into_texture(self) -> (PathBuf, gdk4::Texture) {
        let pb = gdk_pixbuf::Pixbuf::from_bytes(
            &self.bytes,
            gdk_pixbuf::Colorspace::Rgb,
            self.has_alpha,
            self.bits_per_sample,
            self.width,
            self.height,
            self.rowstride,
        );
        (self.path, gdk4::Texture::for_pixbuf(&pb))
    }
}

struct ArtworkJob {
    widget_key: usize,
    req_id: u64,
    track: Track,
    fast_path: Option<PathBuf>,
    width: i32,
    height: i32,
    probe_embedded: bool,
    cb_id: u64,
    result_slot: Arc<Mutex<Option<Option<DecodedPixels>>>>,
    main_ctx: gtk::glib::MainContext,
}

fn dir_cover_cache() -> &'static RwLock<HashMap<PathBuf, Option<PathBuf>>> {
    DIR_COVER_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn cached_jpg_ids() -> &'static RwLock<HashSet<String>> {
    CACHED_JPG_IDS.get_or_init(|| {
        let mut ids = HashSet::new();
        let dir = ArtworkManager::cache_dir();
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("jpg") {
                    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                        ids.insert(stem.to_string());
                    }
                }
            }
        }
        RwLock::new(ids)
    })
}

fn no_artwork_paths() -> &'static RwLock<HashSet<PathBuf>> {
    NO_ARTWORK_PATHS.get_or_init(|| RwLock::new(HashSet::new()))
}

fn active_art_reqs() -> &'static Mutex<HashMap<usize, u64>> {
    ACTIVE_ART_REQS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn is_req_current(widget_key: usize, req_id: u64) -> bool {
    active_art_reqs()
        .lock()
        .ok()
        .and_then(|m| m.get(&widget_key).copied())
        == Some(req_id)
}

fn artwork_pool_sender() -> &'static Sender<ArtworkJob> {
    ARTWORK_POOL.get_or_init(|| {
        let (tx, rx) = crossbeam_channel::unbounded::<ArtworkJob>();
        for idx in 0..2 {
            let rx_clone = rx.clone();
            std::thread::Builder::new()
                .name(format!("omaflac-artwork-{}", idx))
                .spawn(move || {
                    while let Ok(job) = rx_clone.recv() {
                        let _dispatch = UiDispatchGuard {
                            main_ctx: job.main_ctx.clone(),
                            cb_id: job.cb_id,
                        };
                        if !is_req_current(job.widget_key, job.req_id) {
                            continue;
                        }
                        let resolved_path = job.fast_path.or_else(|| {
                            if job.probe_embedded {
                                ArtworkManager::get_artwork_path(&job.track)
                            } else {
                                ArtworkManager::get_fast_artwork_path(&job.track)
                            }
                        });
                        if !is_req_current(job.widget_key, job.req_id) {
                            continue;
                        }
                        let decoded = resolved_path.and_then(|path| {
                            gdk_pixbuf::Pixbuf::from_file_at_scale(
                                &path,
                                job.width,
                                job.height,
                                true,
                            )
                            .ok()
                            .map(|pb| DecodedPixels::from_pixbuf(path, pb))
                        });
                        if let Ok(mut guard) = job.result_slot.lock() {
                            *guard = Some(decoded);
                        }
                    }
                })
                .ok();
        }
        tx
    })
}

pub struct ArtworkManager;

impl ArtworkManager {
    pub fn cache_dir() -> PathBuf {
        CACHE_DIR_LOCK
            .get_or_init(|| {
                let mut dir = dirs::cache_dir().unwrap_or_else(|| PathBuf::from("."));
                dir.push("omaflac");
                dir.push("artwork");
                let _ = fs::create_dir_all(&dir);
                dir
            })
            .clone()
    }

    /// Invalidates cached artwork state for a track after metadata/cover edits.
    pub fn invalidate_track(track_id: &str, track_path: &Path) {
        let cached_file = Self::cache_dir().join(format!("{}.jpg", track_id));
        let _ = fs::remove_file(&cached_file);

        if let Some(lock) = CACHED_JPG_IDS.get() {
            if let Ok(mut set) = lock.write() {
                set.remove(track_id);
            }
        }
        if let Ok(mut set) = no_artwork_paths().write() {
            set.remove(track_path);
        }
        if let Some(parent) = track_path.parent() {
            if let Ok(mut dir_map) = dir_cover_cache().write() {
                dir_map.remove(parent);
            }
        }
        TEXTURE_CACHE.with(|cache| {
            cache.borrow_mut().retain(|(p, _, _), _| p != &cached_file);
        });
    }

    /// Pure in-memory lookup with zero filesystem syscalls (safe for the GTK4 main thread even on CIFS/NFS).
    fn peek_fast_artwork_in_memory(track: &Track, probe_embedded: bool) -> MemoryPathLookup {
        let (Some(cache_dir), Some(jpg_lock)) = (CACHE_DIR_LOCK.get(), CACHED_JPG_IDS.get()) else {
            return MemoryPathLookup::Unknown;
        };

        let in_jpg_cache = jpg_lock
            .read()
            .ok()
            .map(|s| s.contains(&track.id))
            .unwrap_or(false);
        if in_jpg_cache {
            return MemoryPathLookup::Hit(cache_dir.join(format!("{}.jpg", track.id)));
        }

        if let Some(parent) = track.path.parent() {
            let dir_entry = DIR_COVER_CACHE
                .get()
                .and_then(|l| l.read().ok())
                .and_then(|m| m.get(parent).cloned());
            match dir_entry {
                Some(Some(cover_path)) => MemoryPathLookup::Hit(cover_path),
                Some(None) => {
                    if !probe_embedded {
                        MemoryPathLookup::KnownMissing
                    } else {
                        let known_no_embedded = NO_ARTWORK_PATHS
                            .get()
                            .and_then(|l| l.read().ok())
                            .map(|neg| neg.contains(&track.path))
                            .unwrap_or(false);
                        if known_no_embedded {
                            MemoryPathLookup::KnownMissing
                        } else {
                            MemoryPathLookup::Unknown
                        }
                    }
                }
                None => MemoryPathLookup::Unknown,
            }
        } else if !probe_embedded {
            MemoryPathLookup::KnownMissing
        } else {
            MemoryPathLookup::Unknown
        }
    }

    /// Fast artwork lookup (runs on background threads): checks indexed cached JPGs and single-`read_dir` folder covers.
    pub fn get_fast_artwork_path(track: &Track) -> Option<PathBuf> {
        let in_cache = cached_jpg_ids()
            .read()
            .ok()
            .map(|s| s.contains(&track.id))
            .unwrap_or(false);
        if in_cache {
            return Some(Self::cache_dir().join(format!("{}.jpg", track.id)));
        }

        // Check directory for folder cover (single read_dir cached per directory — CIFS/SMB friendly)
        if let Some(parent) = track.path.parent() {
            if let Ok(cache) = dir_cover_cache().read() {
                if let Some(found) = cache.get(parent) {
                    return found.clone();
                }
            }

            let candidates = [
                "cover.jpg",
                "folder.jpg",
                "front.jpg",
                "cover.png",
                "folder.png",
                "AlbumArtSmall.jpg",
            ];
            let resolved = if let Ok(entries) = fs::read_dir(parent) {
                let names: HashSet<String> = entries
                    .flatten()
                    .filter_map(|e| e.file_name().into_string().ok())
                    .collect();
                candidates
                    .iter()
                    .find(|&&cand| names.contains(cand))
                    .map(|cand| parent.join(cand))
            } else {
                None
            };

            if let Ok(mut cache) = dir_cover_cache().write() {
                if cache.len() >= 8_192 {
                    cache.clear();
                }
                cache.insert(parent.to_path_buf(), resolved.clone());
            }
            if resolved.is_some() {
                return resolved;
            }
        }

        None
    }

    /// Full artwork lookup: checks fast cache first, falls back to embedded picture extraction via Lofty
    pub fn get_artwork_path(track: &Track) -> Option<PathBuf> {
        if let Some(fast) = Self::get_fast_artwork_path(track) {
            return Some(fast);
        }

        if let Ok(neg) = no_artwork_paths().read() {
            if neg.contains(&track.path) {
                return None;
            }
        }

        // Fallback: extract embedded picture via Lofty and write to disk cache
        let cached_file = Self::cache_dir().join(format!("{}.jpg", track.id));
        if let Ok(tagged_file) = Probe::open(&track.path).and_then(|p| p.read()) {
            if let Some(tag) = tagged_file.primary_tag().or_else(|| tagged_file.first_tag()) {
                if let Some(pic) = tag.pictures().first() {
                    let data = pic.data();
                    if let Ok(mut out) = File::create(&cached_file) {
                        if out.write_all(data).is_ok() {
                            if let Ok(mut ids) = cached_jpg_ids().write() {
                                if ids.len() >= 65_536 {
                                    ids.clear();
                                }
                                ids.insert(track.id.clone());
                            }
                            return Some(cached_file);
                        }
                    }
                }
            }
        }

        if let Ok(mut neg) = no_artwork_paths().write() {
            if neg.len() >= 32_768 {
                neg.clear();
            }
            neg.insert(track.path.clone());
        }

        None
    }

    pub fn load_pixbuf_fast(track: &Track, width: i32, height: i32) -> Option<gdk_pixbuf::Pixbuf> {
        let path = Self::get_fast_artwork_path(track)?;
        gdk_pixbuf::Pixbuf::from_file_at_scale(path, width, height, true).ok()
    }

    pub fn load_pixbuf(track: &Track, width: i32, height: i32) -> Option<gdk_pixbuf::Pixbuf> {
        let path = Self::get_artwork_path(track)?;
        gdk_pixbuf::Pixbuf::from_file_at_scale(path, width, height, true).ok()
    }

    fn get_cached_texture(path: &Path, width: i32, height: i32) -> Option<gdk4::Texture> {
        TEXTURE_CACHE.with(|cache| {
            cache
                .borrow()
                .get(&(path.to_path_buf(), width, height))
                .cloned()
        })
    }

    fn insert_cached_texture(path: PathBuf, width: i32, height: i32, texture: gdk4::Texture) {
        TEXTURE_CACHE.with(|cache| {
            let mut map = cache.borrow_mut();
            if map.len() >= 2_048 {
                map.clear();
            }
            map.insert((path, width, height), texture);
        });
    }

    /// Asynchronously loads scaled album art into a `gtk::Picture` using the in-memory GPU texture cache
    /// and a bounded background worker pool. Safe for recycled virtualized list items.
    pub fn load_into_picture_async(
        picture: &gtk::Picture,
        track: &Track,
        width: i32,
        height: i32,
        probe_embedded: bool,
    ) {
        let widget_key = picture.upcast_ref::<gtk::Widget>().as_ptr() as usize;
        let req_id = NEXT_ART_REQ_ID.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut map) = active_art_reqs().lock() {
            if map.len() >= 16_384 {
                map.clear();
            }
            map.insert(widget_key, req_id);
        }

        let fast_path = match Self::peek_fast_artwork_in_memory(track, probe_embedded) {
            MemoryPathLookup::Hit(path) => {
                if let Some(tex) = Self::get_cached_texture(&path, width, height) {
                    picture.set_paintable(Some(&tex));
                    return;
                }
                Some(path)
            }
            MemoryPathLookup::KnownMissing => {
                picture.set_paintable(gtk::gdk::Paintable::NONE);
                return;
            }
            MemoryPathLookup::Unknown => None,
        };

        picture.set_paintable(gtk::gdk::Paintable::NONE);

        let weak_pic = picture.downgrade();
        let result_slot: Arc<Mutex<Option<Option<DecodedPixels>>>> = Arc::new(Mutex::new(None));
        let slot_for_ui = Arc::clone(&result_slot);
        let cb_id = NEXT_UI_CB_ID.fetch_add(1, Ordering::Relaxed);

        UI_CALLBACKS.with(|map| {
            map.borrow_mut().insert(
                cb_id,
                Box::new(move || {
                    if !is_req_current(widget_key, req_id) {
                        return;
                    }
                    let decoded = slot_for_ui.lock().ok().and_then(|mut g| g.take()).flatten();
                    if let Some(pic) = weak_pic.upgrade() {
                        if let Some(dp) = decoded {
                            let tex = Self::get_cached_texture(&dp.path, width, height)
                                .unwrap_or_else(|| {
                                    let (path, t) = dp.into_texture();
                                    Self::insert_cached_texture(path, width, height, t.clone());
                                    t
                                });
                            pic.set_paintable(Some(&tex));
                        } else {
                            pic.set_paintable(gtk::gdk::Paintable::NONE);
                        }
                    }
                }),
            );
        });

        let job = ArtworkJob {
            widget_key,
            req_id,
            track: track.clone(),
            fast_path,
            width,
            height,
            probe_embedded,
            cb_id,
            result_slot,
            main_ctx: gtk::glib::MainContext::ref_thread_default(),
        };

        if artwork_pool_sender().send(job).is_err() {
            UI_CALLBACKS.with(|map| {
                map.borrow_mut().remove(&cb_id);
            });
        }
    }

    /// Asynchronously loads scaled album art into a `gtk::Image`, falling back to `fallback_icon`
    /// while loading or when no artwork exists. Safe for recycled `gtk::ListView` row widgets.
    pub fn load_into_image_async(
        image: &gtk::Image,
        track: &Track,
        width: i32,
        height: i32,
        fallback_icon: &str,
        fallback_pixel_size: i32,
        probe_embedded: bool,
    ) {
        let widget_key = image.upcast_ref::<gtk::Widget>().as_ptr() as usize;
        let req_id = NEXT_ART_REQ_ID.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut map) = active_art_reqs().lock() {
            if map.len() >= 16_384 {
                map.clear();
            }
            map.insert(widget_key, req_id);
        }

        let fast_path = match Self::peek_fast_artwork_in_memory(track, probe_embedded) {
            MemoryPathLookup::Hit(path) => {
                if let Some(tex) = Self::get_cached_texture(&path, width, height) {
                    image.set_pixel_size(-1);
                    image.set_paintable(Some(&tex));
                    return;
                }
                Some(path)
            }
            MemoryPathLookup::KnownMissing => {
                image.set_icon_name(Some(fallback_icon));
                image.set_pixel_size(fallback_pixel_size);
                return;
            }
            MemoryPathLookup::Unknown => None,
        };

        image.set_icon_name(Some(fallback_icon));
        image.set_pixel_size(fallback_pixel_size);

        let weak_img = image.downgrade();
        let fallback_owned = fallback_icon.to_string();
        let result_slot: Arc<Mutex<Option<Option<DecodedPixels>>>> = Arc::new(Mutex::new(None));
        let slot_for_ui = Arc::clone(&result_slot);
        let cb_id = NEXT_UI_CB_ID.fetch_add(1, Ordering::Relaxed);

        UI_CALLBACKS.with(|map| {
            map.borrow_mut().insert(
                cb_id,
                Box::new(move || {
                    if !is_req_current(widget_key, req_id) {
                        return;
                    }
                    let decoded = slot_for_ui.lock().ok().and_then(|mut g| g.take()).flatten();
                    if let Some(img) = weak_img.upgrade() {
                        if let Some(dp) = decoded {
                            let tex = Self::get_cached_texture(&dp.path, width, height)
                                .unwrap_or_else(|| {
                                    let (path, t) = dp.into_texture();
                                    Self::insert_cached_texture(path, width, height, t.clone());
                                    t
                                });
                            img.set_pixel_size(-1);
                            img.set_paintable(Some(&tex));
                        } else {
                            img.set_icon_name(Some(&fallback_owned));
                            img.set_pixel_size(fallback_pixel_size);
                        }
                    }
                }),
            );
        });

        let job = ArtworkJob {
            widget_key,
            req_id,
            track: track.clone(),
            fast_path,
            width,
            height,
            probe_embedded,
            cb_id,
            result_slot,
            main_ctx: gtk::glib::MainContext::ref_thread_default(),
        };

        if artwork_pool_sender().send(job).is_err() {
            UI_CALLBACKS.with(|map| {
                map.borrow_mut().remove(&cb_id);
            });
        }
    }
}
