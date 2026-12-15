//! The resident tray app on Windows.
//!
//! Like the macOS menu-bar app: Snapmark stays running with a tray icon and a global
//! hotkey, and each capture runs in a fresh child process (`snapmark --shot`), because
//! the overlay's event loop can only start once per process.

use std::process::{Child, Command};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, DispatchMessageW, GetMessageW, MSG, PostQuitMessage, TranslateMessage,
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

pub fn run(config: &Config) {
    super::dpi_aware();
    let spec = config.hotkey.clone().unwrap_or_else(|| DEFAULT_HOTKEY.into());
    if already_running() {
        notify("Snapmark is already running", &format!("Press {} or click its tray icon.", pretty(&spec)), None);
        return;
    }
    let (spec, hotkey): (String, Option<HotKey>) = match spec.parse() {
        Ok(h) => (spec, Some(h)),
        Err(e) => {
            notify("Bad hotkey in config", &format!("{spec}: {e}"), None);
            (DEFAULT_HOTKEY.into(), DEFAULT_HOTKEY.parse().ok())
        }
    };
    let manager = match GlobalHotKeyManager::new() {
        Ok(m) => m,
        Err(e) => return crate::platform::report_error("Snapmark can't watch for its shortcut", &e),
    };
    let mut hotkey_id = None;
    if let Some(h) = hotkey {
        match manager.register(h) {
            Ok(()) => hotkey_id = Some(h.id()),
            Err(e) => notify(
                "Shortcut unavailable",
                &format!("{} is taken by another app; set another `hotkey` in the config: {e}", pretty(&spec)),
                None,
            ),
        }
    }
    let shortcut = hotkey_id.map(|_| pretty(&spec));

    let shot_item = MenuItem::new(
        match &shortcut {
            Some(k) => format!("Take screenshot\t{k}"),
            None => "Take screenshot".into(),
        },
        true,
        None,
    );
    let config_item = MenuItem::new("Open config file", true, None);
    let folder_item = MenuItem::new("Open screenshots folder", true, None);
    let quit_item = MenuItem::new("Quit Snapmark", true, None);
    let menu = Menu::new();
    let _ = menu.append_items(&[
        &shot_item,
        &PredefinedMenuItem::separator(),
        &folder_item,
        &config_item,
        &PredefinedMenuItem::separator(),
        &quit_item,
    ]);
    let tooltip = match &shortcut {
        Some(k) => format!("Snapmark: {k} or click to take a screenshot"),
        None => "Snapmark: click to take a screenshot".into(),
    };
    // The app icon, embedded in snapmark.exe by build.rs.
    let icon = match Icon::from_resource(1, None) {
        Ok(i) => i,
        Err(e) => return crate::platform::report_error("Snapmark can't load its icon", &e),
    };
    // Kept alive until the message loop ends: dropping it removes the icon.
    let tray = match TrayIconBuilder::new()
        .with_icon(icon)
        .with_tooltip(tooltip)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
    {
        Ok(t) => t,
        Err(e) => return crate::platform::report_error("Snapmark can't add its tray icon", &e),
    };

    // The handlers run on this thread, inside the message loop below.
    let running: Arc<Mutex<Option<Child>>> = Arc::default();
    {
        let running = running.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |ev: GlobalHotKeyEvent| {
            if Some(ev.id) == hotkey_id && ev.state == HotKeyState::Pressed {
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
    let save_dir = config.save_dir();
    let (shot_id, config_id, folder_id, quit_id) =
        (shot_item.id().clone(), config_item.id().clone(), folder_item.id().clone(), quit_item.id().clone());
    MenuEvent::set_event_handler(Some(Arc::new(move |ev: MenuEvent| {
        if ev.id == shot_id {
            shoot_soon(&running);
        } else if ev.id == config_id {
            open_config();
        } else if ev.id == folder_id {
            let _ = std::fs::create_dir_all(&save_dir);
            // Explorer only understands backslashes ("D:/Shots" opens Documents).
            let dir = save_dir.to_string_lossy().replace('/', "\\");
            let _ = Command::new("explorer.exe").arg(dir).spawn();
        } else if ev.id == quit_id {
            unsafe { PostQuitMessage(0) };
        }
    })));

    welcome(shortcut.as_deref());

    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    drop(tray);
    drop(manager);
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

/// Opens the config file in Notepad, creating it from the commented example first if
/// there is none. Notepad, because .toml files usually have no app associated.
fn open_config() {
    let path = crate::config::path();
    if !path.exists() {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&path, crate::config::TEMPLATE);
    }
    let _ = Command::new("notepad.exe").arg(&path).spawn();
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
