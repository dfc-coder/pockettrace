# Send an OpenTelemetry trace to PocketTrace

No PocketTrace SDK or Collector is needed. These examples make a single failing HTTP request to an ephemeral loopback server. In a second terminal, start PocketTrace:

```sh
POCKETTRACE_OTLP=1 pockettrace serve
```

If building from source, replace `pockettrace serve` with `cargo run --locked -- serve`. Run the commands below from the repository root. Change the port in the endpoint if your server does not use `4319`.

```sh
export OTEL_TRACES_EXPORTER=otlp
export OTEL_METRICS_EXPORTER=none OTEL_LOGS_EXPORTER=none
export OTEL_EXPORTER_OTLP_TRACES_PROTOCOL=http/protobuf
export OTEL_EXPORTER_OTLP_TRACES_ENDPOINT=http://127.0.0.1:4319/v1/traces
```

## Python

```sh
py_otlp=$(mktemp -d)
python3 -m venv "$py_otlp"
"$py_otlp/bin/python" -m pip install \
  opentelemetry-distro==0.67b1 opentelemetry-exporter-otlp-proto-http==1.46.1 \
  opentelemetry-instrumentation-requests==0.67b1 \
  opentelemetry-instrumentation-flask==0.67b1 Flask==3.1.3 requests==2.34.2
OTEL_SERVICE_NAME=python-demo \
OTEL_SEMCONV_STABILITY_OPT_IN=http \
OTEL_EXPORTER_OTLP_TRACES_COMPRESSION=none \
  "$py_otlp/bin/opentelemetry-instrument" "$py_otlp/bin/python" examples/otlp/python_demo.py
```

## Node.js

```sh
node_otlp=$(mktemp -d)
npm install --prefix "$node_otlp" --ignore-scripts \
  @opentelemetry/auto-instrumentations-node@0.84.1 @opentelemetry/sdk-node@0.302.0 \
  @opentelemetry/exporter-trace-otlp-proto@0.302.0
NODE_PATH="$node_otlp/node_modules" OTEL_NODE_RESOURCE_DETECTORS=env \
  OTEL_NODE_ENABLED_INSTRUMENTATIONS=http OTEL_SERVICE_NAME=node-demo \
  OTEL_EXPORTER_OTLP_TRACES_COMPRESSION=gzip \
  node --require @opentelemetry/auto-instrumentations-node/register examples/otlp/node_demo.cjs
```

Open `http://127.0.0.1:4319` and look for a failed trace under `python-demo` or `node-demo`. Both exporters were verified with `none` and `gzip` (Python 3.15.2 and Node 24.21.0). For your own app, use the integration for your framework or library and allow the SDK to shut down cleanly so its in-memory batch can flush. This path accepts traces only, not metrics or logs.

The Python demo's auto-instrumented Flask server produces a `GET /demo/<item_id>` span with `http.route`, `http.response.status_code=500`, and `error.type=500`; the auto-instrumented Requests client span is correlated with it. PocketTrace keeps span names, timing, status, service name, and selected scalar HTTP/error attributes. It discards headers, bodies, events, exception messages/stack traces, and other attributes at ingest. **Route, error type, names and services are not sanitized.** Use test data and configure what your app emits. See [the ingest contract](../../docs/CONTRACTS.md#otlphttp-trace-ingest), the official [Python](https://opentelemetry.io/docs/zero-code/python/) and [Node.js](https://opentelemetry.io/docs/zero-code/js/) instrumentation guides, and the [OTLP exporter settings](https://opentelemetry.io/docs/specs/otel/protocol/exporter/).
