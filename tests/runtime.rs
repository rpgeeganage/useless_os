use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use useless_os::llm::hash_file;
use useless_os::Runtime;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_root() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let unique = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!(
        "useless-os-{}-{nanos}-{unique}",
        std::process::id()
    ));
    fs::create_dir_all(root.join("trusted/models")).unwrap();
    fs::create_dir_all(root.join("trusted/skills/help")).unwrap();
    fs::write(root.join("trusted/prompt.md"), "mind prompt\n").unwrap();
    fs::write(
        root.join("trusted/skills/help/SKILL.md"),
        "---\nname: help\ndescription: Say what this device can do. Use when the user asks for help.\n---\n\nAsk the body for skill.list.\n",
    )
    .unwrap();
    fs::write(
        root.join("trusted/models/stub.weights"),
        "useless-stub-model-v1\n",
    )
    .unwrap();
    let model_hash = hash_file(&root.join("trusted/models/stub.weights")).unwrap();
    fs::write(
        root.join("trusted/llm.json"),
        format!(
            r#"{{
          "version": 1,
          "driver": "stub",
          "model": {{
            "name": "useless-stub",
            "file": "models/stub.weights",
            "sha256": "{model_hash}"
          }}
        }}"#
        ),
    )
    .unwrap();
    fs::write(
        root.join("trusted/policy.json"),
        r#"{
          "version": 1,
          "filesystem": { "read": ["workspace", "prompt", "skills"], "write": ["workspace"] },
          "network": { "default": "deny", "allow": [] },
          "guests": { "max": 1 },
          "llm": { "drivers": ["stub", "openai"] },
          "actions": ["self.read", "prompt.read", "llm.read", "mind.ask", "mind.enhance", "skill.list", "skill.read", "file.read", "file.write", "file.append", "file.delete", "file.copy", "file.move", "file.find", "dir.pwd", "dir.list", "dir.chdir", "dir.make", "dir.delete", "net.fetch", "secret.ask", "secret.status", "guest.spawn", "guest.build", "guest.tell", "guest.list", "guest.kill"]
        }"#,
    )
    .unwrap();
    root
}

fn boot(root: &PathBuf) -> Runtime {
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    runtime
}

#[test]
fn boot_requires_a_valid_signature() {
    let root = temp_root();
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();

    fs::write(root.join("trusted/prompt.md"), "tampered\n").unwrap();
    let err = runtime.boot().unwrap_err().to_string();
    assert!(err.contains("signature"), "{err}");
}

#[test]
fn mind_can_use_workspace_and_cannot_escape() {
    let root = temp_root();
    let runtime = boot(&root);

    runtime
        .execute("file.write", Some("notes.txt"), Some("hello"))
        .unwrap();
    let text = runtime.execute("file.read", Some("notes.txt"), None).unwrap();
    assert_eq!(text, "hello");

    let err = runtime
        .execute("file.read", Some("../vault/prompt.md"), None)
        .unwrap_err()
        .to_string();
    assert!(err.contains("escapes"), "{err}");
}

#[test]
fn unknown_and_network_actions_are_denied() {
    let root = temp_root();
    let runtime = boot(&root);

    let err = runtime
        .execute("network.connect", Some("example.com"), None)
        .unwrap_err()
        .to_string();
    assert!(err.contains("not allowed"), "{err}");
}

#[test]
fn body_can_spawn_and_kill_a_guest() {
    let root = temp_root();
    let runtime = boot(&root);

    runtime
        .execute("guest.build", Some("helper"), Some("answer questions"))
        .unwrap();
    let listed = runtime.execute("guest.list", None, None).unwrap();
    assert!(listed.contains("helper"));
    let reply = runtime
        .execute("guest.tell", Some("helper"), Some("say hello"))
        .unwrap();
    assert!(reply.contains("stub heard"), "{reply}");
    runtime.execute("guest.kill", Some("helper"), None).unwrap();
    let listed = runtime.execute("guest.list", None, None).unwrap();
    assert!(listed.contains("\"alive\": false"));
}

#[test]
fn boot_rejects_a_bad_model_hash() {
    let root = temp_root();
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    fs::write(root.join("trusted/models/stub.weights"), "tampered-weights\n").unwrap();
    let err = runtime.boot().unwrap_err().to_string();
    assert!(err.contains("model hash"), "{err}");
}

#[test]
fn mind_can_ask_the_stub_driver() {
    let root = temp_root();
    let runtime = boot(&root);
    let reply = runtime
        .execute("mind.ask", None, Some("status please"))
        .unwrap();
    assert!(reply.contains("stub-driver"), "{reply}");
    assert!(reply.contains("status please"), "{reply}");
}

#[test]
fn llm_update_swaps_a_resigned_model() {
    let root = temp_root();
    let runtime = boot(&root);

    fs::write(
        root.join("trusted/models/stub.weights"),
        "useless-stub-model-v2\n",
    )
    .unwrap();
    let model_hash = hash_file(&root.join("trusted/models/stub.weights")).unwrap();
    fs::write(
        root.join("trusted/llm.json"),
        format!(
            r#"{{
          "version": 1,
          "driver": "stub",
          "model": {{
            "name": "useless-stub-v2",
            "file": "models/stub.weights",
            "sha256": "{model_hash}"
          }}
        }}"#
        ),
    )
    .unwrap();

    let err = runtime.llm_update().unwrap_err().to_string();
    assert!(err.contains("signature"), "{err}");

    runtime.sign().unwrap();
    let updated = runtime.llm_update().unwrap();
    assert!(updated.contains("useless-stub") || updated.contains(&model_hash), "{updated}");
    let status = runtime.llm_status().unwrap();
    assert!(status.contains("useless-stub-v2"), "{status}");
    let reply = runtime.execute("mind.ask", None, Some("after update")).unwrap();
    assert!(reply.contains("useless-stub-model-v2"), "{reply}");
}

#[test]
fn llm_update_refuses_when_prompt_changed() {
    let root = temp_root();
    let runtime = boot(&root);
    fs::write(root.join("trusted/prompt.md"), "new prompt\n").unwrap();
    runtime.sign().unwrap();
    let err = runtime.llm_update().unwrap_err().to_string();
    assert!(err.contains("boot is required"), "{err}");
}

#[test]
fn workspace_symlink_cannot_reach_the_owner_key() {
    let root = temp_root();
    let runtime = boot(&root);
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("var/owner.key"), root.join("var/workspace/leak.key"))
        .unwrap();
    let err = runtime
        .execute("file.read", Some("leak.key"), None)
        .unwrap_err()
        .to_string();
    assert!(err.contains("escapes"), "{err}");
}

#[test]
fn workspace_hard_link_cannot_reach_the_owner_key() {
    let root = temp_root();
    let runtime = boot(&root);
    fs::hard_link(root.join("var/owner.key"), root.join("var/workspace/hard.key")).unwrap();
    let err = runtime
        .execute("file.read", Some("hard.key"), None)
        .unwrap_err()
        .to_string();
    assert!(err.contains("escapes"), "{err}");
}

#[test]
fn model_symlink_cannot_escape_the_trusted_source() {
    let root = temp_root();
    #[cfg(unix)]
    {
        fs::remove_file(root.join("trusted/models/stub.weights")).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", root.join("trusted/models/stub.weights")).unwrap();
    }
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    let err = runtime.init().unwrap_err().to_string();
    assert!(err.contains("escapes"), "{err}");
}

#[test]
fn policy_can_deny_the_signed_driver() {
    let root = temp_root();
    fs::write(
        root.join("trusted/policy.json"),
        r#"{
          "version": 1,
          "filesystem": { "read": ["workspace", "prompt"], "write": ["workspace"] },
          "network": { "default": "deny", "allow": [] },
          "guests": { "max": 1 },
          "llm": { "drivers": ["llama.cpp"] },
          "actions": ["self.read", "mind.ask"]
        }"#,
    )
    .unwrap();
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    let err = runtime.init().unwrap_err().to_string();
    assert!(err.contains("not allowed by policy"), "{err}");
}

#[test]
fn body_does_not_parse_the_user_prompt() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime.execute("dir.chdir", Some("docs"), None).unwrap();
    let reply = runtime.intend("goto my home folder").unwrap();
    assert!(reply.contains("stub heard: goto my home folder"), "{reply}");
    assert_eq!(runtime.execute("dir.pwd", None, None).unwrap(), "/docs");
}

#[test]
fn local_mind_handles_home_and_list_through_gated_actions() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("file.write", Some("notes.txt"), Some("hello"))
        .unwrap();
    runtime.execute("dir.chdir", Some("docs"), None).unwrap();
    runtime.execute("dir.chdir", Some("home"), None).unwrap();
    assert_eq!(runtime.execute("dir.pwd", None, None).unwrap(), "/");
    let listed = runtime.execute("dir.list", None, None).unwrap();
    assert!(listed.contains("notes.txt"), "{listed}");
    assert!(listed.contains("docs"), "{listed}");
}

#[test]
fn fetch_is_denied_without_an_allowed_host() {
    let root = temp_root();
    let runtime = boot(&root);
    let err = runtime
        .execute("net.fetch", Some("https://example.com"), None)
        .unwrap_err()
        .to_string();
    assert!(err.contains("not allowed"), "{err}");
}

#[test]
fn frontier_enhance_is_denied_without_a_key() {
    let root = temp_root();
    let runtime = boot(&root);
    let err = runtime
        .execute("mind.enhance", None, Some("solve this hard task"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("not configured"), "{err}");
}

#[test]
fn mind_can_list_and_read_skills() {
    let root = temp_root();
    let runtime = boot(&root);
    let listed = runtime.execute("skill.list", None, None).unwrap();
    assert!(listed.contains("help:"), "{listed}");
    let skill = runtime.execute("skill.read", Some("help"), None).unwrap();
    assert!(skill.contains("name: help"), "{skill}");
    assert!(skill.contains("skill.list"), "{skill}");
}

#[test]
fn skill_name_must_match_directory() {
    let root = temp_root();
    fs::write(
        root.join("trusted/skills/help/SKILL.md"),
        "---\nname: other\ndescription: Say what this device can do. Use when the user asks for help.\n---\n\nAsk the body for skill.list.\n",
    )
    .unwrap();
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    let err = runtime.init().unwrap_err().to_string();
    assert!(err.contains("must match"), "{err}");
}

#[test]
fn skill_without_standard_frontmatter_fails_boot() {
    let root = temp_root();
    fs::write(
        root.join("trusted/skills/help/SKILL.md"),
        "# help\nabout: old format\n",
    )
    .unwrap();
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    let err = runtime.init().unwrap_err().to_string();
    assert!(err.contains("frontmatter") || err.contains("skill pack"), "{err}");
}

#[test]
fn tampered_skill_fails_boot_signature() {
    let root = temp_root();
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    fs::write(
        root.join("trusted/skills/help/SKILL.md"),
        "---\nname: help\ndescription: Tampered help skill. Use when the user asks for help.\n---\n\nTampered.\n",
    )
    .unwrap();
    let err = runtime.boot().unwrap_err().to_string();
    assert!(err.contains("signature"), "{err}");
}

#[test]
fn everyday_file_actions_stay_in_the_workspace() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime.execute("dir.make", Some("notes"), None).unwrap();
    runtime
        .execute("file.write", Some("notes/a.txt"), Some("one"))
        .unwrap();
    runtime
        .execute("file.append", Some("notes/a.txt"), Some(" two"))
        .unwrap();
    runtime
        .execute("file.copy", Some("notes/a.txt"), Some("notes/b.txt"))
        .unwrap();
    runtime
        .execute("file.move", Some("notes/b.txt"), Some("notes/c.txt"))
        .unwrap();
    let found = runtime.execute("file.find", Some("c.txt"), None).unwrap();
    assert!(found.contains("notes/c.txt"), "{found}");
    runtime.execute("file.delete", Some("notes/a.txt"), None).unwrap();
    runtime.execute("file.delete", Some("notes/c.txt"), None).unwrap();
    runtime.execute("dir.delete", Some("notes"), None).unwrap();
}

#[test]
fn secret_status_never_returns_the_key() {
    let root = temp_root();
    let runtime = boot(&root);
    fs::create_dir_all(root.join("var/secrets")).unwrap();
    fs::write(root.join("var/secrets/frontier.key"), "test-secret-key").unwrap();
    let status = runtime.execute("secret.status", None, None).unwrap();
    assert!(status.contains("stored"), "{status}");
    assert!(!status.contains("test-secret-key"), "{status}");
    let err = runtime
        .execute("file.read", Some("../secrets/frontier.key"), None)
        .unwrap_err()
        .to_string();
    assert!(err.contains("escapes"), "{err}");
}

#[test]
fn user_can_ask_to_build_an_agent() {
    let root = temp_root();
    let runtime = boot(&root);
    let heard = runtime
        .intend("build an agent named notes to keep notes")
        .unwrap();
    assert!(heard.contains("stub heard"), "{heard}");
    let built = runtime
        .execute("guest.build", Some("notes"), Some("keep notes"))
        .unwrap();
    assert!(built.contains("built notes"), "{built}");
    runtime.execute("guest.kill", Some("notes"), None).unwrap();
}

#[test]
fn fetch_rejects_a_non_http_url() {
    let root = temp_root();
    let runtime = boot(&root);
    let err = runtime
        .execute("net.fetch", Some("file:///etc/passwd"), None)
        .unwrap_err()
        .to_string();
    assert!(err.contains("http or https"), "{err}");
}
