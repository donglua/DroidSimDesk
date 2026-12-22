
//! Launch orchestration: `android apksim -- adbd` + Safe-ADB install/start.
//! droidsim is hidden behind ANDROID_CLI_APKSIM=1 in Google's Android CLI.
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub fn find_tool(name: &str) -> Option<String> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
        .map(|p| p.to_string_lossy().into_owned())
}
/// Package name via aapt2/aapt/apkanalyzer when available.
pub fn apk_package(apk: &str) -> Option<String> {
    for (tool, args) in [("aapt2", vec!["dump","packagename"]), ("aapt", vec!["dump","packagename"]),
                         ("apkanalyzer", vec!["manifest","application-id"])] {
        if let Some(bin) = find_tool(tool) {
            if let Ok(out) = Command::new(bin).args(&args).arg(apk).output() {
                if out.status.success() {
                    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !s.is_empty() { return Some(s); }
                }
            }
        }
    }
    None
}
pub struct Launched { pub child: Child, pub instance: String, pub port: u16 }
pub fn spawn_adbd(instance: &str, port: u16) -> Result<Launched, String> {
    crate::control::validate_instance(instance)?;
    let android = find_tool("android").ok_or(
        "未找到 Android CLI（android）。安装：brew install --cask android-cli（macOS）")?;
    let child = Command::new(android)
        .args(["--no-metrics","apksim","--","adbd","--headless","--port",&port.to_string(),
               "--instance",instance])
        .env("ANDROID_CLI_APKSIM","1").env("ADB_MDNS","0").env("ADB_MDNS_OPENSCREEN","0")
        .stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().map_err(|e| format!("spawn apksim: {e}"))?;
    Ok(Launched { child, instance: instance.to_string(), port })
}
fn adb(port: u16, args: &[&str]) -> Result<String, String> {
    let bin = find_tool("adb").ok_or("未找到 adb")?;
    let full = crate::safe_adb::validate_adb_args(port, args).map_err(|r| r.reason)?;
    let out = Command::new(bin).args(&full).output().map_err(|e| e.to_string())?;
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    if out.status.success() { Ok(text.trim().to_string()) } else { Err(text.trim().to_string()) }
}
pub fn wait_adb(port: u16, secs: u64) -> Result<(), String> {
    let bin = find_tool("adb").ok_or("未找到 adb")?;
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        let _ = Command::new(&bin).args(["connect",&format!("127.0.0.1:{port}")]).output();
        if let Ok(s) = adb(port, &["shell","getprop","ro.droidsim"]) {
            if s.trim() == "1" { return Ok(()); }
        }
        if Instant::now() > deadline { return Err("等待 droidsim adbd 超时（首次运行要下载约 600MB 运行时包）".into()); }
        std::thread::sleep(Duration::from_millis(500));
    }
}
/// Install (stopping a running app first via socket to dodge the ~30s adb
/// force-stop stall) and launch the launcher activity.
pub fn install_and_launch(port: u16, instance: &str, apk: &str, package: &str) -> Result<String, String> {
    if !Path::new(apk).is_file() { return Err(format!("APK 不存在：{apk}")); }
    let _ = crate::control::control(instance, &format!("am force-stop {package}"));
    let installed = adb(port, &["install","-r",apk])?;
    // Resolve launcher activity; fall back to monkey-style MAIN intent start.
    let resolved = adb(port, &["shell","cmd","package","resolve-activity","--brief",
        "-a","android.intent.action.MAIN","-c","android.intent.category.LAUNCHER",package])
        .unwrap_or_default();
    let component = resolved.lines().last().unwrap_or("").trim().to_string();
    let started = if component.contains('/') {
        adb(port, &["shell","am","start","-W","-n",&component])?
    } else {
        adb(port, &["shell","am","start","-W","-a","android.intent.action.MAIN",
                    "-c","android.intent.category.LAUNCHER","-p",package])?
    };
    Ok(format!("{installed}\n{started}"))
}
#[cfg(test)]
mod tests {
    #[test] fn missing_apk_errors() {
        assert!(super::install_and_launch(15555,"x","/nonexistent.apk","a.b").is_err());
    }
}
