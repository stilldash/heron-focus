//! macOS: give the tray panel the rounded corners and shadow of a system menu.
//!
//! The panel is a borderless window, which AppKit draws as a plain rectangle.
//! Here the window is made non-opaque and its content view's layer clips to a
//! rounded rectangle; AppKit then draws the shadow around that shape.

use tauri::WebviewWindow;

/// Corner radius of the panel, in points. Close to macOS menus and popovers.
pub const RADIUS: f64 = 12.0;

#[cfg(target_os = "macos")]
fn with_ns_window(panel: &WebviewWindow, f: impl FnOnce(&objc2::runtime::AnyObject)) {
    let Ok(ptr) = panel.ns_window() else {
        return;
    };
    let ptr = ptr as *const objc2::runtime::AnyObject;
    if ptr.is_null() {
        return;
    }
    // SAFETY: Tauri returns the live NSWindow for this webview window; we only
    // use it for the duration of this call, on the main thread.
    f(unsafe { &*ptr });
}

/// Round the panel's corners. Call once, after the window exists.
#[cfg(target_os = "macos")]
pub fn round(panel: &WebviewWindow) {
    use objc2::{class, msg_send, runtime::AnyObject};
    with_ns_window(panel, |win| unsafe {
        let clear: *mut AnyObject = msg_send![class!(NSColor), clearColor];
        let _: () = msg_send![win, setOpaque: false];
        let _: () = msg_send![win, setBackgroundColor: clear];
        let view: *mut AnyObject = msg_send![win, contentView];
        if let Some(view) = view.as_ref() {
            let _: () = msg_send![view, setWantsLayer: true];
            let layer: *mut AnyObject = msg_send![view, layer];
            if let Some(layer) = layer.as_ref() {
                let _: () = msg_send![layer, setCornerRadius: RADIUS];
                let _: () = msg_send![layer, setMasksToBounds: true];
            }
        }
        let _: () = msg_send![win, setHasShadow: true];
    });
}

/// Recompute the shadow from the rounded shape. Call after the panel is shown.
#[cfg(target_os = "macos")]
pub fn refresh_shadow(panel: &WebviewWindow) {
    use objc2::msg_send;
    with_ns_window(panel, |win| unsafe {
        let _: () = msg_send![win, invalidateShadow];
    });
}

#[cfg(not(target_os = "macos"))]
pub fn round(_panel: &WebviewWindow) {}

#[cfg(not(target_os = "macos"))]
pub fn refresh_shadow(_panel: &WebviewWindow) {}
