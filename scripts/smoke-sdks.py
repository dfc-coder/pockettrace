"""Exercise one SDK's example against a real, isolated PocketTrace binary."""

import http.client
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time


TRACE_NAME = "example.sdk-feedback"
FAILURE = "synthetic failure"
FAILED_STEP = "demo.failed_step"
PARENT_STEP = "demo.parent_step"


def request(port, path):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=3)
    try:
        conn.request("GET", path)
        response = conn.getresponse()
        if response.status != 200:
            raise RuntimeError(f"PocketTrace returned HTTP {response.status}")
        return response.read().decode("utf-8")
    finally:
        conn.close()


def smoke(binary, command):
    with tempfile.TemporaryDirectory(prefix="pockettrace sdk ") as temporary:
        workspace = Path(temporary)
        log = workspace / "server.log"
        with log.open("w", encoding="utf-8") as stderr:
            env = os.environ | {"POCKETTRACE_BIND": "127.0.0.1:0"}
            with subprocess.Popen(
                [binary, "serve"], cwd=workspace, env=env,
                stdout=subprocess.DEVNULL, stderr=stderr,
            ) as server:
                try:
                    deadline = time.monotonic() + 8
                    while time.monotonic() < deadline and server.poll() is None:
                        output = log.read_text(encoding="utf-8", errors="replace")
                        address = re.search(r"^local url: http://127\.0\.0\.1:(\d+)$", output, re.M)
                        if address:
                            break
                        time.sleep(0.05)
                    else:
                        raise RuntimeError(f"PocketTrace could not start: {log.read_text(encoding='utf-8', errors='replace')}")
                    port = int(address[1])
                    request(port, "/health")
                    result = subprocess.check_output(
                        [*command, str(port), TRACE_NAME], encoding="utf-8", timeout=90,
                    ).strip()
                    if not re.fullmatch(r"[A-Za-z0-9_-]{1,200}", result):
                        raise RuntimeError("SDK example did not print one safe trace ID")
                    html = request(port, f"/traces/{result}")
                    report = subprocess.check_output(
                        [binary, "export", result], cwd=workspace,
                        encoding="utf-8", timeout=5,
                    )
                    for text in (TRACE_NAME, PARENT_STEP, FAILED_STEP):
                        if text not in html or text not in report:
                            raise RuntimeError(f"Expected example evidence in both the inspector and export: {text}")
                    if FAILURE not in html:
                        raise RuntimeError("The failed span is missing its error payload in the inspector")
                    if not re.search(r"(?m)^    └── demo\.failed_step \d+ms failed$", report):
                        raise RuntimeError("The failed span is missing or is not nested in the execution tree")
                    print("SDK example ingested, inspected and exported")
                finally:
                    if server.poll() is None:
                        server.terminate()


if __name__ == "__main__":
    if len(sys.argv) < 3:
        raise SystemExit("Usage: smoke-sdks.py <pockettrace binary> <SDK example command> [args …]")
    smoke(Path(sys.argv[1]).resolve(), sys.argv[2:])
