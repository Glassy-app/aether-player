# Feature List

All features are wired to the real media engine; nothing is simulated.

## Playback
- Play / pause / stop, previous / next file (mpv playlist)
- Adjustable speed 0.01–100×, reset to 1×
- Frame-by-frame forward / backward (`.` / `,`)
- Forward / backward seek (5 s / 30 s, configurable)
- Timeline seek bar with hover thumbnail preview + timestamp
- Chapter navigation (prev / next chapter, chapter list)
- Loop file, loop playlist, A-B repeat (G/H set, Ctrl+G clear)
- Resume playback (per-file position, auto-resume ≥ 30 s, skipped at ≥ 95 %)
- Playlist: open files/folders, drag & drop, shuffle, remove entries,
  replay current entry, gapless mpv-native playlist
- Screenshots (with or without subtitles) to the configured folder
- Picture-in-Picture (P), always-on-top (T), borderless fullscreen (F)
- Aspect override, zoom, pan, rotation

## Audio
- Automatic detection of all audio tracks with language/codec/channel info
- Track switching without restart; external audio files (audio-add)
- Audio delay adjustment (independent of subtitles), keyboard shortcuts
- Volume 0–130 %, mute, volume wheel over video
- Audio output device selection (mpv `audio-device-list`)
- Optional loudness normalization (mpv loudnorm)

## Subtitles
- Embedded subtitle detection and selection (SRT/ASS/SSA/WebVTT/PGS…)
- Import external subtitle files, multiple simultaneously
- Multiple simultaneous subtitle display: primary + secondary slot
  (`secondary-sid`), separate position and delay for the secondary track
- Independent subtitle delay (primary and secondary)
- Font family, size, color, border color/size, background opacity,
  vertical position (0–150) — applied live via mpv/libass
- Right-to-left and Persian/Arabic text shaped correctly (libass+HarfBuzz)
- Per-track metadata in the audio/subtitle menus

## Video adjustments & enhancement
- Brightness / contrast / saturation / gamma / hue (−100..100, live)
- Sharpen (mpv `sharpen`)
- Color temperature via `colorbalance` (labeled filter, resettable)
- Noise reduction via `hqdn3d` (optional; disabled with a message if the
  engine build lacks lavfi filters)
- Zoom / pan / aspect / rotate / deinterlace
- Presets: Neutral, Vivid, Cinema, Night + custom (stored in settings)
- Reset button; live application during playback
- Quality profile selector (mpv builtin `fast` / default / `high-quality`)

## Information overlay (TAB)
- General: filename, container, duration, position, size
- Video: resolution, fps, codec, decoder, bitrate, pixel format, bit depth,
  color space / primaries / TRC, HDR flag, aspect
- Audio: per-track codec, channels, sample rate
- Subtitles: per-track codec/language, active tracks
- Performance: hwdec status, dropped frames (output + decoder), display fps

## Settings Center
Categories: General, Appearance, Playback, Audio, Subtitles, Video,
Performance, Shortcuts, Advanced.
- Dark/light theme, accent color, panel opacity, autohide controls
- Resume, screenshot format, recent-files limit
- hwdec mode, quality profile, thumbnail toggle + cache size
- Shortcut editor (remap any action), restore defaults
- Advanced: extra mpv options passed through at init; mpv log toggle
- All settings persist (portable-mode aware TOML)

## Windows integration
- Native video surface (child HWND) with GPU rendering by mpv
- Dark titlebar, Win11 accent border color matching the accent theme
- Drag & drop files (WM_DROPFILES), native open/save dialogs
- DPI-aware video surface positioning (per-monitor)
- Single-instance guard, portable mode (`portable-data` folder)
- Inno Setup installer with optional file associations
