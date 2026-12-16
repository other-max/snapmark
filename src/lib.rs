//! snapmark: capture a screen region, annotate it in place, then save and copy it with
//! a soft drop shadow.
//!
//! Layout:
//! - `platform`: capture, clipboard and notifications for Linux (Wayland) and macOS.
//! - `editor`: the frozen full-screen overlay where the region is picked and annotated.
//! - `model`: annotations and their geometry; `render`: draws them (screen and export).
//! - `export`: drop shadow, PNG and file saving.
//! - `config`, `keys`, `tools`: settings, keyboard shortcuts and the tool list.
//! - `updates`: the Linux and Windows update check (macOS uses Sparkle, in `platform::macos`).
//! - `settings`: the Settings window, which edits the config file.

pub mod config;
mod editor;
pub mod export;
mod icons;
pub mod keys;
pub mod model;
pub mod platform;
pub mod render;
pub mod settings;
pub mod tools;
#[cfg(not(target_os = "macos"))]
pub mod updates;

use config::Config;

/// The most characters a text box holds; longer pastes are cut.
pub(crate) const MAX_PASTE: usize = 10_000;

/// Captures every monitor, runs the editor, then saves and copies the result.
pub fn shot(config: &Config) {
    let images = match platform::capture_all() {
        Ok(images) => images,
        Err(e) => {
            platform::report_error("Capture failed", &e);
            #[cfg(target_os = "macos")]
            if !platform::has_permission() {
                platform::macos::agent::open_screen_recording_settings();
            }
            return;
        }
    };
    let (keymap, warnings) = keys::Keymap::new(config.left_handed, &config.keys);
    if !warnings.is_empty() {
        platform::report_error("Some settings were ignored", &warnings.join("\n"));
    }
    if let Some(done) = editor::run(images, keymap) {
        save_and_copy(done, config);
    }
    #[cfg(not(target_os = "macos"))]
    updates::check_in_background_if_due(config);
}

/// Runs after the overlay has closed: shadow, PNG, save, clipboard, notification.
/// `done.save == false` copies to the clipboard only.
fn save_and_copy(done: editor::Finished, config: &Config) {
    let png = export::encode_png(&config.shadow.apply(done.image, done.scale));
    let save = done.save;
    if !save {
        match platform::copy_png(&png) {
            Ok(()) => platform::notify("Screenshot copied", "On the clipboard (not saved)", Some("edit-copy")),
            Err(e) => platform::report_error("Could not copy the screenshot", &e),
        }
        return;
    }
    let path = match export::save(&png, &config.save_dir()) {
        Ok(path) => path,
        Err(e) => {
            platform::report_error("Could not save the screenshot", &e);
            // Still copy it, so the capture isn't lost.
            if platform::copy_png(&png).is_ok() {
                platform::notify("Screenshot copied", "Saving failed, but it is on the clipboard", Some("edit-copy"));
            }
            return;
        }
    };
    println!("{}", path.display());
    let shown = path.display().to_string();
    // Linux: the path goes on the clipboard first, then the image. Paste gives the image,
    // and the path sits one entry back in clipboard history. The pause lets a clipboard
    // manager record the path before the image replaces it. macOS keeps no clipboard
    // history, so there only the image is copied.
    #[cfg(target_os = "linux")]
    if platform::copy_text(&shown).is_ok() {
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    match platform::copy_png(&png) {
        Ok(()) => {
            let name = path.file_name().map_or(shown.clone(), |n| n.to_string_lossy().into_owned());
            platform::notify("Screenshot copied", &format!("Saved as {name}"), Some(&shown));
        }
        Err(e) => platform::report_error("Saved, but could not copy the screenshot", &e),
    }
}
