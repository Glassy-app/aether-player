//! Aether Player — entry point.
//!
//! Slint generated types (MainWindow, Palette, TrackRow, …) live at the crate
//! root so every module can use them.

// Release builds must not flash a console window next to the GUI.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

slint::include_modules!();

mod actions;
mod app;
mod ui_sync;

use aether_core::paths;
use aether_core::settings;

fn main() {
    // Second instance must not steal the audio device: exit quietly.
    aether_platform::acquire_single_instance_or_exit("AetherPlayer-1.0");

    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    paths::ensure_dirs();

    let cfg = settings();

    match app::bootstrap(cfg) {
        Ok((ui, shared)) => app::run(ui, shared),
        Err(e) => {
            eprintln!("Aether Player failed to start: {e}");
            std::process::exit(1);
        }
    }
}
