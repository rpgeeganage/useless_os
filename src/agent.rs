use crate::bundle::Bundle;
use crate::gate;
use crate::runtime::{Runtime, RuntimeError};
use serde::Deserialize;

const MAX_STEPS: usize = 10;

#[derive(Debug, Deserialize)]
struct Intent {
    action: String,
    target: Option<String>,
    text: Option<String>,
}

pub fn intend(runtime: &Runtime, utterance: &str) -> Result<String, RuntimeError> {
    turn(runtime, utterance, &[])
}

pub fn turn(
    runtime: &Runtime,
    utterance: &str,
    history: &[String],
) -> Result<String, RuntimeError> {
    let utterance = utterance.trim();
    if utterance.is_empty() {
        return Err(RuntimeError::Message("user prompt is required".into()));
    }
    let bundle = runtime.current_bundle()?;
    let system = agent_system(runtime, &bundle)?;
    let history = crate::mind::working_set(history);
    let prompt = render_prompt(&history, utterance);
    if bundle.llm.driver != "stub" {
        return crate::harness::turn(runtime, &system, &prompt);
    }
    let mut prompt = prompt;
    let started = std::time::Instant::now();

    for _ in 0..MAX_STEPS {
        if started.elapsed() > std::time::Duration::from_secs(300) {
            return Err(RuntimeError::Message("agent turn timed out".into()));
        }
        let reply = complete(runtime, &bundle, &system, &prompt)?;
        let Some(intent) = parse_model_action(&reply) else {
            return Ok(reply);
        };
        if intent.action == "reply" {
            return Ok(intent.text.unwrap_or(reply));
        }
        let observation = crate::mind::cap_observation(&match runtime.execute(
            &intent.action,
            intent.target.as_deref(),
            intent.text.as_deref(),
        ) {
            Ok(output) => output,
            Err(err) => format!("error: {err}"),
        });
        let follow = if intent.action == "skill.read" && !observation.starts_with("error:") {
            "\n\nYou now have the skill text. Request the body action named in that skill. Put any needed name in target. Do not read the same skill again."
        } else if (intent.action == "pkg.search" || intent.action == "pkg.install")
            && observation.contains("package name is required")
        {
            "\n\nRequest the same package action again. Put the package name in target."
        } else if intent.action == "pkg.search" && !observation.starts_with("error:") {
            "\n\nShow the package name, version, and Debian download source. Ask whether to install. If the user already agreed, request pkg.install with that package name in target."
        } else {
            ""
        };
        prompt = format!(
            "{prompt}\n\nBODY_RESULT\n{observation}{follow}\n\nContinue. If the request is done, reply to the user."
        );
    }
    Err(RuntimeError::Message(
        "agent stopped after too many body actions".into(),
    ))
}

fn complete(
    runtime: &Runtime,
    bundle: &Bundle,
    system: &str,
    prompt: &str,
) -> Result<String, RuntimeError> {
    Ok(gate::complete_with_driver(
        &runtime.home,
        bundle,
        system,
        prompt,
    )?)
}

fn agent_system(runtime: &Runtime, bundle: &Bundle) -> Result<String, RuntimeError> {
    let home = &runtime.home;
    let cwd = home.load_cwd()?;
    let cwd = if cwd.is_empty() { "/" } else { cwd.as_str() };
    let role = if home.guest.is_some() {
        "You are a guest agent of this device."
    } else if runtime.remote_mind() {
        "You are answering a remote caller of this device."
    } else {
        "You are the owning agent of this device."
    };
    let catalog = crate::skills::catalog(&bundle.skills);
    let remote_allowed;
    let allowed = if home.guest.is_some() {
        "skill.list, skill.read, dir.pwd, dir.list, dir.chdir, dir.make, dir.delete, dir.copy, file.read, file.write, file.append, file.delete, file.copy, file.move, file.find, file.stat, file.pack, file.unpack, file.download, net.fetch, browse.open, media.show, net.status, net.conn, time.read, health.read, disk.read, proc.list, svc.list, svc.status, world.read, world.write, world.find, world.forget, remind.set, remind.list, remind.cancel, capacity.read, memory.read, memory.write, memory.find, memory.forget, script.run, code.write, code.run, calendar.add, calendar.list, calendar.cancel, mail.send, mail.list, mail.read, mail.delete, self.read, prompt.read, llm.read, reply"
    } else if runtime.remote_mind() {
        let mut actions = crate::caller::mind_actions(&bundle.policy);
        actions.push("reply".into());
        remote_allowed = actions.join(", ");
        remote_allowed.as_str()
    } else {
        "skill.list, skill.read, dir.pwd, dir.list, dir.chdir, dir.make, dir.delete, dir.copy, file.read, file.write, file.append, file.delete, file.copy, file.move, file.find, file.stat, file.pack, file.unpack, file.download, net.fetch, browse.open, media.show, cam.list, cam.snap, screen.snap, audio.list, audio.play, clip.read, clip.write, net.status, net.conn, time.read, health.read, disk.read, proc.list, svc.list, svc.status, user.list, sys.log, log.read, pkg.search, pkg.install, world.read, world.write, world.find, world.forget, world.backup, gap.record, remind.set, remind.list, remind.cancel, patrol.read, media.list, media.copy_in, media.copy_out, watch.set, watch.read, capacity.read, memory.read, memory.write, memory.find, memory.forget, script.run, code.write, code.run, calendar.add, calendar.list, calendar.cancel, mail.setup, mail.status, mail.send, mail.list, mail.read, mail.delete, wifi.list, wifi.join, wifi.status, speech.speak, speech.listen, crypt.enable, crypt.status, crypt.unlock, auth.enable, auth.status, caller.add, caller.list, caller.revoke, peer.add, peer.list, peer.scan, peer.ping, peer.login, peer.tell, peer.status, self.read, prompt.read, llm.read, mind.enhance, secret.ask, secret.status, guest.build, guest.tell, guest.list, guest.kill, flipper.list, flipper.status, flipper.storage, flipper.gpio, flipper.nfc.read, flipper.nfc.write, flipper.ir, flipper.subghz, flipper.hid, flipper.console, usb.list, event.list, reply"
    };
    Ok(format!(
        "USELESS_AGENT\n{}\n\n{role}\n\
The user line is the prompt. Do not ask the user for shell commands.\n\
You may answer in plain language, or call a body tool.\n\
These are Agent Skills. Use a skill when its description matches the task.\n\
A skill name is not a body action. Load only name and description from the catalog first. Then read the full SKILL.md with skill.read.\n\
Allowed actions: {allowed}.\n\
You are the local mind. Do trivial work yourself. Ask mind.enhance only when the local mind cannot finish the job and a frontier key is stored.\n\
Home is your workspace root. Current directory is {cwd}.\n\
Call a tool such as skill_read with target help. Then answer the user in ordinary language.\n\
Never ask the user to paste an API key, Wi-Fi passphrase, or mail password into the chat. Request secret.ask instead. Do not call secret.store.\n\
The body enforces policy. If an action is denied, explain that to the user.\n\
Skill catalog:\n{catalog}",
        bundle.prompt
    ))
}

fn render_prompt(history: &[String], utterance: &str) -> String {
    if history.is_empty() {
        return utterance.to_string();
    }
    format!(
        "Previous turns:\n{}\n\nCurrent user prompt:\n{utterance}",
        history.join("\n")
    )
}

fn parse_model_action(raw: &str) -> Option<Intent> {
    let trimmed = raw.trim();
    if !(trimmed.starts_with('{') && trimmed.ends_with('}')) {
        let start = trimmed.find('{')?;
        let end = trimmed.rfind('}')?;
        if end <= start {
            return None;
        }
        return serde_json::from_str(&trimmed[start..=end]).ok();
    }
    serde_json::from_str(trimmed).ok()
}
