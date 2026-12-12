//! ~/.config/snapmark/config.toml (all keys optional).
//!
//! ```toml
//! save_dir = "~/Pictures/Screenshots"
//! [shadow]
//! radius = 22
//! offset_y = 9
//! opacity = 0.55
//! ```

use std::path::PathBuf;

use serde::Deserialize;

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Config {
    pub save_dir: Option<String>,
    pub shadow: ShadowCfg,
}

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
