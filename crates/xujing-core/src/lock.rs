//! 项目级 CLI 运行锁（`.xujing/cli.lock`）。

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

pub const LOCK_FILENAME: &str = "cli.lock";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CliLockInfo {
    pub pid: u32,
    pub session_id: String,
    pub acquired_at: String,
}

#[derive(Debug, Error)]
pub enum LockError {
    #[error("already locked by pid {pid} session {session_id}")]
    AlreadyLocked { pid: u32, session_id: String },
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("parse: {0}")]
    Parse(String),
}

/// 项目锁：基于 `.xujing/cli.lock` 文件。
pub struct ProjectLock {
    path: PathBuf,
}

impl ProjectLock {
    pub fn new(xujing_dir: impl AsRef<Path>) -> Self {
        Self {
            path: xujing_dir.as_ref().join(LOCK_FILENAME),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn read(&self) -> Result<Option<CliLockInfo>, LockError> {
        if !self.path.exists() {
            return Ok(None);
        }
        let text = fs::read_to_string(&self.path)?;
        let info: CliLockInfo =
            serde_json::from_str(&text).map_err(|e| LockError::Parse(e.to_string()))?;
        Ok(Some(info))
    }

    /// 是否持有有效锁（文件存在且 pid 仍视为存活；无法确认存活时仍视为持有）。
    pub fn is_held(&self) -> Result<bool, LockError> {
        match self.read()? {
            None => Ok(false),
            Some(info) => {
                if is_pid_alive(info.pid) {
                    Ok(true)
                } else {
                    // stale：进程已不在，视为未持有（调用方可覆盖）
                    Ok(false)
                }
            }
        }
    }

    pub fn try_acquire(&self, session_id: impl Into<String>) -> Result<CliLockInfo, LockError> {
        if let Some(existing) = self.read()? {
            if is_pid_alive(existing.pid) {
                return Err(LockError::AlreadyLocked {
                    pid: existing.pid,
                    session_id: existing.session_id,
                });
            }
            // stale — 覆盖
            let _ = fs::remove_file(&self.path);
        }
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let info = CliLockInfo {
            pid: std::process::id(),
            session_id: session_id.into(),
            acquired_at: chrono_like_now(),
        };
        let tmp = self.path.with_extension("lock.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(&info).unwrap())?;
        // Windows: rename over existing may fail; remove first if present
        let _ = fs::remove_file(&self.path);
        fs::rename(&tmp, &self.path)?;
        Ok(info)
    }

    pub fn release(&self) -> Result<(), LockError> {
        if self.path.exists() {
            // 仅本进程锁可释放；若文件是自己的 pid 或强制 unlock 路径
            if let Ok(Some(info)) = self.read() {
                if info.pid != std::process::id() && is_pid_alive(info.pid) {
                    return Err(LockError::AlreadyLocked {
                        pid: info.pid,
                        session_id: info.session_id,
                    });
                }
            }
            fs::remove_file(&self.path)?;
        }
        Ok(())
    }

    /// 强制删除锁（`xujing unlock`）。
    pub fn force_unlock(&self) -> Result<bool, LockError> {
        if self.path.exists() {
            fs::remove_file(&self.path)?;
            Ok(true)
        } else {
            Ok(false)
        }
    }
}

fn chrono_like_now() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

/// 轻量存活探测：同 pid 为本进程 → 活；其它平台尽力而为。
fn is_pid_alive(pid: u32) -> bool {
    if pid == std::process::id() {
        return true;
    }
    #[cfg(windows)]
    {
        windows_pid_alive(pid)
    }
    #[cfg(unix)]
    {
        // /proc 存在则认为存活（Linux）；其它 Unix 保守视为存活
        if Path::new(&format!("/proc/{pid}")).exists() {
            true
        } else {
            // macOS 等无 /proc：保守视为存活，需手动 unlock
            cfg!(target_os = "macos") || !cfg!(target_os = "linux")
        }
    }
    #[cfg(not(any(windows, unix)))]
    {
        // 无法探测时保守认为仍存活，需手动 unlock
        let _ = pid;
        true
    }
}

#[cfg(windows)]
fn windows_pid_alive(pid: u32) -> bool {
    type HANDLE = *mut std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> HANDLE;
        fn CloseHandle(h: HANDLE) -> i32;
        fn GetExitCodeProcess(h: HANDLE, code: *mut u32) -> i32;
    }
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const STILL_ACTIVE: u32 = 259;
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut code: u32 = 0;
        let ok = GetExitCodeProcess(h, &mut code);
        CloseHandle(h);
        ok != 0 && code == STILL_ACTIVE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn acquire_release_roundtrip() {
        let dir = tempdir().unwrap();
        let lock = ProjectLock::new(dir.path());
        let info = lock.try_acquire("sess-1").unwrap();
        assert_eq!(info.session_id, "sess-1");
        assert!(lock.is_held().unwrap());
        lock.release().unwrap();
        assert!(!lock.is_held().unwrap());
    }

    #[test]
    fn second_acquire_fails_while_held() {
        let dir = tempdir().unwrap();
        let lock = ProjectLock::new(dir.path());
        lock.try_acquire("a").unwrap();
        let err = lock.try_acquire("b").unwrap_err();
        assert!(matches!(err, LockError::AlreadyLocked { .. }));
        lock.release().unwrap();
    }

    #[test]
    fn force_unlock_removes() {
        let dir = tempdir().unwrap();
        let lock = ProjectLock::new(dir.path());
        lock.try_acquire("a").unwrap();
        assert!(lock.force_unlock().unwrap());
        assert!(!lock.path.exists());
    }
}
