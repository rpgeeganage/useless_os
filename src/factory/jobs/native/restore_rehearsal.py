"""Rehearse backup and restore on a disposable synthetic home."""
import json
import os
from pathlib import Path
import tempfile

from driver import Refuse, fields, role
from scripts import verification_smoke as smoke

SCENARIOS = ("restore", "partial-backup", "wrong-signer", "missing-approval", "occupied-home")
CALLERS = "secrets/callers.json"
POLICY = "policy.json"
SPEC = smoke.STATE + "/rehearsal.json"
RECEIPT = smoke.STATE + "/receipts/rehearsal.json"


def encode(value):
    return json.dumps(value, sort_keys=True).encode()


def rehearse(root, scenario, signer):
    home, fresh, custodian = root / "device", root / "restored", root / "custodian"
    seed = bytes.fromhex(signer["seed"])
    spec = encode({"id": "rehearsal", "version": "v1", "allowed_callers": ["keeper"]})
    callers = encode({"accounts": {"keeper": {"id": "keeper", "active": True},
                                   "retired": {"id": "retired", "active": False}}})
    policy = encode({"allow": ["factory.status"]})
    ledger = encode({"attempts": 1})
    for name, body in ((smoke.SIGNER, seed), (SPEC, spec), (CALLERS, callers), (POLICY, policy),
                       (smoke.LEDGER, ledger), (RECEIPT, encode(signer["receipt"])),
                       (smoke.STATE + "/journal/pending.json", encode({"name": "pending"})),
                       ("workspace/scratch", b"worker")):
        smoke.private_write(home / name, body)
    # Independent pins are taken from the source before any backup exists.
    trust = {"signer": signer["pin"], "approvals": {SPEC: smoke.digest(spec)}}
    dest = root / "backup"
    interrupted = smoke.refusal(lambda: trust.update(
        manifest=smoke.backup(home, dest, custodian, interrupt=2 if scenario == "partial-backup" else None)["manifest"]))
    separate = not (dest / "files" / smoke.SIGNER).exists()
    if scenario == "wrong-signer":
        custodian = root / "stranger"
        smoke.private_write(custodian, os.urandom(32))
    if scenario == "missing-approval":
        trust["approvals"] = {}
    target = home if scenario == "occupied-home" else fresh
    outcome = {}
    refused = smoke.refusal(lambda: outcome.update(smoke.restore(dest, target, custodian, trust)))
    report = {"state": "refused" if refused else "restored", "simulated": True, "scenario": scenario,
              "refusal": refused.replace(" ", "_") if refused else None,
              "backup": "interrupted" if interrupted else "complete",
              "signer_with_custodian": separate, "destination_untouched": not fresh.exists(),
              "reissued": 0, "worker_starts": 0, "real_home_writes": 0,
              "owner_action": "physical restore drill", "next": "none"}
    if refused:
        return report
    restored = json.loads((fresh / CALLERS).read_text())["accounts"]
    receipt = json.loads((fresh / RECEIPT).read_text())
    same_signer = smoke.ed25519_public((fresh / smoke.SIGNER).read_bytes()) == signer["pin"]
    report.update({
        "destination_untouched": False,
        "signer_preserved": same_signer,
        "signature_readback": bool(same_signer and signer["verified"] and receipt == signer["receipt"]
                                   and receipt["public_key"] == signer["pin"]),
        "ledger_preserved": (fresh / smoke.LEDGER).read_bytes() == ledger,
        "permissions_preserved": (fresh / POLICY).read_bytes() == policy and (fresh / SPEC).read_bytes() == spec,
        "revoked_access_preserved": restored["retired"]["active"] is False and restored["keeper"]["active"] is True,
        "pending": outcome["pending"], "reissued": outcome["reissued"],
        "worker_storage_empty": not any((fresh / "workspace").iterdir()),
    })
    return report


def handle(ctx):
    data = fields(ctx["data"], ("scenario",))
    if data["scenario"] not in SCENARIOS:
        raise Refuse("invalid_scenario")
    op = ctx["op"]
    if op == "ready":
        return {"blocked": [] if "rehearser" in ctx["roles"] else ["role_required"]}
    role(ctx, "rehearser")
    fields(ctx["input"])
    if op == "run" and ctx["caller"] not in ctx["state"]:
        with tempfile.TemporaryDirectory() as folder:
            ctx["state"][ctx["caller"]] = rehearse(Path(folder), data["scenario"], ctx["extra"])
    return ctx["state"].get(ctx["caller"]) or {"state": "unrun", "simulated": True, "next": "run"}
