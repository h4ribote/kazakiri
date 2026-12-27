//! Preferences of the player from `settings.toml` next to the packs. Missing values keep their defaults.

use anyhow::{Result, ensure};
use bevy::prelude::Resource;
use serde::Deserialize;
use std::path::Path;

#[derive(Resource, Clone, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Language code of the interface and of texts from packs.
    pub language: String,
    /// Mouse movement from the middle to the end of the stick travel. Larger values make the stick less sensitive.
    pub stick_travel: f32,
    /// Angle of the free look in radians per unit of mouse movement.
    pub look_speed: f32,
    /// The same for ships and vehicles, where guns follow the view. The sight divides it by its magnification.
    pub aim_speed: f32,
    /// How helicopters are flown.
    pub helicopter: Piloting,
    pub antialiasing: Antialiasing,
    pub detail: Detail,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { language: "ja".into(), stick_travel: 330.0, look_speed: 0.003, aim_speed: 0.0016, helicopter: Piloting::Keys, antialiasing: Antialiasing::Auto, detail: Detail::Medium }
    }
}

/// What the mouse does in a helicopter.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Piloting {
    /// It looks around and aims, while the keys fly.
    Keys,
    /// It is the stick, and aims only while the right button is held.
    Stick,
}

/// How finely and how densely things and plants are drawn.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Detail {
    Low,
    Medium,
    High,
}

impl Detail {
    /// Factor for the distances up to which things and plants are shown finely, and at all.
    pub fn distance(self) -> f64 {
        match self {
            Detail::Low => 0.65,
            Detail::Medium => 1.0,
            Detail::High => 1.6,
        }
    }

    /// Factor for the numbers of distant plants and of tufts of grass.
    pub fn share(self) -> f64 {
        match self {
            Detail::Low => 0.5,
            Detail::Medium => 1.0,
            Detail::High => 1.7,
        }
    }
}

/// Samples per pixel that smooth the edges of the picture.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub enum Antialiasing {
    /// Four, or two on the integrated graphics processor.
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "off")]
    Off,
    #[serde(rename = "2x")]
    Two,
    #[serde(rename = "4x")]
    Four,
}

impl Antialiasing {
    pub fn samples(self, integrated: bool) -> u32 {
        match self {
            Antialiasing::Auto if integrated => 2,
            Antialiasing::Off => 1,
            Antialiasing::Two => 2,
            Antialiasing::Auto | Antialiasing::Four => 4,
        }
    }
}

impl Settings {
    /// The settings in a file, or the defaults with the reason why the file cannot be used. A missing file is no mistake.
    pub fn load(path: &Path) -> (Settings, Option<String>) {
        let read = match std::fs::read_to_string(path) {
            Ok(text) => Settings::read(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
            Err(e) => Err(e.into()),
        };
        match read {
            Ok(settings) => (settings, None),
            Err(e) => (Settings::default(), Some(format!("{}: {:#}", path.display(), e))),
        }
    }

    fn read(text: &str) -> Result<Settings> {
        // Editors on Windows may put a byte order mark at the beginning.
        let settings: Settings = toml::from_str(text.trim_start_matches('\u{feff}'))?;
        ensure!(settings.stick_travel > 0.0, "stick_travel must be larger than 0");
        Ok(settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_file_contains_the_defaults() {
        let text = include_str!("../../../docs/settings.toml");
        assert_eq!(Settings::read(text).unwrap(), Settings::default());
        for name in ["language", "stick_travel", "look_speed", "aim_speed", "helicopter", "antialiasing", "detail"] {
            assert!(text.lines().any(|l| l.starts_with(name)), "{name}");
        }
    }

    #[test]
    fn integrated_graphics_smooths_less_unless_told() {
        let samples = |text: &str| [false, true].map(|integrated| Settings::read(text).unwrap().antialiasing.samples(integrated));
        assert_eq!([samples(""), samples("antialiasing = '4x'"), samples("antialiasing = '2x'"), samples("antialiasing = 'off'")], [[4, 2], [4, 4], [2, 2], [1, 1]]);
        assert!(Settings::read("antialiasing = '3x'").is_err());
    }

    #[test]
    fn mistakes_are_reported() {
        assert!(Settings::read("stick_travl = 3.0").unwrap_err().to_string().contains("stick_travl"));
        assert!(Settings::read("stick_travel = 0.0").is_err());
        assert_eq!(Settings::read("detail = 'low'").unwrap().detail, Detail::Low);
        assert_eq!(Settings::read("helicopter = 'stick'").unwrap().helicopter, Piloting::Stick);
        assert!(Settings::read("helicopter = 'mouse'").unwrap_err().to_string().contains("keys"));
        let mistake = Settings::read("detail = 'best'").unwrap_err().to_string();
        assert!(["low", "medium", "high"].iter().all(|name| mistake.contains(name)), "{mistake}");
        assert_eq!(Settings::read("\u{feff}language = 'en'").unwrap().language, "en");
    }

    #[test]
    fn a_broken_file_leaves_the_defaults() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("settings.toml");
        assert_eq!(Settings::load(&path), (Settings::default(), None));
        std::fs::write(&path, "language = 'en'\nlook_speed = 'fast'").unwrap();
        let (settings, mistake) = Settings::load(&path);
        assert_eq!(settings, Settings::default());
        assert!(mistake.unwrap().contains("settings.toml"));
    }
}
