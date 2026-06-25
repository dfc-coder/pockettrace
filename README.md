# PocketTrace

Local trace snapshots into SQLite, then `list` / `show`.

```bash
pockettrace import examples/traces.json
pockettrace list
pockettrace show trace_agent_success
pockettrace serve
curl -i -X POST http://127.0.0.1:4319/api/snapshots \
  -H 'Content-Type: application/json' \
  --data-binary @examples/traces.json
```

```text
file / external app → PocketTrace local → SQLite → list/show
```
