//! Persistent configuration, stored as human-editable TOML.
//!
//! Every field has a sensible default so the file may be deleted at any time;
//! unknown keys from older versions are ignored. The settings window writes
//! back through [`crate::with_settings`].

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::paths;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GeneralSettings {
    /// Automatically resume the previous position when reopening a file.
    pub auto_resume: bool,
    /// Show splash of last position? (kept for future)
    pub remember_recent_files: bool,
    pub recent_files_max: usize,
    /// Screenshot naming template (mpv template syntax).
    pub screenshot_format: String,
    /// Save screenshots with subtitles burned in.
    pub screenshot_subtitles: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSettings {
    /// "dark" | "light"
    pub theme: String,
    /// Accent color as #RRGGBB.
    pub accent: String,
    /// Extra window transparency 0..100 (100 = opaque).
    pub panel_opacity: i32,
    /// Hide the control bar automatically during playback.
    pub autohide_controls: bool,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            accent: "#4FA3FF".into(),
            panel_opacity: 92,
            autohide_controls: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaybackSettings {
    /// Default playback speed multiplier.
    pub default_speed: f64,
    /// Small seek step in seconds.
    pub seek_step: f64,
    /// Large seek step in seconds.
    pub big_seek_step: f64,
    /// Continue to the next playlist entry automatically.
    pub auto_play_next: bool,
    /// mpv quality profile: "" | "fast" | "high-quality"
    pub quality_profile: String,
    /// mpv --hwdec value; auto-safe is the reliable default.
    pub hwdec: String,
    /// Enable hover thumbnails on the seek bar.
    pub enable_thumbnails: bool,
    /// Thumbnail disk cache limit in MiB.
    pub thumbnail_cache_mb: u64,
    /// Remember window size between sessions.
    pub remember_window_size: bool,
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self {
            default_speed: 1.0,
            seek_step: 5.0,
            big_seek_step: 30.0,
            auto_play_next: true,
            quality_profile: String::new(),
            hwdec: "auto-safe".into(),
            enable_thumbnails: true,
            thumbnail_cache_mb: 256,
            remember_window_size: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSettings {
    pub default_volume: f64,
    /// Comma separated preferred language tags, e.g. "per,fa,en".
    pub preferred_languages: String,
    /// mpv audio-device, "auto" by default.
    pub audio_device: String,
    /// Normalize loudness (mpv loudnorm) — optional.
    pub loudnorm: bool,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            default_volume: 100.0,
            preferred_languages: String::new(),
            audio_device: "auto".into(),
            loudnorm: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubtitleSettings {
    /// libass font family for subs rendered by mpv.
    pub font: String,
    /// Font size in percent relative to video height.
    pub font_size_percent: i32,
    /// Primary text color #RRGGBB.
    pub color: String,
    /// Outline / border color #RRGGBB.
    pub border_color: String,
    /// Border width.
    pub border_size: i32,
    /// Box behind text opacity 0..100.
    pub background_opacity: i32,
    /// Vertical position of the primary subtitle 0..150.
    pub position: i32,
    /// Vertical position of the secondary subtitle 0..150.
    pub secondary_position: i32,
    /// Enable the secondary subtitle slot.
    pub enable_secondary: bool,
    /// Autoload external subtitle files found next to the video.
    pub autoload_external: bool,
    /// Comma separated preferred subtitle languages.
    pub preferred_languages: String,
}

impl Default for SubtitleSettings {
    fn default() -> Self {
        Self {
            font: String::new(), // empty = libass default
            font_size_percent: 55,
            color: "#FFFFFF".into(),
            border_color: "#000000".into(),
            border_size: 3,
            background_opacity: 0,
            position: 100,
            secondary_position: 5,
            enable_secondary: true,
            autoload_external: true,
            preferred_languages: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoSettings {
    pub brightness: f64,
    pub contrast: f64,
    pub saturation: f64,
    pub gamma: f64,
    pub hue: f64,
    /// mpv --sharpen (0..100 on recent builds).
    pub sharpen: f64,
    /// Color temperature -100 (cold) .. 100 (warm), implemented via vf.
    pub color_temp: f64,
    /// Temporal noise reduction strength 0 (off) .. 100, implemented via vf.
    pub noise_reduction: f64,
    /// Video zoom factor 1.0 = fit.
    pub zoom: f64,
    /// Pan X / Y -100..100 percent.
    pub pan_x: f64,
    pub pan_y: f64,
    /// Aspect override: "auto" | ratio string | "16:9" | ...
    pub aspect: String,
    /// Rotation in degrees (0/90/180/270).
    pub rotation: i32,
    /// Deinterlace toggle.
    pub deinterlace: bool,
}

impl Default for VideoSettings {
    fn default() -> Self {
        Self {
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            gamma: 0.0,
            hue: 0.0,
            sharpen: 0.0,
            color_temp: 0.0,
            noise_reduction: 0.0,
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            aspect: "auto".into(),
            rotation: 0,
            deinterlace: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PerformanceSettings {
    /// mpv demuxer cache size in MiB.
    pub demuxer_cache_mb: i64,
    /// Shutdown the thumbnail engine after this many idle milliseconds.
    pub thumbnail_idle_shutdown_ms: u64,
    /// Try hardware decoding first and fall back to software on failure.
    pub hw_fallback: bool,
}

impl Default for PerformanceSettings {
    fn default() -> Self {
        Self {
            demuxer_cache_mb: 64,
            thumbnail_idle_shutdown_ms: 1500,
            hw_fallback: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AdvancedSettings {
    /// Extra mpv options passed verbatim: `["option=value", ...]`.
    pub extra_mpv_options: Vec<String>,
    /// Enable mpv debug log to a file next to settings.
    pub mpv_log: bool,
}

impl Default for AdvancedSettings {
    fn default() -> Self {
        Self {
            extra_mpv_options: Vec::new(),
            mpv_log: false,
        }
    }
}

/// Keyboard shortcuts: action id -> key chord string.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShortcutSettings {
    pub bindings: BTreeMap<String, String>,
}

impl Default for ShortcutSettings {
    fn default() -> Self {
        Self {
            bindings: default_bindings(),
        }
    }
}

/// Default keyboard + mouse bindings.
pub fn default_bindings() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("toggle-play".into(), "Space".into()),
        ("stop".into(), "Backspace".into()),
        ("seek-back".into(), "Left".into()),
        ("seek-forward".into(), "Right".into()),
        ("seek-back-big".into(), "Shift+Left".into()),
        ("seek-forward-big".into(), "Shift+Right".into()),
        ("frame-step".into(), ".".into()),
        ("frame-step-back".into(), ",".into()),
        ("volume-up".into(), "Up".into()),
        ("volume-down".into(), "Down".into()),
        ("toggle-mute".into(), "M".into()),
        ("next-file".into(), "PageDown".into()),
        ("prev-file".into(), "PageUp".into()),
        ("speed-up".into(), "]".into()),
        ("speed-down".into(), "[".into()),
        ("speed-reset".into(), "\\".into()),
        ("toggle-fullscreen".into(), "F".into()),
        ("toggle-pip".into(), "P".into()),
        ("toggle-topmost".into(), "T".into()),
        ("screenshot".into(), "S".into()),
        ("open-file".into(), "Ctrl+O".into()),
        ("open-folder".into(), "Ctrl+Shift+O".into()),
        ("toggle-playlist".into(), "L".into()),
        ("toggle-settings".into(), "Ctrl+,".into()),
        ("toggle-info".into(), "Tab".into()),
        ("toggle-enhance".into(), "E".into()),
        ("toggle-audio-menu".into(), "A".into()),
        ("toggle-sub-menu".into(), "V".into()),
        ("next-chapter".into(), "Ctrl+Right".into()),
        ("prev-chapter".into(), "Ctrl+Left".into()),
        ("audio-delay-up".into(), "Ctrl+]".into()),
        ("audio-delay-down".into(), "Ctrl+[".into()),
        ("sub-delay-up".into(), "Z".into()),
        ("sub-delay-down".into(), "X".into()),
        ("sync-reset".into(), "Ctrl+R".into()),
        ("ab-loop-a".into(), "G".into()),
        ("ab-loop-b".into(), "H".into()),
        ("clear-ab-loop".into(), "Ctrl+G".into()),
        ("toggle-loop".into(), "Ctrl+L".into()),
        ("select-next-audio".into(), "Ctrl+A".into()),
        ("select-next-sub".into(), "Ctrl+S".into()),
        ("toggle-secondary-sub".into(), "Ctrl+V".into()),
        ("quit".into(), "Ctrl+Q".into()),
        // mouse actions are matched in the platform layer
        ("mouse-dblclick".into(), "toggle-fullscreen".into()),
        ("mouse-wheel".into(), "volume".into()),
        ("mouse-x2-wheel".into(), "seek".into()),
    ])
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Settings {
    pub general: GeneralSettings,
    pub appearance: AppearanceSettings,
    pub playback: PlaybackSettings,
    pub audio: AudioSettings,
    pub subtitles: SubtitleSettings,
    pub video: VideoSettings,
    pub performance: PerformanceSettings,
    pub shortcuts: ShortcutSettings,
    pub advanced: AdvancedSettings,
}

impl Settings {
    fn config_file() -> PathBuf {
        paths::config_dir().join("settings.toml")
    }

    /// Load settings from disk, falling back to defaults.
    pub fn load() -> Self {
        let path = Self::config_file();
        match std::fs::read_to_string(&path) {
            Ok(text) => match toml::from_str::<Settings>(&text) {
                Ok(s) => {
                    log::debug!("settings loaded from {}", path.display());
                    s
                }
                Err(e) => {
                    log::warn!("invalid settings file {}: {e}; using defaults", path.display());
                    Settings::default()
                }
            },
            Err(_) => Settings::default(),
        }
    }

    /// Persist to disk (atomic replace).
    pub fn save(&self) {
        let path = Self::config_file();
        if let Ok(text) = toml::to_string_pretty(self) {
            let tmp = path.with_extension("toml.tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }

    /// Look up the key chord bound to an action.
    pub fn binding(&self, action: &str) -> Option<&str> {
        self.shortcuts.bindings.get(action).map(|s| s.as_str())
    }
}
