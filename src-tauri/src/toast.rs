//! Toast window: a small borderless note near the tray. Deliberately not a
//! system notification (Focus/DND would hide it). Shown without focus; the
//! page hides itself after ~2 s.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_positioner::{Position, WindowExt};

#[cfg(any(target_os = "macos", target_os = "windows"))]
const TOAST_POSITION: Position = Position::TrayBottomCenter;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const TOAST_POSITION: Position = Position::TopRight;

#[derive(Clone, Serialize)]
struct ToastPayload {
    text: String,
    sound: bool,
}

/// Best effort and never panics. Must be called with no AppState lock held.
pub fn show(app: &AppHandle, text: String, sound: bool) {
    let Some(window) = app.get_webview_window("toast") else {
        eprintln!("heron: toast window missing: {text}");
        return;
    };
    // The panel and toast share the tray anchor. Panel already shows the focus
    // state, so skip plain toasts; a sound toast (session complete) replaces it.
    if let Some(panel) = app.get_webview_window("panel") {
        if panel.is_visible().unwrap_or(false) {
            if !sound {
                return;
            }
            let _ = panel.hide();
        }
    }
    let win = window.as_ref().window();
    // The positioner has no tray position until the tray was clicked once.
    if win.move_window(TOAST_POSITION).is_err() {
        let _ = win.move_window(Position::TopRight);
    }
    // No set_focus: the toast must never steal focus.
    let _ = window.show();
    let _ = window.emit("toast", ToastPayload { text, sound });
}
