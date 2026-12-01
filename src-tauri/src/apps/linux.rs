//! Linux app discovery from `.desktop` entries.

use super::CandidateApp;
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

/// The `Icon=` value of the `[Desktop Entry]` group.
pub(crate) fn desktop_icon(text: &str) -> Option<String> {
    let mut in_entry = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let value = value.trim();
            if key.trim() == "Icon" && !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

/// MIME type of an icon file the webview can show (XPM is not one).
fn icon_mime(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "svg" => Some("image/svg+xml"),
        _ => None,
    }
}

/// Resolve an `Icon=` value to a PNG or SVG file: an absolute path as is,
/// otherwise the hicolor theme (closest sizes first), then `pixmaps`.
pub(crate) fn find_icon(icon: &str, data_dirs: &[PathBuf]) -> Option<PathBuf> {
    let direct = Path::new(icon);
    if direct.is_absolute() {
        return (direct.is_file() && icon_mime(direct).is_some()).then(|| direct.to_path_buf());
    }
    // Some entries name the file ("app.png") instead of the icon.
    let name = icon
        .strip_suffix(".png")
        .or_else(|| icon.strip_suffix(".svg"))
        .unwrap_or(icon);
    if name.is_empty() || name.contains('/') {
        return None;
    }
    const SIZES: &[&str] = &["64x64", "48x48", "128x128", "256x256", "scalable", "32x32"];
    let themed = SIZES.iter().flat_map(|size| {
        data_dirs.iter().flat_map(move |dir| {
            ["png", "svg"].map(|ext| dir.join(format!("icons/hicolor/{size}/apps/{name}.{ext}")))
        })
    });
    let pixmaps = data_dirs
        .iter()
        .flat_map(|dir| ["png", "svg"].map(|ext| dir.join(format!("pixmaps/{name}.{ext}"))));
    themed.chain(pixmaps).find(|p| p.is_file())
}

/// `$XDG_DATA_HOME` and `$XDG_DATA_DIRS` (with their defaults), plus Flatpak exports.
#[cfg(target_os = "linux")]
fn data_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    match std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        Some(d) => dirs.push(PathBuf::from(d)),
        None => {
            if let Some(home) = std::env::var_os("HOME") {
                dirs.push(PathBuf::from(home).join(".local/share"));
            }
        }
    }
    let system = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    dirs.extend(
        system
            .split(':')
            .filter(|d| !d.is_empty())
            .map(PathBuf::from),
    );
    for extra in ["/var/lib/flatpak/exports/share", "/usr/share"] {
        let extra = PathBuf::from(extra);
        if !dirs.contains(&extra) {
            dirs.push(extra);
        }
    }
    dirs
}

/// Icons over 1 MB are not worth inlining; the letter tile stays.
const MAX_ICON_BYTES: u64 = 1 << 20;

/// The icon a `.desktop` file names, as a `data:` URL.
#[cfg(target_os = "linux")]
pub fn app_icon(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    icon_url(&find_icon(&desktop_icon(&text)?, &data_dirs())?)
}

fn icon_url(file: &Path) -> Option<String> {
    let mime = icon_mime(file)?;
    if std::fs::metadata(file).ok()?.len() > MAX_ICON_BYTES {
        return None;
    }
    Some(super::data_url(mime, &std::fs::read(file).ok()?))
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

    #[test]
    fn reads_icon_key_from_entry_group_only() {
        let text = "[Desktop Action new]\nIcon=wrong\n[Desktop Entry]\nName=A\nIcon = telegram\n";
        assert_eq!(desktop_icon(text).as_deref(), Some("telegram"));
        assert_eq!(desktop_icon(&entry("Name=A\nIcon=")), None);
    }

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"x").unwrap();
    }

    #[test]
    fn finds_themed_icon_preferring_64px_and_earlier_dirs() {
        let t = tempfile::TempDir::new().unwrap();
        let home = t.path().join("home");
        let usr = t.path().join("usr");
        touch(&usr.join("icons/hicolor/256x256/apps/tg.png"));
        touch(&usr.join("icons/hicolor/64x64/apps/tg.png"));
        touch(&home.join("icons/hicolor/48x48/apps/tg.png"));
        touch(&home.join("icons/hicolor/64x64/apps/tg.svg"));
        let dirs = vec![home.clone(), usr.clone()];
        assert_eq!(
            find_icon("tg", &dirs),
            Some(home.join("icons/hicolor/64x64/apps/tg.svg"))
        );
        assert_eq!(
            find_icon("tg.png", std::slice::from_ref(&usr)),
            Some(usr.join("icons/hicolor/64x64/apps/tg.png"))
        );
    }

    #[test]
    fn falls_back_to_pixmaps_and_skips_xpm() {
        let t = tempfile::TempDir::new().unwrap();
        let usr = t.path().to_path_buf();
        touch(&usr.join("pixmaps/old.xpm"));
        assert_eq!(find_icon("old", std::slice::from_ref(&usr)), None);
        touch(&usr.join("pixmaps/old.png"));
        assert_eq!(
            find_icon("old", std::slice::from_ref(&usr)),
            Some(usr.join("pixmaps/old.png"))
        );
        assert_eq!(find_icon("../old", std::slice::from_ref(&usr)), None);
    }

    #[test]
    fn absolute_icon_path_is_used_as_is() {
        let t = tempfile::TempDir::new().unwrap();
        let svg = t.path().join("logo.svg");
        std::fs::write(&svg, b"<svg/>").unwrap();
        let icon = find_icon(svg.to_str().unwrap(), &[]).unwrap();
        assert_eq!(
            icon_url(&icon).as_deref(),
            Some("data:image/svg+xml;base64,PHN2Zy8+")
        );
        assert_eq!(find_icon("/no/such/icon.png", &[]), None);
    }
}
