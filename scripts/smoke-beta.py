"""Prove the extracted release binary works without a Rust toolchain."""

import http.client
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time


def request(port, path, method="GET", *, delay=0):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=2)
    try:
        if delay:
            conn.connect()
            time.sleep(delay)
        conn.request(method, path, body=b"" if method == "POST" else None)
        response = conn.getresponse()
        assert response.status == 200, (path, response.status)
        return response.read().decode()
    finally:
        conn.close()


def serve(bin_path, cwd, inspect):
    log_path = cwd / "server.log"
    with log_path.open("w", encoding="utf-8", errors="replace") as log:
        env = {"POCKETTRACE_BIND": "127.0.0.1:0"}
        if "SystemRoot" in os.environ:
            env["SystemRoot"] = os.environ["SystemRoot"]
        with subprocess.Popen(
            [bin_path, "serve"], cwd=cwd,
            env=env,
            stdout=subprocess.DEVNULL, stderr=log,
        ) as process:
            try:
                deadline = time.monotonic() + 8
                while time.monotonic() < deadline and process.poll() is None:
                    output = log_path.read_text(encoding="utf-8", errors="replace")
                    match = re.search(r"^local url: http://127\.0\.0\.1:(\d+)$", output, re.M)
                    if match:
                        break
                    time.sleep(0.05)
                else:
                    raise RuntimeError(f"Server did not start: {log_path.read_text(encoding='utf-8', errors='replace')}")
                port = int(match[1])
                # Let the server accept the socket before sending bytes.
                request(port, "/health", delay=0.15)
                if inspect:
                    assert "backend.write-user-cache" in request(port, "/?q=permission")
                    detail = request(port, "/traces/trace_backend_write")
                    assert "open_file" in detail and "permission denied" in detail
                request(port, "/api/shutdown", "POST")
                assert process.wait(timeout=5) == 0
            except (OSError, http.client.HTTPException, AssertionError) as error:
                raise RuntimeError(f"HTTP smoke failed: {log_path.read_text(encoding='utf-8', errors='replace')}") from error
            finally:
                if process.poll() is None:
                    process.kill()


def main(bundle):
    assert not shutil.which("cargo") and not shutil.which("rustc"), "Run the smoke check without Rust tools in PATH"
    bundle = Path(bundle).resolve()
    binary = bundle / ("pockettrace.exe" if sys.platform == "win32" else "pockettrace")
    fixture = bundle / "traces.json"
    for name in ("LICENSE", "THIRD-PARTY-NOTICES.txt", "README.md"):
        assert (bundle / name).stat().st_size > 0, name
    with tempfile.TemporaryDirectory(prefix="pockettrace smoke ") as directory:
        cwd = Path(directory)

        def cli(*args):
            return subprocess.check_output([binary, *args], cwd=cwd, encoding="utf-8", timeout=5)

        version = cli("--version").strip()
        assert "-beta." in version, version
        assert "usage:" in cli("help")
        cli("validate", fixture)
        cli("ingest", fixture)
        serve(binary, cwd, inspect=False)
        serve(binary, cwd, inspect=True)
        assert "trace_backend_write" in cli("search", "permission")
        assert "open_file" in cli("tree", "trace_backend_write")
        assert "permission denied" in cli("export", "trace_backend_write")
        deleted = subprocess.run(
            [binary, "delete", "trace_backend_write"], cwd=cwd,
            encoding="utf-8", capture_output=True, timeout=5,
        )
        assert deleted.returncode == 0, (deleted.stdout, deleted.stderr)
        assert "deleted trace trace_backend_write (" in deleted.stdout
        listed = cli("list")
        assert "trace_backend_write" not in listed
        assert "trace_bash_rename" in listed
        missing_export = subprocess.run(
            [binary, "export", "trace_backend_write"], cwd=cwd,
            encoding="utf-8", capture_output=True, timeout=5,
        )
        assert missing_export.returncode != 0
        print(f"{version}: validated, ingested, restarted, inspected, exported and deleted")


if __name__ == "__main__":
    main(sys.argv[1])
