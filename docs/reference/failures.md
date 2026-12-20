# Failures

Four outcomes are answers and one is a protocol fault. A refusal is an envelope the agent can
correct; a fault is not. Source: `src/tools.rs`, `src/query.rs`, `src/page.rs`,
`src/transport.rs`; spec §§3.3–3.4.

| Outcome | Carrier | `status` / JSON-RPC | Corrective hint |
|---|---|---|---|
| Answer | tool result | `ok` | — |
| Nothing on a sanctioned path | tool result | `no_results` | none; the graph simply has nothing |
| No trace path | tool result | `no_path` | `note` names the missing type or predicate and points at `describe` |
| Recoverable rejection | tool result | `refused` | `note` carries the hint |
| Genuine fault | JSON-RPC error | `-32603` (or `-32700`/`-32600`/`-32601`/`-32602`) | error `message` |

## `no_results` vs `no_path`

`no_results` means the graph has nothing on a sanctioned path: `describe` or `explain` on an
unknown term, `query` with no matching row. `no_path` means a reachable-but-unsanctioned gap in a
`trace`: its `note` names the missing type or predicate and points the agent at `describe`. They
are distinct answers, never interchangeable. Source: spec §3.3.

## Refusals

A refusal is a normal result with `status: "refused"`, empty facts/citations/path, and the hint in
`completeness.note`. The hint is the corrective action, not a restatement of the error. The hint
strings below are illustrative, not verbatim server output: they name the corrective action, but
the exact wording and punctuation are not pinned by the contract. Read the served text from
`completeness.note` rather than matching these strings.

| Situation | Hint |
|---|---|
| Query uses an undeclared term under strict policy | `declare the term in the installed pack or use lenient mode` |
| Query uses SPARQL Update | `use SELECT for reads; writes go only through the transform tool` |
| Query uses `SERVICE` or `FROM`/`FROM NAMED` | remove federation and query the installed graphs |
| Result exceeds the 100-row cap | `add LIMIT 100 or fewer to choose a bound, or narrow the pattern with a FILTER` |
| Row cannot be cited (no pack binding / digest) | `load the graph through the pack loader before querying it` (or the specific binding fault) |
| `graphs` is an empty array | omit `graphs` to read `urn:graph:default`, or name at least one graph |
| `graphs` names a service graph (`shapes`/`quarantine`/`provenance`) | attach data graphs; service graphs are read by the service, not attached |
| Attached graph carries uncitable data | `attach only a graph with a pack binding or a current per-quad assertion, or write it through transform` |
| `graphs` entry is not an absolute IRI | name each graph with its absolute IRI |
| `as_of` with both `version` and `at`, or neither | pin one: a commit version or an RFC3339 instant |
| `as_of` version the store does not have | use a version between 1 and the current head |
| `as_of` instant with an offset or not RFC3339 | write the instant as YYYY-MM-DDTHH:MM:SS(.fff)Z |
| Single fact larger than the usable page body | `narrow the request or use shorter text so one fact fits, or raise the page size` |
| `explain` by `iri` larger than the page cap | `narrow the request: explain one assertion at a time` |
| Page cap leaves no usable body | `raise the page size above the envelope reserve, or narrow the request` |
| Expired state handle | `repeat the original request to page the result again` |
| Unknown state handle | `repeat the original request to start a fresh result` |
| Unknown cursor | `continue with both the handle and the next_cursor the previous page returned` |
| `trace` beyond depth 4 | `trace from or to an entity within 4 edges of the answer` |
| `trace`/`explain` given no direction or both | pass exactly one of `from`/`to` (or `iri`/`from`) |
| `transform` while writes are disabled | `writes are disabled for this deployment` |
| `transform` carrying an `approval` field | `approval is not a transform field; assert approval as its own dated assertion` |
| Unsupported transform policy | `unsupported policy "...": use "fail", "warn" or "quarantine"` |
| `transform` instant with an offset or not RFC3339 | write `at`/`valid_from`/`valid_to` as YYYY-MM-DDTHH:MM:SS(.fff)Z |
| Unsupported extraction trust | `unsupported extraction trust "...": use "curated" or "machine-extracted"` |
| Transform rejected by policy | the recorded violations, zero state committed |
| Duplicate transform id | `duplicate transform id <id>: replay rejected without effects` |
| Stale `expected_head` | `stale expected_head: expected X, actual Y; rebase and retry` |

Source: `query_failure`, `page_failure`, `refusal`, and `TransformTool::handle` in
`src/tools.rs`; `PageError::hint` in `src/page.rs`.

## Protocol faults

Only a genuine fault becomes a JSON-RPC error; it never has an envelope and never drops the
stream on a single bad frame.

| Code | Situation |
|---|---|
| `-32700` | The frame is not one JSON object: malformed JSON, or valid JSON that is not an object (array, string, number). The reply carries `id: null`. |
| `-32600` | The frame is a JSON object but has no `method`. The reply echoes the request `id`. |
| `-32601` | Unknown method; `initialize` is served as a compatibility handshake. |
| `-32602` | `tools/call` has no tool name, or names a tool the service does not serve. |
| `-32603` | A tool argument is malformed, or the store fails while serving. |
| `-32020` | HTTP only: the `MCP-Protocol-Version` header and the request's `params._meta` version are both present and disagree. Returned as HTTP 400. |
| `-32001` | Coordinator cap only (stdio shim): the store's coordinator already has 64 connections, or this connection reached its 10,000-request cap. The reply carries `id: null` when the shed connection had not sent a frame yet, else the capping frame's `id`. The connection then ends; the shim exits non-zero and never reconnects, so a later shim starts a fresh session. Source: `src/coordinator.rs`, `src/transport.rs`; #85. |

The HTTP listener also refuses at the transport layer, without a JSON-RPC envelope: `403` for a
present non-loopback `Origin`, `408` on a read timeout, `413` for a body over 1 MiB, `415` for a
missing/non-JSON `Content-Type`, and `431` for headers over 16 KiB. Source: `src/http.rs`; #89.

A refusal is **never** `-32603`; a fault is **never** a `refused` result. Source: `src/transport.rs`,
`src/http.rs`; spec §3.4.
