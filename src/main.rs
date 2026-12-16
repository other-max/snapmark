//! Command line entry point. See `snapmark --help`.

// Windows: a GUI program, so starting it opens no console window. (Release builds only;
// a debug build keeps the console for its log.)
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use snapmark::config::Config;

const USAGE: &str = "\
snapmark: region screenshots with in-place annotation

Usage:
  snapmark            Linux: capture a region and annotate it.
                      macOS: start the menu-bar app that owns the capture shortcut.
                      Windows: start the tray app that owns the capture shortcut.
  snapmark --shot     Capture a region and annotate it (all platforms).
  snapmark --settings Open the Settings window.
  snapmark --check-updates
                      Linux: look for a newer release and offer to install it.
                      Windows: look for a newer release and open its download page.
                      (macOS: Check for Updates… in the menu-bar menu.)
  snapmark --help     Show this help.
  snapmark --version  Show the version.

Settings: the Settings window, or ~/.config/snapmark/config.toml by hand (on Windows
%APPDATA%\\snapmark\\config.toml; see config.example.toml in the source).
";

fn main() {
    #[cfg(windows)]
    snapmark::platform::windows::attach_console();
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--help" | "-h") => print!("{USAGE}"),
        Some("--version" | "-V") => println!("snapmark {}", env!("CARGO_PKG_VERSION")),
        // Internal: the background process that keeps a copy on the Wayland clipboard
        // after snapmark exits (see platform/linux/clipboard.rs).
        #[cfg(target_os = "linux")]
        Some("--serve-clipboard") => snapmark::platform::serve_clipboard(args.get(1).map_or("image/png", |s| s)),
        Some("--shot") => snapmark::shot(&load_config()),
        Some("--settings") => snapmark::settings::run(),
        #[cfg(not(target_os = "macos"))]
        Some("--check-updates") => snapmark::updates::check(args.get(1).is_some_and(|a| a == "--quiet")),
        #[cfg(target_os = "linux")]
        None => snapmark::shot(&load_config()),
        #[cfg(target_os = "macos")]
        None => snapmark::platform::macos::agent::run(&load_config()),
        #[cfg(target_os = "windows")]
        None => snapmark::platform::windows::agent::run(&load_config()),
        Some(other) => {
            eprint!("snapmark: unknown argument {other}\n\n{USAGE}");
            std::process::exit(2);
        }
    }
}

/// Loads the config. Problems with it are shown as a notification: snapmark usually
/// runs from a shortcut, where nobody reads stderr.
fn load_config() -> Config {
    let (config, warnings) = Config::load();
    if !warnings.is_empty() {
        snapmark::platform::report_error("Problem in config.toml", &warnings.join("\n"));
    }
    config
}
