//! Windows app discovery: running processes with a visible window, plus
//! `.exe` files chosen through the file picker.

use super::CandidateApp;
use crate::blocker::is_protected;
use crate::blocker::windows::{processes, visible_windows};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Build a `CandidateApp` from an `.exe` path (not marked running).
pub fn app_from_path(path: &Path) -> Option<CandidateApp> {
    let file = path.file_name()?.to_string_lossy().into_owned();
    let name = path.file_stem()?.to_string_lossy().into_owned();
    if name.is_empty() {
        return None;
    }
    Some(CandidateApp {
        id: file.to_lowercase(),
        name,
        path: Some(path.to_string_lossy().into_owned()),
        running: false,
    })
}

/// The icon embedded in an `.exe`, as a PNG `data:` URL.
pub fn app_icon(path: &Path) -> Option<String> {
    if !path.is_file() {
        return None;
    }
    let (width, height, rgba) = icon_rgba(path)?;
    Some(super::data_url(
        "image/png",
        &encode_png(width, height, &rgba)?,
    ))
}

fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(rgba).ok()?;
    writer.finish().ok()?;
    Some(out)
}

/// Extract the first icon at `ICON_SIZE` and read its pixels as RGBA.
fn icon_rgba(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    use windows::core::HSTRING;
    use windows::Win32::UI::Shell::SHDefExtractIconW;
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};

    let file = HSTRING::from(path);
    let mut icon = HICON::default();
    // SAFETY: `file` is a valid wide string and `icon` outlives the call.
    let hr = unsafe { SHDefExtractIconW(&file, 0, 0, Some(&mut icon), None, super::ICON_SIZE) };
    if hr.is_err() || icon.is_invalid() {
        return None;
    }
    let pixels = icon_pixels(icon);
    // SAFETY: we own the icon SHDefExtractIconW returned.
    unsafe {
        let _ = DestroyIcon(icon);
    }
    pixels
}

fn icon_pixels(
    icon: windows::Win32::UI::WindowsAndMessaging::HICON,
) -> Option<(u32, u32, Vec<u8>)> {
    use windows::Win32::Graphics::Gdi::{DeleteObject, GetDC, ReleaseDC};
    use windows::Win32::UI::WindowsAndMessaging::{GetIconInfo, ICONINFO};

    let mut info = ICONINFO::default();
    // SAFETY: `icon` is a live icon handle; `info` is a valid out pointer.
    unsafe { GetIconInfo(icon, &mut info) }.ok()?;
    // SAFETY: a null window asks for the screen DC, released below.
    let hdc = unsafe { GetDC(None) };
    let result = if info.hbmColor.is_invalid() || hdc.is_invalid() {
        None
    } else {
        bitmap_bgra(hdc, info.hbmColor).map(|(w, h, mut px)| {
            let mask = bitmap_bgra(hdc, info.hbmMask)
                .filter(|(mw, mh, _)| (*mw, *mh) == (w, h))
                .map(|(_, _, m)| m);
            super::bgra_to_rgba(&mut px, mask.as_deref());
            (w, h, px)
        })
    };
    // SAFETY: GetIconInfo hands us copies of both bitmaps to delete.
    unsafe {
        if !hdc.is_invalid() {
            ReleaseDC(None, hdc);
        }
        if !info.hbmColor.is_invalid() {
            let _ = DeleteObject(info.hbmColor.into());
        }
        if !info.hbmMask.is_invalid() {
            let _ = DeleteObject(info.hbmMask.into());
        }
    }
    result
}

/// A bitmap's pixels as top-down 32-bit BGRA.
fn bitmap_bgra(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    bitmap: windows::Win32::Graphics::Gdi::HBITMAP,
) -> Option<(u32, u32, Vec<u8>)> {
    use windows::Win32::Graphics::Gdi::{
        GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };

    if bitmap.is_invalid() {
        return None;
    }
    let mut bm = BITMAP::default();
    // SAFETY: `bm` is a BITMAP-sized out buffer.
    let got = unsafe {
        GetObjectW(
            bitmap.into(),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bm as *mut BITMAP as *mut std::ffi::c_void),
        )
    };
    let (w, h) = (bm.bmWidth, bm.bmHeight);
    if got == 0 || w <= 0 || h <= 0 || w > 1024 || h > 1024 {
        return None;
    }
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            // Negative height: rows top-down.
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut px = vec![0u8; w as usize * h as usize * 4];
    // SAFETY: `px` holds w*h 32-bit pixels, matching the header we pass.
    let lines = unsafe {
        GetDIBits(
            hdc,
            bitmap,
            0,
            h as u32,
            Some(px.as_mut_ptr().cast()),
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };
    (lines == h).then_some((w as u32, h as u32, px))
}

pub fn candidate_apps() -> Vec<CandidateApp> {
    let with_window: HashSet<u32> = visible_windows().into_iter().map(|(_, pid)| pid).collect();
    let mut by_id: HashMap<String, CandidateApp> = HashMap::new();
    for p in processes()
        .into_iter()
        .filter(|p| with_window.contains(&p.pid) && !is_protected(&p.id))
    {
        by_id.entry(p.id.clone()).or_insert_with(|| CandidateApp {
            id: p.id,
            name: p.name,
            path: p.exe.map(|e| e.to_string_lossy().into_owned()),
            running: true,
        });
    }
    let mut apps: Vec<CandidateApp> = by_id.into_values().collect();
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_path_becomes_candidate() {
        let app =
            app_from_path(Path::new(r"C:\Program Files\Telegram Desktop\Telegram.exe")).unwrap();
        assert_eq!(app.id, "telegram.exe");
        assert_eq!(app.name, "Telegram");
    }

    #[test]
    fn notepad_icon_is_png() {
        let url = app_icon(Path::new(r"C:\Windows\System32\notepad.exe")).unwrap();
        assert!(url.starts_with("data:image/png;base64,iVBORw0KGgo"));
    }

    #[test]
    fn missing_exe_has_no_icon() {
        assert!(app_icon(Path::new(r"C:\nope\missing.exe")).is_none());
    }
}
