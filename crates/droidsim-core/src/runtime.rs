
//! Launch orchestration: `android apksim -- adbd` + Safe-ADB install/start.
//! droidsim is hidden behind ANDROID_CLI_APKSIM=1 in Google's Android CLI.
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Shared lookup: PATH plus well-known install locations, so a GUI launch
/// with a minimal PATH still finds the Android CLI / adb / aapt2.
pub use crate::env_probe::find_tool;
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
/// Parse `cmd package resolve-activity --brief` output into a component.
/// Brief output is a priority line plus `pkg/activity`; no match prints
/// `No activity found`. Only accept a component for the expected package,
/// so a stray line can never launch some other app.
pub fn parse_resolve_component(output: &str, package: &str) -> Option<String> {
    output.lines().map(str::trim).find_map(|line| {
        let (pkg, activity) = line.split_once('/')?;
        if pkg == package && !activity.is_empty() && !activity.contains(char::is_whitespace) {
            Some(line.to_string())
        } else { None }
    })
}
/// `adb install` and `am start` print failures to stdout and may still exit
/// 0, so exit status alone cannot decide success; inspect the text.
pub fn check_install_output(output: &str) -> Result<(), String> {
    let mut has_success = false;
    let mut has_failure = false;
    for raw in output.lines() {
        let line = raw.trim();
        let tail = line
            .strip_prefix("Performing Streamed Install")
            .map(str::trim_start)
            .unwrap_or(line);
        if line.starts_with("Failure") || line.starts_with("Error:")
            || tail.starts_with("Failure") || tail.starts_with("Error:")
        {
            has_failure = true;
        } else if tail == "Success" || tail.starts_with("Success:") {
            has_success = true;
        }
    }
    if has_success && !has_failure { return Ok(()); }
    Err(map_install_failure(output))
}
fn map_install_failure(output: &str) -> String {
    let hint = if output.contains("NO_MATCHING_ABIS") {
        "APK 的 native 库架构与 apksim 运行时不匹配（常见于只有 arm 库的包）"
    } else if output.contains("OLDER_SDK") {
        "APK 的 minSdk 高于 apksim 运行时版本"
    } else if output.contains("UPDATE_INCOMPATIBLE") || output.contains("INCONSISTENT_CERTIFICATES") {
        "与实例里已装的同包名应用签名不一致，先停止实例清理后重装"
    } else if output.contains("VERSION_DOWNGRADE") {
        "APK 版本比实例里已装的低，不允许降级覆盖"
    } else if output.contains("INSUFFICIENT_STORAGE") {
        "实例存储空间不足"
    } else if output.contains("MISSING_SPLIT") || output.contains("INVALID_APK") || output.contains("PARSE_FAILED") {
        "APK 不完整或不是可直接安装的单包（split 包需合并后再装）"
    } else if output.contains("INSTALL_FAILED_TEST_ONLY") {
        "这是 testOnly 的测试包，普通安装被拒绝，需用带 -t 的方式安装或换正式包"
    } else if output.contains("USER_RESTRICTED") {
        "当前用户被限制安装应用（多用户/受限配置），请换主用户或解除限制后重试"
    } else if output.contains("SHARED_USER_INCOMPATIBLE") {
        "APK 的 sharedUserId 与已装应用不兼容，先卸载冲突应用或换包"
    } else if output.contains("CONFLICTING_PROVIDER") {
        "APK 的 ContentProvider authority 与已装应用冲突，先卸载冲突应用或换包"
    } else { "安装未成功" };
    format!("APK 安装失败：{hint}。原始输出：{}", output.trim())
}
/// Failure marker in `am start` / `monkey` output, if any. Empty output is
/// NOT a failure: a normal apksim start can be silent.
pub fn launch_output_error(output: &str) -> Option<String> {
    let failed = output.contains("Error:") || output.contains("unable to resolve Intent")
        || output.contains("Exception occurred") || output.contains("does not exist")
        || output.contains("No activities found to run") || output.contains("monkey aborted")
        || output.contains("SecurityException") || output.contains("Permission Denial")
        || output.contains("Status: timeout") || output.contains("Unknown command");
    failed.then(|| output.trim().to_string())
}
/// `pm path` itself unavailable in this runtime (unknown command / no pm),
/// as opposed to the device being offline or unauthorized. Only the former
/// may skip the registration check; anything else is a real connection
/// problem and must surface instead of degrading into "no entry found".
pub fn pm_path_unavailable(error: &str) -> bool {
    let e = error.to_ascii_lowercase();
    e.contains("unknown command") || e.contains("pm: not found")
        || e.contains("pm: inaccessible or not found")
}
/// MAIN-only fallback component after the LAUNCHER attempt did not start.
/// Runs whether or not a LAUNCHER component resolved (its start may have
/// failed); skipped only when it resolves to the very component that just
/// failed, to avoid a duplicate attempt.
pub fn main_only_fallback<'a>(launcher: Option<&str>, main_only: Option<&'a str>) -> Option<&'a str> {
    main_only.filter(|c| Some(*c) != launcher)
}
fn resolve_component(port: u16, package: &str, launcher: bool) -> Option<String> {
    let mut args = vec!["shell","cmd","package","resolve-activity","--brief",
        "-a","android.intent.action.MAIN"];
    if launcher { args.extend(["-c","android.intent.category.LAUNCHER"]); }
    args.push(package);
    let out = adb(port, &args).ok()?;
    parse_resolve_component(&out, package)
}
fn try_start(port: u16, args: &[&str]) -> Result<String, String> {
    let out = adb(port, args)?;
    match launch_output_error(&out) { Some(e) => Err(e), None => Ok(out) }
}
/// Install (stopping a running app first via socket to dodge the ~30s adb
/// force-stop stall) and launch the launcher activity. This is the single
/// install/start path: first launch, hot reinstall and restart of a live
/// instance all go through here.
pub fn install_and_launch(port: u16, instance: &str, apk: &str, package: &str) -> Result<String, String> {
    if !Path::new(apk).is_file() { return Err(format!("APK 不存在：{apk}")); }
    let _ = crate::control::control(instance, &format!("am force-stop {package}"));
    let installed = adb(port, &["install","-r",apk])
        .map_err(|e| map_install_failure(&e))?;
    check_install_output(&installed)?;
    // Confirm the package actually registered; an empty `pm path` means the
    // install did not take effect, and starting would only fail later with
    // a raw "unable to resolve Intent". Only pm itself being unavailable
    // (unknown command in some runtimes) may skip this check; a connection
    // error (device offline/unauthorized) is fatal, otherwise resolve would
    // run against a dead instance and misreport "no entry found".
    for attempt in 0..5 {
        match adb(port, &["shell","pm","path",package]) {
            Ok(p) if p.contains("package:") => break,
            Ok(_) if attempt == 4 => return Err(format!(
                "APK 显示安装成功，但实例里查不到包 {package}，安装未生效；请确认包名与 APK 一致，或停止实例后重试")),
            Ok(_) => std::thread::sleep(Duration::from_millis(400)),
            Err(e) if pm_path_unavailable(&e) => break,
            Err(e) if attempt == 4 => return Err(format!(
                "实例连接异常，无法确认包 {package} 是否安装成功，请确认实例仍在运行后重试。原始输出：{}", e.trim())),
            Err(_) => std::thread::sleep(Duration::from_millis(400)),
        }
    }
    // Ordered launch attempts, each checked by output text. Registration can
    // lag install by a beat, so resolve gets a few tries before fallbacks.
    let mut component = None;
    for attempt in 0..4 {
        component = resolve_component(port, package, true);
        if component.is_some() || attempt == 3 { break; }
        std::thread::sleep(Duration::from_millis(400));
    }
    let mut failures: Vec<String> = Vec::new();
    let mut attempt = |args: &[&str]| -> Option<String> {
        match try_start(port, args) {
            Ok(out) => Some(out),
            Err(e) => { failures.push(e); None }
        }
    };
    if let Some(c) = &component {
        if let Some(out) = attempt(&["shell","am","start","-W","-n",c]) {
            return Ok(format!("{installed}\n{out}"));
        }
    }
    // No LAUNCHER category, alias not resolved, or the LAUNCHER component
    // failed to start: a MAIN-only entry is still the app's front door.
    let main_only = resolve_component(port, package, false);
    if let Some(c) = main_only_fallback(component.as_deref(), main_only.as_deref()) {
        if let Some(out) = attempt(&["shell","am","start","-W","-n",c]) {
            return Ok(format!("{installed}\n{out}"));
        }
    }
    // Intent start covers runtimes where `cmd package` is unavailable but
    // PackageManager itself resolves fine; monkey is the last resort.
    if let Some(out) = attempt(&["shell","am","start","-W","-a","android.intent.action.MAIN",
            "-c","android.intent.category.LAUNCHER","-p",package]) {
        return Ok(format!("{installed}\n{out}"));
    }
    if let Some(out) = attempt(&["shell","monkey","-p",package,
            "-c","android.intent.category.LAUNCHER","1"]) {
        if out.contains("Events injected") {
            return Ok(format!("{installed}\n{out}"));
        }
        failures.push(out);
    }
    Err(format!(
        "APK 已安装，但找不到可启动的入口（{package} 没有可解析的 MAIN/LAUNCHER activity）：\
         可能该包没有桌面入口、launcher 是被禁用的 activity-alias，或 apksim 的 PackageManager 解析与真机不同。\
         请确认这是可直接打开的完整 APK 后重试。原始输出：{}",
        failures.join(" | ")))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn missing_apk_errors() {
        assert!(install_and_launch(15555,"x","/nonexistent.apk","a.b").is_err());
    }
    #[test] fn parses_brief_resolve() {
        let out = "priority=0 preferredOrder=0 match=0x108000 specificIndex=-1 isDefault=true\ncn.jingzhuan.stock/.MainActivity";
        assert_eq!(parse_resolve_component(out, "cn.jingzhuan.stock").as_deref(),
                   Some("cn.jingzhuan.stock/.MainActivity"));
    }
    #[test] fn rejects_no_activity_and_other_package() {
        assert_eq!(parse_resolve_component("No activity found", "a.b"), None);
        assert_eq!(parse_resolve_component("com.other/.Main", "a.b"), None);
        assert_eq!(parse_resolve_component("", "a.b"), None);
    }
    #[test] fn install_output_checked_by_text() {
        assert!(check_install_output("Performing Streamed Install\nSuccess").is_ok());
        assert!(check_install_output("Performing Streamed Install\nSuccess: cn.jingzhuan.stock uid=10000 versionCode=70110000 path=/data/app/cn.jingzhuan.stock-abc/base.apk").is_ok());
        assert!(check_install_output("Performing Streamed Install Success: cn.jingzhuan.stock uid=10000 versionCode=70110000 path=/data/app/cn.jingzhuan.stock-abc/base.apk").is_ok());
        assert!(check_install_output("Performing Streamed Install Success").is_ok());
        let e = check_install_output("Failure [INSTALL_FAILED_NO_MATCHING_ABIS: Failed to extract native libraries]").unwrap_err();
        assert!(e.contains("架构"), "{e}");
        assert!(check_install_output("Performing Streamed Install Failure [INSTALL_FAILED_VERSION_DOWNGRADE]").is_err());
        assert!(check_install_output("Error: failed to parse APK").is_err());
        assert!(check_install_output("Not Success").is_err());
        assert!(check_install_output("Success rate: 0%").is_err());
        assert!(check_install_output("Success: partial\nFailure [INSTALL_FAILED_ABORTED]").is_err());
        assert!(check_install_output("Error: aborted\nSuccess: partial").is_err());
        assert!(check_install_output("").is_err());
    }
    #[test] fn am_start_error_detected_despite_exit_zero() {
        let out = "Error: Activity not started, unable to resolve Intent { act=android.intent.action.MAIN cat=[android.intent.category.LAUNCHER] pkg=cn.jingzhuan.stock }";
        assert!(launch_output_error(out).is_some());
        assert!(launch_output_error("Status: ok\nComplete").is_none());
        assert!(launch_output_error("** No activities found to run, monkey aborted.").is_some());
        // Silent empty output is a normal apksim start, not a failure.
        assert!(launch_output_error("").is_none());
    }
    #[test] fn am_start_explicit_failure_markers() {
        for out in [
            "java.lang.SecurityException: Permission Denial: starting Intent",
            "Permission Denial: not allowed to send broadcast",
            "Status: timeout",
            "Unknown command: start",
        ] { assert!(launch_output_error(out).is_some(), "{out}"); }
    }
    #[test] fn pm_path_offline_is_not_unavailable() {
        assert!(!pm_path_unavailable("error: device offline"));
        assert!(!pm_path_unavailable("error: device unauthorized"));
        assert!(!pm_path_unavailable("error: no devices/emulators found"));
        assert!(pm_path_unavailable("Unknown command: path"));
        assert!(pm_path_unavailable("/system/bin/sh: pm: not found"));
    }
    #[test] fn main_only_fallback_after_launcher_failure() {
        // LAUNCHER resolved but failed to start: still try MAIN-only.
        assert_eq!(main_only_fallback(Some("a.b/.Launcher"), Some("a.b/.Main")),
                   Some("a.b/.Main"));
        // No LAUNCHER at all: same fallback.
        assert_eq!(main_only_fallback(None, Some("a.b/.Main")), Some("a.b/.Main"));
        // Same component already failed: no duplicate attempt.
        assert_eq!(main_only_fallback(Some("a.b/.Main"), Some("a.b/.Main")), None);
        assert_eq!(main_only_fallback(Some("a.b/.Launcher"), None), None);
    }
    #[test] fn install_failure_extra_mappings() {
        for (code, hint) in [
            ("INSTALL_FAILED_TEST_ONLY", "testOnly"),
            ("INSTALL_FAILED_USER_RESTRICTED", "限制安装"),
            ("INSTALL_FAILED_SHARED_USER_INCOMPATIBLE", "sharedUserId"),
            ("INSTALL_FAILED_CONFLICTING_PROVIDER", "authority"),
        ] {
            let e = check_install_output(&format!("Failure [{code}]")).unwrap_err();
            assert!(e.contains(hint), "{code}: {e}");
        }
    }
}
