# PocketTrace beta — Linux x86-64

PocketTrace is a local trace inspector. This beta is verified on Debian 12
(x86-64); compatibility with other distributions is not guaranteed. You do not
need Rust, Cargo, SQLite tooling, or a hosted service to run the package.

## Start without cloning the repo

Download the `.tar.gz` and its `.sha256` sidecar from the same release. Run these
commands in the download directory, using the matching filenames:

```sh
sha256sum -c pockettrace-0.2.0-beta.1-linux-x86_64.tar.gz.sha256
umask 077
tar -xzf pockettrace-0.2.0-beta.1-linux-x86_64.tar.gz
cd pockettrace-0.2.0-beta.1-linux-x86_64
./pockettrace --version
./pockettrace validate traces.json
./pockettrace ingest traces.json
./pockettrace serve
```

Open <http://127.0.0.1:4319>, search for `permission`, open the failed trace,
and inspect the `open_file` span. Stop the server with Ctrl+C; restarting from
this directory keeps the same local DB. From this directory, in another terminal:

```sh
umask 077
./pockettrace export trace_backend_write > trace_backend_write.md
```

The checksum checks integrity, not authenticity. Download both files from the
PocketTrace release page, not from separate third-party mirrors.

## Send feedback

Open a [GitHub issue](https://github.com/dfc-coder/pockettrace/issues/new) with
`./pockettrace --version`, your Linux distribution, the step you tried, what you
expected, and the sanitized error or a synthetic reproduction. Tell us if you
could import, find the failed span, and export a report without help.

**Do not attach SQLite files, raw snapshots, payloads, credentials, or unreviewed
exports.** Use the [security policy](https://github.com/dfc-coder/pockettrace/security/policy)
for vulnerabilities. Start with synthetic or sanitized data. The DB and UI do not
redact payloads; the Markdown exporter offers only partial redaction. If the live
list does not refresh, reload the page. This beta does not include Replay, Trace
Diff, or multi-user use. Keep the server on loopback; do not proxy it publicly.
