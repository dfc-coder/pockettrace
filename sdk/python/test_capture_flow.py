import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


BIN = os.environ.get("POCKETTRACE_BIN")


@unittest.skipUnless(BIN and sys.version_info >= (3, 12), "requires Python 3.12+ and POCKETTRACE_BIN")
class CaptureFlowTests(unittest.TestCase):
    def test_capture_ingest_export(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            app = root / "app.py"
            app.write_text("""def main():
    first()
    try:
        second()
    except ValueError:
        pass
def first():
    leaf()
def leaf():
    return {'ok': True}
def second():
    raise ValueError('private detail')
main()
""")
            snapshot = root / "run.json"
            db = root / "pockettrace.db"
            subprocess.run([sys.executable, "-m", "pockettrace_capture", "--out", str(snapshot), str(app)],
                           check=True, capture_output=True, text=True)
            subprocess.run([BIN, "--db-path", str(db), "ingest", str(snapshot)],
                           check=True, capture_output=True, text=True)
            trace_id = json.loads(snapshot.read_bytes())["traces"][0]["id"]
            exported = subprocess.run([BIN, "--db-path", str(db), "export", trace_id],
                                      check=True, capture_output=True, text=True).stdout
            for function in ("main", "first", "leaf", "second"):
                self.assertIn(function, exported)
            self.assertIn("failed", exported)
            self.assertNotIn("private detail", exported)


if __name__ == "__main__":
    unittest.main()
