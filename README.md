# NotchFlow

A fast, lightweight, native Windows 10/11 Dynamic Island overlay written in **Rust + Win32 + Direct2D + DirectWrite + DirectComposition**.

Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island

[![Latest Release](https://img.shields.io/github/v/release/parth1853/NotchFlow)](https://github.com/parth1853/NotchFlow/releases)
[![License](https://img.shields.io/badge/license-D--Island%201.0-blue)](LICENSE.txt)

---

## Table of Contents

- [Live Demos & Videos](#live-demos--videos)
- [Screenshots](#screenshots)
- [Quick Start (For New Users)](#quick-start-for-new-users)
- [How to Use NotchFlow](#how-to-use-notchflow)
- [Features](#features)
  - [Shape, Physics & Visual Materials](#shape-physics--visual-materials)
  - [Collapsed Live Activities & System Alerts](#collapsed-live-activities--system-alerts)
  - [9 Expanded Pages](#9-expanded-pages)
  - [Live 19-Section Settings Window](#live-19-section-settings-window)
- [Command-Line Flags](#command-line-flags)
- [Configuration & Local Data](#configuration--local-data)
- [Building from Source](#building-from-source)
- [License & Attribution](#license--attribution)

---

## Live Demos & Videos

| Live Media, Spring Physics & Bottom Time Capsule | Pill ↔ Notch Morph, Themes & Auto-Hide Peek |
| :---: | :---: |
| ![NotchFlow Showcase](docs/media/notchflow-showcase.gif) | ![NotchFlow Morphs](docs/media/notchflow-morph.gif) |
| [Watch HD MP4 Video](docs/media/notchflow-showcase.mp4) | [Watch HD MP4 Video](docs/media/notchflow-morph.mp4) |

---

## Screenshots

| Collapsed Time Capsule | Expanded Material Tonal Home |
| :---: | :---: |
| ![Collapsed Island](docs/screenshots/island-collapsed.png) | ![Expanded Home](docs/screenshots/island-expanded.png) |

<p align="center">
  <img src="docs/screenshots/settings.png" alt="NotchFlow Settings Window" width="680" />
</p>

---

## Quick Start (For New Users)

1. **Download the executable**:
   Go to the [**Releases page**](https://github.com/parth1853/NotchFlow/releases) and download `NotchFlow.exe`.
2. **Run it**:
   Place `NotchFlow.exe` in a folder you want to keep (for example `C:\Tools\NotchFlow\NotchFlow.exe`) and double-click it to launch.
   > **Note on Windows SmartScreen**: Because this standalone binary is not commercially code-signed, Windows Defender SmartScreen may show *"Windows protected your PC"* on the first launch. Click **More info** → **Run anyway** if you choose to run it.
3. **Look at the top-center of your main monitor**:
   The pill appears immediately showing the clock (or your active media/timer). Outside the pill area, mouse clicks pass transparently through to windows underneath.
4. **Open Settings or Quit**:
   - **Double-click** the collapsed island pill, click the **Settings gear** in the expanded header bar, or right-click the tray icon → **Settings…**.
   - Click the **Power/Quit** button in the top-right corner of the expanded island, use **Quit App** in Settings, or right-click the **Tray icon → Exit** to exit cleanly.
5. **Run at Windows startup (optional)**:
   Right-click the **NotchFlow** tray icon and check **Start with Windows** (or enable it under **System** in Settings).

---

## How to Use NotchFlow

### Mouse, Touchpad & Keyboard Controls

| Action | Control |
| :--- | :--- |
| **Expand the island** | Hover over the pill *(if Expand on hover is enabled)* or **Left-click** the pill |
| **Collapse the island** | Move the cursor away, **Right-click** the pill, or press `Esc` |
| **Switch expanded pages** | Click tabs/dots at the top, or **Scroll wheel / Touchpad swipe** over the expanded header/non-scrolling area |
| **Open Settings** | **Double-click** the pill, click the **gear icon** (`⚙`) when expanded, or right-click the **Tray icon → Settings…** |
| **Hide / Show manually** | Press `Ctrl + Alt + I` *(customizable in Settings → Hotkeys)* or use **Tray icon → Hide island** |
| **Auto-hide idle peek** | Enable **Auto-hide idle pill** in **Settings → Animation** — idle pill tucks away after your delay and pops back out when hovering the top-center screen edge |
| **Quit the app** | Click the **Power icon** in the top-right of the expanded island, **Quit App** in Settings, or **Tray icon → Exit** |
| **Stash files on the shelf** | Drag any file(s) from File Explorer and **drop directly onto the island** |
| **Drag files back out** | Open the **Shelf** page and click-drag any item (> 6 px) out to another app or Explorer |
| **Seek media / Change volume** | Click or drag the timeline bar or volume bar on the **Home** page |
| **Open playing media app** | Click the album art on the **Home** page *(or collapsed Media pill if enabled in Settings)* |

---

## Features

### Shape, Physics & Visual Materials

- **High-Precision 120 Hz / Spring Physics (`timeBeginPeriod(1)`)**: Smooth damped-spring interpolation across width, height, corner radius, capsule-to-expanded content transitions, and Dynamic Island ↔ Notch morphs, plus 1-click Animation Presets (`Apple Spring`, `Bouncy`, `Snappy`, `Silk`).
- **Crisp Direct2D Vector Icons**: Built-in DPI-scaled vector icon geometry (no missing external icon-font dependencies) with toggleable **Colorful Vector Icons**.
- **Two Modes**:
  - **Dynamic Island**: Floating capsule centered below the top screen edge.
  - **Notch**: Seamless top-edge notch with flared bezier shoulders.
- **Three Surface Styles**: **Material Tonal** *(elevated dark tonal cards & surface)*, **Classic Black**, and **Frosted Edge** *(specular rim & accent outline)*.
- **Three Materials & Four Glass Engines**:
  - **Opaque**: Solid tonal or classic black backdrop.
  - **Translucent**: Configurable dark transparency.
  - **Liquid Glass**: Supports **GPU** (`DwmpCreateSharedThumbnailVisual` + `IDCompositionGaussianBlurEffect` with hard edge clamping), zero-overhead **Wallpaper Cache** *(blurs your wallpaper once into GPU texture cache)*, and DPI-aware **Screen Capture** fallback.
- **Bottom Time Capsule Morph & Auto-Hide Peek**: Keeps a sleek Time Capsule strip anchored at the bottom of the expanded view during transitions, and optionally auto-hides the idle clock pill until you hover the top-center screen edge.
- **Adaptive Background**: Automatically softens pill opacity when resting over the desktop wallpaper and returns to full contrast when an application window moves behind it (`SetWinEventHook`).
- **Deep Customization**: Adjustable scale (`0.70x`–`1.40x`), expanded width (`380`–`500 px`), corner roundness, outline width/opacity, shadow strength, glass blur/tint/shine, toggleable Gradient Accents, 12 curated accent swatches + custom `#RRGGBB` hex input + Wallpaper / Media App / Auto / Monochrome accent sources, and 4 font choices.

### Collapsed Live Activities & System Alerts

- **Clock Pill**: 12-hour / 24-hour / system format, optional seconds (with 1 Hz clock rollover wakeups for near-0% idle CPU), optional date, optional live weather temperature, and Minimal idle mode.
- **Media Pill**: Rounded album art (supports static images, animated GIFs, and experimental Apple Music motion artwork), track title, and a live 4-bar stereo Core Audio waveform equalizer.
- **Timer & Stopwatch Pills**: Live countdown / elapsed readout when running.
- **Second Activity Bubble**: When multiple activities run at once (for example, Media playing while a Timer runs), a secondary circular bubble appears next to the main pill.
- **Camera & Microphone Privacy Dot**: Shows a glowing green dot (camera active) or orange dot (microphone active) next to the island, plus the active app name inside the expanded bar.
- **System OSD & Transient Banners**:
  - **Volume & Brightness OSD**: Replaces or supplements default Windows flyouts (optional low-level keyboard hook suppresses the native Windows volume HUD).
  - **Battery Alerts**: Plugged in, unplugged, low (`<= 20%`), and critical (`<= 10%`) battery alerts.
  - **Device Connect / Disconnect**: Audio headsets, mice, keyboards, controllers, monitors, cameras, storage devices, plus Bluetooth battery percentage when reported.
  - **Keyboard & Clipboard**: Caps Lock / Num Lock toggles, Copy preview banners, and Paste notifications.
  - **System Status & Focus**: Microphone mute/unmute, Battery Saver, Wi-Fi / Offline / VPN changes, Focus Assist / Do Not Disturb toggles, and upcoming Calendar reminders.
  - **Notification Mirroring**: Live toast mirroring *(requires Windows package identity — see below)*.

### 9 Expanded Pages

1. **Home**: Now-playing artwork card, title/artist, interactive seek scrubber, Prev / Play-Pause / Next controls, master volume slider, quick Timer presets (`1m`, `5m`, `10m`, `+1m`, Pause, Cancel), and Stopwatch controls.
2. **Alerts (Notifications)**: Scrollable feed of Windows notifications with per-item dismiss and Clear All.
   > *Note*: Windows restricts `UserNotificationListener` and Windows `AppointmentStore` access to apps with a package identity. Without sparse package registration, URL-based `.ics` / `webcal://` calendars still work out of the box, while OS notification mirroring will prompt for package identity setup.
3. **Calendar**: Upcoming 7-day agenda supporting multiple `.ics` / `webcal://` calendar feeds (with `RRULE` recurrence expansion) plus optional Windows Calendar, highlighted `"Now"` badges, and clickable meeting **Join** links.
4. **To-Do**: Inline task entry (`Enter` to add), completion toggles, item deletion, and Clear Done — saved locally.
5. **Notes**: Multiline scratchpad with live character count, automatic debounced saving, and one-click Copy.
6. **Shelf**: Persistent OLE drag-and-drop file stash; drop files onto any state of the island to stash them and drag them back out to any target application (optionally auto-removing after drag).
7. **Weather**: Live temperature, feels-like, hourly forecast strip, and multi-day outlook powered by **Open-Meteo** & **Nominatim**, using either Windows Geolocation or manual city search (`°C` / `°F` / Auto).
8. **Apps**: Quick-launch grid of up to 16 pinned installed apps (`shell:AppsFolder`) with reorderable order and configurable icon size.
9. **Wallpaper**: Live integration with **Wallpaper Engine** — displays the active wallpaper preview and title, extracts accent colors for theme sync, and lets you Pause/Resume or Mute/Unmute (plus optional auto-mute while media is playing).

### Live 19-Section Settings Window

All changes apply live in real time across 19 categorized sections:
**Appearance** · **Adaptive Background** · **Colors** · **Text & Clock** · **Animation** · **Notifications** · **Privacy** · **File Shelf** · **Calendar** · **Weather** · **Media** · **Activities** · **Quick Apps** · **Alerts** · **Hotkeys** · **Position** · **System** · **Updates** · **About**.

---

## Command-Line Flags

- `--settings` — Launches NotchFlow and opens the Settings window immediately (or focuses the Settings window if an instance is already running).
- `--probe-gpu-blur` — Probes DirectComposition Liquid Glass support and exits (`0` = active with backdrop layers, `2` = DirectComposition initialized with 0 intersecting layers, `1` = GPU blur unavailable).
- `--dump-screenshots <dir>` — Renders showcase PNGs of collapsed, expanded, and Settings surfaces into `<dir>` via Direct2D/WIC and exits.
- `--dump-demo-frames <dir>` — Renders 30fps Direct2D showcase PNG sequences into `<dir>/showcase` and `<dir>/morph` and exits.

---

## Configuration & Local Data

NotchFlow stores all settings and local data cleanly inside your user profile *(compatible with existing D-Island settings)*:

- **Settings**: `%AppData%\DIsland\settings.json` *(auto-migrates settings from older D-Island releases)*
- **Error Log**: `%AppData%\DIsland\error.log`
- **Notes & To-Do items**: `%LocalAppData%\DIsland\notes.json`
- **File Shelf paths**: `%LocalAppData%\DIsland\shelf.json`

For full details on network requests (Weather, Apple Music motion artwork, optional Update checks), see [PRIVACY.txt](PRIVACY.txt).

---

## Building from Source

### Prerequisites
- **Windows 10 (19041+)** or **Windows 11** (`x86_64-pc-windows-msvc`)
- **Rust toolchain** (`rustup` stable MSVC)
- **Visual Studio 2022 Build Tools** (MSVC v143+ linker & Windows 10/11 SDK)

### Build & Run
```powershell
git clone https://github.com/parth1853/NotchFlow.git
cd NotchFlow

# Run unit tests
cargo test

# Build optimized release binary (~1.3 MB)
cargo build --release

# Launch
.\target\release\NotchFlow.exe
```

---

## License & Attribution

- **Based on D-Island by h7 (ibuildrigs)** — https://github.com/H7gamer/d-island
- Licensed under the **D-Island License 1.0**. See [LICENSE.txt](LICENSE.txt), [NOTICE.txt](NOTICE.txt), [PRIVACY.txt](PRIVACY.txt), and [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).
