//! Tauri commands called by the panel and settings UI.

use chrono::Local;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_autostart::ManagerExt;

use crate::apps::{self, CandidateApp};
use crate::runtime::{self, AppState, StatusPayload};
use crate::session::Mode;
use crate::settings::{BlockedApp, Settings};

type Res<T> = Result<T, String>;

#[tauri::command]
pub fn get_status(state: State<'_, AppState>) -> Res<StatusPayload> {
    Ok(runtime::payload_now(&state, Local::now()))
}

#[tauri::command]
pub fn start_session(app: AppHandle, state: State<'_, AppState>, mode: Mode) -> Res<()> {
    runtime::start_now(&state, mode, Local::now())?;
    crate::tray::set_running(&app, true);
    let _ = app.emit("status", runtime::payload_now(&state, Local::now()));
    Ok(())
}

#[tauri::command]
pub fn stop_session(app: AppHandle, state: State<'_, AppState>) -> Res<()> {
    if let Some(session) = runtime::stop_now(&state, Local::now()) {
        let _ = app.emit("session-ended", &session);
        crate::tray::set_running(&app, false);
        let _ = app.emit("status", runtime::payload_now(&state, Local::now()));
    }
    Ok(())
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Res<Settings> {
    Ok(state.settings.lock().unwrap().clone())
}

#[tauri::command]
pub fn set_blocked(state: State<'_, AppState>, apps: Vec<BlockedApp>) -> Res<()> {
    let mut settings = state.settings.lock().unwrap();
    settings.set_blocked(apps);
    settings.save(&state.dir).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_candidate_apps() -> Res<Vec<CandidateApp>> {
    Ok(apps::candidate_apps())
}

#[tauri::command]
pub fn app_from_path(path: String) -> Res<Option<CandidateApp>> {
    Ok(apps::app_from_path(std::path::Path::new(&path)))
}

#[tauri::command]
pub fn set_launch_at_login(app: AppHandle, state: State<'_, AppState>, enabled: bool) -> Res<()> {
    let launcher = app.autolaunch();
    if enabled {
        launcher.enable()
    } else {
        launcher.disable()
    }
    .map_err(|e| e.to_string())?;
    let mut settings = state.settings.lock().unwrap();
    settings.launch_at_login = enabled;
    settings.save(&state.dir).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_settings(app: AppHandle) -> Res<()> {
    let window = app
        .get_webview_window("settings")
        .ok_or("settings window missing")?;
    window.show().map_err(|e| e.to_string())?;
    window.set_focus().map_err(|e| e.to_string())
}
