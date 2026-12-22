use serde::Serialize;
use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize)]
pub struct ToolStatus {
    pub name: String,
    pub found: bool,
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EnvReport {
    pub os: String,
    pub arch: String,
    pub tools: Vec<ToolStatus>,
    pub discovered_instances: usize,
}

/// Directories searched for external tools, in priority order.
///
/// A GUI app launched from Finder/Dock inherits a minimal PATH
/// (`/usr/bin:/bin:/usr/sbin:/sbin`), so tools installed by the Android CLI
/// curl installer (`~/.local/bin`), Homebrew (`/opt/homebrew/bin`), or the
/// Android SDK are invisible to a PATH-only lookup even though they are
/// installed. Append those well-known locations so detection works with no
/// manual configuration.
pub fn search_dirs() -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let sdk = std::env::var_os("ANDROID_HOME")
        .or_else(|| std::env::var_os("ANDROID_SDK_ROOT"))
        .map(PathBuf::from);
    search_dirs_from(&path, home.as_deref(), sdk.as_deref())
}

fn search_dirs_from(
    path: &std::ffi::OsStr,
    home: Option<&std::path::Path>,
    sdk: Option<&std::path::Path>,
) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::split_paths(path).collect();
    if let Some(home) = home {
        dirs.push(home.join(".local").join("bin"));
        dirs.push(home.join("bin"));
        // Default Android SDK location on macOS / Linux.
        let default_sdk = if cfg!(target_os = "macos") {
            home.join("Library").join("Android").join("sdk")
        } else {
            home.join("Android").join("Sdk")
        };
        push_sdk_dirs(&mut dirs, &default_sdk);
    }
    if let Some(sdk) = sdk {
        push_sdk_dirs(&mut dirs, sdk);
    }
    dirs.push(PathBuf::from("/opt/homebrew/bin"));
    dirs.push(PathBuf::from("/usr/local/bin"));
    // Dedupe while keeping priority order.
    let mut seen = HashSet::new();
    dirs.retain(|d| seen.insert(d.clone()));
    dirs
}

fn push_sdk_dirs(dirs: &mut Vec<PathBuf>, sdk: &std::path::Path) {
    dirs.push(sdk.join("platform-tools")); // adb
    dirs.push(sdk.join("cmdline-tools").join("latest").join("bin"));
    // aapt2 lives under build-tools/<version>/; take the newest-looking one.
    if let Ok(entries) = std::fs::read_dir(sdk.join("build-tools")) {
        let mut versions: Vec<PathBuf> = entries
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        if let Some(latest) = versions.pop() {
            dirs.push(latest);
        }
    }
}

fn is_executable(p: &std::path::Path) -> bool {
    if !p.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p).map(|m| m.permissions().mode() & 0o111 != 0).unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn candidates(dir: &std::path::Path, name: &str) -> Vec<PathBuf> {
    let mut v = vec![dir.join(name)];
    if cfg!(windows) && !name.ends_with(".exe") {
        v.push(dir.join(format!("{name}.exe")));
    }
    v
}

/// Find one tool in the search dirs (PATH first, then well-known locations).
pub fn find_tool(name: &str) -> Option<String> {
    find_tool_in(name, &search_dirs())
}

fn find_tool_in(name: &str, dirs: &[PathBuf]) -> Option<String> {
    dirs.iter()
        .flat_map(|d| candidates(d, name))
        .find(|p| is_executable(p))
        .map(|p| p.to_string_lossy().into_owned())
}

/// Probe several tools in a single pass over the search dirs, stopping as
/// soon as every tool has been found (instead of rescanning PATH per tool).
fn probe_tools(names: &[&str], dirs: &[PathBuf]) -> Vec<ToolStatus> {
    let mut found: Vec<Option<String>> = vec![None; names.len()];
    let mut remaining = names.len();
    'outer: for dir in dirs {
        for (i, name) in names.iter().enumerate() {
            if found[i].is_some() {
                continue;
            }
            if let Some(p) = candidates(dir, name).into_iter().find(|p| is_executable(p)) {
                found[i] = Some(p.to_string_lossy().into_owned());
                remaining -= 1;
                if remaining == 0 {
                    break 'outer;
                }
            }
        }
    }
    names
        .iter()
        .zip(found)
        .map(|(name, path)| ToolStatus {
            name: name.to_string(),
            found: path.is_some(),
            path,
        })
        .collect()
}

pub fn probe_environment() -> EnvReport {
    EnvReport {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        tools: probe_tools(&["android", "adb", "aapt2"], &search_dirs()),
        discovered_instances: crate::discovery::discover_instances().len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_reports_platform_and_tools() {
        let r = probe_environment();
        assert!(!r.os.is_empty());
        assert_eq!(r.tools.len(), 3);
    }

    #[test]
    fn search_dirs_include_gui_fallbacks() {
        let home = PathBuf::from("/home/tester");
        let dirs = search_dirs_from(
            std::ffi::OsStr::new("/usr/bin:/bin"),
            Some(&home),
            None,
        );
        // PATH keeps priority; installer/Homebrew locations are appended.
        assert_eq!(dirs[0], PathBuf::from("/usr/bin"));
        assert!(dirs.contains(&home.join(".local").join("bin")));
        assert!(dirs.contains(&PathBuf::from("/opt/homebrew/bin")));
        assert!(dirs.contains(&PathBuf::from("/usr/local/bin")));
    }

    #[test]
    fn finds_tool_outside_path() {
        let base = std::env::temp_dir().join(format!("dsd-env-{}", std::process::id()));
        let bin = base.join(".local").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let tool = bin.join("android");
        std::fs::write(&tool, b"#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let dirs = search_dirs_from(std::ffi::OsStr::new("/usr/bin:/bin"), Some(&base), None);
        let found = find_tool_in("android", &dirs).expect("android in ~/.local/bin");
        assert!(found.ends_with(".local/bin/android"), "{found}");
        let tools = probe_tools(&["android", "adb"], &dirs);
        assert!(tools[0].found);
        assert!(!tools[1].found || tools[1].path.is_some());
        std::fs::remove_dir_all(&base).ok();
    }
}
