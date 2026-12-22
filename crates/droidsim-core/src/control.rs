
//! droidsim control socket client.
//! Protocol (Android CLI 1.1.17205650, undocumented upstream): one command per
//! Unix-socket connection, `COMMAND ARGS\n`, half-close write, reply is
//! `OK <len>\n<payload>` or `ERR <message>\n`. Reference:
//! https://gist.github.com/tajchert/c7e45d3c9037e4a82995e634a4856766
use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::Duration;
#[cfg(unix)]
use std::os::unix::net::UnixStream;

pub fn socket_path(instance: &str) -> Result<PathBuf, String> {
    validate_instance(instance)?;
    let home = std::env::var_os("HOME").ok_or("HOME not set")?;
    Ok(PathBuf::from(home).join(".apksim/run").join(instance).join("control.sock"))
}
pub fn validate_instance(instance: &str) -> Result<(), String> {
    if instance.is_empty() || instance.len() > 64
        || !instance.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-'|'_'|'.'))
        || instance.starts_with('.') {
        return Err(format!("invalid instance name: {instance}"));
    }
    Ok(())
}
/// Allowlisted control commands. Anything else is rejected before the socket.
pub fn validate_command(cmd: &str) -> Result<(), String> {
    if cmd.contains(['\n','\r']) { return Err("command must be one line".into()); }
    let head = cmd.split_whitespace().next().unwrap_or("");
    const OK: &[&str] = &["ping","help","dump-views","windows","display","screenshot","layers",
        "input","back","rotate","resize","night","location","sensor","am","quit","logcat","dumpsys"];
    if OK.contains(&head) { Ok(()) } else { Err(format!("control command not allowed: {head}")) }
}
pub fn parse_reply(buf: &[u8]) -> Result<Vec<u8>, String> {
    let nl = buf.iter().position(|&b| b == b'\n').ok_or("reply has no header")?;
    let head = String::from_utf8_lossy(&buf[..nl]).trim().to_string();
    if let Some(msg) = head.strip_prefix("ERR") { return Err(msg.trim().to_string()); }
    let len: usize = head.strip_prefix("OK").ok_or("bad reply header")?
        .trim().parse().map_err(|_| "bad reply length")?;
    let payload = &buf[nl+1..];
    if payload.len() < len { return Err(format!("short reply: {} of {len} bytes", payload.len())); }
    Ok(payload[..len].to_vec())
}
#[cfg(unix)]
pub fn control(instance: &str, cmd: &str) -> Result<Vec<u8>, String> {
    validate_command(cmd)?;
    let path = socket_path(instance)?;
    let mut s = UnixStream::connect(&path)
        .map_err(|e| format!("connect {}: {e} (instance not running?)", path.display()))?;
    let timeout = if cmd.starts_with("screenshot") || cmd.starts_with("dump-views") { 5 } else { 2 };
    s.set_read_timeout(Some(Duration::from_secs(timeout))).ok();
    s.set_write_timeout(Some(Duration::from_secs(2))).ok();
    s.write_all(format!("{cmd}\n").as_bytes()).map_err(|e| e.to_string())?;
    s.shutdown(std::net::Shutdown::Write).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    parse_reply(&buf)
}
#[cfg(not(unix))]
pub fn control(_instance: &str, _cmd: &str) -> Result<Vec<u8>, String> {
    Err("control socket requires macOS/Linux".into())
}
pub fn control_text(instance: &str, cmd: &str) -> Result<String, String> {
    Ok(String::from_utf8_lossy(&control(instance, cmd)?).into_owned())
}
const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
pub fn base64(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3)*4);
    for c in data.chunks(3) {
        let n = ((c[0] as u32) << 16) | ((*c.get(1).unwrap_or(&0) as u32) << 8) | *c.get(2).unwrap_or(&0) as u32;
        out.push(B64[(n>>18) as usize & 63] as char);
        out.push(B64[(n>>12) as usize & 63] as char);
        out.push(if c.len()>1 { B64[(n>>6) as usize & 63] as char } else { '=' });
        out.push(if c.len()>2 { B64[n as usize & 63] as char } else { '=' });
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn reply_ok_and_err() {
        assert_eq!(parse_reply(b"OK 5\npong\n").unwrap(), b"pong\n");
        assert_eq!(parse_reply(b"ERR unknown command\n").unwrap_err(), "unknown command");
        assert!(parse_reply(b"OK 9\nshort").is_err());
    }
    #[test] fn command_allowlist() {
        assert!(validate_command("input tap 1 2").is_ok());
        assert!(validate_command("screenshot").is_ok());
        assert!(validate_command("rm -rf /").is_err());
        assert!(validate_command("ping\nquit").is_err());
        assert!(validate_instance("../evil").is_err());
        assert!(validate_instance("dev-1").is_ok());
    }
    #[test] fn b64() { assert_eq!(base64(b"hello"), "aGVsbG8="); assert_eq!(base64(b""), ""); }
    #[cfg(unix)]
    #[test] fn fake_socket_roundtrip() {
        use std::os::unix::net::UnixListener;
        let dir = std::env::temp_dir().join(format!("dsd-ctl-{}", std::process::id()));
        let inst = dir.join(".apksim/run/fake1");
        std::fs::create_dir_all(&inst).unwrap();
        let listener = UnixListener::bind(inst.join("control.sock")).unwrap();
        let srv = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut req = String::new();
            s.read_to_string(&mut req).unwrap();
            assert_eq!(req, "ping\n");
            s.write_all(b"OK 4\npong").unwrap();
        });
        std::env::set_var("HOME", &dir);
        assert_eq!(control_text("fake1", "ping").unwrap(), "pong");
        srv.join().unwrap();
        std::fs::remove_dir_all(&dir).ok();
    }
}
