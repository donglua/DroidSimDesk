use crate::control::{probe_socket, socket_error_message, SocketStatus};
use serde::Serialize;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Classified runtime state for a discovered or managed instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum InstanceStatus {
    Running,
    Starting,
    StoppedMissingSocket,
    StoppedDeadSocket,
    PermissionDenied,
    Timeout,
    InvalidSocketFile,
    UnknownError,
}

impl InstanceStatus {
    pub fn is_running(self) -> bool {
        matches!(self, Self::Running)
    }

    pub fn sort_rank(self) -> u8 {
        match self {
            Self::Running => 0,
            Self::Starting => 1,
            Self::PermissionDenied
            | Self::Timeout
            | Self::InvalidSocketFile
            | Self::UnknownError => 2,
            Self::StoppedDeadSocket => 3,
            Self::StoppedMissingSocket => 4,
        }
    }

    pub fn from_socket(s: SocketStatus) -> Self {
        match s {
            SocketStatus::Alive => Self::Running,
            SocketStatus::Missing => Self::StoppedMissingSocket,
            SocketStatus::DeadRefused => Self::StoppedDeadSocket,
            SocketStatus::Timeout => Self::Timeout,
            SocketStatus::PermissionDenied => Self::PermissionDenied,
            SocketStatus::InvalidFileType => Self::InvalidSocketFile,
            SocketStatus::OtherError => Self::UnknownError,
        }
    }
}

/// An instance directory found under ~/.apksim/run/{instance}/ (or a managed
/// instance still in its startup window).
#[derive(Debug, Clone, Serialize)]
pub struct DiscoveredInstance {
    pub id: String,
    pub run_dir: String,
    /// True only when `control.sock` is a valid Unix socket accepting connections.
    pub has_control_socket: bool,
    pub status: InstanceStatus,
    /// True when tracked in this process's managed registry.
    pub managed: bool,
}

pub fn apksim_run_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".apksim").join("run"))
}

pub fn sort_instances(items: &mut [DiscoveredInstance]) {
    items.sort_by(|a, b| {
        a.status
            .sort_rank()
            .cmp(&b.status.sort_rank())
            .then_with(|| a.id.cmp(&b.id))
    });
}

pub fn discover_instances() -> Vec<DiscoveredInstance> {
    let Some(dir) = apksim_run_dir() else { return Vec::new() };
    discover_in(&dir)
}

pub fn discover_in(dir: &Path) -> Vec<DiscoveredInstance> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<_> = entries
        .filter_map(|e| e.ok())
        // Do not follow symlinks: a symlinked entry inside ~/.apksim/run could
        // point outside the run root.
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .map(|e| {
            let path = e.path();
            let status = InstanceStatus::from_socket(probe_socket(&path.join("control.sock")));
            DiscoveredInstance {
                id: e.file_name().to_string_lossy().into_owned(),
                has_control_socket: status.is_running(),
                status,
                managed: false,
                run_dir: path.to_string_lossy().into_owned(),
            }
        })
        .collect();
    sort_instances(&mut out);
    out
}

/// Remove a leftover instance run dir safely:
/// - rejects traversal and symlink entries / symlink escape outside run root;
/// - allows cleanup when `control.sock` is missing or dead (`ECONNREFUSED`);
/// - refuses when alive, timed out, permission-denied, or invalid file type.
pub fn remove_stale_instance(instance: &str) -> Result<(), String> {
    let dir = apksim_run_dir().ok_or("HOME not set")?;
    remove_stale_in(&dir, instance)
}

pub fn remove_stale_in(dir: &Path, instance: &str) -> Result<(), String> {
    crate::control::validate_instance(instance)?;
    let path = dir.join(instance);
    let meta = std::fs::symlink_metadata(&path).map_err(|e| match e.kind() {
        ErrorKind::NotFound => format!("实例 {instance} 的残留目录不存在"),
        ErrorKind::PermissionDenied => format!("无法访问实例 {instance} 目录：权限不足"),
        _ => format!("检查实例 {instance} 目录失败：{e}"),
    })?;
    if meta.file_type().is_symlink() {
        return Err(format!("拒绝清理：实例 {instance} 是符号链接"));
    }
    if !meta.file_type().is_dir() {
        return Err(format!("实例 {instance} 不是有效目录"));
    }
    let canon_dir = std::fs::canonicalize(dir)
        .map_err(|e| format!("无法解析实例根目录：{e}"))?;
    let canon_path = std::fs::canonicalize(&path)
        .map_err(|e| format!("无法解析实例目录：{e}"))?;
    if canon_path.parent() != Some(canon_dir.as_path()) {
        return Err(format!("拒绝清理：实例 {instance} 路径超出运行根目录"));
    }

    let sock_status = probe_socket(&canon_path.join("control.sock"));
    match sock_status {
        SocketStatus::Missing | SocketStatus::DeadRefused => {
            std::fs::remove_dir_all(&canon_path).map_err(|e| format!("清理残留目录失败：{e}"))
        }
        SocketStatus::Alive => Err(format!("实例 {instance} 正在运行，不能清理；先停止实例")),
        other => Err(socket_error_message(instance, other, None)),
    }
}

/// Auto-clean a dead leftover instance before (re)launch, so the user never
/// has to click 「清理残留」 first. Only a definitively dead socket
/// (`ECONNREFUSED`: engine exited, socket file left behind) is removed —
/// spawning adbd into that dir otherwise fails or resurrects a broken
/// instance. A missing socket is a cleanly stopped instance whose data dir
/// is reused as-is; a live socket is left alone. Returns true when a dead
/// leftover was removed.
pub fn auto_clean_dead_instance(instance: &str) -> Result<bool, String> {
    let dir = apksim_run_dir().ok_or("HOME not set")?;
    auto_clean_dead_in(&dir, instance)
}

pub fn auto_clean_dead_in(dir: &Path, instance: &str) -> Result<bool, String> {
    crate::control::validate_instance(instance)?;
    let path = dir.join(instance);
    match std::fs::symlink_metadata(&path) {
        Ok(_) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("检查实例 {instance} 目录失败：{e}")),
    }
    match probe_socket(&path.join("control.sock")) {
        SocketStatus::DeadRefused => {
            remove_stale_in(dir, instance)?;
            Ok(true)
        }
        SocketStatus::Alive | SocketStatus::Missing => Ok(false),
        other => Err(socket_error_message(instance, other, None)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_dir_is_empty_not_error() {
        assert!(discover_in(Path::new("/nonexistent-apksim-run")).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn discovers_live_dead_invalid_and_missing_states() {
        use std::os::unix::net::UnixListener;
        let base = std::env::temp_dir().join(format!("dsd-disc-{}", std::process::id()));
        let live_dir = base.join("inst-live");
        let dead_dir = base.join("inst-dead");
        let invalid_dir = base.join("inst-invalid");
        let empty_dir = base.join("inst-empty");
        for d in [&live_dir, &dead_dir, &invalid_dir, &empty_dir] {
            std::fs::create_dir_all(d).unwrap();
        }
        let _listener = UnixListener::bind(live_dir.join("control.sock")).unwrap();
        {
            let _dead_listener = UnixListener::bind(dead_dir.join("control.sock")).unwrap();
        }
        std::fs::write(invalid_dir.join("control.sock"), b"fake").unwrap();

        let found = discover_in(&base);
        assert_eq!(found.len(), 4);
        assert_eq!(found[0].id, "inst-live");
        assert_eq!(found[0].status, InstanceStatus::Running);
        assert!(found[0].has_control_socket);

        let inv = found.iter().find(|i| i.id == "inst-invalid").unwrap();
        assert_eq!(inv.status, InstanceStatus::InvalidSocketFile);
        assert!(!inv.has_control_socket);

        let dead = found.iter().find(|i| i.id == "inst-dead").unwrap();
        assert_eq!(dead.status, InstanceStatus::StoppedDeadSocket);
        assert!(!dead.has_control_socket);

        let empty = found.iter().find(|i| i.id == "inst-empty").unwrap();
        assert_eq!(empty.status, InstanceStatus::StoppedMissingSocket);
        assert!(!empty.has_control_socket);

        std::fs::remove_dir_all(&base).ok();
    }

    #[cfg(unix)]
    #[test]
    fn stale_cleanup_allows_dead_socket_refuses_live_and_symlink() {
        use std::os::unix::fs::symlink;
        use std::os::unix::net::UnixListener;
        let base = std::env::temp_dir().join(format!("dsd-stale-{}", std::process::id()));
        let outside = std::env::temp_dir().join(format!("dsd-outside-{}", std::process::id()));
        let running = base.join("inst-run");
        let dead = base.join("inst-dead");
        let empty = base.join("inst-empty");
        let fake_sock = base.join("inst-fake");
        for d in [&running, &dead, &empty, &fake_sock, &outside] {
            std::fs::create_dir_all(d).unwrap();
        }
        let _live = UnixListener::bind(running.join("control.sock")).unwrap();
        {
            let _gone = UnixListener::bind(dead.join("control.sock")).unwrap();
        }
        std::fs::write(fake_sock.join("control.sock"), b"not-a-sock").unwrap();
        symlink(&outside, base.join("inst-link")).unwrap();

        assert!(remove_stale_in(&base, "inst-run").is_err());
        assert!(running.is_dir());

        assert!(remove_stale_in(&base, "inst-fake").is_err());
        assert!(fake_sock.is_dir());

        assert!(remove_stale_in(&base, "inst-link").is_err());
        assert!(outside.is_dir());

        assert!(remove_stale_in(&base, "inst-dead").is_ok());
        assert!(!dead.exists());

        assert!(remove_stale_in(&base, "inst-empty").is_ok());
        assert!(!empty.exists());

        assert!(remove_stale_in(&base, "../evil").is_err());
        std::fs::remove_dir_all(&base).ok();
        std::fs::remove_dir_all(&outside).ok();
    }

    #[cfg(unix)]
    #[test]
    fn auto_clean_removes_only_dead_socket_leftovers() {
        use std::os::unix::net::UnixListener;
        let base = std::env::temp_dir().join(format!("dsd-autoclean-{}", std::process::id()));
        let dead = base.join("inst-dead");
        let live = base.join("inst-live");
        let empty = base.join("inst-empty");
        let fake = base.join("inst-fake");
        for d in [&dead, &live, &empty, &fake] {
            std::fs::create_dir_all(d).unwrap();
        }
        {
            let _gone = UnixListener::bind(dead.join("control.sock")).unwrap();
        }
        let _live = UnixListener::bind(live.join("control.sock")).unwrap();
        std::fs::write(fake.join("control.sock"), b"not-a-sock").unwrap();

        // Dead socket: removed so a relaunch starts clean, no manual step.
        assert_eq!(auto_clean_dead_in(&base, "inst-dead"), Ok(true));
        assert!(!dead.exists());
        // Live and cleanly-stopped (missing socket) dirs are preserved.
        assert_eq!(auto_clean_dead_in(&base, "inst-live"), Ok(false));
        assert!(live.is_dir());
        assert_eq!(auto_clean_dead_in(&base, "inst-empty"), Ok(false));
        assert!(empty.is_dir());
        // No leftover at all: nothing to do, not an error.
        assert_eq!(auto_clean_dead_in(&base, "inst-absent"), Ok(false));
        // Invalid socket file is surfaced, never silently deleted.
        assert!(auto_clean_dead_in(&base, "inst-fake").is_err());
        assert!(fake.is_dir());
        assert!(auto_clean_dead_in(&base, "../evil").is_err());

        std::fs::remove_dir_all(&base).ok();
    }
}
