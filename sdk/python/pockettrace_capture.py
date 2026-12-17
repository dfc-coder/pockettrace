"""Capture calls to local Python functions as PocketTrace spans."""

import argparse
import hashlib
import json
import math
import os
import runpy
import sys
import sysconfig
import threading
from contextlib import contextmanager
from datetime import date, datetime, time as datetime_time, timedelta
from decimal import Decimal
from enum import Enum
from itertools import islice
from pathlib import Path
from uuid import UUID
import linecache
import tempfile

from pockettrace_sdk import Trace, send

# Keep synchronized with src/export/markdown.rs: SENSITIVE_KEYS and SENSITIVE_EXACT_KEYS.
_SENSITIVE_KEYS = (
    "password", "passwd", "pwd", "token", "secret", "apikey", "authorization",
    "cookie", "email", "bearer", "credential", "privatekey", "session", "jwt",
    "passphrase", "accesskey",
)
_SENSITIVE_EXACT_KEYS = ("auth", "xauth", "ssn")
_MAX_DEPTH = 4
_MAX_ITEMS = 20
_MAX_STRING = 256
_FIELD_BYTES = 16 * 1024
_MAX_REDACTION_SCAN = 64 * 1024
_TYPE_BASES = type.__dict__["__bases__"]
_TYPE_NAME = type.__dict__["__name__"]
_TYPE_MODULE = type.__dict__["__module__"]
_TYPE_QUALNAME = type.__dict__["__qualname__"]


def is_sensitive_name(name):
    normalized = name.lower().replace("-", "").replace("_", "").replace(" ", "")
    return normalized in _SENSITIVE_EXACT_KEYS or any(key in normalized for key in _SENSITIVE_KEYS)


def is_sensitive_value(value):
    """Check credential patterns in a bounded prefix of a string value."""
    lower = value[:_MAX_REDACTION_SCAN].lower()
    if "bearer " in lower or "authorization:" in lower:
        return True
    for url_part in lower.split("://")[1:]:
        authority = url_part.split("/", 1)[0].split("?", 1)[0].split("#", 1)[0]
        if "@" in authority:
            return True
    return False


def _type_name(value):
    cls = type(value)
    module = _TYPE_MODULE.__get__(cls)
    name = _TYPE_QUALNAME.__get__(cls)
    if type(module) is not str:
        module = "?"
    if type(name) is not str:
        name = "?"
    return module + "." + name


def _exception_name(cls):
    name = _TYPE_NAME.__get__(cls)
    return name if type(name) is str else "Exception"


def _is_enum_type(cls):
    pending = [cls]
    seen = set()
    while pending:
        current = pending.pop()
        if current is Enum:
            return True
        identity = id(current)
        if identity in seen:
            continue
        seen.add(identity)
        pending.extend(_TYPE_BASES.__get__(current))
    return False


def _safe_text(value):
    return value.encode("utf-8", "replace").decode("utf-8")


def _is_container(value):
    kind = type(value)
    return kind is list or kind is tuple or kind is dict


def _estimated_size(value, depth=0):
    """Estimate encoded leaves while inspecting only bounded exact-builtin containers."""
    kind = type(value)
    if kind is str:
        return len(value) + 2 if len(value) <= _MAX_STRING else _MAX_STRING + 40
    if value is None or kind is bool or kind is int or kind is float:
        return 20
    if kind is list or kind is tuple:
        if depth >= _MAX_DEPTH:
            return 20
        total = len(value)
        return sum(_estimated_size(item, depth + 1) for item in islice(value, _MAX_ITEMS)) + (16 if total > _MAX_ITEMS else 0)
    if kind is dict:
        if depth >= _MAX_DEPTH:
            return 20
        try:
            pairs = list(islice(dict.items(value), _MAX_ITEMS))
        except RuntimeError:
            return 128
        size = sum(_estimated_size(key, depth + 1) + _estimated_size(item, depth + 1)
                   for key, item in pairs)
        return size + (16 if len(value) > _MAX_ITEMS else 0)
    return 48


def _encode_value(value, state, depth=0, name=None, key=False):
    if name is not None and is_sensitive_name(name):
        return {"$pt": "redacted"}
    kind = type(value)
    if kind is str:
        safe = _safe_text(value)
        if not key and is_sensitive_value(safe):
            return {"$pt": "redacted"}
        return safe if len(safe) <= _MAX_STRING else {"$pt": "str", "head": safe[:_MAX_STRING], "len": len(safe)}
    if value is None or kind is bool:
        return value
    if kind is int:
        if -(2**53 - 1) <= value <= 2**53 - 1:
            return value
        text = str(value) if -10**40 < value < 10**40 else None
        return {"$pt": "obj", "type": _type_name(value), **({"text": text} if text is not None else {})}
    if kind is float:
        return value if math.isfinite(value) else {"$pt": "obj", "type": _type_name(value), "text": str(value)}
    if kind is list or kind is tuple:
        if depth >= _MAX_DEPTH:
            return {"$pt": "depth"}
        result = []
        total = len(value)
        count = min(total, _MAX_ITEMS)
        for index, child in enumerate(islice(value, count)):
            if state[0] + _estimated_size(child, depth + 1) > state[1]:
                result.append({"$pt": "more", "n": total - index})
                break
            encoded = _encode_value(child, state, depth + 1)
            result.append(encoded)
            if not _is_container(child):
                state[0] += _estimated_size(encoded, depth + 1)
        else:
            if total > count:
                result.append({"$pt": "more", "n": total - count})
        return result
    if kind is dict:
        if depth >= _MAX_DEPTH:
            return {"$pt": "depth"}
        total = len(value)
        try:
            pairs = list(islice(dict.items(value), min(total, _MAX_ITEMS)))
        except RuntimeError:
            return {"$pt": "more", "n": 1}
        plain = total <= _MAX_ITEMS and all(
            type(raw_key) is str and raw_key != "$pt" and len(raw_key) <= _MAX_STRING
            for raw_key, _ in pairs
        )
        if plain:
            output = {}
            for index, (raw_key, child) in enumerate(pairs):
                safe_key = _safe_text(raw_key)
                key_size = _estimated_size(safe_key, depth + 1)
                if state[0] + key_size + _estimated_size(child, depth + 1) > state[1]:
                    return {"$pt": "map", "items": list(output.items()), "more": total - index}
                state[0] += key_size
                encoded = _encode_value(child, state, depth + 1, safe_key)
                output[safe_key] = encoded
                if not _is_container(child):
                    state[0] += _estimated_size(encoded, depth + 1)
            return output
        items = []
        for raw_key, child in pairs[:_MAX_ITEMS]:
            required = _estimated_size(raw_key, depth + 1) + _estimated_size(child, depth + 1)
            if state[0] + required > state[1]:
                break
            encoded_key = _encode_value(raw_key, state, depth + 1, key=True)
            encoded_value = _encode_value(child, state, depth + 1,
                                          raw_key if type(raw_key) is str else None)
            if not _is_container(raw_key):
                state[0] += _estimated_size(encoded_key, depth + 1)
            if not _is_container(child):
                state[0] += _estimated_size(encoded_value, depth + 1)
            items.append([encoded_key, encoded_value])
        tag = {"$pt": "map", "items": items}
        omitted = total - len(items)
        if omitted:
            tag["more"] = omitted
        return tag
    if kind is set or kind is frozenset or kind is bytes:
        size = (frozenset.__len__(value) if kind is frozenset else
                set.__len__(value) if kind is set else bytes.__len__(value))
        return {"$pt": "obj", "type": _type_name(value), "len": size}
    if kind is Decimal or kind is datetime or kind is date or kind is datetime_time or kind is timedelta or kind is UUID:
        return {"$pt": "obj", "type": _type_name(value), "text": _safe_text(str(value)[:_MAX_STRING])}
    if _is_enum_type(kind):
        member_name = Enum.__getattribute__(value, "_name_")
        return {"$pt": "obj", "type": _type_name(value), "text": _safe_text(member_name)}
    return {"$pt": "obj", "type": _type_name(value)}


def _encoded_size(value):
    return len(json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode("utf-8"))


def _truncate_encoded(value, limit):
    kind = type(value)
    if kind is list:
        items = list(value)
        omitted = 0
        if items and type(items[-1]) is dict and items[-1].get("$pt") == "more":
            omitted = items.pop()["n"]
        while items:
            candidate = items + [{"$pt": "more", "n": omitted + 1}]
            if _encoded_size(candidate) <= limit:
                return candidate
            items.pop()
            omitted += 1
        candidate = [{"$pt": "more", "n": omitted or 1}]
        return candidate if _encoded_size(candidate) <= limit else {"$pt": "more", "n": 1}
    if kind is dict:
        if value.get("$pt") == "map" and type(value.get("items")) is list:
            items = list(value["items"])
            omitted = value.get("more", 0)
        elif "$pt" not in value:
            items = list(value.items())
            omitted = 0
        else:
            return {"$pt": "more", "n": 1}
        while True:
            candidate = {"$pt": "map", "items": items}
            if omitted:
                candidate["more"] = omitted
            if _encoded_size(candidate) <= limit:
                return candidate
            if not items:
                break
            items.pop()
            omitted += 1
        return {"$pt": "more", "n": omitted or 1}
    return {"$pt": "more", "n": 1}


def encode_value(value, *, max_bytes=_FIELD_BYTES):
    """Encode values without invoking methods on application-owned objects."""
    limit = min(_FIELD_BYTES, max(0, max_bytes))
    state = [0, limit]
    result = _encode_value(value, state)
    if state[0] > limit:
        result = _truncate_encoded(result, limit)
    result_kind = type(result)
    if result_kind is str or result_kind is int or result_kind is float or result_kind is bool or result is None:
        return result
    if _encoded_size(result) > limit:
        result = _truncate_encoded(result, limit)
    return result


def _cut_name(value, limit=200):
    encoded = value.encode("utf-8")
    return encoded[:limit].decode("utf-8", "ignore")


class _CodeInfo:
    __slots__ = ("selected", "fn", "file", "line", "fp", "parameters", "redact_output", "name", "attributes")

    def __init__(self, selected, fn="", file="", line=0, fp=None, parameters=(), redact_output=False):
        self.selected = selected
        self.fn = fn
        self.file = file
        self.line = line
        self.fp = fp
        self.parameters = parameters
        self.redact_output = redact_output
        self.name = _cut_name(fn)
        self.attributes = {"pt": {"v": 1, "kind": "function", "fn": fn, "file": file, "line": line, "fp": fp}}


def _module_matches(module, prefixes):
    return any(module == prefix or module.startswith(prefix + ".") for prefix in prefixes)


def _is_selected_file(path, root, capture_path, stdlib):
    if not path or path == capture_path:
        return False
    if any(part in ("site-packages", "dist-packages") for part in Path(path).parts):
        return False
    if any(prefix and path.startswith(prefix + os.sep) for prefix in stdlib):
        return False
    try:
        return os.path.commonpath((root, path)) == root
    except ValueError:
        return False


class _Session:
    def __init__(self, trace, root, include, exclude, max_calls, values, port, out, monitoring, tool_id):
        self.trace = trace
        self.root = root
        self.include = include
        self.exclude = exclude
        self.max_calls = max_calls
        self.values = values
        self.port = port
        self.out = out
        self.monitoring = monitoring
        self.tool_id = tool_id
        self.owner_thread = threading.get_ident()
        self.stdlib = tuple(os.path.realpath(sysconfig.get_paths().get(key, "")) for key in ("stdlib", "platstdlib"))
        self.capture_path = os.path.realpath(__file__)
        self.cache = {}
        self.stack = []
        self.recorded = 0
        self.byte_count = 0
        self.reserved = 0
        self.dropped = {"max_calls": 0, "bytes": 0, "depth": 0}
        self.error_type = None
        self.output_limits = {}
        self.closed = False

    def _code_info(self, code, frame):
        info = self.cache.get(code)
        if info is not None:
            return info
        filename = code.co_filename
        path = os.path.realpath(filename) if filename and not filename.startswith("<") else ""
        if not code.co_flags & 1 or code.co_name.startswith("<"):
            info = _CodeInfo(False)
        elif code.co_flags & (0x20 | 0x80 | 0x200):
            info = _CodeInfo(False)
        elif not _is_selected_file(path, self.root, self.capture_path, self.stdlib):
            info = _CodeInfo(False)
        else:
            module = frame.f_globals.get("__name__", "")
            if type(module) is not str:
                module = ""
            if self.include and not _module_matches(module, self.include):
                info = _CodeInfo(False)
            elif _module_matches(module, self.exclude):
                info = _CodeInfo(False)
            else:
                fn = f"{module or '<unknown>'}:{code.co_qualname}"
                file = os.path.relpath(path, self.root).replace(os.sep, "/")
                lines = linecache.getlines(filename)
                line_end = max((line for _, _, line in code.co_lines() if line is not None), default=code.co_firstlineno)
                source = "".join(lines[code.co_firstlineno - 1:line_end])
                fp = hashlib.sha256(source.encode("utf-8", "replace")).hexdigest()[:16] if source else None
                arg_count = code.co_argcount + code.co_kwonlyargcount
                if code.co_flags & 4:
                    arg_count += 1
                if code.co_flags & 8:
                    arg_count += 1
                params = []
                for index, parameter in enumerate(code.co_varnames[:arg_count]):
                    if index == 0 and parameter in ("self", "cls"):
                        continue
                    params.append((parameter, is_sensitive_name(parameter)))
                info = _CodeInfo(True, fn, file, code.co_firstlineno, fp, tuple(params), is_sensitive_name(code.co_name))
        self.cache[code] = info
        return info

    def start(self, code, offset):
        if threading.get_ident() != self.owner_thread:
            return None
        try:
            frame = sys._getframe(1)
            info = self._code_info(code, frame)
            if not info.selected:
                return self.monitoring.DISABLE
            parent_entry = self.stack[-1] if self.stack else None
            parent = parent_entry[1] if parent_entry is not None else None
            parent_depth = parent_entry[3] if parent_entry is not None else 0
            if parent_entry is not None and parent is None:
                reason = parent_entry[4]
                self.dropped[reason] += 1
                self.stack.append((code, None, parent_entry[2], parent_depth, reason))
                return None
            if self.recorded >= self.max_calls:
                self.dropped["max_calls"] += 1
                self.stack.append((code, None, parent, parent_depth, "max_calls"))
                return None
            if parent_depth >= 100:
                self.dropped["depth"] += 1
                self.stack.append((code, None, parent, parent_depth, "depth"))
                return None
            reserve = 8000
            if self.byte_count + self.reserved + reserve > 950000:
                self.dropped["bytes"] += 1
                self.stack.append((code, None, parent, parent_depth, "bytes"))
                return None
            span = self.trace.span(info.name, parent=parent)
            span._fields["attributes"] = info.attributes
            self.recorded += 1
            self.reserved += reserve
            self.stack.append((code, span, parent, parent_depth + 1, None))
            if self.values:
                locals_map = frame.f_locals
                args = {}
                for parameter, sensitive in info.parameters:
                    if parameter in locals_map:
                        args[parameter] = ({"$pt": "redacted"} if sensitive
                                           else locals_map[parameter])
                span._fields["input"] = {"args": encode_value(args, max_bytes=7000)}
                self.output_limits[span._fields["id"]] = max(0, 7000 - _estimated_size(span._fields["input"]))
            return None
        except BaseException as error:
            self.stop(error)
            return self.monitoring.DISABLE

    def finish(self, code, status, value=None, error=None):
        if threading.get_ident() != self.owner_thread:
            return None
        try:
            if not self.stack:
                return None
            if self.stack[-1][0] is not code:
                info = self.cache.get(code)
                if info is None or not info.selected:
                    return None
                raise RuntimeError("capture stack mismatch")
            entry = self.stack.pop()
            span = entry[1]
            if span is None:
                return None
            try:
                fields = {}
                if status == "failed":
                    fields["error"] = {"type": _exception_name(error)}
                elif self.values:
                    fields["output"] = ({"$pt": "redacted"} if self.cache[code].redact_output else
                                         encode_value(value, max_bytes=self.output_limits.pop(span._fields["id"], 7000)))
                span.finish(status, **fields)
            except BaseException as failure:
                self.stop(failure)
                if span._finished is None:
                    try:
                        span._fields.pop("input", None)
                        span.finish(status)
                    except BaseException as fallback_error:
                        self.stop(fallback_error)
            if span._finished is not None:
                self.reserved = max(0, self.reserved - 8000)
                self.byte_count += len(span._finished)
            return None
        except BaseException as failure:
            self.stop(failure)
            return self.monitoring.DISABLE

    def returned(self, code, offset, value):
        if threading.get_ident() != self.owner_thread:
            return None
        info = self.cache.get(code)
        if info is not None and not info.selected:
            return self.monitoring.DISABLE
        return self.finish(code, "ok", value=value)

    def unwound(self, code, offset, error):
        if threading.get_ident() != self.owner_thread:
            return None
        info = self.cache.get(code)
        if info is None or not info.selected:
            return None
        return self.finish(code, "failed", error=type(error))

    def stop(self, error):
        if self.error_type is not None:
            return
        self.error_type = _exception_name(type(error))
        print(f"PocketTrace capture failed: {self.error_type}", file=sys.stderr)
        try:
            self.monitoring.set_events(self.tool_id, 0)
        except BaseException:
            pass

    def _write_file(self, snapshot):
        target = os.path.abspath(os.fspath(self.out))
        directory = os.path.dirname(target)
        fd, temporary = tempfile.mkstemp(prefix=".pockettrace-", dir=directory)
        try:
            with os.fdopen(fd, "wb") as stream:
                stream.write(snapshot)
            os.replace(temporary, target)
        except BaseException:
            try:
                os.unlink(temporary)
            except OSError:
                pass
            raise

    def close(self, status):
        if self.closed:
            return
        self.closed = True
        try:
            self.monitoring.set_events(self.tool_id, 0)
            self.stack.clear()
            for span in self.trace._spans:
                if span._finished is not None:
                    continue
                try:
                    span.finish("failed", error={"type": "CaptureEnded"})
                except BaseException as failure:
                    self.stop(failure)
                    span._fields.pop("input", None)
                    span._fields.pop("output", None)
                    try:
                        span.finish("failed", error={"type": "CaptureEnded"})
                    except BaseException as fallback_error:
                        self.stop(fallback_error)
            pt = {"v": 1, "lang": "python", "runtime": sys.version.split()[0]}
            dropped = {key: count for key, count in self.dropped.items() if count}
            if dropped:
                pt["dropped"] = dropped
            if self.error_type:
                pt["error"] = self.error_type
            self.trace.finish(status, attributes={"pt": pt})
            snapshot = self.trace.snapshot()
            if self.out is None:
                send(snapshot, port=self.port)
            else:
                self._write_file(snapshot)
        except BaseException as failure:
            self.stop(failure)


_has_session = False


@contextmanager
def _capture_context(name, *, app="", root=None, include=(), exclude=(), max_calls=2000,
                     values=True, port=4319, out=None):
    """Run one monitoring session and deliver its completed trace."""
    global _has_session
    if sys.version_info < (3, 12):
        raise RuntimeError("pockettrace capture requires Python 3.12 or newer")
    monitoring = sys.monitoring
    tool_id = next((candidate for candidate in (3, 4) if monitoring.get_tool(candidate) is None), None)
    if tool_id is None:
        raise RuntimeError("no free sys.monitoring tool id (3 or 4)")
    if _has_session:
        monitoring.restart_events()
    root_path = os.path.realpath(root or os.getcwd())
    trace = Trace(name, app=app)
    session = _Session(trace, root_path, tuple(include), tuple(exclude), max_calls, values,
                       port, out, monitoring, tool_id)
    events = monitoring.events
    monitoring.use_tool_id(tool_id, "pockettrace_capture")
    _has_session = True
    try:
        monitoring.register_callback(tool_id, events.PY_START, session.start)
        monitoring.register_callback(tool_id, events.PY_RETURN, session.returned)
        monitoring.register_callback(tool_id, events.PY_UNWIND, session.unwound)
        monitoring.set_events(tool_id, events.PY_START | events.PY_RETURN | events.PY_UNWIND)
        status = "failed"
        try:
            yield trace
            status = "ok"
        except SystemExit as error:
            status = "ok" if error.code is None or (type(error.code) is int and error.code == 0) else "failed"
            raise
        finally:
            session.close(status)
    finally:
        try:
            monitoring.set_events(tool_id, 0)
            monitoring.free_tool_id(tool_id)
        except BaseException as error:
            session.stop(error)


def capture(name, *, app="", root=None, include=(), exclude=(), max_calls=2000,
            values=True, port=4319, out=None):
    """Capture local Python function calls and deliver one trace on exit."""
    if type(max_calls) is not int or not 1 <= max_calls <= 5000:
        raise ValueError("max_calls must be an integer from 1 to 5000")
    if type(port) is not int or not 1 <= port <= 65535:
        raise ValueError("port must be an integer from 1 to 65535")
    if type(include) is str or type(exclude) is str:
        raise TypeError("include and exclude must be iterables of module prefixes, not strings")
    return _capture_context(name, app=app, root=root, include=include, exclude=exclude,
                            max_calls=max_calls, values=values, port=port, out=out)


def _cli_integer(low, high, label):
    def parse(value):
        try:
            number = int(value)
        except ValueError:
            raise argparse.ArgumentTypeError(f"{label} must be an integer from {low} to {high}") from None
        if not low <= number <= high:
            raise argparse.ArgumentTypeError(f"{label} must be an integer from {low} to {high}")
        return number
    return parse


def main(argv=None):
    parser = argparse.ArgumentParser(prog="python -m pockettrace_capture")
    parser.add_argument("--name")
    parser.add_argument("--app", default="")
    parser.add_argument("--root")
    parser.add_argument("--include", action="append", default=[])
    parser.add_argument("--exclude", action="append", default=[])
    parser.add_argument("--max-calls", type=_cli_integer(1, 5000, "--max-calls"), default=2000)
    parser.add_argument("--no-values", action="store_true")
    parser.add_argument("--port", type=_cli_integer(1, 65535, "--port"), default=4319)
    parser.add_argument("--out")
    parser.add_argument("script")
    parser.add_argument("args", nargs=argparse.REMAINDER)
    options = parser.parse_args(argv)
    if not os.path.isfile(options.script):
        print(f"pockettrace_capture: script file not found: {options.script}", file=sys.stderr)
        raise SystemExit(2)
    script = os.path.abspath(options.script)
    root = options.root or os.path.dirname(script)
    old_argv = sys.argv
    script_dir = os.path.dirname(script)
    path_was_empty = not sys.path
    old_path = sys.path[0] if sys.path else script_dir
    sys.argv = [options.script, *options.args]
    if sys.path:
        sys.path[0] = script_dir
    else:
        sys.path.insert(0, script_dir)
    trace = None
    try:
        with capture(options.name or os.path.basename(script), app=options.app, root=root,
                     include=options.include, exclude=options.exclude, max_calls=options.max_calls,
                     values=not options.no_values, port=options.port, out=options.out) as trace:
            runpy.run_path(options.script, run_name="__main__")
    finally:
        if trace is not None and not trace._spans:
            try:
                print(f"PocketTrace captured no functions under {os.path.realpath(root)}; check --root", file=sys.stderr)
            except BaseException:
                pass
        sys.argv = old_argv
        if path_was_empty:
            sys.path.clear()
        elif sys.path:
            sys.path[0] = old_path
        else:
            sys.path.append(old_path)


if __name__ == "__main__":
    main()
