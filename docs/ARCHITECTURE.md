# Aether Player — Architecture & Feasibility Report

*Phase 0/1 investigation results, verified in this development environment
before any application code was written.*

## 1. Feasibility investigation (what was actually verified)

| Question | Result | Evidence |
| --- | --- | --- |
| Does Slint expose a native window handle for Win32 embedding? | **Yes** | Slint 1.19.1 `slint::Window::window_handle()` behind the `raw-window-handle-06` feature → `raw_window_handle 0.6` → `Win32WindowHandle.hwnd` (docs.rs, compiled and exercised in this workspace) |
| Is there a maintained Rust libmpv binding? | **Yes** | `libmpv2` 7.0.1 + `libmpv2-sys` 4.0.1: *pregenerated* client-API 2.2 bindings (no bindgen at build time), `Mpv` is `Send + Sync` (mpv client API is thread-safe), simple `set_property` / `command` / `wait_event` surface. Requires mpv ≥ 0.35 |
| Can we link against a *real* Windows libmpv? | **Yes** | Official mpv **v0.42.0** GitHub release ships `libmpv-v0.42.0-x86_64-w64-mingw32-gpl.zip` containing `libmpv-2.dll` (PE32+ x86-64, verified) + `libmpv.dll.a` (GCC/COFF import library). Vendored under `third_party/mpv/x86_64-pc-windows/`; linked via a build-script search path — no pkg-config needed |
| Does mpv support embedding into a foreign HWND? | **Yes** | `--wid` option (verified present in mpv 0.40/0.42). With `wid`, mpv creates its own D3D11 swapchain and renders *directly* into the child window: GPU path, zero frame copies |
| Does mpv render + decode headlessly for tests? | **Yes** | `vo=null` decode pipeline exercised on Linux against Debian libmpv 0.40 (real decode, seek, track queries) — see `crates/aether-engine/examples/engine_probe.rs` |
| Thumbnails without touching playback? | **Yes** | `vo=image` VO verified present (`--vo=help`); a *second* idle mpv handle decodes one frame per request to a PNG; disk-cached; handle destroyed after idle timeout |
| Subtitle features required by the spec? | **Yes** | mpv 0.40/0.42 verified options: `--secondary-sid`, `--secondary-sub-delay`, `--secondary-sub-pos`, `--sub-pos`, `--sub-color/border-size/back-color`, `sub-add` command with select/auto flags; RTL/Persian shaping is libass+HarfBuzz inside mpv |
| Video adjustment features? | **Yes** | `brightness/contrast/saturation/gamma/hue` (−100..100), `--sharpen`, `video-zoom`, `video-pan-x/y`, `video-aspect-override`, `video-rotate`, `deinterlace` — all runtime-settable properties. Color temperature & noise reduction implemented via labeled `vf lavfi` filters (`colorbalance`, `hqdn3d`) with graceful failure when a build lacks them |
| Window management (topmost, PiP, fullscreen)? | **Yes** | Win32: `SetWindowPos(HWND_TOPMOST)`, style stripping for borderless PiP, winit fullscreen for borderless fullscreen — all standard, no Slint hacks needed |
| Drag & drop? | **Yes** | `DragAcceptFiles` + `WM_DROPFILES` via `SetWindowSubclass` on the Slint (winit) top-level HWND — independent of Slint internals |
| Cross-compilation from Linux? | **Yes** | `x86_64-pc-windows-gnu` + **llvm-mingw** (clang 23 toolchain); validated end-to-end in this workspace |

### Rejected alternatives

1. **mpv render-API into a Slint texture** (`render_gl.h`): stable Slint has no
   public external-texture/frame-callback API, so every frame would need a CPU
   round-trip through a buffer — unacceptable for a performance target.
2. **FFmpeg decode + wgpu/Slint compositing**: re-implementing a full playback
   engine (A/V sync, subtitles via libass, hardware decode) — the exact thing
   mpv already provides, with far more risk.
3. **Transparent Slint window over the video HWND**: layered windows with
   per-pixel alpha cannot contain ordinary children; fights DWM composition,
   and Slint popups live inside the same surface. Chosen design avoids the
   z-order fight entirely (see below).

## 2. Rendering architecture (the chosen one)

```
┌────────────────────────────────────────────────────────┐
│ Slint / winit top-level HWND (dark titlebar, Win11)    │
│ ┌────────────────────────────────────────────────────┐ │
│ │  AetherVideoSurface (WS_CHILD, native HWND)        │ │
│ │  ← mpv renders here via wid= (D3D11, GPU)          │ │
│ │     • mouse forwarded by our WndProc               │ │
│ │     • cursor auto-hide handled natively            │ │
│ └────────────────────────────────────────────────────┘ │
│ ┌────────────────────────────────────────────────────┐ │
│ │  Slint control bar / panels (glass, crisp text)    │ │
│ │  Layout reserves this strip: video surface resizes │ │
│ └────────────────────────────────────────────────────┘ │
└────────────────────────────────────────────────────────┘
```

* The application computes the video surface rect (client area minus the
  96 px control strip and any open right-side panel) and `SetWindowPos` the
  child HWND on size/DPI changes. Panels therefore **never** overlap the
  video: no layered windows, no alpha hacks, UI text is always crisp and
  clickable.
* **Surface visibility follows playback state.** With no file loaded the
  child HWND is `ShowWindow(SW_HIDE)`-ed so the Slint home screen is fully
  visible; on `FileLoaded` it is shown again. (`VideoSurface::hide/show`,
  driven by `EngineEvent::Idle` / `FileLoaded`.)
* In fullscreen the same rule applies: opening a panel shrinks the video area
  (like a docked sheet); with no panel open and idle input the control island
  auto-hides and the video takes the whole screen. Transient feedback (seek
  deltas, volume, delays, file title) is drawn by mpv's OSD (`show-text`) —
  engine-rendered, zero UI cost.
* **Geometry contract** mirrored between Rust (`app.rs` consts) and Slint
  (`main.slint`): strip = 96 px, playlist/info/audio/sub/enhance panels =
  380 px, settings = 480 px. The video surface rect is
  `(0, 0, W - panel, H - strip)` in physical pixels; the strip is shown iff
  `has_file && controls_visible && !pip` — the exact same predicate the UI
  uses for `bar-shown`.
* Input: the child HWND gets mouse events; its WndProc queues
  `SurfaceAction`s (double-click, wheel, right-click, move) which the UI loop
  maps through the user's shortcut settings.

This is the same architecture proven by native mpv front-ends (MPC-HC-style
embedding) and it keeps every heavy pixel operation on the GPU.

## 3. Threading model

| Thread | Role |
| --- | --- |
| Slint UI thread | Event loop, all UI updates, Win32 surface ownership |
| mpv core + render threads | Created by libmpv internally (hardware decode when available) |
| `aether-mpv-events` | `mpv_wait_event` loop → `EngineEvent` channel → UI tick drains it (30 ms) |
| `aether-thumbs` | Second mpv handle, `vo=image` frame grabs, destroyed after idle |

No polling loops beyond the single 30 ms UI tick (which does at most: drain a
channel, read one `time-pos` property, compare a rect). No frame copies; no
spinlocks; no per-frame allocations.

## 4. Module map (Cargo workspace)

| Crate | Responsibility |
| --- | --- |
| `aether-core` | Settings (TOML), history/resume (JSON), events, types, paths (portable-mode aware) |
| `aether-engine` | libmpv wrapper: playback, tracks, sync, EQ/filters, chapters, A-B loop, screenshots, playlist, info queries, thumbnail subsystem |
| `aether-platform` | Win32: video surface HWND, dark titlebar/accent border, topmost/PiP, drag & drop, DPI, single-instance |
| `aether-player` | Slint UI + glue: layout, shortcut dispatcher, settings center, panels |

SQLite is intentionally **not** used: the persistent data (settings + a bounded
JSON history) is tiny and human-debuggable; the requirement said "SQLite only
where necessary".

## 5. Performance budget (target: i3-12100 / UHD 730)

* Hardware decoding (`hwdec=auto-safe`) with automatic software fallback;
  current decoder + dropped-frame counters surfaced in the TAB overlay.
* Idle RAM target < 120 MB (mpv idle core ≈ 60 MB, Slint GL surface, UI).
* Thumbnail cache: 2 s bucket grid, disk-based, 256 MB cap (configurable),
  second decoder destroyed after 1.5 s idle.
* `quality_profile` setting maps to mpv builtin profiles (`fast` / default /
  `high-quality`) so low-end machines get a one-click light path.
* UI: single glass layer (no nested blurs), femtovg renderer, animations only
  on opacity/position of small panels.

## 6. Known technical limitations (honest list)

1. **No UI floating *over* the video** in fullscreen (panels dock and shrink
   the video rect instead). This is the price of the rock-solid child-HWND
   architecture; it also matches native players like MPC-HC.
2. **Secondary subtitles** render at the top of the video with mpv's secondary
   style; per-track independent *styling* beyond position/delay is limited by
   mpv (one primary style set + `secondary-sub-pos`/`secondary-sub-delay`).
3. **AI upscaling** is out of scope for the default build: mpv's `gpu-next`
   (libplacebo) already ships high-quality GPU scaling/sharpening; a separate
   optional module (e.g. ONNX Runtime + Real-ESRGAN) is documented as a future
   plugin and is deliberately not wired into the playback path.
4. **HDR**: metadata is displayed; tone mapping depends on mpv/libplacebo
   capabilities and the display. No custom HDR pipeline is implemented.
