# PocketTrace release policy

## Beta candidate

The `0.2.0-beta.1` candidate targets Linux x86-64 only. There is no hosted
service or database migration. See the [beta quickstart](BETA.md) for users and
[the security policy](../SECURITY.md) for private reporting.

1. Review the changes and use a clean commit on `develop` or a `release/` branch.
   Do not package the working tree for public distribution.
2. Require the [Beta candidate workflow](../.github/workflows/beta.yml) at that
   commit. It pins Rust 1.99.0, checks format, Clippy and tests, scans the locked
   dependencies and reachable Git history, builds one archive and verifies its
   checksum. It runs that archive's binary in a container with no Rust toolchain
   or external network: validate, ingest, start, shut down, restart, inspect and
   export using the same DB. If a check fails, fix it and build a new candidate.
3. Review the output `pockettrace-<version>-linux-x86_64.tar.gz` and its SHA-256
   sidecar. The archive contains the binary, sample snapshot, quickstart, MIT
   license and notices from the locked Linux dependency graph, including the
   bundled SQLite attribution. Review notices before redistribution; the script
   does not replace that review.
4. Confirm private reporting configuration and the feedback link. After explicit
   approval, tag the verified commit and attach the exact CI archive and checksum
   to the GitHub **pre-release**. Do not rebuild it or claim other platforms are
   supported.

Local package rehearsal (Rust 1.99.0, Bash and Python 3 on Linux x86-64):

```sh
bash scripts/package-beta.sh
(cd target/beta && sha256sum -c pockettrace-0.2.0-beta.1-linux-x86_64.tar.gz.sha256)
```

For a bad release, halt further distribution and tell testers which artifact is
withdrawn. Stop the local server before switching binaries, keep the old artifact
by its checksum, and restore a verified SQLite backup if needed. Never delete a
user's DB during rollback. For older versions, keep the loopback and private data
directory limits in mind.

## Versioning

- Patch: bug fixes, docs, tests, small internal polish.
- Minor: backwards-compatible CLI/UI/documentation additions.
- Major: snapshot/schema or CLI/API breaking changes.
