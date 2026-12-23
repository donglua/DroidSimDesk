use droidsim_core::{
    discover_instances, probe_environment, sort_instances, DiscoveredInstance, EnvReport,
    InstanceState, InstanceStatus,
};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

struct ManagedEntry {
    child: Option<std::process::Child>,
    state: InstanceState,
    port: u16,
    package: Option<String>,
}

#[derive(Default)]
struct AppState {
    log: Mutex<Vec<String>>,
    managed: Mutex<HashMap<String, ManagedEntry>>,
    busy: Mutex<HashSet<String>>,
}

struct BusyGuard<'a> {
    state: &'a AppState,
    instance: String,
}

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut b) = self.state.busy.lock() {
            b.remove(&self.instance);
        }
    }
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

    fn lock_instance(&self, instance: &str) -> Result<BusyGuard<'_>, String> {
        let mut b = self.busy.lock().map_err(|_| "state poisoned")?;
        if !b.insert(instance.to_string()) {
            return Err(format!("实例 {instance} 正在执行操作，请稍候"));
        }
        Ok(BusyGuard {
            state: self,
            instance: instance.to_string(),
        })
    }

    fn is_starting(state: InstanceState) -> bool {
        matches!(state, InstanceState::Booting | InstanceState::AdbdReady)
    }

    fn merge_discovered(&self, mut items: Vec<DiscoveredInstance>) -> Vec<DiscoveredInstance> {
        let Ok(managed) = self.managed.lock() else {
            return items;
        };
        let mut seen = HashSet::with_capacity(items.len());
        for item in &mut items {
            seen.insert(item.id.clone());
            if let Some(entry) = managed.get(&item.id) {
                item.managed = true;
                if Self::is_starting(entry.state)
                    && matches!(
                        item.status,
                        InstanceStatus::StoppedMissingSocket | InstanceStatus::StoppedDeadSocket
                    )
                {
                    item.status = InstanceStatus::Starting;
                    item.has_control_socket = false;
                }
            }
        }
        for (id, entry) in managed.iter() {
            if !seen.contains(id) && Self::is_starting(entry.state) {
                let run_dir = droidsim_core::discovery::apksim_run_dir()
                    .map(|d| d.join(id).to_string_lossy().into_owned())
                    .unwrap_or_default();
                items.push(DiscoveredInstance {
                    id: id.clone(),
                    run_dir,
                    has_control_socket: false,
                    status: InstanceStatus::Starting,
                    managed: true,
                });
            }
        }
        sort_instances(&mut items);
        items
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
async fn list_instances(state: tauri::State<'_, AppState>) -> Result<Vec<DiscoveredInstance>, String> {
    let items = blocking(|| Ok(discover_instances())).await?;
    Ok(state.merge_discovered(items))
}
#[tauri::command]
async fn cleanup_stale_instance(
    state: tauri::State<'_, AppState>,
    instance: String,
) -> Result<String, String> {
    let _guard = state.lock_instance(&instance)?;
    if let Ok(managed) = state.managed.lock() {
        if let Some(entry) = managed.get(&instance) {
            if matches!(
                entry.state,
                InstanceState::Booting | InstanceState::AdbdReady | InstanceState::AppRunning
            ) {
                return Err(format!("实例 {instance} 正在启动或运行，不能清理"));
            }
        }
    }
    let inst = instance.clone();
    blocking(move || droidsim_core::discovery::remove_stale_instance(&inst)).await?;
    if let Ok(mut managed) = state.managed.lock() {
        managed.remove(&instance);
    }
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
    instance: Option<String>,
    port: Option<u16>,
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

    let explicit_instance = instance.filter(|s| !s.trim().is_empty());
    let target_instance = match explicit_instance {
        Some(id) => {
            droidsim_core::control::validate_instance(&id)?;
            id
        }
        None => {
            let existing: Vec<String> = {
                // Only active instances reserve their id. A stopped leftover
                // dir for the same package is reused (spawn into it), not
                // avoided — otherwise every launch mints pkg-2, pkg-3, ...
                let discovered = blocking(|| Ok(discover_instances())).await?;
                let mut ids: Vec<String> = discovered
                    .into_iter()
                    .filter(|i| {
                        !matches!(
                            i.status,
                            InstanceStatus::StoppedMissingSocket
                                | InstanceStatus::StoppedDeadSocket
                        )
                    })
                    .map(|i| i.id)
                    .collect();
                if let Ok(managed) = state.managed.lock() {
                    ids.extend(
                        managed
                            .iter()
                            .filter(|(_, e)| {
                                matches!(
                                    e.state,
                                    InstanceState::Booting
                                        | InstanceState::AdbdReady
                                        | InstanceState::AppRunning
                                )
                            })
                            .map(|(id, _)| id.clone()),
                    );
                }
                ids
            };
            droidsim_core::instance::unique_instance_id(&pkg, &existing)
        }
    };

    let _guard = state.lock_instance(&target_instance)?;

    // Reject same-package conflict across different active managed instances.
    if let Ok(managed) = state.managed.lock() {
        if let Some((conflict_id, _)) = managed.iter().find(|(id, e)| {
            *id != &target_instance
                && e.package.as_deref() == Some(pkg.as_str())
                && matches!(
                    e.state,
                    InstanceState::Booting | InstanceState::AdbdReady | InstanceState::AppRunning
                )
        }) {
            return Err(format!(
                "包名 {pkg} 已在实例 {conflict_id} 中启动/运行；请选择该实例重装，或先停止它"
            ));
        }
    }

    let chosen_port = {
        let managed = state.managed.lock().map_err(|_| "state poisoned")?;
        if let Some(p) = port.filter(|&p| p > 0) {
            p
        } else if let Some(entry) = managed.get(&target_instance) {
            entry.port
        } else {
            let used: Vec<u16> = managed.values().map(|e| e.port).collect();
            droidsim_core::instance::allocate_port(&used)
                .ok_or("端口池已满（15555..=15654），请先停止部分实例")?
        }
    };

    // Reuse a live instance if its socket answers; otherwise spawn adbd.
    let inst = target_instance.clone();
    let alive = blocking(move || {
        Ok(droidsim_core::control::control_text(&inst, "ping").is_ok())
    })
    .await?;
    if alive {
        // Register the reused live instance as managed so cleanup is refused
        // and the same-package conflict check sees it, even when it was
        // started outside this process (no child handle to hold).
        if let Ok(mut m) = state.managed.lock() {
            m.entry(target_instance.clone()).or_insert(ManagedEntry {
                child: None,
                state: InstanceState::AppRunning,
                port: chosen_port,
                package: Some(pkg.clone()),
            });
        }
    }
    if !alive {
        // Reap a child that already exited: holding a dead handle would skip
        // the respawn and burn the full wait_adb timeout.
        let has_child = state
            .managed
            .lock()
            .map(|mut m| match m.get_mut(&target_instance) {
                Some(entry) => match entry.child.as_mut() {
                    Some(child) => match child.try_wait() {
                        Ok(Some(_)) => {
                            entry.child = None;
                            entry.state = InstanceState::Crashed;
                            false
                        }
                        _ => true,
                    },
                    None => false,
                },
                None => false,
            })
            .unwrap_or(false);
        if !has_child {
            // Mark Starting before spawning so list_instances does not flash
            // "stopped (leftover dir)" or allow cleanup while booting.
            state.managed.lock().map_err(|_| "state poisoned")?.insert(
                target_instance.clone(),
                ManagedEntry {
                    child: None,
                    state: InstanceState::Booting,
                    port: chosen_port,
                    package: Some(pkg.clone()),
                },
            );
            let inst = target_instance.clone();
            let launched = match blocking(move || droidsim_core::runtime::spawn_adbd(&inst, chosen_port)).await {
                Ok(l) => l,
                Err(e) => {
                    if let Ok(mut m) = state.managed.lock() {
                        if let Some(entry) = m.get_mut(&target_instance) {
                            entry.state = InstanceState::Crashed;
                        }
                    }
                    return Err(e);
                }
            };
            state.managed.lock().map_err(|_| "state poisoned")?.insert(
                target_instance.clone(),
                ManagedEntry {
                    child: Some(launched.child),
                    state: InstanceState::Booting,
                    port: chosen_port,
                    package: Some(pkg.clone()),
                },
            );
            state.log(format!(
                "已启动 apksim adbd 实例 {target_instance}（端口 {chosen_port}）"
            ));
        }
        if let Err(e) = blocking(move || droidsim_core::runtime::wait_adb(chosen_port, 180)).await {
            if let Ok(mut m) = state.managed.lock() {
                if let Some(entry) = m.get_mut(&target_instance) {
                    entry.state = InstanceState::Crashed;
                }
            }
            return Err(e);
        }
        if let Ok(mut m) = state.managed.lock() {
            if let Some(entry) = m.get_mut(&target_instance) {
                entry.state = InstanceState::AdbdReady;
            }
        }
    }

    let inst = target_instance.clone();
    let pkg2 = pkg.clone();
    let out = match blocking(move || {
        droidsim_core::runtime::install_and_launch(chosen_port, &inst, &apk, &pkg2)
    })
    .await
    {
        Ok(o) => o,
        Err(e) => {
            if let Ok(mut m) = state.managed.lock() {
                if let Some(entry) = m.get_mut(&target_instance) {
                    entry.state = InstanceState::Degraded;
                }
            }
            return Err(e);
        }
    };
    if let Ok(mut m) = state.managed.lock() {
        if let Some(entry) = m.get_mut(&target_instance) {
            entry.state = InstanceState::AppRunning;
            entry.package = Some(pkg.clone());
        }
    }
    state.log(format!("已安装并启动 {pkg}（实例 {target_instance}）"));
    Ok(format!("INSTANCE={target_instance}\n{out}"))
}
#[tauri::command]
async fn stop_instance(
    state: tauri::State<'_, AppState>,
    instance: String,
) -> Result<String, String> {
    let _guard = state.lock_instance(&instance)?;
    let child = state
        .managed
        .lock()
        .ok()
        .and_then(|mut m| m.remove(&instance))
        .and_then(|e| e.child);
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
