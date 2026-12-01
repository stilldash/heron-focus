//! Windows `ProcessControl` over sysinfo and Win32 window messages.
//! Polite close only: `WM_CLOSE` to the app's top-level windows, then
//! minimize; never `TerminateProcess`.

use super::{CloseError, ProcessControl, RunningApp};
use std::path::PathBuf;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, ShowWindowAsync,
    SW_MINIMIZE, WM_CLOSE,
};

/// Stateless: the process table is read fresh on every call.
pub struct WinControl;

/// A running process as seen by sysinfo.
pub(crate) struct Proc {
    pub pid: u32,
    /// Lowercase exe file name, e.g. `telegram.exe`.
    pub id: String,
    /// Exe file stem, e.g. `Telegram`.
    pub name: String,
    pub exe: Option<PathBuf>,
}

fn fresh_system() -> Option<System> {
    let mut sys = System::new().ok()?;
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
    );
    Some(sys)
}

/// All processes except ourselves.
pub(crate) fn processes() -> Vec<Proc> {
    let Some(sys) = fresh_system() else {
        return Vec::new();
    };
    let own = std::process::id();
    sys.processes()
        .values()
        .filter(|p| p.pid().as_u32() != own)
        .map(|p| {
            let exe = p.exe().map(|e| e.to_path_buf());
            let proc_name = p.name().to_string_lossy().into_owned();
            let file = exe
                .as_ref()
                .and_then(|e| e.file_name())
                .map(|f| f.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or(proc_name);
            let name = std::path::Path::new(&file)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| file.clone());
            Proc {
                pid: p.pid().as_u32(),
                id: file.to_lowercase(),
                name,
                exe,
            }
        })
        .collect()
}

fn pid_alive(pid: u32) -> bool {
    let Ok(mut sys) = System::new() else {
        // Cannot tell: assume alive so the Enforcer retries.
        return true;
    };
    let target = Pid::from_u32(pid);
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[target]),
        true,
        ProcessRefreshKind::nothing(),
    );
    sys.process(target).is_some()
}

unsafe extern "system" fn collect_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` is the address of the `Vec` owned by `visible_windows`,
    // which outlives the synchronous `EnumWindows` call.
    let out = unsafe { &mut *(lparam.0 as *mut Vec<(HWND, u32)>) };
    // SAFETY: `hwnd` is a live handle handed to us by `EnumWindows`.
    if unsafe { IsWindowVisible(hwnd) }.as_bool() {
        let mut pid = 0u32;
        // SAFETY: `pid` is a valid out-pointer for the duration of the call.
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid != 0 {
            out.push((hwnd, pid));
        }
    }
    BOOL(1) // keep enumerating
}

/// Visible top-level windows with their owning pid.
pub(crate) fn visible_windows() -> Vec<(HWND, u32)> {
    let mut out: Vec<(HWND, u32)> = Vec::new();
    // SAFETY: the callback only dereferences the pointer we pass here, and
    // `EnumWindows` returns before `out` is dropped.
    let _ = unsafe { EnumWindows(Some(collect_window), LPARAM(&mut out as *mut _ as isize)) };
    out
}

fn windows_of(pid: u32) -> Vec<HWND> {
    visible_windows()
        .into_iter()
        .filter(|(_, p)| *p == pid)
        .map(|(h, _)| h)
        .collect()
}

impl ProcessControl for WinControl {
    fn running(&self) -> Vec<RunningApp> {
        processes()
            .into_iter()
            .map(|p| RunningApp {
                pid: p.pid,
                id: p.id,
                name: p.name,
            })
            .collect()
    }

    fn request_quit(&self, app: &RunningApp) -> Result<(), CloseError> {
        let windows = windows_of(app.pid);
        if windows.is_empty() {
            return no_windows(app.pid);
        }
        let mut posted = 0;
        let mut last_err = None;
        for hwnd in windows {
            // SAFETY: plain message post to a window handle; a stale handle
            // just makes the call fail.
            match unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) } {
                Ok(()) => posted += 1,
                Err(e) => last_err = Some(e.to_string()),
            }
        }
        match (posted, last_err) {
            (0, Some(e)) => Err(CloseError::Other(e)),
            _ => Ok(()),
        }
    }

    fn suppress(&self, app: &RunningApp) -> Result<(), CloseError> {
        let windows = windows_of(app.pid);
        if windows.is_empty() {
            return no_windows(app.pid);
        }
        for hwnd in windows {
            // SAFETY: async show-state request (cannot block on a hung app); a stale
            // handle just makes the call a no-op.
            let _ = unsafe { ShowWindowAsync(hwnd, SW_MINIMIZE) };
        }
        Ok(())
    }
}

/// No visible window: gone if the process is, otherwise `NoWindow` so the
/// Enforcer reports nothing and tries again on the next sweep (tray apps).
fn no_windows(pid: u32) -> Result<(), CloseError> {
    if pid_alive(pid) {
        Err(CloseError::NoWindow)
    } else {
        Err(CloseError::Gone)
    }
}
