use serde::Serialize;
use std::path::PathBuf;

/// An instance directory found under ~/.apksim/run/{instance}/.
/// Presence of control.sock means the runtime claims to be up; the socket
/// protocol itself is probe item H2 and is not assumed here.
#[derive(Debug, Clone, Serialize)]
pub struct DiscoveredInstance {
    pub id: String,
    pub run_dir: String,
    pub has_control_socket: bool,
}

pub fn apksim_run_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".apksim").join("run"))
}

pub fn discover_instances() -> Vec<DiscoveredInstance> {
    let Some(dir) = apksim_run_dir() else { return Vec::new() };
    discover_in(&dir)
}

pub fn discover_in(dir: &std::path::Path) -> Vec<DiscoveredInstance> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<_> = entries
        .filter_map(|e| e.ok())
        // file_type comes from the dirent on most platforms: no extra stat,
        // and compute e.path() once instead of per field.
        .filter(|e| {
            e.file_type()
                .map(|t| t.is_dir() || (t.is_symlink() && e.path().is_dir()))
                .unwrap_or(false)
        })
        .map(|e| {
            let path = e.path();
            DiscoveredInstance {
                id: e.file_name().to_string_lossy().into_owned(),
                has_control_socket: path.join("control.sock").exists(),
                run_dir: path.to_string_lossy().into_owned(),
            }
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_dir_is_empty_not_error() {
        assert!(discover_in(std::path::Path::new("/nonexistent-apksim-run")).is_empty());
    }

    #[test]
    fn finds_instance_dirs_and_socket_flag() {
        let base = std::env::temp_dir().join(format!("dsd-disc-{}", std::process::id()));
        let inst = base.join("inst-a");
        std::fs::create_dir_all(&inst).unwrap();
        std::fs::write(inst.join("control.sock"), b"").unwrap();
        std::fs::create_dir_all(base.join("inst-b")).unwrap();
        let found = discover_in(&base);
        assert_eq!(found.len(), 2);
        assert!(found[0].has_control_socket);
        assert!(!found[1].has_control_socket);
        std::fs::remove_dir_all(&base).ok();
    }
}
