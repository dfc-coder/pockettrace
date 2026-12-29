# PocketTrace

PocketTrace helps you understand what happened during one run of an application. It shows each run as a list or an interactive graph, where you can open a step to inspect its error, inputs and outputs.

**Your data stays on this computer.** PocketTrace stores traces locally and does not upload telemetry.

## Try it in five minutes

After downloading the package, you do not need Rust, a database, an account or a cloud service. The package includes a sample trace file named `traces.json`.

1. Download the Linux or Windows x86-64 package and its matching checksum from [Releases](https://github.com/dfc-coder/pockettrace/releases).
2. Extract the package, then open a terminal in the extracted folder. For checksum verification and platform notes, follow the [beta setup guide](docs/BETA.md).
3. Copy and run the commands for your system:

**Linux**

```sh
./pockettrace validate traces.json
./pockettrace ingest traces.json
./pockettrace serve
```

**Windows PowerShell**

```powershell
.\pockettrace.exe validate .\traces.json
.\pockettrace.exe ingest .\traces.json
.\pockettrace.exe serve
```

4. Open <http://127.0.0.1:4319> in your browser. Choose **List** for an overview or **Graph** to follow the steps. Select a graph node to see its details. The dark-theme button is in the page header.
5. Keep the terminal open while using PocketTrace. Press **Ctrl+C** there to stop it; your local traces stay saved for next time.

The current beta has package smoke-test evidence for Debian 12 and Windows Server 2025; other operating systems and Windows desktop versions are not verified. PocketTrace has no installer yet: download, extract and run the commands above.

## How it works

**Your app → a trace file (or SDK) → PocketTrace’s local database → List and Graph views.** A trace is a record of one application run; its spans are the individual steps. PocketTrace validates the data, saves it on this computer, and lets you inspect timing, errors and payloads.

If your app already uses OpenTelemetry, start PocketTrace with `POCKETTRACE_OTLP=1 pockettrace serve` and point its OTLP/HTTP Protobuf trace exporter at `http://127.0.0.1:4319/v1/traces`. See the [Python and Node.js walkthroughs](examples/otlp/README.md). No Collector or PocketTrace SDK is needed.

For snapshot-based instrumentation, see the [SDK guide](sdk/README.md). SDK packages are not yet published to language registries; the guide uses source code.

## Keep trace data private

The local database and viewer show the full payloads. Markdown exports redact some common secrets, but that protection is incomplete. Start with the included sample or sanitized traces, and review an export before sharing it. Do not upload the database or raw trace files. See [safe sharing](docs/SAFE_SHARING.md).

PocketTrace is designed for one person on a trusted computer. It has no sign-in and is not intended to be exposed to the internet or used on a shared machine.

## Need help or more detail?

- [Beta downloads, checksum steps and platform notes](docs/BETA.md)
- [Troubleshooting](docs/TROUBLESHOOTING.md)
- [Trace format, CLI and HTTP reference](docs/CONTRACTS.md)
- [Technical reference and security posture](docs/REFERENCE.md)
- [Developer guide (build from source)](docs/GETTING_STARTED.md)
- [Release policy](docs/RELEASE.md)
- [MIT license](LICENSE)
