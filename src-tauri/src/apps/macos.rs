//! macOS app discovery: scans app bundles and merges running apps.

use super::CandidateApp;
use objc2_app_kit::{NSApplicationActivationPolicy, NSWorkspace};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Read a bundle's Info.plist into a `CandidateApp` (not marked running).
pub fn app_from_path(path: &Path) -> Option<CandidateApp> {
    let dict = plist::Value::from_file(path.join("Contents/Info.plist"))
        .ok()?
        .into_dictionary()?;
    let get = |k: &str| {
        dict.get(k)
            .and_then(|v| v.as_string())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let id = get("CFBundleIdentifier")?;
    let name = get("CFBundleDisplayName")
        .or_else(|| get("CFBundleName"))
        .or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()))?;
    Some(CandidateApp {
        id,
        name,
        path: Some(path.to_string_lossy().into_owned()),
        running: false,
    })
}

fn is_app(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("app"))
}

/// `.app` bundles directly in `dir` plus one level of plain subfolders.
fn scan_dir(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if is_app(&p) {
            out.push(p);
        } else if p.is_dir() {
            if let Ok(sub) = std::fs::read_dir(&p) {
                out.extend(sub.flatten().map(|e| e.path()).filter(|q| is_app(q)));
            }
        }
    }
    out
}

fn running_regular() -> Vec<(String, String)> {
    let workspace = NSWorkspace::sharedWorkspace();
    workspace
        .runningApplications()
        .iter()
        .filter(|a| a.activationPolicy() == NSApplicationActivationPolicy::Regular)
        .filter_map(|a| {
            let id = a.bundleIdentifier()?.to_string();
            let name = a
                .localizedName()
                .map(|n| n.to_string())
                .unwrap_or_else(|| id.clone());
            Some((id, name))
        })
        .collect()
}

pub fn candidate_apps() -> Vec<CandidateApp> {
    let mut dirs = vec![
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications"),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(home).join("Applications"));
    }
    let mut by_id: HashMap<String, CandidateApp> = HashMap::new();
    for app in dirs
        .iter()
        .flat_map(|d| scan_dir(d))
        .filter_map(|p| app_from_path(&p))
    {
        by_id.entry(app.id.to_lowercase()).or_insert(app);
    }
    for (id, name) in running_regular() {
        let entry = by_id
            .entry(id.to_lowercase())
            .or_insert_with(|| CandidateApp {
                id,
                name,
                path: None,
                running: false,
            });
        entry.running = true;
    }
    let mut apps: Vec<CandidateApp> = by_id.into_values().collect();
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_calculator() {
        let apps = candidate_apps();
        assert!(apps
            .iter()
            .any(|a| a.id.eq_ignore_ascii_case("com.apple.calculator")));
    }
}
