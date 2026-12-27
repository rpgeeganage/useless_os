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
import ssl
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
    db = sqlite3.connect(root / "pool.sqlite3" if root is not None else ":memory:", isolation_level=None)
    db.row_factory = sqlite3.Row
    db.executescript("""
        PRAGMA secure_delete=ON;
        CREATE TABLE IF NOT EXISTS jobs(
          name TEXT PRIMARY KEY, project TEXT NOT NULL, created INTEGER, updated INTEGER,
          priority INTEGER, tier TEXT, pins TEXT, request TEXT, digest TEXT, recovery INTEGER,
          state TEXT DEFAULT 'waiting', owner TEXT, backend TEXT, result TEXT,
          retries INTEGER DEFAULT 0, cleaned INTEGER DEFAULT 0, decision TEXT);
        CREATE TABLE IF NOT EXISTS samples(device TEXT, at INTEGER, free INTEGER,
                                          PRIMARY KEY(device, at));
        CREATE TABLE IF NOT EXISTS requirements(name TEXT PRIMARY KEY, resources TEXT);
        CREATE TABLE IF NOT EXISTS failover(name TEXT PRIMARY KEY, delay INTEGER NOT NULL,
          since INTEGER, prior TEXT NOT NULL DEFAULT '[]');
        CREATE TABLE IF NOT EXISTS notes(project TEXT, created INTEGER, note TEXT);
    """)
    return db


def repeatable(job):
    # A disconnected sender may still finish. Only reassign a bounded offline
    # computation with an expected answer, or read-only source inspection.
    if job["isolation"] not in ("container", "microvm", "gvisor"):
        return False
    tool, _ = submit.route(job)
    if tool == "factory.prepare":
        return (not set(job) - {"repo", "revision", "build", "subdir", "isolation"}
                and bool(re.fullmatch("[a-f0-9]{40}", str(job.get("revision", "")))))
    if not isinstance(job.get("expect"), str) or not job["expect"].strip():
        return False
    if tool == "sandbox.run":
        return (not set(job) - {"python", "input", "tests", "expect", "isolation"}
                and isinstance(job["python"], str) and bool(job["python"].strip()))
    return (tool == "factory.submit" and "source" in job and isinstance(job.get("task"), str)
            and bool(job["task"].strip()) and not set(job) - {"source", "task", "expect", "isolation"}
            and bool(re.fullmatch("[a-f0-9]{64}", str(job["source"].get("archive_sha256", "")))))


def enqueue(db, name, project, profiles, request, priority=1, tier="survival", recover=False, resources=None,
            failover_after=0):
    if (not valid(name) or not valid(project) or tier not in TIERS or priority not in range(4)
            or not 1 <= len(profiles) <= 8 or not isinstance(request, dict)
            or request.get("isolation") not in submit.ISOLATION):
        raise ValueError("supply job and project names, profiles, priority, tier and explicit isolation")
    if (not any(k in request for k in ("python", "pipeline", "source", "repo", "goal"))
            or not isinstance(request.get("source", {}), dict)
            or ("pipeline" in request and not valid(request["pipeline"]))):
        raise ValueError("unknown job")
    resources = resources or {}
    if set(resources) - {"cpu","ram_mib","disk_mib","seconds"} or any(
            type(v) is not int or v < 0 or v > 2**31 for v in resources.values()):
        raise ValueError("invalid resource request")
    resources = {k:v for k,v in resources.items() if v}
    if "pipeline" in request and not re.fullmatch("[a-f0-9]{64}", str(request.get("workflow_sha256", ""))):
        raise ValueError("queue requires workflow_sha256 from an approved factory.onboard result")
    payload = json.dumps(request, sort_keys=True, ensure_ascii=False, allow_nan=False, separators=(",", ":"))
    if len(payload.encode()) > 16000:
        raise ValueError("request too large")
    pins = {p: pairing(p) for p in profiles}
    intent = [project, pins, payload, priority, tier, recover]
    if resources:
        intent.append(resources)
    if failover_after:
        if (type(failover_after) is not int or not 30 <= failover_after <= 86400 or recover
                or len({p[0] for p in pins.values()}) < 2 or not repeatable(request)):
            raise ValueError("failover requires repeatable offline work, distinct devices and 30..86400 seconds without recovery")
        intent.append(["failover", failover_after])
    digest = hashlib.sha256(json.dumps(intent,
                                       sort_keys=True).encode()).hexdigest()
    existing = db.execute("SELECT digest,state FROM jobs WHERE name=?", (name,)).fetchone()
    if existing:
        if existing["digest"] != digest:
            raise ValueError("job name conflict")
        return {"name": name, "state": existing["state"]}
    if db.execute("SELECT count(*) FROM jobs WHERE request IS NOT NULL").fetchone()[0] >= 256:
        raise ValueError("queue full")
    now = int(time.time())
    db.execute("BEGIN IMMEDIATE")
    try:
        if failover_after:
            db.execute("INSERT INTO failover(name,delay) VALUES(?,?)", (name, failover_after))
        db.execute("INSERT INTO requirements VALUES(?,?)", (name,json.dumps(resources)))
        db.execute("""INSERT INTO jobs(name,project,created,updated,priority,tier,pins,request,digest,recovery)
                VALUES (?,?,?,?,?,?,?,?,?,?)""",
               (name, project, now, now, priority, tier, json.dumps(pins), payload, digest, recover))
        db.execute("COMMIT")
    except sqlite3.Error:
        db.execute("ROLLBACK")
        raise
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


def forecast(db, device, free, now, horizon):
    """Use distinct observations over at least a minute. A rising trend needs no reserve."""
    db.execute("INSERT OR REPLACE INTO samples VALUES(?,?,?)", (device,now,free))
    db.execute("DELETE FROM samples WHERE at<?", (now - 86400,))
    history = db.execute("SELECT at,free FROM samples WHERE device=? ORDER BY at DESC LIMIT 60",
                         (device,)).fetchall()
    if len(history)<3 or now-history[-1][0]<60:
        return free
    rate = max(0, history[-1][1]-free) / (now-history[-1][0])
    return max(0, int(free-rate*horizon))


def placement(candidates, request, tier, priority, reserve, needs=None):
    needs = needs or {}
    choices = []
    for profile, info in candidates.items():
        if (not info.get("ready") or info["tier"] not in TIERS
                or TIERS.index(info["tier"]) < TIERS.index(tier)):
            continue
        backend = submit.ISOLATION[request["isolation"]] or info["backend"]
        if info["backend"] != backend or request.get("source", {}).get("backend", backend) != backend:
            continue
        if "pipeline" in request and (not request.get("workflow_sha256") or
                (info.get("pipeline") or {}).get("workflow_sha256") != request["workflow_sha256"]):
            continue
        resources = info.get("resources") or {}
        used = info.get("reserved", {})
        if any(resources.get(key,0)-used.get(key,0) < needs.get(key,0) for key in ("cpu","ram_mib")):
            continue
        if ("free_mib" in resources or needs.get("disk_mib")) and (
                info.get("forecast_mib", resources.get("free_mib", 0))-used.get("disk_mib",0)
                < 256+needs.get("disk_mib",0)):
            continue
        slots = info["parallel_jobs"]
        held = min(reserve, max(slots - 1, 0)) if priority < 3 else 0
        if slots <= info["busy"] + held:
            continue
        # Prefer a small capable device for short jobs. Long jobs favor spare capacity.
        duration = needs.get("seconds",0)
        pressure = (info["busy"]+1)/slots
        choices.append((TIERS.index(info["tier"]) + duration/300 * pressure, pressure, profile))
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
    if "pipeline" in job and (report.get("workflow_sha256") != job.get("workflow_sha256")
                              or report.get("pipeline") != job["pipeline"]):
        raise RuntimeError("workflow identity mismatch")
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
    replacements = {}
    now = int(time.time())
    clients, loads, checks, running, held = {}, {}, {}, {}, {}
    health, booked = {}, {}
    needs = {r[0]:json.loads(r[1]) for r in db.execute(
        "SELECT name,resources FROM requirements JOIN jobs USING(name) WHERE request IS NOT NULL")}

    def book(device, name):
        use = booked.setdefault(device,{})
        for k,v in needs.get(name,{}).items():
            use[k] = use.get(k,0)+v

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
            device = client(profile, pin)
        except ERRORS:
            # Local profile errors (including changed pairing) are never an outage.
            db.execute("UPDATE failover SET since=NULL WHERE name=?", (row["name"],))
            db.execute("UPDATE jobs SET state='unknown',decision='check_profile' WHERE name=?", (row["name"],))
        else:
            name = row["name"]
            try:
                reconcile(db, row, device)
                db.execute("UPDATE failover SET since=NULL WHERE name=?", (name,))
            except ERRORS as exc:
                db.execute("UPDATE jobs SET state='unknown',decision='poll_original' WHERE name=?", (name,))
                if isinstance(exc, OSError) and not isinstance(exc, ssl.SSLError):
                    db.execute("UPDATE failover SET since=coalesce(since,?) WHERE name=?", (now, name))
                    policy = db.execute("SELECT * FROM failover WHERE name=? AND since+delay<=?", (name, now)).fetchone()
                    if policy and repeatable(json.loads(row["request"])):
                        replacements[name] = json.loads(policy["prior"]) + [profile]
                else:
                    db.execute("UPDATE failover SET since=NULL WHERE name=?", (name,))
        if db.execute("SELECT request FROM jobs WHERE name=?", (row["name"],)).fetchone()[0]:
            book(pin[0], row["name"])
            running[row["project"]] = running.get(row["project"], 0) + 1
            held[pin[0]] = held.get(pin[0], 0) + 1

    rows = db.execute("SELECT * FROM jobs WHERE state='waiting'").fetchall()
    rows.extend(db.execute("SELECT * FROM jobs WHERE name=?", (name,)).fetchone() for name in replacements)
    for row in ranked(rows, running, int(time.time())):
        job = json.loads(row["request"])
        pins, choices = json.loads(row["pins"]), {}
        _, task = submit.route(job)
        prior = replacements.get(row["name"], [])
        excluded = {pins[profile][0] for profile in prior}
        for profile, pin in pins.items():
            if pin[0] in excluded:
                continue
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
                candidate = {**check, "busy": max(held.get(pin[0], 0), loads[profile]),
                             "reserved": booked.get(pin[0],{})}
                free = (check.get("resources") or {}).get("free_mib")
                if free is not None:
                    horizon = max(300, needs.get(row["name"],{}).get("seconds",0))
                    candidate["forecast_mib"] = forecast(db,pin[0],free,int(time.time()),horizon)
                    health[profile]["projected_free_mib"] = candidate["forecast_mib"]
                    if candidate["forecast_mib"] < 256:
                        health[profile].update(ready=False, blocked=["forecast_storage_pressure"])
                choices[profile] = candidate
            except ERRORS:
                health[profile] = {"ready": False, "blocked": ["profile_or_device_unavailable"]}
        owner = placement(choices, job, row["tier"], row["priority"], reserve, needs.get(row["name"]))
        if owner is None:
            if prior:
                # Stay attached until a qualified replacement is available.
                continue
            db.execute("UPDATE jobs SET decision=? WHERE name=?",
                       ("capacity_or_route" if choices else "prerequisites", row["name"]))
            continue
        pin = pins[owner]
        book(pin[0],row["name"])
        # Persist the sticky assignment before the first potentially mutating call.
        db.execute("BEGIN IMMEDIATE")
        try:
            db.execute("UPDATE jobs SET state='sending',owner=?,backend=?,decision=NULL,result=NULL WHERE name=?",
                       (owner, choices[owner]["backend"], row["name"]))
            if prior:
                db.execute("UPDATE failover SET prior=?,since=NULL WHERE name=?", (json.dumps(prior), row["name"]))
            db.execute("COMMIT")
        except sqlite3.Error:
            db.execute("ROLLBACK")
            raise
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
    policies = {r["name"]: r for r in db.execute("SELECT * FROM failover")}
    for row in rows:
        if policy := policies.get(row["name"]):
            row["failover_after"] = policy["delay"]
            row["unavailable_since"] = policy["since"]
            row["previous_owners"] = json.loads(policy["prior"])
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
    with contextlib.closing(database(None)) as db:
        for t,free in [(0,1600),(60,1300),(120,1000)]:
            projected = forecast(db,"server",free,t,300)
        drift = {"pipeline":"patch","isolation":"container","workflow_sha256":"a"*64}
        faults = {"disk_exhaustion":projected < 256,
                  "workflow_drift":placement(nodes,drift,"compact",1,0) is None,
                  "ram_shortage":placement(nodes,{"isolation":"container"},"compact",1,0,{"ram_mib":4096}) is None,
                  "offline":result["outage"] is None, "reserved":result["reserved"] is None,
                  "restored":result["reconnected"]=="server"}
        # An uncertain acknowledgement binds the job to its original device.
        request = {"isolation":"container","python":"print(42)"}
        db.execute("INSERT INTO jobs(name,project,request,backend,state,owner) VALUES(?,?,?,?,?,?)",
                   ("timeout","simulation",json.dumps(request),"docker","unknown","server"))
        row = db.execute("SELECT * FROM jobs WHERE name='timeout'").fetchone()
        class Offline:
            def call(self, action, **args):
                if action != "factory.status":
                    raise AssertionError("uncertain job was resubmitted")
                raise TimeoutError("offline")
        try:
            reconcile(db, row, Offline())
        except TimeoutError:
            faults["lost_acknowledgement"] = db.execute(
                "SELECT owner FROM jobs WHERE name='timeout'").fetchone()[0] == "server"
        class Recovered:
            def call(self, action, **args):
                if action != "factory.status" or json.loads(args["text"]) != request:
                    raise AssertionError("must confirm original request")
                return dict(name="timeout", isolation="container", tool="sandbox.run", status="completed",
                            backend="docker", request_matches=True, verified=True, cleanup="clear")
        reconcile(db,row,Recovered())
        faults["timeout_reconciled"] = db.execute(
            "SELECT request FROM jobs WHERE name='timeout'").fetchone()[0] is None
    return {"simulated": True, "placements": result, "fault_checks": faults}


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
    add.add_argument("--failover-after", type=int, default=0, metavar="SECONDS",
                     help="allow duplicate offline computation on another approved device after failed polls")
    for opt in ("cpu","ram-mib","disk-mib","seconds"):
        add.add_argument("--"+opt, type=int, default=0)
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
                                     args.priority, args.tier, args.recover,
                                     {k:vars(args)[k] for k in ("cpu","ram_mib","disk_mib","seconds")}, args.failover_after)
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
