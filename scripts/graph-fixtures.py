#!/usr/bin/env python3
"""Write graph test fixtures as snapshot files into a directory (default /tmp/pt-graph)."""
import json, os, random, sys

out = sys.argv[1] if len(sys.argv) > 1 else "/tmp/pt-graph"
os.makedirs(out, exist_ok=True)


def snap(name, trace_status, spans, **extra):
    trace = {"id": name, "app": "demo", "name": extra.pop("title", name),
             "duration_ms": 4200, "status": trace_status}
    trace.update(extra)
    for i, s in enumerate(spans):
        s["id"] = f"{name}_s{i}"
        s["trace_id"] = name
        s.setdefault("duration_ms", 10)
        s.setdefault("status", "ok")
    path = os.path.join(out, name + ".json")
    json.dump({"schema_version": 1, "traces": [trace], "spans": spans}, open(path, "w"))


def span(name, parent=None, **kw):
    d = {"name": name, "parent_span_id": parent}
    d.update(kw)
    return d


# 30 spans, two failures, one failure chain
sp = [span("plan_request", None, duration_ms=120, input={"goal": "refund order 8123"})]
for i in range(1, 30):
    sp.append(span(f"step_{i:02d}", f"trace30_s{random.Random(i).randrange(max(0, i - 4), i)}",
                   duration_ms=random.Random(i * 7).randrange(5, 900)))
sp[12]["status"] = "failed"; sp[12]["error"] = {"kind": "timeout", "message": "upstream took 30s"}
sp[13]["parent_span_id"] = "trace30_s12"
sp[13]["status"] = "failed"; sp[13]["error"] = {"kind": "io", "message": "permission denied"}
sp[13]["input"] = {"path": "cache/users/42.json"}
sp[24]["status"] = "error"; sp[24]["error"] = {"message": "model refused"}
snap("trace30", "failed", sp, title="agent.refund-order")

# 2,000 spans, 1,000 failed
rng = random.Random(1)
sp = [span("root")]
for i in range(1, 2000):
    sp.append(span(f"op_{i}", f"trace2000_s{rng.randrange(max(0, i - 40), i)}", status="failed" if i % 2 else "ok"))
snap("trace2000", "failed", sp)

# depth 128 chain
sp = [span("level_0")] + [span(f"level_{i}", f"trace128_s{i - 1}") for i in range(1, 128)]
snap("trace128", "ok", sp)

# empty
snap("traceempty", "ok", [])

# Payload viewport and scroll fixture: tiny detail plus maximum valid JSON field.
large_input = "x" * (100 * 1024 - 2)  # JSON quotes bring serialized value to exactly 100 KiB.
sp = [span("payload_parent", None, input="tiny"),
      span("payload_child", None, input=large_input),
      span("payload_branch", None),
      span("payload_branch_child", "tracepayload_s2")]
snap("tracepayload", "ok", sp, title="payload fixture")

# hostile names
sp = [span("</script><img src=x onerror=alert(1)>"), span("rtl\u202eevil\x1b[31m", "traceevil_s0"),
      span("<b>x</b>", "traceevil_s0", input={"s": "<b>x</b> \u2028 \u2029 & <"})]
snap("traceevil", "ok", sp, title="</script><svg onload=alert(1)>")
print(sorted(os.listdir(out)))
