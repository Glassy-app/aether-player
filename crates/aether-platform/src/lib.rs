//! aether-platform — Windows integration used by the UI layer.
//!
//! On Windows this crate owns the native video surface (a child HWND that
//! libmpv renders into), dark titlebar mode, always-on-top / PiP window
//! states and native drag & drop. Non-Windows targets get compiling stubs so
//! the rest of the workspace remains buildable for development.

#[cfg(windows)]
mod win;

#[cfg(not(windows))]
mod stub;

#[cfg(windows)]
pub use win::*;

#[cfg(not(windows))]
pub use stub::*;



/// What the application wants to do when the user interacts with the video
/// surface. The platform layer forwards raw input; the app maps them to actions.
#[derive(Debug, Clone, Copy)]
pub enum SurfaceAction {
    MouseMove { x: i32, y: i32 },
    DoubleClick,
    RightClick,
    Wheel { delta: f64, shift: bool },
}
