# PocketTrace release policy

## Beta candidate

The `0.2.0-beta.1` candidate packages native Linux x86-64 and Windows x86-64
(MSVC) builds. Smoke evidence is scoped to Debian 12 and Windows Server 2025;
it does not establish support for other distributions or Windows desktop
versions. There is no hosted service or database migration. See the [beta
quickstart](BETA.md) for users and [the security policy](../SECURITY.md) for
private reporting.

1. Review the changes and use a clean commit on `develop` or a `release/` branch.
   Do not package the working tree for public distribution.
2. Require the [Beta candidate workflow](../.github/workflows/beta.yml) at that
   commit, with both native platform jobs green. It pins Rust 1.99.0, checks format, Clippy and tests, scans the locked
   dependencies and reachable Git history, and builds one archive plus checksum
   sidecar per native target. Runtime smoke checks run without Rust in PATH:
   Linux runs in a container and Windows runs on Windows Server 2025. Checks cover
   validate, ingest, start, shut down, restart, inspect and export using the same
   DB. On both platforms, the SDK jobs must also send a sample from Python,
   TypeScript, Go and Rust to the release binary and verify the trace in the
   inspector and Markdown export. If a check fails, fix it and build a new
   candidate.
3. Review the target archive and its SHA-256 sidecar: Linux produces
   `pockettrace-<version>-linux-x86_64.tar.gz`; Windows produces
   `pockettrace-<version>-windows-x86_64.zip`. Each archive contains the native
   binary, sample snapshot, quickstart, MIT license and notices generated from
   the locked, target-filtered dependency graph, including bundled SQLite
   attribution. Review notices before redistribution; the script does not
   replace that review.
4. Confirm private reporting configuration and the feedback link. After explicit
   approval, tag the verified commit and attach both exact CI archives and their
   checksums to the GitHub **pre-release**. Do not rebuild it or claim other platforms are
   supported.

Local package rehearsal (Rust 1.99.0 and Python 3, on native Linux x86-64 or
Windows x86-64 with the MSVC target installed):

```sh
python scripts/package-beta.py
```

On Linux, verify the sidecar with `sha256sum -c` from `target/beta`. On Windows,
compare its first field with `(Get-FileHash <archive> -Algorithm SHA256).Hash`.
The package script creates and checksums the archive itself; no shell checksum
utility or extra Python dependency is required.

For a bad release, halt further distribution and tell testers which artifact is
withdrawn. Stop the local server before switching binaries, keep the old artifact
by its checksum, and restore a verified SQLite backup if needed. Never delete a
user's DB during rollback. For older versions, keep the loopback and private data
directory limits in mind.

## Versioning

- Patch: bug fixes, docs, tests, small internal polish.
- Minor: backwards-compatible CLI/UI/documentation additions.
- Major: snapshot/schema or CLI/API breaking changes.
