//! Settings from ~/.config/snapmark/config.toml (every key optional; documented in
//! config.example.toml at the root of the repository), and the state remembered
//! between captures.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Config {
    pub save_dir: Option<String>,
    /// Mouse in the left hand: mirror the single-key shortcuts onto the right half.
    pub left_handed: bool,
    /// macOS and Windows: global shortcut for a capture, e.g. "cmd+shift+2" (Linux binds
    /// it in the desktop's keyboard settings instead).
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    pub hotkey: Option<String>,
    /// Rebinds single-key shortcuts: action name = key, e.g. `copy_save = "Space"`.
    pub keys: BTreeMap<String, String>,
    pub shadow: ShadowCfg,
    /// Linux: look for a new release once a day (macOS: Sparkle has its own setting).
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub check_for_updates: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            save_dir: None,
            left_handed: false,
            hotkey: None,
            keys: BTreeMap::new(),
            shadow: ShadowCfg::default(),
            check_for_updates: true,
        }
    }
}

/// Written by "Edit config file" in the Settings window, and by the Windows menu's "Open
/// config file", when there is no config yet.
pub const TEMPLATE: &str = include_str!("../config.example.toml");

/// Every key the config file may hold, per table ("" = top level).
const KNOWN: [(&str, &[&str]); 2] = [
    ("", &["save_dir", "left_handed", "hotkey", "keys", "shadow", "check_for_updates"]),
    ("shadow", &["enabled", "radius", "offset_y", "opacity"]),
];

#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
pub struct ShadowCfg {
    pub enabled: bool,
    pub radius: u32,
    pub offset_y: i32,
    pub opacity: f32,
}

impl ShadowCfg {
    /// The image on a transparent margin with this shadow, or as it is when disabled.
    /// Sizes are in logical pixels; `scale` (image pixels per logical pixel) keeps a
    /// HiDPI capture's shadow in proportion.
    pub fn apply(&self, img: crate::export::Rgba, scale: f32) -> crate::export::Rgba {
        if !self.enabled {
            return img;
        }
        let shadow = crate::export::Shadow {
            radius: (self.radius.min(200) as f32 * scale).round() as u32,
            offset: (0, (self.offset_y.clamp(-200, 200) as f32 * scale).round() as i32),
            opacity: self.opacity.clamp(0.0, 1.0),
        };
        crate::export::with_drop_shadow(&img, &shadow)
    }
}

impl Default for ShadowCfg {
    fn default() -> Self {
        ShadowCfg { enabled: true, radius: 22, offset_y: 9, opacity: 0.55 }
    }
}

/// Removes each entry of `table` that doesn't deserialize as part of a `T`, with a warning.
fn drop_invalid<T: serde::de::DeserializeOwned>(table: &mut toml::Table, prefix: &str, warnings: &mut Vec<String>) {
    table.retain(|k, v| {
        let one = toml::Table::from_iter([(k.to_string(), v.clone())]);
        match one.try_into::<T>() {
            Ok(_) => true,
            Err(e) => {
                warnings.push(format!("bad value for \"{prefix}{k}\" (ignored): {}", e.message().trim()));
                false
            }
        }
    });
}

fn home() -> PathBuf {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    PathBuf::from(std::env::var(var).unwrap_or_else(|_| ".".into()))
}

/// ~/.config/snapmark/config.toml; on Windows %APPDATA%\snapmark\config.toml.
pub fn path() -> PathBuf {
    #[cfg(windows)]
    let base = dirs::config_dir().unwrap_or_else(home);
    #[cfg(not(windows))]
    let base = std::env::var("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|_| home().join(".config"));
    base.join("snapmark").join("config.toml")
}

impl Config {
    /// Reads the config file. A missing file gives the defaults. Returns a warning for
    /// a file that can't be read (the defaults are used then) and for each unknown key.
    /// Like `load`, but a file that can't be read or parsed is an error rather than the
    /// defaults, for callers that should keep what they have then.
    pub fn read() -> Result<Config, String> {
        match std::fs::read_to_string(path()) {
            Ok(s) => {
                toml::from_str::<toml::Table>(&s).map_err(|e| format!("{}: {e}", path().display()))?;
                Ok(Config::parse(&s).0)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(format!("can't read {}: {e}", path().display())),
        }
    }

    pub fn load() -> (Config, Vec<String>) {
        match std::fs::read_to_string(path()) {
            Ok(s) => Config::parse(&s),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Config::default(), Vec::new()),
            Err(e) => (Config::default(), vec![format!("can't read {}: {e}", path().display())]),
        }
    }

    pub(crate) fn parse(s: &str) -> (Config, Vec<String>) {
        let table: toml::Table = match toml::from_str(s) {
            Ok(t) => t,
            Err(e) => return (Config::default(), vec![format!("{}: {e}", path().display())]),
        };
        let mut warnings = Vec::new();
        for (section, keys) in KNOWN {
            let t = if section.is_empty() { Some(&table) } else { table.get(section).and_then(|v| v.as_table()) };
            for k in t.into_iter().flat_map(|t| t.keys()) {
                if !keys.contains(&k.as_str()) {
                    let at = if section.is_empty() { k.clone() } else { format!("{section}.{k}") };
                    warnings.push(format!("unknown setting \"{at}\" (ignored)"));
                }
            }
        }
        // A wrongly typed value drops only that setting, not the whole file.
        let mut table = table;
        if let Some(toml::Value::Table(shadow)) = table.get_mut("shadow") {
            drop_invalid::<ShadowCfg>(shadow, "shadow.", &mut warnings);
        }
        drop_invalid::<Config>(&mut table, "", &mut warnings);
        (table.try_into().unwrap_or_default(), warnings)
    }

    pub fn save_dir(&self) -> PathBuf {
        if let Ok(d) = std::env::var("SNAPMARK_DIR") {
            return PathBuf::from(d);
        }
        match &self.save_dir {
            Some(d) if d.starts_with("~/") || d.starts_with("~\\") => home().join(&d[2..]),
            Some(d) => PathBuf::from(d),
            None => default_save_dir(),
        }
    }
}

/// Where screenshots go when neither the config nor SNAPMARK_DIR says.
pub fn default_save_dir() -> PathBuf {
    #[cfg(windows)]
    return dirs::picture_dir().unwrap_or_else(|| home().join("Pictures")).join("Screenshots");
    #[cfg(not(windows))]
    home().join("Pictures/Screenshots")
}

/// Changes the config file in place: reads it (an empty document if there is none yet),
/// lets `f` change it, and writes it back. Comments, layout and settings `f` doesn't
/// touch are kept. Fails without writing when the file isn't valid TOML.
pub fn edit(f: impl FnOnce(&mut toml_edit::DocumentMut) -> Result<(), String>) -> Result<(), String> {
    let path = path();
    let text = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("can't read {}: {e}", path.display())),
    };
    let mut doc: toml_edit::DocumentMut =
        text.parse().map_err(|e| format!("{} has an error, so it was left as it is: {e}", path.display()))?;
    f(&mut doc)?;
    write_file(&path, &doc.to_string()).map_err(|e| format!("can't save {}: {e}", path.display()))
}

/// Writes through a temporary file and a rename, so a crash never leaves half a file.
/// A symlinked config (dotfiles) stays a symlink: its target is what gets replaced.
fn write_file(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("toml.tmp");
    let written = std::fs::write(&tmp, text)
        .and_then(|()| match std::fs::metadata(&path) {
            // Keep a private config private.
            Ok(m) => std::fs::set_permissions(&tmp, m.permissions()),
            Err(_) => Ok(()),
        })
        .and_then(|()| std::fs::rename(&tmp, &path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// Opens the config file in the default text editor, creating it from the commented
/// example first if there is none.
pub fn open_in_editor() {
    let path = path();
    if !path.exists() {
        if let Err(e) = write_file(&path, TEMPLATE) {
            crate::platform::report_error("Could not create the config file", &e);
            return;
        }
    }
    #[cfg(target_os = "linux")]
    let opened = std::process::Command::new("xdg-open").arg(&path).spawn();
    #[cfg(target_os = "macos")]
    let opened = std::process::Command::new("/usr/bin/open").arg("-t").arg(&path).spawn();
    // For the Windows port (src/platform/windows), which shares this file.
    #[cfg(windows)]
    let opened = std::process::Command::new("notepad.exe").arg(&path).spawn();
    if let Err(e) = opened {
        crate::platform::report_error("Could not open the config file", &format!("{}: {e}", path.display()));
    }
}

/// Remembered between captures: the colour and size last picked for each tool.
/// Kept in $XDG_STATE_HOME/snapmark/state.toml (default ~/.local/state); on Windows in
/// %LOCALAPPDATA%\snapmark\state.toml.
#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
#[serde(default)]
pub struct State {
    pub tools: BTreeMap<String, ToolPref>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct ToolPref {
    /// Index into the palette.
    pub color: usize,
    /// 0 = S, 1 = M, 2 = L.
    pub size: usize,
}

pub fn state_path() -> PathBuf {
    #[cfg(windows)]
    let base = dirs::data_local_dir().unwrap_or_else(home);
    #[cfg(not(windows))]
    let base = std::env::var("XDG_STATE_HOME").map(PathBuf::from).unwrap_or_else(|_| home().join(".local/state"));
    base.join("snapmark").join("state.toml")
}

impl State {
    pub fn load() -> State {
        std::fs::read_to_string(state_path()).ok().and_then(|s| toml::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        let path = state_path();
        let Ok(s) = toml::to_string(self) else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(&path, s) {
            eprintln!("snapmark: could not save {}: {e}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_round_trips() {
        let mut st = State::default();
        st.tools.insert("arrow".into(), ToolPref { color: 4, size: 2 });
        st.tools.insert("text".into(), ToolPref { color: 2, size: 0 });
        let s = toml::to_string(&st).unwrap();
        assert_eq!(toml::from_str::<State>(&s).unwrap(), st);
    }

    #[test]
    fn unknown_keys_warn_but_the_rest_applies() {
        let (c, warn) =
            Config::parse("left_handed = true\nlefthanded = true\n[shadows]\n[shadow]\nradius = 3\nblur = 2");
        assert!(c.left_handed);
        assert_eq!(c.shadow.radius, 3);
        assert_eq!(warn.len(), 3, "{warn:?}");
    }

    #[test]
    fn bad_toml_falls_back_with_a_warning() {
        let (c, warn) = Config::parse("left_handed = maybe");
        assert!(!c.left_handed);
        assert_eq!(warn.len(), 1);
    }

    #[test]
    fn example_config_is_valid_and_complete() {
        let text = include_str!("../config.example.toml");
        let uncommented: String = text
            .lines()
            .map(|l| {
                let r = l.strip_prefix("# ").unwrap_or("");
                let setting =
                    r.split_once(" = ").is_some_and(|(k, _)| k.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
                if setting || r.starts_with('[') { r } else { "" }
            })
            .map(|l| format!("{}\n", l.split("  #").next().unwrap()))
            .collect();
        let (_, warn) = Config::parse(&uncommented);
        assert!(warn.is_empty(), "{warn:?}");
        for (_, keys) in KNOWN {
            for k in keys {
                assert!(text.contains(k), "config.example.toml doesn't mention {k}");
            }
        }
    }

    #[test]
    fn update_checks_default_on() {
        assert!(Config::default().check_for_updates);
        assert!(Config::parse("left_handed = true").0.check_for_updates);
        assert!(!Config::parse("check_for_updates = false").0.check_for_updates);
    }

    #[test]
    fn left_handed_defaults_off() {
        let c: Config = toml::from_str("save_dir = \"/tmp\"").unwrap();
        assert!(!c.left_handed);
        let c: Config = toml::from_str("left_handed = true").unwrap();
        assert!(c.left_handed);
    }

    #[test]
    fn a_bad_value_drops_only_that_setting() {
        let (c, w) =
            Config::parse("left_handed = \"yes\"\nsave_dir = \"/tmp/x\"\n[shadow]\nradius = -3\nopacity = 0.2\n");
        assert!(!c.left_handed);
        assert_eq!(c.save_dir.as_deref(), Some("/tmp/x"));
        assert_eq!(c.shadow.radius, ShadowCfg::default().radius);
        assert_eq!(c.shadow.opacity, 0.2);
        assert_eq!(w.len(), 2, "{w:?}");
    }
}
