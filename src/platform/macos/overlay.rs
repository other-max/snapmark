//! Turns an ordinary borderless window into a frozen-screen overlay: above the menu bar
//! and Dock, on the current Space (even over a full-screen app), and exactly covering
//! its display.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSScreen, NSView, NSWindowCollectionBehavior};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use raw_window_handle::RawWindowHandle;

/// Above the menu bar (24) and its status items (25), below pop-up menus (101).
const LEVEL: isize = 26;

/// `x, y, w, h`: the display's rectangle in global top-left-origin points.
pub fn cover(handle: RawWindowHandle, x: f32, y: f32, w: f32, h: f32, key: bool) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let RawWindowHandle::AppKit(h_appkit) = handle else { return };
    let view: Retained<NSView> = match unsafe { Retained::retain(h_appkit.ns_view.as_ptr().cast::<NSView>()) } {
        Some(v) => v,
        None => return,
    };
    let Some(window) = view.window() else { return };
    // AppKit's global space has its origin at the main display's bottom-left, y up.
    let screens = NSScreen::screens(mtm);
    let main_h = screens.firstObject().map_or(h as f64, |s| s.frame().size.height);
    let frame = NSRect::new(NSPoint::new(x as f64, main_h - y as f64 - h as f64), NSSize::new(w as f64, h as f64));
    window.setLevel(LEVEL);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    window.setHasShadow(false);
    window.setFrame_display(frame, true);
    let app = NSApplication::sharedApplication(mtm);
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    if key {
        window.makeKeyAndOrderFront(None);
    } else {
        window.orderFrontRegardless();
    }
}

/// Brings this process's windows to the front, as the Settings window opens: a process
/// started from the menu bar isn't the active app.
pub fn bring_to_front() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    #[allow(deprecated)]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
}
