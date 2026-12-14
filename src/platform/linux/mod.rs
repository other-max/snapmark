//! Linux backend: Wayland screen capture, a built-in clipboard server, and desktop
//! notifications over D-Bus. Needs no external programs.

mod capture;
mod clipboard;

pub use capture::capture_all;
pub use clipboard::{copy_png, copy_text, paste_text, serve_clipboard};

/// A desktop notification. `icon` is an icon name or an image path.
pub fn notify(title: &str, body: &str, icon: Option<&str>) {
    let _ = notify_rust::Notification::new()
        .appname("Snapmark")
        .summary(title)
        .body(body)
        .icon(icon.unwrap_or("dialog-information"))
        .show();
}
