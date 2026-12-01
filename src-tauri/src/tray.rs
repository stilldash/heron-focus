//! Tray icon. Stub until Task 10; the signature is final.

use tauri::AppHandle;

pub fn set_running(_app: &AppHandle, running: bool) {
    eprintln!("heron: tray running={running}");
}
