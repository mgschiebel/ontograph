# Security policy

## Scope

Ontograph 0.2.0 is a **local, single-user** service: stdio, or Streamable HTTP bound to loopback
only, with no TLS, no authentication and no remote access. The same-uid boundary on the store
directory and runtime socket is the security boundary. A report that assumes remote exposure is out
of scope for this release, but a report that breaks the local boundary is not.

In scope, for example:

- a payload or manifest that escapes the pack directory, is fetched from the network, or commits
  state before verification;
- a store or runtime path that is written outside its directory, or a lock/socket that another uid
  can hijack;
- a citation, validity or provenance read that reports support that does not exist;
- a `--http` bind that is possible on a non-loopback address.

## Reporting

Use GitHub's private vulnerability reporting on this repository (Security → Report a
vulnerability). Please do not open a public issue for a suspected vulnerability.

Include the version (`ontograph --version`), the command or MCP call, and the store/pack inputs
needed to reproduce. Expect an acknowledgement within a week.

## Known limitations (not vulnerabilities)

No TLS or auth; `initialize` is fallback compatibility only (no session); writes disabled;
unbounded history; no logs. See the README's status section and `docs/operator/manual.md`.
