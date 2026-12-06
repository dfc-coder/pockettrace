import http.server
import json
import threading
import unittest

from pockettrace_sdk import MAX_BYTES, SendError, Trace, send


class Tests(unittest.TestCase):
    def test_completed_tree_and_boundaries(self):
        trace = Trace("example")
        root = trace.span("parent")
        with self.assertRaises(ValueError):
            Trace("other").span("bad", parent=root)
        child = trace.span("child", parent=root)
        with self.assertRaises(ValueError):
            trace.finish("ok")
        child.finish("failed", error={"message": "synthetic"})
        root.finish("ok")
        trace.finish("failed")
        with self.assertRaises(ValueError):
            child.finish("ok")
        first = trace.snapshot()
        self.assertEqual(first, trace.snapshot())
        doc = json.loads(first)
        self.assertEqual(doc["spans"][1]["parent_span_id"], doc["spans"][0]["id"])
        self.assertEqual(doc["spans"][1]["error"], {"message": "synthetic"})
        self.assertEqual(doc["traces"][0]["status"], "failed")

    def test_span_context_captures_failure_and_propagates_original_exception(self):
        trace = Trace("scoped")
        error = RuntimeError("SECRET_MSG_91ac")
        with self.assertRaises(RuntimeError) as raised:
            with trace.span("step") as span:
                raise error
        self.assertIs(raised.exception, error)
        with trace.span("parent") as parent:
            with trace.span("child", parent=parent) as child:
                pass
        trace.finish("ok")
        snapshot = trace.snapshot()
        doc = json.loads(snapshot)
        self.assertEqual(doc["spans"][0]["status"], "failed")
        self.assertEqual(doc["spans"][0]["error"], {"type": "RuntimeError"})
        self.assertEqual(doc["spans"][2]["parent_span_id"], doc["spans"][1]["id"])
        self.assertIn("RuntimeError", snapshot.decode())
        self.assertNotIn("SECRET_MSG_91ac", snapshot.decode())

    def test_trace_context_fails_open_spans_and_snapshots_after_exception(self):
        error = LookupError("trace failure")
        trace = Trace("scoped trace")
        with self.assertRaises(LookupError) as raised:
            with trace:
                trace.span("open")
                raise error
        self.assertIs(raised.exception, error)
        doc = json.loads(trace.snapshot())
        self.assertEqual(doc["spans"][0]["status"], "failed")
        self.assertEqual(doc["spans"][0]["error"], {"type": "LookupError"})
        self.assertEqual(doc["traces"][0]["status"], "failed")
        self.assertEqual(doc["traces"][0]["error"], {"type": "LookupError"})

    def test_context_normal_exit_and_explicit_span_finish(self):
        trace = Trace("normal")
        with trace:
            with trace.span("explicit") as span:
                span.finish("failed", error={"safe": "payload"})
            with trace.span("normal"):
                pass
        doc = json.loads(trace.snapshot())
        self.assertEqual(doc["spans"][0]["error"], {"safe": "payload"})
        self.assertEqual(doc["spans"][0]["status"], "failed")
        self.assertEqual(doc["spans"][1]["status"], "ok")
        self.assertEqual(doc["traces"][0]["status"], "ok")

    def test_normal_trace_context_remains_strict_for_unfinished_spans(self):
        trace = Trace("forgotten")
        with self.assertRaisesRegex(ValueError, "^trace has unfinished spans$"):
            with trace:
                trace.span("unfinished")

    def test_send_includes_bounded_response_reason(self):
        cases = [
            (400, "bad request: trace name is too long: max 200\n", "400", "trace name is too long"),
            (409, "conflict: conflicting trace id: abc\n", "409", "abc"),
            (400, "x" * 300, "400", "x" * 200),
            (500, "", "500", "PocketTrace returned HTTP 500"),
        ]
        for status, body, status_text, reason in cases:
            with self.subTest(status=status, body_length=len(body)):
                class Handler(http.server.BaseHTTPRequestHandler):
                    def do_POST(self):
                        self.rfile.read(int(self.headers["Content-Length"]))
                        self.send_response(status)
                        self.end_headers()
                        self.wfile.write(body.encode())

                    def log_message(self, *_):
                        pass

                with http.server.HTTPServer(("127.0.0.1", 0), Handler) as server:
                    worker = threading.Thread(
                        target=server.serve_forever, kwargs={"poll_interval": 0.01}, daemon=True
                    )
                    worker.start()
                    try:
                        with self.assertRaises(SendError) as raised:
                            send(b"{}", port=server.server_port)
                        message = str(raised.exception)
                        self.assertIn(status_text, message)
                        self.assertIn(reason, message)
                        if status == 400 and len(body) == 300:
                            self.assertEqual(message.rsplit(": ", 1)[1], "x" * 200)
                        if status == 500:
                            self.assertEqual(message, "PocketTrace returned HTTP 500")
                    finally:
                        server.shutdown()
                        worker.join()

    def test_local_http_and_no_redirects(self):
        hits = []

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                hits.append((self.path, self.rfile.read(int(self.headers["Content-Length"]))))
                self.send_response(200 if len(hits) == 1 else 307)
                self.send_header("Location", "/must-not-follow")
                self.end_headers()

            def log_message(self, *_):
                pass

        with http.server.HTTPServer(("127.0.0.1", 0), Handler) as server:
            worker = threading.Thread(target=server.serve_forever, daemon=True)
            worker.start()
            port = server.server_port
            try:
                send(b"{}", port=port)
                with self.assertRaisesRegex(SendError, "307"):
                    send(b"{}", port=port)
                with self.assertRaises(ValueError):
                    send(b" " * (MAX_BYTES + 1), port=port)
                self.assertEqual(hits, [("/api/snapshots", b"{}")] * 2)
            finally:
                server.shutdown()
                worker.join()
        with self.assertRaisesRegex(SendError, "^PocketTrace request failed$"):
            send(b"{}", port=port)


if __name__ == "__main__":
    unittest.main()
