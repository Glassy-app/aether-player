//! Shortcut handling and action dispatch.
//!
//! Actions are the single vocabulary shared by keyboard shortcuts, the
//! control bar, the panels and the native video surface input.

use std::sync::Arc;

use aether_core::paths;

use crate::app::Shared;

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    TogglePlay,
    Stop,
    Prev,
    Next,
    Seek(f64),
    SeekAbs(f64),
    FrameStep(bool),
    SpeedUp,
    SpeedDown,
    SpeedReset,
    VolumeUp,
    VolumeDown,
    ToggleMute,
    ToggleFullscreen,
    TogglePip,
    ToggleTopmost,
    Screenshot,
    Quit,
    OpenFile,
    OpenFolder,
    TogglePanel(String),
    ToggleLoopFile,
    ToggleLoopPlaylist,
    AbA,
    AbB,
    AbClear,
    ChapterPrev,
    ChapterNext,
    AudioDelayDelta(f64),
    SubDelayDelta(f64),
    SyncReset,
    NextAudioTrack,
    NextSubTrack,
    ToggleSecondarySub,
    #[allow(dead_code)]
    ShowControls,
}

/// Map a Slint key event onto a chord string like "Ctrl+Shift+Left".
pub fn chord_from_event(text: &str, ctrl: bool, shift: bool, alt: bool) -> String {
    let key = normalize_key(text);
    if key.is_empty() {
        return String::new();
    }
    let mut parts = Vec::new();
    if ctrl {
        parts.push("Ctrl");
    }
    if alt {
        parts.push("Alt");
    }
    if shift {
        parts.push("Shift");
    }
    parts.push(key.as_str());
    parts.join("+")
}

fn normalize_key(text: &str) -> String {
    match text {
        " " => "Space".into(),
        "\r" | "\n" => "Enter".into(),
        "\t" => "Tab".into(),
        "\u{1b}" | "Esc" => "Escape".into(),
        "ArrowLeft" => "Left".into(),
        "ArrowRight" => "Right".into(),
        "ArrowUp" => "Up".into(),
        "ArrowDown" => "Down".into(),
        t if t.len() == 1 => t.to_uppercase(),
        t => t.to_string(),
    }
}

/// Human label for an action id (shown in the settings shortcuts page).
pub fn action_label(action: &str) -> String {
    match action {
        "toggle-play" => "Play / pause",
        "stop" => "Stop",
        "seek-back" => "Seek back (small)",
        "seek-forward" => "Seek forward (small)",
        "seek-back-big" => "Seek back (large)",
        "seek-forward-big" => "Seek forward (large)",
        "frame-step" => "Frame step forward",
        "frame-step-back" => "Frame step backward",
        "volume-up" => "Volume up",
        "volume-down" => "Volume down",
        "toggle-mute" => "Mute",
        "next-file" => "Next file",
        "prev-file" => "Previous file",
        "speed-up" => "Speed up",
        "speed-down" => "Speed down",
        "speed-reset" => "Speed reset",
        "toggle-fullscreen" => "Fullscreen",
        "toggle-pip" => "Picture-in-picture",
        "toggle-topmost" => "Always on top",
        "screenshot" => "Screenshot",
        "open-file" => "Open file",
        "open-folder" => "Open folder",
        "toggle-playlist" => "Playlist panel",
        "toggle-settings" => "Settings",
        "toggle-info" => "Media info (TAB)",
        "toggle-enhance" => "Enhancement panel",
        "toggle-audio-menu" => "Audio panel",
        "toggle-sub-menu" => "Subtitle panel",
        "next-chapter" => "Next chapter",
        "prev-chapter" => "Previous chapter",
        "audio-delay-up" => "Audio delay +",
        "audio-delay-down" => "Audio delay −",
        "sub-delay-up" => "Subtitle delay +",
        "sub-delay-down" => "Subtitle delay −",
        "sync-reset" => "Reset sync",
        "ab-loop-a" => "A-B loop: set A",
        "ab-loop-b" => "A-B loop: set B",
        "clear-ab-loop" => "A-B loop: clear",
        "toggle-loop" => "Loop file",
        "select-next-audio" => "Next audio track",
        "select-next-sub" => "Next subtitle track",
        "toggle-secondary-sub" => "Toggle secondary subtitles",
        "quit" => "Quit",
        "mouse-dblclick" => "Double-click on video",
        "mouse-wheel" => "Mouse wheel over video",
        "mouse-x2-wheel" => "Shift+wheel over video",
        other => other,
    }
    .to_string()
}

/// All shortcut rows for the settings page (sorted by label).
pub fn shortcut_rows(bindings: &std::collections::BTreeMap<String, String>) -> Vec<crate::app::ShortcutRowData> {
    let mut rows: Vec<crate::app::ShortcutRowData> = bindings
        .keys()
        .map(|a| crate::app::ShortcutRowData {
            action: a.clone(),
            label: action_label(a),
            key: bindings.get(a).cloned().unwrap_or_default(),
        })
        .collect();
    rows.sort_by(|a, b| a.label.cmp(&b.label));
    rows
}

/// Resolve a chord against the current bindings → Action.
pub fn resolve(shared: &Arc<Shared>, chord: &str) -> Option<Action> {
    if chord.is_empty() {
        return None;
    }
    let cfg = aether_core::settings();
    let action = cfg
        .shortcuts
        .bindings
        .iter()
        .find(|(_, v)| v.eq_ignore_ascii_case(chord))
        .map(|(k, _)| k.clone())?;
    dispatch_parse(shared, &action)
}

fn dispatch_parse(shared: &Arc<Shared>, action: &str) -> Option<Action> {
    let act = match action {
        "toggle-play" => Action::TogglePlay,
        "stop" => Action::Stop,
        "prev-file" => Action::Prev,
        "next-file" => Action::Next,
        "seek-back" => Action::Seek(-seek_step(shared)),
        "seek-forward" => Action::Seek(seek_step(shared)),
        "seek-back-big" => Action::Seek(-big_seek_step(shared)),
        "seek-forward-big" => Action::Seek(big_seek_step(shared)),
        "frame-step" => Action::FrameStep(true),
        "frame-step-back" => Action::FrameStep(false),
        "volume-up" => Action::VolumeUp,
        "volume-down" => Action::VolumeDown,
        "toggle-mute" => Action::ToggleMute,
        "toggle-fullscreen" => Action::ToggleFullscreen,
        "toggle-pip" => Action::TogglePip,
        "toggle-topmost" => Action::ToggleTopmost,
        "screenshot" => Action::Screenshot,
        "open-file" => Action::OpenFile,
        "open-folder" => Action::OpenFolder,
        "toggle-playlist" => Action::TogglePanel("playlist".into()),
        "toggle-settings" => Action::TogglePanel("settings".into()),
        "toggle-info" => Action::TogglePanel("info".into()),
        "toggle-enhance" => Action::TogglePanel("enhance".into()),
        "toggle-audio-menu" => Action::TogglePanel("audio".into()),
        "toggle-sub-menu" => Action::TogglePanel("sub".into()),
        "next-chapter" => Action::ChapterNext,
        "prev-chapter" => Action::ChapterPrev,
        "audio-delay-up" => Action::AudioDelayDelta(0.1),
        "audio-delay-down" => Action::AudioDelayDelta(-0.1),
        "sub-delay-up" => Action::SubDelayDelta(0.1),
        "sub-delay-down" => Action::SubDelayDelta(-0.1),
        "sync-reset" => Action::SyncReset,
        "ab-loop-a" => Action::AbA,
        "ab-loop-b" => Action::AbB,
        "clear-ab-loop" => Action::AbClear,
        "toggle-loop" => Action::ToggleLoopFile,
        "select-next-audio" => Action::NextAudioTrack,
        "select-next-sub" => Action::NextSubTrack,
        "toggle-secondary-sub" => Action::ToggleSecondarySub,
        "quit" => Action::Quit,
        _ => return None,
    };
    Some(act)
}

fn seek_step(shared: &Arc<Shared>) -> f64 {
    shared.cfg.playback.seek_step
}
fn big_seek_step(shared: &Arc<Shared>) -> f64 {
    shared.cfg.playback.big_seek_step
}

/// Execute an action. This is the only place engine calls are made from input.
pub fn execute(shared: &Arc<Shared>, action: &Action) {
    let engine_slot = shared.engine.lock().unwrap();
    let engine = engine_slot.as_ref();

    match action {
        Action::TogglePlay => {
            if let Some(e) = engine {
                e.toggle_play();
            }
        }
        Action::Stop => {
            if let Some(e) = engine {
                e.stop();
            }
        }
        Action::Prev => {
            if let Some(e) = engine {
                let _ = e.playlist_prev();
            }
        }
        Action::Next => {
            if let Some(e) = engine {
                let _ = e.playlist_next();
            }
        }
        Action::Seek(d) => {
            if let Some(e) = engine {
                e.seek_relative(*d);
                e.show_osd(&format!("Seek {d:+.0} s"));
            }
        }
        Action::SeekAbs(t) => {
            if let Some(e) = engine {
                e.seek_absolute(*t, false);
            }
        }
        Action::FrameStep(fwd) => {
            if let Some(e) = engine {
                e.step_frame(*fwd);
            }
        }
        Action::SpeedUp => {
            if let Some(e) = engine {
                let s = (e.get_speed() * 1.25).min(4.0);
                e.set_speed(s);
                e.show_osd(&format!("Speed {s:.2}×"));
            }
        }
        Action::SpeedDown => {
            if let Some(e) = engine {
                let s = (e.get_speed() / 1.25).max(0.25);
                e.set_speed(s);
                e.show_osd(&format!("Speed {s:.2}×"));
            }
        }
        Action::SpeedReset => {
            if let Some(e) = engine {
                e.set_speed(1.0);
                e.show_osd("Speed 1.00×");
            }
        }
        Action::VolumeUp => {
            if let Some(e) = engine {
                let v = (e.get_volume() + 5.0).min(130.0);
                e.set_volume(v);
                e.show_osd(&format!("Volume {:.0}%", v));
            }
        }
        Action::VolumeDown => {
            if let Some(e) = engine {
                let v = (e.get_volume() - 5.0).max(0.0);
                e.set_volume(v);
                e.show_osd(&format!("Volume {:.0}%", v));
            }
        }
        Action::ToggleMute => {
            if let Some(e) = engine {
                let m = e.get_mute();
                e.set_mute(!m);
                e.show_osd(if m { "Sound on" } else { "Muted" });
            }
        }
        Action::ToggleFullscreen => {
            crate::app::toggle_fullscreen(shared);
        }
        Action::TogglePip => {
            crate::app::toggle_pip(shared);
        }
        Action::ToggleTopmost => {
            crate::app::toggle_topmost(shared);
        }
        Action::Screenshot => {
            if let Some(e) = engine {
                let dir = paths::screenshot_dir();
                let _ = std::fs::create_dir_all(&dir);
                let ts = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let ext = {
                    let cfg = aether_core::settings();
                    if cfg.general.screenshot_format == "png" { "png" } else { "jpg" }
                };
                let path = dir.join(format!("aether-{ts}.{ext}"));
                let with_subs = aether_core::settings().general.screenshot_subtitles;
                match e.screenshot_to_file(&path.to_string_lossy(), with_subs) {
                    Ok(()) => {
                        e.show_osd("Screenshot saved");
                    }
                    Err(err) => {
                        crate::app::set_status(shared, format!("{}", err));
                    }
                }
            }
        }
        Action::Quit => {
            if let Some(e) = engine {
                e.shutdown();
            }
            std::process::exit(0);
        }
        Action::OpenFile => {
            drop(engine_slot);
            let paths = crate::app::open_file_dialog();
            if !paths.is_empty() {
                crate::app::open_paths(shared, &paths);
            }
            return;
        }
        Action::OpenFolder => {
            drop(engine_slot);
            if let Some(folder) = crate::app::open_folder_dialog() {
                let files = crate::app::scan_video_folder(&folder);
                if !files.is_empty() {
                    crate::app::open_paths(shared, &files);
                }
            }
            return;
        }
        Action::TogglePanel(name) => {
            crate::app::toggle_panel(shared, name);
        }
        Action::ToggleLoopFile => {
            if let Some(e) = engine {
                let on = !e.get_loop_file();
                e.set_loop_file(on);
                e.show_osd(if on { "Loop file: on" } else { "Loop file: off" });
            }
        }
        Action::ToggleLoopPlaylist => {
            if let Some(e) = engine {
                let on = !e.get_loop_playlist();
                e.set_loop_playlist(on);
                e.show_osd(if on { "Loop playlist: on" } else { "Loop playlist: off" });
            }
        }
        Action::AbA => {
            if let Some(e) = engine {
                let t = e.get_position().unwrap_or(0.0);
                let mut ab = e.get_ab_loop();
                ab.a = Some(t);
                e.set_ab_loop(ab);
                e.show_osd(&format!("A-B loop: A = {:.1}s", t));
            }
        }
        Action::AbB => {
            if let Some(e) = engine {
                let t = e.get_position().unwrap_or(0.0);
                let mut ab = e.get_ab_loop();
                ab.b = Some(t);
                e.set_ab_loop(ab);
                e.show_osd(&format!("A-B loop: B = {:.1}s", t));
            }
        }
        Action::AbClear => {
            if let Some(e) = engine {
                e.set_ab_loop(Default::default());
                e.show_osd("A-B loop cleared");
            }
        }
        Action::ChapterPrev => {
            if let Some(e) = engine {
                e.prev_chapter();
            }
        }
        Action::ChapterNext => {
            if let Some(e) = engine {
                e.next_chapter();
            }
        }
        Action::AudioDelayDelta(d) => {
            if let Some(e) = engine {
                let v = e.get_audio_delay() + d;
                e.set_audio_delay(v);
                e.show_osd(&format!("Audio delay {v:+.1} s"));
            }
        }
        Action::SubDelayDelta(d) => {
            if let Some(e) = engine {
                let v = e.get_sub_delay() + d;
                e.set_sub_delay(v);
                e.show_osd(&format!("Subtitle delay {v:+.1} s"));
            }
        }
        Action::SyncReset => {
            if let Some(e) = engine {
                e.set_audio_delay(0.0);
                e.set_sub_delay(0.0);
                e.set_secondary_sub_delay(0.0);
                e.show_osd("Synchronization reset");
            }
        }
        Action::NextAudioTrack => {
            if let Some(e) = engine {
                let tracks = e.get_tracks();
                let audio: Vec<&aether_core::types::TrackInfo> =
                    tracks.iter().filter(|t| t.kind == aether_core::types::TrackKind::Audio).collect();
                if audio.len() > 1 {
                    let cur = audio.iter().position(|t| t.is_selected).unwrap_or(0);
                    let next = audio[(cur + 1) % audio.len()].id;
                    let _ = e.select_audio(Some(next));
                    e.show_osd("Audio track switched");
                } else {
                    e.show_osd("No alternative audio track");
                }
            }
        }
        Action::NextSubTrack => {
            if let Some(e) = engine {
                let tracks = e.get_tracks();
                let subs: Vec<&aether_core::types::TrackInfo> =
                    tracks.iter().filter(|t| t.kind == aether_core::types::TrackKind::Sub).collect();
                if subs.is_empty() {
                    e.show_osd("No subtitle tracks");
                } else {
                    let cur = subs.iter().position(|t| t.is_selected);
                    let next = match cur {
                        Some(i) => subs.get(i + 1).map(|t| t.id),
                        None => subs.first().map(|t| t.id),
                    };
                    let _ = e.select_subtitle(next);
                    e.show_osd("Subtitle track switched");
                }
            }
        }
        Action::ToggleSecondarySub => {
            if let Some(e) = engine {
                let tracks = e.get_tracks();
                let subs: Vec<&aether_core::types::TrackInfo> =
                    tracks.iter().filter(|t| t.kind == aether_core::types::TrackKind::Sub).collect();
                if subs.len() < 2 {
                    e.show_osd("Need at least two subtitle tracks");
                } else {
                    let sec = e.get_property_i64("secondary-sid").unwrap_or(0);
                    if sec > 0 {
                        let _ = e.select_secondary_subtitle(None);
                        e.show_osd("Secondary subtitles off");
                    } else {
                        let primary = subs.iter().find(|t| t.is_selected).map(|t| t.id).unwrap_or(0);
                        let other = subs.iter().find(|t| t.id != primary).map(|t| t.id);
                        let _ = e.select_secondary_subtitle(other);
                        e.show_osd("Secondary subtitles on");
                    }
                }
            }
        }
        Action::ShowControls => {}
    }
}
