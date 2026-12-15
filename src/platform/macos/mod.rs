//! macOS backend: ScreenCaptureKit capture, overlay windows, pasteboard, notifications,
//! the resident menu-bar app that owns the global hotkey, and Sparkle updates.

pub mod agent;
mod capture;
mod clipboard;
pub mod overlay;
mod updater;

pub use capture::{capture_all, has_permission};
pub use clipboard::{copy_png, copy_text, paste_text};

/// A notification banner. macOS has no per-notification icon, so `icon` is ignored.
pub fn notify(title: &str, body: &str, _icon: Option<&str>) {
    clipboard::notify(title, body);
}
