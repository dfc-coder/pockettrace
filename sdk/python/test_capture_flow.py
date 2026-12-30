import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from pockettrace_capture import capture


BIN = os.environ.get("POCKETTRACE_BIN")


@unittest.skipUnless(BIN and sys.version_info >= (3, 12), "requires Python 3.12+ and POCKETTRACE_BIN")
class CaptureFlowTests(unittest.TestCase):
    def test_line_loop_finally_and_sequential_sessions(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "fixture.py"
            source.write_text("""def loop():
    for value in range(3):
        result = value
    return result
def fail_finally():
    try:
        raise ValueError()
    finally:
        finished = True
def alpha():
    return 1
def beta():
    return 2
""")
            namespace = {"__name__": "fixture"}
            exec(compile(source.read_text(), str(source), "exec"), namespace)
            first_path = root / "first.json"
            with capture("first", root=directory, lines=True, out=first_path):
                namespace["loop"]()
                try:
                    namespace["fail_finally"]()
                except ValueError:
                    pass
                namespace["alpha"]()
            first = json.loads(first_path.read_bytes())
            loop = next(span for span in first["spans"] if span["name"].endswith("loop"))
            self.assertEqual(loop["attributes"]["pt"]["lines"]["hits"]["3"], 3)
            failed = next(span for span in first["spans"] if span["name"].endswith("fail_finally"))
            self.assertEqual(failed["attributes"]["pt"]["lines"]["path"][-1], 9)
            second_path = root / "second.json"
            with capture("second", root=directory, lines=True, out=second_path):
                namespace["beta"]()
            second = json.loads(second_path.read_bytes())
            beta = next(span for span in second["spans"] if span["name"].endswith("beta"))
            self.assertEqual(beta["attributes"]["pt"]["lines"]["path"], [13])
            self.assertNotIn(11, beta["attributes"]["pt"]["lines"]["path"])

    def test_capture_ingest_export(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            app = root / "app.py"
            app.write_text("""def main():
    if True:
        branch_yes()
    else:
        branch_no()
    first()
    try:
        second()
    except ValueError:
        pass
def branch_yes():
    return 1
def branch_no():
    return 2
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
            subprocess.run([sys.executable, "-m", "pockettrace_capture", "--lines", "--out", str(snapshot), str(app)],
                           check=True, capture_output=True, text=True)
            subprocess.run([BIN, "--db-path", str(db), "ingest", str(snapshot)],
                           check=True, capture_output=True, text=True)
            trace_id = json.loads(snapshot.read_bytes())["traces"][0]["id"]
            exported = subprocess.run([BIN, "--db-path", str(db), "export", trace_id],
                                      check=True, capture_output=True, text=True).stdout
            for function in ("main", "first", "leaf", "second"):
                self.assertIn(function, exported)
            payload = json.loads(snapshot.read_bytes())
            main_span = next(span for span in payload["spans"] if span["name"].endswith("main"))
            path = main_span["attributes"]["pt"]["lines"]["path"]
            self.assertIn(3, path)
            self.assertNotIn(5, path)
            self.assertTrue(payload["traces"][0]["attributes"]["pt"]["src"])
            self.assertIn("failed", exported)
            self.assertNotIn("private detail", exported)

    def test_golden_line_divergence(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "credit.py"
            source.write_text("""def normalize_credit(limit, unit):
    if unit == "cents":
        limit = limit // 100
    return limit

def open_account(limit, unit):
    credit = normalize_credit(limit, unit)
    return {"credit": credit}
""")
            namespace = {"__name__": "__main__"}
            exec(compile(source.read_text(), str(source), "exec"), namespace)
            db = root / "pockettrace.db"
            trace_ids = {}
            for unit in ("units", "cents"):
                snapshot = root / f"{unit}.json"
                with capture(unit, root=directory, lines=True, out=snapshot):
                    namespace["open_account"](5000, unit)
                subprocess.run([BIN, "--db-path", str(db), "ingest", str(snapshot)],
                               check=True, capture_output=True, text=True)
                trace_ids[unit] = json.loads(snapshot.read_bytes())["traces"][0]["id"]
            command = [BIN, "--db-path", str(db), "diff", trace_ids["units"], trace_ids["cents"]]
            result = json.loads(subprocess.run(command + ["--json"], check=True,
                                               capture_output=True, text=True).stdout)
            first = result["entries"][result["first_divergence"]]["function"]
            self.assertTrue(first.endswith("open_account"), first)
            split = result["entries"][result["first_path_split"]]
            self.assertTrue(split["function"].endswith("normalize_credit"), split["function"])
            self.assertEqual(split["lines"]["kind"], "path")
            self.assertEqual(split["lines"]["step"], 1)
            self.assertEqual(split["lines"]["baseline"]["offset"], 3)
            self.assertEqual(split["lines"]["candidate"]["offset"], 2)
            account = next(entry for entry in result["entries"] if entry["function"].endswith("open_account"))
            self.assertNotIn("lines", account)
            text = subprocess.run(command, check=True, capture_output=True, text=True).stdout
            self.assertNotIn("limit = limit // 100", text)
            with_source = subprocess.run(command + ["--source"], check=True,
                                         capture_output=True, text=True).stdout
            self.assertIn("    baseline: return limit\n", with_source)
            self.assertIn("    candidate: limit = limit // 100\n", with_source)


if __name__ == "__main__":
    unittest.main()
