"""Build a trace in memory and explicitly send it to PocketTrace on loopback."""

from http.client import HTTPConnection, HTTPException
import json
import unicodedata
from time import monotonic_ns
from uuid import uuid4

DEFAULT_PORT = 4319
MAX_BYTES = 1024 * 1024
_FIELDS = frozenset(("input", "output", "attributes", "error"))


class SendError(Exception):
    """The collector could not confirm an import."""


def _json(value):
    try:
        return json.dumps(value, ensure_ascii=False, allow_nan=False, separators=(",", ":")).encode("utf-8")
    except (TypeError, ValueError, RecursionError):
        raise ValueError("value is not serializable as UTF-8 JSON") from None


class _Run:
    def __init__(self, name):
        self._started = monotonic_ns()
        self._fields = {"id": uuid4().hex, "name": name}
        self._finished = None

    def finish(self, status, **payload):
        if self._finished is not None:
            raise ValueError("run is already finished")
        if status not in ("ok", "failed"):
            raise ValueError("status must be ok or failed")
        if payload.keys() - _FIELDS:
            raise ValueError("unsupported payload field")
        # Encode at finish time: later mutations of the caller's data cannot change a replay.
        self._finished = _json(self._fields | payload | {
            "status": status,
            "duration_ms": (monotonic_ns() - self._started) // 1_000_000,
        })


class Span(_Run):
    def __init__(self, name, trace, parent):
        super().__init__(name)
        self._fields["trace_id"] = trace.id
        if parent is not None:
            self._fields["parent_span_id"] = parent._fields["id"]

    def __enter__(self):
        return self

    def __exit__(self, exc_type, exc, tb):
        if self._finished is None:
            if exc_type is None:
                self.finish("ok")
            else:
                self.finish("failed", error={"type": exc_type.__name__})
        return None


class Trace(_Run):
    def __init__(self, name, *, app=""):
        super().__init__(name)
        self._fields["app"] = app
        self._spans = []

    @property
    def id(self):
        return self._fields["id"]

    def __enter__(self):
        return self

    def __exit__(self, exc_type, exc, tb):
        if exc_type is not None:
            for span in self._spans:
                if span._finished is None:
                    span.finish("failed", error={"type": exc_type.__name__})
            if self._finished is None:
                _Run.finish(self, "failed", error={"type": exc_type.__name__})
        elif self._finished is None:
            self.finish("ok")
        return None

    def span(self, name, *, parent=None):
        if self._finished is not None:
            raise ValueError("trace is already finished")
        if parent is not None and (
            not isinstance(parent, Span) or parent._fields["trace_id"] != self.id or parent._finished is not None
        ):
            raise ValueError("parent must be an open span of this trace")
        span = Span(name, self, parent)
        self._spans.append(span)
        return span

    def finish(self, status, **payload):
        if any(span._finished is None for span in self._spans):
            raise ValueError("trace has unfinished spans")
        super().finish(status, **payload)

    def snapshot(self):
        if self._finished is None:
            raise ValueError("finish the trace before creating a snapshot")
        parts = [span._finished for span in self._spans]
        size = len(self._finished) + sum(map(len, parts)) + len(parts)
        if size > MAX_BYTES:
            raise ValueError("snapshot exceeds the 1 MiB limit")
        body = b'{"schema_version":1,"traces":[' + self._finished + b'],"spans":[' + b','.join(parts) + b']}'
        if len(body) > MAX_BYTES:
            raise ValueError("snapshot exceeds the 1 MiB limit")
        return body


def send(snapshot, *, port=DEFAULT_PORT):
    """Send serialized snapshot bytes; do not follow redirects, proxy or retry."""
    if type(port) is not int or not 1 <= port <= 65535:
        raise ValueError("invalid PocketTrace port")
    if not isinstance(snapshot, bytes):
        raise TypeError("snapshot must be bytes")
    if len(snapshot) > MAX_BYTES:
        raise ValueError("snapshot exceeds the 1 MiB limit")
    conn = HTTPConnection("127.0.0.1", port, timeout=2)
    try:
        conn.request("POST", "/api/snapshots", body=snapshot, headers={
            "Content-Type": "application/json", "Content-Length": str(len(snapshot)),
            "Connection": "close",
        })
        response = conn.getresponse()
        status = response.status
        response_body = response.read(512) if status != 200 else b""
    except (OSError, HTTPException):
        raise SendError("PocketTrace request failed") from None
    finally:
        conn.close()
    if status != 200:
        reason = "".join(
            " " if unicodedata.category(char) == "Cc" else char
            for char in response_body.decode("utf-8", errors="replace")
        ).strip()[:200]
        message = f"PocketTrace returned HTTP {status}"
        raise SendError(f"{message}: {reason}" if reason else message)
