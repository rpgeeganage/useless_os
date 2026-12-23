# Policy

The policy is `policy.json` in the trusted directory. Boot copies the verified bytes to the vault.

## Schema

```json
{
  "version": 1,
  "filesystem": {
    "read": ["workspace", "prompt", "skills"],
    "write": ["workspace"]
  },
  "network": {
    "default": "deny",
    "allow": ["*"]
  },
  "guests": {
    "max": 3
  },
  "llm": {
    "drivers": ["stub", "llama.cpp", "openai"]
  },
  "actions": [
    "self.read",
    "prompt.read",
    "llm.read",
    "mind.ask",
    "mind.enhance",
    "file.read",
    "file.write",
    "file.append",
    "file.delete",
    "file.copy",
    "file.move",
    "file.find",
    "file.download",
    "file.stat",
    "file.pack",
    "file.unpack",
    "pkg.search",
    "pkg.install",
    "dir.pwd",
    "dir.list",
    "dir.chdir",
    "dir.make",
    "dir.delete",
    "dir.copy",
    "skill.list",
    "skill.read",
    "net.fetch",
    "browse.open",
    "cam.list",
    "cam.snap",
    "media.show",
    "screen.snap",
    "audio.list",
    "audio.play",
    "clip.read",
    "clip.write",
    "world.read",
    "world.write",
    "world.find",
    "world.forget",
    "world.backup",
    "gap.record",
    "remind.set",
    "remind.list",
    "remind.cancel",
    "patrol.read",
    "media.list",
    "media.copy_in",
    "media.copy_out",
    "watch.set",
    "watch.read",
    "net.status",
    "net.conn",
    "svc.list",
    "svc.status",
    "user.list",
    "sys.log",
    "time.read",
    "health.read",
    "disk.read",
    "proc.list",
    "log.read",
    "secret.ask",
    "secret.store",
    "secret.status",
    "guest.spawn",
    "guest.build",
    "guest.tell",
    "guest.list",
    "guest.kill",
    "flipper.list",
    "flipper.status",
    "flipper.storage",
    "flipper.gpio",
    "flipper.nfc.read",
    "flipper.nfc.write",
    "flipper.ir",
    "flipper.subghz",
    "flipper.hid",
    "flipper.console",
    "usb.list",
    "event.list",
    "capacity.read",
    "memory.read",
    "memory.write",
    "memory.find",
    "memory.forget",
    "script.run",
    "code.write",
    "code.run",
    "calendar.add",
    "calendar.list",
    "calendar.cancel",
    "mail.setup",
    "mail.status",
    "mail.send",
    "mail.list",
    "mail.read",
    "mail.delete",
    "wifi.list",
    "wifi.join",
    "wifi.status",
    "speech.speak",
    "speech.listen",
    "crypt.enable",
    "crypt.status",
    "crypt.unlock",
    "auth.enable",
    "auth.status",
    "caller.add",
    "caller.list",
    "caller.revoke",
    "peer.add",
    "peer.list",
    "peer.scan",
    "peer.ping",
    "peer.login",
    "peer.tell",
    "peer.status"
  ]
}
```

If `llm` is omitted, this cut defaults the driver allow list to `stub`, `llama.cpp`, and `openai`.

## Validation

The body rejects a policy when:

- JSON is invalid
- `version` is not `1`
- `network.default` is not `deny`
- `actions` is empty
- `llm.drivers` is empty

`network.allow` is the host allow list for `net.fetch`. `*` allows any host. An empty list denies every fetch.

## Allow list

An action runs only if its exact name is in `actions`. There is no prefix match and no wildcard.

Even if an action is listed, the handler still applies its own checks:

- `prompt.read` also requires `filesystem.read` to contain `prompt`
- `file.read` also requires `filesystem.read` to contain `workspace`
- `file.write` also requires `filesystem.write` to contain `workspace`
- `disk.read`, `file.stat`, `file.pack`, and `file.unpack` also require workspace read, and pack/unpack also require workspace write
- `log.read`, `sys.log`, `user.list`, `usb.list`, `event.list`, `cam.list`, `cam.snap`, `screen.snap`, `audio.list`, `audio.play`, `clip.read`, `clip.write`, `world.backup`, `gap.record`, `patrol.read`, `media.list`, `media.copy_in`, `media.copy_out`, `watch.set`, `watch.read`, and every `flipper.*` action are denied for guests
- `pkg.search` and `pkg.install` are denied for guests and accept only a plain package name
- `svc.status` accepts only a plain service name
- `pkg.install` runs only when the package comes from a configured Debian archive
- `skill.list` and `skill.read` also require `filesystem.read` to contain `skills`
- `guest.spawn` and `guest.build` also enforce `guests.max`
- `mind.ask` also requires the vault driver to be in `llm.drivers`
- After the allow list, boot capacity can still deny a good-to-have or nice-to-have action. Caller authentication stays available on every rank
- Wi-Fi, speech, vault encryption, caller authentication, and peer actions are denied for guests

The signed `llm.json` driver must also be in `llm.drivers` at `init`, `sign`, `boot`, and `llm-update`.

A guest does not keep the owner allow list. `guest.build` writes a reduced policy with `guests.max` `0` and these actions only: `self.read`, `prompt.read`, `skill.list`, `skill.read`, workspace file and directory actions, `file.stat`, `file.pack`, `file.unpack`, `file.download`, `dir.copy`, `net.fetch`, `browse.open`, `media.show`, `net.status`, `net.conn`, `time.read`, `health.read`, `disk.read`, `proc.list`, `svc.list`, `svc.status`, `world.read`, `world.write`, `world.find`, `world.forget`, `remind.set`, `remind.list`, `remind.cancel`, `capacity.read`, memory actions, `script.run`, `code.write`, `code.run`, calendar actions, and mail send, list, read, and delete. Guests cannot call `pkg.search`, `pkg.install`, `mail.setup`, `log.read`, `sys.log`, `user.list`, camera, screenshot, sound, clipboard, removable-disk copy, patrol, watch, backup, Flipper actions, secrets, frontier enhancement, Wi-Fi, speech, vault encryption, caller authentication, peer devices, or guest management.

A remote A2C caller uses that guest list with `script.run` removed, then adds `wifi.list`, `wifi.join`, `wifi.status`, `mail.setup`, `mail.status`, `secret.store`, and `secret.status` when owner policy allows them.

A remote A2A or ACP caller asks the owning mind. That mind may request only the guest subset, minus `script.run`, and only if owner policy also allows the action. Wi-Fi join, SMTP setup, package install, secrets, and `script.run` stay off that mind path.

## Filesystem roots

Root names are labels, not host paths.

| Label | Actual directory or file |
|---|---|
| `workspace` | `<home>/workspace/` |
| `prompt` | `<home>/vault/prompt.md` |
| `skills` | `<home>/vault/skills/<name>/SKILL.md` |

The mind never receives a host path for the vault, owner key, or model through a successful `file.read`. Workspace paths that are symlinks or extra hard links are rejected.

## Changing policy

1. Edit the trusted `policy.json`.
2. Run `useless sign`.
3. Run `useless boot`.

`llm-update` refuses a policy change and requires `boot`. Until `boot` succeeds, actions keep using the previous vault policy.
