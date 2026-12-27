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


def exercise(root, options):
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
    put(path,config)

    def call(name,op=None,**body):
        action="factory.rollout" if op else "factory.objective"
        if op:
            body["op"]=op
        return json.loads(subprocess.check_output([*cmd,"do",action,name,"--text",
                             json.dumps({"program":"counter",**body})],timeout=360))

    launched=call("publish",goal="Count events",files={"counter":{"worker.py":WORKER}},deploy=True)
    assert launched["status"]=="completed",launched
    wheel.unlink()  # replay must use the dependency snapshot
    onboard=json.loads(subprocess.check_output([*cmd,"do","factory.onboard","service","--text",
        json.dumps({"program":"counter","isolation":"container"})]))
    assert onboard["ready"] and onboard["service"]["migrations"]==1,onboard
    status=call("start","service-start")
    assert status["status"]=="completed" and status["service"]["applied_migrations"]==1,status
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
    service["migrations"].append({"field":"pending","default":False})
    put(path,config)
    assert call("changed","service-status")["service"]["status"]=="blocked"
    assert call("bad-health","service-start")["reason"]=="service_health_failed"
    assert call("after-failure","service-status")["service"]["applied_migrations"]==1
    service["health"]["expect"]["pending"]=False
    put(path,config)
    assert call("migrate","service-start")["service"]["applied_migrations"]==2
    assert call("migrated","request",api=read)["output"]=={"total":4,"pending":False}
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
