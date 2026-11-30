//! App discovery for the settings picker.

#[derive(Debug, Clone, PartialEq)]
pub struct CandidateApp {
    pub id: String,
    pub name: String,
    pub path: Option<String>,
    pub running: bool,
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{app_from_path, candidate_apps};
