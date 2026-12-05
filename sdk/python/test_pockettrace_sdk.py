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
        with self.assertRaises(SendError):
            send(b"{}", port=port)


if __name__ == "__main__":
    unittest.main()
