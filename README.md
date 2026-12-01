# Disland Rust

A fast, low-memory native Windows 10/11 Dynamic Island overlay rewritten in **Rust + Win32 + Direct2D + DirectWrite + DirectComposition**.

Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island

Licensed under the **D-Island License 1.0** — see [LICENSE.txt](LICENSE.txt), [NOTICE.txt](NOTICE.txt), [PRIVACY.txt](PRIVACY.txt), and [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).

## Highlights

- **Zero CLR / WPF / WebView2 overhead**: Uses Direct3D 11 + Direct2D 1.1 + DirectWrite + DXGI Flip-Model SwapChains + DirectComposition (`WS_EX_NOREDIRECTIONBITMAP`) without per-frame CPU bitmap readback.
- **Idle CPU & low RAM**: Renders frames on demand during spring transitions, equalizers, active timers/stopwatches, animations, or text input.
- **Full Feature Parity**:
  - **240 Hz Sub-stepped 4-Spring Physics**: Smooth width, height, corner radius, and notch/pill morphing.
  - **Materials**: Opaque, Translucent, and Liquid Glass (DirectComposition `DwmpCreateSharedThumbnailVisual` + `IDCompositionGaussianBlurEffect` on GPU, with `BitBlt` Screen Capture fallback and crash-recovery probe).
  - **Adaptive Background**: Fades softly over the desktop via `SetWinEventHook` background detection and sharpens when app windows move behind the island.
  - **Collapsed Views**: Clock (with optional seconds, date, weather, minimal style), Media playback + animated/motion artwork + stereo audio waveform equalizer, Timer, Stopwatch, Volume/Brightness OSD, Battery alerts, Timer/Alarm ringing banner, Device/Lock/Focus/Clipboard/Status info banners, Notification banners, Second activity bubble, and Camera/Mic privacy dot.
  - **9 Expanded Pages**: Home (media transport & scrubber, timer presets, stopwatch, volume slider), Notifications, Calendar (ICS + RRULE + Windows Calendar), To-Do, Notes, File Shelf (OLE drag-and-drop in and out), Weather (Open-Meteo + Nominatim + Windows Geolocation), Quick Apps, and Wallpaper Engine controls.
  - **Live Settings Window**: Full 19-section Direct2D Settings UI (`--settings` or tray menu / gear icon).

## Building & Running

```powershell
cargo build --release
.\target\release\disland-rust.exe
```

Optional flags:
- `--settings` — Launch or bring up the live Settings window.
- `--probe-gpu-blur` — Probe DirectComposition Liquid Glass support and exit (`0` if backed layers succeeded, `2` if active without layers, `1` if unavailable).
