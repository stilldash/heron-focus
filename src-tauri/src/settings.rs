//! User settings: apps to block during focus, plus two prefs.

use std::io::Result;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::stats::{back_up_corrupt, to_io, write_atomic};

const SETTINGS_FILE: &str = "settings.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockedApp {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub blocked: Vec<BlockedApp>,
    pub launch_at_login: bool,
    pub onboarding_done: bool,
}

impl Settings {
    /// Never fails: missing, unreadable or corrupt (backed up) files give defaults.
    pub fn load(dir: &Path) -> Self {
        let Ok(bytes) = std::fs::read(dir.join(SETTINGS_FILE)) else {
            return Self::default();
        };
        serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            let _ = back_up_corrupt(dir, SETTINGS_FILE);
            Self::default()
        })
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        let json = serde_json::to_vec_pretty(self).map_err(to_io)?;
        write_atomic(dir, SETTINGS_FILE, &json)
    }

    /// Replace the blocklist; duplicate ids (case-insensitive) dropped, first wins, order kept.
    pub fn set_blocked(&mut self, apps: Vec<BlockedApp>) {
        let mut out: Vec<BlockedApp> = Vec::with_capacity(apps.len());
        for a in apps {
            if !out.iter().any(|o| o.id.eq_ignore_ascii_case(&a.id)) {
                out.push(a);
            }
        }
        self.blocked = out;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn app(id: &str, name: &str) -> BlockedApp {
        BlockedApp {
            id: id.into(),
            name: name.into(),
        }
    }

    #[test]
    fn default_when_missing() {
        let d = TempDir::new().unwrap();
        assert_eq!(Settings::load(d.path()), Settings::default());
    }

    #[test]
    fn roundtrip() {
        let d = TempDir::new().unwrap();
        let s = Settings {
            blocked: vec![app("com.tinyspeck.slackmacgap", "Slack")],
            launch_at_login: true,
            onboarding_done: true,
        };
        s.save(d.path()).unwrap();
        assert_eq!(Settings::load(d.path()), s);
        let raw = std::fs::read_to_string(d.path().join("settings.json")).unwrap();
        assert!(raw.contains("launchAtLogin") && raw.contains("onboardingDone"));
    }

    #[test]
    fn missing_fields_use_defaults() {
        let d = TempDir::new().unwrap();
        std::fs::write(d.path().join("settings.json"), r#"{"onboardingDone":true}"#).unwrap();
        let s = Settings::load(d.path());
        assert!(s.onboarding_done && s.blocked.is_empty() && !s.launch_at_login);
    }

    #[test]
    fn set_blocked_dedupes() {
        let mut s = Settings::default();
        s.set_blocked(vec![
            app("Telegram.exe", "Telegram"),
            app("slack", "Slack"),
            app("telegram.exe", "Telegram dup"),
            app("SLACK", "Slack dup"),
        ]);
        assert_eq!(
            s.blocked,
            vec![app("Telegram.exe", "Telegram"), app("slack", "Slack")]
        );
    }

    #[test]
    fn corrupt_falls_back_to_default() {
        let d = TempDir::new().unwrap();
        std::fs::write(d.path().join("settings.json"), "{not json").unwrap();
        assert_eq!(Settings::load(d.path()), Settings::default());
        assert!(!d.path().join("settings.json").exists());
        let baks = std::fs::read_dir(d.path())
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with("settings.json.bak-")
            })
            .count();
        assert_eq!(baks, 1);
    }
}
