//! Data types shared across the application.

use serde::{Deserialize, Serialize};

/// A demuxed stream inside the currently loaded media file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackInfo {
    /// mpv track id (1-based).
    pub id: u64,
    pub kind: TrackKind,
    /// Human readable title, may be empty.
    pub title: String,
    /// ISO-639 language tag, may be empty.
    pub lang: String,
    /// Codec as reported by the demuxer, e.g. `aac`, `h264`, `subrip`.
    pub codec: String,
    /// Track is marked default in the container.
    pub is_default: bool,
    /// Track is forced in the container.
    pub is_forced: bool,
    /// Track comes from an external file loaded at runtime.
    pub is_external: bool,
    /// Path of the source file for external tracks.
    pub external_filename: String,
    /// Channel layout for audio tracks, e.g. `5.1 (stereo missing)`.
    pub channels: String,
    /// Sample rate for audio tracks.
    pub sample_rate: u32,
    /// Currently selected as primary track of its kind.
    pub is_selected: bool,
    /// Currently selected as the *secondary* subtitle track.
    pub is_secondary: bool,
}

impl TrackInfo {
    /// Short human label, e.g. `English (AC-3, 5.1)` or `Subtitle #3 (srt)`.
    pub fn display_label(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        let name = if !self.title.is_empty() {
            self.title.clone()
        } else if !self.lang.is_empty() {
            self.lang.clone()
        } else {
            format!("Track {}", self.id)
        };
        parts.push(name);
        if !self.codec.is_empty() {
            parts.push(self.codec.to_uppercase());
        }
        if self.kind == TrackKind::Audio && !self.channels.is_empty() {
            parts.push(self.channels.clone());
        }
        if self.is_external {
            parts.push("external".to_string());
        }
        parts.join(" · ")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackKind {
    Audio,
    Video,
    Sub,
}

impl TrackKind {
    pub fn as_str(self) -> &'static str {
        match self {
            TrackKind::Audio => "audio",
            TrackKind::Video => "video",
            TrackKind::Sub => "sub",
        }
    }
}

/// Chapter entry of the loaded file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Chapter {
    pub title: String,
    pub start: f64,
}

/// Video stream parameters, filled from real engine data.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VideoParams {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub aspect: f64,
    pub codec: String,
    pub pix_fmt: String,
    pub colorspace: String,
    pub primaries: String,
    pub trc: String,
    pub bit_depth: u32,
    /// HDR transfer function detected (pq / hlg) when present.
    pub hdr: Option<String>,
    pub hwdec: String,
    pub decoder: String,
    pub bitrate: i64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AudioTrackParams {
    pub codec: String,
    pub channels: String,
    pub sample_rate: u32,
    pub bitrate: i64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SubTrackParams {
    pub codec: String,
    pub lang: String,
}

/// Everything the TAB info overlay displays, sourced from the engine.
#[derive(Debug, Clone, Default)]
pub struct MediaInfo {
    pub path: String,
    pub filename: String,
    pub title: String,
    pub file_format: String,
    pub container_format: String,
    pub duration: f64,
    pub file_size: u64,
    pub video: VideoParams,
    pub audio: Vec<AudioTrackParams>,
    pub subs: Vec<SubTrackParams>,
    pub chapters: Vec<Chapter>,
    pub dropped_frames: u64,
    pub decoder_dropped_frames: u64,
    pub display_fps: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlaybackState {
    /// No file loaded.
    Idle,
    /// File loading / decoding but not yet showing frames.
    Buffering,
    Playing,
    Paused,
}

impl Default for PlaybackState {
    fn default() -> Self {
        PlaybackState::Idle
    }
}

/// A-B repeat loop points.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AbLoop {
    pub a: Option<f64>,
    pub b: Option<f64>,
}

impl AbLoop {
    pub fn is_active(&self) -> bool {
        self.a.is_some() && self.b.is_some()
    }
}

/// Playlist entry mirrored from the engine playlist.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaylistEntry {
    pub path: String,
    pub title: String,
    pub duration: f64,
    pub is_current: bool,
}

/// Serializable playback position snapshot for resume support.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumePoint {
    pub position: f64,
    pub duration: f64,
}
