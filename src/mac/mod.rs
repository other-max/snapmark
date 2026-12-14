//! macOS backends: ScreenCaptureKit capture, overlay windows, pasteboard, and the
//! resident menu-bar app that owns the global hotkey.

pub mod agent;
pub mod capture;
pub mod clipboard;
pub mod overlay;
