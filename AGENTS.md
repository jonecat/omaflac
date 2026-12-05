# AGENTS.md — Contributor & AI Agent Guide for OmaFLAC

Welcome to **OmaFLAC**! This document provides a concise, high-leverage architectural map, coding conventions, and operational workflows for AI agents and human contributors working on this codebase.

---

## 1. Project Overview & Philosophy

- **What it is**: `OmaFLAC` is an audiophile-grade native desktop GUI audio player built in **pure Rust** using **GTK4**, styled after **Strata** and **Omarchy Linux** design principles.
- **Core Technology Stack**:
  - **GUI Toolkit**: [`gtk4`](https://crates.io/crates/gtk4) (pure Rust bindings, hardware accelerated, Wayland/X11, responsive layouts).
  - **Audio Pipeline**: [`cpal`](https://crates.io/crates/cpal) (low-latency output stream) + [`symphonia`](https://crates.io/crates/symphonia) (bit-perfect decoding for FLAC, MP3, WAV, OGG, M4A/AAC, ALAC).
  - **Custom Audiophile Decoders**: Native DSD 1-bit decimation (`.dsf`, `.dff`, `.dsd`) and Monkey's Audio (`.ape`) lossless decoding via `src/audio/decoder.rs` and FFmpeg lossless PCM cache.
  - **Metadata & Tagging**: [`lofty`](https://crates.io/crates/lofty) (tag reading, album art extraction, DSD/APEv2 header parsing).
  - **DSP & FFT**: [`rustfft`](https://crates.io/crates/rustfft) (2048-point FFT real-time audio visualizer with Cairo drawing area).
  - **Crossbeam & GLib**: [`crossbeam-channel`](https://crates.io/crates/crossbeam-channel) (lock-free lockstep audio boundary transfer and non-blocking background workers).

---

## 2. Architecture & Codebase Map

```
omaflac/
├── Cargo.toml
├── Cargo.lock
├── build.rs                        # Embeds compile-time Git commit hash (OMAFLAC_GIT_HASH)
├── install.sh                      # Cross-platform installer & updater script
├── tests/
│   ├── library_test.rs             # Integration tests for library scanning & hierarchy
│   ├── lyrics_test.rs              # Integration tests for LRC timestamp & window logic
│   └── search_and_features_test.rs # Integration tests for search, DSD/APE decoders, health, & playlists
└── src/
    ├── main.rs                     # Entry point: CLI commands, GTK4 Application setup
    ├── lib.rs                      # Library crate root
    ├── config.rs                   # AppConfig (~/.config/omaflac/config.json), repeat/shuffle modes
    ├── updater.rs                  # Background GitHub version check & self-update engine
    │
    ├── audio/                      # Audio subsystem (Decoupled engine & threads)
    │   ├── mod.rs                  # AudioEngine public facade
    │   ├── decoder.rs              # APE & DSD decoders, PCM cache (~/.cache/omaflac/decoded)
    │   ├── player.rs               # AudioPlayer background thread, CPAL output callback, gapless queue
    │   ├── visualizer.rs           # VisualizerBridge, real-time lock-free FFT buffer & smoothing
    │   └── waveform.rs             # Background audio amplitude dynamics pre-calculation & caching
    │
    ├── lyrics/                     # Synchronized lyrics subsystem
    │   ├── mod.rs                  # Lyrics facade
    │   ├── lrc.rs                  # .lrc timestamp parser & 5-line sliding window logic
    │   └── client.rs               # LRCLIB API client, disk cache & negative caching
    │
    ├── library/                    # Music library, metadata, and playlist persistence
    │   ├── mod.rs                  # Library struct (tracks collection, search indexing, hierarchy)
    │   ├── track.rs                # Track struct (lossless flags, DSD tiers, MHz sample rate formatting)
    │   ├── scanner.rs              # Recursive multithreaded directory scanner via walkdir & lofty
    │   ├── playlist.rs             # PlaylistsManager (~/.config/omaflac/playlists.json)
    │   └── health.rs               # LibraryHealthManager (Missing info, artwork, lyrics, dynamic range)
    │
    └── ui/                         # Presentation layer (GTK4 widgets & Omarchy / Strata CSS)
        ├── mod.rs                  # Root UI exports
        ├── theme.rs                # ThemeManager (Omarchy color tokens via CssProvider)
        ├── style.css               # Strata-inspired Omarchy desktop stylesheet
        ├── artwork.rs              # ArtworkManager: cached album art loader & Pixbuf scaler
        ├── spectrum_widget.rs      # Cairo-drawn real-time 64-band FFT frequency spectrum analyzer
        ├── waveform_widget.rs      # Interactive Cairo-drawn waveform dynamics scrubber
        ├── window.rs               # MainWindow: Header, Sidebar, Stack, PlayerBar, Toast overlay
        ├── components/
        │   ├── header.rs           # HeaderBar: SearchEntry, title, continuous library shuffle, settings
        │   ├── sidebar.rs          # Navigation sidebar: Artists, Albums, Songs, Visualizer, Health, Playlists
        │   ├── player_bar.rs       # Persistent floating player deck: controls, waveform, volume, format pill
        │   └── toast.rs            # In-window floating capsule notification pill
        └── views/
            ├── artists_view.rs     # 3-column hierarchical browser (Artists → Albums → Songs)
            ├── albums_view.rs      # Grid of album cards with release year, track count & tracklist sheet
            ├── songs_view.rs       # Fast filterable track table with favorite stars & format badges
            ├── now_playing_view.rs # Hero Visualizer view: cover art zoom modal, 64-band FFT, 5-line synced lyrics
            ├── playlists_view.rs   # Playlist manager and track listing
            ├── health_view.rs      # Categorized Library Health diagnostic & fix center
            └── settings_dialog.rs  # Library folders, Audio, Visualizer FPS, Lyrics, & Specifications
```

---

## 3. Critical Architectural Rules & Invariants

### 1. Pure Rust & Desktop GUI Framework
- OmaFLAC is strictly built in **pure Rust**.
- Desktop GUI is powered by `gtk4` with lightweight, responsive styling inspired by **Strata** (`lgse/strata`) and Omarchy design principles.
- Avoid over-engineering; keep widgets clean, declarative, and focused.

### 2. Gapless Audio Pipeline Invariants & Lossless Format Decoders
- Audio playback transitions between consecutive songs are **gapless**.
- Native support for **FLAC**, **ALAC**, **WAV**, **AIFF**, **MP3**, **OGG**, **AAC**, and audiophile **APE** (`.ape`) and **DSD** (`.dsf`, `.dff`, `.dsd`).
- Custom formats (DSD/APE) decode transparently to a cached PCM WAV stream in `~/.cache/omaflac/decoded/` so Symphonia, CPAL, and waveform generators process them seamlessly.
- The upcoming track is pre-buffered on a background thread (`SetNextTrack`).

### 3. Visual Styling & Omarchy Aesthetic
- Palette variables: `@strata_bg` (`#1a1b26`), `@strata_surface` (`#24283b`), `@strata_text` (`#c0caf5`), `@strata_accent` (`#9ec66a`), `@strata_border` (`#3b4261`), `@strata_dim_text` (`#7a88cf`), `@strata_highlight` (`#292e42`), `@strata_muted` (`#16161e`), `@strata_danger` (`#f7768e`).
- Rounded corners (`border-radius: 8px` / `10px` for cards/panels, `6px` for controls, `9999px` for capsules/pills).
- Monochromatic / subtle Unicode glyphs styled with theme colors (`★`, `▶`, `⏸`, `⏮`, `⏭`, `↻`, `⇄`, `🔊`, `🔇`).

---

## 4. Common Developer Workflows

### Check Code & Types
```bash
cargo check
```

### Run Test Suite
```bash
cargo test
```

### Build & Run Release Binary
```bash
cargo build --release
./target/release/omaflac
```
