//! The main libmpv engine wrapper.

use std::path::Path;
use std::sync::mpsc::Sender;
use std::sync::Arc;

use aether_core::error::{AppError, AppResult};
use aether_core::events::EngineEvent;
use aether_core::types::*;
use libmpv2::events::{Event, PropertyData};
use libmpv2::{Format, Mpv};
use serde_json::Value;

/// Options applied at engine construction (before `mpv_initialize`).
#[derive(Debug, Clone, Default)]
pub struct EngineOptions {
    /// Native window handle (HWND) to render into. None = audio only.
    pub wid: Option<i64>,
    pub hwdec: String,
    pub demuxer_cache_mb: i64,
    pub quality_profile: String,
    pub default_volume: f64,
    pub audio_device: String,
    pub loudnorm: bool,
    pub subtitle: aether_core::config::SubtitleSettings,
    pub extra_mpv_options: Vec<String>,
}

pub struct MpvEngine {
    mpv: Arc<Mpv>,
}

impl MpvEngine {
    /// Create the engine and start the event pump thread.
    pub fn new(opts: EngineOptions, events_tx: Sender<EngineEvent>) -> AppResult<Self> {
        let subtitle = opts.subtitle.clone();
        let mpv = Mpv::with_initializer(|init| {
            // Static embedding options. The libmpv profile already disables
            // terminal access, config files and key bindings; make the rest
            // explicit so mpv never fights our own UI.
            init.set_option("osc", "no")?;
            init.set_option("osd-bar", "no")?;
            init.set_option("osd-level", "1")?;
            init.set_option("osd-duration", "900")?;
            init.set_option("input-default-bindings", "no")?;
            init.set_option("input-vo-keyboard", "no")?;
            init.set_option("input-cursor", "no")?;
            init.set_option("input-media-keys", "no")?;
            init.set_option("keep-open", "no")?;
            init.set_option("idle", "yes")?;
            init.set_option("audio-display", "no")?;
            if !opts.hwdec.is_empty() {
                init.set_option("hwdec", opts.hwdec.as_str())?;
            }
            if opts.demuxer_cache_mb > 0 {
                init.set_option(
                    "demuxer-max-bytes",
                    format!("{}MiB", opts.demuxer_cache_mb).as_str(),
                )?;
            }
            if !opts.quality_profile.is_empty() {
                // Builtin profiles: "fast" (low-end) or "high-quality".
                init.set_option("profile", opts.quality_profile.as_str())?;
            }
            if let Some(wid) = opts.wid {
                init.set_option("wid", wid)?;
            }
            if !opts.audio_device.is_empty() && opts.audio_device != "auto" {
                init.set_option("audio-device", opts.audio_device.as_str())?;
            }
            for extra in &opts.extra_mpv_options {
                if let Some((k, v)) = extra.split_once('=') {
                    if let Err(e) = init.set_option(k, v) {
                        log::warn!("extra mpv option '{extra}' failed: {e}");
                    }
                }
            }
            Ok(())
        })
        .map_err(|e| AppError::EngineUnavailable(format!("{e}")))?;

        let mpv = Arc::new(mpv);

        // Runtime defaults that are regular properties.
        let _ = mpv.set_property("volume", opts.default_volume.clamp(0.0, 130.0));
        if opts.loudnorm {
            let _ = mpv.command("af", &["set", "@aether-loudnorm:loudnorm"]);
        }
        apply_subtitle_options(&mpv, &subtitle);

        // Observe discrete properties. time-pos is intentionally NOT observed
        // (it changes every frame); the UI polls it on a slow timer instead.
        let _ = mpv.observe_property("pause", Format::Flag, OBS_PAUSE);
        let _ = mpv.observe_property("idle-active", Format::Flag, OBS_IDLE);
        let _ = mpv.observe_property("duration", Format::Double, OBS_DURATION);
        let _ = mpv.observe_property("volume", Format::Double, OBS_VOLUME);
        let _ = mpv.observe_property("mute", Format::Flag, OBS_MUTE);
        let _ = mpv.observe_property("hwdec-current", Format::String, OBS_HWDEC);
        let _ = mpv.observe_property("track-list", Format::String, OBS_TRACKS);
        let _ = mpv.observe_property("playlist-count", Format::Int64, OBS_PLAYLIST_COUNT);
        let _ = mpv.observe_property(
            "playlist-current-pos",
            Format::Int64,
            OBS_PLAYLIST_CURRENT,
        );
        let _ = mpv.observe_property("media-title", Format::String, OBS_TITLE);
        let _ = mpv.observe_property("eof-reached", Format::Flag, OBS_EOF);

        // Event pump thread: maps libmpv events onto EngineEvent.
        {
            let mpv = Arc::clone(&mpv);
            let tx = events_tx.clone();
            std::thread::Builder::new()
                .name("aether-mpv-events".into())
                .spawn(move || event_loop(&mpv, tx))
                .map_err(|e| AppError::Engine(format!("event thread: {e}")))?;
        }

        Ok(Self { mpv })
    }

    // ------------------------------------------------------------------
    // File / playlist control
    // ------------------------------------------------------------------

    /// Replace the playlist with `paths` and start playing `start_index`.
    pub fn load_playlist(&self, paths: &[String], start_index: usize) -> AppResult<()> {
        if paths.is_empty() {
            return Ok(());
        }
        self.command("loadfile", &[paths[0].as_str(), "replace"])?;
        for p in &paths[1..] {
            self.command("loadfile", &[p.as_str(), "append"])?;
        }
        if start_index > 0 && start_index < paths.len() {
            self.command("playlist-play-index", &[&start_index.to_string()])?;
        }
        Ok(())
    }

    /// Append files to the playlist without interrupting playback.
    pub fn append_to_playlist(&self, paths: &[String]) -> AppResult<()> {
        for p in paths {
            self.command("loadfile", &[p.as_str(), "append"])?;
        }
        Ok(())
    }

    pub fn open_file(&self, path: &str) -> AppResult<()> {
        if !Path::new(path).exists() {
            return Err(AppError::FileNotFound(path.to_string()));
        }
        self.command("loadfile", &[path, "replace"])?;
        Ok(())
    }

    /// Append an external file to the playlist.
    pub fn enqueue_file(&self, path: &str) -> AppResult<()> {
        if !Path::new(path).exists() {
            return Err(AppError::FileNotFound(path.to_string()));
        }
        self.command("loadfile", &[path, "append"])?;
        Ok(())
    }

    pub fn remove_playlist_entry(&self, index: usize) -> AppResult<()> {
        self.command("playlist-remove", &[&index.to_string()])?;
        Ok(())
    }

    pub fn clear_playlist(&self) -> AppResult<()> {
        // playlist-clear keeps the current file; that is the friendly behavior.
        self.command("playlist-clear", &[])?;
        Ok(())
    }

    pub fn playlist_next(&self) -> AppResult<()> {
        self.command("playlist-next", &["force"])?;
        Ok(())
    }

    pub fn playlist_prev(&self) -> AppResult<()> {
        self.command("playlist-prev", &["force"])?;
        Ok(())
    }

    pub fn playlist_play_index(&self, index: isize) -> AppResult<()> {
        self.command("playlist-play-index", &[&index.to_string()])?;
        Ok(())
    }

    pub fn playlist_shuffle(&self) -> AppResult<()> {
        self.command("playlist-shuffle", &[])?;
        Ok(())
    }

    /// Mirror of the engine playlist for the UI panel.
    pub fn get_playlist(&self) -> Vec<PlaylistEntry> {
        let current = self.get_property_i64("playlist-current-pos").unwrap_or(-1);
        match self.get_property_string("playlist") {
            Some(json) => parse_playlist(&json, current),
            None => Vec::new(),
        }
    }

    // ------------------------------------------------------------------
    // Basic playback
    // ------------------------------------------------------------------

    pub fn play(&self) {
        let _ = self.mpv.set_property("pause", false);
    }

    pub fn pause(&self) {
        let _ = self.mpv.set_property("pause", true);
    }

    pub fn toggle_play(&self) {
        let paused = self.get_property_bool("pause").unwrap_or(false);
        let _ = self.mpv.set_property("pause", !paused);
    }

    pub fn stop(&self) {
        let _ = self.mpv.command("stop", &[]);
    }

    pub fn is_paused(&self) -> bool {
        self.get_property_bool("pause").unwrap_or(true)
    }

    pub fn seek_absolute(&self, seconds: f64, exact: bool) {
        let target = format!("{:.3}", seconds.max(0.0));
        let flags = if exact { "absolute+exact" } else { "absolute" };
        if self
            .mpv
            .command("seek", &[target.as_str(), flags])
            .is_err()
        {
            let _ = self.mpv.command("seek", &[target.as_str(), "absolute"]);
        }
    }

    pub fn seek_relative(&self, seconds: f64) {
        let delta = format!("{:.3}", seconds);
        let _ = self.mpv.command("seek", &[delta.as_str(), "relative"]);
    }

    pub fn step_frame(&self, forward: bool) {
        let cmd = if forward { "frame-step" } else { "frame-back-step" };
        let _ = self.mpv.command(cmd, &[]);
    }

    pub fn set_speed(&self, speed: f64) {
        let _ = self.mpv.set_property("speed", speed.clamp(0.01, 100.0));
    }

    pub fn get_speed(&self) -> f64 {
        self.get_property_f64("speed").unwrap_or(1.0)
    }

    pub fn get_position(&self) -> Option<f64> {
        self.get_property_f64("time-pos")
    }

    pub fn get_duration(&self) -> Option<f64> {
        self.get_property_f64("duration")
    }

    /// Seconds of demuxed video buffered ahead of the play position.
    pub fn get_cache_time(&self) -> Option<f64> {
        self.get_property_f64("demuxer-cache-time")
    }

    pub fn set_volume(&self, volume: f64) {
        let _ = self.mpv.set_property("volume", volume.clamp(0.0, 130.0));
    }

    pub fn get_volume(&self) -> f64 {
        self.get_property_f64("volume").unwrap_or(100.0)
    }

    pub fn set_mute(&self, mute: bool) {
        let _ = self.mpv.set_property("mute", mute);
    }

    pub fn get_mute(&self) -> bool {
        self.get_property_bool("mute").unwrap_or(false)
    }

    /// Show a short OSD message on top of the video (engine-rendered, zero UI cost).
    pub fn show_osd(&self, text: &str) {
        let _ = self.mpv.command("show-text", &[text, "900", "0"]);
    }

    // ------------------------------------------------------------------
    // Looping and A-B repeat
    // ------------------------------------------------------------------

    pub fn set_loop_file(&self, on: bool) {
        let _ = self
            .mpv
            .set_property("loop-file", if on { "inf" } else { "no" });
    }

    pub fn get_loop_file(&self) -> bool {
        matches!(
            self.get_property_string("loop-file").as_deref(),
            Some("inf") | Some("-1")
        )
    }

    pub fn set_loop_playlist(&self, on: bool) {
        let _ = self
            .mpv
            .set_property("loop-playlist", if on { "inf" } else { "no" });
    }

    pub fn get_loop_playlist(&self) -> bool {
        matches!(
            self.get_property_string("loop-playlist").as_deref(),
            Some("inf") | Some("-1")
        )
    }

    pub fn set_ab_loop(&self, loop_points: AbLoop) {
        let a = loop_points
            .a
            .map(|v| format!("{v:.3}"))
            .unwrap_or_else(|| "no".into());
        let b = loop_points
            .b
            .map(|v| format!("{v:.3}"))
            .unwrap_or_else(|| "no".into());
        let _ = self.mpv.set_property("ab-loop-a", a.as_str());
        let _ = self.mpv.set_property("ab-loop-b", b.as_str());
    }

    pub fn get_ab_loop(&self) -> AbLoop {
        AbLoop {
            a: self.parse_time(&self.get_property_string("ab-loop-a")),
            b: self.parse_time(&self.get_property_string("ab-loop-b")),
        }
    }

    fn parse_time(&self, s: &Option<String>) -> Option<f64> {
        s.as_deref().and_then(|v| v.parse::<f64>().ok())
    }

    // ------------------------------------------------------------------
    // Chapters
    // ------------------------------------------------------------------

    pub fn chapter_count(&self) -> usize {
        self.get_property_string("chapter-list")
            .and_then(|j| serde_json::from_str::<Value>(&j).ok())
            .and_then(|v| v.as_array().map(|a| a.len()))
            .unwrap_or(0)
    }

    pub fn set_chapter(&self, index: i64) {
        let _ = self.mpv.set_property("chapter", index);
    }

    pub fn next_chapter(&self) {
        let _ = self.mpv.command("add", &["chapter", "1"]);
    }

    pub fn prev_chapter(&self) {
        let _ = self.mpv.command("add", &["chapter", "-1"]);
    }

    // ------------------------------------------------------------------
    // Audio
    // ------------------------------------------------------------------

    pub fn select_audio(&self, track_id: Option<u64>) -> AppResult<()> {
        match track_id {
            Some(id) => self.mpv.set_property("aid", id as i64),
            None => self.mpv.set_property("aid", "no"),
        }
        .map_err(|e| AppError::AudioTrack(format!("{e}")))
    }

    /// Add an external audio file and select it.
    pub fn add_audio_file(&self, path: &str, title: &str, lang: &str) -> AppResult<()> {
        if !Path::new(path).exists() {
            return Err(AppError::FileNotFound(path.to_string()));
        }
        self.command("audio-add", &[path, "select", title, lang])
            .map_err(|e| AppError::AudioTrack(format!("{e}")))
    }

    pub fn set_audio_delay(&self, delay: f64) {
        let _ = self.mpv.set_property("audio-delay", delay);
    }

    pub fn get_audio_delay(&self) -> f64 {
        self.get_property_f64("audio-delay").unwrap_or(0.0)
    }

    pub fn list_audio_devices(&self) -> Vec<(String, String)> {
        self.get_property_string("audio-device-list")
            .and_then(|j| serde_json::from_str::<Value>(&j).ok())
            .and_then(|v| {
                v.as_array().map(|items| {
                    items
                        .iter()
                        .filter_map(|it| {
                            Some((
                                it.get("name")?.as_str()?.to_string(),
                                it.get("description")?.as_str()?.to_string(),
                            ))
                        })
                        .collect()
                })
            })
            .unwrap_or_default()
    }

    pub fn set_audio_device(&self, name: &str) {
        let _ = self.mpv.set_property("audio-device", name);
    }

    // ------------------------------------------------------------------
    // Subtitles
    // ------------------------------------------------------------------

    pub fn select_subtitle(&self, track_id: Option<u64>) -> AppResult<()> {
        match track_id {
            Some(id) => self.mpv.set_property("sid", id as i64),
            None => self.mpv.set_property("sid", "no"),
        }
        .map_err(|e| AppError::Subtitle(format!("{e}")))
    }

    /// Select the secondary subtitle slot (0 = off).
    pub fn select_secondary_subtitle(&self, track_id: Option<u64>) -> AppResult<()> {
        match track_id {
            Some(id) => self.mpv.set_property("secondary-sid", id as i64),
            None => self.mpv.set_property("secondary-sid", "no"),
        }
        .map_err(|e| AppError::Subtitle(format!("{e}")))
    }

    pub fn set_secondary_sub_visibility(&self, visible: bool) {
        let _ = self.mpv.set_property("secondary-sub-visibility", visible);
    }

    /// Add an external subtitle file. flags: "select" | "auto" | "cached".
    pub fn add_subtitle_file(&self, path: &str, flags: &str, title: &str, lang: &str) -> AppResult<()> {
        if !Path::new(path).exists() {
            return Err(AppError::Subtitle(format!("file not found: {path}")));
        }
        self.command("sub-add", &[path, flags, title, lang])
            .map_err(|e| AppError::Subtitle(format!("{e}")))
    }

    pub fn remove_track(&self, track_id: u64) {
        let _ = self.mpv.command("sub-remove", &[&track_id.to_string()]);
    }

    pub fn set_sub_delay(&self, delay: f64) {
        let _ = self.mpv.set_property("sub-delay", delay);
    }

    pub fn get_sub_delay(&self) -> f64 {
        self.get_property_f64("sub-delay").unwrap_or(0.0)
    }

    pub fn set_secondary_sub_delay(&self, delay: f64) {
        let _ = self.mpv.set_property("secondary-sub-delay", delay);
    }

    pub fn get_secondary_sub_delay(&self) -> f64 {
        self.get_property_f64("secondary-sub-delay").unwrap_or(0.0)
    }

    // ------------------------------------------------------------------
    // Video adjustments / enhancement
    // ------------------------------------------------------------------

    fn set_eq(&self, prop: &str, value: f64) -> AppResult<()> {
        self.mpv
            .set_property(prop, value)
            .map_err(|e| AppError::Rendering(format!("{prop}: {e}")))
    }

    pub fn set_brightness(&self, v: f64) -> AppResult<()> {
        self.set_eq("brightness", v.clamp(-100.0, 100.0))
    }
    pub fn set_contrast(&self, v: f64) -> AppResult<()> {
        self.set_eq("contrast", v.clamp(-100.0, 100.0))
    }
    pub fn set_saturation(&self, v: f64) -> AppResult<()> {
        self.set_eq("saturation", v.clamp(-100.0, 100.0))
    }
    pub fn set_gamma(&self, v: f64) -> AppResult<()> {
        self.set_eq("gamma", v.clamp(-100.0, 100.0))
    }
    pub fn set_hue(&self, v: f64) -> AppResult<()> {
        self.set_eq("hue", v.clamp(-100.0, 100.0))
    }
    pub fn set_sharpen(&self, v: f64) -> AppResult<()> {
        self.set_eq("sharpen", v.clamp(0.0, 100.0))
    }

    pub fn get_eq(&self, prop: &str) -> f64 {
        self.get_property_f64(prop).unwrap_or(0.0)
    }

    /// Color temperature via a labeled lavfi colorbalance filter.
    /// -100 = cold, 0 = neutral, +100 = warm. Returns false when the filter
    /// graph is unavailable (reported to the UI once).
    pub fn set_color_temp(&self, temp: f64) -> AppResult<()> {
        // Remove previous filter first so repeated moves stay cheap.
        let _ = self.mpv.command("vf", &["remove", "@aether-temp"]);
        if temp.abs() < 0.5 {
            return Ok(());
        }
        let t = temp.clamp(-100.0, 100.0) / 100.0;
        let (rs, bs) = if t > 0.0 {
            (0.5 * t, -0.5 * t) // warm: more red, less blue
        } else {
            (-0.5 * -t, 0.5 * -t) // cold
        };
        let filter = format!("@aether-temp:lavfi=[colorbalance=rs={rs:.3}:bs={bs:.3}]");
        self.mpv
            .command("vf", &["set", filter.as_str()])
            .map_err(|e| AppError::Rendering(format!("color temperature: {e}")))
    }

    /// Temporal noise reduction via hqdn3d. strength 0..100.
    pub fn set_noise_reduction(&self, strength: f64) -> AppResult<()> {
        let _ = self.mpv.command("vf", &["remove", "@aether-nr"]);
        let s = strength.clamp(0.0, 100.0);
        if s < 0.5 {
            return Ok(());
        }
        let st = s / 100.0 * 8.0; // temporal luma strength
        let filter = format!("@aether-nr:lavfi=[hqdn3d=1.5:1.0:4.0:{st:.2}]");
        self.mpv
            .command("vf", &["set", filter.as_str()])
            .map_err(|e| AppError::Rendering(format!("noise reduction: {e}")))
    }

    /// Reset all image adjustments to neutral.
    pub fn reset_video_adjustments(&self) {
        for (p, v) in [
            ("brightness", 0.0),
            ("contrast", 0.0),
            ("saturation", 0.0),
            ("gamma", 0.0),
            ("hue", 0.0),
            ("sharpen", 0.0),
        ] {
            let _ = self.mpv.set_property(p, v);
        }
        let _ = self.mpv.command("vf", &["remove", "@aether-temp"]);
        let _ = self.mpv.command("vf", &["remove", "@aether-nr"]);
        let _ = self.mpv.set_property("video-zoom", 1.0);
        let _ = self.mpv.set_property("video-pan-x", 0.0);
        let _ = self.mpv.set_property("video-pan-y", 0.0);
        let _ = self.mpv.set_property("video-aspect-override", "no");
        let _ = self.mpv.set_property("video-rotate", "normal");
    }

    pub fn set_zoom(&self, zoom: f64) {
        let _ = self.mpv.set_property("video-zoom", zoom.clamp(0.5, 4.0));
    }

    pub fn set_pan(&self, x: f64, y: f64) {
        let _ = self.mpv.set_property("video-pan-x", x.clamp(-1.0, 1.0));
        let _ = self.mpv.set_property("video-pan-y", y.clamp(-1.0, 1.0));
    }

    /// Aspect override: "auto" resets to the container aspect.
    pub fn set_aspect(&self, aspect: &str) -> AppResult<()> {
        let value = if aspect == "auto" { "no" } else { aspect };
        self.mpv
            .set_property("video-aspect-override", value)
            .map_err(|e| AppError::Rendering(format!("aspect: {e}")))
    }

    pub fn set_rotation(&self, degrees: i64) {
        let _ = self.mpv.set_property("video-rotate", degrees.clamp(0, 359));
    }

    pub fn set_deinterlace(&self, on: bool) {
        let _ = self.mpv.set_property("deinterlace", on);
    }

    // ------------------------------------------------------------------
    // Hardware decoding and screenshots
    // ------------------------------------------------------------------

    pub fn set_hwdec(&self, value: &str) {
        let _ = self.mpv.set_property("hwdec", value);
    }

    pub fn hwdec_current(&self) -> String {
        self.get_property_string("hwdec-current").unwrap_or_default()
    }

    /// Capture a screenshot. `with_subtitles` burns the current subtitle in.
    pub fn screenshot_to_file(&self, path: &str, with_subtitles: bool) -> AppResult<()> {
        let mode = if with_subtitles { "subtitles" } else { "video" };
        self.mpv
            .command("screenshot-to-file", &[path, mode])
            .map_err(|e| AppError::Rendering(format!("screenshot: {e}")))
    }

    // ------------------------------------------------------------------
    // Information queries
    // ------------------------------------------------------------------

    pub fn get_tracks(&self) -> Vec<TrackInfo> {
        self.get_property_string("track-list")
            .and_then(|j| serde_json::from_str::<Value>(&j).ok())
            .map(|v| parse_track_list(&v))
            .unwrap_or_default()
    }

    pub fn get_media_info(&self) -> MediaInfo {
        let path = self.get_property_string("path").unwrap_or_default();
        let filename = Path::new(&path)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let file_size = self
            .get_property_i64("file-size")
            .filter(|v| *v > 0)
            .map(|v| v as u64)
            .unwrap_or_else(|| std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0));

        let video_params = self
            .get_property_string("video-params")
            .and_then(|j| serde_json::from_str::<Value>(&j).ok());

        let mut video = VideoParams {
            fps: self.get_property_f64("container-fps").unwrap_or(0.0),
            bitrate: self
                .get_property_i64("video-bitrate")
                .unwrap_or(0),
            hwdec: self.hwdec_current(),
            ..Default::default()
        };
        if let Some(p) = &video_params {
            video.width = p.get("w").and_then(as_u64).unwrap_or(0) as u32;
            video.height = p.get("h").and_then(as_u64).unwrap_or(0) as u32;
            video.aspect = p
                .get("aspect")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            video.pix_fmt = p
                .get("pixfmt")
                .and_then(as_str)
                .unwrap_or_default()
                .to_string();
            video.colorspace = p
                .get("colorspace")
                .and_then(as_str)
                .unwrap_or_default()
                .to_string();
            video.primaries = p
                .get("primaries")
                .and_then(as_str)
                .unwrap_or_default()
                .to_string();
            video.trc = p.get("gamma").and_then(as_str).unwrap_or_default().to_string();
            video.bit_depth = p
                .get("pixfmt")
                .and_then(as_str)
                .and_then(pixfmt_bit_depth)
                .unwrap_or(0);
        }
        if ["pq", "hlg"].contains(&video.trc.as_str()) {
            video.hdr = Some(video.trc.to_uppercase());
        }

        let tracks = self.get_tracks();
        if let Some(sel) = tracks.iter().find(|t| t.kind == TrackKind::Video && t.is_selected) {
            video.codec = sel.codec.clone();
        }
        video.decoder = self
            .get_property_string("current-tracks/video/decoder-desc")
            .unwrap_or_default();

        let mut audio = Vec::new();
        for t in tracks.iter().filter(|t| t.kind == TrackKind::Audio) {
            audio.push(AudioTrackParams {
                codec: t.codec.clone(),
                channels: t.channels.clone(),
                sample_rate: t.sample_rate,
                bitrate: 0,
            });
        }
        let mut subs = Vec::new();
        for t in tracks.iter().filter(|t| t.kind == TrackKind::Sub) {
            subs.push(SubTrackParams {
                codec: t.codec.clone(),
                lang: t.lang.clone(),
            });
        }

        let chapters = self
            .get_property_string("chapter-list")
            .and_then(|j| serde_json::from_str::<Value>(&j).ok())
            .map(|v| {
                v.as_array()
                    .map(|items| {
                        items
                            .iter()
                            .map(|it| Chapter {
                                title: it
                                    .get("title")
                                    .and_then(as_str)
                                    .unwrap_or("Chapter")
                                    .to_string(),
                                start: it.get("time").and_then(|v| v.as_f64()).unwrap_or(0.0),
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            })
            .unwrap_or_default();

        let title = self
            .get_property_string("media-title")
            .unwrap_or_else(|| filename.clone());

        MediaInfo {
            path,
            filename,
            title,
            file_format: self.get_property_string("file-format").unwrap_or_default(),
            container_format: self
                .get_property_string("container-format")
                .unwrap_or_default(),
            duration: self.get_property_f64("duration").unwrap_or(0.0),
            file_size,
            video,
            audio,
            subs,
            chapters,
            dropped_frames: self
                .get_property_i64("frame-drop-count")
                .unwrap_or(0) as u64,
            decoder_dropped_frames: self
                .get_property_i64("decoder-frame-drop-count")
                .unwrap_or(0) as u64,
            display_fps: self.get_property_f64("display-fps").unwrap_or(0.0),
        }
    }

    // ------------------------------------------------------------------
    // Development helpers (raw demuxer configuration for the probe)
    // ------------------------------------------------------------------

    /// Configure the next loadfile to be decoded as raw bgr24 video
    /// (used by the headless engine probe; harmless elsewhere).
    pub fn set_demuxer_rawvideo(&self) {
        for (k, v) in [
            ("demuxer", "rawvideo"),
            ("demuxer-rawvideo-w", "320"),
            ("demuxer-rawvideo-h", "240"),
            ("demuxer-rawvideo-format", "I420"),
            ("demuxer-rawvideo-fps", "15"),
        ] {
            let _ = self.mpv.set_property::<String>(k, v.to_string());
        }
    }

    /// Configure the next loadfile to be decoded as raw s16le stereo audio.
    pub fn set_demuxer_rawaudio(&self) {
        for (k, v) in [
            ("demuxer", "rawaudio"),
            ("demuxer-rawaudio-format", "s16le"),
            ("demuxer-rawaudio-rate", "44100"),
        ] {
            let _ = self.mpv.set_property::<String>(k, v.to_string());
        }
    }

    // ------------------------------------------------------------------
    // Small typed property helpers
    // ------------------------------------------------------------------

    pub fn get_property_f64(&self, name: &str) -> Option<f64> {
        self.mpv.get_property::<f64>(name).ok()
    }

    pub fn get_property_i64(&self, name: &str) -> Option<i64> {
        self.mpv.get_property::<i64>(name).ok()
    }

    pub fn get_property_bool(&self, name: &str) -> Option<bool> {
        self.mpv.get_property::<bool>(name).ok()
    }

    pub fn get_property_string(&self, name: &str) -> Option<String> {
        self.mpv.get_property::<String>(name).ok()
    }

    /// Set a string property, ignoring the specific engine error (logged).
    pub fn set_property_string(&self, name: &str, value: &str) {
        if let Err(e) = self.mpv.set_property(name, value) {
            log::debug!("set {name} failed: {e}");
        }
    }

    /// Direct access to the mpv handle for engine-internal helpers.
    pub fn mpv(&self) -> &Mpv {
        &self.mpv
    }

    pub fn command(&self, name: &str, args: &[&str]) -> AppResult<()> {
        self.mpv
            .command(name, args)
            .map_err(|e| AppError::Engine(format!("{name}: {e}")))
    }

    /// Graceful shutdown: stops the core so the event thread sees Shutdown.
    pub fn shutdown(&self) {
        let _ = self.mpv.command("quit", &[]);
    }
}

// ----------------------------------------------------------------------
// Event pump
// ----------------------------------------------------------------------

const OBS_PAUSE: u64 = 1;
const OBS_IDLE: u64 = 2;
const OBS_DURATION: u64 = 3;
const OBS_VOLUME: u64 = 4;
const OBS_MUTE: u64 = 5;
const OBS_HWDEC: u64 = 6;
const OBS_TRACKS: u64 = 7;
const OBS_PLAYLIST_COUNT: u64 = 8;
const OBS_PLAYLIST_CURRENT: u64 = 9;
const OBS_TITLE: u64 = 10;
const OBS_EOF: u64 = 11;

fn event_loop(mpv: &Mpv, tx: Sender<EngineEvent>) {
    loop {
        match mpv.wait_event(0.05) {
            Some(Ok(Event::Shutdown)) => break,
            Some(Ok(Event::StartFile)) => {
                let _ = tx.send(EngineEvent::StartFile);
            }
            Some(Ok(Event::FileLoaded)) => {
                // info & tracks are queried from the live core here.
                let tracks = tracks_snapshot(mpv);
                let _ = tx.send(EngineEvent::TrackListChanged(tracks.clone()));
                let _ = tx.send(EngineEvent::FileLoaded {
                    info: snapshot_media_info(mpv),
                    tracks,
                });
            }
            Some(Ok(Event::EndFile(reason))) => {
                let reason = format!("{reason:?}").to_lowercase();
                let error = reason.contains("error").then(|| reason.clone());
                let _ = tx.send(EngineEvent::EndFile { reason, error });
            }
            Some(Ok(Event::PropertyChange { name, change, .. })) => {
                handle_property_change(&tx, name, change);
            }
            Some(Ok(Event::VideoReconfig)) | Some(Ok(Event::PlaybackRestart)) => {}
            Some(Ok(Event::Seek)) => {}
            Some(Ok(_)) => {}
            Some(Err(e)) => {
                let _ = tx.send(EngineEvent::Error(AppError::Engine(format!("{e}"))));
            }
            None => {}
        }
    }
}

fn handle_property_change(tx: &Sender<EngineEvent>, name: &str, change: PropertyData<'_>) {
    let ev = match (name, change) {
        ("pause", PropertyData::Flag(paused)) => {
            Some(EngineEvent::PlaybackStateChanged(if paused {
                PlaybackState::Paused
            } else {
                PlaybackState::Playing
            }))
        }
        ("idle-active", PropertyData::Flag(idle)) => Some(if idle {
            EngineEvent::Idle
        } else {
            EngineEvent::PlaybackStateChanged(PlaybackState::Buffering)
        }),
        ("duration", PropertyData::Double(d)) => Some(EngineEvent::DurationChanged(d)),
        ("volume", PropertyData::Double(v)) => Some(EngineEvent::VolumeChanged(v)),
        ("mute", PropertyData::Flag(m)) => Some(EngineEvent::MuteChanged(m)),
        ("hwdec-current", PropertyData::Str(v)) => {
            Some(EngineEvent::HwdecChanged(v.to_string()))
        }
        ("track-list", PropertyData::Str(_)) => {
            // Selection changes matter to the UI; re-query as JSON.
            // The value borrowed here may be formatted text, so the caller
            // thread snapshot function queries the property again.
            Some(EngineEvent::TrackListChanged(Vec::new()))
        }
        ("playlist-count", PropertyData::Int64(c)) => Some(EngineEvent::PlaylistChanged {
            count: c.max(0) as usize,
            current: -1,
        }),
        ("playlist-current-pos", PropertyData::Int64(i)) => Some(EngineEvent::PlaylistChanged {
            count: usize::MAX, // unchanged; UI merges
            current: i as isize,
        }),
        ("media-title", PropertyData::Str(t)) => {
            Some(EngineEvent::TitleChanged(t.to_string()))
        }
        _ => None,
    };
    if let Some(ev) = ev {
        let _ = tx.send(ev);
    }
}

// ----------------------------------------------------------------------
// Snapshots (queried inside the event thread while the core is consistent)
// ----------------------------------------------------------------------

fn tracks_snapshot(mpv: &Mpv) -> Vec<TrackInfo> {
    mpv.get_property::<String>("track-list")
        .ok()
        .and_then(|j| serde_json::from_str::<Value>(&j).ok())
        .map(|v| parse_track_list(&v))
        .unwrap_or_default()
}

fn snapshot_media_info(mpv: &Mpv) -> MediaInfo {
    let path = mpv
        .get_property::<String>("path")
        .unwrap_or_default();
    let filename = Path::new(&path)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let file_size = mpv
        .get_property::<i64>("file-size")
        .ok()
        .filter(|v| *v > 0)
        .map(|v| v as u64)
        .unwrap_or_else(|| std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0));
    let video_params = mpv
        .get_property::<String>("video-params")
        .ok()
        .and_then(|j| serde_json::from_str::<Value>(&j).ok());

    let mut video = VideoParams {
        fps: mpv.get_property::<f64>("container-fps").unwrap_or(0.0),
        bitrate: mpv.get_property::<i64>("video-bitrate").unwrap_or(0),
        hwdec: mpv
            .get_property::<String>("hwdec-current")
            .unwrap_or_default(),
        ..Default::default()
    };
    if let Some(p) = &video_params {
        video.width = p.get("w").and_then(as_u64).unwrap_or(0) as u32;
        video.height = p.get("h").and_then(as_u64).unwrap_or(0) as u32;
        video.aspect = p.get("aspect").and_then(|v| v.as_f64()).unwrap_or(0.0);
        video.pix_fmt = p
            .get("pixfmt")
            .and_then(as_str)
            .unwrap_or_default()
            .to_string();
        video.colorspace = p
            .get("colorspace")
            .and_then(as_str)
            .unwrap_or_default()
            .to_string();
        video.primaries = p
            .get("primaries")
            .and_then(as_str)
            .unwrap_or_default()
            .to_string();
        video.trc = p.get("gamma").and_then(as_str).unwrap_or_default().to_string();
        video.bit_depth = p
            .get("pixfmt")
            .and_then(as_str)
            .and_then(pixfmt_bit_depth)
            .unwrap_or(0);
    }
    if ["pq", "hlg"].contains(&video.trc.as_str()) {
        video.hdr = Some(video.trc.to_uppercase());
    }

    let tracks = tracks_snapshot(mpv);
    if let Some(sel) = tracks.iter().find(|t| t.kind == TrackKind::Video && t.is_selected) {
        video.codec = sel.codec.clone();
    }
    video.decoder = mpv
        .get_property::<String>("current-tracks/video/decoder-desc")
        .unwrap_or_default();

    let mut audio = Vec::new();
    for t in tracks.iter().filter(|t| t.kind == TrackKind::Audio) {
        audio.push(AudioTrackParams {
            codec: t.codec.clone(),
            channels: t.channels.clone(),
            sample_rate: t.sample_rate,
            bitrate: 0,
        });
    }
    let mut subs = Vec::new();
    for t in tracks.iter().filter(|t| t.kind == TrackKind::Sub) {
        subs.push(SubTrackParams {
            codec: t.codec.clone(),
            lang: t.lang.clone(),
        });
    }

    let chapters = mpv
        .get_property::<String>("chapter-list")
        .ok()
        .and_then(|j| serde_json::from_str::<Value>(&j).ok())
        .map(|v| {
            v.as_array()
                .map(|items| {
                    items
                        .iter()
                        .map(|it| Chapter {
                            title: it
                                .get("title")
                                .and_then(as_str)
                                .unwrap_or("Chapter")
                                .to_string(),
                            start: it.get("time").and_then(|v| v.as_f64()).unwrap_or(0.0),
                        })
                        .collect()
                })
                .unwrap_or_default()
        })
        .unwrap_or_default();

    let title = mpv
        .get_property::<String>("media-title")
        .unwrap_or_else(|_| filename.clone());

    MediaInfo {
        path,
        filename,
        title,
        file_format: mpv
            .get_property::<String>("file-format")
            .unwrap_or_default(),
        container_format: mpv
            .get_property::<String>("container-format")
            .unwrap_or_default(),
        duration: mpv.get_property::<f64>("duration").unwrap_or(0.0),
        file_size,
        video,
        audio,
        subs,
        chapters,
        dropped_frames: mpv
            .get_property::<i64>("frame-drop-count")
            .unwrap_or(0) as u64,
        decoder_dropped_frames: mpv
            .get_property::<i64>("decoder-frame-drop-count")
            .unwrap_or(0) as u64,
        display_fps: mpv.get_property::<f64>("display-fps").unwrap_or(0.0),
    }
}

// ----------------------------------------------------------------------
// track-list JSON parsing
// ----------------------------------------------------------------------

fn parse_track_list(v: &Value) -> Vec<TrackInfo> {
    let Some(items) = v.as_array() else {
        return Vec::new();
    };
    let mut secondary_selected: Option<u64> = None;
    // mpv exposes the secondary sid via the property only; detect it later.
    let _ = &mut secondary_selected;

    items
        .iter()
        .filter_map(|it| {
            let kind = match it.get("type").and_then(as_str)? {
                "audio" => TrackKind::Audio,
                "video" => TrackKind::Video,
                "sub" => TrackKind::Sub,
                _ => return None,
            };
            let channels_list: Vec<String> = it
                .get("demux-channel-list")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|s| s.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            let channels = channel_label(channels_list.len());
            Some(TrackInfo {
                id: it.get("id").and_then(as_u64)?,
                kind,
                title: it
                    .get("title")
                    .and_then(as_str)
                    .unwrap_or_default()
                    .to_string(),
                lang: it
                    .get("lang")
                    .and_then(as_str)
                    .unwrap_or_default()
                    .to_string(),
                codec: it
                    .get("codec")
                    .and_then(as_str)
                    .unwrap_or_default()
                    .to_string(),
                is_default: it.get("default").and_then(|v| v.as_bool()).unwrap_or(false),
                is_forced: it.get("forced").and_then(|v| v.as_bool()).unwrap_or(false),
                is_external: it.get("external").and_then(|v| v.as_bool()).unwrap_or(false),
                external_filename: it
                    .get("external-filename")
                    .and_then(as_str)
                    .unwrap_or_default()
                    .to_string(),
                channels,
                sample_rate: it
                    .get("demux-samplerate")
                    .and_then(as_u64)
                    .unwrap_or(0) as u32,
                is_selected: it.get("selected").and_then(|v| v.as_bool()).unwrap_or(false),
                is_secondary: false,
            })
        })
        .collect()
}

fn channel_label(n: usize) -> String {
    match n {
        0 => String::new(),
        1 => "mono".into(),
        2 => "stereo".into(),
        6 => "5.1".into(),
        8 => "7.1".into(),
        n => format!("{n} ch"),
    }
}

fn parse_playlist(json: &str, current: i64) -> Vec<PlaylistEntry> {
    serde_json::from_str::<Value>(json)
        .ok()
        .and_then(|v| {
            v.as_array().map(|items| {
                items
                    .iter()
                    .enumerate()
                    .map(|(idx, it)| {
                        let path = it
                            .get("filename")
                            .and_then(as_str)
                            .unwrap_or_default()
                            .to_string();
                        let title = it
                            .get("title")
                            .and_then(as_str)
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| {
                                Path::new(&path)
                                    .file_name()
                                    .map(|s| s.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| path.clone())
                            });
                        PlaylistEntry {
                            path: path.clone(),
                            title,
                            duration: it
                                .get("duration")
                                .and_then(|v| v.as_f64())
                                .unwrap_or(0.0),
                            is_current: idx as i64 == current,
                        }
                    })
                    .collect()
            })
        })
        .unwrap_or_default()
}

fn as_u64(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_i64().map(|i| i.max(0) as u64))
}

fn as_str(v: &Value) -> Option<&str> {
    v.as_str()
}

fn pixfmt_bit_depth(pixfmt: &str) -> Option<u32> {
    // e.g. "yuv420p10le" -> 10, "nv12" -> 8
    let digits: String = pixfmt.chars().filter(|c| c.is_ascii_digit()).collect();
    match digits.parse::<u32>() {
        Ok(d) if (8..=16).contains(&d) => Some(d),
        _ => Some(8),
    }
}

// ----------------------------------------------------------------------
// Subtitle styling from settings
// ----------------------------------------------------------------------

/// Apply subtitle appearance settings to the engine (all runtime properties).
pub fn apply_subtitle_options(mpv: &Mpv, s: &aether_core::config::SubtitleSettings) {
    if !s.font.is_empty() {
        let _ = mpv.set_property("sub-font", s.font.as_str());
    }
    if s.font_size_percent > 0 {
        let _ = mpv.set_property("sub-font-size", s.font_size_percent as i64);
    }
    if !s.color.is_empty() {
        let _ = mpv.set_property("sub-color", s.color.as_str());
    }
    if !s.border_color.is_empty() {
        let _ = mpv.set_property("sub-border-color", s.border_color.as_str());
    }
    if s.border_size > 0 {
        let _ = mpv.set_property("sub-border-size", s.border_size as f64);
    }
    if s.background_opacity > 0 {
        let alpha = (s.background_opacity.clamp(0, 100) as f64 / 100.0 * 255.0).round() as u32;
        let _ = mpv.set_property(
            "sub-back-color",
            format!("#{:02X}000000", alpha).as_str(),
        );
    }
    if (0..=150).contains(&s.position) {
        let _ = mpv.set_property("sub-pos", s.position as i64);
    }
    if (0..=150).contains(&s.secondary_position) {
        let _ = mpv.set_property("secondary-sub-pos", s.secondary_position as i64);
    }
}
