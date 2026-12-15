//! Turns an ordinary borderless window into a frozen-screen overlay: topmost, above the
//! taskbar, exactly covering its monitor.

use raw_window_handle::RawWindowHandle;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetForegroundWindow, SetWindowPos,
};

/// `x, y, w, h`: the monitor's rectangle in physical desktop pixels. `key` gives the
/// window the keyboard.
pub fn cover(handle: RawWindowHandle, x: i32, y: i32, w: u32, h: u32, key: bool) {
    let RawWindowHandle::Win32(win) = handle else { return };
    let hwnd = win.hwnd.get() as HWND;
    let flags = SWP_SHOWWINDOW | if key { 0 } else { SWP_NOACTIVATE };
    // The window was opened in logical units, which Windows can only convert at one
    // monitor's scale; placing it in pixels is exact. Moving it onto a monitor with
    // another scale makes winit resize it for that scale, so it is placed again until
    // it stays put.
    let want = RECT { left: x, top: y, right: x + w as i32, bottom: y + h as i32 };
    for _ in 0..3 {
        unsafe { SetWindowPos(hwnd, HWND_TOPMOST, x, y, w as i32, h as i32, flags) };
        let mut got = RECT::default();
        let ok = unsafe { GetWindowRect(hwnd, &mut got) } != 0;
        if ok && (got.left, got.top, got.right, got.bottom) == (want.left, want.top, want.right, want.bottom) {
            break;
        }
    }
    if key {
        // Allowed because the tray app that started this capture let us (see agent.rs).
        unsafe { SetForegroundWindow(hwnd) };
    }
}
