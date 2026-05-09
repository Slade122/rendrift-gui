use serde::{Deserialize, Serialize};
use std::path::PathBuf;

fn default_true() -> bool {
    true
}

fn default_postfix() -> String {
    "_optimized".to_string()
}

fn default_recent_max() -> usize {
    10
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    System,
}

/// A named API key profile (for multi-key support)
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct KeyProfile {
    pub name: String,
    pub api_key: String,
    pub base_url: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Settings {
    pub api_key: String,
    pub base_url: String,
    /// Automatically save completed jobs to the source file's directory
    #[serde(default = "default_true")]
    pub auto_save: bool,
    /// Postfix appended to the stem before the extension (empty = overwrite)
    #[serde(default = "default_postfix")]
    pub save_postfix: String,
    /// Override where files are saved (None = same dir as source)
    #[serde(default)]
    pub default_output_dir: Option<PathBuf>,
    /// Show OS notification when a job auto-saves
    #[serde(default = "default_true")]
    pub notify_on_complete: bool,
    /// Recent files (up to 10), newest first
    #[serde(default)]
    pub recent_files: Vec<PathBuf>,
    /// Named API key profiles
    #[serde(default)]
    pub profiles: Vec<KeyProfile>,
    #[serde(default)]
    pub theme_mode: ThemeMode,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            base_url: "https://rendrift.io".to_string(),
            auto_save: true,
            save_postfix: "_optimized".to_string(),
            default_output_dir: None,
            notify_on_complete: true,
            recent_files: Vec::new(),
            profiles: Vec::new(),
            theme_mode: ThemeMode::Dark,
        }
    }
}

impl Settings {
    fn config_path() -> Option<PathBuf> {
        dirs::config_dir().map(|p| p.join("rendrift-gui").join("settings.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }

    /// Returns the API base without trailing slash (e.g. "https://rendrift.io")
    pub fn api_base(&self) -> String {
        let s = self.base_url.trim_end_matches('/');
        let s = s.strip_suffix("/v1").unwrap_or(s);
        s.to_string()
    }

    /// Push a file into recent_files (deduplicates, max = default_recent_max())
    pub fn push_recent(&mut self, path: PathBuf) {
        self.recent_files.retain(|p| p != &path);
        self.recent_files.insert(0, path);
        self.recent_files.truncate(default_recent_max());
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // ── Settings::default ────────────────────────────────────────────────────

    #[test]
    fn default_values() {
        let s = Settings::default();
        assert!(s.api_key.is_empty());
        assert_eq!(s.base_url, "https://rendrift.io");
        assert!(s.auto_save);
        assert_eq!(s.save_postfix, "_optimized");
        assert!(s.notify_on_complete);
        assert!(s.recent_files.is_empty());
        assert!(s.profiles.is_empty());
        assert_eq!(s.theme_mode, ThemeMode::Dark);
    }

    #[test]
    fn theme_mode_default_is_dark() {
        let s = Settings::default();
        assert_eq!(s.theme_mode, ThemeMode::Dark);
    }

    #[test]
    fn theme_mode_serializes() {
        let s = Settings {
            theme_mode: ThemeMode::Light,
            ..Default::default()
        };
        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains("Light"));
        let loaded: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded.theme_mode, ThemeMode::Light);
    }

    // ── Settings::api_base ───────────────────────────────────────────────────

    #[test]
    fn api_base_clean_url() {
        let s = Settings {
            base_url: "https://rendrift.io".into(),
            ..Default::default()
        };
        assert_eq!(s.api_base(), "https://rendrift.io");
    }

    #[test]
    fn api_base_strips_trailing_slash() {
        let s = Settings {
            base_url: "https://rendrift.io/".into(),
            ..Default::default()
        };
        assert_eq!(s.api_base(), "https://rendrift.io");
    }

    #[test]
    fn api_base_strips_v1_suffix() {
        let s = Settings {
            base_url: "https://rendrift.io/v1".into(),
            ..Default::default()
        };
        assert_eq!(s.api_base(), "https://rendrift.io");
    }

    #[test]
    fn api_base_strips_v1_with_trailing_slash() {
        let s = Settings {
            base_url: "https://rendrift.io/v1/".into(),
            ..Default::default()
        };
        assert_eq!(s.api_base(), "https://rendrift.io");
    }

    // ── Settings::push_recent ────────────────────────────────────────────────

    #[test]
    fn push_recent_adds_to_front() {
        let mut s = Settings::default();
        s.push_recent(PathBuf::from("/a/b.jpg"));
        s.push_recent(PathBuf::from("/c/d.jpg"));
        assert_eq!(s.recent_files[0], PathBuf::from("/c/d.jpg"));
        assert_eq!(s.recent_files[1], PathBuf::from("/a/b.jpg"));
    }

    #[test]
    fn push_recent_deduplicates_and_moves_to_front() {
        let mut s = Settings::default();
        s.push_recent(PathBuf::from("/a/b.jpg"));
        s.push_recent(PathBuf::from("/c/d.jpg"));
        s.push_recent(PathBuf::from("/a/b.jpg"));
        assert_eq!(s.recent_files.len(), 2);
        assert_eq!(s.recent_files[0], PathBuf::from("/a/b.jpg"));
    }

    #[test]
    fn push_recent_truncates_to_ten() {
        let mut s = Settings::default();
        for i in 0..15 {
            s.push_recent(PathBuf::from(format!("/file{i}.jpg")));
        }
        assert_eq!(s.recent_files.len(), 10);
    }

    #[test]
    fn push_recent_newest_is_first() {
        let mut s = Settings::default();
        for i in 0..5 {
            s.push_recent(PathBuf::from(format!("/file{i}.jpg")));
        }
        assert_eq!(s.recent_files[0], PathBuf::from("/file4.jpg"));
    }

    // ── Settings JSON round-trip ─────────────────────────────────────────────

    #[test]
    fn json_round_trip() {
        let mut s = Settings::default();
        s.api_key = "testkey123".into();
        s.auto_save = false;
        s.save_postfix = "_done".into();
        s.theme_mode = ThemeMode::Light;
        s.push_recent(PathBuf::from("/some/file.jpg"));
        s.profiles.push(KeyProfile {
            name: "prod".into(),
            api_key: "prodkey".into(),
            base_url: "https://rendrift.io".into(),
        });

        let json = serde_json::to_string_pretty(&s).unwrap();
        let loaded: Settings = serde_json::from_str(&json).unwrap();

        assert_eq!(loaded.api_key, "testkey123");
        assert!(!loaded.auto_save);
        assert_eq!(loaded.save_postfix, "_done");
        assert_eq!(loaded.theme_mode, ThemeMode::Light);
        assert_eq!(loaded.recent_files.len(), 1);
        assert_eq!(loaded.profiles.len(), 1);
        assert_eq!(loaded.profiles[0].name, "prod");
    }

    #[test]
    fn json_missing_optional_fields_use_defaults() {
        let json = r#"{"api_key": "k", "base_url": "https://rendrift.io"}"#;
        let s: Settings = serde_json::from_str(json).unwrap();
        assert!(s.auto_save);
        assert_eq!(s.save_postfix, "_optimized");
        assert!(s.notify_on_complete);
        assert!(s.recent_files.is_empty());
        assert_eq!(s.theme_mode, ThemeMode::Dark);
    }
}
