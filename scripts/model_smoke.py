"""Local issue-to-patch trial with a real model, two A2A services and disposable device."""
import contextlib
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import secrets
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from urllib.request import build_opener, ProxyHandler, Request

from language_smoke import ROOT, arguments, setup, stage, web_service

sys.path.insert(0, str(ROOT))
from examples.factory import issue, role, submit

client = build_opener(ProxyHandler({}))


@contextlib.contextmanager
def process(command, **kwargs):
    child = subprocess.Popen(command, **kwargs)
    try:
        yield child
    finally:
        child.terminate()
        try:
            child.wait(timeout=10)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait()


def specialist():
    """One stateless A2A peer per process. No tools, expected answers or project access."""
    key, model_url = os.environ["PEER_SECRET"], os.environ["MODEL_URL"]

    class Agent(BaseHTTPRequestHandler):
        def do_POST(self):
            if self.path != "/a2a" or self.headers.get("Authorization") != "Bearer " + key:
                self.send_error(403)
                return
            rpc = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            if rpc["method"] != "SendMessage":
                self.send_error(400)
                return
            instruction, data = rpc["params"]["message"]["parts"][0]["text"].split("\n", 1)
            payload = {"model": "local", "temperature": 0, "max_tokens": 480,
                       "messages": [{"role": "system", "content": instruction}, {"role": "user", "content": data}],
                       "response_format": {"type": "json_object"}}
            request = Request(model_url + "/v1/chat/completions", json.dumps(payload).encode(),
                              {"Content-Type": "application/json"})
            with client.open(request, timeout=55) as response:
                answer = json.load(response)["choices"][0]["message"]["content"]
            task = {"status": {"state": "TASK_STATE_COMPLETED"}, "artifacts": [{"parts": [{"text": answer}]}]}
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(json.dumps({"id": rpc["id"], "jsonrpc": "2.0", "result": {"task": task}}).encode())

    with HTTPServer(("127.0.0.1", 0), Agent) as server:
        print(server.server_port, flush=True)
        server.serve_forever()


def validate(root, options):
    binary, factory = setup(root, options, "refunds")
    checkout = root / "repo"
    shutil.copytree(ROOT / "examples/factory/refunds", checkout, ignore=shutil.ignore_patterns("__pycache__"))
    revision = stage(checkout, factory, "refunds")
    with contextlib.ExitStack() as resources:
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = str(sock.getsockname()[1])
        model_url = "http://127.0.0.1:" + port
        log = resources.enter_context((root / "local-model.log").open("wb"))
        model = resources.enter_context(process(["llama-server", "--offline", "--no-webui", "--host", "127.0.0.1",
                            "--port", port, "-m", str(options.model.resolve()), "--ctx-size", "16384" if options.role else "4096", "--parallel", "1",
                            "--reasoning", "off", "--alias", "local", "--seed", "42"], stdout=log, stderr=log))
        for _ in range(180):
            if model.poll() is not None:
                raise RuntimeError("model startup failed, check llama-server flags and model compatibility")
            try:
                with client.open(model_url + "/health", timeout=2) as response:
                    if response.status == 200:
                        break
            except OSError:
                time.sleep(0.5)
        else:
            raise RuntimeError("local model unavailable")
        (factory / "agents").mkdir()
        for name in ["planning", "review"]:
            key = secrets.token_hex(24)
            peer = resources.enter_context(process([sys.executable, "-B", __file__, "--specialist"],
                                           env={**os.environ, "PEER_SECRET": key, "MODEL_URL": model_url},
                                           stdout=subprocess.PIPE, text=True))
            url = f"http://127.0.0.1:{int(peer.stdout.readline())}/a2a"
            (factory / "agents" / (name + ".json")).write_text(json.dumps({"url": url, "authenticated": True}))
            (factory / "agents" / (name + ".token")).write_text(key)
        settings = {"mode": "remote", "key_required": False, "model": "local", "endpoint": model_url + "/v1"}
        subprocess.check_output([*binary, "do", "llm.configure", "--text", json.dumps(settings)])
        pipeline = factory / "pipelines/refunds/factory.yaml"
        pipeline.parent.mkdir(parents=True)
        yaml = (ROOT / "examples/factory/factory.yaml").read_text().replace("<full lowercase revision>", revision)
        yaml = yaml.replace("backend: docker", "backend: " + options.backend).replace("worker.py, amounts.py", "worker.py")
        yaml += "  agents: {planner: planning, builder: resident, reviewer: review}\n  events: [alert]\n"
        pipeline.write_text(yaml)
        if options.collector:
            if not options.collector.startswith("http://127.0.0.1:"):
                raise ValueError("use a local collector")
            (factory / "telemetry.json").write_text(json.dumps({"url": options.collector + "/v1/logs", "extended": True}))
        output = subprocess.check_output([*binary, "enroll", "builder"], text=True,
                                          env={**os.environ, "USELESS_AUTH_PASSPHRASE": secrets.token_hex(24)})
        token = next(line.split(":", 1)[1] for line in output.splitlines() if line.startswith("builder:"))
        agent = submit.Device(resources.enter_context(web_service(binary)), token)
        ticket = {"number": 27, "state": "open", "title": "Refunds ignored in sales totals",
                  "body": "The total(items) function drops negative transaction amounts. Count every signed amount. Keep worker.py's stdin and stdout contract."}
        try:
            result = issue.repair(agent, "refunds", ticket, ticket["number"])
        except RuntimeError:
            for job in agent.call("factory.jobs")["jobs"]:
                status = agent.call("factory.status", target=job["name"])
                print("failed stage", status["stage"], status.get("error"), flush=True)
            raise
        report = agent.call("factory.status", target=result["job"])
        assert {"plan", "implement", "review", "holdout", "attest"} <= {s["action"] for s in report["steps"]}
        if options.collector:
            for _ in range(30):
                if report.get("telemetry") == "exported":
                    break
                time.sleep(.5)
                report = agent.call("factory.status", target=result["job"])
            assert report.get("telemetry") == "exported", report.get("telemetry")
        assert agent.call("factory.artifacts", target=result["job"], text="files")["worker.py"]
        if options.role:
            answer = role.delegate(agent, "reviewer", (ROOT / "examples/factory/reviewer.md").read_text(),
                                   "A sales worker ignores refunds. What test catches this for 50 and -8?")
            assert answer["artifacts"][0]["parts"][0]["text"].strip()
            print("Enrolled reviewer role completed an A2A task", flush=True)
        print("Local issue verified by resident builder and two A2A peers.",
              "Attempts", report["attempt"], "Agent calls", report["agent_calls"], "Cleanup", report["cleanup"])


if __name__ == "__main__":
    if sys.argv[1:] == ["--specialist"]:
        specialist()
    else:
        parser = arguments()
        parser.add_argument("--model", type=Path, required=True)
        parser.add_argument("--collector")
        parser.add_argument("--role", action="store_true", help="also install and invoke a paired reviewer role")
        with tempfile.TemporaryDirectory(prefix="factory-model-") as folder:
            validate(Path(folder), parser.parse_args())
