use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepeatMode {
    Off,
    Track,
    All,
}

impl RepeatMode {
    pub fn next(&self) -> Self {
        match self {
            RepeatMode::Off => RepeatMode::All,
            RepeatMode::All => RepeatMode::Track,
            RepeatMode::Track => RepeatMode::Off,
        }
    }

    pub fn display(&self) -> &'static str {
        match self {
            RepeatMode::Off => "Off",
            RepeatMode::All => "All",
            RepeatMode::Track => "1",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub library_folders: Vec<PathBuf>,
    pub volume: f32,
    pub repeat_mode: RepeatMode,
    pub shuffle: bool,
    pub visualizer_enabled: bool,
    #[serde(default = "default_visualizer_fps")]
    pub visualizer_fps: u64,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_show_lyrics")]
    pub show_lyrics: bool,
    #[serde(default = "default_lyrics_scale")]
    pub lyrics_scale: f32,
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: i32,
    #[serde(default = "default_artists_col_width")]
    pub artists_col_width: i32,
    #[serde(default = "default_albums_col_width")]
    pub albums_col_width: i32,
}

fn default_sidebar_width() -> i32 {
    220
}

fn default_artists_col_width() -> i32 {
    220
}

fn default_albums_col_width() -> i32 {
    240
}

fn default_lyrics_scale() -> f32 {
    1.0
}

fn default_visualizer_fps() -> u64 {
    60
}

fn default_theme() -> String {
    "auto".to_string()
}

fn default_show_lyrics() -> bool {
    true
}

impl Default for AppConfig {
    fn default() -> Self {
        let mut folders = Vec::new();
        if let Some(audio_dir) = dirs::audio_dir() {
            if audio_dir.exists() {
                folders.push(audio_dir);
            }
        }
        if let Some(home) = dirs::home_dir() {
            let music = home.join("Music");
            if music.exists() && !folders.contains(&music) {
                folders.push(music);
            }
        }

        Self {
            library_folders: folders,
            volume: 0.8,
            repeat_mode: RepeatMode::Off,
            shuffle: false,
            visualizer_enabled: true,
            visualizer_fps: 60,
            theme: default_theme(),
            show_lyrics: true,
            lyrics_scale: 1.0,
            sidebar_width: default_sidebar_width(),
            artists_col_width: default_artists_col_width(),
            albums_col_width: default_albums_col_width(),
        }
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        let mut path = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        path.push("omaflac");
        std::fs::create_dir_all(&path).ok();
        path.push("config.json");
        path
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(file) = std::fs::File::open(path) {
            if let Ok(config) = serde_json::from_reader(file) {
                return config;
            }
        }
        let default_config = Self::default();
        default_config.save().ok();
        default_config
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let path = Self::config_path();
        Self::write_atomic(&path, self)
    }

    pub fn save_async(&self) {
        let snapshot = self.clone();
        std::thread::Builder::new()
            .name("omaflac-cfg-save".into())
            .spawn(move || {
                let _ = snapshot.save();
            })
            .ok();
    }

    fn write_atomic(path: &std::path::Path, cfg: &Self) -> anyhow::Result<()> {
        let tmp_path = path.with_extension("json.tmp");
        {
            let file = std::fs::File::create(&tmp_path)?;
            let mut writer = std::io::BufWriter::with_capacity(8 * 1024, file);
            serde_json::to_writer_pretty(&mut writer, cfg)?;
            use std::io::Write;
            writer.flush()?;
        }
        std::fs::rename(&tmp_path, path)?;
        Ok(())
    }
}
