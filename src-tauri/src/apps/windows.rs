//! Windows app discovery: running processes with a visible window, plus
//! `.exe` files chosen through the file picker.

use super::CandidateApp;
use crate::blocker::is_protected;
use crate::blocker::windows::{processes, visible_windows};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Build a `CandidateApp` from an `.exe` path (not marked running).
pub fn app_from_path(path: &Path) -> Option<CandidateApp> {
    let file = path.file_name()?.to_string_lossy().into_owned();
    let name = path.file_stem()?.to_string_lossy().into_owned();
    if name.is_empty() {
        return None;
    }
    Some(CandidateApp {
        id: file.to_lowercase(),
        name,
        path: Some(path.to_string_lossy().into_owned()),
        running: false,
    })
}

pub fn candidate_apps() -> Vec<CandidateApp> {
    let with_window: HashSet<u32> = visible_windows().into_iter().map(|(_, pid)| pid).collect();
    let mut by_id: HashMap<String, CandidateApp> = HashMap::new();
    for p in processes()
        .into_iter()
        .filter(|p| with_window.contains(&p.pid) && !is_protected(&p.id))
    {
        by_id.entry(p.id.clone()).or_insert_with(|| CandidateApp {
            id: p.id,
            name: p.name,
            path: p.exe.map(|e| e.to_string_lossy().into_owned()),
            running: true,
        });
    }
    let mut apps: Vec<CandidateApp> = by_id.into_values().collect();
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_path_becomes_candidate() {
        let app =
            app_from_path(Path::new(r"C:\Program Files\Telegram Desktop\Telegram.exe")).unwrap();
        assert_eq!(app.id, "telegram.exe");
        assert_eq!(app.name, "Telegram");
    }
}
