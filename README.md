# Disland Rust

A fast, lightweight, native Windows 10/11 Dynamic Island overlay rewritten in **Rust + Win32 + Direct2D + DirectWrite + DirectComposition**.

Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island

[![Latest Release](https://img.shields.io/github/v/release/parth1853/d-island-rust)](https://github.com/parth1853/d-island-rust/releases)
[![License](https://img.shields.io/badge/license-D--Island%201.0-blue)](LICENSE.txt)

---

## Table of Contents

- [Quick Start (For New Users)](#quick-start-for-new-users)
- [How to Use Disland Rust](#how-to-use-disland-rust)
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

## Quick Start (For New Users)

1. **Download the executable**:
   Go to the [**Releases page**](https://github.com/parth1853/d-island-rust/releases) and download `disland-rust.exe`.
2. **Run it**:
   Place `disland-rust.exe` in a folder you want to keep (for example `C:\Tools\DislandRust\disland-rust.exe`) and double-click it to launch.
   > **Note on Windows SmartScreen**: Because this standalone binary is not commercially code-signed, Windows Defender SmartScreen may show *"Windows protected your PC"* on the first launch. Click **More info** → **Run anyway** if you choose to run it.
3. **Look at the top-center of your main monitor**:
   The pill appears immediately showing the clock (or your active media/timer). Outside the pill area, mouse clicks pass transparently through to windows underneath.
4. **Open Settings**:
   - **Double-click** the collapsed island pill, **or**
   - Click the **Settings gear** (`⚙`) in the top-right corner of the expanded island, **or**
   - Right-click the **Disland Rust** pill icon in the Windows system tray (near your taskbar clock) and click **Settings…**
5. **Run at Windows startup (optional)**:
   Right-click the **Disland Rust** tray icon and check **Start with Windows** (or enable it under **System** in Settings).

---

## How to Use Disland Rust

### Mouse, Touchpad & Keyboard Controls

| Action | Control |
| :--- | :--- |
| **Expand the island** | Hover over the pill *(if Expand on hover is enabled)* or **Left-click** the pill |
| **Collapse the island** | Move the cursor away, **Right-click** the pill, or press `Esc` |
| **Switch expanded pages** | Click tabs/dots at the top, or **Scroll wheel / Touchpad swipe** over the expanded header/non-scrolling area |
| **Open Settings** | **Double-click** the pill, click the **gear icon** (`⚙`) when expanded, or right-click the **Tray icon → Settings…** |
| **Hide / Show the island** | Press `Ctrl + Alt + I` *(customizable in Settings → Hotkeys)* or use the **Tray icon → Hide island** |
| **Stash files on the shelf** | Drag any file(s) from File Explorer and **drop directly onto the island** |
| **Drag files back out** | Open the **Shelf** page and click-drag any item (> 6 px) out to another app or Explorer |
| **Seek media / Change volume** | Click or drag the timeline bar or volume bar on the **Home** page |
| **Open playing media app** | Click the album art on the **Home** page *(or collapsed Media pill if enabled in Settings)* |

---

## Features

### Shape, Physics & Visual Materials

- **240 Hz Sub-stepped 4-Spring Physics**: Smooth damped-spring interpolation across width, height, corner radius, and Dynamic Island ↔ Notch morphs.
- **Two Modes**:
  - **Dynamic Island**: Floating capsule centered below the top screen edge.
  - **Notch**: Seamless top-edge notch with flared bezier shoulders.
- **Three Materials**:
  - **Opaque**: Crisp solid black backdrop.
  - **Translucent**: Configurable dark transparency.
  - **Liquid Glass**: Real-time GPU backdrop blur using DirectComposition (`DwmpCreateSharedThumbnailVisual` + `IDCompositionGaussianBlurEffect`), with automatic `BitBlt` Screen Capture fallback and crash-recovery probe.
- **Adaptive Background**: Automatically softens pill opacity when resting over the desktop wallpaper and returns to full contrast when an application window moves behind it (`SetWinEventHook`).
- **Customization**: Adjustable scale (`0.70x`–`1.40x`), corner roundness, outline width/opacity, shadow strength, glass blur/tint/shine, custom accent color picker (Auto / Wallpaper / Media App / Custom swatches / Monochrome), and 4 font choices (`Segoe UI Variable Text`, `Segoe UI`, `Bahnschrift`, `Cascadia Mono`).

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

- `--settings` — Launches Disland Rust and opens the Settings window immediately (or focuses the Settings window if an instance is already running).
- `--probe-gpu-blur` — Probes DirectComposition Liquid Glass support and exits (`0` = active with backdrop layers, `2` = DirectComposition initialized with 0 intersecting layers, `1` = GPU blur unavailable).

---

## Configuration & Local Data

Disland Rust stores all settings and local data cleanly inside your user profile:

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
git clone https://github.com/parth1853/d-island-rust.git
cd d-island-rust

# Run unit tests
cargo test

# Build optimized release binary (~1.3 MB)
cargo build --release

# Launch
.\target\release\disland-rust.exe
```

---

## License & Attribution

- **Based on D-Island by h7 (ibuildrigs)** — https://github.com/H7gamer/d-island
- Licensed under the **D-Island License 1.0**. See [LICENSE.txt](LICENSE.txt), [NOTICE.txt](NOTICE.txt), [PRIVACY.txt](PRIVACY.txt), and [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).
