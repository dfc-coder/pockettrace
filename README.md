# PocketTrace

PocketTrace is a local-first trace inspector for debugging application runs.
It stores trace snapshots in SQLite, serves a small local UI, and accepts
validated snapshots over a bounded local HTTP server.

PocketTrace follows an OWASP-informed local security baseline: bounded request
handling, strict snapshot validation, generic HTTP error responses, restrictive
security headers, and dependency auditing before release. It is not a formally
certified OWASP-compliant product.

## What it is

- Local Rust CLI and HTTP server.
- SQLite/WAL-backed trace snapshot storage.
- Minimal HTML trace viewer.
- Generic trace/span payload inspection with `input`, `output`, `attributes`, and `error`.

## What it is not

- Not cloud-hosted.
- Not multi-user.
- No auth, RBAC, projects, workspaces, dashboards, or frontend framework.
- No OpenTelemetry compatibility claim.
- No LangSmith/Langfuse parity claim.
- Not intended for public internet exposure.

## Commands

```bash
pockettrace import examples/traces.json
pockettrace list
pockettrace show trace_bash_rename
pockettrace serve
```

The server binds to `127.0.0.1:4319` by default.

```bash
curl -i -X POST http://127.0.0.1:4319/api/snapshots \
  -H 'Host: 127.0.0.1:4319' \
  -H 'Content-Type: application/json' \
  --data-binary @examples/traces.json
```

## Snapshot contract

The public ingestion shape is exactly:

```json
{
  "traces": [],
  "spans": []
}
```

Trace fields:

```json
{
  "id": "trace_id",
  "name": "run name",
  "duration_ms": 123,
  "status": "ok",
  "input": {},
  "output": {},
  "attributes": {},
  "error": {}
}
```

Span fields:

```json
{
  "id": "span_id",
  "trace_id": "trace_id",
  "parent_span_id": null,
  "name": "step name",
  "duration_ms": 12,
  "status": "ok",
  "input": {},
  "output": {},
  "attributes": {},
  "error": {}
}
```

Payload fields are optional JSON values. Root spans use `parent_span_id: null`.
`parent_span_id: ""` is rejected.

Validation rejects:

- duplicate trace ids;
- duplicate span ids;
- missing `trace_id` references;
- missing `parent_span_id` references;
- parent spans from another trace;
- oversized ids, names, statuses, payload fields, or snapshots.

No LLM-specific fields exist in the Rust core model.

## Limits

Current limits are intentionally small and local-first:

| Limit | Value |
| --- | ---: |
| Max HTTP body | 1 MiB |
| Max HTTP headers | 16 KiB |
| Max path length | 2048 bytes |
| Max traces per snapshot | 100 |
| Max spans per snapshot | 5000 |
| Max id length | 200 bytes |
| Max name length | 200 bytes |
| Max status length | 50 bytes |
| Max payload field | 100 KiB serialized JSON |
| Worker count | 8 |
| Queue capacity | 64 |
| Socket read/write timeout | 5 seconds |
| SQLite busy timeout | 5000 ms |

## HTTP API

Routes:

- `GET /` — list traces as HTML.
- `GET /traces/<trace_id>` — render one trace as HTML.
- `POST /api/snapshots` — ingest one snapshot JSON document.

`POST /api/snapshots` accepts only:

- `application/json`
- `application/json; charset=utf-8`

Malformed requests, malformed JSON, invalid snapshot data, invalid Host/Origin,
and oversized bodies/headers return controlled generic HTTP errors. Internal
errors return a generic body; details are logged server-side.

## Local security model

PocketTrace is local-first. The default server listens only on loopback:

```text
127.0.0.1:4319
```

The HTTP boundary enforces:

- Host allowlist: `localhost:4319`, `127.0.0.1:4319`.
- Origin allowlist when `Origin` is present: `http://localhost:4319`, `http://127.0.0.1:4319`.
- Missing `Origin` is allowed for CLI, curl, and Node clients.
- Request/header/body/path limits.
- Strict request-line/header/Content-Length parsing.
- Bounded worker pool with fail-closed `503 Service Unavailable` on saturation.
- Generic client-facing error bodies.

HTML responses include:

- `Content-Type: text/html; charset=utf-8`
- `X-Content-Type-Options: nosniff`
- `Referrer-Policy: no-referrer`
- `Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'`

Trace ids, names, statuses, span names, payload JSON, and errors are escaped
before rendering. There are no external scripts, inline JavaScript, or remote
assets.

## Persistence

PocketTrace stores data in `.pockettrace/pockettrace.db`.

SQLite is configured with:

```sql
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA busy_timeout = 5000;
```

Snapshot imports are atomic: either the whole snapshot commits, or none of it
does. `list` and `show` open an existing DB and do not initialize storage.
`import` and HTTP ingest create/init the DB if needed.

## Dependencies

Runtime dependencies are intentionally small:

- `anyhow` for CLI/application errors.
- `serde` and `serde_json` for JSON.
- `rusqlite` with bundled SQLite for local persistence.

Run dependency checks before release:

```bash
cargo audit
```

If `cargo-deny` is adopted:

```bash
cargo deny check
```

## Release checks

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo test --release
cargo audit
```

Release is blocked if any command fails or if `cargo audit` is unavailable and
no equivalent vulnerability report is attached.

## SDK status

The JavaScript files under `examples/javascript/` are example instrumentation
clients, not a published npm SDK contract yet.

## Known limitations

- Local-only HTTP server.
- No auth or multi-user isolation.
- No lifecycle/events API.
- No OpenTelemetry bridge.
- No filtering/search UI.
- CLI file import reads the input file before JSON parsing; use the HTTP body
  limit for hostile/untrusted producers.

## Roadmap

- Keep hardening parser and validation regression tests.
- Document release evidence in CI.
- Promote the JS example to an npm package only when the API contract is stable.
- Add lifecycle/events only when real running-trace visibility is needed.
