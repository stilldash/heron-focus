//! User settings: apps to block during focus, countdown presets, the global
//! shortcut, the daily goal and two prefs.

use std::io::Result;
use std::ops::RangeInclusive;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::stats::{back_up_corrupt, to_io, write_atomic};

const SETTINGS_FILE: &str = "settings.json";

/// Countdown presets shown as the two pills in the panel and in the tray menu.
pub const DEFAULT_PRESETS: [u32; 2] = [25, 50];
pub const PRESET_RANGE: RangeInclusive<u32> = 1..=180;
/// Start/Stop from anywhere. `None` turns it off.
pub const DEFAULT_SHORTCUT: &str = "CommandOrControl+Alt+F";
pub const DEFAULT_GOAL_MINUTES: u32 = 180;
/// 0 turns the goal off; 16 h is the ceiling.
pub const GOAL_RANGE: RangeInclusive<u32> = 0..=960;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockedApp {
    pub id: String,
    pub name: String,
    /// Where the app lives, for its icon in settings; older files lack it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub blocked: Vec<BlockedApp>,
    /// Host names blocked in the hosts file during focus.
    pub blocked_sites: Vec<String>,
    /// macOS: turn on Do Not Disturb during focus (via Heron's shortcut).
    pub dnd_during_focus: bool,
    pub launch_at_login: bool,
    pub onboarding_done: bool,
    pub presets: [u32; 2],
    pub shortcut: Option<String>,
    pub daily_goal_minutes: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            blocked: Vec::new(),
            blocked_sites: Vec::new(),
            dnd_during_focus: false,
            launch_at_login: false,
            onboarding_done: false,
            presets: DEFAULT_PRESETS,
            shortcut: Some(DEFAULT_SHORTCUT.to_string()),
            daily_goal_minutes: DEFAULT_GOAL_MINUTES,
        }
    }
}

/// Readable error for a preset outside `PRESET_RANGE`.
pub fn check_presets(presets: [u32; 2]) -> std::result::Result<(), String> {
    match presets.iter().find(|m| !PRESET_RANGE.contains(m)) {
        Some(m) => Err(format!(
            "Countdowns can be {} to {} minutes, not {m}.",
            PRESET_RANGE.start(),
            PRESET_RANGE.end()
        )),
        None => Ok(()),
    }
}

/// Readable error for a goal outside `GOAL_RANGE`.
pub fn check_goal(minutes: u32) -> std::result::Result<(), String> {
    if GOAL_RANGE.contains(&minutes) {
        Ok(())
    } else {
        Err(format!(
            "The daily goal can be at most {} hours.",
            GOAL_RANGE.end() / 60
        ))
    }
}

impl Settings {
    /// Never fails: missing, unreadable or corrupt (backed up) files give defaults.
    pub fn load(dir: &Path) -> Self {
        let Ok(bytes) = std::fs::read(dir.join(SETTINGS_FILE)) else {
            return Self::default();
        };
        let mut settings: Self = serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            let _ = back_up_corrupt(dir, SETTINGS_FILE);
            Self::default()
        });
        settings.sanitize();
        settings
    }

    /// Out-of-range values from a hand-edited file fall back to defaults.
    fn sanitize(&mut self) {
        self.blocked_sites.retain(|h| crate::sites::valid_host(h));
        if check_presets(self.presets).is_err() {
            self.presets = DEFAULT_PRESETS;
        }
        if check_goal(self.daily_goal_minutes).is_err() {
            self.daily_goal_minutes = DEFAULT_GOAL_MINUTES;
        }
        if self
            .shortcut
            .as_deref()
            .is_some_and(|s| s.trim().is_empty())
        {
            self.shortcut = None;
        }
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
            path: None,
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
            blocked_sites: vec!["youtube.com".into()],
            dnd_during_focus: true,
            launch_at_login: true,
            onboarding_done: true,
            presets: [15, 90],
            shortcut: Some("Control+Shift+Space".into()),
            daily_goal_minutes: 240,
        };
        s.save(d.path()).unwrap();
        assert_eq!(Settings::load(d.path()), s);
        let raw = std::fs::read_to_string(d.path().join("settings.json")).unwrap();
        for key in [
            "launchAtLogin",
            "onboardingDone",
            "presets",
            "shortcut",
            "dailyGoalMinutes",
            "blockedSites",
            "dndDuringFocus",
        ] {
            assert!(raw.contains(key), "{key} missing from {raw}");
        }
    }

    #[test]
    fn shortcut_off_and_goal_off_roundtrip() {
        let d = TempDir::new().unwrap();
        let s = Settings {
            shortcut: None,
            daily_goal_minutes: 0,
            ..Settings::default()
        };
        s.save(d.path()).unwrap();
        let raw = std::fs::read_to_string(d.path().join("settings.json")).unwrap();
        assert!(raw.contains(r#""shortcut": null"#));
        assert_eq!(Settings::load(d.path()), s);
    }

    #[test]
    fn blocked_app_path_roundtrips_and_is_omitted_when_unknown() {
        let d = TempDir::new().unwrap();
        let mut with_path = app("tg", "Telegram");
        with_path.path = Some("/Applications/Telegram.app".into());
        let s = Settings {
            blocked: vec![with_path, app("slack", "Slack")],
            ..Settings::default()
        };
        s.save(d.path()).unwrap();
        assert_eq!(Settings::load(d.path()), s);
        let raw = std::fs::read_to_string(d.path().join("settings.json")).unwrap();
        assert_eq!(raw.matches("\"path\"").count(), 1, "{raw}");
    }

    #[test]
    fn old_file_gets_new_defaults() {
        let d = TempDir::new().unwrap();
        std::fs::write(
            d.path().join("settings.json"),
            r#"{"blocked":[{"id":"slack","name":"Slack"}],"launchAtLogin":true,"onboardingDone":true}"#,
        )
        .unwrap();
        let s = Settings::load(d.path());
        assert_eq!(s.blocked, vec![app("slack", "Slack")]);
        assert_eq!(s.presets, [25, 50]);
        assert_eq!(s.shortcut.as_deref(), Some("CommandOrControl+Alt+F"));
        assert_eq!(s.daily_goal_minutes, 180);
    }

    #[test]
    fn out_of_range_values_fall_back_to_defaults() {
        let d = TempDir::new().unwrap();
        std::fs::write(
            d.path().join("settings.json"),
            r#"{"presets":[0,500],"dailyGoalMinutes":5000,"shortcut":" "}"#,
        )
        .unwrap();
        let s = Settings::load(d.path());
        assert_eq!(s.presets, DEFAULT_PRESETS);
        assert_eq!(s.daily_goal_minutes, DEFAULT_GOAL_MINUTES);
        assert_eq!(s.shortcut, None);
    }

    #[test]
    fn preset_and_goal_ranges() {
        assert!(check_presets([1, 180]).is_ok());
        assert!(check_presets([0, 25]).unwrap_err().contains("1 to 180"));
        assert!(check_presets([25, 181]).is_err());
        assert!(check_goal(0).is_ok() && check_goal(960).is_ok());
        assert!(check_goal(961).unwrap_err().contains("16 hours"));
    }

    #[test]
    fn missing_fields_use_defaults() {
        let d = TempDir::new().unwrap();
        std::fs::write(d.path().join("settings.json"), r#"{"onboardingDone":true}"#).unwrap();
        let s = Settings::load(d.path());
        assert!(s.onboarding_done && s.blocked.is_empty() && !s.launch_at_login);
        assert!(s.blocked_sites.is_empty());
        assert_eq!(s.presets, DEFAULT_PRESETS);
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
