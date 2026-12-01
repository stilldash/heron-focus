//! Toast window. Stub until Task 12; the signature is final.

use tauri::AppHandle;

pub fn show(_app: &AppHandle, text: String, sound: bool) {
    eprintln!("heron: toast (sound={sound}): {text}");
}
