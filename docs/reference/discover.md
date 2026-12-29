# Discover

`server/discover` is the mandatory first call for a `2026-07-28` client. The service speaks that
revision with no sessions; `initialize` is served as fallback compatibility for older harnesses
(`2025-11-25` or `2025-06-18`, never the native revision) and creates no state. Every call is
self-contained. A `tools/list` call
answers the same tool set with each tool's `inputSchema` ([tools.md](tools.md#discovery)). Source:
`src/discover.rs`, `src/transport.rs`; spec §3.1; #15.

## Result fields

| Field | Meaning |
|---|---|
| `supportedVersions` | `["2026-07-28"]` — the only revision served. |
| `capabilities.tools` | The MCP `tools` capability (an object on the wire). |
| `ttlMs` | Freshness window for this result; sent explicitly, not left to the client SDK. |
| `cacheScope` | `public` or `private`; always `public` today. |
| `resultType` | `complete` or `partial`; discover is `complete`. |
| `instructions` | Two-step schema guidance, the completeness marker, no Update, no sessions. |
| `_meta["ontograph/manifest"]` | The typed manifest below. |

## Manifest

Published under `_meta["ontograph/manifest"]`. It is compact, not a full ontology dump.

| Field | Meaning |
|---|---|
| `pack.id`, `pack.version`, `pack.digest` | Installed pack identity, derived at call time (see [Pack identity](#pack-identity)). |
| `counts.classes` | Distinct `rdf:type` objects in the store. |
| `counts.properties` | Distinct predicates in the store. |
| `counts.nodes` | Distinct subjects and objects. |
| `counts.edges` | Stored quads. |
| `tools` | `[{name, semantics}]` — **only the served tools**, the same set as [tools.md](tools.md). |
| `limits.max_page_bytes` | Declared page cap; 32,768 bytes. |
| `limits.state_handle_ttl_seconds` | State-handle lifetime; 900 seconds. |
| `policies.mode` | `strict` or `lenient`. |
| `policies.writes` | `disabled` or `enabled`; write mode is reported, not inferred. |
| `policies.undeclared_terms` | `refused` under strict, `flagged` under lenient. |
| `policies.violation_policy` | `fail`, `warn` or `quarantine`: the installation's policy for a batch that violates the shapes (default `fail`). A transform's request is bounded by this floor. |
| `capabilities.as_of` | True when `as_of` is served. See [tools.md](tools.md). |
| `capabilities.trace` | True when `trace` is served. |
| `capabilities.schema` | True when `schema` is served (it always is). |
| `capabilities.transform` | True only when writes are enabled; `transform` is served but refuses while writes are off. |
| `graphs.scope` | `per-call`: every read takes a `graphs` attach set; the service holds no workspace. See [tools.md](tools.md). |
| `graphs.default` | `urn:graph:default`: the graph a read sees when `graphs` is omitted. |
| `graphs.installed` | One entry per graph carrying a pack binding: `{iri, role, pack: {id, version, digest}}`. `role` is `schema` when the graph declares classes or properties, else `data`. A store seeded with `install --graph <iri>` lists each graph with its own pack digest; `pack` remains the top-level identity of the default graph (or the first installed graph when the default graph is unbound). |
| `validation` | `unvalidated` or `validated`. `validated` means shapes with `role: shapes` were checked and the batch had zero violations; a bare shape triple is not a result. |
| `refusals` | The pack's declared import exclusions, `[{iri, reason}]`: loadable caveats, also echoed by the install report. An unused refusal refuses the install. |

**The rule.** The manifest lists only tools the dispatch table actually serves, and a capability
flag is `true` only when the corresponding tool is served. A tool the service cannot call must not
be advertised. Source: ticket #80's served-set rule; spec §3.1.

Counts come from a store snapshot at call time, so an empty store still discovers.

## Pack identity

Pack identity is derived at call time, not supplied verbatim by the deployment. Source: `config_for`
in `src/bin/ontograph.rs`; #66, #76.

- `pack.digest` is the **#66 binding**: the `urn:graph:pack:<sha256 hex>` the loader recorded for
  `urn:graph:default`, published as `sha256:<hex>`. This is the digest authority; the sidecar's
  digest is checked against it, never trusted in its place.
- `pack.id` and `pack.version` come from the install sidecar (`pack.json` beside the store).
- A binding and a sidecar whose digests disagree publish `id` = `mismatch`, `version` = `mismatch`
  and `digest` = `sha256:mismatch`. The disagreement is disclosed, never hidden behind a plausible
  digest.
- A store with no pack binding publishes `id` = `unconfigured`, `version` = `unconfigured` and
  `digest` = `sha256:unconfigured`. A store that has a binding but no sidecar keeps the real
  `digest` and publishes only `id`/`version` as `unconfigured`.

`unconfigured` and `mismatch` are **reserved identity values, not pack names**. A client must not
display them as a pack id or version, join on them, or treat either as an installed pack: they mean
"no pack identity is known" and "the two identity sources disagree" respectively.
