# PocketTrace troubleshooting

## Common ingest errors

- `read snapshot file ...` — the file path is wrong or unreadable.
- `parse snapshot json` — the file is not valid JSON.
- `unsupported snapshot schema version` — update the snapshot to schema v1.
- `snapshot has too many traces/spans` — the input exceeds local limits.
- `duplicate trace id` / `duplicate span id` — fix the source data.
- `missing trace_id` / `missing parent_span_id` — a reference is missing.

## HTTP 400: invalid snapshot

- Read the one-line reason in the response to identify the validation failure.
- `pockettrace validate <file>` reports the same validation message locally.

## HTTP 409: conflicting ID

- A trace or span ID already exists with different contents; conflicts are not updates.
- Keep the same serialized bytes and IDs when retrying a send.

## Missing DB or no traces

- Run `pockettrace ingest <file>` first.
- Or post a snapshot to `POST /api/snapshots`.
- If the database looks empty, confirm you are using the same local DB path.

## Trace not found

- Use `pockettrace list` or `pockettrace search <query>` to confirm the trace id.
- The export command only works for traces already stored locally.

## Unsafe sharing

- Markdown exports can still include non-sensitive payload data.
- Review the export before attaching it to a PR, issue, or CI artifact.
- PocketTrace redacts conservative sensitive keys in export Markdown only.
- Raw DB/UI data are not sanitized.
- Redact sensitive data at the source when the full payload should not be shared.

## Health check

- `GET /health` only reports local server liveness.
- It does not validate snapshot data or expose DB paths.

## Server port in use

- Another process is already bound to `127.0.0.1:4319`.
- Stop the other PocketTrace server, or run only one local instance at a time.

## Cargo basics

```bash
cargo fmt
cargo test
cargo run -- help
```

If tests fail, re-run the failing command with the exact error text.
