# PocketTrace contracts

## Trace graph HTTP reference

`GET /traces/<id>/graph` returns the graph page for a stored trace. It loads same-origin `/assets/graph.js` and `/assets/graph.css`; it introduces no JSON API. The page is a snapshot at load. See [HTTP reference](REFERENCE.md#trace-graph).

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
- spans at the same level are shown in the order they appear in the snapshot
  (the first import wins); the SDKs list spans in creation order

### Limits summary

- Max request line and HTTP headers combined: 16 KiB
- Max HTTP body and CLI snapshot file: 1 MiB
- Total request-read deadline: 15 seconds
- Max live SSE connections: 2
- Max traces per snapshot: 100
- Max spans per snapshot: 5000
- Max root-to-leaf span depth: 128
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
pockettrace [--db-path <file>] delete <trace-id>
pockettrace [--db-path <file>] delete --all
```

Outputs:

- `serve`: starts the local HTTP viewer on loopback.
- `help`: prints usage and command summary.
- `list`: prints a tab-separated trace list.
- `search`: prints the same list filtered by substring.
- `export`: writes one Markdown trace report to stdout.
- `export` partially redacts conservative sensitive keys and credential-like strings in payload JSON; it is not a sanitizer.
- `export` leaves the local DB/UI unredacted.
- `ingest`: imports one snapshot JSON file into the local SQLite DB.
- `validate`: parses and validates one snapshot JSON file without storing it.
- `delete <trace-id>`: removes one trace and its spans; stdout is `deleted trace <id> (<n> spans)`.
- `delete --all`: removes all traces and spans; stdout is `deleted all data (<t> traces, <s> spans)`.
- Delete warning (stderr): `warning: write-ahead log was not truncated; deleted content may remain in it until the server is idle`.
- `POCKETTRACE_BIND` accepts only loopback IPv4/IPv6 socket addresses; non-loopback and wildcard addresses fail before listener/database creation.

Exit behavior:

- success returns exit code `0`
- invalid usage returns a non-zero exit code and points to `pockettrace help`
- read/parse/validation failures return non-zero with a short local-only error
- unknown trace deletion returns non-zero with `trace not found`; malformed delete forms return non-zero and point to `pockettrace help`
- a WAL truncation warning does not change successful deletion's exit code `0`
- delete does not erase exports, backups, filesystem snapshots or other filesystem copies, and is not a forensic guarantee

### Local database permissions

On Unix, fresh creation of the default `.pockettrace` directory uses mode `0700`
and the new database uses `0600`. Existing files and custom database parent
permissions are preserved. Other platforms use platform defaults. Back up SQLite
with its WAL state through SQLite's backup API or after a quiescent checkpoint.

### HTTP reference

- `GET /health` returns `ok` without DB paths, trace ids, or payload data.
- `POST /api/snapshots` ingests one snapshot JSON document.
- content type: `application/json`
- ingest is local-first and bounded by the HTTP request limits

#### Ingest status codes

| Status | Meaning | Response body |
| --- | --- | --- |
| `200` | Snapshot accepted, including an identical replay | `ok\n` |
| `400` | Malformed or invalid snapshot | `bad request: <reason>\n` |
| `409` | Trace or span ID conflicts with stored contents | `conflict: <message>\n` |
| `413` | Request body exceeds 1 MiB | Generic |
| `415` | Unsupported content type | Generic |
| `400` | Malformed request: missing or duplicate `Host`, duplicate `Origin`/`Sec-Fetch-Site`, invalid header name or `Content-Length` | `bad request\n` |
| `403` | Host or Origin is not allowed, or `Sec-Fetch-Site` is `cross-site`/`same-site` | Generic |
| `500` | Unexpected server failure | `internal server error\n` |

The `400` reason and `409` message are one line and at most 200 characters.
They never include snapshot payload contents. Other status bodies stay generic.
