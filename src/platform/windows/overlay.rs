//! Turns an ordinary borderless window into a frozen-screen overlay: topmost, above the
//! taskbar, exactly covering its monitor.

use raw_window_handle::RawWindowHandle;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetForegroundWindow, SetWindowPos,
};

/// `x, y, w, h`: the monitor's rectangle in physical desktop pixels. `key` gives the
/// window the keyboard.
pub fn cover(handle: RawWindowHandle, x: i32, y: i32, w: u32, h: u32, key: bool) {
    let RawWindowHandle::Win32(win) = handle else { return };
    let hwnd = win.hwnd.get() as HWND;
    let flags = SWP_SHOWWINDOW | if key { 0 } else { SWP_NOACTIVATE };
    // The window was opened in logical units, which Windows can only convert at one
    // monitor's scale; placing it in pixels is exact. Moving it onto a monitor with
    // another scale makes winit resize it for that scale, so it is placed twice: the
    // second time it is already there and nothing changes the size.
    for _ in 0..2 {
        unsafe { SetWindowPos(hwnd, HWND_TOPMOST, x, y, w as i32, h as i32, flags) };
    }
    if key {
        // Allowed because the tray app that started this capture let us (see agent.rs).
        unsafe { SetForegroundWindow(hwnd) };
    }
}
