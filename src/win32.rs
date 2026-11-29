//! Small Win32 helpers for GPUI windows.
//!
//! GPUI has no `Window::hide`/`Window::show`; hide with `ShowWindowAsync` on
//! the raw HWND, and show with `SW_SHOWNOACTIVATE` after positioning.
//!
//! All window-state changes are executed by ONE long-lived worker thread in
//! strict FIFO order (see [`Win32Command`]). Two reasons:
//!
//! * GPUI's `App` is mutably borrowed while we run (we are inside an update)
//!   and a synchronous `ShowWindow`/`SetWindowPos`/`SetWindowLongPtr` dispatches
//!   `WM_SIZE`/`WM_MOVE`/`WM_STYLECHANGING` synchronously, making the window
//!   proc re-enter GPUI ("RefCell already borrowed"). GPUI's own Windows
//!   backend spawns for the same reason.
//! * Order matters: a new window must become `WS_POPUP` before its first
//!   `SetWindowPos`, otherwise the caption frame makes Windows apply
//!   `SM_CYMINTRACK` (39 px) and clamp the overlay height. A per-call
//!   `thread::spawn` reordered those calls; a FIFO queue does not.

use std::sync::OnceLock;
use std::sync::mpsc::{self, Receiver, Sender};

use gpui_kit::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetWindowLongPtrW, GetWindowRect, HWND_TOPMOST, SW_HIDE, SW_RESTORE,
    SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SetWindowLongPtrW, SetWindowPos, ShowWindowAsync, WS_BORDER, WS_CAPTION, WS_DLGFRAME,
    WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP,
    WS_SYSMENU, WS_THICKFRAME,
};

/// One unit of work for the Win32 worker. `HWND` is not `Send`, so raw pointer
/// values travel through the channel and are rebuilt inside the worker.
enum Win32Command {
    MakePopup(isize),
    SetClickThrough(isize, bool),
    SetBounds(isize, i32, i32, i32, i32),
    ShowNoActivate(isize),
    Hide(isize),
    ForceTopmost(Vec<isize>),
    ExcludeFromTaskbar(isize),
}

fn raw(hwnd: HWND) -> isize {
    hwnd.0 as isize
}

fn from_raw(value: isize) -> HWND {
    HWND(value as *mut core::ffi::c_void)
}

fn enqueue(command: Win32Command) {
    static SENDER: OnceLock<Sender<Win32Command>> = OnceLock::new();
    let sender = SENDER.get_or_init(|| {
        let (sender, receiver) = mpsc::channel();
        if let Err(error) = std::thread::Builder::new()
            .name("win32-worker".into())
            .spawn(move || run_worker(receiver))
        {
            tracing::error!(%error, "Failed to spawn the Win32 worker thread");
        }
        sender
    });
    if let Err(error) = sender.send(command) {
        tracing::warn!(%error, "Win32 worker is not running; command dropped");
    }
}

fn run_worker(receiver: Receiver<Win32Command>) {
    while let Ok(command) = receiver.recv() {
        match command {
            Win32Command::MakePopup(raw_hwnd) => make_popup_now(from_raw(raw_hwnd)),
            Win32Command::SetClickThrough(raw_hwnd, enabled) => {
                set_click_through_now(from_raw(raw_hwnd), enabled)
            }
            Win32Command::SetBounds(raw_hwnd, x, y, width, height) => {
                let hwnd = from_raw(raw_hwnd);
                set_bounds_now(hwnd, x, y, width, height);
                if let Some(actual) = window_rect_physical(hwnd) {
                    tracing::debug!(
                        hwnd = %format!("{raw_hwnd:#x}"),
                        requested = ?(x, y, width, height),
                        actual = ?actual,
                        "Win32 worker: bounds applied"
                    );
                }
            }
            Win32Command::ShowNoActivate(raw_hwnd) => show_no_activate_now(from_raw(raw_hwnd)),
            Win32Command::Hide(raw_hwnd) => hide_now(from_raw(raw_hwnd)),
            Win32Command::ForceTopmost(hwnds) => {
                for raw_hwnd in hwnds {
                    crate::core::utils::force_topmost(from_raw(raw_hwnd));
                }
            }
            Win32Command::ExcludeFromTaskbar(raw_hwnd) => {
                exclude_from_taskbar_now(from_raw(raw_hwnd))
            }
        }
    }
    tracing::debug!("Win32 worker stopped");
}

/// The window's native handle, or `None` if the platform is not Win32.
pub fn hwnd_of(window: &Window) -> Option<HWND> {
    // `Window::window_handle()` (inherent) returns an `AnyWindowHandle`; call
    // the raw-window-handle trait explicitly to get the native handle.
    match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => {
            Some(HWND(handle.hwnd.get() as *mut core::ffi::c_void))
        }
        _ => None,
    }
}

/// Hide the window (and its taskbar button) without closing it.
pub fn hide_window(window: &Window) {
    if let Some(hwnd) = hwnd_of(window) {
        hide(hwnd);
    }
}

/// Show a hidden or minimized window and bring it to the foreground.
pub fn show_window(window: &mut Window) {
    if let Some(hwnd) = hwnd_of(window) {
        unsafe {
            if !ShowWindowAsync(hwnd, SW_RESTORE).as_bool() {
                tracing::warn!("ShowWindowAsync(SW_RESTORE) failed");
            }
        }
    }
    // Restores/focuses and moves the window to the foreground (async, safe from
    // inside an App update).
    window.activate_window();
}

/// Turn an overlapped GPUI window into a real `WS_POPUP` window (queued).
///
/// GPUI creates `WindowKind::PopUp` windows with style `0x0` (WS_OVERLAPPED);
/// Windows gives those a caption frame and a DWM drop shadow that shows through
/// a transparent DirectComposition surface as a dark rectangle (measured:
/// transparent areas were 80% of the desktop colour, e.g. `(205,0,205)` over
/// magenta `(255,0,255)`). The caption frame also makes `SetWindowPos` clamp the
/// height to `SM_CYMINTRACK` (39 px), so this command must run *before*
/// [`set_bounds_physical`] for the same window.
pub fn make_popup(hwnd: HWND) {
    enqueue(Win32Command::MakePopup(raw(hwnd)));
}

/// Position a pop-up in physical pixels, topmost, without activating it (queued).
pub fn set_bounds_physical(hwnd: HWND, x: i32, y: i32, width: i32, height: i32) {
    enqueue(Win32Command::SetBounds(raw(hwnd), x, y, width, height));
}

/// Synchronous `SetWindowPos` for callers that are already off the main thread
/// (the OSD background task needs the bounds applied before it samples pixels).
pub fn set_bounds_blocking(hwnd: HWND, x: i32, y: i32, width: i32, height: i32) {
    set_bounds_now(hwnd, x, y, width, height);
}

/// Show without activating or stealing focus from the foreground app (queued).
pub fn show_no_activate(hwnd: HWND) {
    enqueue(Win32Command::ShowNoActivate(raw(hwnd)));
}

/// Hide a window by handle (queued).
pub fn hide(hwnd: HWND) {
    enqueue(Win32Command::Hide(raw(hwnd)));
}

/// Toggle mouse pass-through for an overlay window (queued).
///
/// Both flags are required: `WS_EX_LAYERED` alone does not pass clicks through,
/// and `WS_EX_TRANSPARENT` alone still receives them (measured with a real
/// `SendInput` click on a magenta form underneath: `WS_EX_TRANSPARENT` only ->
/// 0 clicks reached the form; `WS_EX_LAYERED | WS_EX_TRANSPARENT` -> the form
/// received the click). DirectComposition keeps rendering correctly into the
/// layered window (the icon was still drawn at 80% over magenta).
///
/// `WS_EX_LAYERED` is kept when disabling pass-through, matching
/// `core::utils::set_click_through`; clearing only `WS_EX_TRANSPARENT` restores
/// mouse input for dragging.
pub fn set_click_through(hwnd: HWND, enabled: bool) {
    enqueue(Win32Command::SetClickThrough(raw(hwnd), enabled));
}

/// Remove a decorated window from the taskbar/Alt-Tab while keeping its title
/// bar (queued).
///
/// GPUI creates `Normal` windows with `WS_EX_APPWINDOW`, which forces a
/// taskbar button even when `WS_EX_TOOLWINDOW` is also present. Clear the
/// former and set the latter, then flush the frame change.
pub fn exclude_from_taskbar(hwnd: HWND) {
    enqueue(Win32Command::ExcludeFromTaskbar(raw(hwnd)));
}

/// Re-assert topmost for several windows without blocking the caller (queued).
pub fn force_topmost_all(hwnds: &[HWND]) {
    if hwnds.is_empty() {
        return;
    }
    enqueue(Win32Command::ForceTopmost(
        hwnds.iter().map(|hwnd| raw(*hwnd)).collect(),
    ));
}

/// Physical window rectangle as `(x, y, width, height)`.
pub fn window_rect_physical(hwnd: HWND) -> Option<(i32, i32, i32, i32)> {
    let mut rect = RECT::default();
    if let Err(error) = unsafe { GetWindowRect(hwnd, &mut rect) } {
        tracing::warn!(%error, "GetWindowRect failed");
        return None;
    }
    Some((
        rect.left,
        rect.top,
        rect.right.saturating_sub(rect.left),
        rect.bottom.saturating_sub(rect.top),
    ))
}

// -- Worker implementations -------------------------------------------------

fn make_popup_now(hwnd: HWND) {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let framed = WS_CAPTION.0
            | WS_THICKFRAME.0
            | WS_SYSMENU.0
            | WS_MINIMIZEBOX.0
            | WS_MAXIMIZEBOX.0
            | WS_BORDER.0
            | WS_DLGFRAME.0;
        let new_style = (style & !framed) | WS_POPUP.0;
        if new_style == style {
            return;
        }
        SetWindowLongPtrW(hwnd, GWL_STYLE, new_style as isize);
        if let Err(error) = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        ) {
            tracing::warn!(%error, "SetWindowPos(SWP_FRAMECHANGED) failed");
        }
        tracing::info!(
            hwnd = %format!("{:#x}", raw(hwnd)),
            before = %format!("{style:#x}"),
            after = %format!("{new_style:#x}"),
            "Win32 worker: WS_POPUP applied"
        );
    }
}

fn set_click_through_now(hwnd: HWND, enabled: bool) {
    crate::core::utils::set_click_through(hwnd, enabled);
    let ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 };
    tracing::info!(
        hwnd = %format!("{:#x}", raw(hwnd)),
        enabled,
        layered = ex_style & WS_EX_LAYERED.0 != 0,
        "Win32 worker: click-through updated"
    );
}

fn set_bounds_now(hwnd: HWND, x: i32, y: i32, width: i32, height: i32) {
    unsafe {
        if let Err(error) = SetWindowPos(hwnd, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE) {
            tracing::warn!(%error, x, y, width, height, "SetWindowPos failed");
        }
    }
}

fn show_no_activate_now(hwnd: HWND) {
    unsafe {
        if !ShowWindowAsync(hwnd, SW_SHOWNOACTIVATE).as_bool() {
            tracing::warn!("ShowWindowAsync(SW_SHOWNOACTIVATE) failed");
        }
    }
}

fn hide_now(hwnd: HWND) {
    unsafe {
        if !ShowWindowAsync(hwnd, SW_HIDE).as_bool() {
            tracing::warn!("ShowWindowAsync(SW_HIDE) failed");
        }
    }
}

fn exclude_from_taskbar_now(hwnd: HWND) {
    unsafe {
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let new_style = (ex_style | WS_EX_TOOLWINDOW.0) & !WS_EX_APPWINDOW.0;
        if new_style == ex_style {
            return;
        }
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_style as isize);
        if let Err(error) = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        ) {
            tracing::warn!(%error, "SetWindowPos(SWP_FRAMECHANGED) failed");
        }
        tracing::info!(
            hwnd = %format!("{:#x}", raw(hwnd)),
            before = %format!("{ex_style:#x}"),
            after = %format!("{new_style:#x}"),
            "Win32 worker: taskbar exclusion applied"
        );
    }
}
