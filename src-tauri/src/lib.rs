use droidsim_core::{discover_instances, probe_environment, DiscoveredInstance, EnvReport};
use std::sync::Mutex;

#[derive(Default)]
struct AppState {
    log: Mutex<Vec<String>>,
}

#[tauri::command]
fn env_report() -> EnvReport {
    probe_environment()
}

#[tauri::command]
fn list_instances() -> Vec<DiscoveredInstance> {
    discover_instances()
}

#[tauri::command]
fn app_log(state: tauri::State<'_, AppState>) -> Vec<String> {
    state.log.lock().map(|l| l.clone()).unwrap_or_default()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let state = AppState::default();
    if let Ok(mut log) = state.log.lock() {
        log.push("DroidSimDesk started".to_string());
        log.push("core: droidsim-core (framework-independent)".to_string());
    }
    tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![env_report, list_instances, app_log])
        .run(tauri::generate_context!())
        .expect("error while running DroidSimDesk");
}
