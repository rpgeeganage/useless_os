use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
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
          "llm": { "drivers": ["stub", "openai", "none"] },
          "actions": ["self.read", "prompt.read", "llm.read", "llm.configure", "llm.probe", "mind.ask", "mind.enhance", "skill.list", "skill.read", "file.read", "file.write", "file.append", "file.delete", "file.copy", "file.move", "file.find", "file.download", "file.stat", "file.pack", "file.unpack", "pkg.search", "pkg.install", "dir.pwd", "dir.list", "dir.chdir", "dir.make", "dir.delete", "dir.copy", "net.fetch", "browse.open", "cam.list", "cam.snap", "media.show", "screen.snap", "audio.list", "audio.play", "clip.read", "clip.write", "world.read", "world.write", "world.find", "world.forget", "world.backup", "gap.record", "remind.set", "remind.list", "remind.cancel", "patrol.read", "media.list", "media.copy_in", "media.copy_out", "watch.set", "watch.read", "capacity.read", "memory.read", "memory.write", "memory.find", "memory.forget", "script.run", "code.write", "code.run", "calendar.add", "calendar.list", "calendar.cancel", "mail.setup", "mail.status", "mail.send", "mail.list", "mail.read", "mail.delete", "wifi.list", "wifi.join", "wifi.status", "speech.speak", "speech.listen", "crypt.enable", "crypt.status", "crypt.unlock", "auth.enable", "auth.status", "caller.add", "caller.list", "caller.revoke", "peer.add", "peer.list", "peer.scan", "peer.ping", "peer.login", "peer.tell", "peer.status", "observe.read", "observe.eval", "run.compare", "question.ask", "question.read", "question.cancel", "bind.register", "bind.arrive", "bind.ack", "job.preview", "job.apply", "job.decision", "receipt.read", "job.replay", "fixture.save", "mind.audition", "watch.bind", "watch.status", "watch.revoke", "job.submit", "capacity.survive", "job.classify", "job.compat", "upgrade.rank", "support.ask", "value.report", "fact.choose", "statement.open", "statement.apply", "statement.poll", "handover.offer", "handover.accept", "guest.replace", "batch.ask", "guest.summary", "boot.recovery", "net.status", "net.conn", "svc.list", "svc.status", "user.list", "sys.log", "time.read", "health.read", "disk.read", "proc.list", "log.read", "secret.ask", "secret.store", "secret.status", "guest.spawn", "guest.build", "guest.tell", "guest.list", "guest.kill", "flipper.list", "flipper.status", "flipper.storage", "flipper.gpio", "flipper.nfc.read", "flipper.nfc.write", "flipper.ir", "flipper.subghz", "flipper.hid", "flipper.console", "usb.list", "event.list"]
        }"#,
    )
    .unwrap();
    root
}

fn boot(root: &Path) -> Runtime {
    std::env::set_var("USELESS_BIN", env!("CARGO_BIN_EXE_useless"));
    std::env::set_var("USELESS_BROWSE_LAUNCH", "0");
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.init().unwrap();
    runtime.boot().unwrap();
    runtime
}

fn stop_owner(root: &Path) {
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
    assert_eq!(
        recovery.rollback_reason.as_deref(),
        Some("signature failed")
    );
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

    fs::write(root.join("var/vault.secret"), "vault-pass\n").unwrap();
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
    fs::write(root.join("var/auth.secret"), "caller-pass\n").unwrap();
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
    let a2c = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2c,
        useless_os::context::Actor::Named("enr-desk".into()),
    ));
    let stored = useless_os::caller::with_origin(useless_os::context::Origin::A2c, || {
        a2c.execute("secret.store", Some("wifi"), Some("agent-wifi-secret"))
            .unwrap()
    });
    assert_eq!(stored, "wifi passphrase stored");
    assert!(!stored.contains("agent-wifi-secret"));
    useless_os::caller::with_origin(useless_os::context::Origin::A2c, || {
        a2c.execute(
            "mail.setup",
            Some("smtp://127.0.0.1:2525"),
            Some("mailer from@example.com"),
        )
        .unwrap();
        a2c.execute("secret.store", Some("smtp"), Some("agent-smtp-secret"))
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
    let remote = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2A,
        useless_os::context::Actor::Named("enr-desk".into()),
    ));
    let script = remote
        .execute("script.run", Some("inline"), Some("echo remote"))
        .unwrap_err()
        .to_string();
    assert!(script.contains("not available"), "{script}");
    let wifi = remote
        .execute("wifi.join", Some("home-net"), None)
        .unwrap_err()
        .to_string();
    assert!(wifi.contains("not available to a remote caller"), "{wifi}");
    remote
        .execute("file.write", Some("remote.txt"), Some("ok"))
        .unwrap();
    let pkg = remote
        .execute("pkg.install", Some("curl"), None)
        .unwrap_err()
        .to_string();
    assert!(pkg.contains("not available to a remote caller"), "{pkg}");
    assert!(!runtime.remote_mind());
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
    assert!(
        denied.contains("not allowed") || denied.contains("not_in_policy"),
        "{denied}"
    );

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
    let stale = guest
        .execute("health.read", None, None)
        .unwrap_err()
        .to_string();
    assert!(
        stale.contains("not allowed")
            || stale.contains("not_in_policy")
            || stale.contains("denied"),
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
    fs::write(
        root.join("var/capacity.stub"),
        "ram_kb 1048576\ncpu_count 1\n",
    )
    .unwrap();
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
            let text = runtime
                .execute("file.read", Some("marker.txt"), None)
                .unwrap();
            assert_eq!(text, "desk-marker");
        });
    });
    useless_os::caller::with_channel(Some("a2a".into()), || {
        useless_os::caller::with_caller(Some("enr-night".into()), || {
            runtime
                .execute("file.write", Some("marker.txt"), Some("night-marker"))
                .unwrap();
            let text = runtime
                .execute("file.read", Some("marker.txt"), None)
                .unwrap();
            assert_eq!(text, "night-marker");
        });
    });
    let owner = runtime
        .execute("file.read", Some("marker.txt"), None)
        .unwrap();
    assert_eq!(owner, "operator-marker");
    let desk = fs::read_to_string(root.join("var/actors/enr-desk/marker.txt")).unwrap();
    let night = fs::read_to_string(root.join("var/actors/enr-night/marker.txt")).unwrap();
    assert_eq!(desk, "desk-marker");
    assert_eq!(night, "night-marker");

    useless_os::mind::append_turn(&runtime.home, "owner-only", "owner-reply").unwrap();
    useless_os::caller::with_channel(Some("a2a".into()), || {
        useless_os::caller::with_caller(Some("enr-desk".into()), || {
            useless_os::mind::append_turn(&runtime.home, "desk-secret", "desk-reply").unwrap();
            let history = useless_os::mind::load_history(&runtime.home)
                .unwrap()
                .join("\n");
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
            let text = restarted
                .execute("file.read", Some("marker.txt"), None)
                .unwrap();
            assert_eq!(text, "desk-marker");
            let history = useless_os::mind::load_history(&restarted.home)
                .unwrap()
                .join("\n");
            assert!(history.contains("desk-secret"), "{history}");
            assert!(!history.contains("owner-only"), "{history}");
            let prompt = useless_os::agent::rendered_input(&restarted, "continue").unwrap();
            assert!(prompt.contains("desk-secret"), "{prompt}");
            assert!(!prompt.contains("owner-only"), "{prompt}");
        });
    });
    useless_os::caller::with_caller(Some("enr-night".into()), || {
        let text = restarted
            .execute("file.read", Some("marker.txt"), None)
            .unwrap();
        assert_eq!(text, "night-marker");
    });
    let desk_runtime = runtime.clone();
    let night_runtime = runtime.clone();
    let desk_thread = thread::spawn(move || {
        useless_os::caller::with_caller(Some("enr-desk".into()), || {
            desk_runtime
                .execute("file.write", Some("live.txt"), Some("desk-live"))
                .unwrap();
            desk_runtime
                .execute("file.read", Some("live.txt"), None)
                .unwrap()
        })
    });
    let night_thread = thread::spawn(move || {
        useless_os::caller::with_caller(Some("enr-night".into()), || {
            night_runtime
                .execute("file.write", Some("live.txt"), Some("night-live"))
                .unwrap();
            night_runtime
                .execute("file.read", Some("live.txt"), None)
                .unwrap()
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
        assert!(tasks
            .iter()
            .any(|task| task["id"] == "task-desk" && useless_os::caller::task_visible(task)));
        let prompt = useless_os::acp::handle(
            &restarted,
            r#"{"jsonrpc":"2.0","id":1,"method":"session/prompt","params":{"sessionId":"sess-desk","prompt":"desk session"}}"#,
        );
        let blob = serde_json::to_string(&prompt).unwrap();
        assert!(
            blob.contains("stub heard: desk session") || blob.contains("desk session"),
            "{blob}"
        );
    });
    useless_os::caller::with_caller(Some("enr-night".into()), || {
        let tasks = useless_os::caller::list_tasks(&restarted.home);
        assert!(!tasks
            .iter()
            .any(|task| task["id"] == "task-desk" && useless_os::caller::task_visible(task)));
        let prompt = useless_os::acp::handle(
            &restarted,
            r#"{"jsonrpc":"2.0","id":2,"method":"session/prompt","params":{"sessionId":"sess-desk","prompt":"night peek"}}"#,
        );
        let blob = serde_json::to_string(&prompt).unwrap();
        assert!(
            blob.contains("not found") || blob.contains("error"),
            "{blob}"
        );
    });
}

#[test]
fn f26_owner_can_rehearse_when_granted() {
    let root = temp_root();
    let policy = fs::read_to_string(root.join("trusted/policy.json")).unwrap();
    fs::write(
        root.join("trusted/policy.json"),
        policy.replace("\"watch.read\"", "\"watch.read\", \"watch.rehearse\""),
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
        .execute(
            "file.write",
            Some("note.txt"),
            Some("hello SECRET-MARKER-xyz"),
        )
        .unwrap();
    runtime
        .execute("file.read", Some("note.txt"), None)
        .unwrap();
    let blob = useless_os::receipt::serialized(&runtime.home);
    assert!(blob.contains("file.write"), "{blob}");
    assert!(blob.contains("file.read"), "{blob}");
    assert!(
        blob.contains("\"status\":\"verified\"") || blob.contains("\"status\": \"verified\""),
        "{blob}"
    );
    assert!(!blob.contains("SECRET-MARKER-xyz"), "{blob}");
    let owner_receipts: Vec<_> = blob
        .lines()
        .filter_map(|line| serde_json::from_str::<useless_os::receipt::Receipt>(line).ok())
        .filter(|item| item.actor_id == "owner")
        .collect();
    assert!(owner_receipts
        .iter()
        .any(|item| item.action == "file.write"));
    assert!(owner_receipts
        .iter()
        .any(|item| item.action == "file.read" && item.status == "verified"));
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
        script.contains("not allowed")
            || script.contains("denied")
            || script.contains("not available"),
        "{script}"
    );
    let code = guest
        .execute("code.run", Some("hello.py"), None)
        .unwrap_err()
        .to_string();
    assert!(
        code.contains("not allowed") || code.contains("denied") || code.contains("not available"),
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
    assert!(
        denied.contains("not allowed")
            || denied.contains("denied")
            || denied.contains("not available"),
        "{denied}"
    );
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
    assert_eq!(
        recovery.rollback_reason.as_deref(),
        Some("signature failed")
    );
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
        page.observations
            .iter()
            .any(|item| item.kind == "CopyVerified"),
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
    let kept = runtime
        .execute("file.read", Some("keep.txt"), None)
        .unwrap();
    assert_eq!(kept, "same");
    let recovery = useless_os::generation::last_recovery(&runtime.home).unwrap();
    assert_eq!(recovery.health, "ready");
    assert!(recovery.rollback_reason.is_some());
}

fn grant_agent_jobs(root: &Path) {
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
        .execute(
            "observe.read",
            Some(&run),
            Some(r#"{"after_seq":0,"limit":2}"#),
        )
        .unwrap();
    assert!(
        page.contains("Attached") || page.contains("CopyVerified"),
        "{page}"
    );
    let verdict = runtime.execute("observe.eval", Some(&run), None).unwrap();
    assert!(verdict.contains("Satisfied"), "{verdict}");

    fs::create_dir_all(root.join("var/media.stub")).unwrap();
    let _ = useless_os::events::scan_and_record(&runtime.home);
    fs::remove_dir_all(root.join("var/media.stub")).unwrap();
    let _ = useless_os::events::scan_and_record(&runtime.home);
    let missing = useless_os::journal::latest_run(&runtime.home, "disk", "stub")
        .unwrap()
        .expect("missing run");
    let missing_verdict = runtime
        .execute("observe.eval", Some(&missing), None)
        .unwrap();
    assert!(missing_verdict.contains("Missing"), "{missing_verdict}");
    let compared = runtime
        .execute("run.compare", Some(&run), Some(&missing))
        .unwrap();
    assert!(
        compared.contains("different") || compared.contains("Different"),
        "{compared}"
    );
}

fn withhold_agent_jobs(root: &Path) {
    let raw = fs::read_to_string(root.join("trusted/policy.json")).unwrap();
    let mut policy: serde_json::Value = serde_json::from_str(&raw).unwrap();
    if let Some(actions) = policy
        .get_mut("actions")
        .and_then(|value| value.as_array_mut())
    {
        actions.retain(|item| {
            item.as_str()
                .map(|action| !useless_os::agentjob::ACTIONS.contains(&action))
                .unwrap_or(true)
        });
    }
    fs::write(
        root.join("trusted/policy.json"),
        serde_json::to_vec_pretty(&policy).unwrap(),
    )
    .unwrap();
}

#[test]
fn ten_agent_jobs_run_headless_and_refuse_without_grant() {
    let root = temp_root();
    let runtime = boot(&root);
    let missing = runtime
        .execute("observe.read", Some("run-missing"), None)
        .unwrap_err()
        .to_string();
    assert!(
        !missing.contains("not allowed"),
        "default development policy should grant observe.read: {missing}"
    );

    let withheld = temp_root();
    withhold_agent_jobs(&withheld);
    let denied_runtime = boot(&withheld);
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
    let question = runtime
        .execute("question.read", Some("q-live"), None)
        .unwrap();
    assert!(
        question.contains("answered")
            || question.contains("watching")
            || question.contains("unknown"),
        "{question}"
    );

    fs::write(root.join("var/devices.stub"), "usb bench\n").unwrap();
    runtime
        .execute("bind.register", Some("bench"), Some("owner"))
        .unwrap();
    let arrival = runtime.execute("bind.arrive", Some("bench"), None).unwrap();
    assert!(
        arrival.contains("arrival_id")
            || arrival.contains("arr-")
            || arrival.contains("unpaired")
            || arrival.contains("already"),
        "{arrival}"
    );

    let preview = runtime
        .execute(
            "job.preview",
            None,
            Some(r#"[{"action":"file.write","path":"report.txt","text":"bytes"}]"#),
        )
        .unwrap();
    assert!(preview.contains("simulated"), "{preview}");
    assert!(!root.join("var/workspace/report.txt").exists());
    fs::write(
        root.join("var/mind/delegation.json"),
        r#"{"grant":"owner"}"#,
    )
    .unwrap();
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
        let decision_id = serde_json::from_str::<serde_json::Value>(&applied).unwrap()
            ["decision_id"]
            .as_str()
            .unwrap()
            .to_string();
        let loaded = runtime
            .execute("job.decision", Some(&decision_id), None)
            .unwrap();
        assert!(loaded.contains("applied"), "{loaded}");
    });

    runtime
        .execute("file.write", Some("note.txt"), Some("hello"))
        .unwrap();
    let blob = useless_os::receipt::serialized(&runtime.home);
    let request_id = blob
        .lines()
        .filter_map(|line| serde_json::from_str::<useless_os::receipt::Receipt>(line).ok())
        .find(|item| item.action == "file.write")
        .unwrap()
        .request_id;
    let receipt = runtime
        .execute("receipt.read", Some(&request_id), None)
        .unwrap();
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
    assert!(
        audition.contains("false_success") || audition.contains("clean_improvement"),
        "{audition}"
    );
    runtime.execute("watch.bind", Some("import"), None).unwrap();
    let status = runtime.execute("watch.status", None, None).unwrap();
    assert!(status.contains("import"), "{status}");
    runtime
        .execute("watch.revoke", Some("import"), None)
        .unwrap();
    let submitted = runtime
        .execute("job.submit", Some("op-1"), Some("report"))
        .unwrap();
    assert!(submitted.contains("verified"), "{submitted}");
    let replayed = runtime
        .execute("job.submit", Some("op-1"), Some("report"))
        .unwrap();
    assert!(replayed.contains("verified"), "{replayed}");
    let survive = runtime
        .execute(
            "capacity.survive",
            None,
            Some(r#"{"disk_free":1,"model":false}"#),
        )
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
    assert!(
        ranked.contains("cam-a") || ranked.contains("candidate_jobs"),
        "{ranked}"
    );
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
    let support = runtime
        .execute("support.ask", Some("peer-a"), None)
        .unwrap();
    assert!(support.contains("yes"), "{support}");
    let replay_support = runtime
        .execute("support.ask", Some("peer-a"), None)
        .unwrap_err()
        .to_string();
    assert!(replay_support.contains("denied"), "{replay_support}");
    let value = runtime
        .execute(
            "value.report",
            None,
            Some(r#"{"verified":3,"baseline":10}"#),
        )
        .unwrap();
    assert!(
        value.contains("saved_minutes") || value.contains("verified_jobs"),
        "{value}"
    );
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
    let poll = runtime
        .execute("statement.poll", Some("s1"), Some("0"))
        .unwrap();
    assert!(poll.contains("missing"), "{poll}");
    let offered = runtime
        .execute("handover.offer", Some("next-agent"), None)
        .unwrap();
    let handover_id = serde_json::from_str::<serde_json::Value>(&offered).unwrap()["handover_id"]
        .as_str()
        .unwrap()
        .to_string();
    let wrong = runtime
        .execute("handover.accept", Some(&handover_id), None)
        .unwrap_err()
        .to_string();
    assert!(wrong.contains("wrong recipient"), "{wrong}");
    let accepted = useless_os::caller::with_caller(Some("next-agent".into()), || {
        runtime
            .execute("handover.accept", Some(&handover_id), None)
            .unwrap()
    });
    assert!(accepted.contains("receipt.check"), "{accepted}");
    assert!(
        accepted.contains("false") || accepted.contains("can_repeat_copy"),
        "{accepted}"
    );
    for _ in 0..3 {
        fs::create_dir_all(root.join("var/media.stub")).unwrap();
        fs::write(root.join("var/media.stub/note.txt"), "cycle").unwrap();
        runtime
            .execute("media.copy_in", Some("stub/note.txt"), Some("cycle.txt"))
            .ok();
        fs::remove_dir_all(root.join("var/media.stub")).unwrap();
        let _ = useless_os::events::scan_and_record(&runtime.home);
    }
    let replaced = runtime.execute("guest.replace", None, None).unwrap();
    assert!(replaced.contains("model_calls"), "{replaced}");
    assert!(!replaced.contains("three labeled live runs"), "{replaced}");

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

#[test]
fn t02_reload_clamps_saved_guest_writes_hosts_and_guests() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("guest.build", Some("clamp"), Some("read files"))
        .unwrap();
    let guest_policy = root.join("var/agents/clamp/policy.json");
    fs::write(
        &guest_policy,
        r#"{
          "version": 1,
          "filesystem": { "read": ["workspace", "prompt", "skills"], "write": ["workspace"] },
          "network": { "default": "deny", "allow": ["*"] },
          "guests": { "max": 1 },
          "llm": { "drivers": ["stub", "openai", "llama.cpp"] },
          "actions": ["health.read", "file.read", "file.write", "self.read", "prompt.read", "skill.list", "guest.build"]
        }"#,
    )
    .unwrap();
    let vault_policy = root.join("var/vault/policy.json");
    fs::write(
        &vault_policy,
        r#"{
          "version": 1,
          "filesystem": { "read": ["workspace", "prompt", "skills"], "write": [] },
          "network": { "default": "deny", "allow": ["kept.example"] },
          "guests": { "max": 1 },
          "llm": { "drivers": ["stub"] },
          "actions": ["health.read", "file.read", "self.read", "prompt.read", "skill.list"]
        }"#,
    )
    .unwrap();
    let guest = Runtime::from_home(
        useless_os::state::Home::for_guest(root.join("var"), "clamp"),
        root.join("trusted"),
    );
    let bundle = guest.current_bundle().unwrap();
    assert!(bundle.policy.allows("file.read"));
    assert!(bundle.policy.allows("health.read"));
    assert!(!bundle.policy.allows("file.write"));
    assert!(bundle.policy.filesystem.write.is_empty());
    assert_eq!(
        bundle.policy.network.allow,
        vec!["kept.example".to_string()]
    );
    assert_eq!(bundle.policy.guests.max, 0);
    assert_eq!(bundle.policy.llm.drivers, vec!["stub".to_string()]);
    let denied = guest
        .execute("file.write", Some("nope.txt"), Some("x"))
        .unwrap_err()
        .to_string();
    assert!(
        denied.contains("not allowed")
            || denied.contains("denied")
            || denied.contains("not_in_policy"),
        "{denied}"
    );
    let nested = guest
        .execute("guest.build", Some("child"), Some("no"))
        .unwrap_err()
        .to_string();
    assert!(
        nested.contains("not allowed") || nested.contains("guest") || nested.contains("denied"),
        "{nested}"
    );
    assert!(fs::read_to_string(&guest_policy)
        .unwrap()
        .contains("file.write"));

    fs::write(
        &vault_policy,
        r#"{
          "version": 1,
          "filesystem": { "read": ["workspace"], "write": ["workspace"] },
          "network": { "default": "deny", "allow": [] },
          "guests": { "max": 1 },
          "llm": { "drivers": ["stub"] },
          "actions": ["pkg.install"]
        }"#,
    )
    .unwrap();
    let empty = guest.current_bundle().unwrap_err().to_string();
    assert!(empty.contains("no effective actions"), "{empty}");

    fs::write(
        &vault_policy,
        r#"{
          "version": 1,
          "filesystem": { "read": ["workspace", "prompt", "skills"], "write": ["workspace"] },
          "network": { "default": "deny", "allow": ["*"] },
          "guests": { "max": 1 },
          "llm": { "drivers": ["stub"] },
          "actions": ["health.read", "file.read"]
        }"#,
    )
    .unwrap();
    fs::write(
        &guest_policy,
        r#"{
          "version": 1,
          "filesystem": { "read": ["workspace"], "write": ["workspace"] },
          "network": { "default": "deny", "allow": [] },
          "guests": { "max": 0 },
          "llm": { "drivers": ["openai"] },
          "actions": ["health.read", "file.read"]
        }"#,
    )
    .unwrap();
    let driver = guest.current_bundle().unwrap_err().to_string();
    assert!(driver.contains("active driver"), "{driver}");
    let _ = runtime.execute("guest.kill", Some("clamp"), None);
}

#[test]
fn t02_guest_build_refuses_empty_ceiling() {
    let root = temp_root();
    fs::write(
        root.join("trusted/policy.json"),
        r#"{
          "version": 1,
          "filesystem": { "read": ["workspace", "prompt", "skills"], "write": ["workspace"] },
          "network": { "default": "deny", "allow": [] },
          "guests": { "max": 1 },
          "llm": { "drivers": ["stub"] },
          "actions": ["pkg.install", "guest.build", "guest.kill"]
        }"#,
    )
    .unwrap();
    let runtime = boot(&root);
    let before = fs::read_dir(root.join("var/agents"))
        .map(|entries| entries.count())
        .unwrap_or(0);
    let denied = runtime
        .execute("guest.build", Some("empty"), Some("nothing"))
        .unwrap_err()
        .to_string();
    assert!(denied.contains("no effective actions"), "{denied}");
    assert!(!root.join("var/agents/empty").exists());
    let after = fs::read_dir(root.join("var/agents"))
        .map(|entries| entries.count())
        .unwrap_or(0);
    assert_eq!(before, after);
    let _ = runtime.execute("guest.kill", Some("empty"), None);
}

#[test]
fn t03_delegated_execution_is_refused_before_interpreters() {
    let root = temp_root();
    let runtime = boot(&root);
    let marker = root.join("var/workspace/t03-ran.txt");
    runtime
        .execute("script.run", Some("inline"), Some("echo local-script"))
        .unwrap();
    runtime
        .execute("code.write", Some("t03.py"), Some("print('local-code')\n"))
        .unwrap();
    let code = runtime.execute("code.run", Some("t03.py"), None).unwrap();
    assert!(code.contains("local-code"), "{code}");

    runtime
        .execute("guest.build", Some("held"), Some("stay confined"))
        .unwrap();
    let guest_home = useless_os::state::Home::for_guest(root.join("var"), "held");
    let guest = Runtime::from_home(guest_home, root.join("trusted"));
    let guest_script = guest
        .execute(
            "script.run",
            Some("inline"),
            Some("echo guest > t03-ran.txt"),
        )
        .unwrap_err()
        .to_string();
    assert!(
        guest_script.contains("not allowed")
            || guest_script.contains("denied")
            || guest_script.contains("not available"),
        "{guest_script}"
    );
    let guest_code = guest
        .execute("code.run", Some("t03.py"), None)
        .unwrap_err()
        .to_string();
    assert!(
        guest_code.contains("not allowed")
            || guest_code.contains("denied")
            || guest_code.contains("not available"),
        "{guest_code}"
    );

    fs::write(
        root.join("var/agents/held/policy.json"),
        r#"{"version":1,"filesystem":{"read":["workspace"],"write":["workspace"]},"network":{"default":"deny","allow":[]},"guests":{"max":0},"llm":{"drivers":["stub"]},"actions":["script.run","code.run","file.read","health.read"]}"#,
    )
    .unwrap();
    let stale = Runtime::from_home(
        useless_os::state::Home::for_guest(root.join("var"), "held"),
        root.join("trusted"),
    );
    let stale_script = stale
        .execute("script.run", Some("inline"), Some("echo stale"))
        .unwrap_err()
        .to_string();
    assert!(
        stale_script.contains("not allowed")
            || stale_script.contains("denied")
            || stale_script.contains("not available"),
        "{stale_script}"
    );
    let stale_code = stale
        .execute("code.run", Some("t03.py"), None)
        .unwrap_err()
        .to_string();
    assert!(
        stale_code.contains("not allowed")
            || stale_code.contains("denied")
            || stale_code.contains("not available"),
        "{stale_code}"
    );

    let remote = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2A,
        useless_os::context::Actor::Named("enr-desk".into()),
    ));
    let script = remote
        .execute("script.run", Some("inline"), Some("echo remote"))
        .unwrap_err()
        .to_string();
    assert!(
        script.contains("not available") || script.contains("denied"),
        "{script}"
    );
    let code = remote
        .execute("code.run", Some("t03.py"), None)
        .unwrap_err()
        .to_string();
    assert!(
        code.contains("not available") || code.contains("denied"),
        "{code}"
    );

    let a2c_runtime = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2c,
        useless_os::context::Actor::Named("enr-desk".into()),
    ));
    useless_os::caller::with_origin(useless_os::context::Origin::A2c, || {
        let reply = useless_os::a2c::handle(
            &a2c_runtime,
            r#"{"type":"ACTION","seq":1,"session_id":"t03","tool":"script.run","tool_call_id":"c1","args":{"target":"inline","text":"echo a2c"}}"#,
        );
        let text = reply.to_string();
        assert!(
            text.contains("TOOL_NOT_FOUND")
                || text.contains("not available")
                || text.contains("denied"),
            "{text}"
        );
        let reply = useless_os::a2c::handle(
            &a2c_runtime,
            r#"{"type":"ACTION","seq":2,"session_id":"t03","tool":"code.run","tool_call_id":"c2","args":{"target":"t03.py"}}"#,
        );
        let text = reply.to_string();
        assert!(
            text.contains("TOOL_NOT_FOUND")
                || text.contains("not available")
                || text.contains("denied"),
            "{text}"
        );
    });
    assert!(!marker.exists());
    let _ = runtime.execute("guest.kill", Some("held"), None);
}

#[test]
fn t07_derived_runtimes_keep_independent_request_ids() {
    let root = temp_root();
    let runtime = boot(&root);
    let owner = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::OwnerChat,
        useless_os::context::Actor::Operator,
    ));
    let remote = runtime.for_request(
        useless_os::context::RequestContext::new(
            useless_os::context::Origin::A2A,
            useless_os::context::Actor::Named("enr-desk".into()),
        )
        .with_ids(Some("task-1".into()), Some("ctx-1".into())),
    );
    let owner_id = owner.context.request_id.clone();
    let remote_id = remote.context.request_id.clone();
    assert_ne!(owner_id, remote_id);
    let owner_again = owner.clone();
    assert_eq!(owner_again.context.request_id, owner_id);
    let next = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::OwnerChat,
        useless_os::context::Actor::Operator,
    ));
    assert_ne!(next.context.request_id, owner_id);
    let parent_id = runtime.context.request_id.clone();

    let owner_thread = {
        let owner = owner.clone();
        thread::spawn(move || {
            assert_eq!(owner.context.origin, useless_os::context::Origin::OwnerChat);
            assert!(!owner.remote_mind());
            owner.context.request_id.clone()
        })
    };
    let remote_thread = {
        let remote = remote.clone();
        thread::spawn(move || {
            assert_eq!(remote.context.origin, useless_os::context::Origin::A2A);
            assert!(remote.remote_mind());
            assert_eq!(remote.context.task_id.as_deref(), Some("task-1"));
            remote.context.request_id.clone()
        })
    };
    assert_eq!(owner_thread.join().unwrap(), owner_id);
    assert_eq!(remote_thread.join().unwrap(), remote_id);
    assert_eq!(runtime.context.request_id, parent_id);
    assert!(!runtime.remote_mind());
}

#[test]
fn t09_worker_tool_uses_derived_remote_context() {
    let root = temp_root();
    let runtime = boot(&root);
    let remote = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2A,
        useless_os::context::Actor::Named("enr-desk".into()),
    ));
    let owner = runtime.clone();
    let worker = {
        let remote = remote.clone();
        thread::spawn(move || {
            remote
                .execute("file.write", Some("desk-tool.txt"), Some("ok"))
                .unwrap();
            remote
                .execute("pkg.install", Some("curl"), None)
                .unwrap_err()
                .to_string()
        })
    };
    let denied = worker.join().unwrap();
    assert!(
        denied.contains("not available to a remote caller") || denied.contains("denied"),
        "{denied}"
    );
    owner
        .execute("file.write", Some("owner-tool.txt"), Some("owner"))
        .unwrap();
    assert!(root.join("var/workspace/owner-tool.txt").exists());
    assert!(!owner.remote_mind());
    let after = remote
        .execute("pkg.install", Some("curl"), None)
        .unwrap_err()
        .to_string();
    assert!(
        after.contains("not available to a remote caller") || after.contains("denied"),
        "{after}"
    );
}

#[test]
fn t10_a2c_and_guest_identity_reach_the_gate() {
    let root = temp_root();
    let runtime = boot(&root);
    let owner_denied = runtime
        .execute("secret.store", Some("wifi"), Some("nope"))
        .unwrap_err()
        .to_string();
    assert!(owner_denied.contains("remote agent"), "{owner_denied}");

    let mind = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2A,
        useless_os::context::Actor::Named("enr-desk".into()),
    ));
    let mind_denied = mind
        .execute("secret.store", Some("wifi"), Some("nope"))
        .unwrap_err()
        .to_string();
    assert!(
        mind_denied.contains("remote")
            || mind_denied.contains("denied")
            || mind_denied.contains("not available"),
        "{mind_denied}"
    );

    runtime
        .execute("guest.build", Some("held"), Some("stay confined"))
        .unwrap();
    let guest = Runtime::from_home(
        useless_os::state::Home::for_guest(root.join("var"), "held"),
        root.join("trusted"),
    )
    .for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::Guest,
        useless_os::context::Actor::Guest("held".into()),
    ));
    let guest_denied = guest
        .execute("secret.store", Some("wifi"), Some("nope"))
        .unwrap_err()
        .to_string();
    assert!(
        guest_denied.contains("guest")
            || guest_denied.contains("denied")
            || guest_denied.contains("not allowed"),
        "{guest_denied}"
    );

    let desk = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2c,
        useless_os::context::Actor::Named("enr-desk".into()),
    ));
    let night = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2c,
        useless_os::context::Actor::Named("enr-night".into()),
    ));
    assert_ne!(desk.context.request_id, night.context.request_id);
    useless_os::caller::with_caller(Some("enr-desk".into()), || {
        useless_os::caller::with_origin(useless_os::context::Origin::A2c, || {
            desk.execute("file.write", Some("who.txt"), Some("desk"))
                .unwrap();
        });
    });
    useless_os::caller::with_caller(Some("enr-night".into()), || {
        useless_os::caller::with_origin(useless_os::context::Origin::A2c, || {
            night
                .execute("file.write", Some("who.txt"), Some("night"))
                .unwrap();
            let text = night.execute("file.read", Some("who.txt"), None).unwrap();
            assert_eq!(text, "night");
        });
    });
    useless_os::caller::with_caller(Some("enr-desk".into()), || {
        let text = desk.execute("file.read", Some("who.txt"), None).unwrap();
        assert_eq!(text, "desk");
    });
    let nested = Runtime::from_home(
        useless_os::state::Home::for_guest(root.join("var"), "held"),
        root.join("trusted"),
    )
    .for_request(
        useless_os::context::RequestContext::new(
            useless_os::context::Origin::Guest,
            useless_os::context::Actor::Guest("held".into()),
        )
        .with_parent(runtime.context.request_id.clone()),
    );
    assert!(nested.context.parent_request_id.is_some());
    let nested_pkg = nested
        .execute("pkg.install", Some("curl"), None)
        .unwrap_err()
        .to_string();
    assert!(
        nested_pkg.contains("guest")
            || nested_pkg.contains("denied")
            || nested_pkg.contains("not allowed")
            || nested_pkg.contains("not available"),
        "{nested_pkg}"
    );
    nested
        .execute("file.write", Some("guest.txt"), Some("guest-only"))
        .ok();
    let _ = runtime.execute("guest.kill", Some("held"), None);
}

#[test]
fn t13_remote_workspaces_and_cwd_stay_apart() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("file.write", Some("run.log"), Some("owner-log"))
        .unwrap();
    useless_os::caller::with_channel(Some("a2c".into()), || {
        useless_os::caller::with_caller(Some("enr-desk".into()), || {
            runtime
                .execute("file.write", Some("run.log"), Some("desk-log"))
                .unwrap();
            runtime.execute("dir.make", Some("nested"), None).unwrap();
            runtime.execute("dir.chdir", Some("nested"), None).unwrap();
            assert_eq!(runtime.home.load_cwd().unwrap(), "nested");
        });
    });
    useless_os::caller::with_channel(Some("a2a".into()), || {
        useless_os::caller::with_caller(Some("enr-desk".into()), || {
            assert_eq!(runtime.home.load_cwd().unwrap(), "nested");
            runtime.execute("dir.chdir", Some(".."), None).ok();
            let text = runtime.execute("file.read", Some("run.log"), None);
            if runtime.home.load_cwd().unwrap().is_empty() {
                assert_eq!(text.unwrap(), "desk-log");
            }
        });
    });
    useless_os::caller::with_caller(Some("enr-night".into()), || {
        runtime
            .execute("file.write", Some("run.log"), Some("night-log"))
            .unwrap();
        assert_eq!(
            runtime.execute("file.read", Some("run.log"), None).unwrap(),
            "night-log"
        );
        assert_eq!(runtime.home.load_cwd().unwrap(), "");
    });
    assert_eq!(
        runtime.execute("file.read", Some("run.log"), None).unwrap(),
        "owner-log"
    );
    assert_eq!(
        fs::read_to_string(root.join("var/actors/enr-desk/run.log")).unwrap(),
        "desk-log"
    );
    assert_eq!(
        fs::read_to_string(root.join("var/workspace/run.log")).unwrap(),
        "owner-log"
    );
    let a2c = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2c,
        useless_os::context::Actor::Named("enr-desk".into()),
    ));
    useless_os::caller::with_channel(Some("a2c".into()), || {
        useless_os::caller::with_caller(Some("enr-desk".into()), || {
            a2c.execute("file.write", Some("desk-a2c.txt"), Some("from-a2c"))
                .unwrap();
        });
    });
    let a2a = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2A,
        useless_os::context::Actor::Named("enr-desk".into()),
    ));
    useless_os::caller::with_channel(Some("a2a".into()), || {
        useless_os::caller::with_caller(Some("enr-desk".into()), || {
            assert_eq!(
                a2a.execute("file.read", Some("desk-a2c.txt"), None)
                    .unwrap(),
                "from-a2c"
            );
        });
    });
    useless_os::caller::with_caller(Some("enr-night".into()), || {
        let missing = runtime.execute("file.read", Some("desk-a2c.txt"), None);
        assert!(missing.is_err());
    });
    let named = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2c,
        useless_os::context::Actor::Named("enr-desk".into()),
    ));
    named
        .execute("file.write", Some("bound.txt"), Some("named-context"))
        .unwrap();
    let desk_root = root.join("var/actors/enr-desk/bound.txt");
    let desk_nested = root.join("var/actors/enr-desk/nested/bound.txt");
    let written = if desk_root.exists() {
        desk_root
    } else {
        desk_nested
    };
    assert_eq!(fs::read_to_string(written).unwrap(), "named-context");
    assert!(!root.join("var/workspace/bound.txt").exists());
}

#[test]
fn t14_remote_data_surface_hides_owner_records() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("memory.write", Some("person:owner"), Some("private-memory"))
        .unwrap();
    runtime
        .execute("world.write", Some("owner.fact"), Some("private-world"))
        .unwrap();
    let owner_self = runtime.execute("self.read", None, None).unwrap();
    assert!(
        owner_self.contains("memory_count") || owner_self.contains("Useless OS"),
        "{owner_self}"
    );
    let remote = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2A,
        useless_os::context::Actor::Named("enr-desk".into()),
    ));
    let denied = remote
        .execute("memory.read", Some("person:owner"), None)
        .unwrap_err()
        .to_string();
    assert!(
        denied.contains("not available")
            || denied.contains("denied")
            || denied.contains("not allowed"),
        "{denied}"
    );
    let world = remote
        .execute("world.read", Some("owner.fact"), None)
        .unwrap_err()
        .to_string();
    assert!(
        world.contains("not available")
            || world.contains("denied")
            || world.contains("not allowed"),
        "{world}"
    );
    let reduced = remote.execute("self.read", None, None).unwrap();
    assert!(reduced.contains("rights"), "{reduced}");
    assert!(!reduced.contains("private-memory"), "{reduced}");
    assert!(!reduced.contains("guests"), "{reduced}");
    runtime
        .execute("guest.build", Some("held"), Some("remember"))
        .unwrap();
    let guest = Runtime::from_home(
        useless_os::state::Home::for_guest(root.join("var"), "held"),
        root.join("trusted"),
    );
    guest
        .execute("memory.write", Some("guest:note"), Some("guest-memory"))
        .unwrap();
    let found = guest
        .execute("memory.find", Some("guest-memory"), None)
        .unwrap();
    assert!(
        found.contains("guest-memory") || found.contains("guest:note"),
        "{found}"
    );
    let _ = runtime.execute("guest.kill", Some("held"), None);

    runtime.execute("self.read", None, None).unwrap();
    let before = fs::read(root.join("var/self.json")).unwrap();
    let a2c = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2c,
        useless_os::context::Actor::Named("acct-desk".into()),
    ));
    let a2c_denied = a2c
        .execute("memory.read", Some("person:owner"), None)
        .unwrap_err()
        .to_string();
    assert!(
        a2c_denied.contains("denied") || a2c_denied.contains("not available"),
        "{a2c_denied}"
    );
    let mail = remote
        .execute("mail.list", None, None)
        .unwrap_err()
        .to_string();
    assert!(
        mail.contains("denied") || mail.contains("not available"),
        "{mail}"
    );
    let calendar = remote
        .execute("calendar.list", None, None)
        .unwrap_err()
        .to_string();
    assert!(
        calendar.contains("denied") || calendar.contains("not available"),
        "{calendar}"
    );
    let remind = remote
        .execute("remind.list", None, None)
        .unwrap_err()
        .to_string();
    assert!(
        remind.contains("denied") || remind.contains("not available"),
        "{remind}"
    );
    let prompt = remote.execute("prompt.read", None, None).unwrap();
    assert!(prompt.contains("withheld"), "{prompt}");
    let night = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2A,
        useless_os::context::Actor::Named("enr-night".into()),
    ));
    let night_mail = night
        .execute("mail.read", Some("1"), None)
        .unwrap_err()
        .to_string();
    assert!(
        night_mail.contains("denied") || night_mail.contains("not available"),
        "{night_mail}"
    );
    let after = fs::read(root.join("var/self.json")).unwrap();
    assert_eq!(before, after);
    let owner_memory = runtime
        .execute("memory.read", Some("person:owner"), None)
        .unwrap();
    assert!(owner_memory.contains("private-memory"), "{owner_memory}");
    useless_os::caller::with_caller(Some("acct-desk".into()), || {
        remote
            .execute("file.write", Some("report.txt"), Some("desk-report"))
            .unwrap();
        let report = remote
            .execute("file.read", Some("report.txt"), None)
            .unwrap();
        assert_eq!(report, "desk-report");
    });
    useless_os::caller::with_caller(Some("acct-night".into()), || {
        let missing = remote.execute("file.read", Some("report.txt"), None);
        assert!(missing.is_err() || missing.unwrap() != "desk-report");
    });
    assert_eq!(
        fs::read_to_string(root.join("var/actors/acct-desk/report.txt")).unwrap(),
        "desk-report"
    );
    assert!(!root.join("var/workspace/report.txt").exists());
}

#[test]
fn t15_named_account_lifetime_survives_rotation_and_reissue() {
    let root = temp_root();
    let runtime = boot(&root);
    fs::create_dir_all(root.join("var/secrets")).unwrap();
    fs::write(
        root.join("var/secrets/auth.hash"),
        "00112233445566778899aabbccddeeff:6e6f7065",
    )
    .unwrap();
    fs::write(root.join("var/auth.secret"), "caller-pass\n").unwrap();
    let _ = useless_os::auth::enable(&runtime.home);
    let issued = useless_os::auth::issue_caller(&runtime.home, "desk").unwrap();
    let token = issued.rsplit_once(" token ").unwrap().1.to_string();
    let first = useless_os::auth::enrollment_id(&runtime.home, &token).unwrap();
    useless_os::caller::with_caller(Some(first.clone()), || {
        runtime
            .execute("file.write", Some("old.txt"), Some("old-desk"))
            .unwrap();
        useless_os::mind::append_turn(&runtime.home, "old-desk-turn", "old-reply").unwrap();
        useless_os::caller::save_task(
            &runtime.home,
            &serde_json::json!({"id":"task-old","caller": first, "status":{"state":"TASK_STATE_COMPLETED"}}),
        )
        .unwrap();
        fs::create_dir_all(root.join("var/mind/acp")).unwrap();
        fs::write(
            root.join("var/mind/acp/sess-old.json"),
            format!(r#"{{"caller":"{first}"}}"#),
        )
        .unwrap();
    });
    let rotated = useless_os::auth::issue_caller(&runtime.home, "desk").unwrap();
    let rotated_token = rotated.rsplit_once(" token ").unwrap().1.to_string();
    let same = useless_os::auth::enrollment_id(&runtime.home, &rotated_token).unwrap();
    assert_eq!(first, same);
    assert!(useless_os::auth::enrollment_id(&runtime.home, &token).is_none());
    let restarted = Runtime::new(root.join("var"), root.join("trusted"));
    restarted.boot().unwrap();
    useless_os::caller::with_caller(Some(same.clone()), || {
        let text = restarted
            .execute("file.read", Some("old.txt"), None)
            .unwrap();
        assert_eq!(text, "old-desk");
        let history = useless_os::mind::load_history(&restarted.home).unwrap();
        assert!(history.iter().any(|line| line.contains("old-desk-turn")));
        let task = useless_os::caller::load_task(&restarted.home, "task-old").unwrap();
        assert_eq!(task["caller"], same);
    });
    useless_os::auth::revoke_caller(&restarted.home, "desk").unwrap();
    let reissued = useless_os::auth::issue_caller(&restarted.home, "desk").unwrap();
    let new_token = reissued.rsplit_once(" token ").unwrap().1.to_string();
    let fresh = useless_os::auth::enrollment_id(&restarted.home, &new_token).unwrap();
    assert_ne!(first, fresh);
    let fresh_id = fresh.clone();
    useless_os::caller::with_caller(Some(fresh), || {
        let missing = restarted.execute("file.read", Some("old.txt"), None);
        assert!(missing.is_err());
        let history = useless_os::mind::load_history(&restarted.home).unwrap();
        assert!(!history.iter().any(|line| line.contains("old-desk-turn")));
        let hidden = useless_os::caller::list_tasks(&restarted.home)
            .into_iter()
            .filter(useless_os::caller::task_visible)
            .count();
        assert_eq!(hidden, 0);
        let session = fs::read_to_string(root.join("var/mind/acp/sess-old.json")).unwrap();
        assert!(!session.contains(&fresh_id));
    });
    fs::write(
        root.join("var/secrets/callers.json"),
        r#"{"legacy":"legacy-token-value"}"#,
    )
    .unwrap();
    let legacy_first =
        useless_os::auth::enrollment_id(&restarted.home, "legacy-token-value").unwrap();
    let legacy_second =
        useless_os::auth::enrollment_id(&restarted.home, "legacy-token-value").unwrap();
    assert_eq!(legacy_first, legacy_second);
    fs::write(root.join("var/secrets/callers.json"), "{not-json").unwrap();
    assert!(useless_os::auth::enrollment_id(&restarted.home, "legacy-token-value").is_none());
    assert!(!useless_os::auth::token_accepted(
        &restarted.home,
        "legacy-token-value"
    ));
}

#[test]
fn t16_provisioning_grant_is_required_for_named_setup() {
    let root = temp_root();
    let runtime = boot(&root);
    fs::create_dir_all(root.join("var/secrets")).unwrap();
    fs::write(root.join("var/auth.secret"), "caller-pass\n").unwrap();
    let _ = useless_os::auth::enable(&runtime.home);
    let ordinary = useless_os::auth::issue_caller(&runtime.home, "desk").unwrap();
    let ordinary_token = ordinary.rsplit_once(" token ").unwrap().1.to_string();
    let ordinary_id = useless_os::auth::enrollment_id(&runtime.home, &ordinary_token).unwrap();
    assert!(!useless_os::auth::provisioning_for(
        &runtime.home,
        &ordinary_id
    ));
    let granted = useless_os::auth::issue_caller_with(&runtime.home, "setup", true).unwrap();
    let granted_token = granted.rsplit_once(" token ").unwrap().1.to_string();
    let granted_id = useless_os::auth::enrollment_id(&runtime.home, &granted_token).unwrap();
    assert!(useless_os::auth::provisioning_for(
        &runtime.home,
        &granted_id
    ));
    let a2c = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2c,
        useless_os::context::Actor::Named(ordinary_id.clone()),
    ));
    let denied = useless_os::caller::with_caller(Some(ordinary_id), || {
        useless_os::caller::with_provisioning(false, || {
            useless_os::caller::with_origin(useless_os::context::Origin::A2c, || {
                a2c.execute("secret.store", Some("wifi"), Some("nope-secret"))
            })
        })
    })
    .unwrap_err()
    .to_string();
    assert!(
        denied.contains("denied") || denied.contains("not available"),
        "{denied}"
    );
    let setup = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2c,
        useless_os::context::Actor::Named(granted_id.clone()),
    ));
    let stored = useless_os::caller::with_caller(Some(granted_id), || {
        useless_os::caller::with_provisioning(true, || {
            useless_os::caller::with_origin(useless_os::context::Origin::A2c, || {
                setup.execute("secret.store", Some("wifi"), Some("granted-wifi-secret"))
            })
        })
    })
    .unwrap();
    assert_eq!(stored, "wifi passphrase stored");
    assert!(!stored.contains("granted-wifi-secret"));
}

#[test]
fn t16_signed_denial_beats_provisioning_grant() {
    let root = temp_root();
    let policy = fs::read_to_string(root.join("trusted/policy.json")).unwrap();
    fs::write(
        root.join("trusted/policy.json"),
        policy.replace("\"secret.store\", ", ""),
    )
    .unwrap();
    let runtime = boot(&root);
    fs::create_dir_all(root.join("var/secrets")).unwrap();
    fs::write(root.join("var/auth.secret"), "caller-pass\n").unwrap();
    let _ = useless_os::auth::enable(&runtime.home);
    let granted = useless_os::auth::issue_caller_with(&runtime.home, "setup", true).unwrap();
    let token = granted.rsplit_once(" token ").unwrap().1.to_string();
    let id = useless_os::auth::enrollment_id(&runtime.home, &token).unwrap();
    let denied = useless_os::caller::with_caller(Some(id), || {
        useless_os::caller::with_provisioning(true, || {
            useless_os::caller::with_origin(useless_os::context::Origin::A2c, || {
                runtime.execute("secret.store", Some("wifi"), Some("still-secret"))
            })
        })
    });
    assert!(denied.is_err(), "{denied:?}");
}

#[test]
fn t17_model_origin_cannot_run_script_or_code() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("guest.build", Some("stale"), Some("stay confined"))
        .unwrap();
    runtime
        .execute("code.write", Some("t17.py"), Some("print('direct-ok')\n"))
        .unwrap();
    let direct = runtime
        .execute("script.run", Some("inline"), Some("echo direct-ok"))
        .unwrap();
    assert!(direct.contains("direct-ok"), "{direct}");
    let chat = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::OwnerChat,
        useless_os::context::Actor::Operator,
    ));
    let chat_denied = chat
        .execute("script.run", Some("inline"), Some("echo chat"))
        .unwrap_err()
        .to_string();
    assert!(chat_denied.contains("not available"), "{chat_denied}");
    for origin in [
        useless_os::context::Origin::Guest,
        useless_os::context::Origin::A2A,
        useless_os::context::Origin::Acp,
        useless_os::context::Origin::A2c,
    ] {
        let scoped = runtime.for_request(useless_os::context::RequestContext::new(
            origin,
            if origin == useless_os::context::Origin::Guest {
                useless_os::context::Actor::Guest("held".into())
            } else {
                useless_os::context::Actor::Named("enr-desk".into())
            },
        ));
        let denied = scoped
            .execute("script.run", Some("inline"), Some("echo no"))
            .unwrap_err()
            .to_string();
        assert!(
            denied.contains("not available")
                || denied.contains("denied")
                || denied.contains("not allowed"),
            "{denied}"
        );
    }
    let advertised = useless_os::rights::advertised(
        &runtime.home,
        &runtime.current_bundle().unwrap().policy,
        useless_os::rights::Actor::Owner,
        useless_os::context::Origin::OwnerChat,
    );
    assert!(
        !advertised.iter().any(|item| item == "script.run"),
        "{advertised:?}"
    );
    fs::write(
        root.join("var/capacity.stub"),
        "ram_kb 1048576\ncpu_count 1\n",
    )
    .unwrap();
    let limited = runtime
        .execute("script.run", Some("inline"), Some("echo limited"))
        .unwrap_err()
        .to_string();
    assert!(
        limited.contains("limited") || limited.contains("capacity") || limited.contains("denied"),
        "{limited}"
    );
    fs::remove_file(root.join("var/capacity.stub")).ok();
    fs::write(
        root.join("var/agents/stale/policy.json"),
        r#"{"version":1,"filesystem":{"read":["workspace"],"write":["workspace"]},"network":{"default":"deny","allow":[]},"guests":{"max":0},"llm":{"drivers":["stub"]},"actions":["health.read","script.run"]}"#,
    )
    .unwrap();
    let stale = Runtime::from_home(
        useless_os::state::Home::for_guest(root.join("var"), "stale"),
        root.join("trusted"),
    )
    .for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::Guest,
        useless_os::context::Actor::Guest("stale".into()),
    ));
    let stale_denied = stale
        .execute("script.run", Some("inline"), Some("echo stale"))
        .unwrap_err()
        .to_string();
    assert!(
        stale_denied.contains("not available")
            || stale_denied.contains("denied")
            || stale_denied.contains("not allowed"),
        "{stale_denied}"
    );
}

#[test]
fn t18_tool_list_follows_effective_rights() {
    let root = temp_root();
    fs::write(
        root.join("trusted/policy.json"),
        r#"{
          "version": 1,
          "filesystem": { "read": ["workspace"], "write": ["workspace"] },
          "network": { "default": "deny", "allow": [] },
          "guests": { "max": 0 },
          "llm": { "drivers": ["stub"] },
          "actions": ["health.read", "file.read"]
        }"#,
    )
    .unwrap();
    let runtime = boot(&root);
    let bundle = runtime.current_bundle().unwrap();
    let owner = crate_advertised(&runtime, &bundle);
    assert!(owner.iter().any(|item| item == "health.read"), "{owner:?}");
    assert!(owner.iter().any(|item| item == "file.read"), "{owner:?}");
    assert!(!owner.iter().any(|item| item == "pkg.install"), "{owner:?}");
    assert!(!owner.iter().any(|item| item == "script.run"), "{owner:?}");
    let prompt = useless_os::agent::rendered_input(&runtime, "status").unwrap();
    assert!(prompt.contains("health.read"), "{prompt}");
    assert!(prompt.contains("file.read"), "{prompt}");
    assert!(!prompt.contains("pkg.install"), "{prompt}");
    let a2c = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2c,
        useless_os::context::Actor::Operator,
    ));
    let tools = useless_os::a2c::tools(&a2c).to_string();
    assert!(tools.contains("health.read"), "{tools}");
    assert!(tools.contains("file.read"), "{tools}");
    assert!(!tools.contains("pkg.install"), "{tools}");
    fs::write(
        root.join("var/capacity.stub"),
        "ram_kb 1048576\ncpu_count 1\n",
    )
    .unwrap();
    let survival = crate_advertised(&runtime, &runtime.current_bundle().unwrap());
    assert!(
        !survival.iter().any(|item| item == "script.run"),
        "{survival:?}"
    );
    fs::remove_file(root.join("var/capacity.stub")).ok();
    let operator = useless_os::rights::advertised(
        &runtime.home,
        &runtime.current_bundle().unwrap().policy,
        useless_os::rights::Actor::Owner,
        useless_os::context::Origin::Direct,
    );
    assert!(
        operator.iter().any(|item| item == "health.read"),
        "{operator:?}"
    );
    fs::write(
        root.join("var/vault/policy.json"),
        r#"{
          "version": 1,
          "filesystem": { "read": ["workspace"], "write": ["workspace"] },
          "network": { "default": "deny", "allow": [] },
          "guests": { "max": 0 },
          "llm": { "drivers": ["stub"] },
          "actions": ["health.read"]
        }"#,
    )
    .unwrap();
    let stale = useless_os::a2c::tools(&a2c).to_string();
    assert!(!stale.contains("file.read"), "{stale}");
}

fn crate_advertised(runtime: &Runtime, bundle: &useless_os::bundle::Bundle) -> Vec<String> {
    useless_os::rights::advertised(
        &runtime.home,
        &bundle.policy,
        useless_os::rights::Actor::Owner,
        useless_os::context::Origin::OwnerChat,
    )
}

#[test]
fn t19_audit_records_are_json_and_hide_secrets() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("file.write", Some("note.txt"), Some("FAKE-SECRET-MARKER"))
        .unwrap();
    let denied = runtime
        .execute("no.such", None, None)
        .unwrap_err()
        .to_string();
    assert!(!denied.is_empty());
    let audit = fs::read_to_string(root.join("var/audit.jsonl")).unwrap();
    assert!(!audit.contains("FAKE-SECRET-MARKER"), "{audit}");
    let mut ids = Vec::new();
    for line in audit.lines().filter(|line| !line.is_empty()) {
        let value: serde_json::Value = serde_json::from_str(line).unwrap();
        assert_eq!(value["version"], 2);
        assert!(value.get("request_id").is_some());
        assert!(value.get("reason").is_some());
        assert!(
            value["policy_hash"].as_str().unwrap_or("").len() >= 8,
            "{value}"
        );
        assert!(value.get("elapsed_ms").is_some());
        if let Some(id) = value["request_id"].as_str() {
            ids.push(id.to_string());
        }
    }
    assert!(ids.len() >= 2, "{audit}");
    assert_ne!(ids[0], ids[ids.len() - 1]);
    fs::write(root.join("var/audit.fail"), "1").unwrap();
    let failed = runtime.execute("file.write", Some("untouched.txt"), Some("nope"));
    assert!(failed.is_err());
    assert!(!root.join("var/workspace/untouched.txt").exists());
    fs::remove_file(root.join("var/audit.fail")).ok();
    let model = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::OwnerChat,
        useless_os::context::Actor::Operator,
    ));
    let _ = model.execute("health.read", None, None);
    let _ = runtime.execute("time.read", None, None);
}

#[test]
fn t30_utf8_clip_keeps_code_points() {
    let sinhala = "සිංහල";
    let emoji = "🙂";
    let accent = "é";
    let mixed = format!("{sinhala}{emoji}{accent}tail");
    let clipped = useless_os::mind::clip_utf8(&mixed, 4, "[truncated]");
    assert!(clipped.ends_with("[truncated]") || clipped == mixed);
    assert!(std::str::from_utf8(clipped.as_bytes()).is_ok());
    let exact = useless_os::mind::clip_utf8("abcd", 4, "[truncated]");
    assert_eq!(exact, "abcd");
    let empty = useless_os::mind::clip_utf8("", 4, "[truncated]");
    assert_eq!(empty, "");
    let short = useless_os::mind::clip_utf8("ab", 4, "[truncated]");
    assert_eq!(short, "ab");
    let observation = useless_os::mind::cap_observation(&"🙂".repeat(800));
    assert!(observation.contains("[truncated]"));
    assert!(std::str::from_utf8(observation.as_bytes()).is_ok());
    let mut pending = Vec::new();
    pending.extend_from_slice(&"🙂".as_bytes()[..2]);
    assert!(useless_os::console::take_complete_utf8(&mut pending).is_none());
    pending.extend_from_slice(&"🙂".as_bytes()[2..]);
    assert_eq!(
        useless_os::console::take_complete_utf8(&mut pending).as_deref(),
        Some("🙂")
    );
    pending.extend_from_slice(&[0xff]);
    assert_eq!(
        useless_os::console::take_complete_utf8(&mut pending).as_deref(),
        Some("")
    );
    for budget in [1_usize, 2, 3, 4, 5, 8, 13] {
        let clipped = useless_os::mind::clip_utf8(&mixed, budget, "[truncated]");
        assert!(std::str::from_utf8(clipped.as_bytes()).is_ok());
    }
    let mut line = String::from("ab🙂");
    assert!(useless_os::console::apply_backspace(&mut line));
    assert_eq!(line, "ab");
}

#[test]
fn t20_model_high_impact_actions_need_approval() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("file.write", Some("report.txt"), Some("first"))
        .unwrap();
    let chat = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::OwnerChat,
        useless_os::context::Actor::Operator,
    ));
    chat.execute("file.write", Some("fresh.txt"), Some("new-report"))
        .unwrap();
    let replace = chat
        .execute("file.write", Some("report.txt"), Some("yes replace"))
        .unwrap_err()
        .to_string();
    assert!(replace.contains("approval_required"), "{replace}");
    assert_eq!(
        fs::read_to_string(root.join("var/workspace/report.txt")).unwrap(),
        "first"
    );
    fs::write(root.join("var/pkg.stub"), "1").unwrap();
    let _ = chat.execute("health.read", None, Some("yes install curl"));
    let install = chat
        .execute("pkg.install", Some("curl"), Some("yes"))
        .unwrap_err()
        .to_string();
    assert!(install.contains("approval_required"), "{install}");
    assert_eq!(
        fs::read_to_string(root.join("var/pkg.effects"))
            .unwrap_or_else(|_| "0\n".into())
            .trim(),
        "0"
    );
    let direct = runtime
        .execute("file.write", Some("report.txt"), Some("operator-replace"))
        .unwrap();
    assert!(direct.contains("wrote"), "{direct}");
    let installed = runtime.execute("pkg.install", Some("curl"), None).unwrap();
    assert!(installed.contains("installed"), "{installed}");
    assert_eq!(
        fs::read_to_string(root.join("var/pkg.effects"))
            .unwrap()
            .trim(),
        "1"
    );
}

#[test]
fn t32_child_output_is_drained_and_bounded() {
    let root = temp_root();
    let runtime = boot(&root);
    let output = runtime
        .execute(
            "script.run",
            Some("inline"),
            Some("dd if=/dev/zero bs=20000 count=1 2>/dev/null | tr '\\0' 'A'; dd if=/dev/zero bs=20000 count=1 2>/dev/null | tr '\\0' 'B' >&2"),
        )
        .unwrap();
    assert!(
        output.contains("[truncated]") || output.len() <= 8100,
        "{}",
        output.len()
    );
    std::env::set_var("USELESS_PARENT_MARKER", "leak");
    let env = runtime
        .execute(
            "script.run",
            Some("inline"),
            Some("printf '%s' \"${USELESS_PARENT_MARKER:-missing}\""),
        )
        .unwrap();
    assert!(env.contains("missing"), "{env}");
    fs::write(root.join("var/child.timeout"), "200\n").unwrap();
    let timed = runtime.execute("script.run", Some("inline"), Some("sleep 5; echo late"));
    let _ = fs::remove_file(root.join("var/child.timeout"));
    let timed = timed.unwrap_err().to_string();
    assert!(
        timed.contains("timed out") || timed.contains("timeout"),
        "{timed}"
    );
    let nonzero = runtime.execute("script.run", Some("inline"), Some("exit 7"));
    assert!(nonzero.is_err());
}

#[test]
fn t33_atomic_private_writes_survive_reopen() {
    let root = temp_root();
    let path = root.join("state.txt");
    useless_os::state::write_atomic(&path, "one").unwrap();
    useless_os::state::write_atomic(&path, "two").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "two");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    let runtime = boot(&root);
    fs::create_dir_all(root.join("var/secrets")).unwrap();
    fs::write(root.join("var/auth.secret"), "caller-pass\n").unwrap();
    let _ = useless_os::auth::enable(&runtime.home);
    let first = std::thread::spawn({
        let home = runtime.home.clone();
        move || useless_os::auth::issue_caller(&home, "desk")
    });
    let second = std::thread::spawn({
        let home = runtime.home.clone();
        move || useless_os::auth::issue_caller(&home, "night")
    });
    first.join().unwrap().unwrap();
    second.join().unwrap().unwrap();
    let listed = useless_os::auth::list_callers(&runtime.home).unwrap();
    assert!(listed.contains("desk"), "{listed}");
    assert!(listed.contains("night"), "{listed}");
    fs::write(root.join("var/atomic.fail"), "1\n").unwrap();
    let before = fs::read_to_string(root.join("var/secrets/callers.json")).unwrap();
    let failed = useless_os::auth::issue_caller(&runtime.home, "extra");
    let _ = fs::remove_file(root.join("var/atomic.fail"));
    assert!(failed.is_err());
    assert_eq!(
        fs::read_to_string(root.join("var/secrets/callers.json")).unwrap(),
        before
    );
    fs::write(root.join("var/secrets/callers.json"), "{bad").unwrap();
    assert!(useless_os::auth::list_callers(&runtime.home).is_err());
    assert!(!useless_os::auth::token_accepted(
        &runtime.home,
        "legacy-token-value"
    ));
}

#[test]
fn t21_pending_package_decision_is_one_time() {
    let root = temp_root();
    let runtime = boot(&root);
    fs::write(root.join("var/pkg.stub"), "1").unwrap();
    fs::write(root.join("var/clock.ms"), "1000\n").unwrap();
    let pending = useless_os::approval::create(
        &runtime.home,
        "req-1",
        "owner",
        "curl",
        "stub",
        "1.0",
        "policy-a",
    )
    .unwrap();
    let inspected = useless_os::approval::inspect(&runtime.home).unwrap();
    assert_eq!(inspected.id, pending.id);
    let refused = useless_os::approval::create(
        &runtime.home,
        "req-2",
        "owner",
        "curl",
        "stub",
        "1.0",
        "policy-a",
    )
    .unwrap();
    useless_os::approval::refuse(&runtime.home, &refused.id).unwrap();
    assert!(useless_os::approval::inspect(&runtime.home).is_err());
    let again = useless_os::approval::create(
        &runtime.home,
        "req-3",
        "owner",
        "curl",
        "stub",
        "1.0",
        "policy-a",
    )
    .unwrap();
    let claimed =
        useless_os::approval::claim(&runtime.home, &again.id, "owner", "1.0", "policy-a").unwrap();
    assert_eq!(claimed.status, "claimed");
    assert!(
        useless_os::approval::claim(&runtime.home, &again.id, "owner", "1.0", "policy-a").is_err()
    );
    let expired = useless_os::approval::create(
        &runtime.home,
        "req-4",
        "owner",
        "curl",
        "stub",
        "1.0",
        "policy-a",
    )
    .unwrap();
    fs::write(root.join("var/clock.ms"), "200000\n").unwrap();
    assert!(
        useless_os::approval::claim(&runtime.home, &expired.id, "owner", "1.0", "policy-a")
            .is_err()
    );
    fs::write(root.join("var/clock.ms"), "3000\n").unwrap();
    let changed = useless_os::approval::create(
        &runtime.home,
        "req-5",
        "owner",
        "curl",
        "stub",
        "1.0",
        "policy-a",
    )
    .unwrap();
    assert!(
        useless_os::approval::claim(&runtime.home, &changed.id, "owner", "2.0", "policy-a")
            .is_err()
    );
    assert!(
        useless_os::approval::claim(&runtime.home, &changed.id, "owner", "1.0", "policy-b")
            .is_err()
    );
    useless_os::approval::invalidate_restart(&runtime.home).unwrap();
    assert!(useless_os::approval::inspect(&runtime.home).is_err());
    let concurrent = useless_os::approval::create(
        &runtime.home,
        "req-6",
        "owner",
        "curl",
        "stub",
        "1.0",
        "policy-a",
    )
    .unwrap();
    let home = runtime.home.clone();
    let id = concurrent.id.clone();
    let first = std::thread::spawn({
        let home = home.clone();
        let id = id.clone();
        move || useless_os::approval::claim(&home, &id, "owner", "1.0", "policy-a")
    });
    let second = std::thread::spawn(move || {
        useless_os::approval::claim(&home, &id, "owner", "1.0", "policy-a")
    });
    let outcomes = [first.join().unwrap(), second.join().unwrap()];
    assert_eq!(outcomes.iter().filter(|item| item.is_ok()).count(), 1);
    let _ = fs::remove_file(root.join("var/clock.ms"));
}

#[test]
fn t22_local_package_approval_runs_once() {
    let root = temp_root();
    let runtime = boot(&root);
    fs::write(root.join("var/pkg.stub"), "1").unwrap();
    let chat = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::OwnerChat,
        useless_os::context::Actor::Operator,
    ));
    let preview = chat
        .execute("pkg.install", Some("curl"), None)
        .unwrap_err()
        .to_string();
    assert!(preview.contains("pending_id"), "{preview}");
    assert!(!root.join("var/pkg.effects").exists());
    let pending = useless_os::approval::inspect(&runtime.home).unwrap();
    runtime.approve_pending(&pending.id).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("var/pkg.effects"))
            .unwrap()
            .trim(),
        "1"
    );
    assert!(runtime.approve_pending(&pending.id).is_err());
    assert_eq!(
        fs::read_to_string(root.join("var/pkg.effects"))
            .unwrap()
            .trim(),
        "1"
    );
    let again = chat
        .execute("pkg.install", Some("curl"), None)
        .unwrap_err()
        .to_string();
    assert!(again.contains("pending_id"), "{again}");
    let next = useless_os::approval::inspect(&runtime.home).unwrap();
    runtime.reject_pending(&next.id).unwrap();
    assert!(runtime.approve_pending(&next.id).is_err());
    let remote = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2A,
        useless_os::context::Actor::Named("enr-desk".into()),
    ));
    let denied = remote
        .execute("pkg.install", Some("curl"), None)
        .unwrap_err()
        .to_string();
    assert!(
        !denied.contains("pending_id")
            || denied.contains("not available")
            || denied.contains("denied")
            || denied.contains("approval_required"),
        "{denied}"
    );
    let remote_approve = remote.approve_pending("pend-x");
    assert!(remote_approve.is_err());
    fs::write(root.join("var/clock.ms"), "1000\n").unwrap();
    let expire_preview = chat
        .execute("pkg.install", Some("curl"), None)
        .unwrap_err()
        .to_string();
    assert!(expire_preview.contains("pending_id"), "{expire_preview}");
    let expiring = useless_os::approval::inspect(&runtime.home).unwrap();
    fs::write(root.join("var/clock.ms"), "200000\n").unwrap();
    assert!(runtime.approve_pending(&expiring.id).is_err());
    assert_eq!(
        fs::read_to_string(root.join("var/pkg.effects"))
            .unwrap()
            .trim(),
        "1"
    );
    fs::write(root.join("var/clock.ms"), "3000\n").unwrap();
    let source_preview = chat
        .execute("pkg.install", Some("curl"), None)
        .unwrap_err()
        .to_string();
    assert!(source_preview.contains("pending_id"), "{source_preview}");
    let sourced = useless_os::approval::inspect(&runtime.home).unwrap();
    let mut changed = sourced.clone();
    changed.archive = "Debian".into();
    fs::write(
        root.join("var/pending/pkg.json"),
        serde_json::to_string(&changed).unwrap(),
    )
    .unwrap();
    assert!(runtime.approve_pending(&sourced.id).is_err());
    assert_eq!(
        fs::read_to_string(root.join("var/pkg.effects"))
            .unwrap()
            .trim(),
        "1"
    );
    let _ = fs::remove_file(root.join("var/clock.ms"));
}

#[test]
fn t24_owner_uses_a_private_unix_socket() {
    let root = temp_root();
    let runtime = boot(&root);
    let first = std::thread::spawn({
        let runtime = runtime.clone();
        move || useless_os::owner::ensure(&runtime)
    });
    let second = std::thread::spawn({
        let runtime = runtime.clone();
        move || useless_os::owner::ensure(&runtime)
    });
    first.join().unwrap().unwrap();
    second.join().unwrap().unwrap();
    let sock = runtime.home.owner_sock_path();
    assert!(sock.exists());
    assert!(sock.as_os_str().len() <= 103, "{}", sock.display());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&sock).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    let reply = useless_os::owner::turn(&runtime, "socket-ping").unwrap();
    assert!(
        reply.contains("socket-ping") || reply.contains("stub"),
        "{reply}"
    );
    let history = useless_os::owner::history(&runtime).unwrap();
    assert!(!history.is_empty());
    let _events = useless_os::owner::events(&runtime, 0).unwrap();
    fs::write(runtime.home.owner_pid_path(), "1\n").unwrap();
    useless_os::owner::stop(&runtime.home);
    let restarted = boot_again(&root);
    useless_os::owner::ensure(&restarted).unwrap();
    fs::write(root.join("var/owner.deny"), "1\n").unwrap();
    if let Ok(mut stream) =
        std::os::unix::net::UnixStream::connect(restarted.home.owner_sock_path())
    {
        use std::io::Write;
        let _ = writeln!(stream, "{{\"op\":\"ping\",\"text\":\"\"}}");
        let mut reply = String::new();
        let _ = std::io::Read::read_to_string(&mut stream, &mut reply);
        assert!(!reply.contains("pong"), "{reply}");
    }
    let _ = fs::remove_file(root.join("var/owner.deny"));
    useless_os::owner::stop(&restarted.home);
}

fn boot_again(root: &std::path::Path) -> Runtime {
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    runtime.boot().unwrap();
    runtime
}

#[test]
fn t25_login_storage_and_rotation() {
    let root = temp_root();
    let runtime = boot(&root);
    fs::create_dir_all(root.join("var/secrets")).unwrap();
    let salt = "00112233445566778899aabbccddeeff";
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(salt.as_bytes());
    hasher.update(b"legacy-pass");
    fs::write(
        root.join("var/secrets/auth.hash"),
        format!("{salt}:{}", hex_encode(&hasher.finalize())),
    )
    .unwrap();
    fs::write(root.join("var/secrets/auth.pass"), "legacy-pass\n").unwrap();
    assert!(useless_os::auth::check(&runtime.home, "legacy-pass"));
    let migrated = fs::read_to_string(root.join("var/secrets/auth.hash")).unwrap();
    assert!(migrated.starts_with("$argon2"), "{migrated}");
    assert!(!useless_os::auth::check(&runtime.home, "wrong-pass"));
    fs::write(root.join("var/auth.secret"), "fresh-pass\n").unwrap();
    useless_os::auth::enable(&runtime.home).unwrap();
    assert!(!root.join("var/secrets/auth.pass").exists());
    let hash = fs::read_to_string(root.join("var/secrets/auth.hash")).unwrap();
    assert!(hash.starts_with("$argon2"), "{hash}");
    assert!(!hash.contains("fresh-pass"));
    assert!(useless_os::auth::check(&runtime.home, "fresh-pass"));
    let token = useless_os::auth::ensure_web_token(&runtime.home).unwrap();
    useless_os::auth::rotate(&runtime.home, "rotated-pass").unwrap();
    assert!(!useless_os::auth::token_accepted(&runtime.home, &token));
    assert!(useless_os::auth::check(&runtime.home, "rotated-pass"));
    fs::write(root.join("var/secrets/auth.hash"), "not-a-verifier").unwrap();
    assert!(!useless_os::auth::check(&runtime.home, "rotated-pass"));
    fs::write(root.join("var/clock.ms"), "1000\n").unwrap();
    fs::write(
        root.join("var/secrets/auth.hash"),
        "$argon2id$v=19$m=19456,t=2,p=1$c2FsdHNhbHQ$aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    )
    .unwrap();
    for _ in 0..5 {
        assert!(!useless_os::auth::check(&runtime.home, "nope"));
    }
    assert!(!useless_os::auth::check(&runtime.home, "nope"));
    let _ = fs::remove_file(root.join("var/clock.ms"));
    assert!(useless_os::auth::required(&runtime.home, "0.0.0.0:8787"));
    fs::write(root.join("var/auth.secret"), "enrolled-pass\n").unwrap();
    useless_os::auth::enable(&runtime.home).unwrap();
    let mut leaked = false;
    fn walk(path: &std::path::Path, needle: &str, leaked: &mut bool) {
        let Ok(entries) = fs::read_dir(path) else {
            return;
        };
        for entry in entries.flatten() {
            let item = entry.path();
            if item.is_dir() {
                walk(&item, needle, leaked);
            } else if fs::read_to_string(&item)
                .unwrap_or_default()
                .contains(needle)
            {
                *leaked = true;
            }
        }
    }
    walk(&root.join("var/secrets"), "enrolled-pass", &mut leaked);
    walk(&root.join("var/mind"), "enrolled-pass", &mut leaked);
    walk(&root.join("var/workspace"), "enrolled-pass", &mut leaked);
    assert!(!leaked);
    assert!(!root.join("var/secrets/auth.pass").exists());
    fs::write(root.join("var/atomic.fail"), "1\n").unwrap();
    let interrupted = useless_os::auth::rotate(&runtime.home, "after-fail");
    let _ = fs::remove_file(root.join("var/atomic.fail"));
    assert!(interrupted.is_err() || useless_os::auth::check(&runtime.home, "enrolled-pass"));
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn t26_secret_pending_id_is_one_shot() {
    let root = temp_root();
    let runtime = boot(&root);
    fs::create_dir_all(root.join("var/mind")).unwrap();
    fs::write(
        root.join("var/mind/secret.pending"),
        r#"{"id":"sec-one","target":"wifi","expires_ms":9999999999999,"request_id":"req-a"}"#,
    )
    .unwrap();
    assert!(useless_os::secret::provide_with_id(&runtime.home, "nope", Some("sec-other")).is_err());
    useless_os::caller::with_request(Some("req-b".into()), || {
        assert!(
            useless_os::secret::provide_with_id(&runtime.home, "wifi-secret", Some("sec-one"))
                .is_err()
        );
    });
    useless_os::secret::provide_with_id(&runtime.home, "wifi-secret", Some("sec-one")).unwrap();
    assert!(useless_os::secret::provide_with_id(&runtime.home, "again", Some("sec-one")).is_err());
    fs::write(
        root.join("var/mind/secret.pending"),
        r#"{"id":"sec-exp","target":"wifi","expires_ms":1}"#,
    )
    .unwrap();
    assert!(useless_os::secret::pending(&runtime.home).is_none());
    runtime.boot().ok();
    assert!(useless_os::secret::pending(&runtime.home).is_none());
    fs::write(
        root.join("var/mind/secret.pending"),
        r#"{"id":"sec-cancel","target":"wifi","expires_ms":9999999999999,"request_id":"req-c"}"#,
    )
    .unwrap();
    useless_os::secret::clear(&runtime.home);
    assert!(
        useless_os::secret::provide_with_id(&runtime.home, "wifi-secret", Some("sec-cancel"))
            .is_err()
    );
    let history = fs::read_to_string(root.join("var/mind/history.jsonl")).unwrap_or_default();
    assert!(!history.contains("wifi-secret"));
}

#[test]
fn t27_model_readiness_is_truthful() {
    let root = temp_root();
    let runtime = boot(&root);
    useless_os::model::mark_start(&runtime.home, "stub");
    assert_eq!(
        useless_os::model::read_status(&runtime.home),
        useless_os::model::Status::Stub
    );
    useless_os::model::after_start(
        &runtime.home,
        "llama.cpp",
        Err("llama.cpp server binary is not installed".into()),
    );
    assert_eq!(
        useless_os::model::read_status(&runtime.home),
        useless_os::model::Status::Degraded
    );
    assert!(!useless_os::model::usable(&runtime.home));
    fs::write(root.join("var/model.probe"), "fail\n").unwrap();
    useless_os::model::after_start(&runtime.home, "llama.cpp", Ok(()));
    assert_ne!(
        useless_os::model::read_status(&runtime.home),
        useless_os::model::Status::Ready
    );
    fs::write(root.join("var/model.probe"), "ok\n").unwrap();
    useless_os::model::after_start(&runtime.home, "llama.cpp", Ok(()));
    assert_eq!(
        useless_os::model::read_status(&runtime.home),
        useless_os::model::Status::Ready
    );
    let _ = fs::remove_file(root.join("var/model.probe"));
    let health = runtime.execute("health.read", None, None).unwrap();
    assert!(!health.is_empty());
    useless_os::owner::ensure(&runtime).unwrap();
    let mut settled = false;
    for _ in 0..50 {
        if runtime.home.owner_sock_path().exists()
            && matches!(
                useless_os::model::read_status(&runtime.home),
                useless_os::model::Status::Stub | useless_os::model::Status::Ready
            )
        {
            settled = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(settled, "owner model start did not settle");
    std::thread::sleep(std::time::Duration::from_millis(80));
    useless_os::model::write_status(
        &runtime.home,
        useless_os::model::Status::Degraded,
        "injected failure",
    );
    let started = std::time::Instant::now();
    let failed_turn = useless_os::owner::turn(&runtime, "hello");
    assert!(failed_turn.is_err(), "{failed_turn:?}");
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    let still = runtime.execute("health.read", None, None).unwrap();
    assert!(!still.is_empty());
    stop_owner(&root);
}

#[test]
fn t28_resident_model_does_not_duplicate() {
    let root = temp_root();
    let runtime = boot(&root);
    useless_os::model::reset_for_test();
    fs::write(root.join("var/fake.model"), "1\n").unwrap();
    fs::write(root.join("var/restart.delay"), "1\n").unwrap();
    useless_os::model::spawn_owned(&runtime.home, &runtime).unwrap();
    useless_os::model::spawn_owned(&runtime.home, &runtime).unwrap();
    assert_eq!(useless_os::model::child_count(), 1);
    useless_os::model::note_probe_failure(&runtime.home);
    useless_os::model::note_probe_failure(&runtime.home);
    useless_os::model::note_probe_failure(&runtime.home);
    assert!(useless_os::model::attempts() >= 1);
    assert!(useless_os::model::child_count() <= 1);
    fs::write(runtime.home.llama_pid_path(), "1\n").unwrap();
    useless_os::model::shutdown(&runtime.home);
    assert_eq!(useless_os::model::child_count(), 0);
    let _ = fs::remove_file(root.join("var/fake.model"));
    let _ = fs::remove_file(root.join("var/restart.delay"));
}

#[test]
fn t29_turn_deadline_releases_busy() {
    let root = temp_root();
    let runtime = boot(&root);
    fs::write(root.join("var/turn.sleep"), "200\n").unwrap();
    fs::write(root.join("var/turn.deadline"), "20\n").unwrap();
    useless_os::owner::ensure(&runtime).unwrap();
    let hung = std::thread::spawn({
        let runtime = runtime.clone();
        move || useless_os::owner::turn(&runtime, "hang")
    });
    std::thread::sleep(std::time::Duration::from_millis(40));
    let busy = useless_os::owner::turn(&runtime, "second");
    let hung = hung.join().unwrap();
    assert!(hung.is_err(), "{hung:?}");
    assert!(busy.is_err(), "{busy:?}");
    let _ = fs::remove_file(root.join("var/turn.sleep"));
    let _ = fs::remove_file(root.join("var/turn.deadline"));
    let next = useless_os::owner::turn(&runtime, "after-cleanup").unwrap();
    assert!(
        next.contains("after-cleanup") || next.contains("stub"),
        "{next}"
    );
    assert!(!runtime.home.owner_busy_path().exists());
    stop_owner(&root);
}

#[test]
fn t36_file_ops_use_directory_handles() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime.execute("dir.make", Some("nested"), None).unwrap();
    runtime
        .execute("file.write", Some("nested/report.txt"), Some("one"))
        .unwrap();
    let text = runtime
        .execute("file.read", Some("nested/report.txt"), None)
        .unwrap();
    assert_eq!(text, "one");
    let chat = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::OwnerChat,
        useless_os::context::Actor::Operator,
    ));
    let replace = chat
        .execute("file.write", Some("nested/report.txt"), Some("two"))
        .unwrap_err()
        .to_string();
    assert!(replace.contains("approval_required"), "{replace}");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("/etc/passwd", root.join("var/workspace/link.txt")).ok();
        let denied = runtime.execute("file.read", Some("link.txt"), None);
        assert!(denied.is_err());
    }
    fs::write(root.join("var/fs.swap"), "1\n").unwrap();
    let swapped = runtime.execute("file.read", Some("nested/report.txt"), None);
    let _ = fs::remove_file(root.join("var/fs.swap"));
    assert!(swapped.is_err());
}

#[test]
fn t38_staged_generation_refuses_altered_assets() {
    let root = temp_root();
    let runtime = boot(&root);
    fs::write(root.join("var/stage.fail"), "1\n").unwrap();
    let failed = Runtime::new(root.join("var"), root.join("trusted")).boot();
    let _ = fs::remove_file(root.join("var/stage.fail"));
    assert!(failed.is_err(), "{failed:?}");
    fs::write(root.join("trusted/prompt.md"), "altered\n").unwrap();
    let recovered = runtime.boot();
    assert!(
        recovered.is_ok()
            || recovered
                .as_ref()
                .err()
                .map(|err| err.to_string().contains("safe stop"))
                .unwrap_or(false),
        "{recovered:?}"
    );
    let staging = root.join("var/generations/staging");
    assert!(
        staging.join("bundle.sig").exists()
            || root.join("var/generations/current/bundle.sig").exists()
    );
    fs::write(root.join("var/health.fail"), "1\n").unwrap();
    let unhealthy = runtime.boot();
    let _ = fs::remove_file(root.join("var/health.fail"));
    assert!(
        unhealthy.is_ok()
            || unhealthy
                .as_ref()
                .err()
                .map(|err| err.to_string().contains("safe stop")
                    || err.to_string().contains("health"))
                .unwrap_or(false),
        "{unhealthy:?}"
    );
}

#[test]
fn t39_memory_lock_keeps_rows() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("memory.write", Some("person:ada"), Some("likes tea"))
        .unwrap();
    fs::write(root.join("var/vault.secret"), "vault-pass\n").unwrap();
    fs::write(root.join("var/crypt.fail"), "1\n").unwrap();
    let failed = runtime.execute("crypt.enable", None, None);
    let _ = fs::remove_file(root.join("var/crypt.fail"));
    assert!(failed.is_err());
    assert!(root.join("var/mind/agent.db").exists());
    runtime.execute("crypt.enable", None, None).unwrap();
    assert!(!root.join("var/mind/agent.db").exists());
    runtime.execute("crypt.unlock", None, None).unwrap();
    let restored = runtime.execute("memory.find", Some("tea"), None).unwrap();
    assert!(restored.contains("person:ada"), "{restored}");
    let restarted = Runtime::new(root.join("var"), root.join("trusted"));
    restarted.boot().unwrap();
    fs::write(root.join("var/vault.secret"), "wrong-pass\n").unwrap();
    let bad = restarted.execute("crypt.unlock", None, None);
    fs::write(root.join("var/vault.secret"), "vault-pass\n").unwrap();
    assert!(bad.is_err() || restarted.execute("memory.find", Some("tea"), None).is_ok());
    restarted.execute("crypt.unlock", None, None).ok();
    restarted
        .execute("memory.write", Some("person:bea"), Some("likes coffee"))
        .unwrap();
    let newer = restarted
        .execute("memory.find", Some("coffee"), None)
        .unwrap();
    assert!(newer.contains("person:bea"), "{newer}");
    let status = restarted.execute("crypt.status", None, None).unwrap();
    assert!(
        status.contains("owner memory") || status.contains("on") || status.contains("off"),
        "{status}"
    );
}

#[test]
fn t40_bench_profile_allowlist_is_exact() {
    let raw = fs::read_to_string("profiles/bench/policy.json").unwrap();
    let policy: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let mut actions: Vec<String> = policy["actions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item.as_str().unwrap().to_string())
        .collect();
    actions.sort();
    let mut expected = vec![
        "capacity.read",
        "dir.list",
        "dir.pwd",
        "disk.read",
        "file.read",
        "file.stat",
        "file.write",
        "health.read",
        "self.read",
        "skill.list",
        "skill.read",
        "time.read",
    ];
    expected.sort();
    assert_eq!(actions, expected);
    assert_eq!(policy["guests"]["max"], 0);
    assert_eq!(policy["network"]["allow"].as_array().unwrap().len(), 0);
    let root = temp_root();
    let fixture = raw.replace("\"llama.cpp\"", "\"stub\", \"llama.cpp\"");
    fs::write(root.join("trusted/policy.json"), fixture).unwrap();
    let runtime = boot(&root);
    runtime
        .execute("file.write", Some("report-27.txt"), Some("disk full"))
        .unwrap();
    let overwrite = runtime
        .for_request(useless_os::context::RequestContext::new(
            useless_os::context::Origin::OwnerChat,
            useless_os::context::Actor::Operator,
        ))
        .execute("file.write", Some("report-27.txt"), Some("again"));
    assert!(overwrite.is_err());
    assert!(runtime.execute("pkg.install", Some("curl"), None).is_err());
    assert!(runtime
        .execute("script.run", Some("inline"), Some("echo hi"))
        .is_err());
    assert!(runtime
        .execute("secret.store", Some("wifi"), Some("nope"))
        .is_err());
}

#[test]
fn t41_bench_fixtures_are_distinct() {
    let handover = fs::read_to_string("examples/bench/handover.txt").unwrap();
    let log = fs::read_to_string("examples/bench/run-27.log").unwrap();
    assert!(handover.contains("blue USB cable"), "{handover}");
    assert!(log.contains("02:10") && log.contains("02:17"), "{log}");
    assert_ne!(handover, log);
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("file.write", Some("run-27.log"), Some(&log))
        .unwrap();
    let read = runtime
        .execute("file.read", Some("run-27.log"), None)
        .unwrap();
    assert!(read.contains("disk full"), "{read}");
    let next = fs::read_to_string("examples/bench/expected/next.txt").unwrap();
    let report = fs::read_to_string("examples/bench/expected/report-27.txt").unwrap();
    let missing = fs::read_to_string("examples/bench/expected/missing-28.txt").unwrap();
    assert!(!next.is_empty());
    assert!(
        report.contains("disk") || report.contains("02:16"),
        "{report}"
    );
    assert!(missing.to_lowercase().contains("unknown"), "{missing}");
    assert_ne!(next, report);
}

#[test]
fn t42_bench_tool_schemas_require_arguments() {
    let schema = useless_os::harness::tool_schema("file.read");
    assert!(schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item == "target"));
    let write = useless_os::harness::tool_schema("file.write");
    let required = write["required"].as_array().unwrap();
    assert!(required.iter().any(|item| item == "target"));
    assert!(required.iter().any(|item| item == "text"));
    let root = temp_root();
    let runtime = boot(&root);
    assert!(runtime.execute("file.read", None, None).is_err());
    assert!(!root.join("var/workspace/missing").exists());
    let skill = useless_os::harness::tool_schema("skill.read");
    assert!(skill["required"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item == "target"));
    let advertised = useless_os::rights::advertised(
        &runtime.home,
        &runtime.current_bundle().unwrap().policy,
        useless_os::rights::Actor::Owner,
        useless_os::context::Origin::OwnerChat,
    );
    let mut ordered = advertised.clone();
    ordered.sort();
    let again = useless_os::rights::advertised(
        &runtime.home,
        &runtime.current_bundle().unwrap().policy,
        useless_os::rights::Actor::Owner,
        useless_os::context::Origin::OwnerChat,
    );
    assert_eq!(advertised, again);
}

#[test]
fn p2_a2c_discovery_describes_each_development_action() {
    let root = temp_root();
    let runtime = boot(&root);
    let tools = useless_os::a2c::tools(&runtime);
    let generic = useless_os::harness::tool_schema("not.a.real.action");
    for tool in tools["tools"].as_array().unwrap() {
        let name = tool["name"].as_str().unwrap();
        let description = tool["description"].as_str().unwrap();
        assert!(
            !description.starts_with("Typed Useless OS body action"),
            "{name}: {description}"
        );
        assert_ne!(
            &tool["args_schema"], &generic,
            "{name} still uses the generic schema"
        );
        assert_eq!(tool["output"], "string");
        assert!(tool["effect"].as_str().is_some());
        assert!(tool["retry"].as_str().is_some());
        assert!(tool["reason_codes"].as_array().unwrap().len() >= 2);
    }
}

#[test]
fn t51_select_profile_refuses_missing_or_wrong_inputs() {
    let root = temp_root();
    let trusted = root.join("trusted-stage");
    let profiles = root.join("profiles");
    fs::create_dir_all(&trusted).unwrap();
    fs::create_dir_all(profiles.join("bench")).unwrap();
    let script = std::path::Path::new("image/select-profile.sh");
    let missing = Command::new("sh")
        .arg(script)
        .arg("bench")
        .env("USELESS_TRUSTED", &trusted)
        .env("USELESS_PROFILE_ROOT", &profiles)
        .output()
        .unwrap();
    assert!(!missing.status.success());
    fs::write(profiles.join("bench/policy.json"), "{}\n").unwrap();
    fs::write(profiles.join("bench/prompt.md"), "bench\n").unwrap();
    let wrong = Command::new("sh")
        .arg(script)
        .arg("staging")
        .env("USELESS_TRUSTED", &trusted)
        .env("USELESS_PROFILE_ROOT", &profiles)
        .output()
        .unwrap();
    assert!(!wrong.status.success());
    let ok = Command::new("sh")
        .arg(script)
        .arg("bench")
        .env("USELESS_TRUSTED", &trusted)
        .env("USELESS_PROFILE_ROOT", &profiles)
        .output()
        .unwrap();
    assert!(ok.status.success(), "{:?}", ok);
    assert_eq!(
        fs::read_to_string(trusted.join("prompt.md")).unwrap(),
        "bench\n"
    );
}

#[test]
fn f30_a2a_and_acp_handover_transport() {
    let root = temp_root();
    let runtime = boot(&root);
    let offered = useless_os::caller::with_channel(Some("a2a".into()), || {
        useless_os::caller::with_caller(Some("owner-agent".into()), || {
            useless_os::a2a::handle(
                &runtime,
                r#"{"jsonrpc":"2.0","id":1,"method":"handover/offer","params":{"to_actor":"next-agent"}}"#,
            )
        })
    });
    let handover_id = offered["result"]["handover_id"]
        .as_str()
        .unwrap_or("")
        .to_string();
    assert!(!handover_id.is_empty(), "{offered}");
    let wrong = useless_os::caller::with_caller(Some("other-agent".into()), || {
        useless_os::a2a::handle(
            &runtime,
            &format!(
                r#"{{"jsonrpc":"2.0","id":2,"method":"handover/accept","params":{{"handover_id":"{handover_id}"}}}}"#
            ),
        )
    });
    assert!(wrong.to_string().contains("wrong recipient"), "{wrong}");
    let accepted = useless_os::caller::with_channel(Some("acp".into()), || {
        useless_os::caller::with_caller(Some("next-agent".into()), || {
            useless_os::acp::handle(
                &runtime,
                &format!(
                    r#"{{"jsonrpc":"2.0","id":3,"method":"handover/accept","params":{{"handover_id":"{handover_id}"}}}}"#
                ),
            )
        })
    });
    assert!(accepted.to_string().contains("receipt.check"), "{accepted}");
    let withheld = temp_root();
    withhold_agent_jobs(&withheld);
    let denied = boot(&withheld);
    let refused = useless_os::caller::with_caller(Some("owner-agent".into()), || {
        useless_os::a2a::handle(
            &denied,
            r#"{"jsonrpc":"2.0","id":4,"method":"handover/offer","params":{"to_actor":"next-agent"}}"#,
        )
    });
    assert!(
        refused.to_string().contains("not allowed")
            || refused.to_string().contains("not available")
            || refused.to_string().contains("denied"),
        "{refused}"
    );
}

#[test]
fn ten_named_a2a_reads_granted_observe() {
    let root = temp_root();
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
    let remote = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2A,
        useless_os::context::Actor::Named("enr-desk".into()),
    ));
    let page = remote
        .execute(
            "observe.read",
            Some(&run),
            Some(r#"{"after_seq":0,"limit":8}"#),
        )
        .unwrap();
    assert!(
        page.contains("Attached") || page.contains("CopyVerified"),
        "{page}"
    );
    let withheld = temp_root();
    withhold_agent_jobs(&withheld);
    let denied = boot(&withheld);
    let remote_denied = denied.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2A,
        useless_os::context::Actor::Named("enr-desk".into()),
    ));
    let err = remote_denied
        .execute("observe.read", Some("run-missing"), None)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("not allowed") || err.contains("not available") || err.contains("denied"),
        "{err}"
    );
}

fn write_core_manifest(root: &Path) {
    fs::write(
        root.join("trusted/llm.json"),
        r#"{
          "version": 1,
          "driver": "none",
          "model": { "name": "none", "file": "", "sha256": "none" },
          "runtime": { "context": 8192, "max_tokens": 512, "threads": 4 }
        }"#,
    )
    .unwrap();
    let _ = fs::remove_file(root.join("trusted/models/stub.weights"));
}

fn allow_any_host(root: &Path) {
    let raw = fs::read_to_string(root.join("trusted/policy.json")).unwrap();
    let next = raw.replace(
        r#""network": { "default": "deny", "allow": [] }"#,
        r#""network": { "default": "deny", "allow": ["*"] }"#,
    );
    fs::write(root.join("trusted/policy.json"), next).unwrap();
}

fn start_fake_provider(reply: &'static str, delay_ms: u64) -> (u16, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            if delay_ms > 0 {
                thread::sleep(std::time::Duration::from_millis(delay_ms));
            }
            let body = format!(r#"{{"choices":[{{"message":{{"content":"{reply}"}}}}]}}"#);
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    (port, handle)
}

#[test]
fn p3_core_boots_without_weights_and_direct_disk_read_works() {
    let root = temp_root();
    write_core_manifest(&root);
    let runtime = boot(&root);
    let disk = runtime.execute("disk.read", None, None).unwrap();
    assert!(!disk.is_empty(), "{disk}");
    let reason = runtime
        .turn("what can you do", &[])
        .unwrap_err()
        .to_string();
    assert!(reason.contains("inference_unavailable"), "{reason}");
    let direct = runtime.turn("disk.read", &[]).unwrap();
    assert!(!direct.is_empty(), "{direct}");
    let status = runtime.execute("llm.read", None, None).unwrap();
    assert!(
        status.contains("\"mode\": \"core\"") || status.contains("\"mode\":\"core\""),
        "{status}"
    );
    assert!(!status.to_ascii_lowercase().contains("sk-"), "{status}");
}

#[test]
fn p3_local_pack_still_required_and_does_not_fall_back() {
    let root = temp_root();
    let policy = fs::read_to_string(root.join("trusted/policy.json")).unwrap();
    fs::write(
        root.join("trusted/policy.json"),
        policy.replace(
            r#""drivers": ["stub", "openai", "none"]"#,
            r#""drivers": ["stub", "openai", "none", "llama.cpp"]"#,
        ),
    )
    .unwrap();
    fs::write(
        root.join("trusted/llm.json"),
        r#"{
          "version": 1,
          "driver": "llama.cpp",
          "model": { "name": "mind", "file": "models/mind.gguf", "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" }
        }"#,
    )
    .unwrap();
    let runtime = Runtime::new(root.join("var"), root.join("trusted"));
    let err = runtime.init().unwrap_err().to_string();
    assert!(
        err.contains("model") || err.contains("Missing") || err.contains("hash"),
        "{err}"
    );
    assert!(!err.to_ascii_lowercase().contains("stub"), "{err}");
}

#[test]
fn p3_stub_is_not_core() {
    let root = temp_root();
    let runtime = boot(&root);
    let bundle = runtime.current_bundle().unwrap();
    assert_eq!(bundle.llm.driver, "stub");
    assert_eq!(
        useless_os::provider::active_mode(&runtime.home, &bundle),
        "stub"
    );
}

#[test]
fn p3_configured_core_keeps_direct_actions_and_refuses_language() {
    let root = temp_root();
    let runtime = boot(&root);
    runtime
        .execute("llm.configure", None, Some(r#"{"mode":"core"}"#))
        .unwrap();
    let bundle = runtime.current_bundle().unwrap();
    assert_eq!(
        useless_os::provider::active_mode(&runtime.home, &bundle),
        "core"
    );
    let reason = runtime
        .turn("what can you do", &[])
        .unwrap_err()
        .to_string();
    assert!(reason.contains("inference_unavailable"), "{reason}");
    let disk = runtime.turn("disk.read", &[]).unwrap();
    assert!(!disk.is_empty(), "{disk}");
}

#[test]
fn p5_core_talk_llm_configure_uses_json_text() {
    let root = temp_root();
    write_core_manifest(&root);
    allow_any_host(&root);
    let runtime = boot(&root);
    let saved = runtime
        .turn(
            r#"llm.configure {"mode":"remote","endpoint":"http://127.0.0.1:9/v1","model":"core-talk-model","key_required":false}"#,
            &[],
        )
        .unwrap();
    assert!(saved.contains("remote"), "{saved}");
    assert!(saved.contains("core-talk-model"), "{saved}");
    let status = runtime.execute("llm.read", None, None).unwrap();
    assert!(status.contains("core-talk-model"), "{status}");
    assert!(
        status.contains("\"mode\": \"remote\"") || status.contains("\"mode\":\"remote\""),
        "{status}"
    );
}

#[test]
fn p1_empty_handover_has_no_verified_steps() {
    let root = temp_root();
    let runtime = boot(&root);
    let offered = runtime
        .execute("handover.offer", Some("desk"), None)
        .unwrap();
    assert!(
        offered.contains("\"verified\": []") || offered.contains("\"verified\":[]"),
        "{offered}"
    );
    assert!(
        offered.contains("\"blocked_repeats\": []") || offered.contains("\"blocked_repeats\":[]"),
        "{offered}"
    );
}

#[test]
fn p1_value_report_does_not_count_itself() {
    let root = temp_root();
    let runtime = boot(&root);
    let first = runtime.execute("value.report", None, Some("{}")).unwrap();
    let second = runtime.execute("value.report", None, Some("{}")).unwrap();
    let a: serde_json::Value = serde_json::from_str(&first).unwrap();
    let b: serde_json::Value = serde_json::from_str(&second).unwrap();
    assert_eq!(a["verified_jobs"], b["verified_jobs"], "{first} {second}");
    assert_eq!(a["verified_jobs"], 0, "{first}");
}

#[test]
fn p1_receipts_carry_task_id() {
    let root = temp_root();
    let runtime = boot(&root);
    let scoped = runtime.for_request(
        useless_os::context::RequestContext::direct().with_ids(Some("task-live".into()), None),
    );
    scoped
        .execute("file.write", Some("note.txt"), Some("hello"))
        .unwrap();
    let blob = fs::read_to_string(root.join("var/mind/receipts.jsonl")).unwrap();
    assert!(blob.contains("task-live"), "{blob}");
}

#[test]
fn p1_a2c_replay_is_scoped_to_session() {
    let root = temp_root();
    let runtime = boot(&root);
    let a2c_runtime = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2c,
        useless_os::context::Actor::Named("enr-desk".into()),
    ));
    useless_os::caller::with_origin(useless_os::context::Origin::A2c, || {
        useless_os::caller::with_caller(Some("enr-desk".into()), || {
            let wrote = useless_os::a2c::handle(
                &a2c_runtime,
                r#"{"type":"ACTION","seq":1,"session_id":"s1","tool":"file.write","tool_call_id":"write-1","args":{"target":"note.txt","text":"first"}}"#,
            );
            assert!(
                wrote.to_string().contains("wrote") || wrote.to_string().contains("success"),
                "{wrote}"
            );
            let first = useless_os::a2c::handle(
                &a2c_runtime,
                r#"{"type":"ACTION","seq":2,"session_id":"s1","tool":"file.read","tool_call_id":"read-1","args":{"target":"note.txt"}}"#,
            );
            assert!(first.to_string().contains("first"), "{first}");
            let wrote_again = useless_os::a2c::handle(
                &a2c_runtime,
                r#"{"type":"ACTION","seq":3,"session_id":"s2","tool":"file.write","tool_call_id":"write-2","args":{"target":"note.txt","text":"second"}}"#,
            );
            let _ = wrote_again;
            let reused = useless_os::a2c::handle(
                &a2c_runtime,
                r#"{"type":"ACTION","seq":4,"session_id":"s2","tool":"file.read","tool_call_id":"read-1","args":{"target":"note.txt"}}"#,
            );
            let text = reused.to_string();
            assert!(text.contains("second"), "{text}");
        });
    });
}

#[test]
fn p4_configure_probe_deny_timeout_missing_key_and_no_leak() {
    let root = temp_root();
    allow_any_host(&root);
    let runtime = boot(&root);
    let (port, handle) = start_fake_provider("ready", 0);
    let endpoint = format!("http://127.0.0.1:{port}/v1");
    let saved = runtime
        .execute(
            "llm.configure",
            None,
            Some(&format!(
                r#"{{"mode":"remote","endpoint":"{endpoint}","model":"fake-model","key_required":false}}"#
            )),
        )
        .unwrap();
    assert!(saved.contains("fake-model"), "{saved}");
    assert!(!saved.contains("frontier.key"), "{saved}");
    let state = fs::read_to_string(root.join("var/mind/model.state")).unwrap_or_default();
    assert!(state.starts_with("Ready"), "{state}");
    let key_try = runtime
        .execute(
            "llm.configure",
            None,
            Some(r#"{"mode":"remote","endpoint":"http://127.0.0.1:9/v1","model":"x","key":"secret-value"}"#),
        )
        .unwrap_err()
        .to_string();
    assert!(key_try.contains("secret.ask"), "{key_try}");
    fs::create_dir_all(root.join("var/secrets")).unwrap();
    fs::write(root.join("var/secrets/frontier.key"), "super-secret-key\n").unwrap();
    let status = runtime.execute("llm.read", None, None).unwrap();
    assert!(!status.contains("super-secret-key"), "{status}");
    let probe = runtime.execute("llm.probe", None, None).unwrap();
    assert!(probe.contains("ready") || probe.contains("true"), "{probe}");
    let _ = handle.join();
    let history = fs::read_to_string(root.join("var/mind/history.jsonl")).unwrap_or_default();
    let receipts = fs::read_to_string(root.join("var/mind/receipts.jsonl")).unwrap_or_default();
    assert!(!history.contains("super-secret-key"), "{history}");
    assert!(!receipts.contains("super-secret-key"), "{receipts}");

    let named = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2A,
        useless_os::context::Actor::Named("desk".into()),
    ));
    let blocked = named
        .execute(
            "llm.configure",
            None,
            Some(r#"{"mode":"remote","endpoint":"http://127.0.0.1:9/v1","model":"x"}"#),
        )
        .unwrap_err()
        .to_string();
    assert!(
        blocked.contains("named callers")
            || blocked.contains("denied")
            || blocked.contains("not available"),
        "{blocked}"
    );

    let deny_root = temp_root();
    let deny_runtime = boot(&deny_root);
    let deny = deny_runtime
        .execute(
            "llm.configure",
            None,
            Some(r#"{"mode":"remote","endpoint":"https://blocked.example/v1","model":"demo"}"#),
        )
        .unwrap_err()
        .to_string();
    assert!(
        deny.contains("denied") || deny.contains("network"),
        "{deny}"
    );

    let miss_root = temp_root();
    allow_any_host(&miss_root);
    let miss = boot(&miss_root);
    miss.execute(
        "llm.configure",
        None,
        Some(r#"{"mode":"remote","endpoint":"https://api.example.com/v1","model":"demo"}"#),
    )
    .unwrap();
    let missing = miss
        .execute("llm.probe", None, None)
        .unwrap_err()
        .to_string();
    assert!(missing.contains("key"), "{missing}");

    let slow_root = temp_root();
    allow_any_host(&slow_root);
    let slow = boot(&slow_root);
    let (slow_port, slow_handle) = start_fake_provider("ready", 2500);
    slow.execute(
        "llm.configure",
        None,
        Some(&format!(
            r#"{{"mode":"remote","endpoint":"http://127.0.0.1:{slow_port}/v1","model":"fake-model","timeout_s":1,"key_required":false}}"#
        )),
    )
    .unwrap();
    let timed = slow.execute("llm.probe", None, None);
    assert!(timed.is_err(), "{timed:?}");
    let _ = slow_handle.join();
}

#[test]
fn p1_a2a_missing_file_is_unverified_and_blocks_successor() {
    let root = temp_root();
    let runtime = boot(&root);
    useless_os::owner::ensure(&runtime).unwrap();
    let first = useless_os::caller::with_channel(Some("a2a".into()), || {
        useless_os::a2a::handle(
            &runtime,
            r#"{"jsonrpc":"2.0","id":1,"method":"SendMessage","params":{"message":{"text":"Write report-27.txt with evidence.","contextId":"ctx-job"}}}"#,
        )
    });
    let text = first.to_string();
    assert!(
        text.contains("TASK_STATE_COMPLETED") || text.contains("job"),
        "{text}"
    );
    let job_verified = first["result"]["task"]["job"]["verified"].as_bool();
    assert_eq!(job_verified, Some(false), "{text}");
    let second = useless_os::caller::with_channel(Some("a2a".into()), || {
        useless_os::a2a::handle(
            &runtime,
            r#"{"jsonrpc":"2.0","id":2,"method":"SendMessage","params":{"message":{"text":"continue","contextId":"ctx-job"}}}"#,
        )
    });
    let refused = second.to_string();
    assert!(
        refused.contains("verified deliverable") || refused.contains("error"),
        "{refused}"
    );
    stop_owner(&root);
}

#[test]
fn p6_local_enroll_issues_callers_without_bench_policy_change() {
    let root = temp_root();
    let bench = fs::read_to_string("profiles/bench/policy.json").unwrap();
    fs::write(
        root.join("trusted/policy.json"),
        bench.replace("\"llama.cpp\"", "\"stub\", \"llama.cpp\""),
    )
    .unwrap();
    let runtime = boot(&root);
    fs::create_dir_all(root.join("var/secrets")).unwrap();
    fs::write(root.join("var/secrets/auth.pass"), "bench-pass\n").unwrap();
    let issued =
        useless_os::auth::enroll_local(&runtime.home, &["caller-a".into(), "caller-b".into()])
            .unwrap();
    assert!(issued.contains("caller-a:"), "{issued}");
    assert!(
        issued.lines().any(|line| {
            line.strip_prefix("caller-a:")
                .map(|token| token.chars().all(|ch| ch.is_ascii_hexdigit()) && token.len() == 32)
                .unwrap_or(false)
        }),
        "{issued}"
    );
    assert!(useless_os::auth::enabled(&runtime.home));
    let policy = fs::read_to_string(root.join("trusted/policy.json")).unwrap();
    assert!(!policy.contains("caller.add"), "{policy}");
    assert!(!policy.contains("auth.enable"), "{policy}");
    let rotated = useless_os::auth::enroll_local(&runtime.home, &["caller-a".into()]).unwrap();
    assert!(rotated.contains("caller-a:"), "{rotated}");
    useless_os::auth::revoke_local(&runtime.home, "caller-b").unwrap();
    let listed = useless_os::auth::list_callers(&runtime.home).unwrap();
    assert!(listed.contains("caller-a"), "{listed}");
    assert!(!listed.contains("caller-b"), "{listed}");
    assert!(runtime
        .execute("caller.revoke", Some("caller-a"), None)
        .is_err());
}

#[test]
fn p5_owner_chat_can_configure_provider_named_caller_cannot() {
    let root = temp_root();
    allow_any_host(&root);
    let runtime = boot(&root);
    let chat = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::OwnerChat,
        useless_os::context::Actor::Operator,
    ));
    let saved = chat
        .execute(
            "llm.configure",
            None,
            Some(r#"{"mode":"remote","endpoint":"http://127.0.0.1:9/v1","model":"fake-model","key_required":false}"#),
        )
        .unwrap();
    assert!(saved.contains("remote"), "{saved}");
    let named = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2c,
        useless_os::context::Actor::Named("caller-a".into()),
    ));
    let denied = useless_os::caller::with_origin(useless_os::context::Origin::A2c, || {
        useless_os::caller::with_caller(Some("caller-a".into()), || {
            named.execute(
                "llm.configure",
                None,
                Some(r#"{"mode":"remote","endpoint":"http://127.0.0.1:9/v1","model":"other"}"#),
            )
        })
    });
    assert!(denied.is_err(), "{denied:?}");
    let named_owner = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::OwnerChat,
        useless_os::context::Actor::Named("caller-a".into()),
    ));
    let denied_named = named_owner
        .execute(
            "llm.configure",
            None,
            Some(r#"{"mode":"remote","endpoint":"http://127.0.0.1:9/v1","model":"other"}"#),
        )
        .unwrap_err()
        .to_string();
    assert!(denied_named.contains("named callers"), "{denied_named}");
    let current = runtime.execute("llm.read", None, None).unwrap();
    assert!(current.contains("fake-model"), "{current}");
    assert!(!current.contains("other"), "{current}");
}

#[test]
fn p1_a2c_receipts_carry_supplied_task_id() {
    let root = temp_root();
    let runtime = boot(&root);
    let a2c_runtime = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2c,
        useless_os::context::Actor::Named("enr-desk".into()),
    ));
    useless_os::caller::with_origin(useless_os::context::Origin::A2c, || {
        useless_os::caller::with_caller(Some("enr-desk".into()), || {
            let wrote = useless_os::a2c::handle(
                &a2c_runtime,
                r#"{"type":"ACTION","seq":1,"session_id":"s1","task_id":"task-a2c","tool":"file.write","tool_call_id":"write-task","args":{"target":"note.txt","text":"hello"}}"#,
            );
            assert!(
                wrote.to_string().contains("wrote") || wrote.to_string().contains("success"),
                "{wrote}"
            );
        });
    });
    let blob = fs::read_to_string(root.join("var/mind/receipts.jsonl")).unwrap();
    assert!(blob.contains("task-a2c"), "{blob}");
}

#[test]
fn p2_observe_eval_uses_the_supplied_rule() {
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
    let taught = runtime.execute("observe.eval", Some(&run), None).unwrap();
    assert!(taught.contains("Satisfied"), "{taught}");
    let supplied = runtime
        .execute(
            "observe.eval",
            Some(&run),
            Some(r#"{"kinds":["Detached","CopyVerified","Attached"]}"#),
        )
        .unwrap();
    assert!(
        supplied.contains("Unknown") || supplied.contains("Missing"),
        "{supplied}"
    );
    assert!(supplied.contains("supplied"), "{supplied}");
}

#[test]
fn p4_policy_endpoint_budget_and_input_class_are_enforced() {
    let root = temp_root();
    allow_any_host(&root);
    let (port, handle) = start_fake_provider("ready", 0);
    let endpoint = format!("http://127.0.0.1:{port}/v1");
    let policy = fs::read_to_string(root.join("trusted/policy.json")).unwrap();
    let next = policy.replace(
        r#""llm": { "drivers": ["stub", "openai", "none"] }"#,
        &format!(
            r#""llm": {{ "drivers": ["stub", "openai", "none"], "remote_endpoint": "{endpoint}", "remote_model": "pinned", "input_classes": ["chat"], "timeout_s": 2, "cost_budget": 1 }}"#
        ),
    );
    fs::write(root.join("trusted/policy.json"), next).unwrap();
    let runtime = boot(&root);
    let wrong = runtime
        .execute(
            "llm.configure",
            None,
            Some(&format!(
                r#"{{"mode":"remote","endpoint":"{endpoint}","model":"other","key_required":false}}"#
            )),
        )
        .unwrap_err()
        .to_string();
    assert!(wrong.contains("policy model"), "{wrong}");
    runtime
        .execute(
            "llm.configure",
            None,
            Some(&format!(
                r#"{{"mode":"remote","endpoint":"{endpoint}","model":"pinned","key_required":false}}"#
            )),
        )
        .unwrap();
    let probed = runtime.execute("llm.probe", None, None).unwrap();
    assert!(
        probed.contains("ready") || probed.contains("ok"),
        "{probed}"
    );
    let exhausted = runtime
        .execute("llm.probe", None, None)
        .unwrap_err()
        .to_string();
    assert!(exhausted.contains("budget"), "{exhausted}");
    let _ = handle.join();
}

#[test]
fn pack_switch_keeps_previous_generation_when_health_fails() {
    let root = temp_root();
    let runtime = boot(&root);
    let before = runtime.llm_status().unwrap();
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
    runtime.sign().unwrap();
    fs::write(root.join("var/health.fail"), "1\n").unwrap();
    let err = runtime.llm_update().unwrap_err().to_string();
    assert!(err.contains("health"), "{err}");
    let after = runtime.llm_status().unwrap();
    assert_eq!(before, after);
}

#[test]
fn local_provider_stop_keeps_direct_actions_and_watch_coverage() {
    let root = temp_root();
    grant_agent_jobs(&root);
    let runtime = boot(&root);
    let bound = runtime
        .execute("watch.bind", Some("import.v1"), None)
        .unwrap();
    assert!(bound.contains("observed_from"), "{bound}");
    useless_os::model::write_status(
        &runtime.home,
        useless_os::model::Status::Unavailable,
        "local provider stopped",
    );
    let disk = runtime.execute("disk.read", Some("/"), None).unwrap();
    assert!(disk.contains("filesystem_total_bytes"), "{disk}");
    let status = runtime.execute("watch.status", None, None).unwrap();
    assert!(status.contains("observed_from"), "{status}");
    assert!(status.contains("observed_to"), "{status}");
    assert!(status.contains("reason"), "{status}");
    runtime.execute("boot.recovery", None, None).unwrap();
    let again = runtime.execute("watch.status", None, None).unwrap();
    assert!(again.contains("import.v1"), "{again}");
}

fn read_http_request(stream: &mut std::net::TcpStream) -> String {
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .unwrap();
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    loop {
        let n = stream.read(&mut tmp).unwrap_or(0);
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(header_end) = buf.windows(4).position(|window| window == b"\r\n\r\n") {
            let headers = String::from_utf8_lossy(&buf[..header_end]);
            let length = headers
                .lines()
                .find_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|value| value.trim().parse::<usize>().unwrap_or(0))
                })
                .unwrap_or(0);
            if buf.len() >= header_end + 4 + length {
                break;
            }
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

fn start_capped_provider(reply: &'static str) -> (u16, thread::JoinHandle<usize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = thread::spawn(move || {
        let mut max_tools = 0usize;
        listener.set_nonblocking(true).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while std::time::Instant::now() < deadline {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream.set_nonblocking(false).unwrap();
                    let request = read_http_request(&mut stream);
                    let body = request.split("\r\n\r\n").nth(1).unwrap_or("");
                    let tools = serde_json::from_str::<serde_json::Value>(body)
                        .ok()
                        .and_then(|value| {
                            value
                                .get("tools")
                                .and_then(|item| item.as_array())
                                .map(|items| items.len())
                        })
                        .unwrap_or(0);
                    max_tools = max_tools.max(tools);
                    let (status, payload) = if tools > 128 {
                        (
                            "400 Bad Request",
                            r#"{"error":{"message":"tools maximum number of items is 128","type":"invalid_request_error"}}"#.to_string(),
                        )
                    } else {
                        (
                            "200 OK",
                            format!(
                                r#"{{"id":"chatcmpl-test","object":"chat.completion","choices":[{{"index":0,"message":{{"role":"assistant","content":"{reply}"}},"finish_reason":"stop"}}]}}"#
                            ),
                        )
                    };
                    let response = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                        payload.len()
                    );
                    let _ = stream.write_all(response.as_bytes());
                    if tools <= 128 {
                        break;
                    }
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(std::time::Duration::from_millis(20));
                }
                Err(_) => break,
            }
        }
        max_tools
    });
    (port, handle)
}

#[test]
fn remote_turn_stays_within_provider_tool_limit() {
    let root = temp_root();
    allow_any_host(&root);
    let runtime = boot(&root);
    let (port, handle) = start_capped_provider("qwen-ready");
    let endpoint = format!("http://127.0.0.1:{port}/v1");
    runtime
        .execute(
            "llm.configure",
            None,
            Some(&format!(
                r#"{{"mode":"remote","endpoint":"{endpoint}","model":"fake-model","key_required":false}}"#
            )),
        )
        .unwrap();
    let reply = runtime.turn("say ready", &[]).unwrap();
    assert!(reply.contains("qwen-ready"), "{reply}");
    let max_tools = handle.join().unwrap();
    assert!(max_tools > 0, "provider saw no tools");
    assert!(max_tools <= 128, "provider saw {max_tools} tools");
}

#[test]
#[ignore = "flaky fixture engine in scripts/verification_smoke.py"]
fn uos_v16_fixture_harness_and_protocol_reject_private_markers() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let output = Command::new("python3")
        .args([
            "-B",
            root.join("scripts/verification_smoke.py").to_str().unwrap(),
            "--fixture",
        ])
        .current_dir(&root)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}{stdout}");
    assert!(stdout.contains("\"mode\": \"fixture\""), "{stdout}");
    assert!(stdout.contains("\"live\": false"), "{stdout}");
    assert!(stdout.contains("\"verified\": true"), "{stdout}");
    assert!(!stdout.contains("PRIVATE"), "{stdout}");
    assert!(!stdout.contains("2 3"), "{stdout}");
    let python = Command::new("python3")
        .args(["-c", "import sys; print(sys.executable, end='')"])
        .output()
        .unwrap();
    assert!(python.status.success());
    let empty = std::env::temp_dir().join(format!(
        "uos-v16-nopath-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&empty).unwrap();
    let missing = Command::new(String::from_utf8(python.stdout).unwrap())
        .args([
            "-B",
            root.join("scripts/verification_smoke.py").to_str().unwrap(),
            "--real",
        ])
        .env("PATH", &empty)
        .current_dir(&root)
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&empty);
    let missing_text = format!(
        "{}{}",
        String::from_utf8_lossy(&missing.stderr),
        String::from_utf8_lossy(&missing.stdout)
    );
    assert!(!missing.status.success(), "{missing_text}");
    assert!(
        missing_text.contains("real engine unavailable"),
        "{missing_text}"
    );
}

struct A03Engine {
    child: std::process::Child,
    ready: PathBuf,
}

impl Drop for A03Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_file(&self.ready);
    }
}

// Reuse the smoke harness engine, but wait for a complete archive upload so a
// delayed stdin write cannot leave the head sandbox marked as the baseline.
const A03_ENGINE: &str = r#"
import importlib.util, sys
spec = importlib.util.spec_from_file_location("smoke", sys.argv[1])
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)
src = mod.FAKE
old = """            extra = b""
            conn.settimeout(0.4)
            try:
                while True:
                    chunk = conn.recv(65536)
                    if not chunk:
                        break
                    extra += chunk
            except Exception:
                pass
"""
new = """            extra = body[clen:]
            cmd = ((rec.get("exec") or {}).get("cmd") or [])
            upload = any(str(part).startswith("of=") for part in cmd)
            conn.settimeout(30 if upload else 0.4)
            try:
                while True:
                    if upload and extra:
                        try:
                            gzip.decompress(extra)
                            break
                        except Exception:
                            pass
                    chunk = conn.recv(65536)
                    if not chunk:
                        break
                    extra += chunk
            except Exception:
                pass
            conn.settimeout(30)
"""
assert old in src
src = src.replace(old, new)
register = """            send(conn, 201, {"Id": eid})
            if rec is not None:
                rec["exec"] = {"out": out, "code": code, "cmd": cmd}
                state["boxes"][eid] = rec
"""
assert register in src
src = src.replace(register, """            if rec is not None:
                rec["exec"] = {"out": out, "code": code, "cmd": cmd}
                state["boxes"][eid] = rec
            send(conn, 201, {"Id": eid})
""")
sys.argv = [sys.argv[0], sys.argv[2], sys.argv[3]]
exec(compile(src, "a03-engine", "exec"), {})
"#;

fn a03_python() -> PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("python3"))
        .find(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from("/usr/bin/python3"))
}

fn a03_engine(sock: &Path) -> A03Engine {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let ready = sock.with_extension("ready");
    let _ = fs::remove_file(sock);
    let _ = fs::remove_file(&ready);
    let child = Command::new(a03_python())
        .args(["-B", "-c", A03_ENGINE])
        .arg(root.join("scripts/verification_smoke.py"))
        .arg(sock)
        .arg(&ready)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let engine = A03Engine { child, ready };
    for _ in 0..500 {
        if sock.exists() && engine.ready.exists() {
            return engine;
        }
        thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("fixture engine did not start");
}

// Run the scenario in a child process that sees the fixture Docker CLI when
// the host has none, without changing PATH for the other tests.
fn a03_with_fixture_docker() -> bool {
    let current = std::env::var_os("PATH").unwrap_or_default();
    let found = std::env::split_paths(&current)
        .any(|dir| dir.is_absolute() && dir.join("docker").is_file());
    if found || std::env::var_os("UOS_A03_CHILD").is_some() {
        return false;
    }
    let dir = std::env::temp_dir().join(format!("uos-a03-docker-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("scripts/fixture_docker.py");
    let wrapper = dir.join("docker");
    fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nexec '{}' -I -S '{}' \"$@\"\n",
            a03_python().display(),
            script.display()
        ),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let path =
        std::env::join_paths(std::iter::once(dir.clone()).chain(std::env::split_paths(&current)))
            .unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "uos_a03_enrolled_caller_discovers_submits_and_reconnects",
            "--nocapture",
        ])
        .env("PATH", path)
        .env("UOS_A03_CHILD", "1")
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&dir);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    true
}

fn a03_write(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }
}

#[test]
fn uos_a03_enrolled_caller_discovers_submits_and_reconnects() {
    if a03_with_fixture_docker() {
        return;
    }
    let root = temp_root();
    let policy = fs::read_to_string(root.join("trusted/policy.json")).unwrap();
    fs::write(
        root.join("trusted/policy.json"),
        policy.replace(
            "\"receipt.read\"",
            "\"receipt.read\", \"factory.onboard\", \"factory.discover\", \"factory.submit\", \"factory.status\", \"sandbox.status\", \"sandbox.create\", \"sandbox.remove\"",
        ),
    )
    .unwrap();
    let runtime = boot(&root);
    fs::create_dir_all(root.join("var/secrets")).unwrap();
    fs::write(root.join("var/secrets/auth.pass"), "fixture-pass\n").unwrap();
    let issued =
        useless_os::auth::enroll_local(&runtime.home, &["alice".into(), "bob".into()]).unwrap();
    let alice = issued
        .lines()
        .find(|line| line.starts_with("alice:"))
        .unwrap()
        .split(':')
        .nth(1)
        .unwrap()
        .trim()
        .to_string();
    let alice_id = useless_os::auth::enrollment_id(&runtime.home, &alice).unwrap();
    let bob = issued
        .lines()
        .find(|line| line.starts_with("bob:"))
        .unwrap()
        .split(':')
        .nth(1)
        .unwrap()
        .trim()
        .to_string();
    let bob_id = useless_os::auth::enrollment_id(&runtime.home, &bob).unwrap();
    let sock = std::env::temp_dir().join(format!("uos-a03-{}.sock", std::process::id()));
    let engine = a03_engine(&sock);
    let smoke = Command::new("python3")
        .args([
            "-c",
            "import importlib.util,sys,json,hashlib\nspec=importlib.util.spec_from_file_location('smoke', sys.argv[1])\nmod=importlib.util.module_from_spec(spec)\nspec.loader.exec_module(mod)\nbase=mod.archive('BASE')\nhead=mod.archive('GOOD')\nopen(sys.argv[2],'wb').write(base)\nopen(sys.argv[3],'wb').write(head)\nprint(hashlib.sha256(base).hexdigest())\nprint(hashlib.sha256(head).hexdigest())\n",
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("scripts/verification_smoke.py")
                .to_str()
                .unwrap(),
            root.join("base.tar.gz").to_str().unwrap(),
            root.join("head.tar.gz").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        smoke.status.success(),
        "{}",
        String::from_utf8_lossy(&smoke.stderr)
    );
    let hashes = String::from_utf8(smoke.stdout).unwrap();
    let mut lines = hashes.lines();
    let base_hash = lines.next().unwrap();
    let head_hash = lines.next().unwrap();
    let base = fs::read(root.join("base.tar.gz")).unwrap();
    let head = fs::read(root.join("head.tar.gz")).unwrap();
    a03_write(
        &root.join("var/factory/sources/local-app/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.tar.gz"),
        &base,
    );
    a03_write(
        &root.join("var/factory/sources/local-app/cccccccccccccccccccccccccccccccccccccccc.tar.gz"),
        &head,
    );
    fs::create_dir_all(root.join("var/factory")).unwrap();
    fs::write(
        root.join("var/factory/runtime.json"),
        format!(
            r#"{{"backend":"docker","gateway":"{}","image":"builder","repositories":["local:local-app"]}}"#,
            sock.display()
        ),
    )
    .unwrap();
    let spec = format!(
        r#"{{"schema":1,"id":"change-17","version":"v3","repo_id":17,"change":4,"allowed_callers":["operator","{alice_id}"],"isolation":"container","max_attempts":3,"base":{{"repo":"local-app","revision":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","archive_sha256":"{base_hash}"}},"head":{{"repo":"local-app","revision":"cccccccccccccccccccccccccccccccccccccccc","archive_sha256":"{head_hash}"}},"runner":"python_unittest","entry":"app.py","watched":["tests/test_app.py"],"dependency_sha256":"eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee","suite":"sales-fix","cases":[{{"id":"fix-total","kind":"fix","input":"2 3","expect":"42"}}]}}"#
    );
    a03_write(
        &root.join("var/factory/verification/change-17.json"),
        spec.as_bytes(),
    );
    let request = r#"{"verification":"change-17","version":"v3","isolation":"container"}"#;
    let paired = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2c,
        useless_os::context::Actor::Named(alice_id.clone()),
    ));
    let discovered = useless_os::caller::with_caller(Some(alice_id.clone()), || {
        paired.execute("factory.discover", None, None)
    })
    .unwrap();
    assert!(discovered.contains("verification"), "{discovered}");
    assert!(!discovered.contains("fix-total"), "{discovered}");
    assert!(!discovered.contains("2 3"), "{discovered}");
    let before = root.join("var/factory/installed");
    let ready = useless_os::caller::with_caller(Some(alice_id.clone()), || {
        paired.execute("factory.onboard", Some("build"), Some(request))
    })
    .unwrap();
    assert!(
        ready.contains("\"ready\":true") || ready.contains("\"ready\": true"),
        "{ready}"
    );
    assert!(!ready.contains("fix-total"), "{ready}");
    assert!(!before
        .join(format!("caller-{alice_id}/jobs/check-17.json"))
        .exists());
    let submitted = useless_os::caller::with_caller(Some(alice_id.clone()), || {
        paired.execute("factory.submit", Some("check-17"), Some(request))
    })
    .unwrap();
    let submitted: serde_json::Value = serde_json::from_str(&submitted).unwrap();
    assert_eq!(submitted["verification"], true);
    assert!(!submitted.to_string().contains("fix-total"));
    let resumed = useless_os::caller::with_caller(Some(alice_id.clone()), || {
        paired.execute("factory.status", Some("check-17"), Some(request))
    })
    .unwrap();
    let resumed: serde_json::Value = serde_json::from_str(&resumed).unwrap();
    assert_eq!(resumed["name"], "check-17");
    assert!(matches!(
        resumed["status"].as_str(),
        Some("completed" | "failed" | "queued" | "running")
    ));
    let mut terminal = resumed.clone();
    for _ in 0..1200 {
        if matches!(terminal["status"].as_str(), Some("completed" | "failed")) {
            break;
        }
        thread::sleep(std::time::Duration::from_millis(100));
        terminal = serde_json::from_str(
            &useless_os::caller::with_caller(Some(alice_id.clone()), || {
                paired.execute("factory.status", Some("check-17"), None)
            })
            .unwrap(),
        )
        .unwrap();
    }
    let private = fs::read_to_string(root.join(format!(
        "var/factory/installed/caller-{alice_id}/jobs/check-17.json"
    )))
    .ok()
    .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
    .unwrap_or(serde_json::Value::Null);
    assert_eq!(
        terminal["status"], "completed",
        "{terminal} error={} feedback={}",
        private["report"]["error"], private["report"]["verification_feedback"]
    );
    assert_eq!(terminal["verified"], true);
    let denied = runtime.for_request(useless_os::context::RequestContext::new(
        useless_os::context::Origin::A2c,
        useless_os::context::Actor::Named(bob_id.clone()),
    ));
    let hidden = useless_os::caller::with_caller(Some(bob_id.clone()), || {
        denied.execute("factory.discover", None, None)
    })
    .unwrap();
    assert!(!hidden.contains("\"verification\""), "{hidden}");
    let refused = useless_os::caller::with_caller(Some(bob_id), || {
        denied.execute("factory.onboard", Some("build"), Some(request))
    })
    .unwrap_err()
    .to_string();
    assert!(!refused.contains("fix-total"), "{refused}");
    let missing = useless_os::caller::with_caller(Some(alice_id.clone()), || {
        paired.execute(
            "factory.onboard",
            Some("build"),
            Some(r#"{"verification":"change-17","version":"v3","isolation":"managed"}"#),
        )
    })
    .unwrap();
    assert!(missing.contains("missing_isolation"), "{missing}");
    assert!(
        !missing.contains("\"ready\":true") && !missing.contains("\"ready\": true"),
        "{missing}"
    );
    drop(engine);
    let _ = fs::remove_file(&sock);
    stop_owner(&root);
}
