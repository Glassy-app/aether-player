//! Non-Windows stubs so the workspace builds on Linux for development.
//! Every function reports a clear platform error instead of silently working.

use aether_core::error::{AppError, AppResult};

#[derive(Debug)]
pub struct VideoSurface;

impl VideoSurface {
    pub fn create(_parent: isize) -> AppResult<Self> {
        Err(AppError::Platform(
            "native video surface is Windows-only".into(),
        ))
    }
    pub fn set_rect(&self, _x: i32, _y: i32, _w: i32, _h: i32) {}
    pub fn show(&self) {}
    pub fn hide(&self) {}
    pub fn hwnd(&self) -> isize {
        0
    }
    pub fn set_cursor_hidden(&self, _hidden: bool) {}
    pub fn take_actions(&self) -> Vec<crate::SurfaceAction> {
        Vec::new()
    }
}

pub fn set_dark_titlebar(_hwnd: isize, _dark: bool) -> AppResult<()> {
    Err(AppError::Platform("Windows-only".into()))
}

pub fn set_always_on_top(_hwnd: isize, _on_top: bool) -> AppResult<()> {
    Err(AppError::Platform("Windows-only".into()))
}

pub fn set_border_color(_hwnd: isize, _color: Option<u32>) -> AppResult<()> {
    Err(AppError::Platform("Windows-only".into()))
}

pub struct WindowStateSnapshot;

pub fn enter_pip(_hwnd: isize) -> AppResult<WindowStateSnapshot> {
    Err(AppError::Platform("Windows-only".into()))
}

pub fn restore_window(_hwnd: isize, _snap: &WindowStateSnapshot) -> AppResult<()> {
    Err(AppError::Platform("Windows-only".into()))
}

pub fn enable_file_drop(
    _hwnd: isize,
    _on_files: Box<dyn Fn(Vec<String>) + Send + 'static>,
) -> AppResult<()> {
    Err(AppError::Platform("Windows-only".into()))
}

pub fn get_window_scale(_hwnd: isize) -> f64 {
    1.0
}

pub fn acquire_single_instance_or_exit(_name: &str) {
    // No single-instance enforcement on this platform.
}

/// Windows-only; returns None on this platform.
pub fn hwnd_from_handle<H>(_h: &H) -> Option<isize> {
    None
}

/// Native open-files dialog (rfd handles the platform difference; kept here
/// so the player crate only depends on platform for windowing services).
pub fn scan_video_folder_stub() {
    // no-op on non-Windows development builds
}
