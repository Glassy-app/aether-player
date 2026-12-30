# Aether Player 1.1 — UI rebuild & stability report

Full changelog for the "complete redesign from scratch" pass. Every item was
verified in this workspace (headless libmpv pipeline on Linux + rendered UI
screenshots under Xvfb + Windows x64 cross-build). Windows-only runtime
behaviors (HWND embedding, DWM, drag & drop) were verified at the code level
and by the probes; they could not be executed in this Linux sandbox — see
LIMITATIONS.

## 1. Invisible-overlay bugs (root cause found)

The native video surface is a real Win32 child HWND. Win32 always paints a
child window **on top of** its parent's client area, so any Slint element
overlapping the video surface rectangle was silently hidden behind the video.

Bugs this caused in 1.0 (all fixed by redesigning geometry):

| Bug in 1.0 | Root cause | Fix in 1.1 |
| --- | --- | --- |
| Seek-bar hover thumbnails never appeared | thumbnail popup was positioned above the bar → inside the video surface rect | preview frame + timestamp now render **inside** the control island, swapping the transport cluster while seeking |
| Status/error toasts never appeared | toast was positioned just above the bar → inside the video rect | toasts render in the island caption lane (player view) or top-center (home view) |
| Fullscreen title chip never appeared | chip drew inside the video rect | removed; the file title is shown via mpv OSD (`show-text`) on load, which renders inside the video itself |
| White rectangle when idle (original report) | surface visible with no file; nothing else drawn | surface is **hidden** whenever no file is loaded; the home screen is fully visible; Idle/FileLoaded toggle `VideoSurface::hide()/show()` |

## 2. Complete UI rebuild (from scratch, per user instruction)

* **Design system 2.0** (`glass.slint`): cinematic palette (`#080A0F` stage,
  hairline glass surfaces, one configurable accent), light-theme variants
  preserved, SectionLabel micro-caps, new Toggle/Slider/PillButton.
* **Icon set**: 34 vector glyphs drawn on a single 24-grid with a constant
  1.8 stroke — play/pause/stop/prev/next, folder, volume/mute, subtitle CC,
  camera, PiP, fullscreen, info, close, chevrons, check, trash, shuffle,
  keyboard, frame-step, music note, sparkles (enhance), pin, loop, playlist,
  home, film, drop, clock, gauge, gear, brand logo. No emoji, no Unicode
  symbols, no hand-drawn inconsistencies.
* **Home screen** (new): minimal nav rail (logo, home, settings), brand mark
  with ambient accent glow, large "Open Video" CTA + "Open Folder",
  drag-&-drop hint card, **Continue Watching** cards with per-file progress
  bars (backed by the existing history store), keyboard-hints footer.
* **Control island** (new): floating glass panel in a reserved 96 px strip —
  transport cluster (accent play/pause), full-width timeline with buffered
  indicator + A-B region + hover-grown track/handle, in-island seek preview,
  volume cluster, panel toggles, screenshot/PiP/fullscreen; adaptive hiding
  of secondary controls below ~1000 px width.
* **Panels** (rebuild, right-docked): Playlist now includes **Playback
  Tools** (A-B loop, frame step, chapters, always-on-top, loop file, loop
  playlist); Audio, Subtitles, Media Info, Enhancement Studio restyled with
  section labels and hover states. All callbacks identical to 1.0 — no
  feature was removed.
* **Settings center** (rebuild): category nav with icons (10 pages), accent
  bar section headers, elegant toggles/sliders/combos; panel widened to
  480 px. About page updated to 1.1.
* **Typography/spacing pass**: consistent type scale (40/15/13/12/11.5/10.5),
  hairline borders, 12–16 px radii, hover states with 100–150 ms animations.

## 3. Stability work

* Ran the pre-existing `engine_probe` (10/10 PASS) against the real libmpv
  pipeline: duration, tracks, playback advance, seek, EQ round-trip,
  speed/volume, media info, playlist ops, audio load + track select.
* **New `stability_probe` (7/7 PASS)** targeting the reported crash class:
  1. garbage/corrupt file → graceful `EndFile{error}` event, no panic
  2. 20 rapid open/replace cycles in 1.6 s → no stall, engine responsive
  3. good file load + play
  4. external audio + external subtitle added on live playback
  5. repeated track switching rounds
  6. stop → Idle transition
  7. shutdown while playing
* Audited the UI-thread tick: engine/surface access is lock-scoped, never
  held across Slint calls; event pump drains without blocking.
* Removed a per-second `Box::leak` in the media-info push (leaked two heap
  strings every second while the info panel was open).
* A-B loop region now actually reaches the timeline (was never wired in 1.0).
* Recents model refreshes on FileLoaded/Idle so home cards stay current.
* Console subsystem replaced with `windows_subsystem = "windows"` in release
  builds (no terminal flash).

## 4. Build fixes

* Vendored fresh `libmpv-2.dll` + `libmpv.dll.a` (mpv dev build 2026-12-10).
* llvm-mingw: repaired broken thin-archive `libgcc.a`/`libgcc_eh.a` by
  merging `libclang_rt.builtins-x86_64.a` + `libunwind.a` into real archives.
* Added `.cargo/config.toml` (linker name) and documented the exact
  PATH/toolchain steps in `docs/BUILDING.md`.
* GUI subsystem verified in the PE header (subsystem = 2), imports verified
  (libmpv-2.dll + system DLLs only).

## 5. Known limitations (unchanged or new)

* Windows-only behaviors (video surface, DWM titlebar, drag & drop, PiP)
  cannot be executed inside this Linux sandbox; they compile, cross-link and
  follow the documented Win32 design. Real-hardware smoke testing on Windows
  remains the user's step (see download/CONTINUE.md).
* The control island occupies a reserved strip instead of overlaying the
  video. This is a deliberate consequence of the child-HWND embedding
  architecture (any Slint content over the surface is hidden by Win32
  z-order); overlaying would require the mpv render API + custom Slint
  renderer integration (see docs/ARCHITECTURE.md §Rejected alternatives).
* In fullscreen, showing the control island resizes the video surface once
  (mpv re-letters the picture). Hiding controls restores full-bleed video.
