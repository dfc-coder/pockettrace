# Changelog

## Unreleased

### Added

- Add line divergence to `pockettrace diff`: for aligned calls with the same `pt.fp` and line data on both sides, the diff reports the first line where the executed paths split (`lines`, with offsets from `pt.line`), the outermost such call (`first_path_split`), and calls whose paths cannot be compared (`lines_not_comparable`). `--source` adds the row text from `pt.src` on request. Output for traces without line data is unchanged. See `docs/CONTRACTS.md`, "Behavioral diff v1".
- Add opt-in Python line capture with bounded per-call paths, source redaction, graph-panel execution views, and source-free Markdown exports. The `pt.lines`/`pt.src` data is a language-neutral contract (`docs/CONTRACTS.md`, "Execution capture conventions v1"); Python is its first adapter.
- Add opt-in local OTLP/HTTP Protobuf trace ingest at `POST /v1/traces` (`POCKETTRACE_OTLP=1`, loopback only,
  gzip accepted). Spans are stored incrementally and idempotently and appear in the existing list and graph views;
  only IDs, names, times, status, `service.name`, HTTP method/route/status code and `error.type` are kept, never
  exception messages or other attributes. Python and Node.js walkthroughs are in `examples/otlp/`. No Collector or
  PocketTrace SDK is needed.
- Add `pockettrace diff` for deterministic behavioral comparison of stored traces, with bounded results, partial secret redaction, text output, and JSON output.
- Add Python 3.12+ function capture through `python -m pockettrace_capture` or `capture()`, with bounded spans, source-side redaction, and offline snapshot output.
- Add a graph view of a trace at `/traces/<id>/graph`, reached from a new `List | Graph` switch: cards and
  connectors on a pan-and-zoom canvas, collapsible branches, inline node details, failure navigation, duration
  bars and keyboard support. The list view stays the default and the no-JavaScript fallback. No new dependency,
  API or CSP change.
- Add an optional dark theme that follows the system preference until a local choice is saved, across trace list,
  detail and graph views.

### Changed

- `pockettrace diff`: `summary.changed` also counts calls whose only difference is their executed line path, when both traces carry line data.
- The HTTP server now runs on Hyper and Tokio. Request limits, strict header checks and the CSP are unchanged.

### Security

- Update `serde_json` to 1.0.157 in both lockfiles (minimum raised in the root `Cargo.toml`)
  for RUSTSEC-2026-0649 and RUSTSEC-2026-0650. 0.2.0-beta.1 shipped with 1.0.150, which is affected by
  RUSTSEC-2026-0650 in principle; no crash was reproduced within the 1 MiB body limit,
  and RUSTSEC-2026-0649 does not apply because the code never uses `RawValue` (the
  `raw_value` feature is not enabled).

## 0.2.0-beta.1 (candidate)

### Added

- CLI deletion for one trace or all traces with best-effort SQLite/WAL erasure.
- Python and TypeScript SDK scoped helpers capture failed spans and traces by
  exception type name while keeping exception details out of snapshots.
- Invalid ingest rejections return a bounded reason with HTTP `400`; conflicts
  return HTTP `409` instead of `500`.
- Source SDKs for Python, TypeScript (Node.js), Go and Rust: explicit trace and
  span timing, immutable snapshot contents after completion, and local ingest.
- SDK examples and tests that import a nested failed span and verify inspection
  and Markdown export against the release binary on both CI targets.

### Changed

- Host and Origin checks no longer accept hard-coded port `4319` aliases.
- HTTP requires one Host header and rejects malformed header names or numeric lengths.
- Responses add no-store, CORP and tighter CSP directives; cross-site and same-site Fetch Metadata requests are rejected.
- Payload export redacts more key names and credential-like strings, but remains partial.
- The default `.pockettrace` directory and database must have no group or other access (`chmod 700 .pockettrace && chmod 600 .pockettrace/pockettrace.db` for older stores); new default and explicit `--db-path` databases are created private.
- `list`, `search` and validation errors print ids and names with control and invisible characters escaped, so copy an id from `tree` or the UI if it contains them.
- SDK send errors include the bounded server reason; Rust SDK `SdkError` is no
  longer `Copy`.

### Fixed

- Terminal output and Markdown JSON escape control and invisible format characters.
- Oversized durations are rejected, huge page numbers are clamped, and snapshot queries route correctly.
- Snapshot parse reasons no longer echo invalid sender values.
- Markdown export no longer hides keys such as `class_name` and also redacts `passphrase` and `access_key`.
- Spans at the same level are shown in snapshot (creation) order instead of by
  id, in the inspector, `tree` and `export`.
- Search treats `%` and `_` literally.
- The server no longer adds a fixed 50 ms delay to every request.
- Snapshot imports accept spans in any order and reject cyclic parent links.
- HTTP request lines and headers are capped while reading, with a total read
  deadline.
- Local UI search handles UTF-8 and trace links safely encode IDs containing
  spaces or reserved characters.
- The redesigned trace viewer shows errors alongside their spans, fits narrow
  screens, and preserves search text and focus during live updates. Motion
  respects the system's reduced-motion preference.
- Alternate loopback ports are accepted by the local Host/Origin allowlist.
- SSE subscriptions are capped so open tabs cannot exhaust request workers.
  Slow subscribers retain at most one pending refresh notification.
- CLI input uses the same 1 MiB limit as HTTP; new snapshots may have up to
  128 span levels. Markdown exports keep trace metadata literal.

### Distribution

- Added native Linux and Windows x86-64 beta packages, checksums and runtime smoke checks; evidence is scoped to Debian 12 and Windows Server 2025.
- Added the MIT license, beta quickstart and security reporting policy.

### Security

- Reject non-loopback binds. On Unix, fresh default storage uses private
  directory and file permissions.

- Updated bundled SQLite and `anyhow` to versions that fix current RustSec
  advisories; the minimum Rust version is now 1.99.

## 0.2.0

### 0.2.0 added

- Snapshot and CLI contract documentation.
- Troubleshooting and safe-sharing guides.
- `pockettrace help` output guidance and docs-linked CLI errors.
- Binary smoke coverage for the quickstart flow.
- Local validation command for snapshot files.
- Health route for local operation checks.
- Release policy docs.
- Example flow directories for reviewable adoption paths.

### 0.2.0 changed

- PocketTrace adoption docs now describe the local-first
  ingest/list/search/export loop.
- PocketTrace docs now describe the trace file → execution tree → SQLite → UI
  loop more explicitly.
- Safe sharing docs now say export Markdown redacts conservative sensitive keys
  but is not fully sanitized.
