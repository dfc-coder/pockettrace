# PocketTrace SDKs

Four small SDKs for manual instrumentation: Python, TypeScript (Node.js), Go,
and Rust. These are **feedback candidates**, distributed from this source tree;
no registry packages are required. Match the source commit to the PocketTrace
binary when testing a candidate. See the [snapshot contract](../docs/CONTRACTS.md)
for the wire format and server-side limits.

## Run a first trace

Start `pockettrace serve` locally. Each example takes the port and a trace name,
records a trace with a nested failed span, sends it and prints the trace ID.
Open the local inspector, search for the name and inspect `demo.failed_step`.
Use `pockettrace export <trace-id>` from the collector's working directory to
export the execution tree; the full span payload is shown in the inspector.

| SDK | Toolchain | Run the example from the repository root |
| --- | --- | --- |
| Python | Python 3.11+ | `python sdk/python/demo.py 4319 example.python` |
| TypeScript | Node.js 22+, npm | `cd sdk/typescript`, then `npm ci --ignore-scripts`, `npm run build`, and `node demo.mjs 4319 example.typescript` |
| Go | Go 1.24+ | `cd sdk/go`, then `go run ./cmd/demo 4319 example.go` |
| Rust | Rust 1.99+ | `cargo run --locked --manifest-path sdk/rust/Cargo.toml --example demo -- 4319 example.rust` |

## Capture Python function calls

Python's explicit SDK works on Python 3.11+, but automatic function capture requires Python 3.12+ (`sys.monitoring`). Install this checkout, then run an unmodified script or wrap a known entry point:

```sh
python -m pockettrace_capture --lines --out run.json app.py
pockettrace validate run.json
pockettrace ingest run.json
```

```python
from pockettrace_capture import capture
with capture("checkout", app="shop", out="run.json"):
    checkout()
```

Capture records function arguments and returns, which may contain secrets. Name and credential-pattern redaction is partial; positional `*args` and innocent-looking values may still expose secrets. Use `--no-values` to capture structure and timing only. `--lines` also sends selected function source out of the process; source redaction is partial. Use `--no-source` to keep line paths without source; the runner warns if `--no-source` appears without `--lines`. `capture(..., lines=True, source=False, max_line_events=100_000)` exposes the same controls in Python; `max_line_events` accepts a non-negative integer. Review snapshots before sharing.

## Use a local checkout from another project

- **Python:** `pip install /path/to/pockettrace/sdk/python`; import `Trace` and
  `send` from `pockettrace_sdk`. Automatic capture uses the same module and
  requires Python 3.12+.
- **TypeScript:** build `sdk/typescript` as above, then run
  `npm install /path/to/pockettrace/sdk/typescript` in the consuming application.
  Import `Trace` and `send` from `pockettrace-sdk`. This is a Node.js SDK, not a
  browser library.
- **Go:** add `require github.com/dfc-coder/pockettrace/sdk/go v0.0.0` and
  `replace github.com/dfc-coder/pockettrace/sdk/go => /path/to/pockettrace/sdk/go`
  to the application's `go.mod`. Import that module as `pockettrace`.
- **Rust:** use `pockettrace-sdk = { path = "/path/to/pockettrace/sdk/rust" }`
  in the application's `Cargo.toml`. Import `pockettrace_sdk`.

## Lifecycle and data safety

Create one trace per execution. Start and finish spans explicitly, pass a
parent handle for nested steps, and finish the children before the trace.
Timing uses the runtime's monotonic clock. A finished trace produces a v1
snapshot with stable IDs and serialized payload data. The SDKs do not capture
arguments, environment, stack traces, or logs automatically. Only attach
synthetic or sanitized JSON; the local inspector stores and shows raw data.
Each trace builder is intended for use by one owner at a time.

Sending is a separate call so a transport error need not mask an application
failure. Requests use only `127.0.0.1:<port>` (default service port `4319`), no
proxy, redirect, background delivery or automatic retry. The SDKs reject bodies
larger than 1 MiB before sending. The collector remains the authority for field
limits, span relationships and snapshot validation. HTTP `200` means the
snapshot was accepted; a timeout may mean the commit succeeded but its response
was lost. Keep the same serialized bytes and IDs if you explicitly try again.
Sending the same IDs with changed contents is a conflict, not an update. A
validation rejection returns HTTP `400`; changed contents for an existing ID
return `409`. SDK send errors include the bounded server reason for these
responses; transport failures keep their generic error.

## Scoped failure capture

Python scopes finish spans and traces automatically. On failure, SDK records
only exception type name, never message, arguments, or traceback. Attach details
by calling `finish` yourself with a sanitized payload before block ends.

```python
from pockettrace_sdk import Trace, send

trace = Trace("scoped.python")
try:
    with trace:
        with trace.span("work"):
            raise RuntimeError("example failure")
finally:
    # Snapshot works after exception exit; send stays explicit.
    send(trace.snapshot(), port=4795)
```

TypeScript `withSpan` and `run` always return promises, including sync
callbacks. Use `try/finally` to send a failed run even when its exception escapes:

```js
import { Trace, send } from "pockettrace-sdk";

const trace = new Trace("scoped.typescript");
try {
  await trace.run(async t => {
    await t.withSpan("work", async id => {
      t.finishSpan(id, "failed", { error: { reason: "sanitized" } });
      throw new Error("example failure");
    });
  });
} finally {
  await send(trace.snapshot(), 4795);
}
```

Automatic failures record only exception type name. Attach details by calling
`finishSpan(id, "failed", { error: sanitizedPayload })` before the callback ends.
For Go, defer a finish so errors still close the span:

```go
span, _ := trace.Span("work", nil)
defer func() {
    if err != nil {
        _ = span.Finish(pockettrace.Failed, pockettrace.Payload{Error: sanitizedPayload})
    } else {
        _ = span.Finish(pockettrace.OK, pockettrace.Payload{})
    }
}()
```

Rust callers should return `Result` and finish the span on both paths:

```rust
let result = do_work();
match &result {
    Ok(_) => trace.finish_span(span, Status::Ok, Payload::default())?,
    Err(_) => trace.finish_span(span, Status::Failed, Payload {
        error: Some(serde_json::json!({"reason": "sanitized"})),
        ..Default::default()
    })?,
}
result?;
```

For feedback, include the SDK language and versions, your OS, and a safe
example. Do not attach unreviewed payloads, snapshots, or SQLite files; see
[safe sharing](../docs/SAFE_SHARING.md).
