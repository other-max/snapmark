//! Windows backend (experimental): GDI screen capture, overlay windows, the clipboard,
//! toast notifications, and the resident tray app that owns the global hotkey.
//!
//! Nobody has run this on a real Windows machine yet; CI only builds and unit-tests it.

pub mod agent;
mod capture;
mod clipboard;
pub mod overlay;

pub use capture::capture_all;
pub use clipboard::{copy_png, copy_text, paste_text};

/// A toast notification. `icon` is shown as a picture when it is an image file (the
/// saved screenshot); icon names are ignored.
///
/// Snapmark isn't installed with a Start-menu entry, so Windows only shows toasts under a
/// registered app's name: they appear as coming from Windows PowerShell.
pub fn notify(title: &str, body: &str, icon: Option<&str>) {
    let mut n = notify_rust::Notification::new();
    n.summary(title).body(body);
    if let Some(path) = icon.filter(|p| std::path::Path::new(p).is_file()) {
        n.image_path(path);
    }
    let _ = n.show();
}

/// Makes the process DPI aware, so it sees monitors in real pixels (a 4K monitor at 200%
/// is 3840 pixels wide, not 1920) and captures them sharp. It must happen before the
/// first window or capture; winit later asks for the same and gets it.
pub(crate) fn dpi_aware() {
    use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
    // Fails harmlessly when it is already set.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// snapmark.exe is a GUI program, so it has no console of its own. When it was started
/// from a terminal, write `--help`, `--version` and error messages there instead.
pub fn attach_console() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}
