//! aether-core — application state, configuration, persistent metadata and
//! engine events shared between the media engine and the UI layer.
//!
//! Nothing in this crate touches the media engine or the platform directly;
//! it only defines the data contract the other crates agree on.

pub mod config;
pub mod error;
pub mod events;
pub mod history;
pub mod paths;
pub mod types;

pub use config::Settings;
pub use error::AppError;
pub use events::EngineEvent;
pub use types::*;

use once_cell::sync::Lazy;
use std::sync::RwLock;

/// Global settings handle. Loaded once at startup, written back on change.
pub static SETTINGS: Lazy<RwLock<Settings>> = Lazy::new(|| RwLock::new(Settings::load()));

/// Read a snapshot of the global settings.
pub fn settings() -> Settings {
    SETTINGS.read().map(|s| s.clone()).unwrap_or_default()
}

/// Mutate and persist the global settings.
pub fn with_settings<F: FnOnce(&mut Settings)>(mutator: F) -> Settings {
    let mut guard = SETTINGS
        .write()
        .expect("settings mutex poisoned; this is a bug");
    mutator(&mut guard);
    guard.save();
    guard.clone()
}
