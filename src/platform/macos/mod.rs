//! macOS backend: ScreenCaptureKit capture, overlay windows, pasteboard, notifications,
//! the resident menu-bar app that owns the global hotkey, and Sparkle updates.

pub mod agent;
mod capture;
mod clipboard;
mod notify;
pub mod overlay;
mod updater;

pub use capture::{capture_all, has_permission};
pub use clipboard::{copy_png, copy_text, paste_text};

/// A notification banner. macOS has no per-notification icon: an `icon` that is a file's
/// path (a saved screenshot) becomes the banner's thumbnail, and clicking the banner shows
/// the file in Finder; an icon name is ignored.
pub fn notify(title: &str, body: &str, icon: Option<&str>) {
    notify::notify(title, body, icon.map(std::path::Path::new).filter(|p| p.is_absolute()));
}
