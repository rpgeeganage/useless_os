"""Schedule agent requests across enrolled devices from one private controller."""
import argparse
import contextlib
import fcntl
import hashlib
import http.client
import json
from pathlib import Path
import re
import shutil
import sqlite3
import sys
import time

from scripts import agent_setup
from . import submit

ERRORS = (OSError, http.client.HTTPException, agent_setup.SetupError, ValueError, RuntimeError, KeyError, TypeError)
TIERS = ("survival", "compact", "full", "large")
ACTIVE = ("sending", "queued", "running", "unknown")
NAME = r"[a-z0-9]+(?:-[a-z0-9]+)*"


def valid(value):
    return isinstance(value, str) and len(value) <= 64 and re.fullmatch(NAME, value)


def private_root():
    base = Path.home() / ".config" / "useless-os"
    base.mkdir(mode=0o700, parents=True, exist_ok=True)
    agent_setup.private(base, is_dir=True)
    root = base / "controller"
    root.mkdir(mode=0o700, exist_ok=True)
    agent_setup.private(root, is_dir=True)
    return root


@contextlib.contextmanager
def locked(root, name):
    with (root / name).open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        yield


def pairing(profile):
    if not isinstance(profile, str) or not re.fullmatch(agent_setup.NAME, profile):
        raise ValueError("invalid profile name")
    folder = Path.home() / ".config" / "useless-os"
    agent_setup.private(folder, is_dir=True)
    data = agent_setup.read_profile(folder / (profile + ".json"))
    if data.get("profile") != profile or data.get("caller_verified") is not True:
        raise ValueError("verified enrollment required")
    # Bind to device, origin AND enrollment. Never persist the credential here.
    return data["device"], agent_setup.fingerprint(data["url"] + "\0" + data["caller"])


def connect(profile, pin):
    url, token = agent_setup.factory_caller(profile)
    if tuple(pin) != pairing(profile) or pin[1] != agent_setup.fingerprint(url + "\0" + token):
        raise ValueError("enrollment changed")
    return submit.Device(url, token)


def database(root):
    db = sqlite3.connect(root / "pool.sqlite3", isolation_level=None)
    db.row_factory = sqlite3.Row
    db.executescript("""
        PRAGMA secure_delete=ON;
        CREATE TABLE IF NOT EXISTS jobs(
          name TEXT PRIMARY KEY, project TEXT NOT NULL, created INTEGER, updated INTEGER,
          priority INTEGER, tier TEXT, pins TEXT, request TEXT, digest TEXT, recovery INTEGER,
          state TEXT DEFAULT 'waiting', owner TEXT, backend TEXT, result TEXT,
          retries INTEGER DEFAULT 0, cleaned INTEGER DEFAULT 0, decision TEXT);
        CREATE TABLE IF NOT EXISTS notes(project TEXT, created INTEGER, note TEXT);
    """)
    return db


def enqueue(db, name, project, profiles, request, priority=1, tier="survival", recover=False):
    if (not valid(name) or not valid(project) or tier not in TIERS or priority not in range(4)
            or not 1 <= len(profiles) <= 8 or not isinstance(request, dict)
            or request.get("isolation") not in submit.ISOLATION):
        raise ValueError("supply job and project names, profiles, priority, tier and explicit isolation")
    if (not any(k in request for k in ("python", "pipeline", "source", "repo", "goal"))
            or not isinstance(request.get("source", {}), dict)
            or ("pipeline" in request and not valid(request["pipeline"]))):
        raise ValueError("unknown job")
    payload = json.dumps(request, sort_keys=True, ensure_ascii=False, allow_nan=False, separators=(",", ":"))
    if len(payload.encode()) > 16000:
        raise ValueError("request too large")
    pins = {p: pairing(p) for p in profiles}
    digest = hashlib.sha256(json.dumps([project, pins, payload, priority, tier, recover],
                                       sort_keys=True).encode()).hexdigest()
    existing = db.execute("SELECT digest,state FROM jobs WHERE name=?", (name,)).fetchone()
    if existing:
        if existing["digest"] != digest:
            raise ValueError("job name conflict")
        return {"name": name, "state": existing["state"]}
    if db.execute("SELECT count(*) FROM jobs WHERE request IS NOT NULL").fetchone()[0] >= 256:
        raise ValueError("queue full")
    now = int(time.time())
    db.execute("""INSERT INTO jobs(name,project,created,updated,priority,tier,pins,request,digest,recovery)
                VALUES (?,?,?,?,?,?,?,?,?,?)""",
               (name, project, now, now, priority, tier, json.dumps(pins), payload, digest, recover))
    return {"name": name, "state": "waiting"}


def withdraw(db, name):
    result = db.execute("""UPDATE jobs SET state='withdrawn',request=NULL,pins=NULL,decision=NULL,updated=?
                           WHERE name=? AND state='waiting' AND owner IS NULL""", (int(time.time()), name))
    if not result.rowcount:
        raise ValueError("only undispatched waiting jobs can be withdrawn")
    return {"name": name, "state": "withdrawn"}


def ranked(rows, active, now):
    """Age every five minutes. Prefer the least served project at equal priority."""
    counts = dict(active)
    rows = list(rows)
    while rows:
        def order(r):
            weight = r["priority"] + max(0, now - r["created"]) // 300
            return -weight, counts.get(r["project"], 0), r["created"], r["name"]
        first = min(rows, key=order)
        rows.remove(first)
        yield first
        project = first["project"]
        counts[project] = counts.get(project, 0) + 1


def placement(candidates, request, tier, priority, reserve):
    choices = []
    for profile, info in candidates.items():
        if (not info.get("ready") or info["tier"] not in TIERS
                or TIERS.index(info["tier"]) < TIERS.index(tier)):
            continue
        backend = submit.ISOLATION[request["isolation"]] or info["backend"]
        if info["backend"] != backend or request.get("source", {}).get("backend", backend) != backend:
            continue
        slots = info["parallel_jobs"]
        held = min(reserve, max(slots - 1, 0)) if priority < 3 else 0
        if slots <= info["busy"] + held:
            continue
        # Prefer a small capable device, then the least occupied one.
        choices.append((TIERS.index(info["tier"]), info["busy"] / slots, profile))
    return min(choices)[2] if choices else None


def reconcile(db, row, device, report=None):
    name = row["name"]
    job = json.loads(row["request"])
    if report is None:
        if row["state"] in ("unknown", "sending"):
            original = dict(job)
            if submit.route(job)[0] == "factory.submit":
                original["source"] = {**job["source"], "backend": row["backend"]}
            report = device.call("factory.status", target=name, text=json.dumps(
                original, ensure_ascii=False, separators=(",", ":")))
            if report.get("request_matches") is not True:
                raise RuntimeError("unconfirmed original request")
        else:
            report = device.call("factory.status", target=name)
    if (report.get("name") != name or report.get("isolation") != job["isolation"]
            or report.get("backend") != row["backend"] or report.get("tool") != submit.route(job)[0]):
        raise RuntimeError("job identity mismatch")
    state = report["status"]
    if state not in ("queued", "running", "completed", "failed", "cancelled", "interrupted"):
        raise RuntimeError("unexpected job status")
    if row["recovery"] and state not in ("queued", "running"):
        operation = None
        if state == "interrupted" and report.get("resumable") is True and row["retries"] < 1:
            operation = "factory.resume"
            db.execute("UPDATE jobs SET retries=1 WHERE name=?", (name,))
        elif (report.get("cleanup") in ("pending", "unknown") and not row["cleaned"]
              and not report.get("resumable")):
            operation = "factory.cancel"
            db.execute("UPDATE jobs SET cleaned=1 WHERE name=?", (name,))
        if operation:
            # Commit the attempt before I/O. A lost acknowledgement only triggers polling.
            db.execute("UPDATE jobs SET state='unknown',decision=? WHERE name=?", (operation, name))
            device.call(operation, target=name)
            return
    done = state not in ("queued", "running")
    result = submit.summary(report)
    result.pop("steps", None)
    db.execute("""UPDATE jobs SET state=?,updated=?,result=?,decision=NULL,
        request=CASE WHEN ? THEN NULL ELSE request END WHERE name=?""",
        (state, int(time.time()), json.dumps(result), done, name))


def tick(db, reserve=0):
    clients, loads, checks, running, held = {}, {}, {}, {}, {}
    health = {}

    def client(profile, pin):
        key = (profile, *pin)
        if key not in clients:
            clients[key] = None
            clients[key] = connect(profile, pin)
        if clients[key] is None:
            raise RuntimeError("profile unavailable")
        return clients[key]

    for row in db.execute("SELECT * FROM jobs WHERE owner IS NOT NULL AND request IS NOT NULL").fetchall():
        profile = row["owner"]
        pin = json.loads(row["pins"])[profile]
        try:
            reconcile(db, row, client(profile, pin))
        except ERRORS:
            db.execute("UPDATE jobs SET state='unknown',decision='poll_original' WHERE name=?", (row["name"],))
        if db.execute("SELECT request FROM jobs WHERE name=?", (row["name"],)).fetchone()[0]:
            running[row["project"]] = running.get(row["project"], 0) + 1
            held[pin[0]] = held.get(pin[0], 0) + 1

    rows = db.execute("SELECT * FROM jobs WHERE state='waiting'").fetchall()
    for row in ranked(rows, running, int(time.time())):
        job = json.loads(row["request"])
        pins, choices = json.loads(row["pins"]), {}
        _, task = submit.route(job)
        for profile, pin in pins.items():
            try:
                device = client(profile, pin)
                key = (profile, *pin, task, job["isolation"], job.get("pipeline"), job.get("event"))
                if key not in checks:
                    checks[key] = submit.onboard(device, *key[3:])
                check = checks[key]
                health[profile] = {"ready": check["ready"], "blocked": check["blocked"]}
                if not check["ready"]:
                    continue
                if profile not in loads:
                    loads[profile] = sum(j["status"] in ("running", "queued")
                                         for j in device.call("factory.jobs")["jobs"])
                choices[profile] = {**check, "busy": max(held.get(pin[0], 0), loads[profile])}
            except ERRORS:
                health[profile] = {"ready": False, "blocked": ["profile_or_device_unavailable"]}
        owner = placement(choices, job, row["tier"], row["priority"], reserve)
        if owner is None:
            db.execute("UPDATE jobs SET decision=? WHERE name=?",
                       ("capacity_or_route" if choices else "prerequisites", row["name"]))
            continue
        pin = pins[owner]
        # Persist the sticky assignment before the first potentially mutating call.
        db.execute("UPDATE jobs SET state='sending',owner=?,backend=?,decision=NULL WHERE name=?",
                   (owner, choices[owner]["backend"], row["name"]))
        held[pin[0]] = max(held.get(pin[0], 0), loads[owner]) + 1
        try:
            device = client(owner, pin)
            report = submit.run(device, row["name"], job, 0)
            saved = db.execute("SELECT * FROM jobs WHERE name=?", (row["name"],)).fetchone()
            reconcile(db, saved, device, report)
        except ERRORS:
            db.execute("UPDATE jobs SET state='unknown',decision='poll_original' WHERE name=?", (row["name"],))
    return health


def snapshot(db, project=None):
    rows = [dict(r) for r in db.execute("""SELECT name,project,state,owner,backend,decision,
        created,updated,priority,result FROM jobs WHERE ? IS NULL OR project=? ORDER BY updated DESC,rowid DESC""",
                                         (project, project))]
    durations, active = [], {}
    for row in rows:
        row["result"] = json.loads(row["result"] or "null")
        report = row["result"] or {}
        if report.get("finished_ms") and report.get("started_ms"):
            durations.append(max(0, report["finished_ms"] - report["started_ms"]))
        if row["state"] in ACTIVE:
            active[row["project"]] = active.get(row["project"], 0) + 1
    mean = sum(durations) // len(durations) if durations else None
    waiting = ranked((r for r in rows if r["state"] == "waiting"), active, int(time.time()))
    for position, row in enumerate(waiting):
        row["serial_wait_ms"] = None if mean is None else mean * (position + sum(active.values()))
    return {"jobs": rows, "pending": sum(r["state"] in (*ACTIVE, "waiting") for r in rows),
            "mean_execution_ms": mean}


def maintenance(db, root, apply=False):
    cutoff = int(time.time()) - 30 * 86400
    eligible = """request IS NULL AND updated<? AND result IS NOT NULL
        AND json_extract(result,'$.cleanup')='clear' AND coalesce(json_extract(result,'$.resumable'),0)=0"""
    count = db.execute("SELECT count(*) FROM jobs WHERE " + eligible, (cutoff,)).fetchone()[0]
    if apply and count:
        # Keep names and digests as tombstones so a repeated enqueue cannot replay work.
        db.execute("UPDATE jobs SET result=NULL,pins=NULL WHERE " + eligible, (cutoff,))
        db.execute("VACUUM")
    free = shutil.disk_usage(root).free
    return {"stale_results": count, "pruned": count if apply else 0, "free_bytes": free,
            "low_storage": free < 256 * 1024 ** 2, "database": db.execute("PRAGMA quick_check").fetchone()[0]}


def compose(device, names, isolation, pipeline):
    graph = {"build": ["prepare"], "model": ["prepare"], "repair": ["prepare"],
             "delivery": ["evidence"], "evidence": [], "quality": ["prepare"]}
    index, ordered = submit.tasks(), []

    def visit(name):
        if name not in index:
            raise ValueError("unknown task")
        if name not in ordered:
            for dep in graph.get(name, []):
                visit(dep)
            ordered.append(name)

    for name in names:
        visit(name)
    result = []
    for name in ordered:
        scoped = name not in {"observability", "recovery", "roles", "evidence", "pool"}
        pipe = pipeline if name in {"model", "repair", "github", "quality"} else None
        check = submit.onboard(device, name, isolation if scoped else "managed", pipe)
        result.append({"task": name, **index[name], "ready": check["ready"], "blocked": check["blocked"]})
    return {"steps": result, "ready": all(row["ready"] for row in result), "submitted": False}


def simulate():
    small = {"tier": "compact", "parallel_jobs": 1, "backend": "docker", "ready": True, "busy": 0}
    large = {**small, "tier": "large", "parallel_jobs": 3, "busy": 2}
    nodes = {"edge": small, "server": large}
    def assign(tier="compact", priority=1, route="container"):
        return placement(nodes, {"isolation": route}, tier, priority, 1)
    result = {"small": assign(), "reserved": assign("large"), "urgent": assign("large", 3),
              "missing_microvm": assign(route="microvm")}
    large["ready"] = False
    result["outage"] = assign("large", 3)
    large.update(ready=True, busy=0)
    result["reconnected"] = assign("large")
    return {"simulated": True, "placements": result}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    add = commands.add_parser("enqueue")
    add.add_argument("name")
    add.add_argument("--project", required=True)
    add.add_argument("--profiles", nargs="+", required=True)
    add.add_argument("--priority", type=int, default=1, choices=range(4))
    add.add_argument("--tier", choices=TIERS, default="survival")
    add.add_argument("--recover", action="store_true")
    for action in ("tick", "drain"):
        cmd = commands.add_parser(action)
        cmd.add_argument("--reserve", type=int, default=0, choices=range(9))
        cmd.add_argument("--wait", type=int, default=600)
    commands.add_parser("withdraw").add_argument("name")
    commands.add_parser("show")
    commands.add_parser("simulate")
    commands.add_parser("maintain").add_argument("--apply", action="store_true")
    for name in ("remember", "history"):
        commands.add_parser(name).add_argument("project")
    plan = commands.add_parser("compose")
    plan.add_argument("tasks", nargs="+")
    plan.add_argument("--pipeline")
    plan.add_argument("--isolation", choices=submit.ISOLATION, required=True)
    args = parser.parse_args()
    try:
        if args.action == "simulate":
            result = simulate()
        elif args.action == "compose":
            result = compose(submit.Device.from_env(), args.tasks, args.isolation, args.pipeline)
        else:
            root = private_root()
            with contextlib.closing(database(root)) as db:
                if args.action == "enqueue":
                    result = enqueue(db, args.name, args.project, args.profiles, json.load(sys.stdin),
                                     args.priority, args.tier, args.recover)
                elif args.action == "withdraw":
                    with locked(root, "dispatch.lock"):
                        result = withdraw(db, args.name)
                elif args.action == "maintain":
                    result = maintenance(db, root, args.apply)
                elif args.action in ("remember", "history"):
                    if not valid(args.project):
                        raise ValueError("invalid project")
                    if args.action == "remember":
                        note = sys.stdin.read(2049).strip()
                        if not note or len(note) > 2048:
                            raise ValueError("expected a short decision on stdin")
                        db.execute("INSERT INTO notes VALUES (?,?,?)", (args.project, int(time.time()), note))
                    result = snapshot(db, args.project)
                    result["notes"] = [dict(row) for row in db.execute(
                        "SELECT created,note FROM notes WHERE project=? ORDER BY rowid DESC LIMIT 32", (args.project,))]
                elif args.action == "show":
                    result = snapshot(db)
                else:
                    batch = {r[0] for r in db.execute("SELECT name FROM jobs WHERE request IS NOT NULL")}
                    deadline = time.monotonic() + args.wait
                    while True:
                        with locked(root, "dispatch.lock"):
                            health = tick(db, args.reserve)
                            result = {**snapshot(db), "devices": health}
                        if args.action == "tick" or not result["pending"] or time.monotonic() >= deadline:
                            break
                        time.sleep(2)
        print(json.dumps(result))
        if (args.action == "drain" and result["pending"]) or result.get("ready") is False:
            return 2
        if args.action == "drain" and any(row["result"] and (row["state"] != "completed"
                or row["result"].get("cleanup") != "clear" or row["result"].get("verified") is False)
                for row in result["jobs"] if row["name"] in batch):
            return 1
        return 0
    except (*ERRORS, sqlite3.Error) as exc:
        print(json.dumps({"error": str(exc) if isinstance(exc, ValueError) else type(exc).__name__}))
        return 2


if __name__ == "__main__":
    sys.exit(main())
