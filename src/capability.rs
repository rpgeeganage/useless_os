//! The agent-facing capability contract.
//!
//! The names in this module are deliberately independent of the operating
//! system.  Debian and Linux implementation details stay behind the runtime
//! handlers.  A caller can use this description before choosing a tool and can
//! tell whether a capability is unavailable because of policy or the target
//! backend.

use crate::runtime::Runtime;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::env;
use std::path::Path;

pub const CONTRACT_VERSION: &str = "1.0";

#[derive(Debug, Clone, Copy)]
struct CapabilitySpec {
    name: &'static str,
    description: &'static str,
    effect: &'static str,
    actions: &'static [&'static str],
    backend: &'static str,
    limitation: Option<&'static str>,
}

const SPECS: &[CapabilitySpec] = &[
    CapabilitySpec {
        name: "storage.files",
        description: "Read and change files and folders inside the caller workspace.",
        effect: "read_write",
        actions: &[
            "file.read",
            "file.write",
            "file.append",
            "file.delete",
            "file.copy",
            "file.move",
            "file.find",
            "file.stat",
            "dir.pwd",
            "dir.list",
            "dir.chdir",
            "dir.make",
            "dir.delete",
            "dir.copy",
            "file.pack",
            "file.unpack",
        ],
        backend: "workspace",
        limitation: Some("Paths remain confined to the caller workspace."),
    },
    CapabilitySpec {
        name: "runtime.processes",
        description: "Inspect processes visible to the Useless OS runtime.",
        effect: "read",
        actions: &["proc.list"],
        backend: "linux_procfs",
        limitation: Some("A container sees the container process namespace unless host access is configured."),
    },
    CapabilitySpec {
        name: "runtime.services",
        description: "Inspect managed services on the target runtime.",
        effect: "read",
        actions: &["svc.list", "svc.status"],
        backend: "debian_system_manager",
        limitation: Some("Available when the Debian target exposes a system service manager."),
    },
    CapabilitySpec {
        name: "runtime.logs",
        description: "Read audit and machine log evidence.",
        effect: "read",
        actions: &["log.read", "sys.log"],
        backend: "debian_logs",
        limitation: Some("Machine logs depend on journal or syslog access in the target environment."),
    },
    CapabilitySpec {
        name: "system.health",
        description: "Read health, time, disk and capacity facts.",
        effect: "read",
        actions: &["health.read", "time.read", "disk.read", "capacity.read"],
        backend: "runtime_observation",
        limitation: Some("Values describe the selected target scope, which may be a container."),
    },
    CapabilitySpec {
        name: "network.status",
        description: "Inspect interfaces, route state and visible connections.",
        effect: "read",
        actions: &["net.status", "net.conn"],
        backend: "runtime_network",
        limitation: Some("A container reports its network namespace rather than the physical host."),
    },
    CapabilitySpec {
        name: "packages.debian",
        description: "Search and manage packages on a Debian-family target.",
        effect: "read_write",
        actions: &["pkg.search", "pkg.install"],
        backend: "debian_packages",
        limitation: Some("This capability is Debian-family specific and package installation needs policy approval."),
    },
    CapabilitySpec {
        name: "agent.factory",
        description: "Check factory.negotiate for approved programs. Hand off a group with factory.objective, track factory.progress and extract gauges with factory.metrics. Use factory.prepare for pinned project readiness, factory.onboard for task readiness, factory.discover for approved pipelines and factory.execute for verified patches. Request tested Python with factory.solve or delegate a project build, tests, task and cleanup with factory.submit. Check factory.status for output. Define roles from SKILL.md or use approved workers.",
        effect: "read_write",
        actions: crate::factory::ACTIONS,
        backend: "useless_runtime",
        limitation: Some("Roles need a model for reasoning. Native workers share service permissions. Managed builds require a configured sandbox runtime and approved sources."),
    },
    CapabilitySpec {
        name:"agent.sandbox",
        description:"Run enabled Python, Node.js, Go or Rust with sandbox.run in a fresh managed sandbox or approved bounded session. Check runtime permissions with factory.onboard.",
        effect:"read_write",
        actions:crate::factory::SANDBOX_ACTIONS,
        backend:"managed_sandbox",
        limitation:Some("Check sandbox.status for the selected runtime, readiness and opt-ins. No host execution fallback."),
    },
    CapabilitySpec {
        name: "agent.deployments",
        description: "Prepare, start, inspect, stop, and remove agent runtimes from staged artifacts.",
        effect: "read_write",
        actions: &[
            "agent.deploy",
            "agent.list",
            "agent.status",
            "agent.stop",
            "agent.restart",
            "agent.remove",
            "agent.logs",
        ],
        backend: "local_process_supervisor",
        limitation: Some("The runtime must be staged below deployments/artifacts and is launched without a shell. Managed remote SaaS deployment is not included."),
    },
    CapabilitySpec {
        name: "jobs",
        description: "Preview, submit, resume and inspect durable agent jobs.",
        effect: "read_write",
        actions: &[
            "job.preview",
            "job.submit",
            "job.decision",
            "job.classify",
            "job.compat",
            "job.apply",
            "job.replay",
        ],
        backend: "useless_runtime",
        limitation: None,
    },
];

/// Return the canonical capability represented by a legacy action name.
pub fn for_action(action: &str) -> &'static str {
    SPECS
        .iter()
        .find(|spec| spec.actions.contains(&action))
        .map(|spec| spec.name)
        .unwrap_or("extension.action")
}

/// Describe the target and the capabilities visible to this caller.
pub fn describe(runtime: &Runtime, advertised_actions: &[String]) -> Value {
    let mut target = target_metadata();
    if advertised_actions.iter().any(|a| a == "capacity.read") {
        let c = crate::capacity::current(&runtime.home);
        target["capacity"] = json!({"tier":c.tier,"parallel_jobs":c.parallel_jobs,"queue_capacity":c.queue_capacity});
    }
    if advertised_actions.iter().any(|a| a == "sandbox.status") {
        target["sandbox"] = json!(crate::factory::runtime_kind(&runtime.home));
    }
    let capabilities = SPECS
        .iter()
        .map(|spec| capability_value(spec, advertised_actions, &target))
        .collect::<Vec<_>>();
    json!({
        "contract_version": CONTRACT_VERSION,
        "target": target,
        "capabilities": capabilities,
        "principle": "Agents use capability names. Platform commands stay inside the backend."
    })
}

fn capability_value(spec: &CapabilitySpec, advertised_actions: &[String], target: &Value) -> Value {
    let actions = spec
        .actions
        .iter()
        .filter(|action| advertised_actions.iter().any(|item| item == **action))
        .map(|action| Value::String((*action).into()))
        .collect::<Vec<_>>();
    let policy_visible = !actions.is_empty();
    let backend_available = backend_available(spec.name, target);
    let status = if !policy_visible {
        "policy_denied"
    } else if !backend_available {
        "backend_unavailable"
    } else {
        "available"
    };
    let mut value = json!({
        "name": spec.name,
        "description": spec.description,
        "effect": spec.effect,
        "status": status,
        "actions": actions,
        "backend": spec.backend
    });
    if let Some(limitation) = spec.limitation {
        value["limitation"] = Value::String(limitation.into());
    }
    value
}

fn target_metadata() -> Value {
    let distribution = distribution_id();
    let platform = env::consts::OS;
    let primary = platform == "linux" && is_debian_family(&distribution);
    json!({
        "scope": execution_scope(),
        "platform": platform,
        "distribution": distribution,
        "architecture": env::consts::ARCH,
        "support": if primary { "primary" } else if platform == "linux" { "compatible" } else { "development" },
        "backend": if primary { "debian" } else { "runtime" }
    })
}

fn backend_available(name: &str, target: &Value) -> bool {
    match name {
        "agent.sandbox" => match target["sandbox"].as_str() {
            Some("openshell") => executable_available("openshell"),
            Some("docker" | "kata" | "gvisor") => executable_available("docker"),
            _ => false,
        },
        "runtime.services" => {
            target.get("platform").and_then(Value::as_str) == Some("linux")
                && executable_available("systemctl")
        }
        "runtime.logs" => {
            target.get("platform").and_then(Value::as_str) == Some("linux")
                && (executable_available("journalctl") || Path::new("/var/log/syslog").exists())
        }
        "packages.debian" => {
            target
                .get("distribution")
                .and_then(Value::as_str)
                .map(is_debian_family)
                .unwrap_or(false)
                && executable_available("apt-cache")
                && executable_available("apt-get")
        }
        "runtime.processes" => {
            target.get("platform").and_then(Value::as_str) == Some("linux")
                && Path::new("/proc").is_dir()
        }
        _ => true,
    }
}

fn execution_scope() -> &'static str {
    if Path::new("/.dockerenv").exists() || env::var_os("container").is_some() {
        "container"
    } else {
        "host"
    }
}

fn distribution_id() -> String {
    let raw = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    raw.lines()
        .find_map(|line| line.strip_prefix("ID="))
        .map(|value| value.trim_matches('"').to_ascii_lowercase())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| env::consts::OS.into())
}

fn is_debian_family(value: &str) -> bool {
    matches!(
        value,
        "debian" | "ubuntu" | "linuxmint" | "pop" | "raspbian"
    )
}

fn executable_available(name: &str) -> bool {
    let Some(path) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path).any(|directory| directory.join(name).is_file())
}

/// Make a deterministic map useful to tests and future protocol clients.
pub fn action_capability_map() -> BTreeMap<String, String> {
    SPECS
        .iter()
        .flat_map(|spec| {
            spec.actions
                .iter()
                .map(move |action| ((*action).to_string(), spec.name.to_string()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_names_map_to_stable_agent_capabilities() {
        assert_eq!(for_action("file.read"), "storage.files");
        assert_eq!(for_action("health.read"), "system.health");
        assert_eq!(for_action("pkg.search"), "packages.debian");
        assert_eq!(for_action("agent.deploy"), "agent.deployments");
        assert_eq!(for_action("unknown.action"), "extension.action");
    }

    #[test]
    fn descriptions_include_scope_and_policy_status() {
        let runtime = Runtime::new(
            std::env::temp_dir().join("useless-capability-test"),
            "trusted",
        );
        let value = describe(
            &runtime,
            &[
                "file.read".into(),
                "health.read".into(),
                "pkg.search".into(),
            ],
        );
        assert_eq!(value["contract_version"], CONTRACT_VERSION);
        assert!(value["target"]["scope"].is_string());
        assert_eq!(value["capabilities"][0]["name"], "storage.files");
        assert_eq!(value["capabilities"][0]["status"], "available");
        assert!(value["principle"].as_str().unwrap().contains("backend"));
    }

    #[test]
    fn action_map_has_no_shell_capability() {
        assert!(!action_capability_map().contains_key("shell"));
        assert!(!action_capability_map().contains_key("script.run"));
    }
}
