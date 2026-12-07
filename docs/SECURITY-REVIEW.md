# Security review: 0.2.0-beta.1 candidate

This is a scoped review of a local, single-user tool, with the evidence behind
each statement. It is **not** an OWASP certification and does not claim OWASP
compliance. A clean scan or test run is not proof of security.

- Reviewed: PocketTrace at `6fced71` (develop), then the fixes made in response,
  which are part of the commit that adds this file.
- Method: threat model, reading of the HTTP, storage, export, CLI and CI code,
  abuse tests run against a real release binary on loopback, an independent
  read-only review (it ran requests too), and a second independent review of the
  fixes. All tests used synthetic data on `127.0.0.1` and no external target.
- Platform: Linux only. Windows and macOS were not reviewed for security.
- GitHub private vulnerability reporting was off during the review and was enabled
  afterwards (confirmed through the GitHub API on 2026-12-07).

## Assets, trust boundaries, abusers

Assets: the trace database (payloads may hold prompts, tool arguments, personal
data and secrets), the user's terminal, exported Markdown that may be shared, and
the integrity of what the inspector shows.

| Boundary | Untrusted input | Reaches |
| --- | --- | --- |
| Loopback HTTP port | Any local process, any web page in the user's browser (CSRF, DNS rebinding, no-cors requests) | Ingest, inspector, SSE, shutdown |
| Snapshot JSON (HTTP or `ingest`) | Ids, names, statuses, payloads | SQLite, HTML, URLs, terminal output, Markdown |
| HTTP parser | Raw bytes from any local client | Request handling, worker pool |
| Files on disk | `.pockettrace/` and `--db-path` contents and permissions | SQLite parser, readers of the data |
| CI and release | Dependencies, downloaded tools, workflow inputs | Published archives |

Out of scope by design: other users of the same machine. The server has no
authentication (see Accepted risks).

## Findings and status

Severity is the reviewers' estimate for a local tool. "Parent" marks findings
found by the author during testing rather than by the independent reviewer.

| ID | Sev | Finding | Status |
| --- | --- | --- | --- |
| R1 | Medium | `list`/`search` printed ids, apps, statuses and names raw: ESC, BEL and C1 sequences reached the terminal (confirmed by `od -c`). | Fixed: escaped with `single_line`; validation, conflict and not-found errors too. |
| R2 | Medium | Markdown export redacted only 10 key substrings and missed `api-key`, `private_key`, `credentials`, `Auth`, bearer values and URL credentials. | Improved, still partial: normalized keys, more needles, bearer/`Authorization:`/URL-credential string values. |
| R3 | Low | Export let U+009B, U+202E and similar through inside JSON strings. | Fixed: escaped as `\uXXXX` (surrogate pairs above U+FFFF). |
| R4 | Low | `www.evil.com` as a trace name renders as an autolink in a Markdown viewer. | Not fixed. |
| R5 | Low | Requests without `Origin` (including cross-site no-cors GETs such as `/api/events`) were accepted; availability impact only, no CORS headers so no data read. | Mitigated: `Sec-Fetch-Site` `cross-site`/`same-site` gets 403. Browsers that do not send the header are not covered. |
| R6 | Low | Host/Origin allowlists hard-coded port 4319 whatever the bind port. | Fixed. |
| R7 | Low | Parser was looser than RFC 9110: no `Host` accepted, first `Host`/`Origin` only, `Host : x`, `Content-Length: +N`. | Fixed: one `Host` required, duplicates and bad names rejected, digits-only length. |
| R8 | Low | Valid input produced 500: `duration_ms` above `i64::MAX`, huge `?page=`. | Fixed (400 and clamp). |
| R9 | Low | Parent: `POST /api/snapshots?x=1` skipped the content-type gate and the parse, then returned 500. | Fixed: routing uses the path without the query. |
| R10 | Low | Default DB only rejected group/other-*writable* files; `--db-path` created world-readable files and skipped all checks. | Fixed for creation and the default path (no group/other access). Existing explicit-path files and symlinks are not checked. |
| R11 | Low | Parent: 400 reasons echoed the offending sender value (`invalid type: string "SECRET"`), contradicting the contract. | Fixed. Ids and conflicting ids are still echoed (escaped), as documented. |
| R12 | Info | Missing `Cache-Control`, CORP, CSP `base-uri`/`form-action`. | Fixed. |
| R13 | Info | Supply chain: `cargo install cargo-audit` and `rustup` fetched without a hash; archives and checksum come from the same job; no signing or provenance. | Not fixed. |
| R14 | Info | SDK error display does not strip bidi characters in all four SDKs. | Not fixed; fixed-address, no-redirect behavior verified by reading. |

### Accepted risks (by design or deferred)

- **No authentication (A01).** Any local user or process can read the inspector,
  post snapshots, or stop the server through `POST /api/shutdown`; a process that
  binds the port first receives SDK snapshots. The database is `0600`, which does
  not stop access through the HTTP port. Do not run it on a shared machine.
  Evolution path if needed: a token header or a Unix socket mode.
- **Idle-connection exhaustion.** 8 workers serve requests. Eight connections that
  send nothing block other requests until their read timeouts expire (a health
  check timed out at 3 s and succeeded about 5 s in); with 80 stalled connections
  the server answers `503` quickly. It recovers by itself. Local only.
- **Unbounded growth.** Re-posting an identical trace with new spans appends
  spans, so one trace can grow without a cap, and `LIKE` search scans every
  payload column.
- **Data at rest and shared copies.** The database and the UI are unredacted.
  Export redaction is key- and pattern-based: free text such as a shell command
  containing `X-Api-Key: ...` is not redacted. Read
  [safe sharing](SAFE_SHARING.md) before sharing an export.
- **Cross-site navigation is blocked.** A link from another website or another
  local port now gets 403 (`Sec-Fetch-Site`); type the address instead.

## OWASP Top 10 (2021) applicability

| Category | Result |
| --- | --- |
| A01 Broken Access Control | Applies. No auth by design (accepted); cross-site and DNS-rebinding access blocked, tested. |
| A02 Cryptographic Failures | Applies as sensitive-data exposure: plaintext loopback HTTP, unredacted storage, partial export redaction. No TLS or crypto in scope. |
| A03 Injection | Applies. SQL is parameterized; HTML is escaped; terminal and Markdown injection were found and fixed (R1, R3); R4 open. |
| A04 Insecure Design | Applies. Limits on size, depth, counts and workers exist; R8 fixed; exhaustion and growth accepted. |
| A05 Security Misconfiguration | Applies. Headers, allowlists, parser strictness and file modes fixed (R5 to R7, R10, R12). |
| A06 Vulnerable Components | Checked: `cargo audit` (both lockfiles), OSV-Scanner and Trivy report none today. npm has no runtime dependencies; Go SDK has none. |
| A07 Identification and Authentication Failures | Does not apply: no accounts or sessions. |
| A08 Software and Data Integrity Failures | Partly: no auto-update or code deserialization; an untrusted `.pockettrace` is now rejected if group/other accessible; release provenance open (R13). |
| A09 Logging and Monitoring Failures | Does not apply as a product control: stderr logs only; payloads are never logged (checked). |
| A10 Server-Side Request Forgery | Does not apply: the server makes no outbound requests; SDKs post only to `127.0.0.1`. |

ASVS, API Security and LLM Top 10 were not mapped.

## Evidence

Controls confirmed by running requests against the release binary (before and
after the fixes where relevant):

- Host and Origin: 403 for suffix, prefix, userinfo, case, trailing dot, other
  port, `null`, `https`, IPv4 forms; no CORS headers on any response; preflight
  gets no allow headers.
- CSRF: `text/plain`, form and multipart posts get 415; any `Origin` mismatch gets
  403; `/api/shutdown` is not reachable from another origin.
- Parser: 16 KiB header cap, 2048 path cap, 1 MiB body cap, `Transfer-Encoding`,
  duplicate and malformed `Content-Length`, obs-fold and bare-LF cases, pipelined
  bytes ignored.
- HTML: hostile names, ids, queries and payloads (`<script>`, `onerror`, attribute
  breakers, `javascript:` URLs) were escaped on the index, partial and detail
  pages; ids with `/`, `?`, `#`, `..` and quotes round-trip through percent
  encoding.
- JSON depth above 120 is rejected with 400, spans deeper than 128 are rejected,
  caps on traces (100), spans (5000) and payload fields (100 KiB) hold.
- Deletion: marker strings were absent from every file in `.pockettrace/` after
  `delete`.
- Scanners (`~/.config/secure-dev/secure-check`, run again on the final tree):
  Semgrep 128 rules on 72 files, 0 findings; Gitleaks 38 commits, no leaks;
  OSV-Scanner no issues; Trivy 0 vulnerabilities; `cargo audit` clean.
- Tests: 116 Rust tests pass twice, plus clippy `-D warnings`, formatting, the
  release smoke check, and the Python, TypeScript and Rust SDK suites and demos
  against the release binary. New regression tests were mutation-checked: the
  fix was reverted and the test failed.

## Not verified

- No browser was run: CSRF with real forms, `<img>` cross-site requests, rebinding
  with a real DNS server and the effect of `Sec-Fetch-Site` in each browser were
  tested only by sending the same headers.
- The Go SDK was not run (no Go toolchain here); it sends a `Host` header, so the
  stricter parser is not expected to affect it. CI covers it.
- Windows file permissions and ACLs, macOS, and the non-Unix code paths of the
  new permission helpers (only read, not built).
- The HTTP parser was not fuzzed; about 50 hand-built requests were tried.
- Symlink and TOCTOU races on `--db-path`, and the CI run, repository settings and
  publishing steps.
- Report reproducibility depends on the synthetic payloads used; real traces may
  contain secret shapes the redaction does not recognize.

## Trace graph page

The graph page renders stored trace content, which any local producer controls, in the user's browser.
Trust boundary: the trace store to the browser session. Controls: the data is embedded as a JSON block with
`<`, `>`, `&`, U+2028 and U+2029 escaped; display strings use the CLI's control and bidi escaping; page scripts write
only with `textContent`, never parse markup and never set `style` attributes; the route is a read-only GET behind the
existing Host, Origin, Fetch Metadata, `no-store`, CSP, CORP and `nosniff` protections; no write route, dependency
or CSP exception was added. Resource use is bounded by an iterative layout, a 500-card first paint and a 5,000-card
ceiling.

Evidence: Rust tests for the route, headers, id routing and the escaping of a `</script>` name, separators and bidi
characters; Node tests for the pure logic; and a local Chromium run (`scripts/graph-check.cjs`) that loaded hostile
names and payloads and recorded zero CSP violations, zero console errors and zero dialogs. Not verified: other
browsers, browser extensions, and assistive technology beyond the ARIA structure checked in that run.
This review makes no compliance claim.
