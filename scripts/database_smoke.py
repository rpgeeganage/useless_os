"""Run the same service contract against disposable PostgreSQL and MySQL instances."""
import os
from pathlib import Path
import secrets
import subprocess
import tempfile
import time

from service_smoke import arguments, exercise


def trial(args, backend):
    pg = backend == "postgresql"
    port = "5432" if pg else "3306"
    image = args.postgres_image if pg else args.mysql_image
    password = secrets.token_hex(20)
    env = ({"POSTGRES_USER": "trial", "POSTGRES_PASSWORD": password, "POSTGRES_DB": "trial"} if pg else
           {"MYSQL_USER": "trial", "MYSQL_PASSWORD": password, "MYSQL_DATABASE": "trial",
            "MYSQL_ROOT_PASSWORD": secrets.token_hex(20)})
    opts = [item for key in env for item in ("-e", key)]
    cid = subprocess.check_output(["docker", "run", "--rm", "-d", "-p", "127.0.0.1::" + port, *opts, image],
                                  env={**os.environ, **env}, text=True).strip()
    try:
        address = subprocess.check_output(["docker", "port", cid, port + "/tcp"], text=True).strip()
        if not address.startswith("127.0.0.1:") or not address[10:].isdigit():
            raise RuntimeError("expected one loopback port")
        probe = ["pg_isready", "-h", "127.0.0.1", "-U", "trial"] if pg else ["mysqladmin", "-h", "127.0.0.1", "ping"]
        for _ in range(90):
            if subprocess.run(["docker", "exec", cid, *probe], capture_output=True).returncode == 0:
                break
            time.sleep(1)
        else:
            raise RuntimeError("database startup timeout")
        with tempfile.TemporaryDirectory(prefix="factory-database-") as folder:
            exercise(Path(folder), args, backend, f"{backend}://trial:{password}@{address}/trial")
        print(backend, "passed", flush=True)
    finally:
        subprocess.run(["docker", "stop", "-t", "5", cid], check=True, stdout=subprocess.DEVNULL)


if __name__ == "__main__":
    parser = arguments()
    parser.add_argument("--postgres-image", default="postgres:17-alpine")
    parser.add_argument("--mysql-image", default="mysql:8.4")
    parser.add_argument("--database", choices=("mysql", "postgresql", "both"), default="both")
    options = parser.parse_args()
    if options.backend != "docker":
        parser.error("local Docker only")
    for kind in ("postgresql", "mysql") if options.database == "both" else (options.database,):
        trial(options, kind)
