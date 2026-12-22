//! Safe-ADB guard: every adb invocation is pinned to one instance endpoint
//! (`-s 127.0.0.1:{port}`) and composite/destructive shell forms are rejected.
//! Running-state adb operations can stall ~30s upstream, so callers must go
//! through the control socket first for stop/quit (see docs/PLAN.md).

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AdbRejection {
    pub reason: String,
}

const DENIED_SUBCOMMANDS: &[&str] = &["root", "remount", "reboot", "sideload", "emu"];
const SHELL_METACHARS: &[char] = &[';', '&', '|', '>', '<', '`', '$', '\n'];

pub fn validate_adb_args(port: u16, args: &[&str]) -> Result<Vec<String>, AdbRejection> {
    if args.is_empty() {
        return Err(AdbRejection { reason: "empty adb command".into() });
    }
    if DENIED_SUBCOMMANDS.contains(&args[0]) {
        return Err(AdbRejection {
            reason: format!("adb {} is not allowed from DroidSimDesk", args[0]),
        });
    }
    for arg in args {
        if arg.chars().any(|c| SHELL_METACHARS.contains(&c)) {
            return Err(AdbRejection {
                reason: format!("shell metacharacters are not allowed: {arg}"),
            });
        }
        if *arg == "-s" || *arg == "--serial" {
            return Err(AdbRejection {
                reason: "endpoint is pinned by DroidSimDesk; do not pass -s".into(),
            });
        }
    }
    let mut out = vec!["-s".to_string(), format!("127.0.0.1:{port}")];
    out.extend(args.iter().map(|s| s.to_string()));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_endpoint() {
        let v = validate_adb_args(15555, &["shell", "am", "start", "-n", "a/.Main"]).unwrap();
        assert_eq!(v[0], "-s");
        assert_eq!(v[1], "127.0.0.1:15555");
    }

    #[test]
    fn rejects_composite_shell() {
        assert!(validate_adb_args(15555, &["shell", "ls; rm -rf /"]).is_err());
        assert!(validate_adb_args(15555, &["shell", "echo $(id)"]).is_err());
    }

    #[test]
    fn rejects_dangerous_and_serial_override() {
        assert!(validate_adb_args(15555, &["reboot"]).is_err());
        assert!(validate_adb_args(15555, &["-s", "emulator-5554", "shell"]).is_err());
    }
}
