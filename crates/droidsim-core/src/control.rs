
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
/// Parse the reply header without allocating: returns (payload offset, len).
fn reply_header(buf: &[u8]) -> Result<(usize, usize), String> {
    let nl = buf.iter().position(|&b| b == b'\n').ok_or("reply has no header")?;
    let head = buf[..nl].trim_ascii();
    if let Some(msg) = head.strip_prefix(b"ERR") {
        return Err(String::from_utf8_lossy(msg.trim_ascii()).into_owned());
    }
    let digits = head.strip_prefix(b"OK").ok_or("bad reply header")?.trim_ascii();
    if digits.is_empty() || !digits.iter().all(|b| b.is_ascii_digit()) {
        return Err("bad reply length".into());
    }
    let mut len: usize = 0;
    for &b in digits {
        len = len.checked_mul(10).and_then(|n| n.checked_add((b - b'0') as usize))
            .ok_or("bad reply length")?;
    }
    let payload_len = buf.len() - (nl + 1);
    if payload_len < len {
        return Err(format!("short reply: {payload_len} of {len} bytes"));
    }
    Ok((nl + 1, len))
}
pub fn parse_reply(buf: &[u8]) -> Result<Vec<u8>, String> {
    let (off, len) = reply_header(buf)?;
    Ok(buf[off..off + len].to_vec())
}
/// Strip the header in place, reusing the read buffer's allocation instead of
/// copying the (potentially multi-megabyte screenshot) payload into a new Vec.
pub fn parse_reply_in_place(mut buf: Vec<u8>) -> Result<Vec<u8>, String> {
    let (off, len) = reply_header(&buf)?;
    buf.drain(..off);
    buf.truncate(len);
    Ok(buf)
}
/// User-facing message for a missing/dead control socket. The raw OS error
/// ("connect .../control.sock: No such file or directory (os error 2)") tells
/// the user nothing actionable; a leftover run dir with no socket simply
/// means the instance is not running.
pub fn not_running_error(instance: &str) -> String {
    format!("实例 {instance} 未运行：先在左侧填 APK 路径点「安装并运行」，或清理残留实例目录")
}

#[cfg(unix)]
pub fn control(instance: &str, cmd: &str) -> Result<Vec<u8>, String> {
    validate_command(cmd)?;
    let path = socket_path(instance)?;
    if !path.exists() {
        return Err(not_running_error(instance));
    }
    let mut s = UnixStream::connect(&path).map_err(|e| {
        // Socket file present but nobody listening (stale file after a crash)
        // is the same user-visible state: instance not running.
        if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused) {
            not_running_error(instance)
        } else {
            format!("连接实例 {instance} 失败：{e}")
        }
    })?;
    let timeout = if cmd.starts_with("screenshot") || cmd.starts_with("dump-views") { 5 } else { 2 };
    s.set_read_timeout(Some(Duration::from_secs(timeout))).ok();
    s.set_write_timeout(Some(Duration::from_secs(2))).ok();
    s.write_all(format!("{cmd}\n").as_bytes()).map_err(|e| e.to_string())?;
    s.shutdown(std::net::Shutdown::Write).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    parse_reply_in_place(buf)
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
    // One preallocated output buffer; full 3-byte groups go through
    // as_chunks so the hot loop needs no per-byte bounds/Option checks.
    let mut out = vec![0u8; data.len().div_ceil(3) * 4];
    let (chunks, rem) = data.as_chunks::<3>();
    let (dst, _) = out.as_chunks_mut::<4>();
    for (c, o) in chunks.iter().zip(dst.iter_mut()) {
        let n = ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32;
        o[0] = B64[(n >> 18) as usize & 63];
        o[1] = B64[(n >> 12) as usize & 63];
        o[2] = B64[(n >> 6) as usize & 63];
        o[3] = B64[n as usize & 63];
    }
    if !rem.is_empty() {
        let o = &mut dst[chunks.len()];
        let n = ((rem[0] as u32) << 16)
            | ((*rem.get(1).unwrap_or(&0) as u32) << 8);
        o[0] = B64[(n >> 18) as usize & 63];
        o[1] = B64[(n >> 12) as usize & 63];
        o[2] = if rem.len() > 1 { B64[(n >> 6) as usize & 63] } else { b'=' };
        o[3] = b'=';
    }
    // SAFETY of unwrap: every byte written is ASCII from B64 or '='.
    String::from_utf8(out).unwrap()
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
    #[test] fn not_running_message_is_actionable_not_raw_os_error() {
        let msg = not_running_error("cn.example.app");
        assert!(msg.contains("未运行"));
        assert!(!msg.contains("os error"));
        assert!(!msg.contains("control.sock"));
    }
    #[test] fn b64() { assert_eq!(base64(b"hello"), "aGVsbG8="); assert_eq!(base64(b""), ""); }
    #[test] fn b64_all_remainders() {
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foob"), "Zm9vYg==");
        assert_eq!(base64(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xff, 0xfe, 0xfd]), "//79");
    }
    #[test] fn reply_in_place() {
        assert_eq!(parse_reply_in_place(b"OK 5\npong\nextra".to_vec()).unwrap(), b"pong\n");
        assert_eq!(parse_reply_in_place(b"OK 0\n".to_vec()).unwrap(), b"");
        assert_eq!(parse_reply_in_place(b"ERR nope\n".to_vec()).unwrap_err(), "nope");
        assert!(parse_reply_in_place(b"OK 9\nshort".to_vec()).is_err());
        assert!(parse_reply(b"OK x\nabc").is_err());
        assert!(parse_reply(b"WHAT 1\na").is_err());
    }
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
