# Safe sharing

PocketTrace exports can include raw payload data from local runs.

## Before sharing

- Review the Markdown export before attaching it anywhere.
- PocketTrace redacts conservative sensitive keys and credential-like strings in payload JSON in Markdown exports only.
- Markdown exports omit source text in trace attributes and report how many source entries they omitted.
- Raw local DB data, viewer pages, and search results remain unredacted.
- The database and viewer still show stored source text; source redaction is partial.
- Export redaction is helpful, not complete sanitization.
- Prefer sharing only the single trace needed to answer the question.
- Do not treat exports as fully sanitized; review them first.

Deleting a trace or all traces removes records from the active SQLite database
on a best-effort basis. Deletion does not remove copies in exports, backups,
filesystem snapshots or other filesystem copies, and is not a forensic guarantee.
Review and securely handle each copy separately.

## What not to do

- Do not upload traces to cloud services.
- Do not enable telemetry or background sync.
- Do not assume CI artifacts are private unless the CI system is private.
- Do not share data you would not paste into a ticket.

## Recommended use

- Export one trace to Markdown for local review.
- Attach it to a PR only when the contents are safe.
- Use CI artifacts intentionally and with least-privilege access.

## Current posture

PocketTrace stays local-first. There is no hosted sharing flow yet, so safe sharing is a manual review step.
