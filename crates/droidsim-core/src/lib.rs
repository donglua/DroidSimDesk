//! DroidSimDesk core. Framework-independent: no Tauri, no GUI types.
//! State machine, Safe-ADB guard, instance discovery and environment probe
//! live here so the shell can be replaced (daemon / GPUI / Rune) later.

pub mod control;
pub mod discovery;
pub mod runtime;
pub mod env_probe;
pub mod instance;
pub mod safe_adb;

pub use discovery::{discover_instances, sort_instances, DiscoveredInstance, InstanceStatus};
pub use env_probe::{probe_environment, EnvReport, ToolStatus};
pub use instance::{Instance, InstanceState};
pub use safe_adb::{validate_adb_args, AdbRejection};
