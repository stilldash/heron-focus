//! Tauri commands called by the panel and settings UI.

use chrono::{Local, NaiveDate};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_autostart::ManagerExt;

use crate::apps::{self, CandidateApp};
use crate::runtime::{self, AppState, StatusPayload};
use crate::session::Mode;
use crate::settings::{check_goal, check_presets, BlockedApp, Settings};
use crate::stats::{Span, StatsView};
use crate::windows::{self, MainOpen, Tab};

type Res<T> = Result<T, String>;

#[tauri::command]
pub fn get_status(state: State<'_, AppState>) -> Res<StatusPayload> {
    Ok(runtime::payload_now(&state, Local::now()))
}

#[tauri::command]
pub fn get_stats(state: State<'_, AppState>, anchor: NaiveDate, span: Span) -> Res<StatsView> {
    Ok(runtime::stats_now(&state, anchor, span, Local::now()))
}

/// Shared by the command and the tray menu.
pub fn start(app: &AppHandle, mode: Mode) -> Res<()> {
    let state = app.state::<AppState>();
    runtime::start_now(&state, mode, Local::now())?;
    let sites = state.settings.lock().unwrap().blocked_sites.clone();
    crate::site_guard::begin(app, &state.dir, &sites);
    let dnd = state.settings.lock().unwrap().dnd_during_focus;
    crate::dnd::begin(app, &state.dir, dnd);
    crate::tray::set_running(app, true);
    let _ = app.emit("status", runtime::payload_now(&state, Local::now()));
    Ok(())
}

/// Shared by the command and the tray menu.
pub fn stop(app: &AppHandle) {
    let state = app.state::<AppState>();
    if let Some(session) = runtime::stop_now(&state, Local::now()) {
        let _ = app.emit("session-ended", &session);
        crate::tray::set_running(app, false);
        let _ = app.emit("status", runtime::payload_now(&state, Local::now()));
    }
}

/// Global shortcut: start a stopwatch when idle, stop when running.
pub fn toggle(app: &AppHandle) {
    let running = app.state::<AppState>().session.lock().unwrap().is_running();
    if running {
        stop(app);
    } else if let Err(e) = start(app, Mode::Stopwatch) {
        eprintln!("heron: shortcut start failed: {e}");
    }
}

/// Push a fresh status (presets, goal, week) to the panel after a settings change.
fn emit_status(app: &AppHandle) {
    let state = app.state::<AppState>();
    let _ = app.emit("status", runtime::payload_now(&state, Local::now()));
}

#[tauri::command]
pub fn start_session(app: AppHandle, mode: Mode) -> Res<()> {
    start(&app, mode)
}

#[tauri::command]
pub fn stop_session(app: AppHandle) -> Res<()> {
    stop(&app);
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

/// Normalize, dedup and save; returns the stored list for the page to show.
#[tauri::command]
pub fn set_blocked_sites(state: State<'_, AppState>, sites: Vec<String>) -> Res<Vec<String>> {
    let mut out: Vec<String> = Vec::with_capacity(sites.len());
    for s in &sites {
        let h = crate::sites::normalize_site(s)?;
        if !out.contains(&h) {
            out.push(h);
        }
    }
    let mut settings = state.settings.lock().unwrap();
    settings.blocked_sites = out.clone();
    settings.save(&state.dir).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Should Settings offer "Allow…"? The helper is supported here and is not
/// installed (or is older than this build's).
#[tauri::command]
pub fn site_helper_offer() -> bool {
    crate::site_guard::helper::offer_install()
}

/// Install the site helper (one system dialog). `false`: the user said no.
#[tauri::command]
pub async fn install_site_helper(app: AppHandle) -> Res<bool> {
    let ok = tauri::async_runtime::spawn_blocking(move || install_helper_now(&app))
        .await
        .map_err(|e| e.to_string())??;
    Ok(ok)
}

/// Shared by the command and first launch. Emits `site-helper` on success.
pub fn install_helper_now(app: &AppHandle) -> Res<bool> {
    let state = app.state::<AppState>();
    let ok = crate::site_guard::install_helper(&state.dir)?;
    if ok {
        let _ = app.emit("site-helper", true);
    }
    Ok(ok)
}

/// What turning Do Not Disturb on led to.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DndResult {
    On,
    Off,
    /// The shortcut isn't installed; the "Add Shortcut" sheet was opened.
    NeedsShortcut,
}

/// Turning it on needs Heron's shortcut; without it, offer the shortcut and
/// leave the setting off. `offer` false only checks (window regained focus).
#[tauri::command]
pub async fn set_dnd_during_focus(app: AppHandle, enabled: bool, offer: bool) -> Res<DndResult> {
    let state = app.state::<AppState>();
    if enabled && crate::dnd::installed_id().is_none() {
        if offer {
            crate::dnd::offer_install(&state.dir)?;
        }
        return Ok(DndResult::NeedsShortcut);
    }
    {
        let mut settings = state.settings.lock().unwrap();
        settings.dnd_during_focus = enabled;
        settings.save(&state.dir).map_err(|e| e.to_string())?;
    }
    // Applies to a session that is already running, too.
    if state.session.lock().unwrap().is_running() {
        if enabled {
            crate::dnd::begin(&app, &state.dir, true);
        } else {
            crate::dnd::end(&state.dir);
        }
    }
    Ok(if enabled {
        DndResult::On
    } else {
        DndResult::Off
    })
}

#[tauri::command]
pub fn set_presets(app: AppHandle, presets: [u32; 2]) -> Res<()> {
    check_presets(presets)?;
    {
        let state = app.state::<AppState>();
        let mut settings = state.settings.lock().unwrap();
        settings.presets = presets;
        settings.save(&state.dir).map_err(|e| e.to_string())?;
    }
    crate::tray::set_presets(&app, presets);
    emit_status(&app);
    Ok(())
}

#[tauri::command]
pub fn set_daily_goal(app: AppHandle, minutes: u32) -> Res<()> {
    check_goal(minutes)?;
    {
        let state = app.state::<AppState>();
        let mut settings = state.settings.lock().unwrap();
        settings.daily_goal_minutes = minutes;
        settings.save(&state.dir).map_err(|e| e.to_string())?;
    }
    emit_status(&app);
    Ok(())
}

/// Async so plugin calls that hop to the main thread never run on it.
#[tauri::command]
pub async fn set_shortcut(app: AppHandle, shortcut: Option<String>) -> Res<()> {
    crate::shortcut::change(&app, shortcut)
}

#[tauri::command]
pub async fn pause_shortcut(app: AppHandle, paused: bool) -> Res<()> {
    crate::shortcut::pause(&app, paused);
    Ok(())
}

/// Why the saved shortcut isn't active, if it isn't.
#[tauri::command]
pub fn shortcut_error(app: AppHandle) -> Res<Option<String>> {
    Ok(crate::shortcut::error(&app))
}

#[tauri::command]
pub fn list_candidate_apps() -> Res<Vec<CandidateApp>> {
    Ok(apps::candidate_apps())
}

#[tauri::command]
pub fn app_from_path(path: String) -> Res<Option<CandidateApp>> {
    Ok(apps::app_from_path(std::path::Path::new(&path)))
}

/// An app's icon as a `data:` URL, or `None` to keep the letter tile.
/// Async and on a blocking thread so a slow disk never stalls the UI.
#[tauri::command]
pub async fn app_icon(path: String) -> Res<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || apps::app_icon(std::path::Path::new(&path)))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_launch_at_login(app: AppHandle, state: State<'_, AppState>, enabled: bool) -> Res<()> {
    if enabled {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(problem) = launch_location_problem(&exe, exe.exists()) {
                return Err(problem.to_string());
            }
        }
    }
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

/// Bring a window visibly to the front: hide the tray panel so it can't cover
/// it, restore it if minimized, then focus it. Windows may refuse focus to a
/// background app, so there the window is briefly made topmost, which always
/// raises it, then put back.
fn bring_to_front(app: &AppHandle, window: &tauri::WebviewWindow) -> Res<()> {
    if let Some(panel) = app.get_webview_window("panel") {
        let _ = panel.hide();
    }
    let _ = window.unminimize();
    window.show().map_err(|e| e.to_string())?;
    #[cfg(target_os = "windows")]
    {
        let _ = window.set_always_on_top(true);
        let _ = window.set_always_on_top(false);
    }
    window.set_focus().map_err(|e| e.to_string())
}

/// Show and focus the window holding `tab`. On macOS that is the Settings or
/// the Statistics window; on Windows and Linux, the one tabbed window, told
/// which tab (and day) to show.
fn show_tab(app: &AppHandle, tab: Tab, date: Option<NaiveDate>) -> Res<()> {
    let label = windows::label_for(windows::ONE_WINDOW, tab);
    let window = app
        .get_webview_window(label)
        .ok_or_else(|| format!("{label} window missing"))?;
    let fresh = !window.is_visible().unwrap_or(false);
    bring_to_front(app, &window)?;
    if windows::ONE_WINDOW {
        return app
            .emit_to(label, "main-open", MainOpen { tab, date, fresh })
            .map_err(|e| e.to_string());
    }
    match tab {
        Tab::Settings => window.emit("settings-shown", ()),
        Tab::Stats => app.emit_to(label, "stats-open", date),
    }
    .map_err(|e| e.to_string())
}

/// Show and focus Settings, telling its page to refresh.
pub fn show_settings(app: &AppHandle) -> Res<()> {
    show_tab(app, Tab::Settings, None)
}

#[tauri::command]
pub fn open_settings(app: AppHandle) -> Res<()> {
    show_settings(&app)
}

/// Show and focus Statistics, optionally on a given day.
pub fn show_stats(app: &AppHandle, date: Option<NaiveDate>) -> Res<()> {
    show_tab(app, Tab::Stats, date)
}

#[tauri::command]
pub fn open_stats(app: AppHandle, date: Option<NaiveDate>) -> Res<()> {
    show_stats(&app, date)
}

/// ⌘W in Statistics, Ctrl+W in the tabbed window: hide it, as its close
/// button does (which, for the tabbed window, also ends onboarding).
#[tauri::command]
pub fn close_stats(app: AppHandle) -> Res<()> {
    let label = windows::label_for(windows::ONE_WINDOW, Tab::Stats);
    let window = app
        .get_webview_window(label)
        .ok_or_else(|| format!("{label} window missing"))?;
    window.hide().map_err(|e| e.to_string())?;
    if windows::hides_on_close(label) == Some(true) {
        crate::finish_onboarding(&app);
    }
    Ok(())
}

/// Why "open at login" can't point at this copy of the app, if it can't.
/// A login item records the app's current path, so a copy that was deleted,
/// or one running from a mounted disk image or macOS App Translocation,
/// would leave a login item that never starts.
pub fn launch_location_problem(exe: &std::path::Path, exists: bool) -> Option<&'static str> {
    let path = exe.to_string_lossy();
    if !exists {
        return Some("This copy of Heron Focus was moved or replaced. Quit Heron and open it again, then turn this on.");
    }
    if path.starts_with("/Volumes/") || path.contains("/AppTranslocation/") {
        return Some("Move Heron Focus to your Applications folder and open it from there, then turn this on.");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::launch_location_problem;
    use std::path::Path;

    #[test]
    fn installed_app_can_open_at_login() {
        let exe = Path::new("/Applications/Heron Focus.app/Contents/MacOS/heron-focus");
        assert_eq!(launch_location_problem(exe, true), None);
    }

    #[test]
    fn deleted_copy_is_refused() {
        let exe = Path::new("/Users/a/build/Heron Focus.app/Contents/MacOS/heron-focus");
        assert!(launch_location_problem(exe, false)
            .unwrap()
            .contains("moved or replaced"));
    }

    #[test]
    fn disk_image_and_translocated_copies_are_refused() {
        for p in [
            "/Volumes/Heron Focus/Heron Focus.app/Contents/MacOS/heron-focus",
            "/private/var/folders/x/T/AppTranslocation/ABC/d/Heron Focus.app/Contents/MacOS/heron-focus",
        ] {
            assert!(launch_location_problem(Path::new(p), true).unwrap().contains("Applications"));
        }
    }
}

/// The update the panel should offer, if any.
#[tauri::command]
pub fn get_update(app: AppHandle) -> Option<crate::updater::UpdateInfo> {
    crate::updater::info(&app)
}

/// Panel click on "Update to X": same as the tray item.
#[tauri::command]
pub fn install_update(app: AppHandle) {
    crate::updater::install(&app);
}
