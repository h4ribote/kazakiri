//! Preferences of the player from `settings.toml` next to the packs. Missing values keep their defaults.

use anyhow::{Context, Result};
use bevy::prelude::Resource;
use serde::Deserialize;
use std::path::Path;

#[derive(Resource, Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Language code of texts from packs.
    pub language: String,
    /// Mouse movement from the middle to the end of the stick travel. Larger values make the stick less sensitive.
    pub stick_travel: f32,
    /// Angle of the free look in radians per unit of mouse movement.
    pub look_speed: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { language: "ja".into(), stick_travel: 330.0, look_speed: 0.003 }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Result<Settings> {
        match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).with_context(|| path.display().to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
            Err(e) => Err(e).with_context(|| path.display().to_string()),
        }
    }
}
