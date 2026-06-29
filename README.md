# PocketTrace

PocketTrace is a local-first trace inspector for debugging application runs.
It stores trace snapshots in SQLite, serves a small local UI, and accepts
validated snapshots over a bounded local HTTP server.

PocketTrace follows an OWASP-informed local security baseline: bounded request
handling, strict snapshot validation, generic HTTP error responses, restrictive
security headers, and dependency auditing before release. It is not a formally
certified OWASP-compliant product.

## What it is

- Local Rust HTTP server with a small reactive UI.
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

## Running

```bash
pockettrace
# or
pockettrace serve
```

The server binds to `127.0.0.1:4319` by default. Stop it from the UI with the
`Stop server` button, or with:

```bash
curl -i -X POST http://127.0.0.1:4319/api/shutdown \
  -H 'Host: 127.0.0.1:4319' \
  -H 'Content-Length: 0'
```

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

- `GET /` — list traces as paginated HTML (`?page=N`, 50 traces per page).
- `GET /traces/<trace_id>` — render one full trace as HTML.
- `GET /partials/traces` — render the reactive paginated trace-list fragment.
- `GET /assets/app.css` — serve the local UI stylesheet.
- `GET /assets/app.js` — serve the local UI script.
- `GET /api/events` — stream local SSE trace-update events.
- `POST /api/snapshots` — ingest one snapshot JSON document.
- `POST /api/shutdown` — stop the local server.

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
- Origin allowlist when `Origin` is present: `http://localhost:4319`,
  `http://127.0.0.1:4319`.
- Missing `Origin` is allowed for curl and local instrumentation clients.
- Request/header/body/path limits.
- Strict request-line/header/Content-Length parsing.
- Bounded worker pool with fail-closed `503 Service Unavailable` on saturation.
- Generic client-facing error bodies.

HTML responses include:

- `Content-Type: text/html; charset=utf-8`
- `X-Content-Type-Options: nosniff`
- `Referrer-Policy: no-referrer`
- `Content-Security-Policy: default-src 'none'; script-src 'self';
  connect-src 'self'; style-src 'self'; frame-ancestors 'none'`

Trace ids, names, statuses, span names, payload JSON, and errors are escaped
before rendering. The reactive UI uses only local `/assets/app.css` and
`/assets/app.js` assets; there are no external scripts, inline JavaScript,
inline styles, or remote assets.

## Persistence

PocketTrace stores data in `.pockettrace/pockettrace.db`.

SQLite is configured with:

```sql
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA busy_timeout = 5000;
CREATE INDEX IF NOT EXISTS spans_trace_id_idx ON spans(trace_id);
```

Snapshot imports are atomic: either the whole snapshot commits, or none of it
does. HTTP ingest creates/initializes the DB if needed; read routes open the
existing DB and do not initialize storage. Trace lists are paginated in SQL;
trace detail pages intentionally load the full trace and its spans for debugging.
PocketTrace does not cache query results; local SQLite reads stay direct so
snapshot imports do not need cache invalidation.

## Dependencies

Runtime dependencies are intentionally small:

- `anyhow` for application errors.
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

## JavaScript SDK example

The JavaScript files under `examples/javascript/` are the local-first SDK shape
for real apps. They are not a published npm package yet.

```js
import { pockettrace } from "./pockettrace.js";

const pt = pockettrace("http://127.0.0.1:4319");

await pt.trace("agent loop", { input: { task } }, async () => {
  const plan = await pt.span("plan", () => planner(task));
  pt.event("decision", { reason: "smallest safe patch" });
  return pt.span("apply", { input: plan }, () => apply(plan));
});

await pt.flush();
```

API surface:

- `pockettrace(url?)` creates a local client.
- `trace(name, payload?, fn)` records one top-level run.
- `span(name, payload?, fn)` records a nested step inside a trace.
- `event(name, input)` records a high-level event. Inside a trace it becomes a
  span; outside a trace it becomes one top-level event trace. Call `flush()` when
  you want to send buffered traces/spans.
- `flush()` sends buffered traces/spans to `POST /api/snapshots` and clears the
  buffer after success.

Run the Node example:

```bash
node examples/javascript/realApp.js
```

To test a controlled browser event loop, run PocketTrace and open:

```text
http://127.0.0.1:4319/examples/event-loop
```

Clicks and key presses flush traces through the local example client.

## Known limitations

- Local-only HTTP server.
- No auth or multi-user isolation.
- No public lifecycle/events API beyond the local UI SSE stream.
- No OpenTelemetry bridge.
- No filtering/search UI.
- No query-result cache; repeated reads hit local SQLite directly.
- Snapshot ingest is HTTP-only; use the HTTP body limit for hostile/untrusted producers.

## Roadmap

- Keep hardening parser and validation regression tests.
- Document release evidence in CI.
- Promote the JS example to an npm package only when the API contract is stable.
- Add lifecycle/events only when real running-trace visibility is needed.
