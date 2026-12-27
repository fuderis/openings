//! Application configuration module.

use atoman::Config;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Eq, PartialEq)]
pub enum Lang {
    English,
    Russian,
}

impl Lang {
    pub fn is_english(&self) -> bool {
        matches!(self, Self::English)
    }
}

/// Application config.
#[derive(Debug, Clone, Serialize, Deserialize, Config)]
pub struct Config {
    pub lang: Lang,
    pub sfx_volume: f32,
    pub music_volume: f32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            lang: Lang::English,
            sfx_volume: 50.0,
            music_volume: 30.0,
        }
    }
}
