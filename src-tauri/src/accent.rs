//! The user's macOS accent color. Native apps show their own accent only when
//! the system setting is Multicolor; any other choice replaces it. The webview
//! can't see that setting, so the frontend asks for it here.

/// `AppleAccentColor` from the global defaults: -1 graphite, 0 red, 1 orange,
/// 2 yellow, 3 green, 4 blue, 5 purple, 6 pink. `None` means Multicolor (the
/// key is absent) or a platform without the setting: use Heron's own color.
#[tauri::command]
pub fn system_accent() -> Option<i64> {
    read()
}

#[cfg(target_os = "macos")]
fn read() -> Option<i64> {
    use objc2::rc::autoreleasepool;
    use objc2_foundation::{NSString, NSUserDefaults};

    // Tauri commands run off the main thread, with no pool to drain.
    autoreleasepool(|_| {
        let defaults = NSUserDefaults::standardUserDefaults();
        let key = NSString::from_str("AppleAccentColor");
        // integerForKey returns 0 (red) for a missing key, so check presence first.
        defaults.objectForKey(&key)?;
        let index = defaults.integerForKey(&key) as i64;
        (-1..=6).contains(&index).then_some(index)
    })
}

#[cfg(not(target_os = "macos"))]
fn read() -> Option<i64> {
    None
}
