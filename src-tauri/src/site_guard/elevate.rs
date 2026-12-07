//! Run a guard job with admin rights: the system's own permission dialog,
//! once per job. Blocking; call it off the main thread.
//! - macOS (until the Developer ID helper exists): `osascript … with
//!   administrator privileges`, the password / Touch ID dialog.
//! - Linux: `pkexec`, polkit's dialog.
//! - Windows: `ShellExecuteExW` with the `runas` verb, the UAC dialog.

use super::Job;

#[derive(Debug, PartialEq)]
pub enum ElevateError {
    /// The user dismissed the dialog.
    Denied,
    Failed(String),
}

/// An AppleScript string literal.
pub fn applescript_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// PowerShell `-EncodedCommand`: base64 of the UTF-16LE text.
pub fn ps_encoded(script: &str) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

pub fn run_elevated(job: &Job) -> Result<(), ElevateError> {
    super::check_inputs(job).map_err(ElevateError::Failed)?;
    platform(job)
}

#[cfg(target_os = "macos")]
fn platform(job: &Job) -> Result<(), ElevateError> {
    let source = format!(
        "do shell script {} with administrator privileges",
        applescript_quote(&super::sh_script(job))
    );
    let out = std::process::Command::new("/usr/bin/osascript")
        .args(["-e", &source])
        .output()
        .map_err(|e| ElevateError::Failed(e.to_string()))?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    if err.contains("-128") {
        Err(ElevateError::Denied)
    } else {
        Err(ElevateError::Failed(err.trim().to_string()))
    }
}

#[cfg(target_os = "linux")]
fn platform(job: &Job) -> Result<(), ElevateError> {
    let status = std::process::Command::new("pkexec")
        .args(["/bin/sh", "-c", &super::sh_script(job)])
        .status()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => ElevateError::Failed("pkexec not found".into()),
            _ => ElevateError::Failed(e.to_string()),
        })?;
    match status.code() {
        Some(0) => Ok(()),
        Some(126) | Some(127) => Err(ElevateError::Denied),
        c => Err(ElevateError::Failed(format!("guard exited with {c:?}"))),
    }
}

#[cfg(target_os = "windows")]
fn platform(job: &Job) -> Result<(), ElevateError> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED};
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    let params = HSTRING::from(format!(
        "-NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden -EncodedCommand {}",
        ps_encoded(&super::ps_script(job))
    ));
    let verb = HSTRING::from("runas");
    let file = HSTRING::from("powershell.exe");
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    if let Err(e) = unsafe { ShellExecuteExW(&mut info) } {
        return Err(if e.code() == ERROR_CANCELLED.to_hresult() {
            ElevateError::Denied
        } else {
            ElevateError::Failed(e.to_string())
        });
    }
    let process = info.hProcess;
    if process.is_invalid() {
        return Ok(());
    }
    // A Start job keeps running as the watcher; the others are waited on.
    let result = match job {
        Job::Start(_) => Ok(()),
        Job::Cleanup { .. } | Job::InstallHelper | Job::UninstallHelper => unsafe {
            let _ = WaitForSingleObject(process, INFINITE);
            let mut code = 0u32;
            let _ = GetExitCodeProcess(process, &mut code);
            if code == 0 {
                Ok(())
            } else {
                Err(ElevateError::Failed(format!(
                    "elevated job exited with {code}"
                )))
            }
        },
    };
    unsafe {
        let _ = CloseHandle(process);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applescript_quote_escapes() {
        assert_eq!(applescript_quote(r#"a"b\c"#), r#""a\"b\\c""#);
        assert_eq!(applescript_quote("a\nb"), r#""a\nb""#);
    }

    #[test]
    fn ps_encoded_known_value() {
        assert_eq!(ps_encoded("dir"), "ZABpAHIA");
        assert_eq!(ps_encoded("a"), "YQA=");
    }

    #[test]
    fn run_elevated_checks_inputs_first() {
        let job = Job::Cleanup {
            hosts_file: "/tmp/it's".into(),
            tokens: vec!["0a1b2c3d".into()],
        };
        assert!(matches!(run_elevated(&job), Err(ElevateError::Failed(_))));
    }
}
