# HTTP reference

## Trace graph

`GET /traces/<id>/graph` serves a graph snapshot for a stored trace. The graph loads `/assets/graph.js` and `/assets/graph.css`. The list remains the default at `/traces/<id>`; the graph is a snapshot at page load. Printing is not supported; use the list view.

A raw trailing `/graph` in `/traces/<id>/graph` selects the graph route before decoding the id. Thus `/traces/a/graph` now opens the graph for trace `a`; encoded slash ids such as `/traces/a%2Fgraph` remain list routes.

The existing CSP is unchanged. Scripts cannot set `style` attributes; the graph uses CSSOM transforms and writes trace content with `textContent`.
