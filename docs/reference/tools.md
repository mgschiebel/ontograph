# Tools

The service serves seven tools today: `query`, `as_of`, `describe`, `schema`, `trace`, `explain`
and `transform`. `ask` and `validate` are named in the spec's eight-tool list but are **not served** and
are not documented here as available. There is no Update tool. Source: `src/tools.rs`
(`service_registry`); spec §3.2; ticket #80's served-set rule.

<!-- docs-contract:served-tools -->
query
as_of
describe
schema
trace
explain
transform
<!-- /docs-contract:served-tools -->

Each call is `tools/call` with `{"name": "<tool>", "arguments": {...}}`. There is no session;
the first call is `server/discover`. `initialize` is fallback compatibility for pre-2026-07-28
harnesses, answered with `2025-11-25` or `2025-06-18`, never the native revision; it creates no
state. Arguments are ordinary JSON.

## Discovery (`tools/list`)

A server that declares the `tools` capability must answer `tools/list` (MCP tools §
"Capabilities"), so this service does. The result is the manifest's served set, in the manifest's
order, with each tool's JSON Schema:

```json
{"resultType": "complete", "ttlMs": 60000, "cacheScope": "public",
 "tools": [{"name": "describe",
            "description": "Details on one class or predicate: …",
            "inputSchema": {"type": "object", "required": ["iri"], "properties": {"iri": {"type": "string"}}}}]}
```

`description` is the same sentence the manifest publishes as `semantics`; `inputSchema` is the
argument shape described on this page. The set is static — it does not vary by caller or between
calls — so the result carries the discover TTL and a `public` scope. Every `tools/call` result
carries `resultType: "complete"` at the top level, beside the envelope and its carrier copies.

## Attach scope (`graphs`)

Every read — `query`, `describe`, `trace`, `explain` — accepts `graphs: ["<graph IRI>", …]`, the
per-call attach set (spec §10.3). Omitting it reads `urn:graph:default` only. A read sees the union
of its attached graphs; each row keeps the citation of the graph it came from, and nothing is
ranked or joined across graphs. `urn:graph:shapes`, `urn:graph:quarantine` and
`urn:graph:provenance` are service structure and cannot be attached, and an empty array is refused.
There is no graph registry: attaching a graph with no quads is `no_results`, and a `transform`
write with `graph: <iri>` creates it. An attached graph with data that can be cited neither by a
pack binding nor by a current assertion refuses the whole read, naming the graph. `server/discover`
reports the mechanism as `graphs.scope: "per-call"` with the default graph. Declaration checking
is installation-wide over installed **data** graphs: a term declared in one counts as declared even
when that graph is not attached — the attach set scopes data, not the vocabulary. A declaration
carried only by a service graph does not count. A page continuation
follows the page's own state and takes no `graphs`. An `explain` of a direct assertion IRI is a
provenance record, read by IRI and not scoped by the attach set (#87 scopes provenance reads).

## Pin (`version` / `at`)

`describe`, `trace` and `explain` accept the same pin as `as_of`: exactly one of `version` (a
commit number) or `at` (an RFC3339 **UTC** instant), omitted for the current state. A pin is the whole
dataset at that commit (spec §4.2), so a later commit is invisible and validity is read at the
pin's own instant, never at now. The resolved pin rides in `_meta["ontograph/as_of"]`, the same
shape `as_of` reports. An assertion whose first commit is later than the pin does not exist at the
pin: it is neither data nor a retracted row, and an `explain` of its record IRI is `no_results`. A
time before the first commit is `no_results`; a version the store does not have, or both `version`
and `at`, is refused. A page continuation follows the page's own state and takes no pin.

## `query`

Bounded, read-only SPARQL. One of:

| Argument | Type | Meaning |
|---|---|---|
| `sparql` | string | A `SELECT` query over the supported subset ([sparql-subset.md](sparql-subset.md)). |
| `graphs` | string[] | Attach set: the graphs this read is scoped to (see above); omitted means `urn:graph:default`. |
| `handle` + `cursor` | string, string | Continue a paged result; neither `sparql` nor the original query is sent. |

The service refuses before reading the store: SPARQL Update, `SERVICE`, `FROM`/`FROM NAMED`
federation, and constructs outside the bounded subset. `LIMIT` may ask for fewer rows but never
more than 100. The exact grammar is not frozen (spec §3.2). Undeclared terms are refused under
strict policy and answered-and-flagged under lenient policy, naming the term.

## `as_of`

The bounded `query` over a pinned commit snapshot (spec §4.2).

| Argument | Type | Meaning |
|---|---|---|
| `sparql` | string | A `SELECT` query over the same supported subset as `query`. |
| `version` | integer | Pin a commit version. A version is the whole dataset at that commit. |
| `at` | string | Pin an RFC3339 **UTC** instant (a `Z` suffix; instants compare in a canonical fixed-width form, so an offset or any non-UTC spelling is refused). |
| `graphs` | string[] | Attach set, as on every read; omitted means `urn:graph:default`. |
| `handle` + `cursor` | string, string | Continue a paged pinned result. |

Exactly one of `version`/`at`. Validity is evaluated at the pin's own instant, never at now, so
commit N+1 is invisible; an instant resolves to the greatest commit version at or before it (spelled
differently, the same instant compares equal), and a time before the first commit is `no_results`.
A version the store does not have is refused. The resolved pin rides in the result's meta as
`_meta["ontograph/as_of"]`; the pinned reads `describe`, `trace` and `explain` report it in the same
shape. It carries `version` (the commit
that answered), `committed_at` (that commit's own record time — never the request) and `validity_at`
(the instant validity was read at: the commit's time for a `version` pin, the requested `at` for a
time pin). The install is itself a pinnable commit, so an `at` between the install and the first
transform resolves to the install snapshot.

## `describe`

| Argument | Type | Meaning |
|---|---|---|
| `iri` | string | Absolute IRI of one class or predicate. |
| `graphs` | string[] | Attach set: the graphs this read is scoped to (see above); omitted means `urn:graph:default`. |
| `version` / `at` | integer / string | Pin the read to a commit (see *Pin*). |

Returns its instances/predicate uses and the properties or domain/range it carries, with
graph-level pack citations. An unknown term is `no_results`.

## `schema`

The declared vocabulary of the attach set: one fact per declared class or property, with its
`rdf:type` and any `rdfs:domain` / `rdfs:range`, so a skill can learn the terms before querying.
Paged like `query` and pinnable like `describe`; a store with no declarations is `no_results`.

| Argument | Type | Meaning |
|---|---|---|
| `graphs` | array of string, optional | Attach set; omitted means `urn:graph:default` only. |
| `version` / `at` | integer / string, optional | The pin; at most one, omitted means now. |
| `handle` / `cursor` | string, optional | Continue a paged result. |

Each fact is one term's statements joined by ` ; `, type first then domain and range, e.g.
`<…/Component> <…/type> <…/Class> ; <…/Component> <…/domain> <…/Story>`. `ontology_terms` lists the
term IRIs on the page. A term declared only in a graph outside the attach set is not listed.

## `trace`

| Argument | Type | Meaning |
|---|---|---|
| `from` | string | Walk an outgoing path from this entity. |
| `graphs` | string[] | Attach set: the graphs this read is scoped to (see above); omitted means `urn:graph:default`. |
| `to` | string | Walk a reverse path into this entity. |
| `handle` + `cursor` | string, string | Continue a paged path. |
| `version` / `at` | integer / string | Pin the walk to a commit (see *Pin*). |

Exactly one direction. The walk is bounded at depth 4; an edge beyond the bound is a refusal, not
a truncation. A stale or retracted edge stays in the path and is marked. No reachable path is
`no_path`, with a note naming the missing type or predicate — or saying the start entity is absent
from the attached graphs — and pointing at `describe`. An attach set with no data at all is
`no_results`, not a path gap.

## `explain`

| Argument | Type | Meaning |
|---|---|---|
| `iri` | string | Provenance/derivation for a node or assertion. A node follows the attach set; a direct assertion IRI is read by identity and is not scoped (spec §10.4). |
| `graphs` | string[] | Attach set: the graphs this read is scoped to (see above); omitted means `urn:graph:default`. |
| `from` | string | A path answer, the same walk as `trace`. |
| `handle` + `cursor` | string, string | Continue a paged path explanation. |
| `version` / `at` | integer / string | Pin the answer to a commit (see *Pin*). |

Pass exactly one of `iri`/`from`. An unknown entity is `no_results`. The `from` form pages like
`trace` when the path exceeds the page cap. The `iri` form is one record, not a pageable span: a
single explanation over the cap is refused with a narrowing hint rather than sent whole.

## `transform`

Opt-in write. Disabled by default; when disabled the call returns a `refused` result. Enable it per
installation with `ontograph install --writes enabled`, which is recorded in the sidecar and
advertised by `discover` (`policies.writes`, `capabilities.transform`). Enabling writes does not
relax the write-time gate: an undeclared predicate or class, or an object of the wrong kind against
a declared `rdfs:range`, rejects the whole batch with zero state. Approval is **not** a field: it is
its own dated `urn:tg:approves` assertion (see [graph-model.md](graph-model.md#approval)).

| Argument | Type | Meaning |
|---|---|---|
| `actor` | string (IRI) | The assertor; required. |
| `client_id` | string | Client-supplied idempotency key. |
| `expected_head` | integer, optional | CAS base; omitted means the current head. |
| `policy` | string | `"fail"` rejects the whole transform; `"warn"` commits and records the violation; `"quarantine"` commits the batch to `urn:graph:quarantine` and no target graph, and refuses a request carrying `retract`/`reinstate`. The installation floor bounds the request; the effective policy is recorded. |
| `at` | string (`xsd:dateTime`) | Activity `prov:startedAtTime`. |
| `valid_from` | string (`xsd:dateTime`) | Truth interval start. |
| `valid_to` | string (`xsd:dateTime`), optional | Truth interval end; absent means open-ended. |
| `assert` | array | Assertions to add; each `{subject, predicate, object, graph?}`. |
| `retract` | array of string | Assertion IRIs to invalidate. |
| `reinstate` | array of string | Assertion IRIs to reverse. |
| `trust` | string, optional | `"curated"` (default) or `"machine-extracted"`. |

`at`, `valid_from` and `valid_to` must be RFC3339 **UTC** instants (a `Z` suffix): instants are
compared in a canonical fixed-width form, so an offset or any non-UTC spelling is refused rather
than sorted wrongly.

An assertion `object` is either an IRI string or `{"literal": "...", "datatype"?:
"<iri>", "language"?: "<tag>"}`. A committed transform is `status: "ok"` with no facts; the
activity record carries its provenance.

## Response envelope

Every tool result is the same envelope. Source: `src/response.rs`; spec §3.3.

<!-- docs-contract:envelope-keys -->
status
facts
facts[].text
facts[].extractionTrust
citations
citations[].graph
citations[].assertor
citations[].validity
citations[].validity.from
citations[].validity.to
citations[].packDigest
citations[].extractionTrust
path
ontology_terms
completeness
completeness.returned
completeness.offset
completeness.total_matches
completeness.remaining
completeness.complete
completeness.handle
completeness.next_cursor
completeness.full_result_bytes
completeness.note
<!-- /docs-contract:envelope-keys -->

- `facts` are one per row, each with its own `extractionTrust` (`curated` or
  `machine-extracted`).
- `citations` carry graph, assertor, validity `{from,to}`, `packDigest` and `extractionTrust`.
  `packDigest` is the graph's bound digest, or `null` when a current per-quad assertion cites a
  graph that has no pack binding (ADR-0004).
  The citation array is not always parallel to `facts`: `describe` emits one fact per instance
  while citations split per distinct trust, and the whole citation array is kept when paged.
- `path` is `trace`'/`explain`'s ordered path; `ontology_terms` names the declared terms a
  refusal or answer refers to.
- `completeness.complete` is computed from the counts; a partial result is never presented as
  complete.

### MCP carrier

A `tools/call` `result` carries MCP's standard tool-result carrier **alongside** the envelope,
not instead of it: the six envelope fields stay at the top level, `content` is a single
`{"type": "text", "text": "<envelope JSON>"}` block, `structuredContent` is the same
envelope object, and `resultType` is `"complete"` (revision `2026-07-28` requires it on every
result). A refusal uses the same shape with `status: "refused"` and sets no `isError`.
A genuine fault stays a JSON-RPC error frame ([failures.md](failures.md)), and
`server/discover` carries no carrier. Source: `src/transport.rs` `tool_result_carrier`; ticket
#84.

### Status vocabulary

`status` is one of five tokens. Source: `src/response.rs` `Status`; spec §3.3.

<!-- docs-contract:statuses -->
ok
no_results
no_path
refused
error
<!-- /docs-contract:statuses -->

`error` is part of the envelope vocabulary but no served handler emits it as a result: a genuine
fault is a JSON-RPC error, never a result with `status: "error"`. See
[failures.md](failures.md).

## Pagination

`query`, `as_of` and `trace` page; `describe` and `explain` do not (see *Unpaged tools* below). For the
paging tools, output is bounded server-side. A result that does not fit one page is returned as a
marked partial page with a server-minted `handle` and an opaque `next_cursor`; the client continues
with both. `full_result_bytes` publishes the whole unpaged result's serialized size so receipt can
be verified. Source: `src/tools.rs`, `src/page.rs`, `src/response.rs`; spec §§3.3–3.4.

| Field | Meaning |
|---|---|
| `handle` | Opaque server-minted state handle; present only on a multi-page result. |
| `next_cursor` | Opaque continuation cursor, valid only with `handle`; absent on the final page. |
| `full_result_bytes` | Serialized size of the complete unpaged result, as a string. |
| `note` | Partial/final-page marker, or a `no_path`/`refused` hint. |

The declared page cap is 32,768 bytes with a 4 KiB envelope reserve (usable body 28,672 bytes);
a state handle lives 900 seconds. A large multi-entry result pages rather than refuses. A single
entry larger than the usable body, a page cap that leaves no usable body, an expired or unknown
handle, or an unknown cursor is a `refused` result with a narrowing hint — never a truncated
page.

### Unpaged tools

`describe` and `explain` return their whole result directly with `completeness.handle`: `None` and
`full_result_bytes`: `None`. They are not subject to the page cap and can exceed the declared
32,768 bytes. This is a known gap, stated rather than papered over: `describe` is unpaged, and
`explain` paging is #75. Source: `DescribeTool`/`ExplainTool` in `src/tools.rs`, `src/describe.rs`,
`src/explain.rs`.
