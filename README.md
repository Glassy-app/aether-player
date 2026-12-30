# Aether Player

A premium, performance-first media player for Windows 10/11, built with
**Rust + Slint + libmpv**, wrapped in a Liquid-Glass-inspired dark UI.

```
Rust 1.77+  ·  Slint 1.19  ·  libmpv (mpv v0.42.0 client API 2.2)  ·  Win32 integration
```

## What it is

Aether Player embeds the real mpv engine (hardware decode, libass subtitles,
libplacebo rendering) behind a native Windows desktop UI. Video is rendered
by mpv directly into a native child window (D3D11, zero frame copies); the
Slint UI draws the control bar and panels around it. All playback features
are driven by the engine — there are no simulated controls anywhere.

* **Engine**: full track management, external subs/audio, multi-subtitle,
  sync control, EQ & filters, chapters, A-B repeat, screenshots, playlist,
  hover thumbnails, live hardware-decode status.
* **UI**: Liquid Glass control bar, playlist / audio / subtitle / enhancement
  panels, Settings Center, media info overlay (TAB), keyboard shortcuts,
  dark/light themes with accent colors.
* **Windows**: dark titlebar + Win11 accent border, drag & drop, native file
  dialogs, PiP, always-on-top, borderless fullscreen, DPI awareness,
  portable mode, installer, single-instance guard.

## Layout

```
crates/
  aether-core      settings (TOML) · history (JSON) · events · types · paths
  aether-engine    libmpv wrapper · thumbnails (second mpv handle + disk cache)
  aether-platform  Win32 video surface · chrome · PiP · drag&drop · DPI
  aether-player    Slint UI + application glue
ui/                Slint sources
third_party/mpv/   vendored official libmpv import lib + DLL
scripts/           build.ps1 (PowerShell) · dev scripts
installer/         Inno Setup script
docs/              ARCHITECTURE · BUILDING · FEATURES · LIMITATIONS
```

## Build (Windows)

```powershell
# one-time: rustup target add x86_64-pc-windows-gnu
#           put llvm-mingw in .\toolchain\llvm-mingw (or a mingw GCC on PATH)
./scripts/build.ps1            # -> dist/AetherPlayer/AetherPlayer.exe
./scripts/build.ps1 -Zip       # -> dist/AetherPlayer-Portable.zip
./scripts/build.ps1 -Installer # -> installer/Output/AetherPlayer_Setup.exe
```

See [docs/BUILDING.md](docs/BUILDING.md) for prerequisites, Linux development
builds and the headless engine probe.

## Run

Double-click `dist/AetherPlayer/AetherPlayer.exe`. Drop a video file onto the
window, or press *Open*. Hover the seek bar for thumbnails, press `TAB` for
the media info overlay, right-click the video to play/pause, double-click for
fullscreen.

## Documentation

| Document | Content |
| --- | --- |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Feasibility study, rendering architecture, threading model, performance budget |
| [docs/BUILDING.md](docs/BUILDING.md) | Build instructions (Windows + Linux dev) |
| [docs/FEATURES.md](docs/FEATURES.md) | Complete feature list with keyboard shortcuts |
| [docs/LIMITATIONS.md](docs/LIMITATIONS.md) | Honest known limitations |

## License

Application code: MIT. The bundled `libmpv-2.dll` is built by the mpv project
(GPL; license file included next to the DLL).
