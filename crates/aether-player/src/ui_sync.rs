//! Pushing engine state and settings into the Slint UI (one direction:
//! Rust → UI). UI → Rust goes exclusively through callbacks in `app.rs`.

use slint::{Color, ComponentHandle, ModelRc, SharedString, VecModel};

use aether_core::config::Settings;
use aether_core::types::{MediaInfo, TrackInfo, TrackKind};

use crate::app::{Shared, ShortcutRowData};
use crate::{InfoRow, PlaylistRow, RecentRow, ShortcutRow, TrackRow};

// ----------------------------------------------------------------------
// Color parsing (no dependency on slint's parser quirks)
// ----------------------------------------------------------------------

pub fn parse_hex_color(s: &str) -> Color {
    let t = s.trim().trim_start_matches('#');
    let hex = |a: usize, b: usize| u8::from_str_radix(&t[a..b], 16).unwrap_or(0);
    match t.len() {
        6 => Color::from_rgb_u8(hex(0, 2), hex(2, 4), hex(4, 6)),
        8 => Color::from_argb_u8(hex(0, 2), hex(2, 4), hex(4, 6), hex(6, 8)),
        3 => {
            let r = hex(0, 1);
            Color::from_rgb_u8(r * 17, r * 17, r * 17)
        }
        _ => Color::from_rgb_u8(0x4F, 0xA3, 0xFF),
    }
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

// ----------------------------------------------------------------------
// Track / playlist / info models
// ----------------------------------------------------------------------

fn track_row(t: &TrackInfo, secondary_id: u64) -> TrackRow {
    TrackRow {
        id: t.id as i32,
        label: SharedString::from(t.display_label()),
        lang: SharedString::from(t.lang.clone()),
        codec: SharedString::from(t.codec.clone()),
        selected: t.is_selected,
        secondary: secondary_id > 0 && t.id as u64 == secondary_id,
        external: t.is_external,
    }
}

/// Rebuild the audio + subtitle track models from live engine data.
pub fn push_tracks(shared: &std::sync::Arc<Shared>) {
    let Some(ui) = shared.ui.upgrade() else { return };
    let engine_slot = shared.engine.lock().unwrap();
    let Some(engine) = engine_slot.as_ref() else { return };
    let tracks = engine.get_tracks();
    let secondary = engine.get_property_i64("secondary-sid").unwrap_or(0) as u64;

    let audio: Vec<TrackRow> = tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Audio)
        .map(|t| track_row(t, 0))
        .collect();
    let subs: Vec<TrackRow> = tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Sub)
        .map(|t| track_row(t, secondary))
        .collect();
    ui.set_audio_model(model(audio));
    ui.set_sub_model(model(subs));
}

pub fn push_playlist(shared: &std::sync::Arc<Shared>) {
    let Some(ui) = shared.ui.upgrade() else { return };
    let engine_slot = shared.engine.lock().unwrap();
    let Some(engine) = engine_slot.as_ref() else { return };
    let rows: Vec<PlaylistRow> = engine
        .get_playlist()
        .iter()
        .enumerate()
        .map(|(i, e)| PlaylistRow {
            index: i as i32,
            title: SharedString::from(e.title.clone()),
            duration: SharedString::from(crate::app::fmt_time(e.duration)),
            current: e.is_current,
        })
        .collect();
    ui.set_playlist_model(model(rows));
}

/// Continue-watching cards for the home screen (most recent first).
pub fn push_recents(shared: &std::sync::Arc<Shared>) {
    let Some(ui) = shared.ui.upgrade() else { return };
    let max = aether_core::settings().general.recent_files_max.max(6);
    let entries = shared
        .history
        .lock()
        .map(|h| h.recents(max))
        .unwrap_or_default();
    let rows: Vec<RecentRow> = entries
        .into_iter()
        .take(8)
        .map(|e| {
            let progress = if e.duration > 0.0 {
                (e.last_position / e.duration).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let meta = if e.duration > 0.0 {
                format!("{} · {}", crate::app::fmt_time(e.duration), {
                    // show how far the user got
                    if progress > 0.02 && progress < 0.98 {
                        format!("{} watched", crate::app::fmt_time(e.last_position))
                    } else if progress >= 0.98 {
                        "watched".to_string()
                    } else {
                        "new".to_string()
                    }
                })
            } else {
                "—".to_string()
            };
            RecentRow {
                title: SharedString::from(e.title.clone()),
                path: SharedString::from(e.path.clone()),
                meta: SharedString::from(meta),
                progress: progress as f32,
            }
        })
        .collect();
    ui.set_recent_model(model(rows));
}

fn info_row(label: &str, value: &str) -> InfoRow {
    InfoRow {
        label: SharedString::from(label.to_string()),
        value: SharedString::from(value.to_string()),
    }
}

fn info_rows(pairs: Vec<(&str, String)>) -> ModelRc<InfoRow> {
    model(
        pairs
            .into_iter()
            .map(|(k, v)| InfoRow {
                label: SharedString::from(k.to_string()),
                value: SharedString::from(v),
            })
            .collect(),
    )
}

fn opt_s(v: &str) -> String {
    if v.is_empty() { "—".into() } else { v.to_string() }
}

/// Build the five TAB info sections from real engine data.
pub fn push_media_info(shared: &std::sync::Arc<Shared>) {
    let Some(ui) = shared.ui.upgrade() else { return };
    let engine_slot = shared.engine.lock().unwrap();
    let Some(engine) = engine_slot.as_ref() else { return };
    let info: MediaInfo = engine.get_media_info();

    ui.set_info_general(info_rows(vec![
        ("File", opt_s(&info.filename)),
        ("Path", opt_s(&info.path)),
        ("Container", opt_s(&info.container_format)),
        ("Duration", fmt_secs(info.duration)),
        ("Size", human_size(info.file_size)),
        ("Title", opt_s(&info.title)),
    ]));

    let v = &info.video;
    ui.set_info_video(info_rows(vec![
        ("Resolution", format!("{} x {}", v.width, v.height)),
        ("Aspect", if v.aspect > 0.0 { format!("{:.3}", v.aspect) } else { "—".into() }),
        ("Frame rate", if v.fps > 0.0 { format!("{:.3} fps", v.fps) } else { "—".into() }),
        ("Codec", opt_s(&v.codec)),
        ("Decoder", opt_s(&v.decoder)),
        ("Bitrate", if v.bitrate > 0 { format!("{:.0} kbps", v.bitrate as f64 / 1000.0) } else { "—".into() }),
        ("Pixel format", opt_s(&v.pix_fmt)),
        ("Bit depth", if v.bit_depth > 0 { format!("{} bit", v.bit_depth) } else { "—".into() }),
        ("Color space", opt_s(&v.colorspace)),
        ("Primaries", opt_s(&v.primaries)),
        ("Transfer", opt_s(&v.trc)),
        ("HDR", v.hdr.clone().unwrap_or_else(|| "SDR".into())),
        ("Rotation", "0°".into()),
    ]));

    let audio: Vec<InfoRow> = if info.audio.is_empty() {
        vec![info_row("Tracks", "none")]
    } else {
        info.audio
            .iter()
            .enumerate()
            .map(|(i, a)| {
                info_row(
                    &format!("Track {}", i + 1),
                    &format!("{} · {} · {} Hz", a.codec, a.channels, a.sample_rate),
                )
            })
            .collect()
    };
    ui.set_info_audio(model(audio));

    let subs: Vec<InfoRow> = if info.subs.is_empty() {
        vec![info_row("Tracks", "none")]
    } else {
        info.subs
            .iter()
            .enumerate()
            .map(|(i, s)| {
                info_row(
                    &format!("Track {}", i + 1),
                    &format!("{} · {}", s.codec, if s.lang.is_empty() { "—".to_string() } else { s.lang.clone() }),
                )
            })
            .collect()
    };
    ui.set_info_sub(model(subs));

    ui.set_info_perf(info_rows(vec![
        ("Hardware decode", if v.hwdec.is_empty() || v.hwdec == "no" { "software".into() } else { v.hwdec.clone() }),
        ("Dropped frames", format!("{} (decoder {})", info.dropped_frames, info.decoder_dropped_frames)),
        ("Display FPS", if info.display_fps > 0.0 { format!("{:.2}", info.display_fps) } else { "—".into() }),
        ("Chapters", format!("{}", info.chapters.len())),
    ]));
}

// ----------------------------------------------------------------------
// Settings → UI
// ----------------------------------------------------------------------

/// Push all settings into the UI properties (called at startup and on change).
pub fn push_settings(shared: &std::sync::Arc<Shared>) {
    let Some(ui) = shared.ui.upgrade() else { return };
    let cfg: Settings = aether_core::settings();

    ui.set_s_auto_resume(cfg.general.auto_resume);
    ui.set_s_recent_max(cfg.general.recent_files_max as i32);
    ui.set_s_screenshot_format(SharedString::from(cfg.general.screenshot_format.clone()));
    ui.set_s_screenshot_subs(cfg.general.screenshot_subtitles);
    ui.set_s_theme(SharedString::from(cfg.appearance.theme.clone()));
    ui.set_s_accent(SharedString::from(cfg.appearance.accent.clone()));
    ui.set_s_panel_opacity(cfg.appearance.panel_opacity as f32);
    ui.set_s_autohide(cfg.appearance.autohide_controls);
    ui.set_s_default_speed(cfg.playback.default_speed as f32);
    ui.set_s_seek_step(cfg.playback.seek_step as f32);
    ui.set_s_big_seek_step(cfg.playback.big_seek_step as f32);
    ui.set_s_autoplay_next(cfg.playback.auto_play_next);
    ui.set_s_quality(SharedString::from(if cfg.playback.quality_profile.is_empty() {
        "default".to_string()
    } else {
        cfg.playback.quality_profile.clone()
    }));
    ui.set_s_hwdec(SharedString::from(cfg.playback.hwdec.clone()));
    ui.set_s_default_volume(cfg.audio.default_volume as f32);
    ui.set_s_pref_audio_langs(SharedString::from(cfg.audio.preferred_languages.clone()));
    ui.set_s_pref_sub_langs(SharedString::from(cfg.subtitles.preferred_languages.clone()));
    ui.set_s_sub_secondary(cfg.subtitles.enable_secondary);
    ui.set_s_cache_mb(cfg.performance.demuxer_cache_mb as i32);
    ui.set_s_thumbs(cfg.playback.enable_thumbnails);
    ui.set_s_thumb_cache_mb(cfg.playback.thumbnail_cache_mb as f32);
    ui.set_s_extra_opts(SharedString::from(cfg.advanced.extra_mpv_options.join("; ")));
    ui.set_s_mpv_log(cfg.advanced.mpv_log);

    // combo indices
    ui.set_s_theme_index(if cfg.appearance.theme == "light" { 1 } else { 0 });
    ui.set_s_quality_index(match cfg.playback.quality_profile.as_str() {
        "fast" => 1,
        "high-quality" => 2,
        _ => 0,
    });
    ui.set_s_hwdec_index(
        ["auto-safe", "auto", "auto-copy", "no"]
            .iter()
            .position(|x| *x == cfg.playback.hwdec)
            .unwrap_or(0) as i32,
    );
    ui.set_s_shot_format_index(
        ["png", "jpg", "webp"]
            .iter()
            .position(|x| *x == cfg.general.screenshot_format)
            .unwrap_or(1) as i32,
    );

    // subtitle style mirrors the settings page / panel values
    ui.set_style_font(SharedString::from(cfg.subtitles.font.clone()));
    ui.set_style_size(cfg.subtitles.font_size_percent as f32);
    ui.set_style_color(SharedString::from(cfg.subtitles.color.clone()));
    ui.set_style_border_color(SharedString::from(cfg.subtitles.border_color.clone()));
    ui.set_style_border_size(cfg.subtitles.border_size as f32);
    ui.set_style_bg_opacity(cfg.subtitles.background_opacity as f32);
    ui.set_style_pos(cfg.subtitles.position as f32);
    ui.set_style_secondary_pos(cfg.subtitles.secondary_position as f32);

    // shortcuts page
    let rows: Vec<ShortcutRow> = crate::actions::shortcut_rows(&cfg.shortcuts.bindings)
        .into_iter()
        .map(|r: ShortcutRowData| ShortcutRow {
            action: SharedString::from(r.action),
            label: SharedString::from(r.label),
            key: SharedString::from(r.key),
        })
        .collect();
    ui.set_shortcuts(model(rows));
    ui.set_capture_action(SharedString::from(
        shared.state.lock().unwrap().capture_action.clone().unwrap_or_default(),
    ));

    apply_palette(shared, &cfg);
}

pub fn apply_palette(shared: &std::sync::Arc<Shared>, cfg: &Settings) {
    let Some(ui) = shared.ui.upgrade() else { return };
    let light = cfg.appearance.theme == "light";
    {
        let palette = ui.global::<crate::Palette>();
        palette.set_light(light);
        palette.set_accent(parse_hex_color(&cfg.appearance.accent));
        palette.set_panel_alpha(cfg.appearance.panel_opacity as f32 / 100.0);
    }
    // Native chrome follows the theme + accent.
    let hwnd = shared.hwnd.load(std::sync::atomic::Ordering::Relaxed);
    if hwnd != 0 {
        let _ = aether_platform::set_dark_titlebar(hwnd, !light);
        let c = parse_hex_color(&cfg.appearance.accent);
        let (r, g, b) = (c.red(), c.green(), c.blue());
        // COLORREF is 0x00BBGGRR
        let colorref = (b as u32) << 16 | (g as u32) << 8 | (r as u32);
        let _ = aether_platform::set_border_color(hwnd, Some(colorref));
    }
}

// ----------------------------------------------------------------------
// Live playback props
// ----------------------------------------------------------------------

pub fn fmt_secs(s: f64) -> String {
    format!("{:.1} s", s)
}

pub fn human_size(bytes: u64) -> String {
    if bytes >= 1_073_741_824 {
        format!("{:.2} GiB", bytes as f64 / 1_073_741_824.0)
    } else if bytes >= 1_048_576 {
        format!("{:.1} MiB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.0} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

/// Push the small live values the panels display (delays, flags, ab loop).
pub fn push_live_flags(shared: &std::sync::Arc<Shared>) {
    let Some(ui) = shared.ui.upgrade() else { return };
    let engine_slot = shared.engine.lock().unwrap();
    let Some(engine) = engine_slot.as_ref() else { return };

    ui.set_audio_delay(engine.get_audio_delay() as f32);
    ui.set_sub_delay(engine.get_sub_delay() as f32);
    ui.set_sub2_delay(engine.get_secondary_sub_delay() as f32);
    ui.set_loop_file(engine.get_loop_file());
    ui.set_loop_playlist(engine.get_loop_playlist());
    let ab = engine.get_ab_loop();
    ui.set_ab_active(ab.is_active());
    ui.set_ab_label(SharedString::from(match (ab.a, ab.b) {
        (Some(_), None) => "Set B",
        _ => "A-B",
    }));
    // A-B region fractions for the timeline (0..1000 scale).
    let dur = engine.get_duration().unwrap_or(0.0);
    let frac = |t: Option<f64>| -> f32 {
        match (t, dur > 0.0) {
            (Some(v), true) => ((v / dur) * 1000.0).clamp(0.0, 1000.0) as f32,
            _ => 0.0,
        }
    };
    ui.set_ab_a_f(frac(ab.a));
    ui.set_ab_b_f(match ab.b {
        Some(_) => frac(ab.b),
        None => 1000.0,
    });

    // device list for the audio panel
    let devices = engine.list_audio_devices();
    let names: Vec<SharedString> = std::iter::once(SharedString::from("System default (auto)"))
        .chain(devices.iter().map(|(_, d)| SharedString::from(d.clone())))
        .collect();
    ui.set_device_names(model(names));
    let current = engine.get_property_string("audio-device").unwrap_or_default();
    let idx = if current.is_empty() || current == "auto" {
        0
    } else {
        devices
            .iter()
            .position(|(n, _)| *n == current)
            .map(|i| i + 1)
            .unwrap_or(0) as i32
    };
    ui.set_device_index(idx);
}
