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
    (15555u16..=15654).find(|p| !used.contains(p))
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
}
