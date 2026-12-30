//! Windows implementation: native child-HWND video surface, dark titlebar,
//! always-on-top, PiP window state, drag & drop and DPI handling.
//!
//! Design note (feasibility-verified): the Slint window is a normal winit
//! window; we create a WS_CHILD HWND inside its client area and hand that HWND
//! to mpv via the `wid` option. mpv then renders video with its own D3D11
//! swapchain directly into that child window — zero frame copies, GPU path,
//! and UI panels that sit *outside* the child rect stay perfectly crisp.

#![allow(clippy::missing_safety_doc)]

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use aether_core::error::{AppError, AppResult};
use windows_sys::Win32::Foundation::{GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows_sys::Win32::Graphics::Gdi::{ScreenToClient, ValidateRect};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, DefSubclassProc, SetWindowSubclass,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClientRect, GetSystemMetrics, GetWindowLongPtrW,
    GetWindowRect, LoadCursorW, RegisterClassW, SetCursor, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, CREATESTRUCTW, GWL_EXSTYLE, GWL_STYLE, GWLP_USERDATA, SW_HIDE,
    SW_SHOW, SM_CYSCREEN, SM_CXSCREEN, SWP_NOACTIVATE, SWP_NOZORDER, WNDCLASSW, WS_CAPTION,
    WS_CHILD, WS_CLIPSIBLINGS, WS_EX_APPWINDOW, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP,
    WS_SYSMENU, WS_THICKFRAME, WS_VISIBLE,
};

/// windows-sys uses plain i32 for BOOL values.
pub type BOOL = i32;

pub type Hwnd = isize;

// ---------------------------------------------------------------------
// Video surface
// ---------------------------------------------------------------------

struct SurfaceState {
    actions: Mutex<VecDeque<crate::SurfaceAction>>,
    cursor_hidden: AtomicBool,
}

impl Default for SurfaceState {
    fn default() -> Self {
        Self {
            actions: Mutex::new(VecDeque::new()),
            cursor_hidden: AtomicBool::new(false),
        }
    }
}

pub struct VideoSurface {
    hwnd: Hwnd,
}

// A raw HWND handle is thread-neutral; we only touch it from the UI thread.
unsafe impl Send for VideoSurface {}
unsafe impl Sync for VideoSurface {}

impl VideoSurface {
    /// Create the child window inside `parent`. The parent is the Slint
    /// top-level window (winit).
    pub fn create(parent: Hwnd) -> AppResult<Self> {
        let class = register_surface_class();
        let parent = parent as HWND;
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class,
                pcstr("AetherVideoSurface"),
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
                0,
                0,
                1,
                1,
                parent,
                std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null_mut(),
            )
        };
        if hwnd.is_null() {
            return Err(AppError::Rendering(format!(
                "CreateWindowExW(video surface) failed: {}",
                unsafe { windows_sys::Win32::Foundation::GetLastError() }
            )));
        }
        Ok(Self { hwnd: hwnd as isize })
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd
    }

    /// Position the surface in *physical* pixels relative to the client area.
    pub fn set_rect(&self, x: i32, y: i32, w: i32, h: i32) {
        unsafe {
            SetWindowPos(
                self.hwnd as HWND,
                std::ptr::null_mut(),
                x,
                y,
                w.max(1),
                h.max(1),
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }

    pub fn show(&self) {
        unsafe { ShowWindow(self.hwnd as HWND, SW_SHOW) };
    }

    pub fn hide(&self) {
        unsafe { ShowWindow(self.hwnd as HWND, SW_HIDE) };
    }

    pub fn set_cursor_hidden(&self, hidden: bool) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd as HWND, GWLP_USERDATA) as *mut SurfaceState;
            if !ptr.is_null() {
                (*ptr).cursor_hidden.store(hidden, Ordering::Relaxed);
            }
        }
    }

    /// Actions queued by the native WndProc, consumed by the UI loop.
    pub fn take_actions(&self) -> Vec<crate::SurfaceAction> {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd as HWND, GWLP_USERDATA) as *mut SurfaceState;
            if ptr.is_null() {
                return Vec::new();
            }
            let state = &*ptr;
            let mut q = state.actions.lock().expect("surface actions mutex");
            q.drain(..).collect()
        }
    }
}

fn pcstr(s: &'static str) -> *const u16 {
    // &'static str literals used here are pure ASCII without NUL.
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    Vec::leak(v).as_ptr()
}

unsafe extern "system" fn surface_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        if msg == 0x0081 {
            // WM_NCCREATE: stash our state pointer.
            let cs = lparam as *const CREATESTRUCTW;
            let _ = cs; // creation params unused
            SetWindowLongPtrW(
                hwnd,
                GWLP_USERDATA,
                Box::into_raw(Box::new(SurfaceState::default())) as isize,
            );
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }

        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SurfaceState;
        let state = match ptr.is_null() {
            true => return DefWindowProcW(hwnd, msg, wparam, lparam),
            false => &*ptr,
        };

        match msg {
            WM_MOUSEMOVE | WM_LBUTTONDBLCLK | WM_RBUTTONUP | WM_MOUSEWHEEL => {
                let mut q = state.actions.lock().expect("surface actions mutex");
                match msg {
                    WM_MOUSEMOVE => {
                        let mut pt = POINT {
                            x: (lparam & 0xFFFF) as i16 as i32,
                            y: ((lparam >> 16) & 0xFFFF) as i16 as i32,
                        };
                        ScreenToClient(hwnd, &mut pt);
                        q.push_back(crate::SurfaceAction::MouseMove { x: pt.x, y: pt.y });
                    }
                    WM_LBUTTONDBLCLK => q.push_back(crate::SurfaceAction::DoubleClick),
                    WM_RBUTTONUP => q.push_back(crate::SurfaceAction::RightClick),
                    WM_MOUSEWHEEL => {
                        let delta = ((wparam >> 16) & 0xFFFF) as u16 as i16 as f64;
                        let shift = (wparam & 0x4) != 0; // MK_SHIFT
                        q.push_back(crate::SurfaceAction::Wheel { delta, shift });
                    }
                    _ => {}
                }
                0
            }
            // Keep the cursor under our control (auto-hide in fullscreen).
            WM_SETCURSOR => {
                if state.cursor_hidden.load(Ordering::Relaxed) {
                    SetCursor(std::ptr::null_mut());
                    1
                } else {
                    DefWindowProcW(hwnd, msg, wparam, lparam)
                }
            }
            // Let mpv own the pixels; just validate so Windows doesn't repaint.
            0x000F => {
                // WM_PAINT
                ValidateRect(hwnd, std::ptr::null());
                0
            }
            0x0014 => 1, // WM_ERASEBKGND: no flicker, mpv paints everything
            0x0002 => {
                // WM_DESTROY: free state
                drop(Box::from_raw(ptr));
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

fn register_surface_class() -> *const u16 {
    static ONCE: std::sync::Once = std::sync::Once::new();
    static CLASS_PTR: Mutex<usize> = Mutex::new(0);
    ONCE.call_once(|| {
        unsafe {
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(surface_wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: GetModuleHandleW(std::ptr::null()),
                hIcon: std::ptr::null_mut(),
                hCursor: LoadCursorW(std::ptr::null_mut(), pcstr("IDC_ARROW")),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: pcstr("AetherVideoSurfaceClass"),
            };
            RegisterClassW(&wc);
            *CLASS_PTR.lock().unwrap() = wc.lpszClassName as usize;
        }
    });
    CLASS_PTR
        .lock()
        .unwrap()
        .checked_mul(1)
        .expect("surface class registered") as *const u16
}

const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDBLCLK: u32 = 0x0203;
const WM_RBUTTONUP: u32 = 0x0205;
const WM_MOUSEWHEEL: u32 = 0x020A;
const WM_SETCURSOR: u32 = 0x0020;

// ---------------------------------------------------------------------
// Window chrome / state
// ---------------------------------------------------------------------

pub fn set_dark_titlebar(hwnd: Hwnd, dark: bool) -> AppResult<()> {
    let value: BOOL = dark as i32;
    let hwnd = hwnd as HWND;
    for attr in [DWMWA_USE_IMMERSIVE_DARK_MODE, 19] {
        // 19 = pre-20H1 insider attribute with the same meaning.
        let hr = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                attr as u32,
                &value as *const BOOL as *const core::ffi::c_void,
                std::mem::size_of::<BOOL>() as u32,
            )
        };
        if hr == 0 {
            return Ok(());
        }
    }
    Err(AppError::Platform(
        "dark titlebar attribute not supported on this Windows build".into(),
    ))
}

/// Win11 accent border color, 0x00BBGGRR. None resets to the system color.
pub fn set_border_color(hwnd: Hwnd, color: Option<u32>) -> AppResult<()> {
    let value: u32 = color.unwrap_or(0xFFFFFFFF); // DWMWA_COLOR_NONE-ish reset
    let hwnd = hwnd as HWND;
    let hr = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            &value as *const u32 as *const core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        )
    };
    if hr == 0 {
        Ok(())
    } else {
        Err(AppError::Platform("window border color requires Windows 11".into()))
    }
}

pub fn set_always_on_top(hwnd: Hwnd, on_top: bool) -> AppResult<()> {
    let insert_after: HWND = if on_top { -1isize as _ } else { -2isize as _ };
    unsafe {
        SetWindowPos(
            hwnd as HWND,
            insert_after,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE_NOSIZE,
        );
    }
    Ok(())
}

const SWP_NOMOVE_NOSIZE: u32 = 0x1 | 0x2; // SWP_NOSIZE | SWP_NOMOVE

/// Saved window placement for PiP restore.
pub struct WindowStateSnapshot {
    style: isize,
    ex_style: isize,
    rect: RECT,
    was_topmost: bool,
}

pub fn enter_pip(hwnd: Hwnd) -> AppResult<WindowStateSnapshot> {
    let hwnd = hwnd as HWND;
    unsafe {
        let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return Err(AppError::Platform("GetWindowRect failed".into()));
        }
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let was_topmost = style_check(ex_style);

        // Strip decorations.
        let stripped = (style
            & !(WS_CAPTION | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU)
                as isize)
            | WS_POPUP as isize;
        SetWindowLongPtrW(hwnd, GWL_STYLE, stripped);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style | WS_EX_APPWINDOW as isize);

        // Small window in the bottom-right corner of the primary monitor.
        let sw = GetSystemMetrics(SM_CXSCREEN);
        let sh = GetSystemMetrics(SM_CYSCREEN);
        let w = (sw / 5).clamp(320, 640);
        let h = (w * 9) / 16;
        SetWindowPos(
            hwnd,
            -1isize as _, // topmost
            sw - w - 24,
            sh - h - 24,
            w,
            h,
            SWP_NOACTIVATE,
        );
        Ok(WindowStateSnapshot {
            style,
            ex_style,
            rect,
            was_topmost,
        })
    }
}

fn style_check(_ex_style: isize) -> bool {
    false // topmost is not tracked via ex-style; PiP always exits non-topmost
}

pub fn restore_window(hwnd: Hwnd, snap: &WindowStateSnapshot) -> AppResult<()> {
    let hwnd = hwnd as HWND;
    unsafe {
        SetWindowLongPtrW(hwnd, GWL_STYLE, snap.style);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, snap.ex_style);
        SetWindowPos(
            hwnd,
            if snap.was_topmost { -1isize as _ } else { -2isize as _ },
            snap.rect.left,
            snap.rect.top,
            snap.rect.right - snap.rect.left,
            snap.rect.bottom - snap.rect.top,
            SWP_NOACTIVATE,
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------
// Drag & drop + DPI + raw handle helpers
// ---------------------------------------------------------------------

type DropCallback = Box<dyn Fn(Vec<String>) + Send + 'static>;

pub fn enable_file_drop(hwnd: Hwnd, on_files: DropCallback) -> AppResult<()> {
    let hwnd = hwnd as HWND;
    unsafe {
        DragAcceptFiles(hwnd, 1);
        let cb = Box::into_raw(Box::new(on_files)) as usize;
        if SetWindowSubclass(hwnd, Some(drop_subclass_proc), DROP_SUBCLASS_ID, cb) == 0 {
            let _ = Box::from_raw(cb as *mut DropCallback);
            return Err(AppError::Platform("SetWindowSubclass failed".into()));
        }
    }
    Ok(())
}

const DROP_SUBCLASS_ID: usize = 0xAE7E12;

unsafe extern "system" fn drop_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    refdata: usize,
) -> LRESULT {
    unsafe {
        if msg == WM_DROPFILES && id == DROP_SUBCLASS_ID {
            let hdrop = wparam as *mut core::ffi::c_void;
            let cb = &*(refdata as *const DropCallback);
            let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, std::ptr::null_mut(), 0);
            let mut paths = Vec::with_capacity(count as usize);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, std::ptr::null_mut(), 0);
                if len > 0 {
                    let mut buf = vec![0u16; len as usize + 1];
                    DragQueryFileW(hdrop, i, buf.as_mut_ptr(), len as u32 + 1);
                    while buf.last() == Some(&0) {
                        buf.pop();
                    }
                    paths.push(String::from_utf16_lossy(&buf));
                }
            }
            DragFinish(hdrop);
            cb(paths);
            return 0;
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }
}

const WM_DROPFILES: u32 = 0x0233;

/// Extract the native HWND from a raw-window-handle 0.6 provider (Slint).
pub fn hwnd_from_handle<H: raw_window_handle::HasWindowHandle>(h: &H) -> Option<Hwnd> {
    use raw_window_handle::RawWindowHandle;
    let handle = h.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(w) => Some(w.hwnd.get()),
        _ => None,
    }
}

pub fn get_window_scale(hwnd: Hwnd) -> f64 {
    let dpi = unsafe { GetDpiForWindow(hwnd as HWND) };
    if dpi == 0 {
        1.0
    } else {
        dpi as f64 / 96.0
    }
}

pub fn get_client_rect(hwnd: Hwnd) -> Option<(i32, i32)> {
    let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let ok = unsafe { GetClientRect(hwnd as HWND, &mut rect) };
    if ok == 0 {
        None
    } else {
        Some((rect.right - rect.left, rect.bottom - rect.top))
    }
}

// ---------------------------------------------------------------------
// Single instance guard
// ---------------------------------------------------------------------

/// Exit immediately when another Aether Player instance is running.
pub fn acquire_single_instance_or_exit(name: &str) {
    use windows_sys::Win32::System::Threading::CreateMutexW;
    unsafe {
        let mut wide: Vec<u16> = name.encode_utf16().collect();
        wide.push(0);
        let handle = CreateMutexW(std::ptr::null(), 0, wide.as_ptr());
        if !handle.is_null() && GetLastError() == 183 {
            // ERROR_ALREADY_EXISTS
            std::process::exit(0);
        }
    }
}
