//! The resident menu-bar app on macOS.
//!
//! macOS has no "run this command on a shortcut" setting, so Snapmark stays running with
//! a menu-bar icon and a global hotkey. Each capture runs in a fresh child process
//! (`snapmark --shot`): the overlay's event loop can only start once per process, and a
//! crash in the editor never takes the hotkey down with it.

use std::process::{Child, Command};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIconBuilder};

use super::{capture, clipboard};
use crate::config::Config;

pub const DEFAULT_HOTKEY: &str = "cmd+shift+2";

const SETTINGS_URL: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";

pub fn open_screen_recording_settings() {
    let _ = Command::new("/usr/bin/open").arg(SETTINGS_URL).spawn();
}

/// A 36 px template image (black + alpha; macOS tints it for light and dark menu bars):
/// a selection frame with an arrow, like the app's toolbar.
fn tray_icon() -> Icon {
    use tiny_skia::{LineCap, Paint, PathBuilder, Pixmap, Stroke, Transform};
    let n = 36u32;
    let mut pm = Pixmap::new(n, n).expect("pixmap");
    let mut paint = Paint::default();
    paint.set_color_rgba8(0, 0, 0, 255);
    paint.anti_alias = true;
    let stroke = Stroke { width: 3.0, line_cap: LineCap::Round, ..Default::default() };
    let mut pb = PathBuilder::new();
    // Corner brackets of a selection.
    for (x, y, dx, dy) in
        [(5.0, 5.0, 1.0, 1.0), (31.0, 5.0, -1.0, 1.0), (5.0, 31.0, 1.0, -1.0), (31.0, 31.0, -1.0, -1.0)]
    {
        pb.move_to(x + 8.0 * dx, y);
        pb.line_to(x, y);
        pb.line_to(x, y + 8.0 * dy);
    }
    // Arrow pointing up-right.
    pb.move_to(12.0, 24.0);
    pb.line_to(24.0, 12.0);
    pb.move_to(16.0, 12.0);
    pb.line_to(24.0, 12.0);
    pb.line_to(24.0, 20.0);
    if let Some(path) = pb.finish() {
        pm.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
    Icon::from_rgba(crate::render::rgba_from_pixmap(&pm), n, n).expect("icon")
}

/// Starts a capture unless one is already open.
fn shoot(running: &Mutex<Option<Child>>) {
    let mut slot = running.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(child) = slot.as_mut() {
        if matches!(child.try_wait(), Ok(None)) {
            return;
        }
    }
    if !capture::has_permission() {
        // Asks once; afterwards macOS only allows turning it on in System Settings.
        if !capture::request_permission() {
            clipboard::notify(
                "Screen Recording is off",
                "Turn on Snapmark in System Settings → Privacy & Security → Screen & System Audio Recording.",
            );
            open_screen_recording_settings();
            return;
        }
    }
    let exe = std::env::current_exe().unwrap_or_else(|_| "snapmark".into());
    match Command::new(exe).arg("--shot").spawn() {
        Ok(c) => *slot = Some(c),
        Err(e) => eprintln!("snapmark: could not start a capture: {e}"),
    }
}

pub fn run(config: &Config) {
    let Some(mtm) = MainThreadMarker::new() else { fail("Snapmark failed to start", &"not on the main thread") };
    let app = NSApplication::sharedApplication(mtm);
    // Menu-bar only: no Dock icon, no app menu.
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let spec = config.hotkey.clone().unwrap_or_else(|| DEFAULT_HOTKEY.into());
    let hotkey: Option<HotKey> = match spec.parse() {
        Ok(h) => Some(h),
        Err(e) => {
            clipboard::notify("Bad hotkey in config", &format!("{spec}: {e}"));
            DEFAULT_HOTKEY.parse().ok()
        }
    };
    let manager = GlobalHotKeyManager::new().unwrap_or_else(|e| fail("Snapmark can't watch for its shortcut", &e));
    let mut hotkey_id = None;
    if let Some(h) = hotkey {
        match manager.register(h) {
            Ok(()) => hotkey_id = Some(h.id()),
            Err(e) => {
                clipboard::notify(
                    "Shortcut unavailable",
                    &format!("{spec} is taken (is Snapmark already running?): {e}"),
                );
            }
        }
    }

    let shot_item = MenuItem::new(format!("Take screenshot   {}", pretty(&spec)), true, None);
    let settings_item = MenuItem::new("Screen Recording settings…", true, None);
    let config_item = MenuItem::new("Open config file", true, None);
    let quit_item = MenuItem::new("Quit Snapmark", true, None);
    let menu = Menu::new();
    let _ = menu.append_items(&[
        &shot_item,
        &PredefinedMenuItem::separator(),
        &settings_item,
        &config_item,
        &PredefinedMenuItem::separator(),
        &quit_item,
    ]);
    let _tray = TrayIconBuilder::new()
        .with_icon_templated(tray_icon())
        .with_tooltip("Snapmark")
        .with_menu(Box::new(menu))
        .build()
        .unwrap_or_else(|e| fail("Snapmark can't add its menu-bar icon", &e));

    // Ask for Screen Recording up front, so the first shortcut press just works.
    if !capture::has_permission() {
        capture::request_permission();
    }

    // Both handlers run on the main thread as AppKit delivers the events; anything slow
    // goes to a thread of its own.
    let running: Arc<Mutex<Option<Child>>> = Arc::default();
    {
        let running = running.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |ev: GlobalHotKeyEvent| {
            if Some(ev.id) == hotkey_id && ev.state == HotKeyState::Pressed {
                shoot(&running);
            }
        }));
    }
    let (shot_id, settings_id, config_id, quit_id) =
        (shot_item.id().clone(), settings_item.id().clone(), config_item.id().clone(), quit_item.id().clone());
    MenuEvent::set_event_handler(Some(Arc::new(move |ev: MenuEvent| {
        if ev.id == shot_id {
            let running = running.clone();
            std::thread::spawn(move || {
                // Let the menu close before the screen is frozen.
                std::thread::sleep(Duration::from_millis(250));
                shoot(&running);
            });
        } else if ev.id == settings_id {
            open_screen_recording_settings();
        } else if ev.id == config_id {
            open_config();
        } else if ev.id == quit_id {
            std::process::exit(0);
        }
    })));
    app.run();
}

/// Opens the config file in the default text editor, creating it from the commented
/// example first if there is none.
fn open_config() {
    let path = crate::config::path();
    if !path.exists() {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&path, crate::config::TEMPLATE);
    }
    let _ = Command::new("/usr/bin/open").arg("-t").arg(&path).spawn();
}

/// Startup failed in a way the app can't run without: say so and quit.
fn fail(what: &str, err: &dyn std::fmt::Display) -> ! {
    crate::platform::report_error(what, err);
    std::process::exit(1);
}

/// "cmd+shift+2" → "⌘⇧2" for the menu.
fn pretty(spec: &str) -> String {
    spec.split('+')
        .map(|part| match part.trim().to_ascii_lowercase().as_str() {
            "cmd" | "command" | "super" | "meta" | "cmdorctrl" | "commandorcontrol" => "⌘".to_string(),
            "shift" => "⇧".into(),
            "alt" | "option" => "⌥".into(),
            "ctrl" | "control" => "⌃".into(),
            other => other.trim_start_matches("key").trim_start_matches("digit").to_ascii_uppercase(),
        })
        .collect()
}
