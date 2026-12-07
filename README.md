# PocketTrace

![Trace, span, and snapshot cards tucked into a pocket](assets/pockettrace-banner.webp)

PocketTrace is a local-first, single-binary trace inspector for debugging
application runs. It reads trace files, ingests run snapshots, normalizes them
into execution trees, stores them in SQLite, and serves a small local UI.

PocketTrace follows an OWASP-informed local security baseline: bounded request
handling, strict snapshot validation, bounded ingest reasons, restrictive
security headers, and dependency auditing before release. It is not a formally
certified OWASP-compliant product.

## What it is

- Local Rust HTTP server with a small reactive UI.
- SQLite/WAL-backed trace snapshot storage.
- Minimal HTML trace viewer.
- Generic trace/span payload inspection with `input`, `output`, `attributes`,
  and `error`.

## What it is not

- Not cloud-hosted.
- Not multi-user.
- No auth, RBAC, projects, workspaces, dashboards, or frontend framework.
- No OpenTelemetry compatibility claim.
- No LangSmith/Langfuse parity claim.
- Not intended for public internet exposure.

## Quickstart

For native Linux and Windows x86-64 beta packages, see the [binary quickstart and feedback guide](docs/BETA.md). Smoke evidence is scoped to Debian 12 and Windows Server 2025.

For a step-by-step developer guide, see `docs/GETTING_STARTED.md`.
To instrument your own app, see the [Python, TypeScript (Node.js), Go and Rust SDKs](sdk/README.md).

```bash
cargo run -- --db-path .pockettrace/pockettrace.db ingest examples/traces.json
cargo run -- --db-path .pockettrace/pockettrace.db serve
```

Open <http://127.0.0.1:4319>, then inspect the same evidence from the CLI:

```bash
cargo run -- --db-path .pockettrace/pockettrace.db list
cargo run -- --db-path .pockettrace/pockettrace.db search permission
cargo run -- --db-path .pockettrace/pockettrace.db \
  export trace_backend_write > trace_backend_write.md
cargo run -- --db-path .pockettrace/pockettrace.db delete trace_backend_write
cargo run -- --db-path .pockettrace/pockettrace.db delete --all
```

The HTTP ingest path still works:

```bash
curl -i -X POST http://127.0.0.1:4319/api/snapshots \
  -H 'Host: 127.0.0.1:4319' \
  -H 'Content-Type: application/json' \
  --data-binary @examples/traces.json
```

Attach the Markdown report to a PR or send it to another developer. The export
redacts conservative sensitive keys and credential-like strings in payload JSON only; the local DB and UI
remain unredacted. Redaction is partial and is not a sanitizer. PocketTrace does not upload telemetry.

Stop the server with:

```bash
curl -i -X POST http://127.0.0.1:4319/api/shutdown \
  -H 'Host: 127.0.0.1:4319' \
  -H 'Content-Length: 0'
```

## CLI

```bash
pockettrace [--db-path <file>] [--version] serve
pockettrace [--db-path <file>] [--version] help
pockettrace [--db-path <file>] [--version] list
pockettrace [--db-path <file>] [--version] search <query>
pockettrace [--db-path <file>] [--version] export <trace-id>
pockettrace [--db-path <file>] [--version] ingest <file>
pockettrace [--db-path <file>] [--version] validate <file>
pockettrace [--db-path <file>] delete <trace-id>
pockettrace [--db-path <file>] delete --all
```

## Deleting data

`delete <trace-id>` removes one trace and its spans; `delete --all` explicitly
removes all traces and spans. Deletion works while `pockettrace serve` runs,
but the open page needs a reload. PocketTrace enables SQLite `secure_delete`
and attempts to truncate the WAL after commit; if another connection prevents
truncation, it prints a warning and still completes deletion. This best-effort
erasure does not remove copies in exports, backups, filesystem snapshots or
other filesystem copies, and is not a forensic guarantee.

## Snapshot contract

The stable ingestion shape is schema version `1`:

```json
{
  "schema_version": 1,
  "traces": [],
  "spans": []
}
```

`schema_version` is optional for older local emitters and defaults to `1`.

Trace fields:

```json
{
  "id": "trace_id",
  "app": "api",
  "name": "run name",
  "duration_ms": 123,
  "status": "ok",
  "input": {},
  "output": {},
  "attributes": {},
  "error": {}
}
```

`app` is optional and defaults to the local unnamed app. Set it when one
PocketTrace instance collects traces from multiple apps or processes.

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
- oversized ids, app names, trace/span names, statuses, payload fields, or snapshots.

No LLM-specific fields exist in the Rust core model.

## Limits

Current limits are intentionally small and local-first:

| Limit | Value |
| --- | ---: |
| Max HTTP body | 1 MiB |
| Max request line and HTTP headers | 16 KiB total |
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
| Total request-read deadline | 15 seconds |
| Live SSE connections | 2 |
| SQLite busy timeout | 5000 ms |

## HTTP API

Routes:

- `GET /` — list traces as paginated HTML (`?page=N`, 50 traces per page).
- `GET /traces/<trace_id>` — render one full trace as HTML.
- `GET /partials/traces` — render the reactive paginated trace-list fragment.
- `GET /assets/app.css` — serve the local UI stylesheet.
- `GET /assets/app.js` — serve the local UI script.
- `GET /api/events` — stream local SSE trace-update events.
- `GET /health` — return local liveness without sensitive data.
- `POST /api/snapshots` — ingest one snapshot JSON document.
- `POST /api/shutdown` — stop the local server.

Trace lists support one simple search field:

- `q=<text>` — literal substring search over the trace id, app, name, status and
  payload fields (`input`, `output`, `attributes`, `error`), and over each span's
  name, status and payload fields. Matching ignores ASCII letter case; `%`, `_`
  and `\` are ordinary characters. The search scans stored text without an
  index, so its cost grows with the amount of data (measured around 100 ms per
  250,000 spans).

The backend still accepts `app=<name>` and
`status=ok|failed|running|unknown` for direct links.

`POST /api/snapshots` accepts only:

- `application/json`
- `application/json; charset=utf-8`

Malformed requests, malformed JSON and invalid snapshot data return HTTP `400`
with a bounded one-line reason; conflicting IDs return HTTP `409` with the
conflicting ID. These reasons never include payload field contents. Oversized bodies
or headers, unsupported content types, and invalid Host/Origin return generic
`413`, `415` or `403` errors. Internal errors return generic `500`; details are
logged server-side.

## Local security model

PocketTrace is local-first. The default server listens only on loopback:

```text
127.0.0.1:4319
```

Set `POCKETTRACE_BIND` to choose another loopback IPv4 or IPv6 address and port,
for example `127.0.0.1:5432` or `[::1]:5432`. Wildcard and all other
non-loopback addresses are rejected before the listener or database opens.

The HTTP boundary enforces:

- Host and Origin allowlists accept the configured loopback address and its port only.
- Missing `Origin` is allowed for curl and local instrumentation clients.
- Exactly one `Host` header is required; duplicate `Origin` or `Sec-Fetch-Site`
  headers, non-token header names and non-digit `Content-Length` values are `400`.
- Requests with `Sec-Fetch-Site: cross-site` or `same-site` get `403`, including a
  link followed from another site or another local port. `same-origin`, `none`
  and a missing header (curl, SDKs) are allowed.
- Request-line and header limits, a 15-second total request-read deadline, a
  1 MiB body limit, and a path limit.
- Strict request-line/header/Content-Length parsing.
- At most 2 live SSE connections, leaving 6 of 8 workers for ordinary requests,
  and at most one queued refresh notification per SSE connection.
- Span trees have a maximum root-to-leaf depth of 128.
- Bounded worker pool with fail-closed `503 Service Unavailable` on saturation.
- Bounded one-line reasons for invalid snapshots (`400`) and conflicting IDs
  (`409`), without payload field contents; other client-facing failures stay generic.

HTML responses include:

- `Content-Type: text/html; charset=utf-8`
- `X-Content-Type-Options: nosniff`
- `Referrer-Policy: no-referrer`
- `Cache-Control: no-store`
- `Cross-Origin-Resource-Policy: same-origin`
- `Content-Security-Policy: default-src 'none'; script-src 'self';
  connect-src 'self'; style-src 'self'; frame-ancestors 'none'; base-uri 'none';
  form-action 'self'`

Trace ids, app names, trace/span names, statuses, payload JSON, and errors are
escaped before rendering. The reactive UI uses only local `/assets/app.css` and
`/assets/app.js` assets; there are no external scripts, inline JavaScript,
inline styles, or remote assets.

## Persistence

PocketTrace stores data in `.pockettrace/pockettrace.db`.

On Unix, a fresh default `.pockettrace` directory is created with mode `0700`
and a new default database with mode `0600`, without changing process umask.
Existing files and their permissions are never changed. New custom database paths
use mode `0700` for created directories and `0600` for the database file. The
default path rejects symlinks and, on Unix, directories or database files with
any group or other access. Keep the directory private with `chmod 700 .pockettrace && chmod 600 .pockettrace/pockettrace.db`. Use a working directory you control. Other platforms use platform defaults.

For an existing database, stop PocketTrace and any other SQLite writers first.
Back up using SQLite's backup API or a quiescent checkpointed copy; never drop
an active WAL file. On Unix, check ownership and permissions of the directory,
DB and any remaining `-wal`/`-shm` files. Keep the directory at `0700` and the
files at `0600` when they are owned by you. Check the same permissions for
custom `--db-path` installations.

SQLite is configured with:

```sql
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA busy_timeout = 5000;
CREATE INDEX IF NOT EXISTS traces_app_idx ON traces(app);
CREATE INDEX IF NOT EXISTS spans_trace_id_idx ON spans(trace_id);
```

Snapshot imports are atomic: either the whole snapshot commits, or none of it
does. HTTP ingest creates/initializes the DB if needed; read routes open the
existing DB and apply lightweight schema migrations. Trace lists are paginated in
SQL; trace detail pages intentionally load the full trace and its spans for debugging.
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

## CI

```bash
cargo test
cargo run -- validate examples/traces.json
cargo run -- ingest examples/traces.json
cargo run -- export trace_backend_write > trace_backend_write.md
```

Use the exported Markdown as a CI artifact only when the payload is safe to share.

## Known limitations

- Local-only HTTP server.
- No auth or multi-user isolation.
- No public lifecycle/events API beyond the local UI SSE stream.
- No OpenTelemetry bridge.
- Filtering/search is intentionally simple: one UI search, a scan without an
  index (see HTTP API).
- No query-result cache; repeated reads hit local SQLite directly.
- Snapshot ingest is local file or HTTP; use the HTTP body limit for
  hostile/untrusted producers.

## Roadmap

- Keep hardening parser and validation regression tests.
- Keep schema migrations boring and additive for old local databases.
- Document release evidence in CI.
- Promote the JS example to an npm package only when the API contract is stable.
- Add lifecycle/events only when real running-trace visibility is needed.

## License

PocketTrace is licensed under the [MIT License](LICENSE). Third-party dependencies
retain their own licenses.
