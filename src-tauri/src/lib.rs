
use droidsim_core::{discover_instances, probe_environment, DiscoveredInstance, EnvReport};
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Default)]
struct AppState {
    log: Mutex<Vec<String>>,
    children: Mutex<HashMap<String, std::process::Child>>,
}
impl AppState {
    fn log(&self, msg: impl Into<String>) {
        if let Ok(mut l) = self.log.lock() {
            l.push(msg.into());
            let excess = l.len().saturating_sub(500); if excess>0 { l.drain(..excess); }
        }
    }
}
#[tauri::command] fn env_report() -> EnvReport { probe_environment() }
#[tauri::command] fn list_instances() -> Vec<DiscoveredInstance> { discover_instances() }
#[tauri::command] fn app_log(state: tauri::State<'_, AppState>) -> Vec<String> {
    state.log.lock().map(|l| l.clone()).unwrap_or_default()
}
#[tauri::command]
fn control(instance: String, command: String) -> Result<String, String> {
    droidsim_core::control::control_text(&instance, &command)
}
#[tauri::command]
fn screenshot(instance: String) -> Result<String, String> {
    let png = droidsim_core::control::control(&instance, "screenshot")?;
    Ok(format!("data:image/png;base64,{}", droidsim_core::control::base64(&png)))
}
#[tauri::command]
async fn launch_apk(state: tauri::State<'_, AppState>, apk: String, instance: String,
                    port: u16, package: Option<String>) -> Result<String, String> {
    let pkg = package.filter(|p| !p.trim().is_empty())
        .or_else(|| droidsim_core::runtime::apk_package(&apk))
        .ok_or("无法识别包名：请填包名，或安装 aapt2 后重试")?;
    // Reuse a live instance if its socket answers; otherwise spawn adbd.
    if droidsim_core::control::control_text(&instance, "ping").is_err() {
        let already = state.children.lock().map(|c| c.contains_key(&instance)).unwrap_or(false);
        if !already {
            let launched = droidsim_core::runtime::spawn_adbd(&instance, port)?;
            state.children.lock().map_err(|_| "state poisoned")?
                .insert(instance.clone(), launched.child);
            state.log(format!("已启动 apksim adbd 实例 {instance}（端口 {port}）"));
        }
        droidsim_core::runtime::wait_adb(port, 180)?;
    }
    let out = droidsim_core::runtime::install_and_launch(port, &instance, &apk, &pkg)?;
    state.log(format!("已安装并启动 {pkg}"));
    Ok(out)
}
#[tauri::command]
fn stop_instance(state: tauri::State<'_, AppState>, instance: String) -> Result<String, String> {
    let _ = droidsim_core::control::control_text(&instance, "quit");
    if let Ok(mut c) = state.children.lock() {
        if let Some(mut child) = c.remove(&instance) { let _ = child.kill(); let _ = child.wait(); }
    }
    state.log(format!("已停止实例 {instance}"));
    Ok("stopped".into())
}
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let state = AppState::default();
    state.log("DroidSimDesk started");
    tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![env_report, list_instances, app_log,
            control, screenshot, launch_apk, stop_instance])
        .run(tauri::generate_context!())
        .expect("error while running DroidSimDesk");
}
