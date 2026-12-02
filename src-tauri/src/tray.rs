//! Tray icon, its menu and the panel toggle.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};
use tauri_plugin_positioner::{Position, WindowExt};

use crate::commands;
use crate::runtime::AppState;
use crate::session::Mode;

const TRAY_ID: &str = "main";
// macOS renders the black glyph as a template (tinted by the menu bar). Other
// platforms have no templates, so they get a light glyph on a dark square.
#[cfg(target_os = "macos")]
const IDLE_PNG: &[u8] = include_bytes!("../icons/tray/idle.png");
#[cfg(target_os = "macos")]
const RUNNING_PNG: &[u8] = include_bytes!("../icons/tray/running.png");
#[cfg(not(target_os = "macos"))]
const IDLE_PNG: &[u8] = include_bytes!("../icons/tray/idle-dark.png");
#[cfg(not(target_os = "macos"))]
const RUNNING_PNG: &[u8] = include_bytes!("../icons/tray/running-dark.png");
/// A click on the tray blurs (hides) the panel first; ignore the show that
/// would immediately follow so the click acts as a toggle.
const REOPEN_GUARD: Duration = Duration::from_millis(250);

struct Handles {
    menu: Menu<Wry>,
    start: MenuItem<Wry>,
    presets: [MenuItem<Wry>; 2],
    stop: MenuItem<Wry>,
    /// "Update to Heron X…", added on top once an update is found.
    update: Mutex<Option<MenuItem<Wry>>>,
}

fn update_text(version: &str) -> String {
    format!("Update to Heron {version}…")
}

fn preset_text(minutes: u32) -> String {
    format!("Start {minutes} min countdown")
}

#[derive(Default)]
struct LastBlurHide(Mutex<Option<Instant>>);

fn icon(running: bool) -> Option<Image<'static>> {
    let bytes = if running { RUNNING_PNG } else { IDLE_PNG };
    Image::from_bytes(bytes).ok()
}

pub fn init(app: &AppHandle) -> tauri::Result<()> {
    let start = MenuItem::with_id(app, "start", "Start stopwatch", true, None::<&str>)?;
    let presets = app.state::<AppState>().settings.lock().unwrap().presets;
    let preset_items = [
        MenuItem::with_id(app, "preset-0", preset_text(presets[0]), true, None::<&str>)?,
        MenuItem::with_id(app, "preset-1", preset_text(presets[1]), true, None::<&str>)?,
    ];
    let [p0, p1] = &preset_items;
    let stop = MenuItem::with_id(app, "stop", "Stop", false, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Settings…", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Heron", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    #[cfg(target_os = "linux")]
    let open = MenuItem::with_id(app, "open", "Open Heron", true, None::<&str>)?;
    #[cfg(target_os = "linux")]
    let menu = Menu::with_items(app, &[&open, &start, p0, p1, &stop, &sep, &settings, &quit])?;
    #[cfg(not(target_os = "linux"))]
    let menu = Menu::with_items(app, &[&start, p0, p1, &stop, &sep, &settings, &quit])?;

    app.manage(Handles {
        menu: menu.clone(),
        start,
        presets: preset_items,
        stop,
        update: Mutex::new(None),
    });
    app.manage(LastBlurHide::default());

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("Heron")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            #[cfg(target_os = "linux")]
            "open" => show_panel(app),
            "start" => {
                let _ = commands::start(app, Mode::Stopwatch);
            }
            id @ ("preset-0" | "preset-1") => {
                let i = usize::from(id == "preset-1");
                let minutes = app.state::<AppState>().settings.lock().unwrap().presets[i];
                let _ = commands::start(app, Mode::Countdown { minutes });
            }
            "stop" => commands::stop(app),
            "update" => crate::updater::install(app),
            "settings" => {
                let _ = commands::open_settings(app.clone());
            }
            "quit" => {
                commands::stop(app);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray: &TrayIcon, event| {
            tauri_plugin_positioner::on_tray_event(tray.app_handle(), &event);
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_panel(tray.app_handle());
            }
        });
    if let Some(img) = icon(false) {
        // macOS: template (tinted by the menu bar). Elsewhere: plain, non-template icon.
        #[cfg(target_os = "macos")]
        {
            builder = builder.icon_templated(img);
        }
        #[cfg(not(target_os = "macos"))]
        {
            builder = builder.icon(img);
        }
    }
    builder.build(app)?;
    Ok(())
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
const PANEL_POSITION: Position = Position::TrayCenter;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const PANEL_POSITION: Position = Position::TopRight;

fn toggle_panel(app: &AppHandle) {
    let Some(panel) = app.get_webview_window("panel") else {
        return;
    };
    if panel.is_visible().unwrap_or(false) {
        let _ = panel.hide();
        return;
    }
    let recently_blurred = app
        .state::<LastBlurHide>()
        .0
        .lock()
        .unwrap()
        .is_some_and(|t| t.elapsed() < REOPEN_GUARD);
    if recently_blurred {
        return;
    }
    show_panel(app);
}

pub fn show_panel(app: &AppHandle) {
    let Some(panel) = app.get_webview_window("panel") else {
        return;
    };
    // Positioning is best effort (no tray position exists on Linux).
    let _ = panel.as_ref().window().move_window(PANEL_POSITION);
    let _ = panel.show();
    let _ = panel.set_focus();
    crate::panel_shape::refresh_shadow(&panel);
}

/// Called from the window-event hook when the panel loses focus.
pub fn panel_blurred(app: &AppHandle) {
    if let Some(panel) = app.get_webview_window("panel") {
        if panel.is_visible().unwrap_or(false) {
            *app.state::<LastBlurHide>().0.lock().unwrap() = Some(Instant::now());
            let _ = panel.hide();
        }
    }
}

/// Relabel the countdown items after the presets change in Settings.
pub fn set_presets(app: &AppHandle, presets: [u32; 2]) {
    if let Some(h) = app.try_state::<Handles>() {
        for (item, minutes) in h.presets.iter().zip(presets) {
            let _ = item.set_text(preset_text(minutes));
        }
    }
}

pub fn set_running(app: &AppHandle, running: bool) {
    if let Some(h) = app.try_state::<Handles>() {
        let _ = h.start.set_enabled(!running);
        for item in &h.presets {
            let _ = item.set_enabled(!running);
        }
        let _ = h.stop.set_enabled(running);
    }
    if let (Some(tray), Some(img)) = (app.tray_by_id(TRAY_ID), icon(running)) {
        // Templated keeps the macOS menu-bar tinting after the swap.
        #[cfg(target_os = "macos")]
        let _ = tray.set_icon_templated(Some(img));
        #[cfg(not(target_os = "macos"))]
        let _ = tray.set_icon(Some(img));
    }
}

/// Offer an update at the top of the tray menu (or refresh the offer).
pub fn show_update(app: &AppHandle, version: &str) {
    let Some(h) = app.try_state::<Handles>() else {
        return;
    };
    let mut slot = h.update.lock().unwrap();
    if let Some(item) = slot.as_ref() {
        let _ = item.set_text(update_text(version));
        let _ = item.set_enabled(true);
        return;
    }
    let Ok(item) = MenuItem::with_id(app, "update", update_text(version), true, None::<&str>)
    else {
        return;
    };
    let Ok(sep) = PredefinedMenuItem::separator(app) else {
        return;
    };
    if h.menu.insert(&item, 0).is_ok() {
        let _ = h.menu.insert(&sep, 1);
        *slot = Some(item);
    }
}

/// The update is downloading: keep the item but make it inert.
pub fn set_updating(app: &AppHandle) {
    if let Some(h) = app.try_state::<Handles>() {
        if let Some(item) = h.update.lock().unwrap().as_ref() {
            let _ = item.set_text("Updating Heron…");
            let _ = item.set_enabled(false);
        }
    }
}
