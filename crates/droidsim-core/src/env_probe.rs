use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct ToolStatus {
    pub name: String,
    pub found: bool,
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EnvReport {
    pub os: String,
    pub arch: String,
    pub tools: Vec<ToolStatus>,
    pub discovered_instances: usize,
}

fn which(name: &str) -> Option<String> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().into_owned())
}

pub fn probe_environment() -> EnvReport {
    let tools = ["droidsim", "apksim", "adb"]
        .iter()
        .map(|name| {
            let path = which(name);
            ToolStatus { name: name.to_string(), found: path.is_some(), path }
        })
        .collect();
    EnvReport {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        tools,
        discovered_instances: crate::discovery::discover_instances().len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_reports_platform_and_tools() {
        let r = probe_environment();
        assert!(!r.os.is_empty());
        assert_eq!(r.tools.len(), 3);
    }
}
