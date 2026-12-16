//! The resident menu-bar app on macOS.
//!
//! macOS has no "run this command on a shortcut" setting, so Snapmark stays running with
//! a menu-bar icon and a global hotkey. Each capture runs in a fresh child process
//! (`snapmark --shot`): the overlay's event loop can only start once per process, and a
//! crash in the editor never takes the hotkey down with it.

use std::cell::{Cell, RefCell};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAlert, NSAlertSecondButtonReturn, NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy,
    NSApplicationDelegate, NSRunningApplication,
};
use objc2_foundation::{NSNotification, NSString, NSUserDefaults};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use super::{capture, notify, updater};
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

/// Names the menu-bar icon, so macOS remembers where it sits.
const TRAY_NAME: &str = "Snapmark";

/// Where a new menu-bar icon goes the first time: macOS adds it at the left end of the
/// icons, which on a MacBook with a full menu bar is behind the camera notch, out of sight
/// and out of reach. macOS keeps each named icon's place in the app's defaults as its
/// distance from the right edge of the screen; seeding it puts Snapmark at the right end
/// instead, next to the system icons. Only when no place is stored yet: once someone
/// ⌘-drags the icon, macOS writes its new place here and that wins.
fn seed_tray_position() {
    let defaults = NSUserDefaults::standardUserDefaults();
    let key = NSString::from_str(&format!("NSStatusItem Preferred Position {TRAY_NAME}"));
    if defaults.objectForKey(&key).is_none() {
        defaults.setDouble_forKey(0.0, &key);
    }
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
            super::notify(
                "Screen Recording is off",
                "Turn on Snapmark in System Settings → Privacy & Security → Screen & System Audio Recording.",
                None,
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

    let manager = GlobalHotKeyManager::new().unwrap_or_else(|e| fail("Snapmark can't watch for its shortcut", &e));
    let shot_item = MenuItem::new("Take screenshot", true, None);
    let update_item = MenuItem::new(updater::CHECK_LABEL, true, None);
    let settings_item = MenuItem::new("Settings…", true, None);
    let permission_item = MenuItem::new("Screen Recording settings…", true, None);
    let quit_item = MenuItem::new("Quit Snapmark", true, None);
    let menu = Menu::new();
    let _ = menu.append_items(&[
        &shot_item,
        &update_item,
        &PredefinedMenuItem::separator(),
        &settings_item,
        &permission_item,
        &PredefinedMenuItem::separator(),
        &quit_item,
    ]);
    HOTKEY.with(|h| {
        *h.borrow_mut() = Some(Hotkey { manager, current: None, applied: None, shot_item: shot_item.clone() })
    });
    set_hotkey(config.hotkey.clone());
    // The status item may only be made once the run loop is going (tray-icon's rule on
    // macOS): before that it can fail to show. The delegate makes it on launch, and
    // starts the updater then too.
    let label_item = update_item.clone();
    SETUP.with(|s| {
        *s.borrow_mut() = Some(Box::new(move || {
            seed_tray_position();
            updater::start(mtm, label_item);
            let tray = TrayIconBuilder::new()
                .with_autosave_name(TRAY_NAME)
                .with_icon_templated(tray_icon())
                .with_tooltip("Snapmark")
                .with_menu(Box::new(menu))
                .build()
                .unwrap_or_else(|e| fail("Snapmark can't add its menu-bar icon", &e));
            TRAY.with(|t| *t.borrow_mut() = Some(tray));
        }));
    });
    let delegate = AppDelegate::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // Before launch finishes, so a banner click that launched Snapmark is handled too.
    notify::handle_clicks();

    // Both handlers run on the main thread as AppKit delivers the events; anything slow
    // goes to a thread of its own.
    let running: Arc<Mutex<Option<Child>>> = Arc::default();
    {
        let running = running.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |ev: GlobalHotKeyEvent| {
            // Not while the "running" note is up: the capture would freeze it on screen.
            let current = HOTKEY_ID.load(Ordering::Relaxed);
            if current != 0 && ev.id == current && ev.state == HotKeyState::Pressed && !ALERT_OPEN.with(Cell::get) {
                shoot(&running);
            }
        }));
    }
    let (shot_id, update_id, settings_id, permission_id, quit_id) = (
        shot_item.id().clone(),
        update_item.id().clone(),
        settings_item.id().clone(),
        permission_item.id().clone(),
        quit_item.id().clone(),
    );
    MenuEvent::set_event_handler(Some(Arc::new(move |ev: MenuEvent| {
        if ev.id == shot_id {
            let running = running.clone();
            std::thread::spawn(move || {
                // Let the menu close before the screen is frozen.
                std::thread::sleep(Duration::from_millis(250));
                shoot(&running);
            });
        } else if ev.id == update_id {
            if let Some(mtm) = MainThreadMarker::new() {
                updater::check_now(mtm);
            }
        } else if ev.id == settings_id {
            open_settings();
        } else if ev.id == permission_id {
            open_screen_recording_settings();
        } else if ev.id == quit_id {
            std::process::exit(0);
        }
    })));
    app.run();
    drop(delegate);
}

thread_local! {
    /// Builds the menu-bar icon; run once the app has finished launching.
    static SETUP: RefCell<Option<Box<dyn FnOnce()>>> = RefCell::new(None);
    /// Kept alive here: dropping or hiding it removes the icon, and macOS then forgets
    /// where the user had dragged it.
    static TRAY: RefCell<Option<TrayIcon>> = const { RefCell::new(None) };
    /// The registered capture shortcut, and the menu item that shows it.
    static HOTKEY: RefCell<Option<Hotkey>> = const { RefCell::new(None) };
    /// The capture shortcut as the menu shows it, e.g. "⌘⇧2"; None if it didn't register.
    static SHORTCUT: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The "running" note is on screen.
    static ALERT_OPEN: Cell<bool> = const { Cell::new(false) };
}

const WELCOMED_KEY: &str = "SnapmarkShownRunningNote";

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SnapmarkAppDelegate"]
    struct AppDelegate;

    unsafe impl NSObjectProtocol for AppDelegate {}

    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _note: &NSNotification) {
            if let Some(setup) = SETUP.with(|s| s.borrow_mut().take()) {
                setup();
            }
            // Ask for Screen Recording up front, so the first shortcut press just works.
            if !capture::has_permission() {
                capture::request_permission();
            }
            // A menu-bar app shows no window, so the first launch says where it went. An
            // alert, not a notification: those can be silently switched off.
            let defaults = NSUserDefaults::standardUserDefaults();
            let key = NSString::from_str(WELCOMED_KEY);
            if !defaults.boolForKey(&key) {
                defaults.setBool_forKey(true, &key);
                show_running_alert(self.mtm());
            }
        }

        /// Opening the app while it's already running (Finder, Spotlight, Launchpad).
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn should_handle_reopen(&self, _app: &NSApplication, _visible: bool) -> bool {
            show_running_alert(self.mtm());
            false
        }
    }
);

impl AppDelegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

/// "Snapmark is running" with a way out: the menu-bar icon can be hidden (by the notch, or
/// a full menu bar), and a running app can't be moved to the Trash.
fn show_running_alert(mtm: MainThreadMarker) {
    if ALERT_OPEN.with(|a| a.replace(true)) {
        return;
    }
    let app = NSApplication::sharedApplication(mtm);
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    let how = match SHORTCUT.with(|s| s.borrow().clone()) {
        Some(k) => format!("Press {k} to take a screenshot."),
        None => "Its shortcut isn't working (see the notification); use Take screenshot in its menu.".into(),
    };
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str("Snapmark is running"));
    alert.setInformativeText(&NSString::from_str(&format!(
        "{how}\n\nSnapmark has no window: it lives in the menu bar, as a frame with an arrow, \
         next to the system icons at first. To move it, hold ⌘ and drag it. If you can't see it, the menu bar \
         may be too full and macOS hides it behind the camera notch, or it is switched off \
         in System Settings → Menu Bar. Open Snapmark again any time to get back here."
    )));
    alert.addButtonWithTitle(&NSString::from_str("OK"));
    alert.addButtonWithTitle(&NSString::from_str("Quit Snapmark"));
    let quit = alert.runModal() == NSAlertSecondButtonReturn;
    ALERT_OPEN.with(|a| a.set(false));
    if quit {
        std::process::exit(0);
    }
    // Give focus back to the app that had it.
    app.hide(None);
}

struct Hotkey {
    manager: GlobalHotKeyManager,
    current: Option<HotKey>,
    /// The config's `hotkey` as last applied, so an unchanged one isn't reported again.
    applied: Option<Option<String>>,
    shot_item: MenuItem,
}

/// The id of the registered capture shortcut, 0 for none. Read by the hotkey handler.
static HOTKEY_ID: AtomicU32 = AtomicU32::new(0);

/// Registers the capture shortcut (`None`: the default) in place of the current one, and
/// shows it in the menu. A bad or taken shortcut is reported and the current one kept.
fn set_hotkey(spec: Option<String>) {
    HOTKEY.with(|h| {
        let mut h = h.borrow_mut();
        let Some(h) = h.as_mut() else { return };
        if h.applied.as_ref() == Some(&spec) {
            return;
        }
        h.applied = Some(spec.clone());
        let mut spec = spec.unwrap_or_else(|| DEFAULT_HOTKEY.into());
        let wanted: HotKey = match spec.parse() {
            Ok(k) => k,
            Err(e) => {
                super::notify("Bad hotkey in config", &format!("{spec}: {e}"), None);
                spec = DEFAULT_HOTKEY.into();
                DEFAULT_HOTKEY.parse().expect("default hotkey")
            }
        };
        if h.current == Some(wanted) {
            return;
        }
        let old = h.current.take();
        if let Some(old) = old {
            let _ = h.manager.unregister(old);
        }
        match h.manager.register(wanted) {
            Ok(()) => h.current = Some(wanted),
            Err(e) => {
                super::notify(
                    "Shortcut unavailable",
                    &format!("{spec} is taken by another app, or Snapmark is running twice: {e}"),
                    None,
                );
                if old.is_some_and(|k| h.manager.register(k).is_ok()) {
                    h.current = old;
                    return;
                }
            }
        }
        HOTKEY_ID.store(h.current.map_or(0, |k| k.id()), Ordering::Relaxed);
        // What to tell people to press: only a shortcut that actually registered.
        let shortcut = h.current.map(|_| pretty(&spec));
        h.shot_item.set_text(match &shortcut {
            Some(k) => format!("Take screenshot   {k}"),
            None => "Take screenshot".into(),
        });
        SHORTCUT.with(|s| *s.borrow_mut() = shortcut);
    });
}

/// The process id of the open Settings window, 0 for none.
static SETTINGS_PID: AtomicU32 = AtomicU32::new(0);

/// Opens the Settings window (`snapmark --settings`, a process of its own), or brings it
/// to the front if it is open. When it closes, a changed shortcut takes effect.
fn open_settings() {
    let pid = SETTINGS_PID.load(Ordering::Relaxed);
    if pid != 0 {
        // Still starting up, it isn't an app yet: it comes to the front by itself then.
        if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid as i32) {
            #[allow(deprecated)]
            app.activateWithOptions(NSApplicationActivationOptions::ActivateIgnoringOtherApps);
        }
        return;
    }
    let exe = std::env::current_exe().unwrap_or_else(|_| "snapmark".into());
    let mut child = match Command::new(exe).arg("--settings").spawn() {
        Ok(c) => c,
        Err(e) => return crate::platform::report_error("Could not open Settings", &e),
    };
    SETTINGS_PID.store(child.id(), Ordering::Relaxed);
    std::thread::spawn(move || {
        let _ = child.wait();
        SETTINGS_PID.store(0, Ordering::Relaxed);
        // A config that no longer parses keeps the shortcut that works.
        dispatch2::DispatchQueue::main().exec_async(|| match Config::read() {
            Ok(c) => set_hotkey(c.hotkey),
            Err(e) => crate::platform::report_error("Problem in config.toml", &e),
        });
    });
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
