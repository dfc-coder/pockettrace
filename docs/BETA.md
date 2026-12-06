# PocketTrace beta — Linux and Windows x86-64

PocketTrace is a local trace inspector. This beta has native x86-64 package
smoke evidence on Debian 12 and Windows Server 2025. This evidence does not
establish support for other distributions, Windows desktop versions, or other
platforms. You do not need Rust, Cargo, SQLite tooling, or a hosted service to
run an extracted package.

## Linux quickstart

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

## Windows quickstart (PowerShell)

Download the `.zip` and its `.sha256` sidecar from the same release. Verify the
GNU-compatible sidecar with PowerShell:

```powershell
$archive = "pockettrace-0.2.0-beta.1-windows-x86_64.zip"
$sidecar = Get-Content "$archive.sha256"
$expected = ($sidecar -split '\s+')[0]
$actual = (Get-FileHash $archive -Algorithm SHA256).Hash.ToLowerInvariant()
if ($actual -ne $expected) { throw "SHA-256 mismatch for $archive" }
$privateRoot = Join-Path $env:LOCALAPPDATA "PocketTrace\beta-1"
New-Item -ItemType Directory -Force $privateRoot | Out-Null
Expand-Archive -LiteralPath $archive -DestinationPath $privateRoot
```

For private local data, use a directory under your user profile, such as
`$env:LOCALAPPDATA\PocketTrace\beta-1`, and start `pockettrace.exe` from that
folder. Windows ACL behavior is not guaranteed by this beta package; choose a
folder whose access permissions you have reviewed. Example commands:

```powershell
Set-Location "$env:LOCALAPPDATA\PocketTrace\beta-1\pockettrace-0.2.0-beta.1-windows-x86_64"
.\pockettrace.exe --version
.\pockettrace.exe validate traces.json
.\pockettrace.exe ingest traces.json
.\pockettrace.exe serve
```

On either platform, open <http://127.0.0.1:4319>, search for `permission`, open
the failed trace, and inspect the `open_file` span. Stop the server with Ctrl+C;
restarting from this directory keeps the same local DB. From this directory, in
another terminal, export a report:

```sh
umask 077
./pockettrace export trace_backend_write > trace_backend_write.md
```

On PowerShell:

```powershell
.\pockettrace.exe export trace_backend_write | Out-File -Encoding utf8 trace_backend_write.md
```

The checksum checks integrity, not authenticity. Download both files from the
PocketTrace release page, not from separate third-party mirrors.

## Try it with your own code

The candidate's [source SDKs](https://github.com/dfc-coder/pockettrace/blob/develop/sdk/README.md)
cover Python, TypeScript (Node.js), Go and Rust. Use the source at the commit
listed for the candidate you downloaded. SDK packages are not yet published
in registries.

## Send feedback

Open a [GitHub issue](https://github.com/dfc-coder/pockettrace/issues/new) with
your `pockettrace --version` (or `pockettrace.exe --version`), operating system
and version, the step you tried, what you expected, and the sanitized error or a
synthetic reproduction. Tell us if you could import, find the failed span, and
export a report without help.

**Do not attach SQLite files, raw snapshots, payloads, credentials, or unreviewed
exports.** Use the [security policy](https://github.com/dfc-coder/pockettrace/security/policy)
for vulnerabilities. Start with synthetic or sanitized data. The DB and UI do not
redact payloads; the Markdown exporter offers only partial redaction. If the live
list does not refresh, reload the page. Use `pockettrace delete <trace-id>` or
`pockettrace delete --all` to remove stored data. This beta does not include
Replay, Trace Diff, or multi-user use. Keep the server on loopback; do not proxy it publicly.
