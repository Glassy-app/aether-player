# Building Aether Player

## Prerequisites

* Rust stable (1.77+) with the `x86_64-pc-windows-gnu` target:
  `rustup target add x86_64-pc-windows-gnu`
* A mingw-w64 toolchain for the GNU target. Either of:
  * **llvm-mingw** (recommended): extract the release for your host into
    `toolchain/llvm-mingw` next to this README, then run
    `./scripts/fix_llvm_mingw_gcc.sh` once. Newer llvm-mingw releases ship a
    broken thin-archive `libgcc.a`/`libgcc_eh.a`; the script replaces them
    with merged archives of `libclang_rt.builtins-x86_64.a` + `libunwind.a`.
  * Any mingw-w64 GCC ≥ 10 on `PATH`.

The linker for `x86_64-pc-windows-gnu` is resolved via `.cargo/config.toml`
(`x86_64-w64-mingw32-g++`, found on PATH); `scripts/build.ps1` overrides it
with an absolute path on Windows hosts. `x86_64-w64-mingw32-dlltool`,
`ar` and `as` must also be on PATH (they are called by rustc).
* Windows: nothing else. The libmpv import library and DLL are vendored under
  `third_party/mpv/x86_64-pc-windows/` (official mpv v0.42.0 release).

## Linux development build (audio-only, no GUI surface)

The UI runs but the native video surface is Windows-only; development on
Linux verifies the engine and UI logic headlessly:

```bash
# libmpv must be findable: install libmpv-dev or set
export AETHER_MPV_LIB_DIR=/path/to/dir-containing-libmpv.so
cargo build --release
cargo run -p aether-engine --example engine_probe -- /path/to/video.mkv
```

The headless engine probe (`engine_probe`) verifies real decode, seek, tracks,
properties and EQ against the real libmpv — no GUI required. The stability
probe attacks the crash class reported for 1.0 (corrupt files, 20 rapid
open/replace cycles, external tracks on live playback, stop→idle, shutdown
while playing):

```bash
# fixture generation (ffmpeg) + both probes
cargo run -p aether-engine --example engine_probe    -- raw_video.yuv raw_audio.pcm
cargo run -p aether-engine --example stability_probe -- raw_video.yuv garbage.bin ext.mp3 subs.srt
```

UI visual QA is done with the preview harness in the development workspace
(`scripts/ui-preview/`): it compiles the real `ui/*.slint` files, fakes state
per mode (`home`, `player`, `panel-*`, `thumb`) and renders screenshots under
Xvfb — no mock data ships inside the application itself.

## Windows release build (PowerShell)

```powershell
./scripts/build.ps1            # release exe + dist/AetherPlayer (portable layout)
./scripts/build.ps1 -Zip       # + dist/AetherPlayer-Portable.zip
./scripts/build.ps1 -Installer # + installer/Output/AetherPlayer_Setup.exe (needs Inno Setup 6)
```

The script:

1. builds `--release --target x86_64-pc-windows-gnu` (static CRT),
2. copies `AetherPlayer.exe`, `libmpv-2.dll` and license files into
   `dist/AetherPlayer/`,
3. optionally zips the folder and runs Inno Setup (`installer/aether-player.iss`).

Expected outputs (required by the spec):

```
dist/AetherPlayer/AetherPlayer.exe
dist/AetherPlayer-Portable.zip
installer/Output/AetherPlayer_Setup.exe
```

## Smoke test on Windows

1. `dist/AetherPlayer/AetherPlayer.exe` — launches to the **home screen**
   (brand, Open Video, drop hint, continue-watching cards; no terminal
   window; no white/black rectangle).
2. Drag a video onto the window or click *Open Video* — the surface appears
   and the video renders into it with hardware decoding (check the TAB
   overlay: the Performance section shows the active decoder).
3. Hover the timeline — a preview card (frame + timestamp) swaps into the
   island's left side. Open each panel from the island icons. Stop returns
   to the home screen with the file added to Continue Watching.
