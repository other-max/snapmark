//! The resident tray app on Windows.
//!
//! Like the macOS menu-bar app: Snapmark stays running with a tray icon and a global
//! hotkey, and each capture runs in a fresh child process (`snapmark --shot`), because
//! the overlay's event loop can only start once per process.

use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentThreadId};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, DispatchMessageW, GetMessageW, MSG, PostQuitMessage, PostThreadMessageW,
    TranslateMessage, WM_APP,
};

use super::notify;
use crate::config::Config;

pub const DEFAULT_HOTKEY: &str = "ctrl+shift+2";

/// Starts a capture unless one is already open.
fn shoot(running: &Mutex<Option<Child>>) {
    let mut slot = running.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(child) = slot.as_mut() {
        if matches!(child.try_wait(), Ok(None)) {
            return;
        }
    }
    // Windows only lets a program bring its window to the front when the user just
    // interacted with it. The hotkey or click went to us, so pass that on to the child.
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    let exe = std::env::current_exe().unwrap_or_else(|_| "snapmark.exe".into());
    match Command::new(exe).arg("--shot").spawn() {
        Ok(c) => *slot = Some(c),
        Err(e) => crate::platform::report_error("Could not start a capture", &e),
    }
}

/// Like `shoot`, after a pause so a menu or click has finished before the screen freezes.
fn shoot_soon(running: &Arc<Mutex<Option<Child>>>) {
    let running = running.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(250));
        shoot(&running);
    });
}

/// True when another Snapmark tray app is already running for this user.
fn already_running() -> bool {
    let name: Vec<u16> = "Local\\Snapmark-tray".encode_utf16().chain([0]).collect();
    // The handle is never closed: the mutex lives as long as this process.
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    !handle.is_null() && unsafe { GetLastError() } == ERROR_ALREADY_EXISTS
}

/// The global shortcut, owned by the message-loop thread (Windows delivers a hotkey to
/// the thread that registered it), and what the menu and tooltip say about it.
struct Hotkey {
    manager: GlobalHotKeyManager,
    current: Option<HotKey>,
    /// The id the hotkey handler starts captures for (shared with that handler).
    id: Arc<Mutex<Option<u32>>>,
    /// The registered shortcut as the menu shows it, e.g. "Ctrl+Shift+2".
    shown: Option<String>,
    shot_item: MenuItem,
    tray: TrayIcon,
}

impl Hotkey {
    /// Registers `spec` (None: the default) in place of the current shortcut. A new one
    /// that can't be had leaves the working one in place; a notification says why. With
    /// none working, the tray icon still takes screenshots.
    fn set(&mut self, spec: Option<String>) {
        let mut spec = spec.unwrap_or_else(|| DEFAULT_HOTKEY.into());
        let wanted: HotKey = match spec.parse() {
            Ok(k) => k,
            Err(e) => {
                notify("Bad hotkey in config", &format!("{spec}: {e}"), None);
                // Keep a working shortcut; at startup, fall back to the default.
                if self.current.is_some() {
                    return;
                }
                spec = DEFAULT_HOTKEY.into();
                DEFAULT_HOTKEY.parse().expect("default hotkey")
            }
        };
        if self.current == Some(wanted) {
            return;
        }
        // The new one first: if another app holds it, the old one keeps working.
        if let Err(e) = self.manager.register(wanted) {
            let kept = match &self.shown {
                Some(k) => format!(" Still using {k}."),
                None => String::new(),
            };
            notify(
                "Shortcut unavailable",
                &format!("{} is taken by another app ({e}); choose another in Settings.{kept}", pretty(&spec)),
                None,
            );
            if self.current.is_some() {
                return;
            }
        } else {
            if let Some(old) = self.current.replace(wanted) {
                let _ = self.manager.unregister(old);
            }
            self.shown = Some(pretty(&spec));
        }
        *self.id.lock().unwrap_or_else(|e| e.into_inner()) = self.current.map(|k| k.id());
        let shortcut = self.shown.clone();
        self.shot_item.set_text(match &shortcut {
            Some(k) => format!("Take screenshot\t{k}"),
            None => "Take screenshot".into(),
        });
        let _ = self.tray.set_tooltip(Some(match &shortcut {
            Some(k) => format!("Snapmark: {k} or click to take a screenshot"),
            None => "Snapmark: click to take a screenshot".into(),
        }));
    }
}

/// Posted to the message loop when the Settings window closes: reload the config.
const RELOAD_CONFIG: u32 = WM_APP + 1;
/// Set along with RELOAD_CONFIG: a modal loop (the open tray menu) swallows thread
/// messages, so the loop also reloads on the next message of any kind.
static RELOAD_PENDING: AtomicBool = AtomicBool::new(false);

pub fn run(config: &Config) {
    super::dpi_aware();
    if already_running() {
        let spec = config.hotkey.clone().unwrap_or_else(|| DEFAULT_HOTKEY.into());
        notify("Snapmark is already running", &format!("Press {} or click its tray icon.", pretty(&spec)), None);
        return;
    }
    let manager = match GlobalHotKeyManager::new() {
        Ok(m) => m,
        Err(e) => return crate::platform::report_error("Snapmark can't watch for its shortcut", &e),
    };

    let shot_item = MenuItem::new("Take screenshot", true, None);
    let update_item = MenuItem::new("Check for updates", true, None);
    let folder_item = MenuItem::new("Open screenshots folder", true, None);
    let settings_item = MenuItem::new("Settings…", true, None);
    let quit_item = MenuItem::new("Quit Snapmark", true, None);
    let menu = Menu::new();
    let _ = menu.append_items(&[
        &shot_item,
        &PredefinedMenuItem::separator(),
        &folder_item,
        &settings_item,
        &update_item,
        &PredefinedMenuItem::separator(),
        &quit_item,
    ]);
    // The app icon, embedded in snapmark.exe by build.rs.
    let icon = match Icon::from_resource(1, None) {
        Ok(i) => i,
        Err(e) => return crate::platform::report_error("Snapmark can't load its icon", &e),
    };
    // Kept alive (in `hotkey`) until the message loop ends: dropping it removes the icon.
    let tray = match TrayIconBuilder::new()
        .with_icon(icon)
        .with_tooltip("Snapmark")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
    {
        Ok(t) => t,
        Err(e) => return crate::platform::report_error("Snapmark can't add its tray icon", &e),
    };
    let hotkey_id: Arc<Mutex<Option<u32>>> = Arc::default();
    let mut hotkey =
        Hotkey { manager, current: None, id: hotkey_id.clone(), shown: None, shot_item: shot_item.clone(), tray };
    hotkey.set(config.hotkey.clone());

    // The handlers run on this thread, inside the message loop below.
    let running: Arc<Mutex<Option<Child>>> = Arc::default();
    {
        let running = running.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |ev: GlobalHotKeyEvent| {
            let ours = Some(ev.id) == *hotkey_id.lock().unwrap_or_else(|e| e.into_inner());
            if ours && ev.state == HotKeyState::Pressed {
                shoot(&running);
            }
        }));
    }
    {
        let running = running.clone();
        TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                shoot_soon(&running);
            }
        }));
    }
    let main_thread = unsafe { GetCurrentThreadId() };
    let (shot_id, update_id, folder_id, settings_id, quit_id) = (
        shot_item.id().clone(),
        update_item.id().clone(),
        folder_item.id().clone(),
        settings_item.id().clone(),
        quit_item.id().clone(),
    );
    MenuEvent::set_event_handler(Some(Arc::new(move |ev: MenuEvent| {
        if ev.id == shot_id {
            shoot_soon(&running);
        } else if ev.id == update_id {
            // Its own process: the check waits on the network.
            spawn_self("--check-updates");
        } else if ev.id == folder_id {
            open_folder();
        } else if ev.id == settings_id {
            open_settings(main_thread);
        } else if ev.id == quit_id {
            unsafe { PostQuitMessage(0) };
        }
    })));

    welcome(hotkey.shown.as_deref());
    crate::updates::check_in_background_if_due(config);

    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
        if RELOAD_PENDING.swap(false, Ordering::Relaxed) {
            // A config that no longer parses keeps the shortcut that works.
            match Config::read() {
                Ok(c) => hotkey.set(c.hotkey),
                Err(e) => crate::platform::report_error("Problem in config.toml", &e),
            }
        }
        if msg.hwnd.is_null() && msg.message == RELOAD_CONFIG {
            continue;
        }
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    drop(hotkey);
}

/// Starts `snapmark <arg>` and returns it, or says why it couldn't.
fn spawn_self(arg: &str) -> Option<Child> {
    let exe = std::env::current_exe().unwrap_or_else(|_| "snapmark.exe".into());
    match Command::new(exe).arg(arg).spawn() {
        Ok(c) => Some(c),
        Err(e) => {
            crate::platform::report_error("Snapmark couldn't start", &e);
            None
        }
    }
}

/// Opens the folder screenshots are saved in (as the config says now).
fn open_folder() {
    let dir = Config::load().0.save_dir();
    let _ = std::fs::create_dir_all(&dir);
    // Explorer only understands backslashes ("D:/Shots" opens Documents).
    let dir = dir.to_string_lossy().replace('/', "\\");
    let _ = Command::new("explorer.exe").arg(dir).spawn();
}

/// The Settings window is open (only one at a time).
static SETTINGS_OPEN: AtomicBool = AtomicBool::new(false);

/// Opens the Settings window (`snapmark --settings`, a process of its own) unless it is
/// open already. When it closes, the message loop reloads the config, so a new
/// shortcut takes effect.
fn open_settings(main_thread: u32) {
    if SETTINGS_OPEN.swap(true, Ordering::Relaxed) {
        return;
    }
    // The menu click went to us: let the new window come to the front.
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    let Some(mut child) = spawn_self("--settings") else {
        SETTINGS_OPEN.store(false, Ordering::Relaxed);
        return;
    };
    std::thread::spawn(move || {
        let _ = child.wait();
        SETTINGS_OPEN.store(false, Ordering::Relaxed);
        RELOAD_PENDING.store(true, Ordering::Relaxed);
        unsafe { PostThreadMessageW(main_thread, RELOAD_CONFIG, 0, 0) };
    });
}

/// The first time Snapmark runs, says where it went: it has no window, and Windows may
/// tuck new tray icons behind the ^ arrow next to the clock.
fn welcome(shortcut: Option<&str>) {
    let marker = crate::config::state_path().with_file_name("welcomed");
    if marker.exists() {
        return;
    }
    if let Some(dir) = marker.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&marker, "");
    let how = match shortcut {
        Some(k) => format!("Press {k} to take a screenshot. "),
        None => String::new(),
    };
    notify(
        "Snapmark is running",
        &format!("{how}It lives in the notification area by the clock (look behind the ^ arrow)."),
        None,
    );
}

/// "ctrl+shift+2" → "Ctrl+Shift+2" for the menu and notifications.
fn pretty(spec: &str) -> String {
    spec.split('+')
        .map(|part| {
            let p = part.trim().to_ascii_lowercase();
            match p.as_str() {
                "ctrl" | "control" | "cmdorctrl" | "commandorcontrol" => "Ctrl".to_string(),
                "shift" => "Shift".into(),
                "alt" | "option" => "Alt".into(),
                "super" | "meta" | "cmd" | "command" => "Win".into(),
                other => other.trim_start_matches("key").trim_start_matches("digit").to_ascii_uppercase(),
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

#[cfg(test)]
mod tests {
    #[test]
    fn pretty_hotkeys() {
        assert_eq!(super::pretty("ctrl+shift+2"), "Ctrl+Shift+2");
        assert_eq!(super::pretty("Alt+KeyS"), "Alt+S");
    }
}
