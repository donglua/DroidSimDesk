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
            let excess = l.len().saturating_sub(500);
            if excess > 0 {
                l.drain(..excess);
            }
        }
    }
}

/// Run blocking work (filesystem probe, socket I/O, adb subprocesses) on the
/// blocking pool so it never stalls the main thread / WebView at startup or
/// during the periodic refresh.
async fn blocking<T, F>(f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| format!("background task failed: {e}"))?
}

#[tauri::command]
async fn env_report() -> Result<EnvReport, String> {
    blocking(|| Ok(probe_environment())).await
}
#[tauri::command]
async fn list_instances() -> Result<Vec<DiscoveredInstance>, String> {
    blocking(|| Ok(discover_instances())).await
}
#[tauri::command]
async fn cleanup_stale_instance(
    state: tauri::State<'_, AppState>,
    instance: String,
) -> Result<String, String> {
    let inst = instance.clone();
    blocking(move || droidsim_core::discovery::remove_stale_instance(&inst)).await?;
    state.log(format!("已清理残留实例目录 {instance}"));
    Ok("cleaned".into())
}
#[tauri::command]
fn app_log(state: tauri::State<'_, AppState>) -> Vec<String> {
    state.log.lock().map(|l| l.clone()).unwrap_or_default()
}
#[tauri::command]
async fn control(instance: String, command: String) -> Result<String, String> {
    blocking(move || droidsim_core::control::control_text(&instance, &command)).await
}
#[tauri::command]
async fn screenshot(instance: String) -> Result<String, String> {
    blocking(move || {
        let png = droidsim_core::control::control(&instance, "screenshot")?;
        Ok(format!(
            "data:image/png;base64,{}",
            droidsim_core::control::base64(&png)
        ))
    })
    .await
}
#[tauri::command]
async fn launch_apk(
    state: tauri::State<'_, AppState>,
    apk: String,
    instance: String,
    port: u16,
    package: Option<String>,
) -> Result<String, String> {
    let pkg = match package.filter(|p| !p.trim().is_empty()) {
        Some(p) => p,
        None => {
            let apk2 = apk.clone();
            blocking(move || {
                droidsim_core::runtime::apk_package(&apk2)
                    .ok_or_else(|| "无法识别包名：请填包名，或安装 aapt2 后重试".to_string())
            })
            .await?
        }
    };
    // Reuse a live instance if its socket answers; otherwise spawn adbd.
    let inst = instance.clone();
    let alive = blocking(move || {
        Ok(droidsim_core::control::control_text(&inst, "ping").is_ok())
    })
    .await?;
    if !alive {
        let already = state
            .children
            .lock()
            .map(|c| c.contains_key(&instance))
            .unwrap_or(false);
        if !already {
            let inst = instance.clone();
            let launched =
                blocking(move || droidsim_core::runtime::spawn_adbd(&inst, port)).await?;
            state
                .children
                .lock()
                .map_err(|_| "state poisoned")?
                .insert(instance.clone(), launched.child);
            state.log(format!("已启动 apksim adbd 实例 {instance}（端口 {port}）"));
        }
        blocking(move || droidsim_core::runtime::wait_adb(port, 180)).await?;
    }
    let inst = instance.clone();
    let pkg2 = pkg.clone();
    let out = blocking(move || {
        droidsim_core::runtime::install_and_launch(port, &inst, &apk, &pkg2)
    })
    .await?;
    state.log(format!("已安装并启动 {pkg}"));
    Ok(out)
}
#[tauri::command]
async fn stop_instance(
    state: tauri::State<'_, AppState>,
    instance: String,
) -> Result<String, String> {
    let child = state
        .children
        .lock()
        .ok()
        .and_then(|mut c| c.remove(&instance));
    let inst = instance.clone();
    blocking(move || {
        let _ = droidsim_core::control::control_text(&inst, "quit");
        if let Some(mut child) = child {
            let _ = child.kill();
            let _ = child.wait();
        }
        Ok("stopped".to_string())
    })
    .await?;
    state.log(format!("已停止实例 {instance}"));
    Ok("stopped".into())
}
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let state = AppState::default();
    state.log("DroidSimDesk started");
    tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            env_report,
            list_instances,
            cleanup_stale_instance,
            app_log,
            control,
            screenshot,
            launch_apk,
            stop_instance
        ])
        .run(tauri::generate_context!())
        .expect("error while running DroidSimDesk");
}
