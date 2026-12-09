pub mod accent;
pub mod apps;
pub mod blocker;
pub mod commands;
pub mod dnd;
pub mod format;
pub mod panel_shape;
pub mod runtime;
pub mod session;
pub mod settings;
pub mod shortcut;
pub mod site_guard;
pub mod sites;
pub mod stats;
pub mod toast;
pub mod tray;
pub mod updater;
pub mod windows;

use tauri::Manager;

#[cfg(target_os = "macos")]
fn configure_platform(app: &mut tauri::App) {
    app.set_activation_policy(tauri::ActivationPolicy::Accessory);
    if let Some(panel) = app.get_webview_window("panel") {
        panel_shape::round(&panel);
    }
}

#[cfg(not(target_os = "macos"))]
fn configure_platform(_app: &mut tauri::App) {}

/// First close of Settings (the settings window, or the tabbed window on
/// Windows and Linux) completes onboarding and opens the tray panel, so a new
/// user sees where focus starts (Settings has no Start button).
pub(crate) fn finish_onboarding(app: &tauri::AppHandle) {
    let state = app.state::<runtime::AppState>();
    let mut settings = state.settings.lock().unwrap();
    if settings.onboarding_done {
        return;
    }
    settings.onboarding_done = true;
    if let Err(e) = settings.save(&state.dir) {
        eprintln!("heron: failed to save settings: {e}");
    }
    drop(settings);
    tray::show_panel(app);
}

/// First launch on macOS and Linux: install the site helper with one system
/// dialog, so focus sessions never ask. Declining is final until the user
/// clicks "Allow…" in Settings. (Windows does this from its installer.)
fn install_site_helper_once(app: &tauri::AppHandle) {
    let any = site_guard::helper::installed_version(&site_guard::helper::version_file());
    if cfg!(target_os = "windows") || any.is_some() || !site_guard::helper::supported() {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = commands::install_helper_now(&app) {
            eprintln!("heron: site helper install failed: {e}");
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // The Windows installer runs `heron-focus --install-helper`.
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = site_guard::cli(&args) {
        std::process::exit(code);
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(panel) = app.get_webview_window("panel") {
                let _ = panel.show();
                let _ = panel.set_focus();
            }
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_positioner::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(shortcut::plugin())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .on_window_event(|window, event| {
            if window.label() == "panel" {
                if let tauri::WindowEvent::Focused(false) = event {
                    tray::panel_blurred(window.app_handle());
                }
            }
            // Statistics and Settings hide on close and are reused.
            if let Some(finishes) = windows::hides_on_close(window.label()) {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                    if finishes {
                        finish_onboarding(window.app_handle());
                    }
                }
            }
        })
        .setup(|app| {
            configure_platform(app);
            windows::create(app)?;
            let dir = app.path().app_data_dir()?;
            app.manage(runtime::init_state(dir.clone())?);
            site_guard::cleanup_leftovers(&dir);
            // No session runs at launch: a flag here was left by a crash.
            dnd::end(&dir);
            tray::init(app.handle())?;
            shortcut::init(app.handle());
            runtime::spawn_loop(app.handle().clone());
            updater::spawn(app.handle().clone());
            let first_run = !app
                .state::<runtime::AppState>()
                .settings
                .lock()
                .unwrap()
                .onboarding_done;
            if first_run {
                if let Err(e) = commands::show_settings(app.handle()) {
                    eprintln!("heron: failed to show settings: {e}");
                }
                install_site_helper_once(app.handle());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            accent::system_accent,
            commands::get_status,
            commands::start_session,
            commands::stop_session,
            commands::get_settings,
            commands::set_blocked,
            commands::set_blocked_sites,
            commands::site_helper_offer,
            commands::install_site_helper,
            commands::set_dnd_during_focus,
            commands::set_presets,
            commands::set_daily_goal,
            commands::set_shortcut,
            commands::pause_shortcut,
            commands::shortcut_error,
            commands::list_candidate_apps,
            commands::app_from_path,
            commands::app_icon,
            commands::set_launch_at_login,
            commands::open_settings,
            commands::get_stats,
            commands::open_stats,
            commands::close_stats,
            commands::get_update,
            commands::install_update,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Heron Focus");
}
