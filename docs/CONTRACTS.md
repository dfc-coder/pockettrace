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
- spans at the same level are shown in the order they appear in the snapshot
  (the first import wins); the SDKs list spans in creation order

### Limits summary

- Max request line and HTTP headers combined: 16 KiB; max header fields: 100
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
- `POST /api/snapshots` ingests one snapshot JSON document with `Content-Type: application/json`.
- Snapshot and shutdown POST requests require one valid `Content-Length`. Outside the enabled OTLP route, `Transfer-Encoding` is rejected before reading the body.
- `POST /v1/traces` is inactive unless `POCKETTRACE_OTLP=1` and the server binds loopback. When enabled, it accepts OTLP/HTTP Protobuf only, with identity or gzip content encoding. `Transfer-Encoding: chunked` is accepted only on this exact route; duplicate or mixed framing is rejected before Hyper normalizes headers.
- Ingest is local-first. Host, Origin, Fetch Metadata and ingest media type are checked before consuming a body.

Hyper handles HTTP/1.1 framing; PocketTrace checks the original headers first so disallowed framing cannot be normalized into an admissible request ([RFC 9112 §6.3](https://www.rfc-editor.org/rfc/rfc9112.html#section-6.3)). Both stages use the same 100-header limit ([Hyper's documented default](https://docs.rs/hyper/1.13.1/hyper/server/conn/http1/struct.Builder.html#method.max_headers)). Responses that can be decided from headers don't wait for the upload ([RFC 9110 §10.1.1](https://www.rfc-editor.org/rfc/rfc9110.html#section-10.1.1)).

#### Trace pages

- `GET /` lists traces; `GET /traces/<id>` is the list view of one trace.
- `GET /traces/<id>/graph` is the graph view of the same trace. Both pages carry a `List | Graph` switch.
  The graph is an alternative view: the list remains the default and the no-JavaScript fallback.
- The route is chosen by a trailing raw `/graph` on the part after `/traces/`, before the id is decoded.
  An id that contains `/` is always percent-encoded in links (`/traces/a%2Fgraph` is the list page of `a/graph`,
  `/traces/a%2Fgraph/graph` its graph). A hand-typed raw `/traces/a/graph` opens the graph of `a`.
- The graph page loads only `/assets/graph.js` (an ES module) and `/assets/graph.css`, and adds no JSON API.
  It is a snapshot taken when the page loads (reload for new data); selection, collapse and zoom are not in the URL;
  printing is not supported (use the list view).
- The CSP is unchanged. Scripts cannot set `style` attributes (they would be blocked), so the graph moves cards
  through CSSOM transforms and writes every piece of trace content with `textContent`.

Data block. The page embeds one `<script type="application/json" id="graph-data">`:
`trace` has `id`, `app`, `name`, `status`, `state`, `duration_ms`, `error`, `input`, `output`, `attributes`;
`spans` is in stored order and each span has `id`, `name`, `status`, `state`, `duration_ms`, `parent` (index of the
parent span, or `null` for a root), `orphan` (its `parent_span_id` names a span that is not in the trace), and the
same four payload fields. `state` is `ok`, `failed`, `running` or `unknown`, computed once by the server with the
same classification as the list view. Display strings pass through the CLI's `single_line` escaping (a bidi override
appears as the text `\u{202e}`), and the serialized JSON has `<`, `>`, `&`, U+2028 and U+2029 escaped as `\u` sequences.

Behaviour worth knowing:

- Opens on the first failure origin (a failed span with no failed child, in stored order) with a `Failure 1 of N`
  pill; `Next failure` or `f` cycles. With no failure it fits the whole graph.
- At most 500 cards are drawn on first paint (the path to the first failure is always open, the rest is collapsed with
  a `+N` badge); never more than 5,000 at once. A single card with more than 500 children that holds the first
  failure is opened anyway, up to the ceiling.
- Pan: drag or wheel. Zoom 25% to 200%: Ctrl or Cmd + wheel, `+`/`-`, `0` reset, `1` or the Fit button to fit
  (a graph too deep for 25% is shown from its start). Keyboard: one tab stop, then arrows (`→` first child,
  `←` parent, `↑ ↓` same column), `Enter`/`Space` collapse, `Home` trace card, `f` next failure, `Escape` close.
- Spans whose parent is missing, or that form a cycle (only older databases can hold them), appear under an
  `Unattached` card.

#### OTLP/HTTP trace ingest

- Request media type is `application/x-protobuf`; encoded and decoded bodies are each limited to 1 MiB. Gzip output is decoded with a bounded reader.
- The endpoint stores only trace/span identity, names, parent identity, source timestamps, status, `service.name`, `http.request.method`, `http.response.status_code`, `http.route`, and `error.type`. For older HTTP semantic conventions it also accepts `http.method` and `http.status_code`, normalizing them to the canonical keys; if old and canonical names coexist, the canonical value wins regardless of attribute order. Repeated allowed HTTP attributes with the same name are omitted. The method is retained only as a string up to 200 bytes and the response code only as an integer from 100 through 599. `http.route` is retained only when it is at most 200 bytes, begins with `/`, and contains no query, fragment or whitespace; `error.type` is retained only when it is an ASCII value of at most 200 bytes using alphanumerics or `.`, `_`, `-`, `:` or `/` (including HTTP status strings). Invalid, wrong-typed or oversized optional HTTP attributes are omitted individually without rejecting the span or batch. These values are not sanitized. It does not retain events, links, bodies, headers, exception messages/stack traces, status messages, or other attributes.
- A request is atomic. Limits are 100 traces, 5,000 spans per request, 5,000 accumulated spans per trace, and depth 128. Equivalent replay is a no-op; changed replay conflicts and invalidates the whole request.
- Successful requests return an empty `ExportTraceServiceResponse` after commit (or immediately for an empty batch). Recognized endpoint errors return a Protobuf [`google.rpc.Status`](https://github.com/googleapis/googleapis/blob/master/google/rpc/status.proto), as specified by [OTLP/HTTP](https://opentelemetry.io/docs/specs/otlp/#otlphttp). Data/framing errors use 400, forbidden requests 403, body timeouts 408, excess body 413, unsupported media/encoding 415, temporary SQLite contention 503, and unexpected failures 500.
- OTLP traces use internal IDs prefixed with `otlp:`. This prefix is not reserved for existing v1 records. OTLP parent links can remain unresolved until a later batch arrives; reads and exports include unresolved spans.
- Ingest broadcasts live-update events only after a commit that changes stored data. No CORS or gRPC endpoint is provided.

### Ingest status codes

| Status | Meaning | Response body |
| --- | --- | --- |
| `200` | Snapshot accepted, including an identical replay | `ok\n` |
| `400` | Malformed or invalid snapshot | `bad request: <reason>\n` |
| `409` | Trace or span ID conflicts with stored contents | `conflict: <message>\n` |
| `413` | Request body exceeds 1 MiB | Generic |
| `415` | Unsupported content type | Generic |
| `400` | Malformed request, unsupported `Transfer-Encoding`, or too many request headers | `bad request\n` |
| `403` | Host or Origin is not allowed, or `Sec-Fetch-Site` is `cross-site`/`same-site` | Generic |
| `500` | Unexpected server failure | `internal server error\n` |

The `400` reason and `409` message are one line and at most 200 characters.
They never include snapshot payload contents. Other status bodies stay generic.

## Execution capture conventions v1

This contract is language-neutral. The server, the database and the viewer read only the fields below and do not depend on which runtime produced them; any capture adapter (SDK, agent or importer) may emit them. Python is the first adapter (next section); no other runtime emits line data yet.

An adapter represents each captured call as an ordinary schema-v1 span. A span's `attributes.pt` object has `v: 1`, `kind: "function"`, `fn` (a stable function identifier, at most 200 UTF-8 bytes; `name` equals `fn`), `file` (root-relative with `/` separators), `line` (first source line), and `fp` (first 16 hex digits of SHA-256 over the function's source text, or `null`). Inputs appear by parameter name in `input.args`; return data is `output`; failures contain only `error: {"type": "<error type name>"}`. A returned call is `ok`, an escaping error is `failed`. Trace `attributes.pt` has `v: 1`, `lang` (the adapter's language, for example `"python"`), `runtime`, and optional `dropped` or `error`. Unknown fields in v1 are additive; a breaking contract change increments `v`. Span order is call-start order, with parent IDs describing nesting. A trace that drops calls records non-zero counters only (`max_calls`, `bytes`, `depth`, `lines`).

Optional line data: an adapter that records executed lines writes `attributes.pt.lines = {hits, path, more?, cut?}` on the span. `hits` maps absolute file line numbers (as string keys) to positive counts; `path` is the ordered list of executed lines, capped by the adapter, with `more` counting omitted entries; `cut: true` marks a call whose counts may be incomplete because a run-wide budget was spent. A call recorded without line data increments `dropped.lines`. The path shows line order, not branch edges inside one source line.

Optional source: trace `attributes.pt.src[fp]` stores `{file, line, text, exec}` once per fingerprint, where `exec` lists executable row offsets relative to `line`; `pt.src_missing` lists functions without text. Viewers number rows from each span's own `pt.line`, not from `src.line`, because functions with identical text share one entry. Source text is sensitive: an adapter must redact it before it leaves the process, cap it by encoded bytes, and offer a switch to omit it. The fingerprint hashes unredacted text, so a reader with a candidate file can test low-entropy guesses. Markdown export replaces `pt.src` with an omission count; the database and the viewer still show it.

Servers and viewers treat all of this as untrusted input: malformed entries are ignored, row counts are bounded, and text is shown as text.

### Python adapter

The Python adapter (`sdk/python/pockettrace_capture.py`, run with `python -m pockettrace_capture` or `capture()`) needs Python 3.12+ and uses `sys.monitoring`. `fn` is `<module>:<qualname>`, errors are exception class names, `lang` is `"python"` and `runtime` is the interpreter version.

Value encoding: values use JSON directly for `None`, booleans, safe integers, finite floats, short strings, arrays, and ordinary string-key objects. `$pt` tags are `str` (`head`, original `len`), `obj` (`type`, and allowlisted scalar `text` or container `len`), `more` (`n` omitted items), `depth`, `redacted`, and `map` (`items` key/value pairs and optional `more`). Tuples become arrays. Strings are capped at 256 characters; arrays and maps at 20 items; nested values at depth 4; each input and output field stays within 16 KiB. Snapshot output remains below 1 MiB, with at most 5,000 calls configured and 2,000 by default, and at most 100 recorded levels. A trace that drops calls records non-zero `max_calls`, `bytes`, and/or `depth` counters only.

Redaction happens before values leave the process. Names are normalized by lowercasing and removing hyphens, underscores, and spaces, then matched against `password`, `passwd`, `pwd`, `token`, `secret`, `apikey`, `authorization`, `cookie`, `email`, `bearer`, `credential`, `privatekey`, `session`, `jwt`, `passphrase`, and `accesskey`; exact names `auth`, `xauth`, and `ssn` also redact. String values containing `Bearer `, `Authorization:`, or URL authority credentials are redacted. Sensitive-named functions have redacted outputs. This is partial protection: positional `*args`, secrets in innocent-looking values, and personal data in free text may remain. Dictionary keys are not value-redacted, so credential-like text used as a key may remain. Credential-pattern scanning checks only the first 64 KiB of each string. A forked child that returns through the `with capture(...)` block can resend or overwrite the parent's trace. Use `--no-values` when values should not be recorded; no compliance claim is made.

Line capture is opt-in with `lines=True` or `--lines`. `hits` counts are complete until the run-wide default 100,000-event budget cuts recording; `path` keeps up to 256 entries. Calls after budget exhaustion have no line data and increment `dropped.lines`; oversized line data (over 24 KiB for one call) also drops only that call's `lines`. In-flight calls marked `cut` can have incomplete counts.

With lines on, source is enabled by default. Source uses encoded JSON byte caps, token-based partial redaction, a 64 KiB total text cap, and a 90 KiB encoded `pt.src` cap. Source collection runs at close; `source=False` or `--no-source` keeps line paths but omits source. `max_line_events` on `capture()` changes the default run-wide budget of 100,000 callbacks; it must be a non-negative integer. With lines on, the byte budget reserves 70,000 bytes for source and trace attributes and 10,000 bytes per open span, so about 88 open calls fit; deeper calls count in `dropped.bytes`. A decorator's first line may be the decorator; exceptions can end at a `finally`/`except` line; nested definitions can truncate the function source range. Redaction is partial; numeric secrets and values in innocently named variables can remain. Use `--no-source` when code must not leave the process. The runner warns when `--no-source` appears without `--lines`.

Only ordinary functions in files under the capture root are selected. Standard-library and installed-package files, module/class bodies, lambdas, comprehensions, generators, coroutines, async generators, and calls on other threads are not captured. Selection is cached per code object, so rejected functions stop running start/return capture callbacks after their first event; every monitoring callback still checks the starting thread ID. Capture reads arguments and can store sensitive data locally; review privacy needs before enabling it.

## Behavioral diff v1

`pockettrace diff <baseline-id> <candidate-id> [--json] [--source] [--ignore <key>]...` compares two stored traces. It opens the local database through the normal read path and does not change trace or span rows. A computed comparison exits 0 even when it finds differences; lookup, database, and usage errors exit non-zero. `--ignore` repeats and skips exact, case-sensitive key names at any depth; since call parameters live under `input.args`, `--ignore args` skips all arguments. `--source` (once) adds source text to line refs; see below.

Text output shows the first observed difference, up to 50 entries, notes, and summary counts. It cuts printed strings to 80 characters before escaping control and invisible-format characters. JSON emits one versioned document and lists up to 1,000 entries. Values are redacted with the same partial key/value rules as Markdown export, then shortened when their serialized representation exceeds 512 bytes. A sensitive path is shown as `[REDACTED]`. Redaction is partial; review output before sharing it.

The result has `v: 1`, baseline and candidate references, `summary`, `notes`, `first_divergence`, and `entries`. Summary `aligned` counts matched span pairs; `changed`, `added`, and `removed` count entries; added and removed subtree entries include `call_count`; `not_comparable` counts hidden or lossy value occurrences; `code_changed_same_behavior` counts aligned calls with changed fingerprints and equal compared behavior; `approximate` marks capped sibling alignment; `entries_omitted` counts changed entries beyond the 1,000-entry cap. Each entry has scope (`call` or `trace`), kind, function, path, span ids when present, optional `code_changed`, and value changes. At most 20 paths appear per changed call.

Entries follow call-start order for SDK and function-capture traces. `first_divergence` indexes the entry with the earliest observed difference: arguments and added/removed calls are observed at call start; status, error, and output are observed at return. This is not a claim of cause. OTLP uses stored arrival order, not execution order. A parent is listed before its children, so `first_divergence` can point at a child below the first entry; it always indexes a listed entry. At most 20 changes are listed per call (`more_changes` counts the rest); an entry's `path` keeps at most the last 16 ancestors, with a leading `…` when cut. The text output omits the path. Objects compare by key; arrays compare positionally, so array insertion can shift reported changes. Durations are ignored. Capture-truncated values are not comparable, not equal. The result is deterministic and versioned; consumers of v1 should ignore unknown fields.

Line paths are compared when both aligned spans have `attributes.pt.lines` (see Execution capture conventions v1). The comparison uses offsets from each span's own `pt.line`, so it needs the same non-empty `pt.fp` on both sides; a changed function therefore gets no line comparison, only value changes. A path difference is an entry with an optional `lines` object. `kind` is `path`: `step` is the 0-based index where the paths first differ, `after` is the baseline's last common line (omitted at step 0), and `baseline` and `candidate` give `{line, offset}` for the next executed line, or `null` when that path ended. `kind` is `counts` when the paths are equal but `hits` or `more` differ; it has no `step`. A path-only difference is listed as `changed`, with empty `changes`, and counted in `summary.changed` and `summary.lines_changed`. For traces with line data, `summary.changed` therefore counts path-only changes too. `first_divergence` ignores line entries. `first_path_split` indexes the first listed entry with `lines`, in call-start order: the earliest-started call whose own path splits, so none of its ancestors split (a shallower call in another branch may also split; both are listed). It is not the first thing that happened and not a cause: a parent can split because a child returned something different, and then the deeper entry is closer to the origin. Line events carry no call-site timing, so a split cannot be placed among child calls. The two fields can name different calls; read both as starting points.

`summary.lines_not_comparable` counts aligned calls where at least one side has `pt.lines` but the paths cannot be compared: `pt.fp` differs or is missing; `pt.line` is missing or not an integer; the other side has no line data; the shorter path is `cut`, has `more > 0`, or comes from a trace with `attributes.pt.error`; equal paths have a `cut` side or a side from a trace with `pt.error`; or the data is malformed. A split inside the retained part of both paths is reported even when a side is `cut`. A missing `more` or `cut` means the path is complete. A trace with `pt.error` may have partial paths. Not comparable calls add one note. Limits: changed code is not compared; with `more > 0` on both sides and equal retained paths and counts, differences after the 256th step are invisible; the diff reads at most 1,024 `path` entries and 4,096 `hits` entries per span, accepts only integer line numbers from 1 to 2147483647 and positive counts, and treats anything else as not comparable. Malformed line data never makes the command fail.

With `--source`, each `after`, `baseline` and `candidate` ref gets `text`: row `offset` of the same trace's `pt.src[fp].text`, split on newlines, trimmed and cut to 80 characters. Missing or invalid source leaves `text` out without error. Source can contain code and is only partly redacted at capture. The diff does not redact it again, so review `--source` output before sharing it. Without `--source` the output contains no source text. Traces without line data keep their previous output: `first_path_split` and the line counters are omitted when null or zero. Text output prints one `lines:` line per split entry, with `outermost path split:` after the first observed difference (marked `(not shown)` beyond the 50 listed entries), and adds `lines_changed` and `lines_not_comparable` to the summary line only when either is non-zero.
