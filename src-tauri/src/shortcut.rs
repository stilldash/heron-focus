//! Global Start/Stop shortcut, registered from Rust through
//! `tauri-plugin-global-shortcut`. A combo the OS or another app already owns
//! is never fatal: the error is kept for the settings window to show.

use std::sync::Mutex;

use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Manager, Wry};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use crate::runtime::AppState;

const TAKEN: &str =
    "That shortcut is already used by the system or another app. Try a different one.";

/// Why the saved shortcut isn't active right now, if it isn't.
#[derive(Default)]
pub struct ShortcutStatus(Mutex<Option<String>>);

/// The plugin, with one handler for every shortcut Heron registers (there is one).
pub fn plugin() -> TauriPlugin<Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, _shortcut, event| {
            if event.state == ShortcutState::Pressed {
                crate::commands::toggle(app);
            }
        })
        .build()
}

/// Parse a stored combo like "CommandOrControl+Alt+F". It needs Ctrl, Alt or
/// Cmd/Super (Shift alone would swallow ordinary typing) plus one key.
pub fn parse(combo: &str) -> Result<Shortcut, String> {
    let shortcut: Shortcut = combo
        .parse()
        .map_err(|_| format!("Heron can't use \"{combo}\" as a shortcut."))?;
    if !shortcut
        .mods
        .intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER)
    {
        return Err("Hold Ctrl, Alt or Cmd together with the key.".to_string());
    }
    Ok(shortcut)
}

fn set_error(app: &AppHandle, error: Option<String>) {
    if let Some(status) = app.try_state::<ShortcutStatus>() {
        *status.0.lock().unwrap() = error;
    }
}

pub fn error(app: &AppHandle) -> Option<String> {
    app.try_state::<ShortcutStatus>()
        .and_then(|s| s.0.lock().unwrap().clone())
}

/// Register the saved shortcut at startup. Failure is logged and kept, never fatal.
pub fn init(app: &AppHandle) {
    app.manage(ShortcutStatus::default());
    let saved = app
        .state::<AppState>()
        .settings
        .lock()
        .unwrap()
        .shortcut
        .clone();
    if let Some(combo) = saved {
        if let Err(e) = activate(app, &combo) {
            eprintln!("heron: shortcut {combo} not registered: {e}");
            set_error(app, Some(e));
        }
    }
}

fn activate(app: &AppHandle, combo: &str) -> Result<(), String> {
    let shortcut = parse(combo)?;
    let gs = app.global_shortcut();
    if gs.is_registered(shortcut) {
        return Ok(());
    }
    gs.register(shortcut).map_err(|_| TAKEN.to_string())
}

fn deactivate(app: &AppHandle, combo: Option<&str>) {
    if let Some(shortcut) = combo.and_then(|c| parse(c).ok()) {
        let gs = app.global_shortcut();
        if gs.is_registered(shortcut) {
            let _ = gs.unregister(shortcut);
        }
    }
}

/// Switch to `next` (or off). The new combo is registered before the old one
/// is released, so on failure the old shortcut keeps working and is kept.
pub fn change(app: &AppHandle, next: Option<String>) -> Result<(), String> {
    let next = next.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let state = app.state::<AppState>();
    let old = state.settings.lock().unwrap().shortcut.clone();
    if let Some(combo) = &next {
        let new_id = parse(combo)?.id();
        activate(app, combo)?;
        let old_id = old.as_deref().and_then(|c| parse(c).ok()).map(|s| s.id());
        if old_id != Some(new_id) {
            deactivate(app, old.as_deref());
        }
    } else {
        deactivate(app, old.as_deref());
    }
    set_error(app, None);
    let mut settings = state.settings.lock().unwrap();
    settings.shortcut = next;
    settings.save(&state.dir).map_err(|e| e.to_string())
}

/// While the settings window records a new combo, the current one is
/// released so the key press reaches the page instead of toggling a session.
pub fn pause(app: &AppHandle, paused: bool) {
    let saved = app
        .state::<AppState>()
        .settings
        .lock()
        .unwrap()
        .shortcut
        .clone();
    if paused {
        deactivate(app, saved.as_deref());
    } else if let Some(combo) = saved {
        set_error(app, activate(app, &combo).err());
    }
}

#[cfg(test)]
mod tests {
    use super::parse;
    use tauri_plugin_global_shortcut::{Code, Modifiers};

    #[test]
    fn default_combo_parses() {
        let s = parse(crate::settings::DEFAULT_SHORTCUT).unwrap();
        assert_eq!(s.key, Code::KeyF);
        assert!(s.mods.contains(Modifiers::ALT));
    }

    #[test]
    fn recorded_codes_parse() {
        for combo in [
            "Control+Shift+Space",
            "Alt+Digit5",
            "CommandOrControl+F9",
            "Super+ArrowUp",
        ] {
            assert!(parse(combo).is_ok(), "{combo}");
        }
    }

    #[test]
    fn needs_a_real_modifier() {
        assert!(parse("F").is_err());
        assert!(parse("Shift+F").unwrap_err().contains("Ctrl, Alt or Cmd"));
        assert!(parse("Alt+").is_err());
        assert!(parse("Alt+NotAKey").unwrap_err().contains("can't use"));
    }
}
