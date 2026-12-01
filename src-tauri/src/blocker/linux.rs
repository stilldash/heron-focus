//! Linux `ProcessControl` over sysinfo and `SIGTERM`.
//! Polite close only; never sends SIGKILL. A lingering app (e.g. a save
//! dialog) is asked to close again, at most once per grace window.

use super::{CloseError, ProcessControl, RunningApp};
use nix::errno::Errno;
use nix::sys::signal::{kill, Signal};
use nix::unistd::Pid;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// Stateless: the process table is read fresh on every call.
pub struct LinuxControl;

impl ProcessControl for LinuxControl {
    fn running(&self) -> Vec<RunningApp> {
        let Ok(mut sys) = System::new() else {
            return Vec::new();
        };
        sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
        );
        let own = std::process::id();
        sys.processes()
            .values()
            .filter(|p| p.pid().as_u32() != own)
            .map(|p| {
                let name = p.name().to_string_lossy().into_owned();
                let id = p
                    .exe()
                    .and_then(|e| e.file_name())
                    .map(|f| f.to_string_lossy().into_owned())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| name.clone());
                RunningApp {
                    pid: p.pid().as_u32(),
                    id,
                    name,
                }
            })
            .collect()
    }

    fn request_quit(&self, app: &RunningApp) -> Result<(), CloseError> {
        terminate(app.pid)
    }

    /// There is no "hide" on bare Linux: ask again (throttled, see below).
    fn suppress(&self, app: &RunningApp) -> Result<(), CloseError> {
        terminate(app.pid)
    }

    /// Repeated SIGTERM makes many apps exit without saving: at most once per grace window.
    fn suppress_interval(&self) -> std::time::Duration {
        super::GRACE
    }
}

fn terminate(pid: u32) -> Result<(), CloseError> {
    let raw =
        i32::try_from(pid).map_err(|_| CloseError::Other(format!("pid {pid} out of range")))?;
    match kill(Pid::from_raw(raw), Signal::SIGTERM) {
        Ok(()) => Ok(()),
        Err(Errno::ESRCH) => Err(CloseError::Gone),
        Err(e) => Err(CloseError::Other(e.to_string())),
    }
}
