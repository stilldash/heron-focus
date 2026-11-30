pub mod apps;
pub mod blocker;
pub mod format;
pub mod session;
pub mod settings;
pub mod stats;

use tauri::Manager;

#[cfg(target_os = "macos")]
fn configure_platform(app: &mut tauri::App) {
    app.set_activation_policy(tauri::ActivationPolicy::Accessory);
}

#[cfg(not(target_os = "macos"))]
fn configure_platform(_app: &mut tauri::App) {}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(panel) = app.get_webview_window("panel") {
                let _ = panel.show();
                let _ = panel.set_focus();
            }
        }))
        .setup(|app| {
            configure_platform(app);
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Heron Focus");
}
