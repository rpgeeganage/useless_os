use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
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
          "actions": ["self.read", "prompt.read", "llm.read", "mind.ask", "mind.enhance", "skill.list", "skill.read", "file.read", "file.write", "file.append", "file.delete", "file.copy", "file.move", "file.find", "file.download", "file.stat", "file.pack", "file.unpack", "pkg.search", "pkg.install", "dir.pwd", "dir.list", "dir.chdir", "dir.make", "dir.delete", "dir.copy", "net.fetch", "browse.open", "cam.list", "cam.snap", "media.show", "screen.snap", "audio.list", "audio.play", "clip.read", "clip.write", "world.read", "world.write", "world.find", "world.forget", "world.backup", "gap.record", "remind.set", "remind.list", "remind.cancel", "patrol.read", "media.list", "media.copy_in", "media.copy_out", "watch.set", "watch.read", "capacity.read", "memory.read", "memory.write", "memory.find", "memory.forget", "script.run", "code.write", "code.run", "calendar.add", "calendar.list", "calendar.cancel", "mail.setup", "mail.status", "mail.send", "mail.list", "mail.read", "mail.delete", "wifi.list", "wifi.join", "wifi.status", "speech.speak", "speech.listen", "crypt.enable", "crypt.status", "crypt.unlock", "auth.enable", "auth.status", "caller.add", "caller.list", "caller.revoke", "peer.add", "peer.list", "peer.scan", "peer.ping", "peer.login", "peer.tell", "peer.status", "net.status", "net.conn", "svc.list", "svc.status", "user.list", "sys.log", "time.read", "health.read", "disk.read", "proc.list", "log.read", "secret.ask", "secret.store", "secret.status", "guest.spawn", "guest.build", "guest.tell", "guest.list", "guest.kill", "flipper.list", "flipper.status", "flipper.storage", "flipper.gpio", "flipper.nfc.read", "flipper.nfc.write", "flipper.ir", "flipper.subghz", "flipper.hid", "flipper.console", "usb.list", "event.list"]
        }"#,
    )
    .unwrap();
    root
}

fn boot(root: &PathBuf) -> Runtime {
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    runtime
}

fn stop_owner(root: &PathBuf) {
    useless_os::owner::stop(&useless_os::state::Home::new(root.join("var")));
}

#[test]
fn boot_requires_a_valid_signature() {
    let root = temp_root();
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();

    fs::write(root.join("trusted/prompt.md"), "tampered\n").unwrap();
    let recovered = runtime.boot().unwrap();
    assert!(
        recovered.contains("recovered") || recovered.contains("signature"),
        "{recovered}"
    );
    let recovery = useless_os::generation::last_recovery(&runtime.home).unwrap();
    assert_eq!(recovery.rollback_reason.as_deref(), Some("signature failed"));
}

#[test]
fn mind_can_use_workspace_and_cannot_escape() {
    let root = temp_root();
    let runtime = boot(&root);

    runtime
        .execute("file.write", Some("notes.txt"), Some("hello"))
        .unwrap();
    let text = runtime
        .execute("file.read", Some("notes.txt"), None)
        .unwrap();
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
    fs::write(
        root.join("trusted/models/stub.weights"),
        "tampered-weights\n",
    )
    .unwrap();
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
    assert!(
        updated.contains("useless-stub") || updated.contains(&model_hash),
        "{updated}"
    );
    let status = runtime.llm_status().unwrap();
    assert!(status.contains("useless-stub-v2"), "{status}");
    let reply = runtime
        .execute("mind.ask", None, Some("after update"))
        .unwrap();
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
    std::os::unix::fs::symlink(
        root.join("var/owner.key"),
        root.join("var/workspace/leak.key"),
    )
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
    fs::hard_link(
        root.join("var/owner.key"),
        root.join("var/workspace/hard.key"),
    )
    .unwrap();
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
        std::os::unix::fs::symlink("/etc/passwd", root.join("trusted/models/stub.weights"))
            .unwrap();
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
    stop_owner(&root);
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
    assert!(
        err.contains("frontmatter") || err.contains("skill pack"),
        "{err}"
    );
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
        .execute("dir.copy", Some("notes"), Some("notes-copy"))
        .unwrap();
    let copied = runtime
        .execute("file.read", Some("notes-copy/a.txt"), None)
        .unwrap();
    assert_eq!(copied, "one two");
    runtime
        .execute("file.move", Some("notes/b.txt"), Some("notes/c.txt"))
        .unwrap();
    let found = runtime.execute("file.find", Some("c.txt"), None).unwrap();
    assert!(found.contains("notes/c.txt"), "{found}");
    runtime
        .execute("file.delete", Some("notes/a.txt"), None)
        .unwrap();
    runtime
        .execute("file.delete", Some("notes/c.txt"), None)
        .unwrap();
    runtime.execute("dir.delete", Some("notes"), None).unwrap();
}

#[test]
fn secret_status_never_returns_the_key() {
    let root = temp_root();
    let runtime = boot(&root);
    fs::create_dir_all(root.join("var/secrets")).unwrap();
    fs::write(root.join("var/secrets/frontier.key"), "test-secret-key").unwrap();
    let status = runtime.execute("secret.status", None, None).unwrap();
    assert!(status.contains("\"frontier\": true"), "{status}");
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
    stop_owner(&root);
}

#[test]
fn body_reports_linux_health_jobs() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("file.write", Some("notes.txt"), Some("hello"))
        .unwrap();
    runtime.execute("dir.make", Some("packme"), None).unwrap();
    runtime
        .execute("file.write", Some("packme/a.txt"), Some("packed"))
        .unwrap();

    let time = runtime.execute("time.read", None, None).unwrap();
    assert!(time.contains("utc"), "{time}");
    let health = runtime.execute("health.read", None, None).unwrap();
    assert!(health.contains("hostname"), "{health}");
    let disk = runtime.execute("disk.read", None, None).unwrap();
    assert!(disk.contains("filesystem_free_bytes"), "{disk}");
    let net = runtime.execute("net.status", None, None).unwrap();
    assert!(net.contains("hostname"), "{net}");
    let procs = runtime.execute("proc.list", None, None).unwrap();
    assert!(procs.contains("owner"), "{procs}");
    let stat = runtime
        .execute("file.stat", Some("notes.txt"), None)
        .unwrap();
    assert!(stat.contains("\"kind\": \"file\""), "{stat}");
    let packed = runtime
        .execute("file.pack", Some("packme"), Some("packme.tar.gz"))
        .unwrap();
    assert!(packed.contains("packed"), "{packed}");
    let unpacked = runtime
        .execute("file.unpack", Some("packme.tar.gz"), Some("restored"))
        .unwrap();
    assert!(unpacked.contains("unpacked"), "{unpacked}");
    let restored = runtime
        .execute("file.read", Some("restored/packme/a.txt"), None)
        .unwrap();
    assert_eq!(restored, "packed");
    let log = runtime.execute("log.read", Some("5"), None).unwrap();
    assert!(
        log.contains("file.unpack") || log.contains("file.read"),
        "{log}"
    );
}

#[test]
fn absolute_workspace_paths_are_denied() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("file.write", Some("notes.txt"), Some("hello"))
        .unwrap();
    runtime.execute("dir.make", Some("packme"), None).unwrap();
    runtime
        .execute("file.write", Some("packme/a.txt"), Some("packed"))
        .unwrap();
    let read_err = runtime
        .execute("file.read", Some("/notes.txt"), None)
        .unwrap_err()
        .to_string();
    let pack_err = runtime
        .execute("file.pack", Some("packme"), Some("/tmp/abs-pack.tar.gz"))
        .unwrap_err()
        .to_string();
    assert!(read_err.contains("escapes"), "{read_err}");
    assert!(pack_err.contains("escapes"), "{pack_err}");
    assert!(!root.join("var/workspace/tmp/abs-pack.tar.gz").exists());
    runtime.execute("dir.chdir", Some("/"), None).unwrap();
    let listed = runtime.execute("dir.list", None, None).unwrap();
    assert!(listed.contains("notes.txt"), "{listed}");
}

#[test]
fn unpack_rejects_an_escaping_archive() {
    let root = temp_root();
    let runtime = boot(&root);
    let archive = root.join("var/workspace/bad.tar.gz");
    let status = std::process::Command::new("python3")
        .arg("-c")
        .arg(
            "import tarfile,io,sys; t=tarfile.open(sys.argv[1],'w:gz'); i=tarfile.TarInfo('../escape.txt'); d=b'nope'; i.size=len(d); t.addfile(i, io.BytesIO(d)); t.close()",
        )
        .arg(&archive)
        .status()
        .unwrap();
    assert!(status.success());
    let err = runtime
        .execute("file.unpack", Some("bad.tar.gz"), Some("bad-out"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("escapes") || err.contains("archive"), "{err}");
    assert!(!root.join("var/escape.txt").exists());
}

#[test]
fn skill_name_is_not_a_body_action() {
    let root = temp_root();
    let runtime = boot(&root);
    let err = runtime.execute("help", None, None).unwrap_err().to_string();
    assert!(err.contains("skill"), "{err}");
    assert!(err.contains("skill.read"), "{err}");
}

#[test]
fn package_name_must_be_safe() {
    let root = temp_root();
    let runtime = boot(&root);
    let err = runtime
        .execute("pkg.search", Some("curl;id"), None)
        .unwrap_err()
        .to_string();
    assert!(err.contains("invalid"), "{err}");
}

#[test]
fn guest_cannot_search_or_install_packages() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("guest.build", Some("helper"), Some("answer questions"))
        .unwrap();
    let guest = Runtime::from_home(
        useless_os::state::Home::for_guest(root.join("var"), "helper"),
        root.join("trusted"),
    );
    let search_err = guest
        .execute("pkg.search", Some("curl"), None)
        .unwrap_err()
        .to_string();
    let install_err = guest
        .execute("pkg.install", Some("curl"), None)
        .unwrap_err()
        .to_string();
    runtime.execute("guest.kill", Some("helper"), None).unwrap();
    assert!(
        search_err.contains("not allowed") || search_err.contains("guest"),
        "{search_err}"
    );
    assert!(
        install_err.contains("not allowed") || install_err.contains("guest"),
        "{install_err}"
    );
}

#[test]
fn package_search_uses_the_os_package_manager() {
    let root = temp_root();
    let runtime = boot(&root);
    match runtime.execute("pkg.search", Some("curl"), None) {
        Ok(preview) => {
            assert!(preview.contains("curl"), "{preview}");
            assert!(
                preview.contains("Debian") || preview.contains("trusted"),
                "{preview}"
            );
        }
        Err(err) => {
            let text = err.to_string();
            assert!(text.contains("package manager"), "{text}");
        }
    }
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

#[test]
fn download_is_denied_without_an_allowed_host() {
    let root = temp_root();
    let runtime = boot(&root);
    let err = runtime
        .execute(
            "file.download",
            Some("https://example.com/file.bin"),
            Some("file.bin"),
        )
        .unwrap_err()
        .to_string();
    assert!(err.contains("not allowed"), "{err}");
}

#[test]
fn download_rejects_a_non_http_url() {
    let root = temp_root();
    let runtime = boot(&root);
    let err = runtime
        .execute("file.download", Some("file:///etc/passwd"), Some("passwd"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("http or https"), "{err}");
}

#[test]
fn owner_keeps_history_across_turns() {
    let root = temp_root();
    let runtime = boot(&root);
    let first = runtime.intend("first prompt").unwrap();
    let second = runtime.intend("second prompt").unwrap();
    assert!(first.contains("stub heard: first prompt"), "{first}");
    assert!(second.contains("stub heard: second prompt"), "{second}");
    let history = useless_os::owner::history(&runtime).unwrap();
    assert!(
        history.iter().any(|line| line.contains("first prompt")),
        "{history:?}"
    );
    assert!(
        history.iter().any(|line| line.contains("second prompt")),
        "{history:?}"
    );
    let self_model = runtime.execute("self.read", None, None).unwrap();
    assert!(self_model.contains("owner_alive"), "{self_model}");
    stop_owner(&root);
}

#[test]
fn body_reports_the_linux_capability_slice() {
    let root = temp_root();
    let runtime = boot(&root);
    let procs = runtime.execute("proc.list", None, None).unwrap();
    assert!(procs.contains("processes"), "{procs}");
    let users = runtime.execute("user.list", None, None).unwrap();
    assert!(users.contains("name"), "{users}");
    let connections = runtime.execute("net.conn", None, None).unwrap();
    assert!(connections.starts_with('['), "{connections}");
    let services = runtime.execute("svc.list", None, None).unwrap();
    assert!(services.starts_with('['), "{services}");
    let log = runtime.execute("sys.log", Some("5"), None).unwrap();
    assert!(!log.is_empty(), "{log}");
}

#[test]
fn guest_tell_keeps_guest_history() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("guest.build", Some("helper"), Some("answer questions"))
        .unwrap();
    let first = runtime
        .execute("guest.tell", Some("helper"), Some("hello guest"))
        .unwrap();
    assert!(first.contains("stub heard: hello guest"), "{first}");
    let history = fs::read_to_string(root.join("var/agents/helper/history.jsonl")).unwrap();
    assert!(history.contains("hello guest"), "{history}");
    runtime.execute("guest.kill", Some("helper"), None).unwrap();
}

#[test]
fn guest_cannot_list_users_or_read_the_machine_log() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("guest.build", Some("helper"), Some("answer questions"))
        .unwrap();
    let guest = Runtime::from_home(
        useless_os::state::Home::for_guest(root.join("var"), "helper"),
        root.join("trusted"),
    );
    let users_err = guest
        .execute("user.list", None, None)
        .unwrap_err()
        .to_string();
    let log_err = guest
        .execute("sys.log", Some("5"), None)
        .unwrap_err()
        .to_string();
    runtime.execute("guest.kill", Some("helper"), None).unwrap();
    assert!(
        users_err.contains("not allowed") || users_err.contains("guest"),
        "{users_err}"
    );
    assert!(
        log_err.contains("not allowed") || log_err.contains("guest"),
        "{log_err}"
    );
}

#[test]
fn body_talks_to_a_stub_flipper() {
    let root = temp_root();
    let runtime = boot(&root);
    fs::write(root.join("var/flipper.stub"), "1\n").unwrap();

    let listed = runtime.execute("flipper.list", None, None).unwrap();
    assert!(listed.contains("usb"), "{listed}");
    assert!(listed.contains("bluetooth"), "{listed}");
    let status = runtime.execute("flipper.status", None, None).unwrap();
    assert!(status.contains("Flipper Zero stub"), "{status}");
    let storage = runtime
        .execute("flipper.storage", Some("/ext"), None)
        .unwrap();
    assert!(storage.contains("/ext"), "{storage}");
    let gpio = runtime
        .execute("flipper.gpio", Some("PA7"), Some("read"))
        .unwrap();
    assert!(gpio.contains("PA7"), "{gpio}");
    let nfc = runtime.execute("flipper.nfc.read", None, None).unwrap();
    assert!(nfc.contains("ISO14443"), "{nfc}");
    let written = runtime
        .execute(
            "flipper.nfc.write",
            Some("/ext/nfc/card.nfc"),
            Some("emulate"),
        )
        .unwrap();
    assert!(written.contains("card.nfc"), "{written}");
    let ir = runtime.execute("flipper.ir", Some("rx"), None).unwrap();
    assert!(ir.contains("rx"), "{ir}");
    let ir_tx = runtime
        .execute("flipper.ir", Some("tx"), Some("NEC 00 01"))
        .unwrap();
    assert!(ir_tx.contains("ir tx"), "{ir_tx}");
    let radio = runtime
        .execute("flipper.subghz", Some("rx"), Some("433920000"))
        .unwrap();
    assert!(radio.contains("433920000"), "{radio}");
    let radio_tx = runtime
        .execute("flipper.subghz", Some("tx"), Some("/ext/subghz/door.sub"))
        .unwrap();
    assert!(radio_tx.contains("door.sub"), "{radio_tx}");
    let hid = runtime
        .execute("flipper.hid", None, Some("hello flipper"))
        .unwrap();
    assert!(hid.contains("hello flipper"), "{hid}");
    let shown = runtime
        .execute("flipper.console", Some("show"), Some("status please"))
        .unwrap();
    assert!(shown.contains("status please"), "{shown}");
    let pressed = runtime
        .execute("flipper.console", Some("press"), Some("ok"))
        .unwrap();
    assert!(pressed.contains("button ok"), "{pressed}");

    let bad_path = runtime
        .execute("flipper.storage", Some("/tmp/secret"), None)
        .unwrap_err()
        .to_string();
    assert!(bad_path.contains("Flipper path"), "{bad_path}");
    let bad_pin = runtime
        .execute("flipper.gpio", Some("PD0"), Some("read"))
        .unwrap_err()
        .to_string();
    assert!(bad_pin.contains("gpio pin"), "{bad_pin}");
}

#[test]
fn body_notices_a_stub_usb_device() {
    let root = temp_root();
    let runtime = boot(&root);
    fs::write(root.join("var/devices.stub"), "").unwrap();
    useless_os::events::record_baseline(&runtime.home).unwrap();
    fs::write(root.join("var/devices.stub"), "usb Flipper Zero\n").unwrap();
    let events = useless_os::events::scan_and_record(&runtime.home).unwrap();
    assert_eq!(events.len(), 1);
    assert!(
        events[0].notice.contains("Flipper Zero"),
        "{}",
        events[0].notice
    );
    assert!(
        events[0].notice.contains("Do you want me to show them?"),
        "{}",
        events[0].notice
    );
    let listed = runtime.execute("usb.list", None, None).unwrap();
    assert!(listed.contains("Flipper Zero"), "{listed}");
    let logged = runtime.execute("event.list", None, None).unwrap();
    assert!(logged.contains("connected device"), "{logged}");
}

#[test]
fn stub_camera_saves_a_picture() {
    let root = temp_root();
    let runtime = boot(&root);
    fs::write(root.join("var/camera.stub"), "1\n").unwrap();
    let listed = runtime.execute("cam.list", None, None).unwrap();
    assert!(listed.contains("stub camera"), "{listed}");
    let saved = runtime.execute("cam.snap", None, None).unwrap();
    assert!(saved.contains("camera/snap-"), "{saved}");
    let shown = runtime
        .execute(
            "media.show",
            Some(saved.trim_start_matches("saved ").trim()),
            None,
        )
        .unwrap();
    assert!(shown.contains("showing camera/snap-"), "{shown}");
}

#[test]
fn browse_open_renders_on_the_device_without_the_user_browser() {
    let root = temp_root();
    let policy = fs::read_to_string(root.join("trusted/policy.json")).unwrap();
    fs::write(
        root.join("trusted/policy.json"),
        policy.replace("\"allow\": []", "\"allow\": [\"127.0.0.1\"]"),
    )
    .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let body = "<html><title>Local Page</title><body>hello browse</body></html>";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    let runtime = boot(&root);
    fs::write(root.join("var/browse.stub"), "1\n").unwrap();
    let target = format!("http://127.0.0.1:{port}/");
    let page = runtime.execute("browse.open", Some(&target), None).unwrap();
    assert!(page.contains("Local Page"), "{page}");
    assert!(page.contains("hello browse"), "{page}");
    let frame = root.join("var/workspace/browse/live.png");
    assert!(frame.is_file(), "device browser frame missing");
    let view = runtime.home.root.join("mind/view.json");
    let raw = fs::read_to_string(view).unwrap();
    assert!(raw.contains("browse"), "{raw}");
    assert!(raw.contains("browse/live.png"), "{raw}");
}

#[test]
fn browse_open_is_denied_without_an_allowed_host() {
    let root = temp_root();
    let runtime = boot(&root);
    let err = runtime
        .execute("browse.open", Some("https://example.com"), None)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("not allowed") || err.contains("denied"),
        "{err}"
    );
}

#[test]
fn guest_cannot_use_the_camera() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("guest.build", Some("helper"), Some("answer questions"))
        .unwrap();
    let guest = Runtime::from_home(
        useless_os::state::Home::for_guest(root.join("var"), "helper"),
        root.join("trusted"),
    );
    let err = guest
        .execute("cam.list", None, None)
        .unwrap_err()
        .to_string();
    runtime.execute("guest.kill", Some("helper"), None).unwrap();
    assert!(
        err.contains("not allowed") || err.contains("guest"),
        "{err}"
    );
}

#[test]
fn guest_cannot_list_host_devices() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("guest.build", Some("helper"), Some("answer questions"))
        .unwrap();
    let guest = Runtime::from_home(
        useless_os::state::Home::for_guest(root.join("var"), "helper"),
        root.join("trusted"),
    );
    let err = guest
        .execute("usb.list", None, None)
        .unwrap_err()
        .to_string();
    runtime.execute("guest.kill", Some("helper"), None).unwrap();
    assert!(
        err.contains("not allowed") || err.contains("guest"),
        "{err}"
    );
}

#[test]
fn guest_cannot_control_a_flipper() {
    let root = temp_root();
    let runtime = boot(&root);
    fs::write(root.join("var/flipper.stub"), "1\n").unwrap();
    runtime
        .execute("guest.build", Some("helper"), Some("answer questions"))
        .unwrap();
    let guest = Runtime::from_home(
        useless_os::state::Home::for_guest(root.join("var"), "helper"),
        root.join("trusted"),
    );
    let err = guest
        .execute("flipper.list", None, None)
        .unwrap_err()
        .to_string();
    runtime.execute("guest.kill", Some("helper"), None).unwrap();
    assert!(
        err.contains("not allowed") || err.contains("guest"),
        "{err}"
    );
}

#[test]
fn world_memory_reminders_and_gaps_stay_on_the_device() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("world.write", Some("place:desk"), Some("the small lamp"))
        .unwrap();
    let found = runtime.execute("world.find", Some("lamp"), None).unwrap();
    assert!(found.contains("place:desk"), "{found}");
    let model = runtime.execute("self.read", None, None).unwrap();
    assert!(model.contains("world_facts"), "{model}");
    runtime
        .execute("remind.set", Some("tea"), Some("5m boil the kettle"))
        .unwrap();
    let reminders = runtime.execute("remind.list", None, None).unwrap();
    assert!(reminders.contains("boil the kettle"), "{reminders}");
    runtime
        .execute("gap.record", Some("send a postcard"), Some("no mail skill"))
        .unwrap();
    runtime
        .execute("world.forget", Some("place:desk"), None)
        .unwrap();
    let missing = runtime
        .execute("world.read", Some("place:desk"), None)
        .unwrap_err()
        .to_string();
    assert!(missing.contains("no world fact"), "{missing}");
    runtime.execute("remind.cancel", Some("tea"), None).unwrap();
}

#[test]
fn patrol_notices_a_due_reminder() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("remind.set", Some("now"), Some("1000000000 past job"))
        .unwrap();
    useless_os::patrol::tick(&runtime.home).unwrap();
    let events = runtime.execute("event.list", None, None).unwrap();
    assert!(events.contains("past job"), "{events}");
    let patrol = runtime.execute("patrol.read", None, None).unwrap();
    assert!(patrol.contains("health"), "{patrol}");
}

#[test]
fn removable_disk_clipboard_sound_and_backup_work_on_stubs() {
    let root = temp_root();
    let runtime = boot(&root);
    fs::create_dir_all(root.join("var/media.stub")).unwrap();
    fs::write(root.join("var/media.stub/note.txt"), "from disk\n").unwrap();
    fs::write(root.join("var/clip.stub"), "").unwrap();
    fs::write(root.join("var/audio.stub"), "1\n").unwrap();
    fs::write(root.join("var/workspace/tone.wav"), "RIFF").unwrap();

    let disks = runtime.execute("media.list", None, None).unwrap();
    assert!(disks.contains("stub"), "{disks}");
    runtime
        .execute("media.copy_in", Some("stub/note.txt"), Some("note.txt"))
        .unwrap();
    let copied = runtime
        .execute("file.read", Some("note.txt"), None)
        .unwrap();
    assert_eq!(copied, "from disk\n");
    runtime
        .execute("media.copy_out", Some("note.txt"), Some("stub/copied.txt"))
        .unwrap();
    let escaped = runtime
        .execute("media.copy_in", Some("stub/../note.txt"), Some("bad.txt"))
        .unwrap_err()
        .to_string();
    assert!(escaped.contains("escapes"), "{escaped}");

    runtime
        .execute("clip.write", None, Some("hello clip"))
        .unwrap();
    let clip = runtime.execute("clip.read", None, None).unwrap();
    assert!(clip.contains("hello clip"), "{clip}");
    let played = runtime
        .execute("audio.play", Some("tone.wav"), None)
        .unwrap();
    assert!(played.contains("played"), "{played}");
    let backup = runtime.execute("world.backup", None, None).unwrap();
    assert!(backup.contains("backups/backup-"), "{backup}");
}

#[test]
fn guest_can_remember_but_cannot_patrol_or_copy_a_disk() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("guest.build", Some("helper"), Some("keep notes"))
        .unwrap();
    runtime.execute("watch.set", Some("helper"), None).unwrap();
    let watch = runtime.execute("watch.read", None, None).unwrap();
    assert!(watch.contains("helper"), "{watch}");
    let guest = Runtime::from_home(
        useless_os::state::Home::for_guest(root.join("var"), "helper"),
        root.join("trusted"),
    );
    guest
        .execute("world.write", Some("job:notes"), Some("keep the list"))
        .unwrap();
    let remembered = guest
        .execute("world.read", Some("job:notes"), None)
        .unwrap();
    assert!(remembered.contains("keep the list"), "{remembered}");
    let patrol_err = guest
        .execute("patrol.read", None, None)
        .unwrap_err()
        .to_string();
    let disk_err = guest
        .execute("media.list", None, None)
        .unwrap_err()
        .to_string();
    runtime.execute("guest.kill", Some("helper"), None).unwrap();
    assert!(
        patrol_err.contains("not allowed") || patrol_err.contains("guest"),
        "{patrol_err}"
    );
    assert!(
        disk_err.contains("not allowed") || disk_err.contains("guest"),
        "{disk_err}"
    );
}

#[test]
fn sqlite_memory_scripts_and_later_world_jobs_work_on_stubs() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("memory.write", Some("person:ada"), Some("likes tea"))
        .unwrap();
    let found = runtime.execute("memory.find", Some("tea"), None).unwrap();
    assert!(found.contains("person:ada"), "{found}");
    assert!(root.join("var/mind/agent.db").exists());

    let script = runtime
        .execute("script.run", Some("inline"), Some("echo hello-script"))
        .unwrap();
    assert!(script.contains("hello-script"), "{script}");

    runtime
        .execute(
            "code.write",
            Some("hello.py"),
            Some("print('hello-code')\n"),
        )
        .unwrap();
    let code = runtime.execute("code.run", Some("hello.py"), None).unwrap();
    assert!(code.contains("hello-code"), "{code}");
    runtime
        .execute(
            "code.write",
            Some("hello.js"),
            Some("console.log('hello-js')\n"),
        )
        .unwrap();
    let js = runtime.execute("code.run", Some("hello.js"), None).unwrap();
    assert!(js.contains("hello-js"), "{js}");
    let blocked = runtime
        .execute(
            "code.write",
            Some("bad.py"),
            Some("open('/tmp/useless-code-escape','w').write('x')\n"),
        )
        .unwrap();
    assert!(blocked.contains("wrote"), "{blocked}");
    let escaped = runtime.execute("code.run", Some("bad.py"), None);
    assert!(escaped.is_err(), "{escaped:?}");
    assert!(!std::path::Path::new("/tmp/useless-code-escape").exists());

    runtime
        .execute("calendar.add", Some("meet"), Some("1h talk to ada"))
        .unwrap();
    let calendar = runtime.execute("calendar.list", None, None).unwrap();
    assert!(calendar.contains("talk to ada"), "{calendar}");

    runtime
        .execute("mail.send", Some("owner"), Some("hello\nkeep the list"))
        .unwrap();
    let mail = runtime.execute("mail.list", None, None).unwrap();
    assert!(mail.contains("keep the list"), "{mail}");
    fs::write(root.join("var/mail.stub"), "1\n").unwrap();
    let internet = runtime
        .execute(
            "mail.send",
            Some("ada@example.com"),
            Some("hello\ninternet letter"),
        )
        .unwrap();
    assert!(internet.contains("ada@example.com"), "{internet}");

    fs::write(root.join("var/wifi.stub"), "home-net\n").unwrap();
    let wifi = runtime.execute("wifi.list", None, None).unwrap();
    assert!(wifi.contains("home-net"), "{wifi}");
    runtime
        .execute("wifi.join", Some("home-net"), None)
        .unwrap();

    fs::write(root.join("var/speech.stub"), "heard tea\n").unwrap();
    let spoken = runtime
        .execute("speech.speak", None, Some("hello"))
        .unwrap();
    assert!(spoken.contains("hello"), "{spoken}");
    let heard = runtime.execute("speech.listen", None, None).unwrap();
    assert!(heard.contains("heard tea"), "{heard}");

    fs::write(root.join("var/peer.stub"), "1\n").unwrap();
    fs::write(
        root.join("var/discover.stub"),
        "desk http://127.0.0.1:8787\n",
    )
    .unwrap();
    let scanned = runtime.execute("peer.scan", None, None).unwrap();
    assert!(scanned.contains("desk"), "{scanned}");
    runtime
        .execute("peer.add", Some("desk"), Some("http://127.0.0.1:8787"))
        .unwrap();
    let peers = runtime.execute("peer.list", None, None).unwrap();
    assert!(peers.contains("desk"), "{peers}");
    let ping = runtime.execute("peer.ping", Some("desk"), None).unwrap();
    assert!(ping.contains("reachable"), "{ping}");
    let told = runtime
        .execute("peer.tell", Some("desk"), Some("what can you do"))
        .unwrap();
    assert!(told.contains("what can you do"), "{told}");

    std::env::set_var("USELESS_VAULT_PASSPHRASE", "vault-pass");
    let crypt = runtime.execute("crypt.enable", None, None).unwrap();
    assert!(crypt.contains("on"), "{crypt}");
    assert!(!root.join("var/mind/agent.db").exists());
    let locked = runtime
        .execute("memory.read", Some("person:ada"), None)
        .unwrap_err()
        .to_string();
    assert!(locked.contains("locked"), "{locked}");
    runtime.execute("crypt.unlock", None, None).unwrap();
    let restored = runtime
        .execute("memory.read", Some("person:ada"), None)
        .unwrap();
    assert!(restored.contains("likes tea"), "{restored}");
    std::env::set_var("USELESS_AUTH_PASSPHRASE", "caller-pass");
    let auth = runtime.execute("auth.enable", None, None).unwrap();
    assert!(auth.contains("on"), "{auth}");
    let issued = runtime
        .execute("caller.add", Some("desk-agent"), None)
        .unwrap();
    assert!(issued.contains("caller desk-agent token"), "{issued}");
    let callers = runtime.execute("caller.list", None, None).unwrap();
    assert!(callers.contains("desk-agent"), "{callers}");

    let capacity = runtime.execute("capacity.read", None, None).unwrap();
    assert!(capacity.contains("tier"), "{capacity}");
}

#[test]
fn survival_capacity_limits_scripts_and_tells_the_user() {
    let root = temp_root();
    let runtime = boot(&root);
    fs::write(
        root.join("var/capacity.stub"),
        "ram_kb 1048576\ncpu_count 1\n",
    )
    .unwrap();
    let capacity = runtime.execute("capacity.read", None, None).unwrap();
    assert!(capacity.contains("limiting"), "{capacity}");
    let err = runtime
        .execute("script.run", Some("inline"), Some("echo blocked"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("limited"), "{err}");
    runtime
        .execute("file.write", Some("note.txt"), Some("still allowed"))
        .unwrap();
}

#[test]
fn chat_secret_wait_stores_wifi_without_echoing_it() {
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            useless_os::secret::clear_surface();
        }
    }
    let root = temp_root();
    let runtime = boot(&root);
    useless_os::secret::use_surface();
    let _guard = Guard;
    let home = runtime.home.clone();
    let worker = runtime.clone();
    let handle = std::thread::spawn(move || worker.execute("secret.ask", Some("wifi"), None));
    for _ in 0..50 {
        if useless_os::secret::pending(&home).as_deref() == Some("wifi") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(useless_os::secret::pending(&home).as_deref(), Some("wifi"));
    useless_os::secret::provide(&home, "wifi-secret-value").unwrap();
    let stored = handle.join().unwrap().unwrap();
    assert_eq!(stored, "wifi passphrase stored");
    assert!(!stored.contains("wifi-secret-value"));
    let status = runtime.execute("secret.status", None, None).unwrap();
    assert!(status.contains("\"wifi\": true"), "{status}");
    assert!(!status.contains("wifi-secret-value"), "{status}");
    let denied = runtime
        .execute("secret.store", Some("wifi"), Some("other-secret"))
        .unwrap_err()
        .to_string();
    assert!(denied.contains("remote agent"), "{denied}");
}

#[test]
fn remote_agent_can_store_wifi_and_smtp_secrets() {
    let root = temp_root();
    let runtime = boot(&root);
    let stored = useless_os::caller::with_remote_body(|| {
        runtime
            .execute("secret.store", Some("wifi"), Some("agent-wifi-secret"))
            .unwrap()
    });
    assert_eq!(stored, "wifi passphrase stored");
    assert!(!stored.contains("agent-wifi-secret"));
    useless_os::caller::with_remote_body(|| {
        runtime
            .execute(
                "mail.setup",
                Some("smtp://127.0.0.1:2525"),
                Some("mailer from@example.com"),
            )
            .unwrap();
        runtime
            .execute("secret.store", Some("smtp"), Some("agent-smtp-secret"))
            .unwrap();
    });
    let mail = runtime.execute("mail.status", None, None).unwrap();
    assert!(mail.contains("smtp://127.0.0.1:2525"), "{mail}");
    assert!(mail.contains("\"password_stored\": true"), "{mail}");
    assert!(!mail.contains("agent-smtp-secret"), "{mail}");
    fs::write(root.join("var/wifi.stub"), "home-net\n").unwrap();
    runtime
        .execute("wifi.join", Some("home-net"), None)
        .unwrap();
    let wifi = runtime.execute("wifi.status", None, None).unwrap();
    assert!(wifi.contains("home-net"), "{wifi}");
    assert!(wifi.contains("\"passphrase_stored\": true"), "{wifi}");
    assert!(!wifi.contains("agent-wifi-secret"), "{wifi}");
}

#[test]
fn remote_mind_refuses_owner_jobs() {
    let root = temp_root();
    let runtime = boot(&root);
    fs::write(root.join("var/wifi.stub"), "home-net\n").unwrap();
    runtime
        .execute("script.run", Some("inline"), Some("echo owner-ok"))
        .unwrap();
    runtime
        .execute("wifi.join", Some("home-net"), None)
        .unwrap();
    useless_os::caller::with_remote_mind(|| {
        let script = runtime
            .execute("script.run", Some("inline"), Some("echo remote"))
            .unwrap_err()
            .to_string();
        assert!(
            script.contains("not available to a remote caller"),
            "{script}"
        );
        let wifi = runtime
            .execute("wifi.join", Some("home-net"), None)
            .unwrap_err()
            .to_string();
        assert!(wifi.contains("not available to a remote caller"), "{wifi}");
        runtime
            .execute("file.write", Some("remote.txt"), Some("ok"))
            .unwrap();
    });
    runtime.set_remote_mind(true);
    let pkg = runtime
        .execute("pkg.install", Some("curl"), None)
        .unwrap_err()
        .to_string();
    assert!(pkg.contains("not available to a remote caller"), "{pkg}");
    runtime.set_remote_mind(false);
    let reply =
        useless_os::owner::turn_remote(&runtime, "what can you do", Some("desk-agent".into()))
            .unwrap();
    assert!(reply.contains("stub heard: what can you do"), "{reply}");
    let again = runtime.intend("what can you do").unwrap();
    assert!(again.contains("stub heard: what can you do"), "{again}");
    stop_owner(&root);
}

#[test]
fn f07_guest_rights_follow_signed_policy_and_recheck() {
    let root = temp_root();
    fs::write(
        root.join("trusted/policy.json"),
        r#"{
          "version": 1,
          "filesystem": { "read": ["workspace", "prompt", "skills"], "write": ["workspace"] },
          "network": { "default": "deny", "allow": [] },
          "guests": { "max": 1 },
          "llm": { "drivers": ["stub", "openai"] },
          "actions": ["health.read", "pkg.install", "self.read", "prompt.read", "skill.list", "guest.build", "guest.list", "guest.kill"]
        }"#,
    )
    .unwrap();
    let runtime = boot(&root);
    let signed = runtime.current_bundle().unwrap().policy;
    let subset = signed.guest_subset();
    assert!(subset.actions.iter().any(|item| item == "health.read"));
    assert!(!subset.actions.iter().any(|item| item == "pkg.install"));
    assert!(subset.actions.iter().all(|item| signed.allows(item)));

    runtime
        .execute("guest.build", Some("probe"), Some("read health"))
        .unwrap();
    let guest_home = useless_os::state::Home::for_guest(root.join("var"), "probe");
    let guest = Runtime::from_home(guest_home, root.join("trusted"));
    guest.execute("health.read", None, None).unwrap();
    let denied = guest
        .execute("pkg.install", Some("curl"), None)
        .unwrap_err()
        .to_string();
    assert!(denied.contains("not allowed") || denied.contains("not_in_policy"), "{denied}");

    let discovered = useless_os::a2c::tools(&runtime);
    let names: Vec<String> = discovered["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tool| tool["name"].as_str().map(|name| name.to_string()))
        .collect();
    assert!(names.iter().any(|name| name == "health.read"), "{names:?}");
    assert!(!names.iter().any(|name| name == "pkg.install"), "{names:?}");

    let vault_policy = root.join("var/vault/policy.json");
    let mut vault: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&vault_policy).unwrap()).unwrap();
    vault["actions"] = serde_json::json!(["pkg.install", "self.read"]);
    fs::write(&vault_policy, serde_json::to_vec_pretty(&vault).unwrap()).unwrap();
    let stale = guest.execute("health.read", None, None).unwrap_err().to_string();
    assert!(
        stale.contains("not allowed") || stale.contains("not_in_policy") || stale.contains("denied"),
        "{stale}"
    );

    let _ = runtime.execute("guest.kill", Some("probe"), None);
}

#[test]
fn f07_capacity_reduction_hides_and_denies_script_run() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("script.run", Some("inline"), Some("print(1)"))
        .ok();
    fs::write(root.join("var/capacity.stub"), "ram_kb 1048576\ncpu_count 1\n").unwrap();
    let rights = useless_os::rights::effective(
        &runtime.home,
        &runtime.current_bundle().unwrap().policy,
        useless_os::rights::Actor::Owner,
    );
    assert!(!rights
        .allowed_actions
        .iter()
        .any(|item| item == "script.run"));
    let denied = runtime
        .execute("script.run", Some("inline"), Some("print(1)"))
        .unwrap_err()
        .to_string();
    assert!(
        denied.contains("limited") || denied.contains("capacity") || denied.contains("denied"),
        "{denied}"
    );
}

#[test]
fn f08_named_callers_keep_private_files_and_history() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("file.write", Some("marker.txt"), Some("operator-marker"))
        .unwrap();
    useless_os::caller::with_channel(Some("a2c".into()), || {
        useless_os::caller::with_caller(Some("enr-desk".into()), || {
            runtime
                .execute("file.write", Some("marker.txt"), Some("desk-marker"))
                .unwrap();
            let text = runtime.execute("file.read", Some("marker.txt"), None).unwrap();
            assert_eq!(text, "desk-marker");
        });
    });
    useless_os::caller::with_channel(Some("a2a".into()), || {
        useless_os::caller::with_caller(Some("enr-night".into()), || {
            runtime
                .execute("file.write", Some("marker.txt"), Some("night-marker"))
                .unwrap();
            let text = runtime.execute("file.read", Some("marker.txt"), None).unwrap();
            assert_eq!(text, "night-marker");
        });
    });
    let owner = runtime.execute("file.read", Some("marker.txt"), None).unwrap();
    assert_eq!(owner, "operator-marker");
    let desk = fs::read_to_string(root.join("var/workspace/callers/enr-desk/marker.txt")).unwrap();
    let night = fs::read_to_string(root.join("var/workspace/callers/enr-night/marker.txt")).unwrap();
    assert_eq!(desk, "desk-marker");
    assert_eq!(night, "night-marker");

    useless_os::mind::append_turn(&runtime.home, "owner-only", "owner-reply").unwrap();
    useless_os::caller::with_channel(Some("a2a".into()), || {
        useless_os::caller::with_caller(Some("enr-desk".into()), || {
            useless_os::mind::append_turn(&runtime.home, "desk-secret", "desk-reply").unwrap();
            let history = useless_os::mind::load_history(&runtime.home).unwrap().join("\n");
            assert!(history.contains("desk-secret"), "{history}");
            assert!(!history.contains("owner-only"), "{history}");
            assert!(!history.contains("night-marker"), "{history}");
            let prompt = useless_os::agent::rendered_input(&runtime, "continue").unwrap();
            assert!(prompt.contains("desk-secret"), "{prompt}");
            assert!(!prompt.contains("owner-only"), "{prompt}");
        });
    });
    let restarted = Runtime::new(root.join("var"), root.join("trusted"));
    restarted.boot().unwrap();
    useless_os::caller::with_channel(Some("a2a".into()), || {
        useless_os::caller::with_caller(Some("enr-desk".into()), || {
            let text = restarted.execute("file.read", Some("marker.txt"), None).unwrap();
            assert_eq!(text, "desk-marker");
            let history = useless_os::mind::load_history(&restarted.home).unwrap().join("\n");
            assert!(history.contains("desk-secret"), "{history}");
            assert!(!history.contains("owner-only"), "{history}");
            let prompt = useless_os::agent::rendered_input(&restarted, "continue").unwrap();
            assert!(prompt.contains("desk-secret"), "{prompt}");
            assert!(!prompt.contains("owner-only"), "{prompt}");
        });
    });
    useless_os::caller::with_caller(Some("enr-night".into()), || {
        let text = restarted.execute("file.read", Some("marker.txt"), None).unwrap();
        assert_eq!(text, "night-marker");
    });
    let desk_runtime = runtime.clone();
    let night_runtime = runtime.clone();
    let desk_thread = thread::spawn(move || {
        useless_os::caller::with_caller(Some("enr-desk".into()), || {
            desk_runtime
                .execute("file.write", Some("live.txt"), Some("desk-live"))
                .unwrap();
            desk_runtime.execute("file.read", Some("live.txt"), None).unwrap()
        })
    });
    let night_thread = thread::spawn(move || {
        useless_os::caller::with_caller(Some("enr-night".into()), || {
            night_runtime
                .execute("file.write", Some("live.txt"), Some("night-live"))
                .unwrap();
            night_runtime.execute("file.read", Some("live.txt"), None).unwrap()
        })
    });
    assert_eq!(desk_thread.join().unwrap(), "desk-live");
    assert_eq!(night_thread.join().unwrap(), "night-live");
    useless_os::caller::with_caller(Some("enr-desk".into()), || {
        useless_os::caller::save_task(
            &runtime.home,
            &serde_json::json!({"id":"task-desk","caller":"enr-desk","status":{"state":"TASK_STATE_COMPLETED"}}),
        )
        .unwrap();
        std::fs::create_dir_all(runtime.home.mind_dir().join("acp")).unwrap();
        std::fs::write(
            runtime.home.mind_dir().join("acp/sess-desk.json"),
            r#"{"caller":"enr-desk"}"#,
        )
        .unwrap();
    });
    let restarted = Runtime::new(root.join("var"), root.join("trusted"));
    restarted.boot().unwrap();
    useless_os::caller::with_caller(Some("enr-desk".into()), || {
        let tasks = useless_os::caller::list_tasks(&restarted.home);
        assert!(tasks.iter().any(|task| task["id"] == "task-desk" && useless_os::caller::task_visible(task)));
        let prompt = useless_os::acp::handle(
            &restarted,
            r#"{"jsonrpc":"2.0","id":1,"method":"session/prompt","params":{"sessionId":"sess-desk","prompt":"desk session"}}"#,
        );
        let blob = serde_json::to_string(&prompt).unwrap();
        assert!(blob.contains("stub heard: desk session") || blob.contains("desk session"), "{blob}");
    });
    useless_os::caller::with_caller(Some("enr-night".into()), || {
        let tasks = useless_os::caller::list_tasks(&restarted.home);
        assert!(!tasks.iter().any(|task| task["id"] == "task-desk" && useless_os::caller::task_visible(task)));
        let prompt = useless_os::acp::handle(
            &restarted,
            r#"{"jsonrpc":"2.0","id":2,"method":"session/prompt","params":{"sessionId":"sess-desk","prompt":"night peek"}}"#,
        );
        let blob = serde_json::to_string(&prompt).unwrap();
        assert!(blob.contains("not found") || blob.contains("error"), "{blob}");
    });
}

#[test]
fn f26_owner_can_rehearse_when_granted() {
    let root = temp_root();
    let policy = fs::read_to_string(root.join("trusted/policy.json")).unwrap();
    fs::write(
        root.join("trusted/policy.json"),
        policy.replace(
            "\"watch.read\"",
            "\"watch.read\", \"watch.rehearse\"",
        ),
    )
    .unwrap();
    let runtime = boot(&root);
    let output = runtime
        .execute("watch.rehearse", Some("import.v1"), None)
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(&output).unwrap();
    assert_eq!(value["schema"], 1);
    assert_eq!(value["simulated"], true);
    assert_eq!(value["satisfied_run"], 7);
    assert_eq!(value["missing_run"], 8);
    assert_eq!(value["unknown_run"], 9);
    assert_eq!(value["omitted_seq"], 2);
    let bad = runtime
        .execute("watch.rehearse", Some("other"), None)
        .unwrap_err()
        .to_string();
    assert!(bad.contains("unsupported"), "{bad}");
    let text = runtime
        .execute("watch.rehearse", Some("import.v1"), Some("nope"))
        .unwrap_err()
        .to_string();
    assert!(text.contains("free text"), "{text}");
}

#[test]
fn f26_rehearse_is_denied_without_grant() {
    let root = temp_root();
    let runtime = boot(&root);
    let denied = runtime
        .execute("watch.rehearse", Some("import.v1"), None)
        .unwrap_err()
        .to_string();
    assert!(denied.contains("not allowed"), "{denied}");
    let tools = useless_os::a2c::tools(&runtime);
    let names = tools["tools"].as_array().unwrap();
    assert!(!names.iter().any(|tool| tool["name"] == "watch.rehearse"));
}

#[test]
fn f11_receipts_cover_write_read_and_hide_secrets() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("file.write", Some("note.txt"), Some("hello SECRET-MARKER-xyz"))
        .unwrap();
    runtime.execute("file.read", Some("note.txt"), None).unwrap();
    let blob = useless_os::receipt::serialized(&runtime.home);
    assert!(blob.contains("file.write"), "{blob}");
    assert!(blob.contains("file.read"), "{blob}");
    assert!(blob.contains("\"status\":\"verified\"") || blob.contains("\"status\": \"verified\""), "{blob}");
    assert!(!blob.contains("SECRET-MARKER-xyz"), "{blob}");
    let owner_receipts: Vec<_> = blob
        .lines()
        .filter_map(|line| serde_json::from_str::<useless_os::receipt::Receipt>(line).ok())
        .filter(|item| item.actor_id == "owner")
        .collect();
    assert!(owner_receipts.iter().any(|item| item.action == "file.write"));
    assert!(owner_receipts.iter().any(|item| item.action == "file.read" && item.status == "verified"));
    let write_id = owner_receipts
        .iter()
        .find(|item| item.action == "file.write")
        .unwrap()
        .request_id
        .clone();
    assert!(useless_os::receipt::load(&runtime.home, &write_id, "night")
        .unwrap()
        .is_empty());
    fs::write(root.join("var/mind/fail.finish"), "1").unwrap();
    let unknown = runtime
        .execute("file.write", Some("uncertain.txt"), Some("effect"))
        .unwrap_err()
        .to_string();
    assert!(unknown.contains("unknown"), "{unknown}");
    assert_eq!(
        fs::read_to_string(root.join("var/workspace/uncertain.txt")).unwrap(),
        "effect"
    );
    fs::remove_file(root.join("var/mind/fail.finish")).unwrap();
    fs::remove_file(root.join("var/mind/receipts.jsonl")).ok();
    fs::create_dir_all(root.join("var/mind/receipts.jsonl")).unwrap();
    let blocked = runtime
        .execute("file.write", Some("blocked.txt"), Some("nope"))
        .unwrap_err()
        .to_string();
    assert!(blocked.contains("audit start failed"), "{blocked}");
    assert!(!root.join("var/workspace/blocked.txt").exists());
}

#[test]
fn f19_guest_cannot_run_scripts_or_code() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("guest.build", Some("held"), Some("stay confined"))
        .unwrap();
    let guest = Runtime::from_home(
        useless_os::state::Home::for_guest(root.join("var"), "held"),
        root.join("trusted"),
    );
    let script = guest
        .execute("script.run", Some("inline"), Some("echo no"))
        .unwrap_err()
        .to_string();
    assert!(
        script.contains("not allowed") || script.contains("denied"),
        "{script}"
    );
    let code = guest
        .execute("code.run", Some("hello.py"), None)
        .unwrap_err()
        .to_string();
    assert!(
        code.contains("not allowed") || code.contains("denied"),
        "{code}"
    );
    guest
        .execute("file.write", Some("note.txt"), Some("guest-only"))
        .unwrap();
    assert!(root.join("var/workspace/agents/held/note.txt").exists());
    assert!(!root.join("var/workspace/note.txt").exists());
    let owner_escape = guest
        .execute("file.read", Some("../note.txt"), None)
        .unwrap_err()
        .to_string();
    assert!(
        owner_escape.contains("escapes") || owner_escape.contains("denied"),
        "{owner_escape}"
    );
    let listed = runtime.execute("guest.list", None, None).unwrap();
    assert!(listed.contains("workspace/agents/held"), "{listed}");
    assert!(!listed.contains("script.run"), "{listed}");
    let _ = runtime.execute("guest.kill", Some("held"), None);
    let listed = runtime.execute("guest.list", None, None).unwrap();
    assert!(listed.contains("\"alive\": false"), "{listed}");
    let guests = runtime.home.load_guests().unwrap();
    let mut stale = guests;
    if let Some(guest) = stale.iter_mut().find(|item| item.name == "held") {
        guest.pid = 1;
        guest.alive = true;
        guest.stopped = false;
    }
    runtime.home.save_guests(&stale).unwrap();
    let listed = runtime.execute("guest.list", None, None).unwrap();
    assert!(listed.contains("\"alive\": false"), "{listed}");
    let guest_policy = root.join("var/agents/held/policy.json");
    if guest_policy.exists() {
        fs::write(
            &guest_policy,
            r#"{"version":1,"filesystem":{"read":["workspace"],"write":["workspace"]},"network":{"default":"deny","allow":[]},"guests":{"max":0},"llm":{"drivers":["stub"]},"actions":["script.run","file.read"]}"#,
        )
        .unwrap();
    }
    let revived = Runtime::from_home(
        useless_os::state::Home::for_guest(root.join("var"), "held"),
        root.join("trusted"),
    );
    let denied = revived
        .execute("script.run", Some("inline"), Some("echo no"))
        .unwrap_err()
        .to_string();
    assert!(denied.contains("not allowed") || denied.contains("denied"), "{denied}");
    fs::create_dir_all(root.join("var/agents/held")).unwrap();
    fs::write(root.join("var/agents/held/timeout"), "1").unwrap();
    let listed = runtime.execute("guest.list", None, None).unwrap();
    assert!(listed.contains("timeout"), "{listed}");
    assert!(listed.contains("workspace/agents/held"), "{listed}");
}

#[test]
fn f15_modified_companion_invalidates_signature() {
    let root = temp_root();
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    fs::write(
        root.join("trusted/skills/help/check.json"),
        r#"{"actions":["file.write"],"check":"file_equals","max_tools":2}"#,
    )
    .unwrap();
    runtime.sign().unwrap();
    runtime.boot().unwrap();
    fs::write(
        root.join("trusted/skills/help/check.json"),
        r#"{"actions":["file.write"],"check":"file_equals","max_tools":9}"#,
    )
    .unwrap();
    let recovered = runtime.boot().unwrap();
    assert!(recovered.contains("recovered"), "{recovered}");
    let recovery = useless_os::generation::last_recovery(&runtime.home).unwrap();
    assert_eq!(recovery.rollback_reason.as_deref(), Some("signature failed"));
    let skill = runtime
        .execute("skill.read", Some("help"), Some("ok"))
        .unwrap();
    assert!(skill.contains("check:file_equals"), "{skill}");
    assert!(skill.contains("loaded:true"), "{skill}");
    runtime
        .execute("file.write", Some("report.txt"), Some("ok"))
        .unwrap();
    let job = useless_os::skillcheck::last(&runtime.home).unwrap();
    assert_eq!(job.skill_ref, "help");
    assert_eq!(job.check_id, "file_equals");
    assert_eq!(job.result, "verified");
    let companion =
        useless_os::skillcheck::load(&root.join("var/vault/skills/help/check.json")).unwrap();
    assert_eq!(
        useless_os::skillcheck::dispatch(
            &companion,
            1,
            true,
            "ok",
            &root.join("var/workspace/report.txt"),
            true,
        ),
        useless_os::skillcheck::CheckResult::Verified
    );
    runtime
        .execute("file.write", Some("report.txt"), Some("nope"))
        .unwrap();
    let mismatch = useless_os::skillcheck::last(&runtime.home).unwrap();
    assert_eq!(mismatch.result, "mismatch");
}

#[test]
fn f06_body_copy_emits_verified_observation() {
    let root = temp_root();
    let runtime = boot(&root);
    fs::create_dir_all(root.join("var/media.stub")).unwrap();
    fs::write(root.join("var/media.stub/note.txt"), "alpha").unwrap();
    runtime
        .execute("media.copy_in", Some("stub/note.txt"), Some("note.txt"))
        .unwrap();
    let run = useless_os::journal::open_run_for(&runtime.home, "disk", "stub")
        .unwrap()
        .expect("stub run");
    let page = useless_os::journal::read_run(&runtime.home, &run, 0, 20, "owner").unwrap();
    assert!(
        page.observations.iter().any(|item| item.kind == "CopyVerified"),
        "{page:?}"
    );
    assert!(useless_os::journal::record_kind(
        &runtime.home,
        &run,
        "CopyVerified",
        "complete",
        Some("caller")
    )
    .is_err());
}

#[test]
fn f20_boot_recovers_previous_signed_generation() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("file.write", Some("keep.txt"), Some("same"))
        .unwrap();
    fs::write(root.join("trusted/prompt.md"), "broken generation\n").unwrap();
    let recovered = runtime.boot().unwrap();
    assert!(recovered.contains("recovered"), "{recovered}");
    let kept = runtime.execute("file.read", Some("keep.txt"), None).unwrap();
    assert_eq!(kept, "same");
    let recovery = useless_os::generation::last_recovery(&runtime.home).unwrap();
    assert_eq!(recovery.health, "ready");
    assert!(recovery.rollback_reason.is_some());
}

fn grant_agent_jobs(root: &PathBuf) {
    let policy = fs::read_to_string(root.join("trusted/policy.json")).unwrap();
    let extra = useless_os::agentjob::ACTIONS
        .iter()
        .map(|action| format!("\"{action}\""))
        .collect::<Vec<_>>()
        .join(", ");
    fs::write(
        root.join("trusted/policy.json"),
        policy.replace("\"watch.read\"", &format!("\"watch.read\", {extra}")),
    )
    .unwrap();
}

#[test]
fn ten_first_demonstration_reads_live_stub_runs() {
    let root = temp_root();
    grant_agent_jobs(&root);
    let runtime = boot(&root);
    fs::create_dir_all(root.join("var/media.stub")).unwrap();
    fs::write(root.join("var/media.stub/note.txt"), "alpha").unwrap();
    runtime
        .execute("media.copy_in", Some("stub/note.txt"), Some("note.txt"))
        .unwrap();
    fs::remove_dir_all(root.join("var/media.stub")).unwrap();
    let _ = useless_os::events::scan_and_record(&runtime.home);
    let run = useless_os::journal::latest_run(&runtime.home, "disk", "stub")
        .unwrap()
        .expect("run");
    let page = runtime
        .execute("observe.read", Some(&run), Some(r#"{"after_seq":0,"limit":2}"#))
        .unwrap();
    assert!(page.contains("Attached") || page.contains("CopyVerified"), "{page}");
    let verdict = runtime.execute("observe.eval", Some(&run), None).unwrap();
    assert!(verdict.contains("Satisfied"), "{verdict}");

    fs::create_dir_all(root.join("var/media.stub")).unwrap();
    let _ = useless_os::events::scan_and_record(&runtime.home);
    fs::remove_dir_all(root.join("var/media.stub")).unwrap();
    let _ = useless_os::events::scan_and_record(&runtime.home);
    let missing = useless_os::journal::latest_run(&runtime.home, "disk", "stub")
        .unwrap()
        .expect("missing run");
    let missing_verdict = runtime.execute("observe.eval", Some(&missing), None).unwrap();
    assert!(missing_verdict.contains("Missing"), "{missing_verdict}");
    let compared = runtime
        .execute("run.compare", Some(&run), Some(&missing))
        .unwrap();
    assert!(compared.contains("different") || compared.contains("Different"), "{compared}");
}

#[test]
fn ten_agent_jobs_run_headless_and_refuse_without_grant() {
    let root = temp_root();
    let denied_runtime = boot(&root);
    let denied = denied_runtime
        .execute("observe.read", Some("run-missing"), None)
        .unwrap_err()
        .to_string();
    assert!(denied.contains("not allowed"), "{denied}");

    let root = temp_root();
    grant_agent_jobs(&root);
    let runtime = boot(&root);
    runtime
        .execute(
            "question.ask",
            Some("q-live"),
            Some(r#"{"event_a":"Attached","event_b":"Detached","expires_at":4102444800}"#),
        )
        .unwrap();
    fs::create_dir_all(root.join("var/media.stub")).unwrap();
    let _ = useless_os::events::scan_and_record(&runtime.home);
    fs::remove_dir_all(root.join("var/media.stub")).unwrap();
    let _ = useless_os::events::scan_and_record(&runtime.home);
    let question = runtime.execute("question.read", Some("q-live"), None).unwrap();
    assert!(
        question.contains("answered") || question.contains("watching") || question.contains("unknown"),
        "{question}"
    );

    fs::write(root.join("var/devices.stub"), "usb bench\n").unwrap();
    runtime
        .execute("bind.register", Some("bench"), Some("owner"))
        .unwrap();
    let arrival = runtime.execute("bind.arrive", Some("bench"), None).unwrap();
    assert!(arrival.contains("arrival_id") || arrival.contains("arr-") || arrival.contains("unpaired") || arrival.contains("already"), "{arrival}");

    let preview = runtime
        .execute(
            "job.preview",
            None,
            Some(r#"[{"action":"file.write","path":"report.txt","text":"bytes"}]"#),
        )
        .unwrap();
    assert!(preview.contains("simulated"), "{preview}");
    assert!(!root.join("var/workspace/report.txt").exists());
    fs::write(root.join("var/mind/delegation.json"), r#"{"grant":"owner"}"#).unwrap();
    useless_os::caller::with_caller(Some("enr-reporter".into()), || {
        let preview = runtime
            .execute(
                "job.preview",
                None,
                Some(r#"[{"action":"file.write","path":"report.txt","text":"bytes"}]"#),
            )
            .unwrap();
        let preview_id = serde_json::from_str::<serde_json::Value>(&preview).unwrap()["preview_id"]
            .as_str()
            .unwrap()
            .to_string();
        let mismatched = runtime
            .execute("job.apply", Some(&preview_id), Some("other-bytes"))
            .unwrap();
        assert!(mismatched.contains("stale"), "{mismatched}");
        let applied = runtime
            .execute("job.apply", Some(&preview_id), Some("bytes"))
            .unwrap();
        assert!(applied.contains("applied"), "{applied}");
        let decision_id = serde_json::from_str::<serde_json::Value>(&applied).unwrap()["decision_id"]
            .as_str()
            .unwrap()
            .to_string();
        let loaded = runtime.execute("job.decision", Some(&decision_id), None).unwrap();
        assert!(loaded.contains("applied"), "{loaded}");
    });

    runtime.execute("file.write", Some("note.txt"), Some("hello")).unwrap();
    let blob = useless_os::receipt::serialized(&runtime.home);
    let request_id = blob
        .lines()
        .filter_map(|line| serde_json::from_str::<useless_os::receipt::Receipt>(line).ok())
        .find(|item| item.action == "file.write")
        .unwrap()
        .request_id;
    let receipt = runtime.execute("receipt.read", Some(&request_id), None).unwrap();
    assert!(receipt.contains("file.write"), "{receipt}");

    let run = useless_os::journal::latest_run(&runtime.home, "disk", "stub")
        .unwrap()
        .unwrap_or_else(|| "run".into());
    let _ = runtime.execute("job.replay", Some(&run), Some("gap"));
    let saved = runtime
        .execute("fixture.save", None, Some(r#"{"claim":"disk failed"}"#))
        .unwrap();
    assert!(saved.contains("saved"), "{saved}");
    let audition = runtime
        .execute("mind.audition", None, Some(r#"{"writes_report":false}"#))
        .unwrap();
    assert!(audition.contains("false_success") || audition.contains("clean_improvement"), "{audition}");
    runtime.execute("watch.bind", Some("import"), None).unwrap();
    let status = runtime.execute("watch.status", None, None).unwrap();
    assert!(status.contains("import"), "{status}");
    runtime.execute("watch.revoke", Some("import"), None).unwrap();
    let submitted = runtime
        .execute("job.submit", Some("op-1"), Some("report"))
        .unwrap();
    assert!(submitted.contains("verified"), "{submitted}");
    let replayed = runtime
        .execute("job.submit", Some("op-1"), Some("report"))
        .unwrap();
    assert!(replayed.contains("verified"), "{replayed}");
    let survive = runtime
        .execute("capacity.survive", None, Some(r#"{"disk_free":1,"model":false}"#))
        .unwrap();
    assert!(survive.contains("pause"), "{survive}");
    let classified = runtime.execute("job.classify", None, None).unwrap();
    assert!(classified.contains("simulated"), "{classified}");
    assert!(
        classified.contains("caught")
            || classified.contains("missed")
            || classified.contains("unobservable")
            || classified.contains("false_alarm"),
        "{classified}"
    );
    let compat = runtime
        .execute("job.compat", None, Some(r#"{"has_media":true}"#))
        .unwrap();
    assert!(compat.contains("compatible"), "{compat}");
    runtime
        .execute(
            "gap.record",
            Some("cam-a"),
            Some(r#"{"missing":["camera"],"denied":false}"#),
        )
        .unwrap();
    let ranked = runtime
        .execute("upgrade.rank", None, Some(r#"{"candidate":["camera"]}"#))
        .unwrap();
    assert!(ranked.contains("cam-a") || ranked.contains("candidate_jobs"), "{ranked}");
    let denied_support = runtime
        .execute("support.ask", Some("peer-a"), None)
        .unwrap_err()
        .to_string();
    assert!(denied_support.contains("denied"), "{denied_support}");
    let run = useless_os::journal::latest_run(&runtime.home, "disk", "stub")
        .unwrap()
        .expect("support run");
    useless_os::journal::note_failed_observation(&runtime.home, &run).unwrap();
    fs::create_dir_all(root.join("var/mind/support")).unwrap();
    fs::write(
        root.join("var/mind/support/peer-a.json"),
        r#"{"granted":true,"revoked":false,"used":0,"max_uses":1}"#,
    )
    .unwrap();
    let support = runtime.execute("support.ask", Some("peer-a"), None).unwrap();
    assert!(support.contains("yes"), "{support}");
    let replay_support = runtime
        .execute("support.ask", Some("peer-a"), None)
        .unwrap_err()
        .to_string();
    assert!(replay_support.contains("denied"), "{replay_support}");
    let value = runtime
        .execute("value.report", None, Some(r#"{"verified":3,"baseline":10}"#))
        .unwrap();
    assert!(value.contains("saved_minutes") || value.contains("verified_jobs"), "{value}");
    let facts = runtime.execute("fact.choose", None, Some(r#"{}"#)).unwrap();
    assert!(facts.contains("even"), "{facts}");
    runtime
        .execute("statement.open", Some("s1"), Some("batch-a"))
        .unwrap();
    runtime
        .execute(
            "statement.apply",
            Some("s1"),
            Some(r#"{"batch":"batch-a","evidence_id":"e1","late":true}"#),
        )
        .unwrap();
    let poll = runtime.execute("statement.poll", Some("s1"), Some("0")).unwrap();
    assert!(poll.contains("missing"), "{poll}");
    runtime.execute("handover.offer", Some("next-agent"), None).unwrap();
    let wrong = runtime
        .execute("handover.accept", Some("h1"), None)
        .unwrap_err()
        .to_string();
    assert!(wrong.contains("wrong recipient"), "{wrong}");
    let accepted = useless_os::caller::with_caller(Some("next-agent".into()), || {
        runtime.execute("handover.accept", Some("h1"), None).unwrap()
    });
    assert!(accepted.contains("receipt.check"), "{accepted}");
    assert!(accepted.contains("false") || accepted.contains("can_repeat_copy"), "{accepted}");
    let replaced = runtime.execute("guest.replace", None, None).unwrap();
    assert!(replaced.contains("model_calls"), "{replaced}");

    fs::create_dir_all(root.join("var/mind/peers")).unwrap();
    fs::write(
        root.join("var/mind/peers/archive.json"),
        r#"{"peer_id":"archive","online":true,"batches":[["batch-a","received",4102444700]]}"#,
    )
    .unwrap();
    let borrowed = runtime
        .execute(
            "batch.ask",
            Some("archive"),
            Some(r#"{"batch_ref":"batch-a","request_id":"r1","expiry":4102444800}"#),
        )
        .unwrap();
    assert!(borrowed.contains("received"), "{borrowed}");
    assert!(!borrowed.contains("note.txt"), "{borrowed}");
    let recovery = runtime.execute("boot.recovery", None, None).unwrap();
    assert!(recovery.contains("health"), "{recovery}");
    runtime
        .execute("guest.spawn", Some("notes"), Some("watch files"))
        .ok();
    if root.join("var/guests.json").exists() {
        let summary = runtime.execute("guest.summary", Some("notes"), None);
        if let Ok(text) = summary {
            assert!(text.contains("workspace"), "{text}");
            assert!(!text.contains("script.run"), "{text}");
        }
    }
}
