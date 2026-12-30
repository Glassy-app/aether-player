//! Application coordinator: owns the engine + native surface, pumps engine
//! events and surface input into the UI on a single 30 ms tick, and executes
//! every user action through `actions::execute`.

use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aether_core::config::Settings;
use aether_core::error::AppError;
use aether_core::events::EngineEvent;
use aether_core::history::HistoryStore;
use aether_core::paths;
use aether_core::types::{PlaybackState, TrackKind};
use aether_engine::{EngineOptions, MpvEngine, ThumbResult, Thumbnailer};
use aether_platform as platform;
use aether_platform::WindowStateSnapshot;
use slint::{ComponentHandle, Model, SharedString};

use crate::{actions, ui_sync};
use crate::actions::Action;

pub const STRIP_LOGICAL: f64 = 96.0;
pub const PANEL_LOGICAL: f64 = 380.0;
pub const PANEL_SETTINGS_LOGICAL: f64 = 480.0;
const AUTOHIDE_AFTER: Duration = Duration::from_millis(2500);
const THUMB_BUCKET: f64 = 2.0;

#[derive(Clone, Debug)]
pub struct ShortcutRowData {
    pub action: String,
    pub label: String,
    pub key: String,
}

pub struct Shared {
    pub ui: slint::Weak<crate::MainWindow>,
    pub engine: Mutex<Option<MpvEngine>>,
    pub surface: Mutex<Option<platform::VideoSurface>>,
    pub thumbnailer: Mutex<Option<Thumbnailer>>,
    pub events: Mutex<Option<Receiver<EngineEvent>>>,
    pub event_tx: Mutex<std::sync::mpsc::Sender<EngineEvent>>,
    pub hwnd: std::sync::atomic::AtomicIsize,
    pub cfg: Settings,
    pub state: Mutex<State>,
    pub history: Mutex<HistoryStore>,
    pub pip: Mutex<Option<WindowStateSnapshot>>,
}

pub struct State {
    pub initialized: bool,
    pub playing: bool,
    pub has_file: bool,
    pub duration: f64,
    pub dragging: bool,
    pub path: String,
    pub title: String,
    pub fullscreen: bool,
    pub topmost: bool,
    pub controls_visible: bool,
    pub last_input: Instant,
    pub status_at: Option<Instant>,
    pub resume_pending: Option<f64>,
    pub last_surface: Option<(i32, i32, i32, i32)>,
    pub thumb_grid: f64,
    pub thumb_time: f64,
    pub thumb_hover: bool,
    pub info_at: Option<Instant>,
    pub playlist_at: Option<Instant>,
    pub flags_at: Option<Instant>,
    pub history_at: Option<Instant>,
    pub capture_action: Option<String>,
    pub cursor_hidden: bool,
    pub hwdec: String,
}

impl Default for State {
    fn default() -> Self {
        Self {
            initialized: false,
            playing: false,
            has_file: false,
            duration: 0.0,
            dragging: false,
            path: String::new(),
            title: String::new(),
            fullscreen: false,
            topmost: false,
            controls_visible: true,
            last_input: Instant::now(),
            status_at: None,
            resume_pending: None,
            last_surface: None,
            thumb_grid: -1.0,
            thumb_time: -1.0,
            thumb_hover: false,
            info_at: None,
            playlist_at: None,
            flags_at: None,
            history_at: None,
            capture_action: None,
            cursor_hidden: false,
            hwdec: String::new(),
        }
    }
}

// ----------------------------------------------------------------------
// Bootstrap
// ----------------------------------------------------------------------

pub fn bootstrap(cfg: Settings) -> Result<(crate::MainWindow, Arc<Shared>), AppError> {
    let (etx, erx) = std::sync::mpsc::channel();
    let ui = crate::MainWindow::new().map_err(|e| AppError::Engine(format!("UI init: {e}")))?;
    let _initial = std::env::args().nth(1);

    let shared = Arc::new(Shared {
        ui: ui.as_weak(),
        engine: Mutex::new(None),
        surface: Mutex::new(None),
        thumbnailer: Mutex::new(None),
        events: Mutex::new(Some(erx)),
        event_tx: Mutex::new(etx),
        hwnd: std::sync::atomic::AtomicIsize::new(0),
        cfg,
        state: Mutex::new(State::default()),
        history: Mutex::new(HistoryStore::load()),
        pip: Mutex::new(None),
    });

    wire_callbacks(&ui, &shared);
    ui_sync::push_settings(&shared);
    ui_sync::push_recents(&shared);
    Ok((ui, shared))
}

pub fn run(ui: crate::MainWindow, shared: Arc<Shared>) {
    ui.show().expect("failed to show window");

    let tick_shared = Arc::clone(&shared);
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(30),
        move || tick(&tick_shared),
    );
    std::mem::forget(timer);

    let result = ui.run();
    shutdown(&shared);
    if let Err(e) = result {
        eprintln!("event loop error: {e}");
        std::process::exit(1);
    }
}

fn init_engine(shared: &Arc<Shared>) -> Result<(), AppError> {
    let ui = shared
        .ui
        .upgrade()
        .ok_or_else(|| AppError::Engine("window gone during init".into()))?;
    let win_handle = ui.window().window_handle();
    let hwnd = platform::hwnd_from_handle(&win_handle).unwrap_or(0);
    shared.hwnd.store(hwnd, std::sync::atomic::Ordering::Relaxed);

    let surface = platform::VideoSurface::create(hwnd)?;
    // The engine starts idle: keep the surface hidden so the home screen is
    // fully visible (the native child window would cover all Slint content).
    surface.hide();
    let wid = surface.hwnd();

    let cfg = shared.cfg.clone();
    let engine = MpvEngine::new(
        EngineOptions {
            wid: Some(wid as i64),
            hwdec: cfg.playback.hwdec.clone(),
            demuxer_cache_mb: cfg.performance.demuxer_cache_mb,
            quality_profile: cfg.playback.quality_profile.clone(),
            default_volume: cfg.audio.default_volume,
            audio_device: cfg.audio.audio_device.clone(),
            loudnorm: cfg.audio.loudnorm,
            subtitle: cfg.subtitles.clone(),
            extra_mpv_options: cfg.advanced.extra_mpv_options.clone(),
        },
        shared.event_tx.lock().unwrap().clone(),
    )?;

    if cfg.playback.enable_thumbnails {
        *shared.thumbnailer.lock().unwrap() = Some(Thumbnailer::spawn(
            paths::thumb_cache_dir(),
            cfg.performance.thumbnail_idle_shutdown_ms,
        ));
    }

    // Screenshot format preference is a plain mpv property.
    let _ = engine.set_property_string("screenshot-format", &cfg.general.screenshot_format);
    let _ = engine.set_property_string("screenshot-jpeg-quality", "92");

    // Drag & drop onto the top-level window.
    if hwnd != 0 {
        let s2 = Arc::clone(shared);
        let _ = platform::enable_file_drop(hwnd, Box::new(move |files| {
            open_paths(&s2, &files);
        }));
    }

    // Initial file from CLI.
    let initial = std::env::args().nth(1);
    if let Some(path) = initial {
        open_paths(shared, &[path]);
    }

    *shared.surface.lock().unwrap() = Some(surface);
    *shared.engine.lock().unwrap() = Some(engine);
    shared.state.lock().unwrap().initialized = true;
    log::info!("engine initialized, wid={wid}");
    Ok(())
}

fn shutdown(shared: &Arc<Shared>) {
    // Save the final position for resume.
    let (path, duration, title) = {
        let st = shared.state.lock().unwrap();
        (st.path.clone(), st.duration, st.title.clone())
    };
    if !path.is_empty() {
        if let Some(engine) = shared.engine.lock().unwrap().as_ref() {
            if let Some(pos) = engine.get_position() {
                if let Ok(mut h) = shared.history.lock() {
                    h.upsert(&path, &title, pos, duration);
                }
            }
        }
    }
    if let Some(engine) = shared.engine.lock().unwrap().as_ref() {
        engine.shutdown();
    }
    if let Some(t) = shared.thumbnailer.lock().unwrap().take() {
        t.shutdown();
    }
}

// ----------------------------------------------------------------------
// The single UI tick (30 ms)
// ----------------------------------------------------------------------

fn tick(shared: &Arc<Shared>) {
    if !shared.state.lock().unwrap().initialized {
        if init_engine(shared).is_err() {
            set_status(shared, "Media engine failed to start — check libmpv-2.dll".into());
            // avoid toast spam
            shared.state.lock().unwrap().initialized = true;
            return;
        }
    }

    pump_surface_actions(shared);
    pump_events(shared);
    sync_position(shared);
    sync_surface_rect(shared);
    sync_thumbnails(shared);
    sync_panels(shared);
    autohide_controls(shared);
    expire_status(shared);
    save_history(shared);
}

fn pump_events(shared: &Arc<Shared>) {
    let guard = shared.events.lock().unwrap();
    let Some(rx) = guard.as_ref() else { return };
    while let Ok(ev) = rx.try_recv() {
        handle_event(shared, ev);
    }
}

fn handle_event(shared: &Arc<Shared>, ev: EngineEvent) {
    let Some(ui) = shared.ui.upgrade() else { return };
    match ev {
        EngineEvent::FileLoaded { info, tracks } => {
            {
                let mut st = shared.state.lock().unwrap();
                st.has_file = true;
                st.duration = info.duration;
                st.title = info.title.clone();
                st.path = info.path.clone();
                st.thumb_grid = -1.0;
                st.controls_visible = true;
                st.last_input = Instant::now();
                drop(st);
                if let Ok(mut h) = shared.history.lock() {
                    h.mark_opened(&info.path, &info.title);
                }
            }
            // Reveal the native surface only now that a file is loading.
            if let Some(surface) = shared.surface.lock().unwrap().as_ref() {
                surface.show();
            }
            ui.set_media_title(SharedString::from(info.title.clone()));
            ui.set_duration_label(SharedString::from(fmt_time(info.duration)));
            ui.set_position(0.0);
            ui.set_time_label("0:00".into());
            ui.set_has_file(true);

            // Preferred-language auto selection (audio, then subtitles).
            if let Some(engine) = shared.engine.lock().unwrap().as_ref() {
                let cfg = aether_core::settings();
                auto_select_preferred(engine, &tracks, &cfg);
            }
            ui_sync::push_tracks(shared);
            ui_sync::push_playlist(shared);
            ui_sync::push_recents(shared);

            // Apply pending resume position (set when the file was opened).
            let resume = shared.state.lock().unwrap().resume_pending.take();
            if let Some(pos) = resume {
                if let Some(e) = shared.engine.lock().unwrap().as_ref() {
                    e.seek_absolute(pos, true);
                }
            }
            if let Some(e) = shared.engine.lock().unwrap().as_ref() {
                e.show_osd(&info.title);
            }
        }
        EngineEvent::PlaybackStateChanged(st) => match st {
            PlaybackState::Playing => {
                shared.state.lock().unwrap().playing = true;
                ui.set_playing(true);
            }
            PlaybackState::Paused => {
                shared.state.lock().unwrap().playing = false;
                ui.set_playing(false);
            }
            _ => {}
        },
        EngineEvent::EndFile { reason, error } => {
            if let Some(err) = error {
                set_status(shared, format!("Playback error: {err}"));
            } else if reason.contains("eof") {
                let path = shared.state.lock().unwrap().path.clone();
                if !path.is_empty() {
                    if let Ok(mut h) = shared.history.lock() {
                        h.clear_position(&path);
                    }
                }
            }
        }
        EngineEvent::Idle => {
            let mut st = shared.state.lock().unwrap();
            st.playing = false;
            st.has_file = false;
            st.duration = 0.0;
            st.path.clear();
            st.controls_visible = true;
            drop(st);
            // Back to the home screen: hide the native surface so Slint
            // content becomes visible again.
            if let Some(surface) = shared.surface.lock().unwrap().as_ref() {
                surface.hide();
            }
            ui.set_playing(false);
            ui.set_has_file(false);
            ui.set_position(0.0);
            ui.set_buffered(0.0);
            ui_sync::push_playlist(shared);
            ui_sync::push_recents(shared);
        }
        EngineEvent::Error(e) => set_status(shared, format!("{}: {e}", e.title())),
        EngineEvent::DurationChanged(d) => {
            shared.state.lock().unwrap().duration = d;
            ui.set_duration_label(SharedString::from(fmt_time(d)));
        }
        EngineEvent::VolumeChanged(v) => ui.set_volume(v as f32),
        EngineEvent::MuteChanged(m) => ui.set_muted(m),
        EngineEvent::TrackListChanged(_) => ui_sync::push_tracks(shared),
        EngineEvent::PlaylistChanged { .. } => ui_sync::push_playlist(shared),
        EngineEvent::HwdecChanged(h) => {
            shared.state.lock().unwrap().hwdec = h.clone();
            if h != "no" && !h.is_empty() {
                // subtle confirmation that hw decode engaged
            }
        }
        EngineEvent::TitleChanged(t) => {
            ui.set_media_title(SharedString::from(t.clone()));
            shared.state.lock().unwrap().title = t;
        }
        EngineEvent::StartFile | EngineEvent::PositionChanged(_) => {}
    }
}

fn auto_select_preferred(
    engine: &MpvEngine,
    tracks: &[aether_core::types::TrackInfo],
    cfg: &Settings,
) {
    let prefs = |s: &str| -> Vec<String> {
        s.split(',')
            .map(|x| x.trim().to_lowercase())
            .filter(|x| !x.is_empty())
            .collect()
    };

    // audio
    let audio_pref = prefs(&cfg.audio.preferred_languages);
    if !audio_pref.is_empty() {
        if let Some(best) = tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Audio)
            .find(|t| audio_pref.iter().any(|p| t.lang.to_lowercase().starts_with(p)))
        {
            let _ = engine.select_audio(Some(best.id));
        }
    }
    // subtitles
    let sub_pref = prefs(&cfg.subtitles.preferred_languages);
    if !sub_pref.is_empty() {
        if let Some(best) = tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Sub)
            .find(|t| sub_pref.iter().any(|p| t.lang.to_lowercase().starts_with(p)))
        {
            let _ = engine.select_subtitle(Some(best.id));
        }
    }
    // secondary subtitle default: first track that is not the primary
    if cfg.subtitles.enable_secondary {
        let subs: Vec<&aether_core::types::TrackInfo> =
            tracks.iter().filter(|t| t.kind == TrackKind::Sub).collect();
        if subs.len() > 1 {
            let primary = subs.iter().find(|t| t.is_selected).map(|t| t.id).unwrap_or(0);
            if let Some(other) = subs.iter().find(|t| t.id != primary) {
                let _ = engine.select_secondary_subtitle(Some(other.id));
            }
        }
    }
}

fn pump_surface_actions(shared: &Arc<Shared>) {
    let surface = shared.surface.lock().unwrap();
    let Some(surface) = surface.as_ref() else { return };
    for action in surface.take_actions() {
        match action {
            platform::SurfaceAction::MouseMove { .. } => {
                let mut st = shared.state.lock().unwrap();
                st.last_input = Instant::now();
                if !st.controls_visible {
                    st.controls_visible = true;
                    if let Some(ui) = shared.ui.upgrade() {
                        ui.set_controls_visible(true);
                    }
                }
            }
            platform::SurfaceAction::DoubleClick => {
                // honor the configurable mouse-dblclick binding
                let act = aether_core::settings()
                    .binding("mouse-dblclick")
                    .unwrap_or("toggle-fullscreen")
                    .to_string();
                if shared.pip.lock().unwrap().is_some() {
                    restore_from_pip(shared);
                } else {
                    match act.as_str() {
                        "toggle-play" => actions::execute(shared, &Action::TogglePlay),
                        _ => actions::execute(shared, &Action::ToggleFullscreen),
                    }
                }
            }
            platform::SurfaceAction::RightClick => actions::execute(shared, &Action::TogglePlay),
            platform::SurfaceAction::Wheel { delta, shift } => {
                let cfg = aether_core::settings();
                let mode = if shift {
                    cfg.binding("mouse-x2-wheel").unwrap_or("seek")
                } else {
                    cfg.binding("mouse-wheel").unwrap_or("volume")
                };
                match mode {
                    "seek" => actions::execute(shared, &Action::Seek(delta.signum() * cfg.playback.seek_step)),
                    _ => {
                        if let Some(e) = shared.engine.lock().unwrap().as_ref() {
                            let v = (e.get_volume() + delta * 0.3).clamp(0.0, 130.0);
                            e.set_volume(v);
                            e.show_osd(&format!("Volume {:.0}%", v));
                        }
                    }
                }
            }
        }
    }
}

fn sync_position(shared: &Arc<Shared>) {
    let (playing, dragging, duration) = {
        let st = shared.state.lock().unwrap();
        (st.playing, st.dragging, st.duration)
    };
    if !(playing || dragging) || duration <= 0.0 {
        return;
    }
    let engine_slot = shared.engine.lock().unwrap();
    let Some(engine) = engine_slot.as_ref() else { return };
    let Some(ui) = shared.ui.upgrade() else { return };
    if let Some(pos) = engine.get_position() {
        ui.set_position((pos / duration * 1000.0) as f32);
        ui.set_time_label(SharedString::from(fmt_time(pos)));
    }
    if let Some(cache) = engine.get_cache_time() {
        ui.set_buffered((cache / duration * 1000.0).clamp(0.0, 1000.0) as f32);
    }
}

fn sync_surface_rect(shared: &Arc<Shared>) {
    let hwnd = shared.hwnd.load(std::sync::atomic::Ordering::Relaxed);
    if hwnd == 0 {
        return;
    }
    let Some(ui) = shared.ui.upgrade() else { return };
    let size = ui.window().size(); // physical
    let scale = platform::get_window_scale(hwnd);

    let panel_open = {
        let ui_panel = ui.get_active_panel();
        !ui_panel.is_empty()
    };
    let panel_w = if ui.get_active_panel() == "settings" {
        PANEL_SETTINGS_LOGICAL
    } else {
        PANEL_LOGICAL
    };
    // Strip is shown exactly when the Slint control island is (see main.slint
    // `bar-shown`): a file is open, controls are visible and we are not in PiP.
    let strip = {
        let st = shared.state.lock().unwrap();
        if st.has_file && st.controls_visible && !shared.pip.lock().unwrap().is_some() {
            STRIP_LOGICAL
        } else {
            0.0
        }
    };

    // Panels dock to the RIGHT: the surface keeps x=0 and shrinks in width.
    let w = (size.width as i32 - (if panel_open { (panel_w * scale).round() as i32 } else { 0 })).max(1);
    let h = (size.height as i32 - (strip * scale).round() as i32).max(1);
    let rect = (0, 0, w, h);

    let changed = {
        let mut st = shared.state.lock().unwrap();
        let changed = st.last_surface != Some(rect);
        if changed {
            st.last_surface = Some(rect);
        }
        changed
    };
    if changed {
        if let Some(surface) = shared.surface.lock().unwrap().as_ref() {
            surface.set_rect(rect.0, rect.1, rect.2, rect.3);
        }
    }
}

fn sync_thumbnails(shared: &Arc<Shared>) {
    let thumb_slot = shared.thumbnailer.lock().unwrap();
    let Some(thumber) = thumb_slot.as_ref() else { return };

    // Drain finished results (cache hits and fresh frames alike).
    for res in thumber.poll() {
        apply_thumb(shared, res);
    }

    let cfg = aether_core::settings();
    if !cfg.playback.enable_thumbnails {
        return;
    }
    let (hover, dragging, has_file, path, time) = {
        let st = shared.state.lock().unwrap();
        (st.thumb_hover, st.dragging, st.has_file, st.path.clone(), st.thumb_time)
    };
    if !hover || dragging || !has_file || path.is_empty() || time < 0.0 {
        return;
    }
    let grid = (time / THUMB_BUCKET).floor() * THUMB_BUCKET;
    let new_request = {
        let mut st = shared.state.lock().unwrap();
        if st.thumb_grid != grid {
            st.thumb_grid = grid;
            true
        } else {
            false
        }
    };
    if new_request {
        thumber.request(&path, grid);
    }
}

fn apply_thumb(shared: &Arc<Shared>, res: ThumbResult) {
    let Some(ui) = shared.ui.upgrade() else { return };
    if let Ok(image) = slint::Image::load_from_path(&res.png) {
        ui.set_thumb(image);
        ui.set_thumb_time(SharedString::from(fmt_time(res.bucket)));
        ui.set_thumb_visible(true);
    }
}

fn sync_panels(shared: &Arc<Shared>) {
    let panel = {
        let Some(ui) = shared.ui.upgrade() else { return };
        ui.get_active_panel().to_string()
    };
    let now = Instant::now();
    match panel.as_str() {
        "info" => {
            let due = shared
                .state
                .lock()
                .unwrap()
                .info_at
                .map(|t| now.duration_since(t) > Duration::from_millis(1000))
                .unwrap_or(true);
            if due {
                shared.state.lock().unwrap().info_at = Some(now);
                ui_sync::push_media_info(shared);
            }
        }
        "playlist" => {
            let due = shared
                .state
                .lock()
                .unwrap()
                .playlist_at
                .map(|t| now.duration_since(t) > Duration::from_millis(1000))
                .unwrap_or(true);
            if due {
                shared.state.lock().unwrap().playlist_at = Some(now);
                ui_sync::push_playlist(shared);
                ui_sync::push_live_flags(shared);
            }
        }
        "audio" | "sub" => {
            let due = shared
                .state
                .lock()
                .unwrap()
                .flags_at
                .map(|t| now.duration_since(t) > Duration::from_millis(500))
                .unwrap_or(true);
            if due {
                shared.state.lock().unwrap().flags_at = Some(now);
                ui_sync::push_live_flags(shared);
                ui_sync::push_tracks(shared);
            }
        }
        _ => {}
    }
}

fn autohide_controls(shared: &Arc<Shared>) {
    let cfg = shared.cfg.clone();
    let mut st = shared.state.lock().unwrap();
    if st.fullscreen && st.playing && cfg.appearance.autohide_controls {
        if st.controls_visible && st.last_input.elapsed() > AUTOHIDE_AFTER {
            st.controls_visible = false;
            if let Some(ui) = shared.ui.upgrade() {
                ui.set_controls_visible(false);
            }
        }
    }
    let want_hidden = st.fullscreen && !st.controls_visible;
    if want_hidden != st.cursor_hidden {
        st.cursor_hidden = want_hidden;
        if let Some(surface) = shared.surface.lock().unwrap().as_ref() {
            surface.set_cursor_hidden(want_hidden);
        }
    }
}

fn expire_status(shared: &Arc<Shared>) {
    let expired = {
        let st = shared.state.lock().unwrap();
        st.status_at
            .map(|t| t.elapsed().as_millis() > 6000)
            .unwrap_or(false)
    };
    if expired {
        if let Some(ui) = shared.ui.upgrade() {
            ui.set_status_text("".into());
        }
        shared.state.lock().unwrap().status_at = None;
    }
}

fn save_history(shared: &Arc<Shared>) {
    let due = shared
        .state
        .lock()
        .unwrap()
        .history_at
        .map(|t| t.elapsed().as_millis() > 10_000)
        .unwrap_or(true);
    if !due {
        return;
    }
    shared.state.lock().unwrap().history_at = Some(Instant::now());
    let (path, title, duration) = {
        let st = shared.state.lock().unwrap();
        (st.path.clone(), st.title.clone(), st.duration)
    };
    if path.is_empty() {
        return;
    }
    if let Some(engine) = shared.engine.lock().unwrap().as_ref() {
        if let Some(pos) = engine.get_position() {
            if let Ok(mut h) = shared.history.lock() {
                h.upsert(&path, &title, pos, duration);
            }
        }
    }
}

// ----------------------------------------------------------------------
// Window modes
// ----------------------------------------------------------------------

pub fn toggle_fullscreen(shared: &Arc<Shared>) {
    let Some(ui) = shared.ui.upgrade() else { return };
    let going = !shared.state.lock().unwrap().fullscreen;
    ui.window().set_fullscreen(going);
    {
        let mut st = shared.state.lock().unwrap();
        st.fullscreen = going;
        st.controls_visible = true;
        st.last_input = Instant::now();
    }
    ui.set_fullscreen(going);
    ui.set_controls_visible(true);
}

pub fn toggle_pip(shared: &Arc<Shared>) {
    let hwnd = shared.hwnd.load(std::sync::atomic::Ordering::Relaxed);
    if hwnd == 0 {
        return;
    }
    let mut pip = shared.pip.lock().unwrap();
    if pip.is_some() {
        restore_from_pip(shared);
    } else {
        let Some(ui) = shared.ui.upgrade() else { return };
        if shared.state.lock().unwrap().fullscreen {
            ui.window().set_fullscreen(false);
            shared.state.lock().unwrap().fullscreen = false;
            ui.set_fullscreen(false);
        }
        match platform::enter_pip(hwnd) {
            Ok(snap) => {
                *pip = Some(snap);
                ui.set_pip(true);
                ui.set_controls_visible(false);
                shared.state.lock().unwrap().controls_visible = false;
            }
            Err(e) => set_status(shared, format!("{e}")),
        }
    }
}

fn restore_from_pip(shared: &Arc<Shared>) {
    let hwnd = shared.hwnd.load(std::sync::atomic::Ordering::Relaxed);
    let mut pip = shared.pip.lock().unwrap();
    if let Some(snap) = pip.take() {
        let _ = platform::restore_window(hwnd, &snap);
        if let Some(ui) = shared.ui.upgrade() {
            ui.set_pip(false);
            ui.set_controls_visible(true);
        }
        shared.state.lock().unwrap().controls_visible = true;
        shared.state.lock().unwrap().last_surface = None;
    }
}

pub fn toggle_topmost(shared: &Arc<Shared>) {
    let hwnd = shared.hwnd.load(std::sync::atomic::Ordering::Relaxed);
    if hwnd == 0 {
        return;
    }
    let going = !shared.state.lock().unwrap().topmost;
    if platform::set_always_on_top(hwnd, going).is_ok() {
        shared.state.lock().unwrap().topmost = going;
        if let Some(ui) = shared.ui.upgrade() {
            ui.set_topmost(going);
        }
    }
}

pub fn toggle_panel(shared: &Arc<Shared>, name: &str) {
    let Some(ui) = shared.ui.upgrade() else { return };
    let current = ui.get_active_panel().to_string();
    let next = if current == name { "" } else { name };
    ui.set_active_panel(SharedString::from(next));
    // opening a panel forces the control bar visible
    shared.state.lock().unwrap().controls_visible = true;
    ui.set_controls_visible(true);
    if next == "audio" || next == "sub" || next == "playlist" {
        ui_sync::push_live_flags(shared);
        ui_sync::push_tracks(shared);
    }
    shared.state.lock().unwrap().last_surface = None;
}

// ----------------------------------------------------------------------
// Opening media
// ----------------------------------------------------------------------

pub fn open_paths(shared: &Arc<Shared>, paths: &[String]) {
    if paths.is_empty() {
        return;
    }
    let engine_slot = shared.engine.lock().unwrap();
    match engine_slot.as_ref() {
        Some(engine) => {
            if let Err(e) = engine.load_playlist(paths, 0) {
                drop(engine_slot);
                set_status(shared, format!("{e}"));
                return;
            }
            drop(engine_slot);
            // Resume support for the first file.
            let cfg = aether_core::settings();
            if let Ok(h) = shared.history.lock() {
                if let Some(pos) = h.resume_position(&paths[0], cfg.general.auto_resume) {
                    shared.state.lock().unwrap().resume_pending = Some(pos);
                    set_status(
                        shared,
                        format!("Resuming at {} — press Home to start over", fmt_time(pos)),
                    );
                }
            }
        }
        None => {
            drop(engine_slot);
            set_status(shared, "Engine is still starting — try again in a second".into());
        }
    }
}

pub fn open_file_dialog() -> Vec<String> {
    const VIDEO_EXTS: &[&str] = &[
        "mp4", "mkv", "avi", "mov", "webm", "wmv", "flv", "m4v", "mpg", "mpeg", "ts", "m2ts",
        "ogv", "3gp", "mp3", "flac", "m4a", "wav", "ogg", "opus",
    ];
    rfd::FileDialog::new()
        .set_title("Open media files")
        .add_filter("Media files", VIDEO_EXTS)
        .add_filter("All files", &["*"])
        .pick_files()
        .map(|v| v.iter().map(|p| p.to_string_lossy().into_owned()).collect())
        .unwrap_or_default()
}

pub fn open_folder_dialog() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Open folder as playlist")
        .pick_folder()
}

pub fn scan_video_folder(folder: &PathBuf) -> Vec<String> {
    const VIDEO_EXTS: &[&str] = &[
        "mp4", "mkv", "avi", "mov", "webm", "wmv", "flv", "m4v", "mpg", "mpeg", "ts", "m2ts",
        "ogv", "3gp",
    ];
    let mut files: Vec<String> = std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.path().is_file())
                .map(|e| e.path().to_string_lossy().into_owned())
                .filter(|p| {
                    PathBuf::from(p)
                        .extension()
                        .map(|x| {
                            let e = x.to_string_lossy().to_lowercase();
                            VIDEO_EXTS.iter().any(|ext| e == *ext)
                        })
                        .unwrap_or(false)
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

// ----------------------------------------------------------------------
// Misc helpers used across modules
// ----------------------------------------------------------------------

pub fn set_status(shared: &Arc<Shared>, text: String) {
    if let Some(ui) = shared.ui.upgrade() {
        ui.set_status_text(SharedString::from(text));
    }
    shared.state.lock().unwrap().status_at = Some(Instant::now());
}

pub fn fmt_time(t: f64) -> String {
    let s = t.max(0.0) as u64;
    let h = s / 3600;
    let m = (s % 3600) / 60;
    let sec = s % 60;
    if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m}:{sec:02}")
    }
}

// ----------------------------------------------------------------------
// Callback wiring (UI → Rust)
// ----------------------------------------------------------------------

fn wire_callbacks(ui: &crate::MainWindow, shared: &Arc<Shared>) {
    ui.on_play_pause({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::TogglePlay)
    });
    ui.on_stop_playback({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::Stop)
    });
    ui.on_prev_file({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::Prev)
    });
    ui.on_next_file({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::Next)
    });
    ui.on_open_file({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::OpenFile)
    });
    ui.on_open_folder({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::OpenFolder)
    });
    ui.on_open_paths({
        let s = Arc::clone(shared);
        move |paths| {
            let owned: Vec<String> = paths.iter().map(|p| p.to_string()).collect();
            open_paths(&s, &owned);
        }
    });
    ui.on_open_recent({
        let s = Arc::clone(shared);
        move |path| {
            let p = path.to_string();
            open_paths(&s, &[p]);
        }
    });
    ui.on_open_audio_file({
        let s = Arc::clone(shared);
        move || {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Audio files", &["mp3", "flac", "m4a", "aac", "wav", "ogg", "opus", "wma", "ac3", "dts"])
                .add_filter("All files", &["*"])
                .pick_file()
            {
                if let Some(e) = s.engine.lock().unwrap().as_ref() {
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    match e.add_audio_file(&path.to_string_lossy(), &name, "") {
                        Ok(()) => {
                            e.show_osd("External audio loaded");
                            ui_sync::push_tracks(&s);
                        }
                        Err(err) => set_status(&s, format!("{err}")),
                    }
                }
            }
        }
    });
    ui.on_open_sub_file({
        let s = Arc::clone(shared);
        move || {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Subtitles", &["srt", "ass", "ssa", "vtt", "sub", "idx", "sup", "lrc", "srt.gz"])
                .add_filter("All files", &["*"])
                .pick_file()
            {
                if let Some(e) = s.engine.lock().unwrap().as_ref() {
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    match e.add_subtitle_file(&path.to_string_lossy(), "select", &name, "") {
                        Ok(()) => {
                            e.show_osd("Subtitle loaded");
                            ui_sync::push_tracks(&s);
                        }
                        Err(err) => set_status(&s, format!("{err}")),
                    }
                }
            }
        }
    });

    ui.on_seek_started({
        let s = Arc::clone(shared);
        move || s.state.lock().unwrap().dragging = true
    });
    ui.on_seek_moved({
        let s = Arc::clone(shared);
        move |_v| s.state.lock().unwrap().dragging = true
    });
    ui.on_seek_finished({
        let s = Arc::clone(shared);
        move |v| {
            let duration = s.state.lock().unwrap().duration;
            s.state.lock().unwrap().dragging = false;
            if duration > 0.0 {
                actions::execute(&s, &Action::SeekAbs(duration * v as f64 / 1000.0));
            }
        }
    });
    ui.on_timeline_hover({
        let s = Arc::clone(shared);
        move |v| {
            let mut st = s.state.lock().unwrap();
            st.thumb_hover = true;
            st.last_input = Instant::now();
            st.controls_visible = true;
            let duration = st.duration;
            let bucket = duration * v as f64 / 1000.0;
            st.thumb_time = bucket;
            drop(st);
            if let Some(ui) = s.ui.upgrade() {
                ui.set_thumb_time(SharedString::from(fmt_time(bucket)));
            }
        }
    });
    ui.on_timeline_unhover({
        let s = Arc::clone(shared);
        move || {
            let mut st = s.state.lock().unwrap();
            st.thumb_hover = false;
            st.thumb_time = -1.0;
            st.thumb_grid = -1.0;
            drop(st);
            if let Some(ui) = s.ui.upgrade() {
                ui.set_thumb_visible(false);
            }
        }
    });

    ui.on_volume_changed({
        let s = Arc::clone(shared);
        move |v| {
            if let Some(e) = s.engine.lock().unwrap().as_ref() {
                e.set_volume(v as f64);
            }
        }
    });
    ui.on_toggle_mute({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::ToggleMute)
    });
    ui.on_speed_up({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::SpeedUp)
    });
    ui.on_speed_down({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::SpeedDown)
    });
    ui.on_speed_reset({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::SpeedReset)
    });
    ui.on_frame_step({
        let s = Arc::clone(shared);
        move |fwd| actions::execute(&s, &Action::FrameStep(fwd))
    });
    ui.on_toggle_fullscreen({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::ToggleFullscreen)
    });
    ui.on_toggle_pip({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::TogglePip)
    });
    ui.on_toggle_topmost({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::ToggleTopmost)
    });
    ui.on_screenshot({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::Screenshot)
    });
    ui.on_quit_app({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::Quit)
    });
    ui.on_toggle_panel({
        let s = Arc::clone(shared);
        move |p| actions::execute(&s, &Action::TogglePanel(p.to_string()))
    });
    ui.on_toggle_loop_file({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::ToggleLoopFile)
    });
    ui.on_toggle_loop_playlist({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::ToggleLoopPlaylist)
    });
    ui.on_ab_a({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::AbA)
    });
    ui.on_ab_b({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::AbB)
    });
    ui.on_ab_clear({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::AbClear)
    });
    ui.on_chapter_prev({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::ChapterPrev)
    });
    ui.on_chapter_next({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::ChapterNext)
    });

    ui.on_select_audio({
        let s = Arc::clone(shared);
        move |id| {
            if let Some(e) = s.engine.lock().unwrap().as_ref() {
                let _ = e.select_audio(Some(id as u64));
            }
        }
    });
    ui.on_select_sub({
        let s = Arc::clone(shared);
        move |id| {
            if let Some(e) = s.engine.lock().unwrap().as_ref() {
                let _ = e.select_subtitle(Some(id as u64));
            }
        }
    });
    ui.on_select_sub_secondary({
        let s = Arc::clone(shared);
        move |id| {
            if let Some(e) = s.engine.lock().unwrap().as_ref() {
                let _ = e.select_secondary_subtitle(if id > 0 { Some(id as u64) } else { None });
            }
        }
    });
    ui.on_audio_delay_changed({
        let s = Arc::clone(shared);
        move |v| {
            if let Some(e) = s.engine.lock().unwrap().as_ref() {
                e.set_audio_delay(v as f64);
            }
        }
    });
    ui.on_device_changed({
        let s = Arc::clone(shared);
        move |i| {
            if let Some(e) = s.engine.lock().unwrap().as_ref() {
                if i == 0 {
                    e.set_audio_device("auto");
                } else {
                    let dev = e.list_audio_devices();
                    if let Some((name, _)) = dev.get(i as usize - 1) {
                        e.set_audio_device(name);
                    }
                }
            }
        }
    });
    ui.on_loudnorm_toggled({
        let s = Arc::clone(shared);
        move |on| {
            if let Some(e) = s.engine.lock().unwrap().as_ref() {
                if on {
                    let _ = e.command("af", &["set", "@aether-loudnorm:loudnorm"]);
                } else {
                    let _ = e.command("af", &["remove", "@aether-loudnorm"]);
                }
            }
            aether_core::with_settings(|cfg| cfg.audio.loudnorm = on);
        }
    });

    ui.on_sub_delay_changed({
        let s = Arc::clone(shared);
        move |v| {
            if let Some(e) = s.engine.lock().unwrap().as_ref() {
                e.set_sub_delay(v as f64);
            }
        }
    });
    ui.on_sub2_delay_changed({
        let s = Arc::clone(shared);
        move |v| {
            if let Some(e) = s.engine.lock().unwrap().as_ref() {
                e.set_secondary_sub_delay(v as f64);
            }
        }
    });
    ui.on_sub_style_changed({
        let s = Arc::clone(shared);
        move |key, value| apply_sub_style(&s, &key, &value)
    });
    ui.on_sub_style_reset({
        let s = Arc::clone(shared);
        move || {
            aether_core::with_settings(|cfg| cfg.subtitles = Default::default());
            let cfg = aether_core::settings();
            if let Some(e) = s.engine.lock().unwrap().as_ref() {
                aether_engine::engine::apply_subtitle_options(e.mpv(), &cfg.subtitles);
            }
            ui_sync::push_settings(&s);
        }
    });
    ui.on_sync_reset({
        let s = Arc::clone(shared);
        move || actions::execute(&s, &Action::SyncReset)
    });

    ui.on_enhanced({
        let s = Arc::clone(shared);
        move |key, value| apply_enhancement(&s, &key, value as f64)
    });
    ui.on_preset_applied({
        let s = Arc::clone(shared);
        move |name| apply_preset(&s, &name)
    });
    ui.on_video_reset({
        let s = Arc::clone(shared);
        move || {
            if let Some(e) = s.engine.lock().unwrap().as_ref() {
                e.reset_video_adjustments();
            }
            aether_core::with_settings(|cfg| cfg.video = Default::default());
            push_video_values(&s, &aether_core::settings().video);
        }
    });
    ui.on_aspect_changed({
        let s = Arc::clone(shared);
        move |i| {
            let aspect = ["auto", "16:9", "4:3", "2.35:1", "1.85:1", "5:4", "stretch"]
                .get(i as usize)
                .copied()
                .unwrap_or("auto");
            if let Some(e) = s.engine.lock().unwrap().as_ref() {
                let value = if aspect == "stretch" { "-1" } else { aspect };
                let _ = e.set_aspect(value);
            }
            aether_core::with_settings(|cfg| cfg.video.aspect = aspect.to_string());
            if let Some(ui) = s.ui.upgrade() {
                ui.set_aspect(SharedString::from(aspect));
                ui.set_aspect_index(i);
            }
        }
    });
    ui.on_zoom_changed({
        let s = Arc::clone(shared);
        move |v| {
            if let Some(e) = s.engine.lock().unwrap().as_ref() {
                e.set_zoom(v as f64);
            }
            aether_core::with_settings(|cfg| cfg.video.zoom = v as f64);
            if let Some(ui) = s.ui.upgrade() {
                ui.set_zoom(v);
            }
        }
    });
    ui.on_rotation_changed({
        let s = Arc::clone(shared);
        move |deg| {
            if let Some(e) = s.engine.lock().unwrap().as_ref() {
                e.set_rotation(deg as i64);
            }
            aether_core::with_settings(|cfg| cfg.video.rotation = deg as i32);
        }
    });
    ui.on_deinterlace_changed({
        let s = Arc::clone(shared);
        move |on| {
            if let Some(e) = s.engine.lock().unwrap().as_ref() {
                e.set_deinterlace(on);
            }
            aether_core::with_settings(|cfg| cfg.video.deinterlace = on);
        }
    });

    ui.on_playlist_play({
        let s = Arc::clone(shared);
        move |i| {
            if let Some(e) = s.engine.lock().unwrap().as_ref() {
                let _ = e.playlist_play_index(i as isize);
            }
        }
    });
    ui.on_playlist_remove({
        let s = Arc::clone(shared);
        move |i| {
            if let Some(e) = s.engine.lock().unwrap().as_ref() {
                let _ = e.remove_playlist_entry(i as usize);
                ui_sync::push_playlist(&s);
            }
        }
    });
    ui.on_playlist_clear({
        let s = Arc::clone(shared);
        move || {
            if let Some(e) = s.engine.lock().unwrap().as_ref() {
                let _ = e.clear_playlist();
                ui_sync::push_playlist(&s);
            }
        }
    });
    ui.on_playlist_shuffle({
        let s = Arc::clone(shared);
        move || {
            if let Some(e) = s.engine.lock().unwrap().as_ref() {
                let _ = e.playlist_shuffle();
                ui_sync::push_playlist(&s);
            }
        }
    });

    ui.on_setting_changed({
        let s = Arc::clone(shared);
        move |key, value| apply_setting(&s, &key, &value)
    });
    ui.on_shortcut_capture({
        let s = Arc::clone(shared);
        move |action| {
            s.state.lock().unwrap().capture_action = Some(action.to_string());
            if let Some(ui) = s.ui.upgrade() {
                ui.set_capture_action(SharedString::from(action.to_string()));
            }
        }
    });
    ui.on_shortcuts_reset({
        let s = Arc::clone(shared);
        move || {
            aether_core::with_settings(|cfg| {
                cfg.shortcuts.bindings = aether_core::config::default_bindings();
            });
            ui_sync::push_settings(&s);
            set_status(&s, "Shortcuts restored to defaults".into());
        }
    });
    ui.on_settings_reset({
        let s = Arc::clone(shared);
        move || {
            aether_core::with_settings(|cfg| *cfg = Settings::default());
            let cfg = aether_core::settings();
            if let Some(e) = s.engine.lock().unwrap().as_ref() {
                aether_engine::engine::apply_subtitle_options(e.mpv(), &cfg.subtitles);
            }
            ui_sync::push_settings(&s);
            set_status(&s, "All settings restored to defaults".into());
        }
    });

    ui.on_key_input({
        let s = Arc::clone(shared);
        move |text, ctrl, shift, alt| handle_key(&s, &text, ctrl, shift, alt)
    });
}

// ----------------------------------------------------------------------
// Setting / style / enhancement application
// ----------------------------------------------------------------------

fn apply_setting(shared: &Arc<Shared>, key: &str, value: &str) {
    aether_core::with_settings(|cfg| {
        match key {
            "general.auto-resume" => cfg.general.auto_resume = value == "1",
            "general.recent-max" => cfg.general.recent_files_max = value.parse().unwrap_or(50),
            "general.screenshot-format" => cfg.general.screenshot_format = value.to_string(),
            "general.screenshot-subtitles" => cfg.general.screenshot_subtitles = value == "1",
            "appearance.theme" => cfg.appearance.theme = value.to_string(),
            "appearance.accent" => cfg.appearance.accent = value.to_string(),
            "appearance.panel-opacity" => cfg.appearance.panel_opacity = value.parse().unwrap_or(92),
            "appearance.autohide-controls" => cfg.appearance.autohide_controls = value == "1",
            "playback.default-speed" => cfg.playback.default_speed = value.parse().unwrap_or(1.0),
            "playback.seek-step" => cfg.playback.seek_step = value.parse().unwrap_or(5.0),
            "playback.big-seek-step" => cfg.playback.big_seek_step = value.parse().unwrap_or(30.0),
            "playback.auto-play-next" => cfg.playback.auto_play_next = value == "1",
            "playback.quality-profile" => {
                cfg.playback.quality_profile = if value == "default" { String::new() } else { value.to_string() };
            }
            "playback.hwdec" => cfg.playback.hwdec = value.to_string(),
            "playback.enable-thumbnails" => cfg.playback.enable_thumbnails = value == "1",
            "playback.thumbnail-cache-mb" => cfg.playback.thumbnail_cache_mb = value.parse().unwrap_or(256),
            "audio.default-volume" => cfg.audio.default_volume = value.parse().unwrap_or(100.0),
            "audio.preferred-languages" => cfg.audio.preferred_languages = value.to_string(),
            "subtitles.preferred-languages" => cfg.subtitles.preferred_languages = value.to_string(),
            "subtitles.enable-secondary" => cfg.subtitles.enable_secondary = value == "1",
            "performance.demuxer-cache-mb" => cfg.performance.demuxer_cache_mb = value.parse().unwrap_or(64),
            "performance.thumbnail-idle-shutdown-ms" => {
                cfg.performance.thumbnail_idle_shutdown_ms = value.parse().unwrap_or(1500);
            }
            "advanced.extra-mpv-options" => {
                cfg.advanced.extra_mpv_options = value
                    .split(';')
                    .map(|x| x.trim().to_string())
                    .filter(|x| !x.is_empty())
                    .collect();
            }
            "advanced.mpv-log" => cfg.advanced.mpv_log = value == "1",
            _ => {}
        }
    });

    // Live application for the settings that can change without a restart.
    let cfg = aether_core::settings();
    match key {
        "appearance.theme" | "appearance.accent" | "appearance.panel-opacity" => {
            ui_sync::apply_palette(shared, &cfg);
            ui_sync::push_settings(shared);
        }
        "playback.hwdec" => {
            if let Some(e) = shared.engine.lock().unwrap().as_ref() {
                e.set_hwdec(&cfg.playback.hwdec);
            }
        }
        "general.screenshot-format" => {
            if let Some(e) = shared.engine.lock().unwrap().as_ref() {
                let _ = e.set_property_string("screenshot-format", &cfg.general.screenshot_format);
            }
        }
        "playback.enable-thumbnails" => {
            let mut slot = shared.thumbnailer.lock().unwrap();
            if cfg.playback.enable_thumbnails {
                if slot.is_none() {
                    *slot = Some(Thumbnailer::spawn(
                        paths::thumb_cache_dir(),
                        cfg.performance.thumbnail_idle_shutdown_ms,
                    ));
                }
            } else {
                if let Some(t) = slot.take() {
                    t.shutdown();
                }
            }
        }
        "audio.default-volume" => {
            if let Some(e) = shared.engine.lock().unwrap().as_ref() {
                e.set_volume(cfg.audio.default_volume);
            }
        }
        "advanced.extra-mpv-options" | "performance.demuxer-cache-mb" => {
            set_status(shared, "Applied after the next app start".into());
        }
        _ => {}
    }
}

fn apply_sub_style(shared: &Arc<Shared>, key: &str, value: &str) {
    aether_core::with_settings(|cfg| match key {
        "font" => cfg.subtitles.font = value.to_string(),
        "size" => cfg.subtitles.font_size_percent = value.parse().unwrap_or(55),
        "color" => cfg.subtitles.color = value.to_string(),
        "border-size" => cfg.subtitles.border_size = value.parse().unwrap_or(3),
        "bg-opacity" => cfg.subtitles.background_opacity = value.parse().unwrap_or(0),
        "pos" => cfg.subtitles.position = value.parse().unwrap_or(100),
        "secondary-pos" => cfg.subtitles.secondary_position = value.parse().unwrap_or(5),
        _ => {}
    });
    let cfg = aether_core::settings();
    if let Some(e) = shared.engine.lock().unwrap().as_ref() {
        aether_engine::engine::apply_subtitle_options(e.mpv(), &cfg.subtitles);
    }
    ui_sync::push_settings(shared);
}

fn apply_enhancement(shared: &Arc<Shared>, key: &str, value: f64) {
    let res = {
        let engine_slot = shared.engine.lock().unwrap();
        let Some(e) = engine_slot.as_ref() else { return };
        match key {
            "brightness" => e.set_brightness(value),
            "contrast" => e.set_contrast(value),
            "saturation" => e.set_saturation(value),
            "gamma" => e.set_gamma(value),
            "hue" => e.set_hue(value),
            "sharpen" => e.set_sharpen(value),
            "color-temp" => e.set_color_temp(value),
            "noise" => e.set_noise_reduction(value),
            _ => Ok(()),
        }
    };
    if let Err(err) = res {
        set_status(shared, format!("{err}"));
        return;
    }
    aether_core::with_settings(|cfg| match key {
        "brightness" => cfg.video.brightness = value,
        "contrast" => cfg.video.contrast = value,
        "saturation" => cfg.video.saturation = value,
        "gamma" => cfg.video.gamma = value,
        "hue" => cfg.video.hue = value,
        "sharpen" => cfg.video.sharpen = value,
        "color-temp" => cfg.video.color_temp = value,
        "noise" => cfg.video.noise_reduction = value,
        _ => {}
    });
    if let Some(ui) = shared.ui.upgrade() {
        match key {
            "brightness" => ui.set_brightness(value as f32),
            "contrast" => ui.set_contrast(value as f32),
            "saturation" => ui.set_saturation(value as f32),
            "gamma" => ui.set_gamma(value as f32),
            "hue" => ui.set_hue(value as f32),
            "sharpen" => ui.set_sharpen(value as f32),
            "color-temp" => ui.set_color_temp(value as f32),
            "noise" => ui.set_noise(value as f32),
            _ => {}
        }
    }
}

fn push_video_values(shared: &Arc<Shared>, v: &aether_core::config::VideoSettings) {
    let Some(ui) = shared.ui.upgrade() else { return };
    ui.set_brightness(v.brightness as f32);
    ui.set_contrast(v.contrast as f32);
    ui.set_saturation(v.saturation as f32);
    ui.set_gamma(v.gamma as f32);
    ui.set_hue(v.hue as f32);
    ui.set_sharpen(v.sharpen as f32);
    ui.set_color_temp(v.color_temp as f32);
    ui.set_noise(v.noise_reduction as f32);
    ui.set_zoom(v.zoom as f32);
    ui.set_deinterlace(v.deinterlace);
}

fn apply_preset(shared: &Arc<Shared>, name: &str) {
    let preset = match name {
        "vivid" => (0.0, 15.0, 30.0, 0.0, 0.0, 25.0, 0.0, 0.0),
        "cinema" => (0.0, 12.0, -8.0, -3.0, 0.0, 10.0, 25.0, 0.0),
        "night" => (-12.0, -5.0, -18.0, 6.0, 0.0, 0.0, 35.0, 0.0),
        _ => (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0), // neutral
    };
    {
        let engine_slot = shared.engine.lock().unwrap();
        let Some(e) = engine_slot.as_ref() else { return };
        let _ = e.set_brightness(preset.0);
        let _ = e.set_contrast(preset.1);
        let _ = e.set_saturation(preset.2);
        let _ = e.set_gamma(preset.3);
        let _ = e.set_hue(preset.4);
        let _ = e.set_sharpen(preset.5);
        let _ = e.set_color_temp(preset.6);
        let _ = e.set_noise_reduction(preset.7);
    }
    aether_core::with_settings(|cfg| {
        cfg.video.brightness = preset.0;
        cfg.video.contrast = preset.1;
        cfg.video.saturation = preset.2;
        cfg.video.gamma = preset.3;
        cfg.video.hue = preset.4;
        cfg.video.sharpen = preset.5;
        cfg.video.color_temp = preset.6;
        cfg.video.noise_reduction = preset.7;
    });
    push_video_values(shared, &aether_core::settings().video);
}

// ----------------------------------------------------------------------
// Keyboard
// ----------------------------------------------------------------------

fn handle_key(shared: &Arc<Shared>, text: &str, ctrl: bool, shift: bool, alt: bool) {
    // Shortcut capture mode takes priority.
    if let Some(action) = shared.state.lock().unwrap().capture_action.clone() {
        let chord = actions::chord_from_event(text, ctrl, shift, alt);
        if !chord.is_empty() && text != "Escape" {
            aether_core::with_settings(|cfg| {
                cfg.shortcuts.bindings.insert(action.clone(), chord.clone());
            });
            set_status(shared, format!("\"{}\" bound to {chord}", actions::action_label(&action)));
        }
        shared.state.lock().unwrap().capture_action = None;
        if let Some(ui) = shared.ui.upgrade() {
            ui.set_capture_action("".into());
        }
        ui_sync::push_settings(shared);
        return;
    }

    // Escape: contextual close (capture > fullscreen > pip > panel)
    if text == "Escape" {
        let st = shared.state.lock().unwrap();
        let fullscreen = st.fullscreen;
        drop(st);
        if fullscreen {
            actions::execute(shared, &Action::ToggleFullscreen);
            return;
        }
        if shared.pip.lock().unwrap().is_some() {
            restore_from_pip(shared);
            return;
        }
        if let Some(ui) = shared.ui.upgrade() {
            if !ui.get_active_panel().is_empty() {
                ui.set_active_panel("".into());
                return;
            }
        }
    }

    let chord = actions::chord_from_event(text, ctrl, shift, alt);
    if let Some(action) = actions::resolve(shared, &chord) {
        actions::execute(shared, &action);
    }
}
