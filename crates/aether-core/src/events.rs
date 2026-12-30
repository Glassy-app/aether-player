//! Events the media engine publishes to the UI layer.

use crate::error::AppError;
use crate::types::{MediaInfo, PlaybackState, TrackInfo};

#[derive(Debug, Clone)]
pub enum EngineEvent {
    /// A file started loading (StartFile).
    StartFile,
    /// File is fully loaded and properties/tracks are available.
    FileLoaded {
        info: MediaInfo,
        tracks: Vec<TrackInfo>,
    },
    /// Track list changed (external subs added, selection changed...).
    TrackListChanged(Vec<TrackInfo>),
    PlaybackStateChanged(PlaybackState),
    /// Playback of the current file ended. `error` carries a failure message.
    EndFile {
        reason: String,
        error: Option<String>,
    },
    /// Engine is idle again (playlist finished).
    Idle,
    /// Engine reported a recoverable error.
    Error(AppError),
    /// Display position in seconds (also delivered by the UI poll).
    PositionChanged(f64),
    DurationChanged(f64),
    VolumeChanged(f64),
    MuteChanged(bool),
    /// Active hardware decoder changed ("no" = software).
    HwdecChanged(String),
    /// Playlist size / current index changed.
    PlaylistChanged { count: usize, current: isize },
    /// Media title / metadata changed.
    TitleChanged(String),
}
