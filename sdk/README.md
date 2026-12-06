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

## Use a local checkout from another project

- **Python:** `pip install /path/to/pockettrace/sdk/python`; import `Trace` and
  `send` from `pockettrace_sdk`.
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

For feedback, include the SDK language and versions, your OS, and a safe
example. Do not attach unreviewed payloads, snapshots, or SQLite files; see
[safe sharing](../docs/SAFE_SHARING.md).
