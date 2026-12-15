//! Settings from ~/.config/snapmark/config.toml (every key optional; documented in
//! config.example.toml at the root of the repository), and the state remembered
//! between captures.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(default)]
pub struct Config {
    pub save_dir: Option<String>,
    /// Mouse in the left hand: mirror the single-key shortcuts onto the right half.
    pub left_handed: bool,
    /// macOS: global shortcut for a capture, e.g. "cmd+shift+2" (Linux binds it in the
    /// desktop's keyboard settings instead).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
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

/// Written by the macOS menu's "Open config file" when there is none yet.
#[cfg(target_os = "macos")]
pub const TEMPLATE: &str = include_str!("../config.example.toml");

/// Every key the config file may hold, per table ("" = top level).
const KNOWN: [(&str, &[&str]); 2] = [
    ("", &["save_dir", "left_handed", "hotkey", "keys", "shadow", "check_for_updates"]),
    ("shadow", &["enabled", "radius", "offset_y", "opacity"]),
];

#[derive(Deserialize)]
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
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
}

pub fn path() -> PathBuf {
    std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home().join(".config"))
        .join("snapmark/config.toml")
}

impl Config {
    /// Reads the config file. A missing file gives the defaults. Returns a warning for
    /// a file that can't be read (the defaults are used then) and for each unknown key.
    pub fn load() -> (Config, Vec<String>) {
        match std::fs::read_to_string(path()) {
            Ok(s) => Config::parse(&s),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Config::default(), Vec::new()),
            Err(e) => (Config::default(), vec![format!("can't read {}: {e}", path().display())]),
        }
    }

    fn parse(s: &str) -> (Config, Vec<String>) {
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
            Some(d) if d.starts_with("~/") => home().join(&d[2..]),
            Some(d) => PathBuf::from(d),
            None => home().join("Pictures/Screenshots"),
        }
    }
}

/// Remembered between captures: the colour and size last picked for each tool.
/// Kept in $XDG_STATE_HOME/snapmark/state.toml (default ~/.local/state).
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
    std::env::var("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home().join(".local/state"))
        .join("snapmark/state.toml")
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
