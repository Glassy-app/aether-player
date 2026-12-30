//! aether-engine — libmpv wrapper providing the whole playback surface used by
//! the UI: file loading, tracks, synchronization, video adjustments, chapters,
//! A-B repeat, screenshots, playlist control and hover thumbnails.
//!
//! The engine never touches UI types; it publishes [`EngineEvent`]s through a
//! channel and is otherwise driven by explicit method calls. libmpv's client
//! API is thread-safe, so a single `Mpv` handle is shared between the event
//! thread and the UI thread.

pub mod engine;
pub mod thumbnails;

pub use engine::{EngineOptions, MpvEngine};
pub use thumbnails::{ThumbResult, Thumbnailer};
