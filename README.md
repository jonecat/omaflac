# ♬ OmaFLAC

> **Audiophile Desktop Music Player built in pure Rust for Omarchy Linux & modern desktop environments**  
> Native GTK4 desktop interface inspired by [Strata](https://github.com/lgse/strata) with feature parity to [Audiofile](https://github.com/jonecat/audiofile).

`OmaFLAC` is a high-performance, bit-perfect GTK4 desktop audio player built from the ground up in pure Rust. Adhering to the minimal, elegant design philosophy of **Omarchy Linux**, `OmaFLAC` provides an ultra-responsive interface with real-time audio visualization, dynamic waveform scrubbing, continuous smart library shuffle, 5-line synchronized LRCLIB lyrics, comprehensive library health diagnostics, and native support for lossless and high-resolution audiophile formats including **FLAC**, **ALAC**, **APE (Monkey's Audio)**, and **DSD (DSF/DFF)**.

---

## ✨ Key Features

### 🎧 Audiophile Audio Engine & Gapless Playback
- **Comprehensive Codec Support**:
  - **Lossless & Hi-Res**: FLAC, ALAC (Apple Lossless), WAV, AIFF, Monkey's Audio (**APE**), and Direct Stream Digital (**DSD** via `.dsf`, `.dff`, and `.dsd`).
  - **Lossy**: MP3, OGG Vorbis, AAC / M4A.
- **DSD & APE Pipeline**:
  - High-fidelity transparent decoding for Sony DSF and Philips DSDIFF 1-bit streams (DSD64, DSD128, DSD256, DSD512) and Monkey's Audio (`.ape`).
  - Decoded audio is cached on disk (`~/.cache/omaflac/decoded/`) for zero-latency seeking, real-time waveform generation, and instant gapless playback.
- **Bit-Perfect Gapless Transitions**:
  - Predictive background pre-buffering via lockstep boundary handoff ensures completely seamless track-to-track transitions with no pops, clicks, or stream resets.
- **Continuous Library Shuffle**:
  - Audiofile-style smart random shuffle (`Shift + Alt + S` or header shuffle button) that traverses your entire music collection with pre-buffered gapless continuity.

### 🎨 Strata-Inspired Minimal Omarchy GTK4 Interface
- Built with native **GTK4** and custom CSS design tokens (`@strata_bg`, `@strata_surface`, `@strata_accent`, `@strata_border`) perfectly aligned with Omarchy Linux aesthetic principles.
- Floating animated toast notifications (`ToastOverlay`) for status changes, shuffle toggles, and library scans.
- High-DPI responsive layouts with full keyboard navigation and mouse parity.

### 📊 Real-Time 64-Band FFT Spectrum Visualizer
- Hardware-accelerated Cairo drawing area fed by a real-time 1024-point Hann-windowed Fast Fourier Transform (`rustfft`).
- 64 logarithmically spaced frequency bands with peak-cap indicators and fluid ballistic physics.
- Configurable visualizer refresh rate (15–120 FPS, default: 60 FPS) in Settings.

### 🌊 Dynamic Waveform Scrubber
- Pre-calculates 512-bin full-track amplitude dynamics in a background thread and caches waveforms on disk.
- Interactive click-and-drag seek gesture with played/unplayed color coding and live time tooltips.

### 📜 Synchronized 5-Line Lyrics Engine
- **Just-in-Time LRCLIB Integration**: Fetches time-synchronized `.lrc` lyrics on-demand via the free, open-source [LRCLIB](https://lrclib.net) community database—no account, token, or API key needed.
- **Local Sidecar `.lrc` Support**: Automatically detects and prioritizes local `.lrc` files located alongside audio tracks in your library (`<track>.lrc`).
- **Sliding 5-Line Window**: Displays two preceding lines (dimmed), active lyric line (highlighted with accent `♫`), and two upcoming lines.
- **Dynamic Instrumental Breaks**: Intelligently identifies musical interludes and displays animated `♪ Instrumental Break ♪` cues during solos.
- **Adjustable Typography**: Font scaling slider (80%–160%) located right inside the lyrics panel.
- **Offline Disk & Negative Caching**: Caches fetched lyrics and instrumental markers at `~/.cache/omaflac/lyrics/` for instant offline loading and zero redundant queries.

### 📁 Library Browsing & Hierarchy
- **Artists View (`Alt + 1`)**: 3-column Miller columns (**Artists → Albums → Songs**) with instant drill-down and double-click playback.
- **Albums View (`Alt + 2`)**: Responsive FlowBox grid of album cards with cover art, release year, and track counts. Click any album to open an interactive modal tracklist inspector.
- **Songs View (`Alt + 3`)**: Comprehensive track table with favorite stars (`★`), DSD/lossless badges, duration, and track numbers.
- **Now Playing / Visualizer (`Alt + 4`)**: Dedicated listening room featuring full-size album artwork (with click-to-zoom modal), technical format readout (e.g. `DSD128 • 5.64 MHz • 1-bit`, `FLAC • 96.0 kHz • 24-bit`), 64-band FFT spectrum, and 5-line synchronized lyrics.
- **Playlists (`Alt + 5`)**: Built-in **Favorites (`F`)**, **Recently Played** queue, and custom user playlists with track reordering and deletion.
- **Library Health Diagnostics (`Alt + 6`)**: Automated music collection scanner that classifies:
  - Missing Info (empty artist, album, or title)
  - Missing Artwork
  - Missing Lyrics
  - Dynamic Range (tracks without measured TT DR dynamic range score)
- **Settings (`Ctrl + ,`)**: Manage library folders via native file chooser, adjust volume boost (up to 150%), toggle visualizer FPS, configure lyrics settings, and trigger background rescans.

---

## 🚀 Installation

### Quick Install (Linux)

Install `OmaFLAC` with a single command:

```bash
curl -fsSL https://raw.githubusercontent.com/jonecat/omaflac/main/install.sh | bash
```

The installer will automatically:
1. Verify system dependencies (`pkg-config`, `alsa-lib`, `gtk4`, `rustc`, `cargo`).
2. Clone and compile an optimized release binary.
3. Install the executable to `~/.local/bin/omaflac`.
4. Install the application desktop entry (`~/.local/share/applications/omaflac.desktop`) and icon (`~/.local/share/icons/hicolor/scalable/apps/omaflac.svg`).

---

## 🛠️ Build from Source & Prerequisites

### 1. System Dependencies

#### Omarchy Linux / Arch Linux
```bash
sudo pacman -S --needed base-devel pkgconf alsa-lib gtk4 git rust
```

#### Debian / Ubuntu / Pop!_OS / Linux Mint
```bash
sudo apt update && sudo apt install -y build-essential pkg-config libasound2-dev libgtk-4-dev git curl
```

#### Fedora / RHEL
```bash
sudo dnf install -y gcc make pkgconf-pkg-config alsa-lib-devel gtk4-devel git curl
```

#### openSUSE
```bash
sudo zypper install -y gcc make pkg-config alsa-devel gtk4-devel git curl
```

*(If you don't have the Rust toolchain installed yet, install it via [rustup](https://rustup.rs):)*
```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

### 2. Compilation & Installation

```bash
# Clone the repository
git clone https://github.com/jonecat/omaflac.git
cd omaflac

# Build optimized release binary
cargo build --release

# Install binary to ~/.local/bin
mkdir -p ~/.local/bin
cp target/release/omaflac ~/.local/bin/omaflac

# Install desktop entry and icon
mkdir -p ~/.local/share/applications ~/.local/share/icons/hicolor/scalable/apps
cp assets/omaflac.desktop ~/.local/share/applications/
cp assets/omaflac.svg ~/.local/share/icons/hicolor/scalable/apps/
update-desktop-database ~/.local/share/applications 2>/dev/null || true

# Run OmaFLAC
omaflac
```

---

## ⌨️ Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Space` | Play / Pause playback |
| `Alt + 1` | Switch to **Artists** view |
| `Alt + 2` | Switch to **Albums** view |
| `Alt + 3` | Switch to **Songs** view |
| `Alt + 4` | Switch to **Now Playing / Visualizer** view |
| `Alt + 5` | Switch to **Playlists** view |
| `Alt + 6` | Switch to **Library Health** view |
| `Ctrl + F` | Focus global library search |
| `Shift + Alt + S` | Trigger **Continuous Library Shuffle** |
| `F` | Toggle Favorite (`★`) on current track |
| `M` | Mute / Unmute audio |
| `Ctrl + ,` | Open **Settings** dialog |
| `Escape` | Clear search / close modal sheets |

---

## 📁 Configuration & Cache Directories

`OmaFLAC` stores settings and cache data according to the XDG Base Directory specification:

- `~/.config/omaflac/config.json`: Library folders, volume, repeat mode, shuffle state, visualizer target FPS, and lyrics preferences.
- `~/.config/omaflac/library.json`: Scanned track database and metadata index.
- `~/.config/omaflac/playlists.json`: User-created playlists, favorites, and recently played tracks.
- `~/.cache/omaflac/artwork/`: Extracted full-resolution album covers.
- `~/.cache/omaflac/waveforms/`: Cached track amplitude waveform dynamics.
- `~/.cache/omaflac/lyrics/`: Cached synchronized `.lrc` lyrics.
- `~/.cache/omaflac/decoded/`: Cached high-resolution PCM streams for APE and DSD (`.dsf`, `.dff`) tracks.

---

## 🏗️ Architecture Map

```text
omaflac/
├── assets/                         # Desktop integration assets & screenshots
│   ├── omaflac.desktop             # Linux desktop application launcher
│   ├── omaflac.svg                 # High-resolution application vector icon
│   └── screenshots/
├── Cargo.toml
├── build.rs                        # Embeds compile-time Git build revision
├── install.sh                      # Cross-platform installer script
├── tests/
│   ├── library_test.rs             # Unit tests for library hierarchy and models
│   ├── lyrics_test.rs              # Unit tests for 5-line synced lyrics sliding window
│   └── search_and_features_test.rs # Integration tests for search, playlists, and cache
└── src/
    ├── main.rs                     # Entry point: CLI commands & GTK4 Application setup
    ├── lib.rs                      # Library root
    ├── config.rs                   # Persistent configuration (~/.config/omaflac/config.json)
    ├── updater.rs                  # GitHub version checking & self-update engine
    │
    ├── audio/                      # Audiophile playback engine
    │   ├── mod.rs                  # AudioEngine facade
    │   ├── player.rs               # CPAL output stream, Symphonia decoder & gapless queue
    │   ├── decoder.rs              # Pure-Rust DSD (.dsf/.dff) & APE decoder pipeline
    │   ├── visualizer.rs           # Lock-free 1024-point FFT audio bridge
    │   └── waveform.rs             # Full-track dynamics calculation & waveform cache
    │
    ├── lyrics/                     # Synchronized lyrics subsystem
    │   ├── mod.rs                  # LyricsManager facade & background polling
    │   ├── lrc.rs                  # .lrc timestamp parser & 5-line sliding window
    │   └── client.rs               # LRCLIB API client & negative caching
    │
    ├── library/                    # In-memory database & diagnostics
    │   ├── mod.rs                  # Library catalog, index & hierarchy
    │   ├── track.rs                # Track struct & audiophile quality descriptors
    │   ├── scanner.rs              # Multithreaded recursive directory scanner
    │   ├── playlist.rs             # PlaylistsManager (Favorites, Recent, Custom)
    │   └── health.rs               # LibraryHealthManager diagnostics & problem detection
    │
    └── ui/                         # GTK4 presentation layer (Strata / Omarchy aesthetic)
        ├── mod.rs                  # UI module root & MainWindow export
        ├── window.rs               # Root ApplicationWindow, layout coordination & keyboard shortcuts
        ├── theme.rs                # GTK CSS provider & Omarchy token registration
        ├── style.css               # Strata-inspired Omarchy stylesheet
        ├── artwork.rs              # Cover art extraction, disk caching & GdkPixbuf loader
        ├── spectrum_widget.rs      # Cairo-rendered 64-band FFT spectrum analyzer
        ├── waveform_widget.rs      # Cairo-rendered 512-bin interactive waveform seekbar
        ├── components/
        │   ├── header.rs           # Header bar: search, shuffle, settings, status badge
        │   ├── sidebar.rs          # Navigation: Artists, Albums, Songs, Visualizer, Health, Playlists
        │   ├── player_bar.rs       # Bottom deck: transport controls, cover, waveform, volume
        │   └── toast.rs            # Floating animated notification pill overlay
        └── views/
            ├── artists_view.rs     # 3-column Miller columns (Artists → Albums → Songs)
            ├── albums_view.rs      # FlowBox album grid with modal tracklist sheet
            ├── songs_view.rs       # Sortable track table with favorite stars & format badges
            ├── now_playing_view.rs # Dedicated visualizer room with lyrics & click-to-zoom artwork
            ├── playlists_view.rs   # Playlists manager & track inspector
            ├── health_view.rs      # Library health diagnostics view
            └── settings_dialog.rs  # Settings modal (folders, visualizer FPS, volume boost, About)
```

---

## 👤 Author & License

Created by **Jon Lawrence** — [https://github.com/jonecat/omaflac](https://github.com/jonecat/omaflac)

Released under the **MIT License**. Built for **Omarchy Linux** and the audiophile community.
