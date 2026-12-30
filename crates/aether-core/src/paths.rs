//! Filesystem layout with portable-mode support.
//!
//! Portable mode: if a `portable-data` directory exists next to the running
//! executable, every writable file lives inside it and nothing touches the
//! user profile. Otherwise the standard app data directories are used.

use std::path::PathBuf;

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(|p| p.to_path_buf())
}

fn portable_root() -> Option<PathBuf> {
    let dir = exe_dir()?.join("portable-data");
    if dir.is_dir() {
        Some(dir)
    } else {
        None
    }
}

/// Base directory for configuration files.
pub fn config_dir() -> PathBuf {
    if let Some(root) = portable_root() {
        return root.join("config");
    }
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("aether-player")
}

/// Base directory for cache files (thumbnails, shader cache).
pub fn cache_dir() -> PathBuf {
    if let Some(root) = portable_root() {
        return root.join("cache");
    }
    dirs::cache_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("aether-player")
}

/// Default directory for screenshots and saved playlists.
pub fn data_dir() -> PathBuf {
    if let Some(root) = portable_root() {
        return root.join("data");
    }
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("aether-player")
}

/// Directory of the thumbnail disk cache.
pub fn thumb_cache_dir() -> PathBuf {
    cache_dir().join("thumbs")
}

/// Default screenshot output directory.
pub fn screenshot_dir() -> PathBuf {
    data_dir().join("screenshots")
}

/// Ensure all standard directories exist.
pub fn ensure_dirs() {
    for d in [
        config_dir(),
        cache_dir(),
        data_dir(),
        thumb_cache_dir(),
        screenshot_dir(),
    ] {
        let _ = std::fs::create_dir_all(d);
    }
}
