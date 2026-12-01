//! Self-update from GitHub Releases. Checks quietly in the background; when a
//! newer signed build exists, the tray menu offers "Update to Heron X…".
//! Nothing installs without that click.

use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

/// First check shortly after launch (login items start before the network),
/// then every few hours for an app that lives in the tray for weeks.
const FIRST_CHECK: Duration = Duration::from_secs(60);
const RECHECK: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Default)]
struct Pending(Mutex<Option<Update>>);

/// Whether this build can replace itself. Linux packages (.deb/.rpm) are
/// updated by the package manager; only the AppImage self-updates.
fn supported() -> bool {
    if cfg!(debug_assertions) {
        return false;
    }
    if cfg!(target_os = "linux") {
        return std::env::var_os("APPIMAGE").is_some();
    }
    true
}

pub fn spawn(app: AppHandle) {
    app.manage(Pending::default());
    if !supported() {
        return;
    }
    // A plain thread: the checks are rare and sleeping here costs nothing.
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_CHECK);
        loop {
            tauri::async_runtime::block_on(check(&app));
            std::thread::sleep(RECHECK);
        }
    });
}

async fn check(app: &AppHandle) {
    let updater = match app.updater() {
        Ok(u) => u,
        Err(e) => {
            eprintln!("heron: updater unavailable: {e}");
            return;
        }
    };
    match updater.check().await {
        Ok(Some(update)) => {
            let version = update.version.clone();
            let pending = app.state::<Pending>();
            let mut slot = pending.0.lock().unwrap();
            let is_new = slot.as_ref().is_none_or(|u| u.version != version);
            *slot = Some(update);
            drop(slot);
            if is_new {
                crate::tray::show_update(app, &version);
                crate::toast::show(
                    app,
                    format!("Heron {version} is available in the menu"),
                    false,
                );
            }
        }
        Ok(None) => {}
        Err(e) => eprintln!("heron: update check failed: {e}"),
    }
}

/// Tray click: end any running session (so its time is saved), install, restart.
pub fn install(app: &AppHandle) {
    let Some(update) = app.state::<Pending>().0.lock().unwrap().clone() else {
        return;
    };
    crate::tray::set_updating(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        crate::commands::stop(&app);
        match update.download_and_install(|_, _| {}, || {}).await {
            Ok(()) => app.restart(),
            Err(e) => {
                eprintln!("heron: update failed: {e}");
                crate::tray::show_update(&app, &update.version);
                crate::toast::show(&app, "Update failed. Try again later.".into(), false);
            }
        }
    });
}
