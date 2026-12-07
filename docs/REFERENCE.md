# HTTP reference

## Trace graph

`GET /traces/<id>/graph` serves a graph snapshot for a stored trace. The graph loads `/assets/graph.js` and `/assets/graph.css`. The list remains the default at `/traces/<id>`; the graph is a snapshot at page load. Printing is not supported; use the list view.

A raw trailing `/graph` in `/traces/<id>/graph` selects the graph route before decoding the id. Thus `/traces/a/graph` now opens the graph for trace `a`; encoded slash ids such as `/traces/a%2Fgraph` remain list routes.

The existing CSP is unchanged. Scripts cannot set `style` attributes; graph rendering uses CSSOM transforms and writes trace content with `textContent`.

The graph page's `application/json` block has this schema: `trace` contains `id`, `app`, `name`, `status`, `state`, `duration_ms`, `error`, `input`, `output` and `attributes`; `spans` is in stored order and each object contains `name`, `status`, `state`, `parent` (the parent span's stored-order index, or `null`), `orphan`, `duration_ms`, `input`, `output`, `attributes`, `error` and `id`. Display fields use `render::single_line`; state is one of `ok`, `failed`, `running` or `unknown`. Orphans name a missing parent span. The JSON block escapes `<`, `>`, `&`, U+2028 and U+2029 after serialization.
