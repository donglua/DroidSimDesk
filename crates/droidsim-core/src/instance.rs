use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum InstanceState {
    Idle,
    Booting,
    AdbdReady,
    AppRunning,
    Degraded,
    Crashed,
}

impl InstanceState {
    /// Legal transitions. Anything else is a bug, not a user error.
    pub fn can_transition_to(self, next: InstanceState) -> bool {
        use InstanceState::*;
        matches!(
            (self, next),
            (Idle, Booting)
                | (Booting, AdbdReady)
                | (Booting, Crashed)
                | (Booting, Idle)
                | (AdbdReady, AppRunning)
                | (AdbdReady, Degraded)
                | (AdbdReady, Idle)
                | (AppRunning, Degraded)
                | (AppRunning, AdbdReady)
                | (AppRunning, Idle)
                | (AppRunning, Crashed)
                | (Degraded, AppRunning)
                | (Degraded, Idle)
                | (Degraded, Crashed)
                | (Crashed, Idle)
                | (Crashed, Booting)
        )
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Instance {
    pub id: String,
    pub name: String,
    pub package: Option<String>,
    pub adb_port: Option<u16>,
    pub state: InstanceState,
    pub control_socket: Option<String>,
}

impl Instance {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            package: None,
            adb_port: None,
            state: InstanceState::Idle,
            control_socket: None,
        }
    }

    pub fn transition(&mut self, next: InstanceState) -> Result<(), String> {
        if self.state.can_transition_to(next) {
            self.state = next;
            Ok(())
        } else {
            Err(format!("illegal transition {:?} -> {:?}", self.state, next))
        }
    }
}

/// Port pool for multi-instance adb endpoints, starting at 15555.
pub fn allocate_port(used: &[u16]) -> Option<u16> {
    allocate_port_with(used, |_| true)
}

/// Like `allocate_port`, but also skips ports failing `is_free` — e.g. held
/// by an orphaned apksim process from a previous app session, which the
/// managed registry knows nothing about.
pub fn allocate_port_with(used: &[u16], is_free: impl Fn(u16) -> bool) -> Option<u16> {
    (15555u16..=15654).find(|p| !used.contains(p) && is_free(*p))
}

/// Derive a safe, unique instance ID from an APK package name, ensuring it
/// passes `control::validate_instance` and does not collide with `existing`.
pub fn unique_instance_id(package: &str, existing: &[String]) -> String {
    let mut base = String::with_capacity(package.len().min(56));
    for c in package.chars() {
        let mapped = if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
            c
        } else {
            '-'
        };
        if mapped == '.' && base.ends_with('.') {
            continue;
        }
        base.push(mapped);
        if base.len() >= 56 {
            break;
        }
    }
    let trimmed = base.trim_matches(|c| c == '.' || c == '-');
    let stem = if trimmed.is_empty() { "desk" } else { trimmed };
    if !existing.iter().any(|e| e == stem) {
        return stem.to_string();
    }
    for n in 2..=9999 {
        let candidate = format!("{stem}-{n}");
        if !existing.iter().any(|e| e == &candidate) {
            return candidate;
        }
    }
    format!("{stem}-{}", std::process::id())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn happy_path_transitions() {
        let mut i = Instance::new("a", "A");
        i.transition(InstanceState::Booting).unwrap();
        i.transition(InstanceState::AdbdReady).unwrap();
        i.transition(InstanceState::AppRunning).unwrap();
        i.transition(InstanceState::Idle).unwrap();
    }

    #[test]
    fn illegal_transition_rejected() {
        let mut i = Instance::new("a", "A");
        assert!(i.transition(InstanceState::AppRunning).is_err());
        assert_eq!(i.state, InstanceState::Idle);
    }

    #[test]
    fn port_pool_skips_used() {
        assert_eq!(allocate_port(&[]), Some(15555));
        assert_eq!(allocate_port(&[15555, 15556]), Some(15557));
    }

    #[test]
    fn port_pool_skips_occupied() {
        // 15555 held by an orphan process: allocation moves on instead of
        // spawning into a port that exits with "Address already in use".
        assert_eq!(allocate_port_with(&[], |p| p != 15555), Some(15556));
        assert_eq!(allocate_port_with(&[15556], |p| p != 15555), Some(15557));
        assert_eq!(allocate_port_with(&[], |_| false), None);
    }

    #[test]
    fn unique_instance_id_sanitizes_and_dedupes() {
        assert_eq!(unique_instance_id("cn.example.app", &[]), "cn.example.app");
        assert_eq!(
            unique_instance_id("cn.example.app", &["cn.example.app".into()]),
            "cn.example.app-2"
        );
        assert_eq!(unique_instance_id("..bad/name..", &[]), "bad-name");
        assert_eq!(unique_instance_id("...", &[]), "desk");
        let long = format!("com.{}", "a".repeat(80));
        let id = unique_instance_id(&long, &[]);
        assert!(id.len() <= 64);
        assert!(crate::control::validate_instance(&id).is_ok());
    }
}
