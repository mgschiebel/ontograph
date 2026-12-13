# Discover

`server/discover` is the mandatory first call. The service speaks MCP revision `2026-07-28` with
no sessions and no `initialize` handshake; every call is self-contained. Source:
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
| `_meta["graph-rag/manifest"]` | The typed manifest below. |

## Manifest

Published under `_meta["graph-rag/manifest"]`. It is compact, not a full ontology dump.

| Field | Meaning |
|---|---|
| `pack.id`, `pack.version`, `pack.digest` | Deployment-supplied pack identity. |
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
| `capabilities.as_of` | True only when `as_of` is served. It is not served today. |
| `capabilities.trace` | True when `trace` is served. |
| `capabilities.transform` | True only when writes are enabled; `transform` is served but refuses while writes are off. |
| `validation` | `unvalidated` or `validated`; a shape triple is not a validation result, so today it is `unvalidated`. |

**The rule.** The manifest lists only tools the dispatch table actually serves, and a capability
flag is `true` only when the corresponding tool is served. A tool the service cannot call must not
be advertised. Source: ticket #80's served-set rule; spec §3.1.

Counts come from a store snapshot at call time, so an empty store still discovers. Pack identity
comes from the deployment configuration (the pack loader).
