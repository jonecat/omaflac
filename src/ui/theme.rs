use gtk::gdk::Display;
use gtk::CssProvider;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::RwLock;
use std::time::SystemTime;

pub const STYLE_CSS: &str = include_str!("style.css");

#[derive(Clone, Copy, Debug)]
pub struct CachedRgb {
    pub accent: (f64, f64, f64),
    pub muted: (f64, f64, f64),
    pub highlight: (f64, f64, f64),
    pub surface: (f64, f64, f64),
    pub text: (f64, f64, f64),
}

impl Default for CachedRgb {
    fn default() -> Self {
        Self {
            accent: (0.86, 0.84, 0.73),
            muted: (0.33, 0.33, 0.43),
            highlight: (0.21, 0.21, 0.27),
            surface: (0.09, 0.09, 0.12),
            text: (0.86, 0.84, 0.73),
        }
    }
}

static CACHED_COLORS: RwLock<Option<HashMap<String, String>>> = RwLock::new(None);
static CACHED_RGB: RwLock<CachedRgb> = RwLock::new(CachedRgb {
    accent: (0.86, 0.84, 0.73),
    muted: (0.33, 0.33, 0.43),
    highlight: (0.21, 0.21, 0.27),
    surface: (0.09, 0.09, 0.12),
    text: (0.86, 0.84, 0.73),
});

thread_local! {
    static CSS_PROVIDER: RefCell<Option<CssProvider>> = RefCell::new(None);
    static LAST_MODIFIED: RefCell<Option<SystemTime>> = RefCell::new(None);
}

pub struct ThemeManager;

impl ThemeManager {
    pub fn colors_file_path() -> Option<PathBuf> {
        if let Some(home) = dirs::home_dir() {
            let p = home.join(".local/state/omarchy/current/theme/colors.toml");
            if p.exists() {
                return Some(p);
            }
        }
        let fallback = PathBuf::from("/usr/share/omarchy/themes/kanagawa/colors.toml");
        if fallback.exists() {
            return Some(fallback);
        }
        None
    }

    fn read_colors_from_disk() -> HashMap<String, String> {
        let mut map = HashMap::new();
        if let Some(path) = Self::colors_file_path() {
            if let Ok(content) = fs::read_to_string(&path) {
                for line in content.lines() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() || trimmed.starts_with('#') {
                        continue;
                    }
                    if let Some((k, v)) = trimmed.split_once('=') {
                        let key = k.trim().to_string();
                        let val = v.trim().trim_matches('"').trim_matches('\'').trim().to_string();
                        map.insert(key, val);
                    }
                }
            }
        }
        map
    }

    fn update_cache(colors: &HashMap<String, String>) {
        let text = colors.get("foreground").map(|s| s.as_str()).unwrap_or("#dcd7ba");
        let accent = colors.get("accent").map(|s| s.as_str()).unwrap_or(text);
        let muted = colors.get("muted").map(|s| s.as_str()).unwrap_or("#54546D");
        let hl = colors.get("selection").map(|s| s.as_str()).unwrap_or("#363646");
        let surf = colors.get("dark_background").map(|s| s.as_str()).unwrap_or("#17171e");

        let cached = CachedRgb {
            accent: Self::hex_to_rgb(accent),
            muted: Self::hex_to_rgb(muted),
            highlight: Self::hex_to_rgb(hl),
            surface: Self::hex_to_rgb(surf),
            text: Self::hex_to_rgb(text),
        };

        if let Ok(mut lock) = CACHED_RGB.write() {
            *lock = cached;
        }
    }

    pub fn load_colors() -> HashMap<String, String> {
        if let Ok(lock) = CACHED_COLORS.read() {
            if let Some(ref colors) = *lock {
                return colors.clone();
            }
        }

        let colors = Self::read_colors_from_disk();
        Self::update_cache(&colors);
        if let Ok(mut lock) = CACHED_COLORS.write() {
            *lock = Some(colors.clone());
        }
        colors
    }

    pub fn generate_omarchy_palette() -> String {
        let colors = Self::load_colors();

        let bg = colors.get("background").cloned().unwrap_or_else(|| "#1f1f28".into());
        let surface = colors.get("dark_background").cloned().unwrap_or_else(|| "#17171e".into());
        let sidebar = colors.get("background").cloned().unwrap_or_else(|| bg.clone());
        let highlight = colors.get("selection").cloned().unwrap_or_else(|| "#363646".into());
        let text = colors.get("foreground").cloned().unwrap_or_else(|| "#dcd7ba".into());
        let dim_text = colors.get("dark_foreground").cloned().unwrap_or_else(|| "#727169".into());
        let muted = colors.get("muted").cloned().unwrap_or_else(|| "#54546D".into());
        let blue = colors.get("blue").cloned().unwrap_or_else(|| "#7e9cd8".into());
        let cyan = colors.get("cyan").cloned().unwrap_or_else(|| "#6a9589".into());
        let green = colors.get("green").cloned().unwrap_or_else(|| "#76946a".into());
        let yellow = colors.get("yellow").cloned().unwrap_or_else(|| "#c0a36e".into());
        let red = colors.get("red").cloned().unwrap_or_else(|| "#c34043".into());

        // Omarchy theme accent (monochromatic cream #dcd7ba in Kanagawa)
        let accent = colors.get("accent").cloned().unwrap_or_else(|| text.clone());

        format!(
            r#"
/* Strata / Omarchy design tokens */
@define-color strata_bg {bg};
@define-color strata_surface {surface};
@define-color strata_sidebar {sidebar};
@define-color strata_border rgba(255, 255, 255, 0.08);
@define-color strata_border_hover rgba(255, 255, 255, 0.16);
@define-color strata_highlight {highlight};
@define-color strata_accent {accent};
@define-color strata_accent_cyan {cyan};
@define-color strata_accent_blue {blue};
@define-color strata_accent_green {green};
@define-color strata_danger {red};
@define-color strata_warning {yellow};
@define-color strata_text {text};
@define-color strata_dim_text {dim_text};
@define-color strata_muted {muted};

/* Standard GTK & Libadwaita color tokens */
@define-color theme_selected_bg_color {highlight};
@define-color theme_selected_fg_color {text};
@define-color theme_bg_color {bg};
@define-color theme_fg_color {text};
@define-color theme_base_color {surface};
@define-color theme_text_color {text};
@define-color theme_unfocused_selected_bg_color {highlight};
@define-color theme_unfocused_selected_fg_color {text};
@define-color accent_color {highlight};
@define-color accent_bg_color {highlight};
@define-color accent_fg_color {text};
@define-color window_bg_color {bg};
@define-color window_fg_color {text};
@define-color view_bg_color {bg};
@define-color view_fg_color {text};
@define-color headerbar_bg_color {bg};
@define-color headerbar_fg_color {text};
@define-color card_bg_color {surface};
@define-color card_fg_color {text};
@define-color popover_bg_color {surface};
@define-color popover_fg_color {text};
@define-color dialog_bg_color {surface};
@define-color dialog_fg_color {text};
"#
        )
    }

    pub fn hex_to_rgb(hex: &str) -> (f64, f64, f64) {
        let clean = hex.trim_start_matches('#');
        if clean.len() == 6 {
            let r = u8::from_str_radix(&clean[0..2], 16).unwrap_or(126) as f64 / 255.0;
            let g = u8::from_str_radix(&clean[2..4], 16).unwrap_or(156) as f64 / 255.0;
            let b = u8::from_str_radix(&clean[4..6], 16).unwrap_or(216) as f64 / 255.0;
            (r, g, b)
        } else {
            (126.0 / 255.0, 156.0 / 255.0, 216.0 / 255.0)
        }
    }

    pub fn get_accent_rgb() -> (f64, f64, f64) {
        if let Ok(lock) = CACHED_RGB.read() {
            return lock.accent;
        }
        (0.86, 0.84, 0.73)
    }

    pub fn get_muted_rgb() -> (f64, f64, f64) {
        if let Ok(lock) = CACHED_RGB.read() {
            return lock.muted;
        }
        (0.33, 0.33, 0.43)
    }

    pub fn get_highlight_rgb() -> (f64, f64, f64) {
        if let Ok(lock) = CACHED_RGB.read() {
            return lock.highlight;
        }
        (0.21, 0.21, 0.27)
    }

    pub fn get_surface_rgb() -> (f64, f64, f64) {
        if let Ok(lock) = CACHED_RGB.read() {
            return lock.surface;
        }
        (0.09, 0.09, 0.12)
    }

    pub fn get_text_rgb() -> (f64, f64, f64) {
        if let Ok(lock) = CACHED_RGB.read() {
            return lock.text;
        }
        (0.86, 0.84, 0.73)
    }

    pub fn init() {
        let dynamic_palette = Self::generate_omarchy_palette();
        let full_css = format!("{}\n{}", dynamic_palette, STYLE_CSS);

        let provider = CssProvider::new();
        provider.load_from_string(&full_css);

        if let Some(display) = Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk::STYLE_PROVIDER_PRIORITY_USER,
            );
        }

        // Save modification time
        if let Some(path) = Self::colors_file_path() {
            if let Ok(meta) = fs::metadata(&path) {
                if let Ok(mtime) = meta.modified() {
                    LAST_MODIFIED.with(|cell| {
                        *cell.borrow_mut() = Some(mtime);
                    });
                }
            }
        }

        CSS_PROVIDER.with(|cell| {
            *cell.borrow_mut() = Some(provider);
        });

        // Background monitor for dynamic Omarchy theme changes
        glib::timeout_add_local(std::time::Duration::from_secs(2), move || {
            if let Some(path) = Self::colors_file_path() {
                if let Ok(meta) = fs::metadata(&path) {
                    if let Ok(mtime) = meta.modified() {
                        let changed = LAST_MODIFIED.with(|cell| {
                            let mut borrow = cell.borrow_mut();
                            if let Some(prev) = *borrow {
                                if mtime > prev {
                                    *borrow = Some(mtime);
                                    true
                                } else {
                                    false
                                }
                            } else {
                                *borrow = Some(mtime);
                                false
                            }
                        });

                        if changed {
                            Self::reload();
                        }
                    }
                }
            }
            glib::ControlFlow::Continue
        });
    }

    pub fn reload() {
        let colors = Self::read_colors_from_disk();
        Self::update_cache(&colors);
        if let Ok(mut lock) = CACHED_COLORS.write() {
            *lock = Some(colors);
        }

        let dynamic_palette = Self::generate_omarchy_palette();
        let full_css = format!("{}\n{}", dynamic_palette, STYLE_CSS);

        CSS_PROVIDER.with(|cell| {
            if let Some(ref provider) = *cell.borrow() {
                provider.load_from_string(&full_css);
            }
        });
    }
}
