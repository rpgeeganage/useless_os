"""Exercise a stateful program through a disposable local Useless OS device."""
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import zipfile

from continuity_smoke import put
from language_smoke import arguments, setup, stage

WORKER = """import sys, json
from sample_math import add
packet=json.load(sys.stdin)
req, data=packet["request"], packet["state"]
if req["method"]=="POST":
    data["total"]=add(data["total"],req["body"])
    print(json.dumps({"response":data,"state":data}))
else:
    print(json.dumps({"response":data}))
"""


def exercise(root, options, backend="sqlite", database_url=None):
    cmd, factory = setup(root, options, "counter")
    tree = root / "sources"
    tree.mkdir()
    (tree / "worker.py").write_text("print(0)\n")
    (tree / "test_worker.py").write_text(
        "import unittest\nfrom sample_math import add\nclass Test(unittest.TestCase):\n def test_add(self):self.assertEqual(add(2,3),5)\n")
    (tree / "requirements.txt").write_text("sample-math==1.0\n")
    wheels = factory / "wheels"
    wheels.mkdir()
    wheel = wheels / "math.whl"
    with zipfile.ZipFile(wheel,"w") as w:
        w.writestr("sample_math.py","def add(a,b):return a+b\n")
        w.writestr("sample_math-1.0.dist-info/METADATA","Name: sample-math\nVersion: 1.0\n")
        w.writestr("sample_math-1.0.dist-info/WHEEL","Root-Is-Purelib: true\nTag: py3-none-any\n")
    digest=hashlib.sha256(wheel.read_bytes()).hexdigest()
    wheel=wheel.rename(wheels / (digest + ".whl"))
    runtime=factory / "runtime.json"
    put(runtime,{**json.loads(runtime.read_text()),"wheels":{"sample-math==1.0":digest}})
    rev=stage(tree,factory,"counter")
    archive=factory / f"sources/counter/{rev}.tar.gz"
    source={"repo":"local:counter","backend":"docker","revision":rev,"build":"python",
            "archive_sha256":hashlib.sha256(archive.read_bytes()).hexdigest()}
    read={"method":"GET","path":"/total","key":"orders"}
    update={**read,"method":"POST","body":4}
    probe={"input":json.dumps({"request":read,"state":{"total":0}}),
           "expect":json.dumps({"response":{"total":0}})}
    put(factory / "pipelines/counter/factory.yaml",{"apiVersion":"useless.os/v1alpha1","kind":"SoftwareFactory",
        "spec":{"source":source,"editable":["worker.py"],"holdouts":[probe]}})
    path=factory / "programs/counter.json"
    service={"routes":[{"method":method,"path":"/total","pipeline":"counter"} for method in ("GET","POST")],
             "health":{"request":read,"expect":{"total":0}},"migrations":[{"field":"total","default":0}]}
    config={"isolation":"container","pipelines":["counter"],"health":{"counter":probe},"service":service}
    if database_url:
        profiles=factory/"databases"
        profiles.mkdir(mode=0o700)
        profile=profiles/"team.url"
        profile.touch(mode=0o600)
        profile.write_text(database_url)
        service["storage"]={"backend":backend,"namespace":"trial","profile":"team"}
    service.update(backupSlots=2,allowRestore=True,canaryTraffic=True)
    config.update(rollout=[50,100],probeSeconds=300,canary={"minSamples":2,"soakSeconds":0,
                  "timeoutSeconds":120,"onTimeout":"rollback","maxFailurePercent":0})
    put(path,config)

    def call(name,op=None,**body):
        action="factory.rollout" if op else "factory.objective"
        if op:
            body["op"]=op
        return json.loads(subprocess.check_output([*cmd,"do",action,name,"--text",
                             json.dumps({"program":"counter",**body})],timeout=360))

    preview=json.loads(subprocess.check_output([*cmd,"do","factory.negotiate","counter","--text",
                        json.dumps({"goal":"Count events","deploy":True,"constraints":{"memory_mib":256}})]))
    assert not preview["ready"] and "constraint_exceeded_memory_mib" in preview["blocked"],preview
    assert preview["plan"]["steps"][-1]["id"]=="publish" and preview["simulation"]
    assert preview["storage_ready"] and preview["service"]["storage"]==backend,preview
    assert not list((factory/"installed/operator/operations").glob("*.json"))
    if database_url:
        # Check failure before a job, without exposing credentials or selecting SQLite.
        inactive=profile.with_suffix(".inactive")
        profile.rename(inactive)
        try:
            request={"goal":"Count events","files":{"counter":{"worker.py":WORKER}},"deploy":True}
            denied=json.loads(subprocess.check_output([*cmd,"do","factory.negotiate","counter","--text",
                                                       json.dumps(request)]))
            assert not denied["ready"] and not denied["storage_ready"] and not denied["rollout_ready"]
            assert "service_database_unavailable" in denied["blocked"],denied
            failed=call("unavailable",**request)
            assert failed["status"]=="failed" and failed["reason"]=="service_database_unavailable",failed
            assert not failed["timeline"] and database_url not in json.dumps([denied,failed])
        finally:
            inactive.rename(profile)
    initial=call("before","service-status")
    assert initial["status"]=="completed" and initial["service"]["status"]=="stopped",initial
    launched=call("publish",goal="Count events",files={"counter":{"worker.py":WORKER}},deploy=True)
    assert launched["status"]=="completed",launched
    assert all(launched["timeline"][step["id"]]["status"]=="completed" for step in launched["plan"]["steps"])
    saved=wheel.read_bytes()
    wheel.unlink()  # replay must use the dependency snapshot
    onboard=json.loads(subprocess.check_output([*cmd,"do","factory.onboard","service","--text",
        json.dumps({"program":"counter","isolation":"container"})]))
    assert onboard["ready"] and onboard["service"]["migrations"]==1,onboard
    status=call("start","service-start")
    assert status["status"]=="completed" and status["service"]["applied_migrations"]==1,status
    assert status["service"]["storage"]==backend
    if database_url:
        assert not (factory/"installed/operator/services/counter.sqlite").exists()
        assert database_url not in json.dumps([preview,status])
    written=call("write","request",api=update)
    assert written["output"]=={"total":4}
    # Simulate interruption after the database commit, before the final journal
    # save. A newer generation must recover the receipt without running a worker.
    journal=factory/"installed/operator/operations/write.json"
    pending=json.loads(journal.read_text())
    pending.update(request={"program":"counter","op":"request","api":update},status="running",base="prior")
    for field in ("finished_ms","output","changes","service"):
        pending.pop(field,None)
    put(journal,pending)
    recovered=call("write","request",api=update)
    assert recovered["status"]=="completed" and recovered["output"]=={"total":4},recovered
    assert recovered["changes"]==written["changes"]
    assert call("write","request",api=update)["output"]=={"total":4}
    assert call("read","request",api=read)["output"]=={"total":4}
    assert call("wrong","request",api={**read,"path":"/unknown"})["reason"]=="unknown_service_route"
    slot={"slot":1}
    created=call("capture","service-backup",backup=slot)
    assert created["status"]=="completed",created
    summary=created["service"]["backup"]
    assert summary["restore_drill"]=="passed" and summary["records"]==1 and "orders" not in json.dumps(created)
    pinned={**slot,"sha256":summary["sha256"]}
    assert call("verify","service-verify",backup=pinned)["service"]["backup"]==summary
    assert call("overwrite","service-backup",backup=slot)["reason"]=="backup_slot_changed"
    assert call("forbidden","service-restore",backup=pinned)["status"]=="failed"
    assert call("increment","request",api=update)["output"]=={"total":8}
    call("pause","service-stop")
    archive_file=factory/"installed/operator/services/counter.1.backup"
    data=archive_file.read_bytes()
    altered=json.loads(data)
    altered["body"]["records"]["orders"]["total"]=42
    put(archive_file,altered)
    assert call("tamper","service-restore",backup=pinned)["reason"]=="invalid_backup_signature"
    archive_file.write_bytes(data)
    assert call("restore","service-restore",backup=pinned)["service"]["status"]=="stopped"
    assert call("restart","service-start")["status"]=="completed"
    assert call("restored","request",api=read)["output"]=={"total":4}
    print("Verified backup and restore, refused live replacement and tampering",flush=True)

    wheel.write_bytes(saved)
    def candidate(name):
        changed=WORKER+"\n# "+name+"\n"
        result=call(name,goal="Maintain counter",files={"counter":{"worker.py":changed}},deploy=True)
        assert result["status"]=="completed" and result["release"]["percent"]==50,result
    candidate("next")
    target=next(k for k in ("key-"+str(i) for i in range(100))
                if int(hashlib.sha256(k.encode()).hexdigest()[:4],16)%100<50)
    message={**update,"key":target}
    first=call("real-write","request",api=message)
    assert first["service"]["candidate"] and first["output"]=={"total":4},first
    assert call("real-write","request",api=message)==first
    release=factory/"installed/operator/releases/counter.json"
    assert json.loads(release.read_text())["traffic"]["samples"]==1
    assert call("real-read","request",api={**read,"key":target})["output"]=={"total":4}
    promoted=call("promote","advance")
    assert promoted["release"]["percent"]==100,promoted
    candidate("unvisited")
    previous=json.loads(release.read_text())
    previous["traffic"]["started_ms"]-=121000
    put(release,previous)
    result=call("timeout","advance")
    assert result["reason"]=="canary_timed_out" and result["release"]["health"]=="rolled_back",result
    assert result["release"]["current"]==promoted["release"]["current"]
    print("Stateful traffic, duplicate POST, measured promotion and low-traffic rollback passed",flush=True)
    config["canary"]["onTimeout"]="pause"
    put(path,config)
    assert call("arm","service-start")["status"]=="completed"
    candidate("quiet")
    previous=json.loads(release.read_text())
    previous["traffic"]["started_ms"]-=121000
    put(release,previous)
    paused=call("deadline","advance")["release"]
    assert paused["traffic"]["decision"]=="paused" and paused["generation"]!=previous["generation"]
    assert call("after-pause","request",api={**read,"key":target})["service"]["candidate"] is False
    gauges=json.loads(subprocess.check_output([*cmd,"do","factory.metrics"]))["gauges"]
    assert gauges["releases_paused"]==1
    assert call("discard","rollback")["status"]=="completed"
    print("Pause sent all traffic to stable and flagged the release for attention",flush=True)
    service["migrations"].append({"field":"pending","default":False})
    put(path,config)
    assert call("changed","service-status")["service"]["status"]=="blocked"
    assert call("bad-health","service-start")["reason"]=="service_health_failed"
    assert call("after-failure","service-status")["service"]["applied_migrations"]==1
    service["health"]["expect"]["pending"]=False
    put(path,config)
    assert call("migrate","service-start")["service"]["applied_migrations"]==2
    assert call("migrated","request",api=read)["output"]=={"total":4,"pending":False}
    assert call("incompatible","service-verify",backup=pinned)["reason"]=="backup_contract_changed"
    assert call("rotate","service-backup",backup=pinned)["service"]["backup"]["sha256"]!=pinned["sha256"]
    assert call("stop","service-stop")["service"]["status"]=="stopped"
    assert call("refuse","request",api=read)["reason"]=="service_inactive"
    config["limits"]={"maxMemoryMib":1}
    put(path,config)
    info=json.loads(subprocess.check_output([*cmd,"do","factory.negotiate","counter"]))
    assert info["service_control_ready"] and not info["rollout_ready"],info
    assert call("blocked-start","service-start")["reason"]=="resource_limit"
    assert call("still-stopped","service-status")["service"]["status"]=="stopped"
    assert call("safe-stop","service-stop")["service"]["status"]=="stopped"
    assert not json.loads(subprocess.check_output([*cmd,"do","factory.monitor"]))["environments"]
    print("Offline dependency replay, durable application, duplicate POST, API health, migration rollback and stop passed")


if __name__=="__main__":
    parser=arguments()
    args=parser.parse_args()
    if args.backend!="docker":
        parser.error("Local Docker only")
    with tempfile.TemporaryDirectory(prefix="factory-service-") as folder:
        exercise(Path(folder),args)
