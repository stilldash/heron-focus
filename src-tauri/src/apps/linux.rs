//! Linux app discovery from `.desktop` entries.

use super::CandidateApp;
#[cfg(target_os = "linux")]
use std::path::{Path, PathBuf};

/// Split an `Exec=` value into tokens, honouring double/single quotes.
fn exec_tokens(exec: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut in_token = false;
    for c in exec.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => cur.push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                in_token = true;
            }
            None if c.is_whitespace() => {
                if in_token {
                    tokens.push(std::mem::take(&mut cur));
                    in_token = false;
                }
            }
            None => {
                cur.push(c);
                in_token = true;
            }
        }
    }
    if in_token {
        tokens.push(cur);
    }
    tokens
}

fn is_env_assignment(token: &str) -> bool {
    token.split_once('=').is_some_and(|(k, _)| {
        !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// Interpreters and launchers: their basename says nothing about the app, and
/// blocking one would signal every unrelated process running it.
fn is_generic_launcher(base: &str) -> bool {
    const GENERIC: &[&str] = &[
        "sh", "bash", "dash", "zsh", "env", "python", "perl", "ruby", "node", "java", "flatpak",
        "snap", "gjs", "electron", "wine", "mono", "dotnet", "xdg-open",
    ];
    let lower = base.to_ascii_lowercase();
    // python3, python3.12, ...
    let python_version = lower
        .strip_prefix("python")
        .is_some_and(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || c == '.'));
    python_version || GENERIC.contains(&lower.as_str())
}

/// Basename of the program an `Exec=` line launches.
fn exec_id(exec: &str) -> Option<String> {
    let tokens = exec_tokens(exec);
    let program = tokens
        .iter()
        .find(|t| t.as_str() != "env" && !is_env_assignment(t))?;
    let base = program.rsplit('/').next().unwrap_or(program);
    (!base.is_empty() && !is_generic_launcher(base)).then(|| base.to_string())
}

/// Parse the `[Desktop Entry]` group of a `.desktop` file.
pub(crate) fn parse_desktop_entry(text: &str) -> Option<CandidateApp> {
    let mut in_entry = false;
    let mut name: Option<String> = None;
    let mut exec: Option<String> = None;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "Name" => name = name.or_else(|| Some(value.to_string())),
            "Exec" => exec = exec.or_else(|| Some(value.to_string())),
            "NoDisplay" | "Hidden" if value == "true" => return None,
            _ => {}
        }
    }
    let name = name.filter(|n| !n.is_empty())?;
    let id = exec_id(&exec?)?;
    Some(CandidateApp {
        id,
        name,
        path: None,
        running: false,
    })
}

/// Parse a `.desktop` file (the file picker's entry point).
#[cfg(target_os = "linux")]
pub fn app_from_path(path: &Path) -> Option<CandidateApp> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut app = parse_desktop_entry(&text)?;
    app.path = Some(path.to_string_lossy().into_owned());
    Some(app)
}

#[cfg(target_os = "linux")]
fn desktop_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "desktop"))
        .collect()
}

#[cfg(target_os = "linux")]
pub fn candidate_apps() -> Vec<CandidateApp> {
    use crate::blocker::{linux::LinuxControl, ProcessControl};
    use std::collections::HashMap;

    let mut dirs = vec![
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(home).join(".local/share/applications"));
    }
    let mut by_id: HashMap<String, CandidateApp> = HashMap::new();
    for app in dirs
        .iter()
        .flat_map(|d| desktop_files(d))
        .filter_map(|p| app_from_path(&p))
    {
        by_id.entry(app.id.to_lowercase()).or_insert(app);
    }
    // Only mark known desktop apps as running; bare daemons are not offered.
    for running in LinuxControl.running() {
        if let Some(app) = by_id.get_mut(&running.id.to_lowercase()) {
            app.running = true;
        }
    }
    let mut apps: Vec<CandidateApp> = by_id.into_values().collect();
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(body: &str) -> String {
        format!("[Desktop Entry]\nType=Application\n{body}\n")
    }

    #[test]
    fn takes_exec_basename() {
        let app = parse_desktop_entry(&entry(
            "Name=Telegram Desktop\nName[ru]=Телеграм\nExec=/usr/bin/telegram-desktop -- %u",
        ))
        .unwrap();
        assert_eq!(app.id, "telegram-desktop");
        assert_eq!(app.name, "Telegram Desktop");
        assert!(!app.running);
    }

    #[test]
    fn skips_no_display() {
        assert!(parse_desktop_entry(&entry("Name=X\nExec=x\nNoDisplay=true")).is_none());
        assert!(parse_desktop_entry(&entry("Name=X\nExec=x\nHidden=true")).is_none());
    }

    #[test]
    fn skips_env_prefix() {
        let app = parse_desktop_entry(&entry("Name=Code\nExec=env FOO=1 code %F")).unwrap();
        assert_eq!(app.id, "code");
    }

    #[test]
    fn generic_launchers_are_excluded() {
        for exec in [
            "sh -c 'foo'",
            "/bin/bash /opt/x/run.sh",
            "env FOO=1 python3 /usr/bin/foo",
            "/usr/bin/python3.12 app.py",
            "python foo.py",
            "perl x.pl",
            "ruby x.rb",
            "node app.js",
            "java -jar x.jar",
            "flatpak run org.x.App",
            "snap run x",
            "gjs app.js",
            "electron .",
            "wine app.exe",
            "mono app.exe",
            "dotnet app.dll",
            "xdg-open %u",
            "/usr/bin/zsh -c x",
            "dash x",
        ] {
            assert!(
                parse_desktop_entry(&entry(&format!("Name=X\nExec={exec}"))).is_none(),
                "{exec}"
            );
        }
        let app = parse_desktop_entry(&entry("Name=P\nExec=pythonista %U")).unwrap();
        assert_eq!(app.id, "pythonista");
    }

    #[test]
    fn missing_exec_or_name_is_none() {
        assert!(parse_desktop_entry(&entry("Name=X")).is_none());
        assert!(parse_desktop_entry(&entry("Exec=x")).is_none());
    }

    #[test]
    fn only_desktop_entry_group_counts() {
        let text = "[Desktop Action new]\nName=New\nExec=other\n\n[Desktop Entry]\nName=App\nExec=\"/opt/My App/run\" %U\n";
        let app = parse_desktop_entry(text).unwrap();
        assert_eq!(app.id, "run");
        assert_eq!(app.name, "App");
    }
}
