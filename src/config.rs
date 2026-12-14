//! ~/.config/snapmark/config.toml (all keys optional).
//!
//! ```toml
//! save_dir = "~/Pictures/Screenshots"
//! left_handed = false   # true moves the single-key shortcuts to the right half
//! hotkey = "cmd+shift+2" # macOS only: the global shortcut that starts a capture
//! [keys]                # optional: rebind any single-key shortcut
//! copy_save = "Space"
//! [shadow]
//! radius = 22
//! offset_y = 9
//! opacity = 0.55
//! ```

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Deserialize, Default)]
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
}

/// Written by the macOS menu's "Open config file" when there is none yet.
#[cfg(target_os = "macos")]
pub const TEMPLATE: &str = r#"# Snapmark settings. Quit and reopen Snapmark after editing.

# save_dir = "~/Pictures/Screenshots"

# Mouse in your left hand? Moves the single-key shortcuts to the right half.
# left_handed = false

# Global shortcut that starts a capture.
# hotkey = "cmd+shift+2"

# [shadow]
# enabled = true
# radius = 22
# offset_y = 9
# opacity = 0.55
"#;

#[derive(Deserialize)]
#[serde(default)]
pub struct ShadowCfg {
    pub enabled: bool,
    pub radius: u32,
    pub offset_y: i32,
    pub opacity: f32,
}

impl Default for ShadowCfg {
    fn default() -> Self {
        ShadowCfg { enabled: true, radius: 22, offset_y: 9, opacity: 0.55 }
    }
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
}

pub fn path() -> PathBuf {
    std::env::var("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|_| home().join(".config"))
        .join("snapmark/config.toml")
}

impl Config {
    pub fn load() -> Config {
        match std::fs::read_to_string(path()) {
            Ok(s) => toml::from_str(&s).unwrap_or_else(|e| {
                eprintln!("snapmark: ignoring bad config {}: {e}", path().display());
                Config::default()
            }),
            Err(_) => Config::default(),
        }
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
    std::env::var("XDG_STATE_HOME").map(PathBuf::from).unwrap_or_else(|_| home().join(".local/state"))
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
    fn left_handed_defaults_off() {
        let c: Config = toml::from_str("save_dir = \"/tmp\"").unwrap();
        assert!(!c.left_handed);
        let c: Config = toml::from_str("left_handed = true").unwrap();
        assert!(c.left_handed);
    }
}
