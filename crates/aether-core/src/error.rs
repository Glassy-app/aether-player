//! Unified application error type. Every failure surfaces to the UI as a
//! readable message — nothing silently crashes the player.

use thiserror::Error;

#[derive(Debug, Error, Clone)]
pub enum AppError {
    #[error("media engine error: {0}")]
    Engine(String),

    /// The engine could not be initialized at all (e.g. missing DLLs).
    #[error("the media engine could not be loaded: {0}")]
    EngineUnavailable(String),

    #[error("this file could not be played: {0}")]
    UnsupportedFile(String),

    #[error("file not found: {0}")]
    FileNotFound(String),

    #[error("subtitle file could not be loaded: {0}")]
    Subtitle(String),

    #[error("audio track selection failed: {0}")]
    AudioTrack(String),

    #[error("video rendering failed: {0}")]
    Rendering(String),

    #[error("hardware acceleration unavailable: {0}")]
    HardwareAcceleration(String),

    #[error("configuration error: {0}")]
    Config(String),

    #[error("platform error: {0}")]
    Platform(String),

    #[error("I/O error: {0}")]
    Io(String),
}

impl AppError {
    /// Short title for a message box / toast.
    pub fn title(&self) -> &'static str {
        match self {
            AppError::Engine(_) => "Playback engine",
            AppError::EngineUnavailable(_) => "Missing media engine",
            AppError::UnsupportedFile(_) => "Unsupported file",
            AppError::FileNotFound(_) => "File not found",
            AppError::Subtitle(_) => "Subtitle",
            AppError::AudioTrack(_) => "Audio track",
            AppError::Rendering(_) => "Rendering",
            AppError::HardwareAcceleration(_) => "Hardware acceleration",
            AppError::Config(_) => "Configuration",
            AppError::Platform(_) => "Windows integration",
            AppError::Io(_) => "File system",
        }
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        AppError::Io(e.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;
