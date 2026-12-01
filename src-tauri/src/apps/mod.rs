//! App discovery for the settings picker.

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateApp {
    pub id: String,
    pub name: String,
    pub path: Option<String>,
    pub running: bool,
}

/// Edge of the square icon the picker asks for, in pixels (22px at up to 3x).
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub const ICON_SIZE: u32 = 64;

/// `bytes` as a `data:` URL an `<img>` can show.
pub(crate) fn data_url(mime: &str, bytes: &[u8]) -> String {
    use base64::Engine;
    format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

/// Turn a top-down BGRA bitmap into RGBA in place. Old icons carry no alpha
/// at all; for those the AND mask (BGRA too, white = transparent) gives it.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn bgra_to_rgba(pixels: &mut [u8], mask: Option<&[u8]>) {
    let (pixels, _) = pixels.as_chunks_mut::<4>();
    let has_alpha = pixels.iter().any(|p| p[3] != 0);
    for (i, p) in pixels.iter_mut().enumerate() {
        p.swap(0, 2);
        if !has_alpha {
            let transparent = mask.and_then(|m| m.get(i * 4)).is_some_and(|&v| v != 0);
            p[3] = if transparent { 0 } else { 255 };
        }
    }
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use self::macos::{app_from_path, app_icon, candidate_apps};

#[cfg(any(target_os = "linux", test))]
mod linux;
#[cfg(target_os = "linux")]
pub use self::linux::{app_from_path, app_icon, candidate_apps};

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use self::windows::{app_from_path, app_icon, candidate_apps};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_url_is_base64() {
        assert_eq!(data_url("image/png", b"hi"), "data:image/png;base64,aGk=");
    }

    #[test]
    fn bgra_keeps_real_alpha() {
        let mut px = vec![1, 2, 3, 128, 4, 5, 6, 0];
        bgra_to_rgba(&mut px, None);
        assert_eq!(px, vec![3, 2, 1, 128, 6, 5, 4, 0]);
    }

    #[test]
    fn bgra_without_alpha_uses_mask() {
        let mut px = vec![1, 2, 3, 0, 4, 5, 6, 0];
        let mask = vec![0, 0, 0, 0, 255, 255, 255, 0];
        bgra_to_rgba(&mut px, Some(&mask));
        assert_eq!(px, vec![3, 2, 1, 255, 6, 5, 4, 0]);
        let mut opaque = vec![1, 2, 3, 0];
        bgra_to_rgba(&mut opaque, None);
        assert_eq!(opaque, vec![3, 2, 1, 255]);
    }
}
