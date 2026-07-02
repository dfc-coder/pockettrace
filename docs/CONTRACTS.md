# PocketTrace contracts

## Snapshot schema v1

PocketTrace ingests one JSON document with this shape:

```json
{
  "schema_version": 1,
  "traces": [],
  "spans": []
}
```

`schema_version` defaults to `1` when omitted.

### Trace fields

Required:

- `id`
- `name`
- `duration_ms`
- `status`

Optional:

- `app` (defaults to empty / local unnamed app)
- `input`
- `output`
- `attributes`
- `error`

### Span fields

Required:

- `id`
- `trace_id`
- `name`
- `duration_ms`
- `status`

Optional:

- `parent_span_id` (`null` for roots)
- `input`
- `output`
- `attributes`
- `error`

### Normalization contract

- snapshots validate before persistence
- traces and spans normalize into execution trees for local inspection
- stored traces remain indexable in embedded SQLite

### Limits summary

- Max HTTP body: 1 MiB
- Max traces per snapshot: 100
- Max spans per snapshot: 5000
- Max id length: 200 bytes
- Max name length: 200 bytes
- Max status length: 50 bytes
- Max payload field: 100 KiB serialized JSON

### CLI contract

```bash
pockettrace [--db-path <file>] [--version] serve
pockettrace [--db-path <file>] [--version] help
pockettrace [--db-path <file>] [--version] list
pockettrace [--db-path <file>] [--version] search <query>
pockettrace [--db-path <file>] [--version] export <trace-id>
pockettrace [--db-path <file>] [--version] ingest <file>
pockettrace [--db-path <file>] [--version] validate <file>
```

Outputs:

- `serve`: starts the local HTTP viewer on loopback.
- `help`: prints usage and command summary.
- `list`: prints a tab-separated trace list.
- `search`: prints the same list filtered by substring.
- `export`: writes one Markdown trace report to stdout.
- `export` redacts conservative sensitive keys in payload JSON.
- `export` leaves the local DB/UI unredacted.
- `ingest`: imports one snapshot JSON file into the local SQLite DB.
- `validate`: parses and validates one snapshot JSON file without storing it.

Exit behavior:

- success returns exit code `0`
- invalid usage returns a non-zero exit code and points to `pockettrace help`
- read/parse/validation failures return non-zero with a short local-only error

### HTTP reference

- `GET /health` returns `ok` without DB paths, trace ids, or payload data.
- `POST /api/snapshots` ingests one snapshot JSON document.
- content type: `application/json`
- ingest is local-first and bounded by the HTTP request limits
