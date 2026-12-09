//! macOS app discovery: scans app bundles and merges running apps.

use super::{data_url, CandidateApp, ICON_SIZE};
use objc2::rc::autoreleasepool;
use objc2::runtime::AnyObject;
use objc2::AllocAnyThread;
use objc2_app_kit::{
    NSApplicationActivationPolicy, NSBitmapImageFileType, NSBitmapImageRep,
    NSBitmapImageRepPropertyKey, NSDeviceRGBColorSpace, NSGraphicsContext, NSImageInterpolation,
    NSWorkspace,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Read a bundle's Info.plist into a `CandidateApp` (not marked running).
pub fn app_from_path(path: &Path) -> Option<CandidateApp> {
    let dict = plist::Value::from_file(path.join("Contents/Info.plist"))
        .ok()?
        .into_dictionary()?;
    let get = |k: &str| {
        dict.get(k)
            .and_then(|v| v.as_string())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let id = get("CFBundleIdentifier")?;
    let name = get("CFBundleDisplayName")
        .or_else(|| get("CFBundleName"))
        .or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()))?;
    Some(CandidateApp {
        id,
        name,
        path: Some(path.to_string_lossy().into_owned()),
        running: false,
    })
}

fn is_app(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("app"))
}

/// `.app` bundles directly in `dir` plus one level of plain subfolders.
fn scan_dir(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if is_app(&p) {
            out.push(p);
        } else if p.is_dir() {
            if let Ok(sub) = std::fs::read_dir(&p) {
                out.extend(sub.flatten().map(|e| e.path()).filter(|q| is_app(q)));
            }
        }
    }
    out
}

fn running_regular() -> Vec<(String, String)> {
    autoreleasepool(|_| {
        NSWorkspace::sharedWorkspace()
            .runningApplications()
            .iter()
            .filter(|a| a.activationPolicy() == NSApplicationActivationPolicy::Regular)
            .filter_map(|a| {
                let id = a.bundleIdentifier()?.to_string();
                let name = a
                    .localizedName()
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| id.clone());
                Some((id, name))
            })
            .collect()
    })
}

pub fn candidate_apps() -> Vec<CandidateApp> {
    let mut dirs = vec![
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications"),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(home).join("Applications"));
    }
    let mut by_id: HashMap<String, CandidateApp> = HashMap::new();
    for app in dirs
        .iter()
        .flat_map(|d| scan_dir(d))
        .filter_map(|p| app_from_path(&p))
    {
        by_id.entry(app.id.to_lowercase()).or_insert(app);
    }
    for (id, name) in running_regular() {
        let entry = by_id
            .entry(id.to_lowercase())
            .or_insert_with(|| CandidateApp {
                id,
                name,
                path: None,
                running: false,
            });
        entry.running = true;
    }
    let mut apps: Vec<CandidateApp> = by_id.into_values().collect();
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

/// The Finder icon of a bundle, drawn into a square bitmap and PNG-encoded.
/// AppKit allows this off the main thread: it draws into a private bitmap.
pub fn app_icon(path: &Path) -> Option<String> {
    if !path.exists() {
        return None;
    }
    let path = path.to_str()?;
    autoreleasepool(|_| {
        let image = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(path));
        let px = ICON_SIZE as isize;
        // SAFETY: null planes ask AppKit to allocate the pixel buffer itself.
        let rep = unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(),
                std::ptr::null_mut(),
                px,
                px,
                8,
                4,
                true,
                false,
                NSDeviceRGBColorSpace,
                0,
                0,
            )
        }?;
        let ctx = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep)?;
        let previous = NSGraphicsContext::currentContext();
        NSGraphicsContext::setCurrentContext(Some(&ctx));
        ctx.setImageInterpolation(NSImageInterpolation::High);
        let side = ICON_SIZE as f64;
        image.drawInRect(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(side, side)));
        ctx.flushGraphics();
        NSGraphicsContext::setCurrentContext(previous.as_deref());
        let props = NSDictionary::<NSBitmapImageRepPropertyKey, AnyObject>::new();
        // SAFETY: an empty properties dictionary is valid for PNG.
        let png =
            unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &props) }?;
        Some(data_url("image/png", &png.to_vec()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_calculator() {
        let apps = candidate_apps();
        assert!(apps
            .iter()
            .any(|a| a.id.eq_ignore_ascii_case("com.apple.calculator")));
    }

    #[test]
    fn calculator_icon_is_png() {
        use base64::Engine;
        let url = app_icon(Path::new("/System/Applications/Calculator.app")).unwrap();
        let b64 = url.strip_prefix("data:image/png;base64,").unwrap();
        let png = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        // IHDR width and height.
        assert_eq!(&png[16..24], &[0, 0, 0, 64, 0, 0, 0, 64]);
    }

    #[test]
    fn icon_off_main_thread_and_missing_path() {
        let t = std::thread::spawn(|| app_icon(Path::new("/System/Applications/Calculator.app")));
        assert!(t.join().unwrap().is_some());
        assert!(app_icon(Path::new("/nope/Missing.app")).is_none());
    }
}
