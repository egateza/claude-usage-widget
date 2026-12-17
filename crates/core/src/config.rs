//! Widget settings stored in `<data_dir>/config.json`.
//!
//! Read by both the tray app and the `statusline` subcommand, so it holds only
//! what both need. A missing or unreadable file falls back to defaults.

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{fsutil, paths};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    /// `"auto"` (follow the OS) or a supported locale code such as `"en"`.
    pub locale: String,
    /// The user's own `statusLine` value from Claude Code's settings.json,
    /// saved when the widget installed itself. The widget runs it and prints
    /// its output, and puts it back on uninstall.
    pub previous_status_line: Option<serde_json::Value>,
    pub pet: PetSettings,
    /// Version whose "What's new" the user has seen (or that was installed
    /// fresh). `None` in configs written before 0.2.0.
    pub last_seen_version: Option<String>,
}

/// Pet characters, in menu order. Must match `CHARACTERS` in
/// `ui/pet/sprites/renderer.js` (checked by a test).
pub const CHARACTERS: &[&str] = &[
    "cat", "slime", "robot", "ghost", "dog", "owl", "bat", "dino",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PetSettings {
    pub visible: bool,
    /// One of [`CHARACTERS`].
    pub character: String,
    /// Pixel scale: 1 = 128 px sprite, 2 = 256 px (@2x).
    pub scale: u8,
    pub always_on_top: bool,
    /// Clicks go through the pet to the window behind it.
    pub click_through: bool,
    /// When to show the 5-hour / weekly bars under the pet.
    pub info: InfoMode,
    /// Outer position of the pet window in physical pixels.
    pub position: Option<(i32, i32)>,
    /// React to media: dance to music (headphones), watch videos (popcorn).
    pub media: bool,
}

impl Default for PetSettings {
    fn default() -> Self {
        Self {
            visible: true,
            character: CHARACTERS[0].into(),
            scale: 1,
            always_on_top: true,
            click_through: false,
            info: InfoMode::Hover,
            position: None,
            media: true,
        }
    }
}

/// When the usage bars under the pet are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InfoMode {
    /// Only while the mouse is over the pet.
    #[default]
    Hover,
    Always,
    Never,
}

impl InfoMode {
    pub const ALL: [InfoMode; 3] = [InfoMode::Hover, InfoMode::Always, InfoMode::Never];

    pub fn as_str(self) -> &'static str {
        match self {
            InfoMode::Hover => "hover",
            InfoMode::Always => "always",
            InfoMode::Never => "never",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.as_str() == s)
    }
}

impl PetSettings {
    /// Fixes values that a hand-edited config could break.
    pub fn sanitized(mut self) -> Self {
        if !CHARACTERS.contains(&self.character.as_str()) {
            self.character = CHARACTERS[0].into();
        }
        self.scale = self.scale.clamp(1, 2);
        self
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            locale: "auto".into(),
            previous_status_line: None,
            pet: PetSettings::default(),
            last_seen_version: None,
        }
    }
}

impl Config {
    pub fn load(base: &Path) -> Self {
        let mut cfg: Config = std::fs::read(paths::config_file(base))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        cfg.pet = cfg.pet.sanitized();
        cfg
    }

    pub fn save(&self, base: &Path) -> io::Result<()> {
        fsutil::atomic_write(&paths::config_file(base), &fsutil::to_pretty_json(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_broken_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Config::load(dir.path()), Config::default());
        std::fs::write(paths::config_file(dir.path()), b"{ not json").unwrap();
        assert_eq!(Config::load(dir.path()), Config::default());
    }

    #[test]
    fn sanitizes_pet_settings() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            paths::config_file(dir.path()),
            br#"{"pet": {"character": "unicorn", "scale": 9}}"#,
        )
        .unwrap();
        let pet = Config::load(dir.path()).pet;
        assert_eq!(pet.character, "cat");
        assert_eq!(pet.scale, 2);
        assert!(pet.visible, "missing fields take defaults");
        assert_eq!(pet.info, InfoMode::Hover);
    }

    #[test]
    fn characters_match_the_renderer() {
        let src = include_str!("../../../ui/pet/sprites/renderer.js");
        let start = src
            .find("const CHARACTERS = {")
            .expect("CHARACTERS in renderer");
        let block = &src[start..];
        let block = &block[..block.find("\n};").expect("end of CHARACTERS")];
        let ids: Vec<&str> = block
            .lines()
            .skip(1)
            .filter_map(|l| l.strip_prefix("  ")?.split_once(": {").map(|(id, _)| id))
            .filter(|id| id.chars().all(|c| c.is_ascii_alphanumeric()))
            .collect();
        assert_eq!(ids, CHARACTERS);
    }

    #[test]
    fn round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = Config {
            locale: "id".into(),
            previous_status_line: Some(serde_json::json!({"type": "command", "command": "x"})),
            pet: PetSettings {
                scale: 2,
                position: Some((10, -20)),
                media: false,
                ..PetSettings::default()
            },
            last_seen_version: Some("0.2.0".into()),
        };
        cfg.save(dir.path()).unwrap();
        assert_eq!(Config::load(dir.path()), cfg);
    }
}
