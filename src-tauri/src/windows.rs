//! The Statistics and Settings windows.
//!
//! macOS keeps two windows, `settings` and `stats`, as Mac apps do. Windows and
//! Linux show both as tabs of one window, `main`, titled "Heron". The panel and
//! the toast stay in `tauri.conf.json`; these are created at startup so each
//! platform gets only its own windows.

use chrono::NaiveDate;
use serde::Serialize;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

/// Statistics and Settings share one window (Windows and Linux).
pub const ONE_WINDOW: bool = !cfg!(target_os = "macos");

pub const MAIN: &str = "main";
pub const SETTINGS: &str = "settings";
pub const STATS: &str = "stats";

#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub label: &'static str,
    pub url: &'static str,
    pub title: &'static str,
    pub width: f64,
    pub height: f64,
}

/// The windows to create: one tabbed window, or the two Mac windows.
pub fn specs(one_window: bool) -> Vec<Spec> {
    if one_window {
        vec![Spec {
            label: MAIN,
            url: "main.html",
            title: "Heron",
            // Statistics is 560×640 on macOS; the tab bar adds 44.
            width: 560.0,
            height: 684.0,
        }]
    } else {
        vec![
            Spec {
                label: SETTINGS,
                url: "settings.html",
                title: "Heron Settings",
                width: 420.0,
                height: 600.0,
            },
            Spec {
                label: STATS,
                url: "stats.html",
                title: "Heron Statistics",
                width: 560.0,
                height: 640.0,
            },
        ]
    }
}

/// Create the hidden windows for this platform.
pub fn create<M: Manager<tauri::Wry>>(manager: &M) -> tauri::Result<()> {
    for s in specs(ONE_WINDOW) {
        WebviewWindowBuilder::new(manager, s.label, WebviewUrl::App(s.url.into()))
            .title(s.title)
            .inner_size(s.width, s.height)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .visible(false)
            .build()?;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Tab {
    Stats,
    Settings,
}

/// Sent to `main` each time it is shown: which tab, and for Statistics an
/// optional day. `fresh` is true when the window was hidden, so the page
/// resets Settings as a newly opened Settings window would.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MainOpen {
    pub tab: Tab,
    pub date: Option<NaiveDate>,
    pub fresh: bool,
}

/// The window that shows a tab on this platform.
pub fn label_for(one_window: bool, tab: Tab) -> &'static str {
    match (one_window, tab) {
        (true, _) => MAIN,
        (false, Tab::Settings) => SETTINGS,
        (false, Tab::Stats) => STATS,
    }
}

/// Closing hides these windows; closing Settings, or the window that holds
/// it, also completes onboarding.
pub fn hides_on_close(label: &str) -> Option<bool> {
    match label {
        MAIN | SETTINGS => Some(true),
        STATS => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_keeps_two_windows_as_before() {
        let s = specs(false);
        let labels: Vec<_> = s.iter().map(|w| (w.label, w.url, w.title)).collect();
        assert_eq!(
            labels,
            [
                (SETTINGS, "settings.html", "Heron Settings"),
                (STATS, "stats.html", "Heron Statistics")
            ]
        );
        assert_eq!((s[0].width, s[0].height), (420.0, 600.0));
        assert_eq!((s[1].width, s[1].height), (560.0, 640.0));
    }

    #[test]
    fn one_window_fits_both() {
        let s = specs(true);
        assert_eq!(s.len(), 1);
        assert_eq!(
            (s[0].label, s[0].url, s[0].title),
            (MAIN, "main.html", "Heron")
        );
        let mac = specs(false);
        assert!(mac
            .iter()
            .all(|m| s[0].width >= m.width && s[0].height >= m.height));
    }

    #[test]
    fn routing() {
        assert_eq!(label_for(true, Tab::Settings), MAIN);
        assert_eq!(label_for(true, Tab::Stats), MAIN);
        assert_eq!(label_for(false, Tab::Settings), SETTINGS);
        assert_eq!(label_for(false, Tab::Stats), STATS);
    }

    #[test]
    fn close_finishes_onboarding_only_with_settings() {
        assert_eq!(hides_on_close(MAIN), Some(true));
        assert_eq!(hides_on_close(SETTINGS), Some(true));
        assert_eq!(hides_on_close(STATS), Some(false));
        assert_eq!(hides_on_close("panel"), None);
        assert_eq!(hides_on_close("toast"), None);
    }

    #[test]
    fn open_payload_shape() {
        let p = MainOpen {
            tab: Tab::Stats,
            date: NaiveDate::from_ymd_opt(2026, 12, 7),
            fresh: true,
        };
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"tab":"stats","date":"2026-12-07","fresh":true}"#
        );
    }
}
