# Security policy

We accept reports for the latest published PocketTrace beta. It is a local,
single-user tool: the server is unauthenticated on loopback. Do not expose it
through a proxy or tunnel, or treat the local UI as isolation from other users
who can reach that endpoint. The database stores raw trace data and the Markdown
exporter is not a general-purpose sanitizer. The scope, evidence and known
limits of the last security review are in [the security review](docs/SECURITY-REVIEW.md).

## Report a vulnerability privately

Use GitHub's [private vulnerability reporting](https://github.com/dfc-coder/pockettrace/security/advisories/new)
if it is available. If it is disabled, open an issue asking for a private channel
**without any details about the vulnerability**. Do not post the report publicly.

Include the PocketTrace version, operating system, impact, and steps to reproduce
with synthetic data. Do not send real credentials, snapshots, SQLite databases,
or unredacted payloads. See [safe sharing](docs/SAFE_SHARING.md) before attaching
evidence. For ordinary product feedback, use the [beta guide](docs/BETA.md#send-feedback).
