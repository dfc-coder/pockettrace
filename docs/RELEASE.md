# PocketTrace release policy

PocketTrace stays boring: small releases, clear version bumps, and no hidden breaking changes.

## Versioning

- patch: bug fixes, docs, tests, small internal polish
- minor: backwards-compatible CLI/UI/documentation additions
- major: snapshot/schema or CLI/API breaking changes

## Release checklist

- [ ] `cargo fmt`
- [ ] `cargo test`
- [ ] `cargo clippy -- -D warnings` if available
- [ ] verify `pockettrace --version`
- [ ] verify `pockettrace help`
- [ ] verify a real ingest/list/search/export flow
- [ ] confirm docs still match behavior
- [ ] confirm export sharing guidance is accurate
