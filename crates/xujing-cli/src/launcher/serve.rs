//! 启动器网页服务（`xujing serve`）的进程生命周期。
//!
//! 子进程句柄只在内存里；关窗口后再开启动器会丢。因此把 PID/端口落到
//! `~/.xujing/serve.pid`，开新前先停旧，关面板时一并停。

use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const STARTUP_GRACE: Duration = Duration::from_millis(1200);
const PORT_WAIT: Duration = Duration::from_millis(2000);
const PORT_POLL: Duration = Duration::from_millis(50);

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ServeRecord {
    pub pid: u32,
    pub port: u16,
}

/// 当前启动器会话持有的 serve 句柄 + 启动观察窗。
pub struct ServeHandle {
    child: Option<Child>,
    started: Option<Instant>,
}

impl Default for ServeHandle {
    fn default() -> Self {
        Self {
            child: None,
            started: None,
        }
    }
}

impl ServeHandle {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn observing_startup(&self) -> bool {
        self.started.is_some()
    }

    /// 本会话仍握着未退出的子进程。
    pub fn has_live_child(&mut self) -> bool {
        reap_if_exited(&mut self.child)
    }

    /// 内存 Child 或磁盘 PID 仍存活 →「停止网页」可用。
    pub fn is_stoppable(&mut self) -> bool {
        if self.has_live_child() {
            return true;
        }
        recorded_serve_alive()
    }

    /// 我们记下的进程仍活着，且端口就是当前要开的那个 → 只开浏览器、不重复 spawn。
    pub fn our_serve_on_port(&mut self, port: u16) -> bool {
        if let Some(child) = self.child.as_mut() {
            if child.try_wait().ok().flatten().is_none() {
                if let Some(rec) = load_record() {
                    if rec.port == port && rec.pid == child.id() {
                        return true;
                    }
                }
            } else {
                self.child = None;
            }
        }
        match load_record() {
            Some(rec) if rec.port == port && pid_alive(rec.pid) => true,
            _ => false,
        }
    }

    /// 停内存 Child 与磁盘记下的进程，清 pid 文件。
    pub fn stop(&mut self) -> String {
        stop_inner(&mut self.child)
    }

    /// 开新前先停旧；端口空闲后再 spawn。成功则打开浏览器由调用方负责。
    pub fn start(
        &mut self,
        exe: &Path,
        project_dir: &str,
        port: u16,
        log_dir: &Path,
    ) -> Result<(), String> {
        let _ = self.stop();
        if !wait_port_free(port, PORT_WAIT) {
            return Err(format!(
                "端口 {port} 仍被占用。请换端口，或在任务管理器结束旧的 xujing。"
            ));
        }

        let log = log_dir.join("serve.log");
        let logf = std::fs::File::create(&log)
            .map_err(|e| format!("无法写日志文件 {}：{e}", log.display()))?;
        let logf2 = logf
            .try_clone()
            .map_err(|_| "无法复制日志句柄".to_string())?;

        let mut cmd = Command::new(exe);
        cmd.args([
            "serve",
            "--project",
            project_dir,
            "--host",
            "127.0.0.1",
            "--port",
            &port.to_string(),
        ]);
        cmd.stdout(Stdio::from(logf2));
        cmd.stderr(Stdio::from(logf));
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let child = cmd.spawn().map_err(|e| format!("启动失败：{e}"))?;
        let rec = ServeRecord {
            pid: child.id(),
            port,
        };
        save_record(&rec)?;
        self.child = Some(child);
        self.started = Some(Instant::now());
        Ok(())
    }

    /// 启动观察窗到期：早期退出（端口占用等）报错。
    pub fn check_startup(&mut self) -> Option<String> {
        let started = self.started?;
        if started.elapsed() < STARTUP_GRACE {
            return None;
        }
        self.started = None;
        let exited = self
            .child
            .as_mut()
            .and_then(|c| c.try_wait().ok().flatten());
        if let Some(status) = exited {
            self.child = None;
            let _ = clear_record();
            if !status.success() {
                let log = record_dir().join("serve.log");
                let hint = std::fs::read_to_string(&log)
                    .ok()
                    .and_then(|s| {
                        s.lines()
                            .rev()
                            .find(|l| !l.trim().is_empty())
                            .map(|l| l.to_string())
                    })
                    .unwrap_or_default();
                let extra = if hint.is_empty() {
                    String::new()
                } else {
                    format!("\n{hint}")
                };
                return Some(format!(
                    "网页启动失败（退出码 {:?}）。日志：{}{extra}",
                    status.code(),
                    log.display()
                ));
            }
        }
        None
    }
}

fn reap_if_exited(child: &mut Option<Child>) -> bool {
    let Some(c) = child.as_mut() else {
        return false;
    };
    match c.try_wait() {
        Ok(Some(_)) => {
            *child = None;
            false
        }
        Ok(None) => true,
        Err(_) => true,
    }
}

fn stop_inner(child: &mut Option<Child>) -> String {
    let rec = load_record();
    let mut killed = false;

    if let Some(mut c) = child.take() {
        let _ = c.kill();
        let _ = c.wait();
        killed = true;
    }

    if let Some(rec) = rec.as_ref() {
        if pid_alive(rec.pid) {
            kill_pid(rec.pid);
            killed = true;
        }
        let _ = wait_port_free(rec.port, PORT_WAIT);
    }

    let _ = clear_record();
    if killed {
        "网页已停止。".into()
    } else {
        "没有在跑的网页服务。".into()
    }
}

pub fn recorded_serve_alive() -> bool {
    match load_record() {
        Some(rec) => pid_alive(rec.pid),
        None => false,
    }
}

pub fn leftover_status() -> Option<String> {
    let rec = load_record()?;
    if !pid_alive(rec.pid) {
        let _ = clear_record();
        return None;
    }
    Some(format!(
        "上次网页服务还在（端口 {}）。可点「网页查看」继续用，或「停止网页」关掉。",
        rec.port
    ))
}

pub fn record_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_default().join(".xujing")
}

pub fn record_path() -> PathBuf {
    record_dir().join("serve.pid")
}

pub fn load_record() -> Option<ServeRecord> {
    load_record_at(&record_path())
}

pub fn load_record_at(path: &Path) -> Option<ServeRecord> {
    let s = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&s).ok()
}

pub fn save_record(rec: &ServeRecord) -> Result<(), String> {
    save_record_at(&record_path(), rec)
}

pub fn save_record_at(path: &Path, rec: &ServeRecord) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("无法创建目录：{e}"))?;
    }
    let s = serde_json::to_string(rec).map_err(|e| format!("无法序列化 pid 记录：{e}"))?;
    std::fs::write(path, s).map_err(|e| format!("无法写 pid 文件：{e}"))
}

pub fn clear_record() -> Result<(), String> {
    clear_record_at(&record_path())
}

pub fn clear_record_at(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("无法删除 pid 文件：{e}")),
    }
}

pub fn port_is_listening(port: u16) -> bool {
    TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_millis(80),
    )
    .is_ok()
}

pub fn wait_port_free(port: u16, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if !port_is_listening(port) {
            return true;
        }
        if Instant::now() >= deadline {
            return !port_is_listening(port);
        }
        std::thread::sleep(PORT_POLL);
    }
}

pub fn pid_alive(pid: u32) -> bool {
    if pid == 0 || pid == std::process::id() {
        return pid == std::process::id();
    }
    #[cfg(windows)]
    {
        windows_pid_alive(pid)
    }
    #[cfg(unix)]
    {
        if Path::new(&format!("/proc/{pid}")).exists() {
            true
        } else {
            cfg!(target_os = "macos") || !cfg!(target_os = "linux")
        }
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = pid;
        true
    }
}

fn kill_pid(pid: u32) {
    if pid == 0 || pid == std::process::id() {
        return;
    }
    #[cfg(windows)]
    windows_kill_pid(pid);
    #[cfg(unix)]
    unix_kill_pid(pid);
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

#[cfg(windows)]
fn windows_kill_pid(pid: u32) {
    type HANDLE = *mut std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> HANDLE;
        fn CloseHandle(h: HANDLE) -> i32;
        fn TerminateProcess(h: HANDLE, exit_code: u32) -> i32;
    }
    const PROCESS_TERMINATE: u32 = 0x0001;
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if h.is_null() {
            return;
        }
        let _ = TerminateProcess(h, 1);
        CloseHandle(h);
    }
}

#[cfg(unix)]
fn unix_kill_pid(pid: u32) {
    unsafe {
        extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        const SIGTERM: i32 = 15;
        let _ = kill(pid as i32, SIGTERM);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn record_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("serve.pid");
        let rec = ServeRecord {
            pid: 4242,
            port: 7878,
        };
        save_record_at(&path, &rec).unwrap();
        assert_eq!(load_record_at(&path), Some(rec));
        clear_record_at(&path).unwrap();
        assert_eq!(load_record_at(&path), None);
    }

    #[test]
    fn record_rejects_garbage() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("serve.pid");
        std::fs::write(&path, "not-json").unwrap();
        assert_eq!(load_record_at(&path), None);
    }

    #[test]
    fn port_detects_temporary_listener() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(port_is_listening(port));
        drop(listener);
        assert!(wait_port_free(port, Duration::from_millis(500)));
        assert!(!port_is_listening(port));
    }

    #[test]
    fn self_pid_is_alive() {
        assert!(pid_alive(std::process::id()));
        assert!(!pid_alive(0));
    }
}
