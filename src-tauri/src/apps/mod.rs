//! App discovery for the settings picker.

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateApp {
    pub id: String,
    pub name: String,
    pub path: Option<String>,
    pub running: bool,
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use self::macos::{app_from_path, candidate_apps};

#[cfg(any(target_os = "linux", test))]
mod linux;
#[cfg(target_os = "linux")]
pub use self::linux::{app_from_path, candidate_apps};

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use self::windows::{app_from_path, candidate_apps};
