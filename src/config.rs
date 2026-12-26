use std::fs;
use std::path::PathBuf;

use crate::adblock::FilterEngine;

pub const APP_ID: &str = "io.github.reno666.tubelite";
pub const YOUTUBE_HOME: &str = "https://www.youtube.com";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppConfig {
    pub engine: FilterEngine,
    pub width: i32,
    pub height: i32,
    pub maximized: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            engine: FilterEngine::UBlockOrigin,
            width: 1280,
            height: 800,
            maximized: false,
        }
    }
}

impl AppConfig {
    pub fn load() -> Self {
        let Ok(raw) = fs::read_to_string(config_file_path()) else {
            return Self::default();
        };
        Self::parse(&raw)
    }

    pub fn save(&self) {
        let path = config_file_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, self.serialize());
    }

    fn parse(raw: &str) -> Self {
        let mut cfg = Self::default();
        for line in raw.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = v.trim();
            match key {
                "engine" => cfg.engine = FilterEngine::from_key(val),
                "width" => {
                    if let Ok(w) = val.parse::<i32>() {
                        cfg.width = w.clamp(640, 3840);
                    }
                }
                "height" => {
                    if let Ok(h) = val.parse::<i32>() {
                        cfg.height = h.clamp(420, 2160);
                    }
                }
                "maximized" => cfg.maximized = val == "true",
                _ => {}
            }
        }
        cfg
    }

    fn serialize(&self) -> String {
        format!(
            "engine={}\nwidth={}\nheight={}\nmaximized={}\n",
            self.engine.key(),
            self.width,
            self.height,
            self.maximized
        )
    }
}

pub fn config_dir() -> PathBuf {
    xdg_dir("XDG_CONFIG_HOME", ".config").join("tubelite")
}

pub fn data_dir() -> PathBuf {
    xdg_dir("XDG_DATA_HOME", ".local/share").join("tubelite")
}

pub fn cache_dir() -> PathBuf {
    xdg_dir("XDG_CACHE_HOME", ".cache").join("tubelite")
}

fn config_file_path() -> PathBuf {
    config_dir().join("config.ini")
}

fn xdg_dir(env_key: &str, fallback_suffix: &str) -> PathBuf {
    if let Ok(val) = std::env::var(env_key) {
        if !val.is_empty() {
            return PathBuf::from(val);
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    PathBuf::from(home).join(fallback_suffix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_and_clamping() {
        let cfg = AppConfig {
            engine: FilterEngine::AdGuard,
            width: 1440,
            height: 900,
            maximized: true,
        };
        assert_eq!(AppConfig::parse(&cfg.serialize()), cfg);

        let clamped = AppConfig::parse("engine=off\nwidth=100\nheight=99999\nmaximized=false\n");
        assert_eq!(clamped.engine, FilterEngine::Disabled);
        assert_eq!(clamped.width, 640);
        assert_eq!(clamped.height, 2160);
        assert!(!clamped.maximized);
    }
}
