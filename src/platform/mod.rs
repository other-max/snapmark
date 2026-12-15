//! Everything that differs between Linux (Wayland), macOS and Windows, behind one
//! interface:
//!
//! - `capture_all()` freezes every monitor into an [`OutputImage`].
//! - `copy_png()` / `copy_text()` put data on the clipboard so it outlives snapmark.
//! - `notify()` shows a desktop notification. Errors go through it too, because
//!   snapmark usually runs from a keyboard shortcut where nobody sees stderr.
//!
//! The rest of the crate never names a platform module directly.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;

#[cfg(target_os = "windows")]
pub mod windows;
#[cfg(target_os = "windows")]
pub use windows::*;

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
compile_error!("snapmark supports Linux (Wayland), macOS and Windows only");

pub(crate) mod layout;

/// One captured monitor: tightly packed RGBA8, `width * height * 4` bytes, in the
/// monitor's own pixels.
pub struct OutputImage {
    /// The output's name (Wayland matches it to the overlay surface).
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Top-left corner in global desktop coordinates (logical units), when the capture
    /// knows it. On Wayland it arrives later with the output's info.
    pub pos: Option<(f32, f32)>,
    /// Image pixels per logical unit (2.0 on a Retina display or at 200% scaling), when
    /// the capture knows it. On Wayland it arrives later with the output's info.
    pub scale: Option<f32>,
    /// Top-left corner in physical desktop pixels. Only Windows sets it: its desktop has
    /// no logical coordinates, so the overlay window is placed in pixels.
    pub pixel_pos: Option<(i32, i32)>,
}

/// Shows an error to the user as a notification as well as on stderr.
pub fn report_error(title: &str, err: &dyn std::fmt::Display) {
    eprintln!("snapmark: {title}: {err}");
    notify(title, &err.to_string(), None);
}
