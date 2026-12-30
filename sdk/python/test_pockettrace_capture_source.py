import json
import tempfile
import unittest
from pathlib import Path

from pockettrace_capture import _CodeInfo, _collect_source_entries, collect_source, redact_source_text


class SourceCaptureTests(unittest.TestCase):
    def test_redacts_sensitive_statements_and_values(self):
        text = '''password = "hunter2"\nAPI_KEY: str = 'abc'\nheaders = {"Authorization": "Bearer x"}\nDB = "postgres://u:p@h/db"\nauthor = "ann"\nprint("hello")\n'''
        redacted = redact_source_text(text)
        for secret in ("hunter2", "abc", "Bearer x", "u:p@h"):
            self.assertNotIn(secret, redacted)
        self.assertIn('author = "ann"', redacted)
        self.assertIn('print("hello")', redacted)
        self.assertNotIn("API_KEY", redact_source_text("label = 'API_KEY'\n"))

    def test_redacts_sensitive_f_strings(self):
        text = '''api_key = f"sk-live-{region}-abc123"\nmsg = f"password is hunter2 {password}"\nu = f"https://bob:s3cr3t@{host}/db"\n'''
        redacted = redact_source_text(text)
        for secret in ("sk-live-", "hunter2", "bob:s3cr3t"):
            self.assertNotIn(secret, redacted)
        self.assertEqual(text.count("\n"), redacted.count("\n"))

    def test_multiline_and_sensitive_comment_keep_rows(self):
        text = 'password = """one\ntwo\nthree""" # secret-comment\n'
        redacted = redact_source_text(text)
        self.assertEqual(len(text.split("\n")), len(redacted.split("\n")))
        self.assertNotIn("one", redacted)
        self.assertNotIn("secret-comment", redacted)

    def test_collect_source_limits_tokenizer_and_exec(self):
        def sample():
            return 1
        info = collect_source(sample.__code__)
        self.assertEqual(info["exec"], [1])
        one_line = compile("def one_line(): return 1\n", __file__, "exec")
        self.assertEqual(collect_source(next(item for item in one_line.co_consts if hasattr(item, "co_lines")))["exec"], [0])
        self.assertIsNone(collect_source(sample.__code__, text="x" * (8 * 1024 + 1)))
        self.assertIsNone(collect_source(sample.__code__, text='"' * 5000))
        for oversized in ("#" + "\t" * 5000, "#" + "\x01" * 1500, "#" + "界" * 3000):
            self.assertIsNone(collect_source(sample.__code__, text=oversized))
        self.assertIsNone(collect_source(sample.__code__, text="password = '''unterminated"))

    def test_form_feed_and_carriage_return_are_not_row_splits(self):
        text = "a=1\f b=2\r c=3\n"
        result = redact_source_text(text)
        self.assertEqual(result.split("\n"), text.split("\n"))

    def test_collect_source_preserves_real_file_rows(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "odd_source.py"
            path.write_bytes(b"def odd():\n    # form feed: \x0c\n    value = 1\r    return value\n")
            namespace = {}
            exec(compile(path.read_text(), str(path), "exec"), namespace)
            info = collect_source(namespace["odd"].__code__)
            self.assertIsNotNone(info)
            self.assertIn("\f", info["text"])
            self.assertEqual(len(info["text"].split("\n")), len(path.read_text().replace("\r", "\n").split("\n")) - 1)

    def test_source_budget_prioritizes_failed_and_never_duplicates_missing_fp(self):
        with tempfile.TemporaryDirectory() as directory:
            candidates = []
            for index in range(11):
                path = Path(directory) / f"fn{index}.py"
                path.write_text(f"def fn{index}():\n    # {'x' * 6500}\n    return {index}\n")
                namespace = {}
                exec(compile(path.read_text(), str(path), "exec"), namespace)
                code = namespace[f"fn{index}"].__code__
                info = _CodeInfo(True, file=path.name, line=code.co_firstlineno, fp=f"fp{index}")
                info.code = code
                candidates.append((info, index == 10))
            twin = _CodeInfo(True, fp="fp10")
            candidates.append((twin, True))
            src, missing = _collect_source_entries(candidates, directory)
            self.assertIn("fp10", src)
            self.assertNotIn("fp10", missing)
            self.assertGreater(len(missing), 0)
            self.assertLessEqual(len(json.dumps(src, ensure_ascii=False).encode()), 90 * 1024)

    def test_unreadable_file_is_missing(self):
        def sample():
            return 1
        code = sample.__code__.replace(co_filename="/missing/pockettrace-source.py")
        self.assertIsNone(collect_source(code))


if __name__ == "__main__":
    unittest.main()
