# Getting started with PocketTrace

Use this guide when you are a developer who wants to run PocketTrace locally,
ingest trace evidence, inspect it, and export a shareable report.

## What you need

- Rust 1.99 or newer, and Cargo installed.
- A terminal in the PocketTrace repository.
- A PocketTrace snapshot JSON file. Use `examples/traces.json` for the first run.

## 1. Check the project builds

```bash
cargo test
```

Expected result: all tests pass.

## 2. Validate a trace file

```bash
cargo run -- validate examples/traces.json
```

Expected result:

```text
validated snapshot examples/traces.json
```

If validation fails, read:

- `docs/CONTRACTS.md` for the expected snapshot shape;
- `docs/TROUBLESHOOTING.md` for common ingest errors.

## 3. Ingest the trace file

Use an explicit DB path so every command reads the same local database.

```bash
cargo run -- --db-path .pockettrace/pockettrace.db \
  ingest examples/traces.json
```

Expected result:

```text
ingested snapshot from examples/traces.json
```

## 4. Start the local UI

```bash
cargo run -- --db-path .pockettrace/pockettrace.db serve
```

Open:

```text
http://127.0.0.1:4319
```

Use the UI to inspect traces, execution trees, inputs, outputs, errors,
metadata, timing, and payloads.

## 5. Inspect from the CLI

In another terminal:

```bash
cargo run -- --db-path .pockettrace/pockettrace.db list
cargo run -- --db-path .pockettrace/pockettrace.db search permission
```

Expected result: the sample trace `trace_backend_write` appears in the output.

## 6. Export evidence

```bash
cargo run -- --db-path .pockettrace/pockettrace.db \
  export trace_backend_write > trace_backend_write.md
```

Open `trace_backend_write.md` and review it before sharing.

PocketTrace redacts conservative sensitive keys in Markdown exports, but exports
are not fully sanitized. The local DB and UI remain unredacted.

## 7. Stop the server

```bash
curl -i -X POST http://127.0.0.1:4319/api/shutdown \
  -H 'Host: 127.0.0.1:4319' \
  -H 'Content-Length: 0'
```

## Daily commands

```bash
cargo run -- help
cargo run -- --version
cargo run -- validate <snapshot.json>
cargo run -- --db-path .pockettrace/pockettrace.db ingest <snapshot.json>
cargo run -- --db-path .pockettrace/pockettrace.db serve
cargo run -- --db-path .pockettrace/pockettrace.db list
cargo run -- --db-path .pockettrace/pockettrace.db search <query>
cargo run -- --db-path .pockettrace/pockettrace.db export <trace-id>
```

## Troubleshooting shortcuts

| Problem | What to try |
| --- | --- |
| Empty UI | Run `ingest` first and confirm the same `--db-path`. |
| Trace not found | Run `list` or `search <query>` to find the trace id. |
| Invalid snapshot | Run `validate <file>` and check `docs/CONTRACTS.md`. |
| Port in use | Stop the other process using `127.0.0.1:4319`. |
| Unsafe export | Review `docs/SAFE_SHARING.md` before attaching the file. |

## Next step

After the sample works, replace `examples/traces.json` with your own snapshot
file and repeat:

```text
validate → ingest → serve → inspect → export
```
