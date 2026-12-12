# How agents consume a graph service over MCP

Research for ticket 04 (`issues/04-research-mcp-agent-consumption.md`), compiled 12 December 2026.

**What "current spec" means here.** The newest published MCP revision is **`2026-07-28`**; the site's `latest` pointer and documentation index both lead with it, and a separate `draft` track exists. All protocol claims below cite that revision unless stated otherwise, with the page name and revision date. Living documentation (Claude Code, Anthropic API, OpenAI API) is undated and changes without notice; it is cited with an access date of 2026-12-12 and, where the vendor documents a version gate, the version is quoted. GitHub issues and repositories are cited with their creation or last-push dates.

A prior revision, `2025-11-25`, is still widely deployed; `2025-06-18` and earlier used an `initialize` handshake. The `2026-07-28` revision is a large break: it removes protocol-level sessions, makes every request carry its own version and capabilities, adds a mandatory `server/discover`, and moves the experimental Tasks feature out of core into an extension ([Key Changes, rev 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/changelog.md)).

---

## 1. Transports and deployment reality

### The current answer for a remote server: one Streamable HTTP endpoint

Streamable HTTP, as revised in `2026-07-28`, is a single HTTP endpoint that accepts POST. Every JSON-RPC request or notification is its own POST; the server answers each request with either one JSON object or an SSE stream **scoped to that request**, carrying request-related notifications and then the final response ([Streamable HTTP, rev 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http.md)). The same page lists what changed from `2025-03-26`–`2025-11-25`:

- The standalone `GET` stream endpoint is gone.
- Protocol-level sessions and the `Mcp-Session-Id` header are gone.
- SSE resumability (`Last-Event-ID`, event IDs, message redelivery) is gone. A broken stream loses the in-flight request; the client must re-issue it with a new request ID.
- `HTTP GET`/`DELETE` to the endpoint should return `405`; an incoming `Mcp-Session-Id` is ignored, not echoed.

Consequences for a service that wants cross-call state (a traversal cursor, a saved subgraph, an open transaction): the protocol no longer gives you a session to hang it on. The changelog's prescribed replacement is "explicit, server-minted handles passed as ordinary tool arguments" (SEP-2567), and the Tools page's non-normative "Stateful Tools" section describes exactly that pattern, including validating the caller's authorization against the handle on every call and stating the handle's lifetime in the tool description ([Tools, rev 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/server/tools.md#stateful-tools)).

### Required HTTP behaviour a remote server cannot skip

- `MCP-Protocol-Version` header on every POST, matching `_meta.io.modelcontextprotocol/protocolVersion`; mismatch is `400` plus `-32020` `HeaderMismatch`.
- `Mcp-Method` on all requests; `Mcp-Name` on `tools/call`, `resources/read`, `prompts/get`. These are "**REQUIRED** for compliance", with a Base64 sentinel scheme for non-ASCII values, and servers must validate header against body.
- `Accept: application/json, text/event-stream`; the client must support both response shapes.
- `Origin` validation on all connections (403 on an invalid present `Origin`), localhost binding for local deployments, and "proper authentication for all connections" ([Streamable HTTP § Security & Endpoint](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http.md#security--endpoint)).
- `X-Accel-Buffering: no` on SSE responses, and periodic SSE comment keep-alives for long-lived streams.

MCP clients are already there: Claude Code supports `--transport http`, treats `streamable-http` as an alias, tries HTTP first and falls back to SSE only against legacy servers ([Claude Code MCP docs](https://code.claude.com/docs/en/mcp), accessed 2026-12-12).

### SSE (HTTP+SSE) is deprecated, not merely "legacy"

The `2024-11-05` HTTP+SSE transport has been Deprecated since `2025-03-26`, and `2026-07-28` reclassified it under the formal lifecycle policy: new implementations **SHOULD NOT** adopt it, and it becomes eligible for removal "three months after SEP-2596 reaches Final" ([Deprecated Features, rev 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/deprecated.md); [Key Changes](https://modelcontextprotocol.io/specification/2026-07-28/changelog.md)). Claude Code's docs also label SSE deprecated and auto-upgrade to HTTP. Building an SSE-first server in late 2026 would be building on a removal candidate.

### stdio is the contrast, not the deployment

stdio is a client-launched subprocess: newline-delimited JSON-RPC over stdin/stdout, logs to stderr, shutdown by closing stdin ([stdio, rev 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio.md)). It has no header layer, so all metadata is inline. Its one interesting property for a microVM service is that the wire format is explicitly transport-agnostic — "the wire format … works unchanged over Unix domain sockets, TCP connections, or any similar channel" — but that is a statement about framing, not an invitation to invent a transport: custom transports should reuse the same framing and rules.

Practically, stdio is what almost every graph server in section 5 ships by default, and it is how Claude Desktop and Claude Code connect local tools. For a network-facing microVM service it is the wrong primary transport; at best it is a local debug harness.

### Long-running work on the wire

Two mechanisms exist, and they are easy to confuse:

1. **Progress notifications** on the request's own response stream: `notifications/progress` with a client-supplied `progressToken`, monotonically increasing `progress`, optional `total` and `message` ([Progress, rev 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/progress.md)). On Streamable HTTP, **closing the SSE stream is cancellation** — no `notifications/cancelled` is expected ([Streamable HTTP § Cancellation](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http.md#cancellation)).
2. **Tasks** (`io.modelcontextprotocol/tasks`), now a **Beta** extension "to Core": the server returns `resultType: "task"` with a durable `taskId`, TTL and poll interval; the client polls `tasks/get`, supplies mid-flight input via `tasks/update`, cancels via `tasks/cancel` ([Tasks extension overview](https://modelcontextprotocol.io/extensions/tasks/overview.md); stage from [Extensions Overview](https://modelcontextprotocol.io/extensions/overview.md), both accessed 2026-12-12).

There is **no protocol mechanism to stream partial tool *results***. `tools/call` returns one result; the SSE stream may carry progress and then the result. A traversal that would produce 100k triples incrementally cannot dribble them into the model through MCP itself.

Task support in hosts is thin. The official client matrix has almost no Tasks entries; Claude Code is the notable implementation, and its docs gate tasks on "protocol revision `2026-07-28`" plus Claude Code v2.1.304 or later, with further per-session rollout conditions ([Extension Support Matrix](https://modelcontextprotocol.io/extensions/client-matrix.md); [Claude Code MCP docs § MCP tasks that run on the server](https://code.claude.com/docs/en/mcp), accessed 2026-12-12). Design accordingly: bounded synchronous queries plus progress first; Tasks as an additive capability later.

---

## 2. Tools, resources, prompts

The spec is explicit about who controls each primitive:

| Primitive | Control | Spec framing | Protocol operations |
|---|---|---|---|
| Tools | **Model** | "model-controlled … the language model can discover and invoke tools automatically" | `tools/list`, `tools/call` ([Tools](https://modelcontextprotocol.io/specification/2026-07-28/server/tools.md)) |
| Resources | **Application** | "application-driven, with host applications determining how to incorporate context" | `resources/list`, `resources/templates/list`, `resources/read`, `subscriptions/listen` ([Resources](https://modelcontextprotocol.io/specification/2026-07-28/server/resources.md)) |
| Prompts | **User** | "user-controlled … explicitly select them for use", typically slash commands | `prompts/list`, `prompts/get` ([Prompts](https://modelcontextprotocol.io/specification/2026-07-28/server/prompts.md)) |

The Resources page names the exact use case that matters here — resources "allow servers to share data that provides context to language models, such as files, **database schemas**, or application-specific information" — and supports parameterised resource templates with argument completion.

### Which primitive suits which job

- **Graph queries → tools.** Only tools are model-invoked by design. Every comparable server in section 5 exposes query execution as a tool, including the ones that also model their schema as a resource.
- **Schema introspection → tools in current practice, resources in spec intent.** The spec's natural home for an ontology document is a resource (`schema://…`, a template per class), and at least one SPARQL server does exactly that (`schema://all` in `mcp-rdf-explorer`). But introspection that the *model* must drive — "find the classes matching 'payment'", "describe this relationship" — has to be a tool, because hosts decide whether to read resources at all. Every graph server with a usable schema story (Neo4j, Memgraph, Kuzu, proto-okn, sparql-llm) makes it a tool, not a resource.
- **Canonical ontology text, examples, query library → resources.** Cheap to publish, cacheable (`ttlMs`/`cacheScope` are mandatory on `resources/read`), and a natural fit for `resource_link` returns from tools ([Tools § Resource Links](https://modelcontextprotocol.io/specification/2026-07-28/server/tools.md#resource-links)). Note the spec's caveat: resource links returned by tools "are not guaranteed to appear in the results of a `resources/list` request."
- **Long-running traversal → not a primitive.** A tool returning a handle, plus (optionally) Tasks. Prompts are irrelevant here.
- **Prompts → convenience only.** A slash command like "explain this subgraph" or "audit this ontology" is user-selected, so it cannot substitute for discovery. Of the comparables, only `mcp-rdf-explorer` and `kuzu-mcp-server` ship prompts, and neither depends on them for the core loop.

### What the spec requires or recommends around tools

- `outputSchema` is optional; when present, "Servers **MUST** provide structured results that conform to this schema", and clients SHOULD validate. `structuredContent` may be any JSON value, and a tool returning structured content SHOULD also return the serialized JSON in a text block for backwards compatibility ([Tools § Structured Content](https://modelcontextprotocol.io/specification/2026-07-28/server/tools.md#structured-content)). This is the spec-blessed way to return node/edge records instead of a prose blob.
- Tool names SHOULD be 1–128 chars, unique per server, limited to `A-Za-z0-9_.-`. Uniqueness is per server; aggregators may collide on generic names like `search`.
- `tools/list` results **MUST NOT** vary per-connection, but **MAY** vary by the authorization presented — "returning only the tools the caller's granted scopes permit" is an explicitly allowed example. Scope-filtered tool surfaces are therefore legal and intended.
- Deterministic ordering of `tools/list` is a SHOULD, justified by client-side caching and LLM prompt-cache hits.
- Tool annotations (read-only hints etc.) are **untrusted** unless the server is trusted; clients must not treat them as security controls ([Tools § Tool](https://modelcontextprotocol.io/specification/2026-07-28/server/tools.md#tool)).
- Errors split in two: protocol errors (unknown tool, malformed request) as JSON-RPC errors; *tool execution* errors — bad input, business logic, upstream failure — as `isError: true` results, because "clients **SHOULD** provide tool execution errors to language models to enable self-correction". SEP-1303 made input-validation errors tool execution errors rather than protocol errors ([Key Changes](https://modelcontextprotocol.io/specification/2026-07-28/changelog.md)). For a query service, a malformed SPARQL/Cypher string is therefore an `isError` message with a fixable explanation, not a `-32602`.

### `server/discover` and the `instructions` string

`server/discover` is mandatory in this revision ("Servers **MUST** implement it") and returns `supportedVersions`, `capabilities`, `serverInfo`, and an optional `instructions`: "natural-language guidance for LLMs on how to use this server effectively" ([Discovery, rev 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/server/discover.md)). Two things follow:

- This is the spec-sanctioned place to describe an ontology, a query dialect, and when to call which tool. Claude Code explicitly reads it: "Only tool names and server instructions load at session start", and its docs tell server authors to put "what category of tasks your tools handle / when Claude should search for your tools / key capabilities" into that field ([Claude Code § Tool search for MCP server authors](https://code.claude.com/docs/en/mcp), accessed 2026-12-12).
- It is self-reported and unverified; clients SHOULD NOT use it for security decisions.

### Caching and list hygiene (newly mandatory)

`ttlMs` (milliseconds of freshness) and `cacheScope` (`"public"` / `"private"`) are **required** on results from `server/discover`, `tools/list`, `prompts/list`, `resources/list`, `resources/templates/list`, and `resources/read` ([Caching, rev 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/server/utilities/caching.md)). A `"public"` cacheScope means the response may be shared across authorization contexts — so any tool list filtered by scope, or any schema view restricted by tenant, must be `"private"`. Notifications invalidate a fresh cache entry.

---

## 3. Authorization: what the spec actually requires

### The model

Authorization is **OPTIONAL** for MCP implementations. When an HTTP transport does implement it, it "**SHOULD** conform to this specification"; stdio "**SHOULD NOT**" use it and should take credentials from the environment ([Authorization, rev 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/index.md)). When it is implemented, the roles are fixed:

- The MCP server is an **OAuth 2.1 resource server**.
- The MCP client is an OAuth 2.1 client acting for a resource owner.
- The **authorization server** issues tokens; "the implementation details … are beyond the scope of this specification. It may be hosted with the resource server or a separate entity."

Standards cited by the spec: OAuth 2.1 `draft-ietf-oauth-v2-1-13`, RFC 6750 (bearer), RFC 8414 (AS metadata), RFC 7591 (DCR, now deprecated), RFC 8707 (resource indicators), RFC 9728 (protected resource metadata), RFC 9207 (`iss`), OAuth Client ID Metadata Documents (`draft-ietf-oauth-client-id-metadata-document-00`), OIDC Discovery and OIDC Dynamic Registration.

### Server obligations (non-delegable)

1. **Serve Protected Resource Metadata (RFC 9728).** "MCP servers **MUST** implement" it, and the document **MUST** include `authorization_servers` with at least one entry. Discovery may be via the `resource_metadata` URL in a `WWW-Authenticate` header on `401`, or via the well-known URI at the endpoint path or root; clients must support both ([Authorization Server Discovery, rev 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/authorization-server-discovery.md)).
2. **Challenge correctly.** `401` for missing/invalid token, `403` for insufficient scope, with `WWW-Authenticate: Bearer resource_metadata="…", scope="…"`; at runtime, `403` plus `error="insufficient_scope"` and the scopes needed for *that* operation, ideally all at once rather than incrementally ([Authorization § Error Handling](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/index.md#error-handling)).
3. **Validate tokens itself.** Follow OAuth 2.1 §5.2 and "**MUST** validate that access tokens were issued specifically for them as the intended audience" per RFC 8707. "MCP servers **MUST** only accept tokens that are valid for use with their own resources" and "**MUST NOT** accept or transit any other tokens." Token passthrough to an upstream API is explicitly forbidden; if the server calls upstream, it uses a separate token it obtains as an OAuth client ([Authorization § Token Handling](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/index.md#token-handling); [Authorization Security Considerations](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/security-considerations.md)).
4. **Use HTTPS.** All AS endpoints must be HTTPS; redirect URIs must be `localhost` or HTTPS (OAuth 2.1 §1.5, incorporated normatively).
5. **If it also hosts the authorization server** (permitted — it "may be hosted with the resource server"), it inherits the AS-side requirements: OAuth 2.1, the RFC 8414 or OIDC discovery metadata, and `code_challenge_methods_supported` in that metadata, because clients MUST use S256 and MUST refuse to proceed when the field is absent ([Authorization Security Considerations § Authorization Code Protection](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/security-considerations.md#authorization-code-protection)).

### What the server can delegate

Token issuance, login UI, consent, refresh-token policy, user directory, MFA, and client registration mechanics all belong to the authorization server. The MCP server's job is discovery metadata, challenges, and per-request token validation plus its own authorization decisions (which scopes/tenants map to which tools and which rows).

### Client registration: CIMD is now preferred, DCR is deprecated

Clients must obtain a client ID by one of three mechanisms, in this priority: pre-registration, **Client ID Metadata Documents** (an HTTPS URL as `client_id` that the AS fetches), then Dynamic Client Registration as fallback ([Client Registration, rev 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/client-registration.md)). DCR is **Deprecated as of `2026-07-28`** (PR #2858), retained "for at least twelve months" for compatibility; new implementations should use CIMD ([Deprecated Features](https://modelcontextprotocol.io/specification/2026-07-28/deprecated.md)). AS metadata advertises CIMD with `client_id_metadata_document_supported: true`.

### Headless machines: the client-credentials extension

The core flow assumes a user with a browser. For a service called by an agent or a daemon, the **OAuth Client Credentials** extension (marked **Stable**) adds `grant_type=client_credentials` with two credential formats: JWT bearer assertions per RFC 7523 (**recommended**) or a client secret. The client declares `io.modelcontextprotocol/oauth-client-credentials`, obtains a token before connecting, and sends it as a Bearer token ([OAuth Client Credentials extension](https://modelcontextprotocol.io/extensions/auth/oauth-client-credentials.md), accessed 2026-12-12; stage from [Extensions Overview](https://modelcontextprotocol.io/extensions/overview.md)). The extension's SEP rationale is blunt about alternatives: "To maximize interoperability … this change would intentionally constrain the client credentials flow to two options: JWT Assertions as per RFC 7523 (RECOMMENDED) [and] Client Secrets via HTTP Basic … **Other options, such as mTLS, are not included**" ([SEP-1046](https://modelcontextprotocol.io/seps/1046-support-oauth-client-credentials-flow-in-authoriza.md)).

There is also an **Enterprise-Managed Authorization** extension (Stable), for centralised IdP policy across MCP, which the extension matrix describes as "centralized access control via enterprise IdP" ([Extensions Overview](https://modelcontextprotocol.io/extensions/overview.md); [client matrix](https://modelcontextprotocol.io/extensions/client-matrix.md)).

### Where mTLS fits — and does not

**It is not part of MCP's authorization model, and the spec work has explicitly declined to make it one.**

- SEP-991 (URL-based client registration / CIMD) lists "**Mutual TLS**: Requires trusting a client certificate authority, impractical in an open ecosystem" among the alternatives it rejected ([SEP-991 § Alternatives Considered](https://modelcontextprotocol.io/seps/991-enable-url-based-client-registration-using-oauth-c.md#alternatives-considered)).
- SEP-1046 (client credentials) says mTLS is "not included" ([SEP-1046 § Rationale](https://modelcontextprotocol.io/seps/1046-support-oauth-client-credentials-flow-in-authoriza.md#rationale)).
- The Security Interest Group places "**Transport wire security**: TLS, mTLS, and certificate handling" out of scope, assigned to the Transports WG; the Authorization IG does the same ([Security IG](https://modelcontextprotocol.io/community/interest-groups/security#out-of-scope); [Authorization IG](https://modelcontextprotocol.io/community/interest-groups/auth#out-of-scope)).

So mTLS is a **deployment-layer** control: it can authenticate a gateway to the service, pin a client fleet at the network edge, or satisfy an internal PKI requirement, and it composes with OAuth without conflicting. What it cannot do is substitute for the spec's token model, because MCP clients implement OAuth bearer tokens, not client certificates; a service that required client certs from the MCP client would simply not connect from Claude Code, ChatGPT, Cursor, or VS Code. Encryption is a separate obligation: HTTPS is mandatory for the OAuth endpoints and redirects, and "authenticated encrypted web endpoint" therefore decomposes into TLS (transport) + OAuth bearer validation (application). For a base-image-less microVM, the practical question is who terminates TLS (section 9's sibling ticket), not whether mTLS is "the MCP auth".

### Practice is behind the spec, and visibly so

- Claude Code's docs show both OAuth (`/mcp` sign-in) and raw static headers (`--header "Authorization: Bearer …"`), and its own documentation of the v2 runtime says it "fails an MCP OAuth sign-in whose authorization response names an unexpected issuer" and refuses to send credentials to non-HTTPS token endpoints ([Claude Code MCP docs](https://code.claude.com/docs/en/mcp), accessed 2026-12-12). Static-header auth is common and works, but it is outside the OAuth model: no PRM, no audience binding, no scope challenge.
- DCR is deprecated in the spec yet still forced by some clients. Memgraph's MCP server ships a documented "DCR intercept" workaround with the comment "Some MCP clients — notably current Claude Code — force Dynamic Client Registration even when a pre-registered `clientId` is configured", linking [anthropics/claude-code#26675](https://github.com/anthropics/claude-code/issues/26675) ("Support pre-configured OAuth client credentials without requiring Dynamic Client Registration", opened 2026-02-18, still open) ([mcp-memgraph README](https://github.com/memgraph/ai-toolkit/blob/main/integrations/mcp-memgraph/README.md), accessed 2026-12-12).
- That same Memgraph server is the most complete worked example found of the spec's server side: `/.well-known/oauth-protected-resource` (RFC 9728), proxied AS/OIDC discovery, optional DCR endpoint, JWT signature + `iss`/`aud`/`exp` + required-scope validation via JWKS, and per-tenant database routing from a `tenants` claim. It is also explicit that auth is **off by default** and the server "runs exactly as it did" without it.

---

## 4. Payload and context hygiene for graph-shaped results

### First, the negative finding: the protocol has no result-size or result-pagination rules

Pagination in MCP is defined **only for list operations** — `resources/list`, `resources/templates/list`, `prompts/list`, `tools/list`. Cursors are opaque, page size is server-chosen, clients MUST treat cursors as opaque, a missing `nextCursor` means the end, and an invalid cursor SHOULD be `-32602` ([Pagination, rev 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/server/utilities/pagination.md)). There is **no spec-level limit on a `tools/call` result, no result page token, and no requirement to truncate**. Everything below is therefore client policy and server convention, not protocol.

### What clients actually enforce (the numbers that decide the design)

Claude Code, accessed 2026-12-12 ([MCP output limits and warnings](https://code.claude.com/docs/en/mcp#mcp-output-limits-and-warnings)):

- Warning in the transcript when any MCP tool output exceeds **10,000 tokens**.
- Default hard cap **25,000 tokens**, configurable with `MAX_MCP_OUTPUT_TOKENS`.
- A successful text result over the cap (or over **50,000 characters**, whichever comes first) is written to a file in the session's `tool-results` directory and replaced in context by a message naming the path — the model then has to read the file.
- An HTTP/SSE response over **16 MiB** is abandoned and the request fails: "return less data per response to stay under the limit, for example by paginating results."
- `isError` text over ~11,000 characters is cut to its first 5,000 and last 5,000 characters.
- A server can raise the per-tool character threshold with `_meta["anthropic/maxResultSizeChars"]` on the `tools/list` entry, up to a hard ceiling of **500,000 characters** — explicitly suggested for "inherently large but necessary outputs, such as database schemas or full file trees".
- The server `instructions` field and any upfront-loaded tool description are cut at **4,096 characters**; a tool description loaded through tool search is cut at **16,384**.

The proto-okn issue tracker records the same wall from the other side: "Claude warning message: Tool result is too large. Maximum size is 1MB" ([sbl-sdsc/mcp-proto-okn#19 "How to deal with large result sets", opened 2026-05-28, still open](https://github.com/sbl-sdsc/mcp-proto-okn/issues/19)). The 1 MB figure is presumably a different client or an older gate, but the shape of the complaint is identical: an unbounded graph result hits a client ceiling the server did not know about.

### The failure mode that graph servers keep hitting: truncating serialized JSON

Neo4j Labs' `read_neo4j_cypher` has a `token_limit` implemented by running the **finished JSON string** through `tiktoken` and hard-cutting the token list. Any result that actually exceeds the limit comes back as invalid JSON — "Unterminated string starting at: line 1 column 1763". The reporter's suggested fix is to "truncate before serialization (drop rows, or truncate individual long string values) rather than truncate the finished JSON text" ([neo4j-contrib/mcp-neo4j#303, opened 2026-09-23, still open](https://github.com/neo4j-contrib/mcp-neo4j/issues/303)). This is the canonical graph-payload hygiene bug: a size guard that destroys the ability to parse the response defeats its own purpose.

### Patterns that the comparables converged on

- **Return records, not prose.** Memgraph returns "one row per result, with each value in a type-preserving form: nodes, relationships and paths come back as `_type`-tagged objects carrying their `id`, `labels`/`type`, endpoints and `properties`", and its README recommends letting Cypher deduplicate so the result is "a compact graph payload without repeating shared nodes per row" ([mcp-memgraph README](https://github.com/memgraph/ai-toolkit/blob/main/integrations/mcp-memgraph/README.md), accessed 2026-12-12). Neo4j returns "a JSON serialized array of objects" per row.
- **Make bounds explicit arguments.** Neo4j added `--read-timeout` (default 30 s) and `--token-limit`; a PR adds `limit`/`offset` to the memory server's `read_graph` because it "currently returns every entity and relation in the database, which can use a lot of tokens on large memory graphs" ([#305, opened 2026-11-12, still open](https://github.com/neo4j-contrib/mcp-neo4j/issues/305)). Proto-okn's open large-results issue points the same way.
- **Return a handle instead of the payload.** The spec's Stateful Tools guidance is the general form: a creation tool returns an opaque handle, later tools take it, the model carries it forward, and the server validates authorization against it every time. For graphs this maps to `materialize_subgraph(...) -> {handle, nodeCount, edgeCount}` then `get_subgraph_page(handle, cursor)`, or `open_traversal(...)`.
- **Offer a detail level.** Anthropic's code-execution guidance recommends a `search_tools`-style detail parameter (name only / name+description / full definition) for definitions; the same idea applies to graph views: `summary`, `ids`, `records`, `full`.
- **Use `resource_link` for the big artefact.** A tool can return `{ summary, counts, resource_link }` so the host — not the model — decides whether to read the full subgraph.

### What "context hygiene" means for an ontology-backed graph specifically

The expensive, repeated payload is usually the **schema**, not the rows: a real ontology has hundreds of classes and properties, and dumping it into `instructions` (4,096-char cap in Claude Code) or every tool description is not viable. The patterns that survive contact with clients are:

1. A compact, hand-curated orientation in `instructions` (what the graph is for, the 5–10 entry-point classes, the query dialect, the one tool to call first).
2. Schema as **two-step tools**: a search/filter step returning names and one-line descriptions, then a describe step for one class/relationship. Memgraph's `search_schema(pattern)`, `get_node_schema`, `get_relationship_schema`, `get_enum_schema` is the clearest implementation; proto-okn does graph discovery then per-graph schema inspection.
3. Counts and caps in the result envelope (`total_matches`, `returned`, `truncated`, `next_cursor`) so the model knows what it has not seen. That is a design choice no spec requires; without it the model cannot tell a complete answer from a clipped one.

---

## 5. Comparable MCP servers over graphs and RDF

Repository metadata below is from the GitHub API on 2026-12-12 (stars, last push); tool lists are from each README as of that date.

### Property-graph servers

| Server | Store | Tool surface | Auth / transport posture | Notable complaints |
|---|---|---|---|---|
| `neo4j-contrib/mcp-neo4j` (Neo4j Labs, 997★, last push 2026-09-09, still receiving issues) | Neo4j | `read_neo4j_cypher`, `write_neo4j_cypher`, `get_neo4j_schema` (needs APOC); sibling servers for memory, Aura, data modelling | stdio/SSE/HTTP; `--read-only`, 30 s read timeout, token limit | see list below |
| `neo4j/mcp` (official, 310★, pushed 2026-12-11) | Neo4j | `get-schema`, `read-cypher` (read-only enforced via `EXPLAIN` + query-type classification), `write-cypher`, `list-gds-procedures` | stdio config shown; `NEO4J_MCP_READ_ONLY` | README itself warns procedures misclassified as read-only can bypass the check |
| `memgraph/ai-toolkit` → `mcp-memgraph` (121★, pushed 2026-12-10) | Memgraph | `run_cypher_query`, `search_schema`, `get_node_schema`, `get_relationship_schema`, `get_enum_schema`, `list_databases`, `use_database` | read-only **by default**; stdio + Streamable HTTP; optional OIDC/JWT, PRM, DCR intercept, per-tenant DB routing | none open on auth; README documents the DCR client workaround |
| `kuzudb/kuzu-mcp-server` (41★, last push 2025-10-10, **archived**) | Kùzu | `getSchema`, `query`, prompt `generateKuzuCypher` | stdio via Docker/node; `KUZU_READ_ONLY` | none; archived |

Neo4j Labs' open issues are the richest evidence of what goes wrong in this category:

- **#303** — token-limit truncation produces invalid JSON (above).
- **#305** — no pagination on `read_graph`; proposed `limit`/`offset`.
- **#296** ("read-only tool bypass via APOC: file read and SSRF through `read_neo4j_cypher`", opened 2026-07-08) — the read-only guard was defeated by procedure calls.
- **#309** ("cypher: reject LOAD CSV in read-only mode", opened 2026-12-02) — same class: a read-only query can still reach the filesystem/network.
- **#298** ("mcp-neo4j HTTP transport allows anonymous tool access", opened 2026-08-04) — remote deployment shipped without auth.
- **#299** ("MCP spec conformance: 7 requirement(s) violated … spec 2026-07-28", opened 2026-08-24) — a third-party conformance suite already exists and flags drift.

That set is almost a taxonomy of the risk surface: payload truncation, missing bounds, read-only enforcement that trusts query text, unauthenticated HTTP, and spec drift.

### RDF / SPARQL / ontology servers

| Server | Backing data | Tool surface | Notes |
|---|---|---|---|
| `sib-swiss/sparql-llm` (138★, pushed 2026-12-08) | SIB SPARQL endpoints; hosted at `chat.expasy.org/mcp` | retrieve relevant examples + class schema (args: question, potential classes, steps); retrieve class schema; execute SPARQL (query, endpoint); plus UniProt REST tools | Requires endpoint metadata (VoID descriptions + query examples) and validates queries against it; won the Text2SPARQL 2026 challenge |
| `sbl-sdsc/mcp-proto-okn` (11★, pushed 2026-12-04) | 30+ Proto-OKN KGs, hosted HTTP | graph discovery/filter/rank, schema inspection, per-graph SPARQL with automatic `FROM` injection, cross-graph identifier bridging, multi-graph queries, ontology-driven query expansion via Ubergraph, Mermaid schema visualisation | Successor `mcp-okn` already announced; #19 large results; #10 "visualize_schema tool is not called" |
| `emekaokoye/mcp-rdf-explorer` (56★, pushed 2026-10-30) | local Turtle file or SPARQL endpoint | tools `execute_on_endpoint`, `sparql_query`, `graph_stats`, `count_triples`, `full_text_search`, `health_check`, `get_mode`; resources `schema://all`, `queries://{template}`, `explore://…`; prompts `analyze_graph_structure`, `find_relationships`, `text_to_sparql` | The only comparable that uses all three primitives; #3 is an SSRF in `explore_url` |
| `keonchennl/mcp-server-graphdb` (17★, pushed 2026-04-02) | Ontotext GraphDB repository | read-only SPARQL execution | #9/#10: a stray `console.log` corrupted the stdio stream when auth was enabled |
| `stardog-union/stardog-cloud-mcp` (2★, pushed 2026-07-29) | Stardog Cloud Voicebox | `voicebox_settings`, `voicebox_ask` (answer + reasoning chain + SPARQL + provenance), `voicebox_generate_query` | Thin wrapper over a vendor NL→SPARQL service; API token, not MCP OAuth; remote mode labelled beta |
| `ThHanke/ontosphere` (281★, pushed 2026-11-23) | in-browser RDF/OWL + SHACL | **42 MCP tools** for loading, OWL 2 DL reasoning, SHACL validation, repair proposals | Evidence that ontology work explodes tool counts when every operation becomes a tool |

### What the comparables say about tool-surface design

- **Raw query execution is table stakes and undifferentiated.** Neo4j, Memgraph and Kuzu all expose essentially "run this query"; the differences are schema tooling and safety rails.
- **The mature ones invest in schema introspection, not query sugar.** Memgraph has four schema tools; proto-okn has discovery + inspection + visualisation; sparql-llm retrieves examples and class schemas before letting the model write a query. The immature ones have one `get_schema` and stop.
- **Nobody has solved large results.** The only responses are token limits, timeouts, and (proposed) `limit`/`offset`. No comparable exposes a real cursor over a traversal or a subgraph handle.
- **Auth is mostly absent or bolted on.** Most servers are stdio-first with store credentials in env; the remote ones either inherit the store's auth or add a JWT validator. Memgraph is the exception in doing the RFC 9728 dance.
- **Read-only is hard to enforce by query inspection.** Neo4j needed `EXPLAIN` classification and still documents a bypass; the Labs server has three separate bypass/SSRF reports.

---

## 6. How agent clients decide to call a graph tool

### The mechanism is now retrieval over tool metadata, not a fixed list

Both major model providers have shipped "tool search", and both describe it the same way: the model sees a small catalogue first, searches by name/description/argument names, and only then loads full schemas.

- **Anthropic**: `tool_search_tool_regex_20251119` / `tool_search_tool_bm25_20251119` plus `defer_loading: true` on individual tools; search covers "tool names, descriptions, argument names, and argument descriptions"; each search returns up to 5 tools by default. The doc's two quantitative claims: a five-server setup can consume "~55k tokens in definitions before Claude does any work", and "Claude's ability to pick the right tool degrades once you exceed 30–50 available tools" ([Tool search tool](https://platform.claude.com/docs/en/agents-and-tools/tool-use/tool-search-tool), accessed 2026-12-12).
- **OpenAI**: `{"type": "tool_search"}` with deferred functions, namespaces, or MCP servers; "the model still sees the name and description of whatever is searchable", and for an MCP server that means "only the namespace or server name and description at the beginning". Recommendation: group deferred functions into namespaces or MCP servers "with clear, high-level descriptions", and keep a namespace to "fewer than 10 functions" ([Tool search](https://developers.openai.com/api/docs/guides/tools-tool-search), accessed 2026-12-12).
- **Claude Code**: tool search on by default on modern models; "Only tool names and server instructions load at session start"; `auto` mode defers tools once their definitions reach 10% of the context window; `anthropic/alwaysLoad` and `anthropic/maxResultSizeChars` are server-side hints it honours ([Claude Code MCP docs](https://code.claude.com/docs/en/mcp), accessed 2026-12-12).
- **Spec guidance for hosts**: the Client Best Practices page describes progressive discovery (a `search_tools` meta-tool; keyword, embedding, subagent, or hybrid retrieval) and programmatic tool calling / code mode, with a worked example going from ~150,000 tokens of definitions to ~2,000, and warns that changing the tool array mid-conversation invalidates prompt caches ([Client Best Practices, docs 2026-07-28](https://modelcontextprotocol.io/docs/2026-07-28/develop/clients/client-best-practices.md)).

The practical implication: **your tool names, one-line descriptions, argument names and server `instructions` are the routing model's entire input.** A tool called `query` with a description like "run a query" is invisible to retrieval; `find_entities_by_type_and_property` with ontology vocabulary in the description is findable.

### What the evidence says about selection failures

1. **The model substitutes its own competence.** Proto-okn's `visualize_schema` was skipped in favour of hand-writing Mermaid; the model's own post-mortem: "I recognized it as a visualization task and jumped straight to rendering mermaid myself, rather than first checking whether a connected MCP tool handled it" ([mcp-proto-okn#10, opened 2026-03-17, still open](https://github.com/sbl-sdsc/mcp-proto-okn/issues/10)). A graph service whose value is *ontology-aware* querying cannot assume the model will prefer it over generic reasoning unless the description and instructions make the advantage explicit.
2. **Too many tools hurts.** Both Anthropic's 30–50 threshold and the 42-tool ontology editor in section 5 point the same way.
3. **Descriptions get truncated.** Claude Code cuts upfront descriptions at 4,096 chars; put the discriminating words first.

### Schema discovery: patterns exist, a standard does not

There is no spec-defined "describe your schema" primitive, and no cross-client convention. What exists:

- **`server/discover.instructions`** — spec-sanctioned free text, unverified, read by at least one major host at session start.
- **One-shot schema tool** — Neo4j `get_neo4j_schema` (sampled, APOC-dependent), Kuzu `getSchema`. Simple, but a full ontology dump is exactly the payload that blows the limits in section 4.
- **Two-step schema tools** — Memgraph's search-then-describe set. The best fit for a large ontology.
- **Metadata retrieval before query generation** — sparql-llm retrieves relevant query examples and class schemas, and validates the generated query against the endpoint's VoID description; it *requires* endpoints to publish that metadata.
- **Schema as resources** — `schema://all` in `mcp-rdf-explorer`; spec-aligned, host-dependent.
- **Catalogue-then-schema** — proto-okn: discover the right graph, then inspect that graph's schema.
- **Workflow documents over MCP** — the **Skills** extension (Beta) serves `SKILL.md` plus supporting files through `resources/read`/`skills/list`, with manifests, digests and host approval ([Skills extension](https://modelcontextprotocol.io/extensions/skills/overview.md), accessed 2026-12-12). This is the closest thing to a standard way to ship "how to query this ontology" instructions; host support is still partial (ChatGPT partial, most hosts blank in the [matrix](https://modelcontextprotocol.io/extensions/client-matrix.md)).
- **A working group, not an answer** — the Progressive Disclosure WG (renamed from Primitive Grouping on 2026-09-21) is explicitly "active exploration": it will "not try to find consensus early", supports reference extensions for grouping, tool-search and code-mode, and lists an "MCP Grouping Convention v0.1" as merely *proposed* ([Progressive Disclosure WG charter](https://modelcontextprotocol.io/community/working-groups/progressive-disclosure.md), accessed 2026-12-12).

So: schema discovery is a **design choice with precedents**, not a solved interoperability problem. Anything that depends on a host auto-reading a schema resource will work on some hosts and silently not on others.

---

## 7. Where the sources are thin, contradictory, or unproven

Stated plainly, because these bound how much confidence the decision can carry:

1. **No protocol answer to result size.** The spec defines pagination only for list calls and sets no cap on `tools/call`. Every number in section 4 is one client's policy. A different host can have a different ceiling, and the only defence is a server that never returns an unbounded payload.
2. **Tasks is Beta with almost no host support, and the records disagree.** Claude Code's docs describe real task support behind protocol-revision, version (v2.1.304+) and rollout gates, but the official extension matrix still leaves its Tasks cell blank; the only non-blank host entry is a "Partial" for Microsoft Agent Framework. Either way, treating Tasks as a dependency in 2026 would exclude most clients.
3. **No partial-result streaming.** The protocol streams progress, not data. Any claim that a graph service can "stream a traversal to the agent" is false at the protocol level today.
4. **Auth practice contradicts the spec's direction.** The spec deprecates DCR and prefers CIMD; a widely used client still forces DCR ([#26675](https://github.com/anthropics/claude-code/issues/26675), open since 2026-02-18), and a shipping server documents a deliberate lie to work around it. Static bearer headers are common and outside the model entirely. A service that implements only the spec's preferred path will fail to connect for some real users; one that implements only what clients do today will be non-conformant.
5. **mTLS evidence is negative, not positive.** I found no MCP specification text, extension, or major client that uses client certificates for MCP auth. The record consists of two SEPs declining it and two community groups assigning it to transport. That is enough to say "not the MCP auth model"; it is not evidence that mTLS at the edge is harmful.
6. **Schema-resource guidance is aspirational.** The spec lists database schemas as a resource example, but none of the graph servers rely on that path, and no host documentation found promises to auto-inject a server's schema resource.
7. **The comparable-server evidence is vendor READMEs and issue trackers**, not measurement. Star counts and issue lists are a biased sample: servers that work quietly have empty trackers (Kùzu), and popular ones accumulate unrelated issues. There is no published benchmark of MCP graph tool surfaces, selection accuracy, or token cost for graph payloads. The Text2SPARQL 2026 result for sparql-llm is the only quantitative quality claim found, and it measures query generation, not MCP consumption.
8. **Two spec statements sit awkwardly together.** MCP is "stateless" and has no sessions, yet `subscriptions/listen` is a long-lived stream and Tasks hands out durable server-side handles. Both are deliberate (state lives in explicit handles and subscriptions, not connections), but the word "stateless" overstates it.
9. **Dates drift fast.** Every living-document claim here is a snapshot; the revision cadence has produced `2025-03-26`, `2025-06-18`, `2025-11-25`, `2026-07-28`, with a `draft` branch already ahead.

---

## 8. Decision inputs (what the facts support)

Not an implementation recommendation — the facts that a tool-surface and auth decision has to fit:

1. **Transport**: one HTTPS Streamable HTTP endpoint, `2026-07-28` semantics, no GET stream, no sessions, no SSE resumability. stdio only as a local harness. HTTP+SSE is a removal candidate.
2. **Primitive split**: queries and schema introspection as **tools** (model-controlled, retrievable by name/description); the canonical ontology document, examples and query templates as **resources**; prompts optional and user-driven.
3. **Surface size**: few tools, sharply named, ontology vocabulary in the descriptions, with the discriminating content in the first few hundred characters. Both providers' retrieval degrades as the catalogue grows; the mature comparables cluster around 3–8 tools, the sprawling one has 42.
4. **Schema strategy**: two-step (search → describe) rather than one dump, plus a compact orientation in `instructions`. No standard exists; whichever is chosen will be a convention the client cannot infer.
5. **Result contract**: bounded by default, explicit `limit`/cursor arguments, an envelope with `total`/`returned`/`truncated`/`next_cursor`, truncation at row boundaries never mid-JSON, and a handle for anything large. No spec rule protects a server that ignores this; the client ceilings found were 25k tokens / 50k chars / 16 MiB (Claude Code) and 1 MB (reported for one host).
6. **Auth posture**: MCP server as OAuth 2.1 **resource server** — PRM, `401`/`403` challenges with `resource_metadata` and `scope`, audience-validated bearer tokens, no passthrough — with the authorization server delegated to an IdP. CIMD and pre-registration first; DCR tolerated while clients need it. Client-credentials extension (JWT assertions) for headless agent callers.
7. **mTLS**: a transport/deployment control at the edge, orthogonal to MCP auth, and explicitly not part of the protocol's authorization model. It cannot be the thing that makes an MCP client "authenticated".
8. **Scope-filtered lists** are legal: the same server can show different tool sets to different tokens. That is the mechanism for exposing ontology slices per tenant without building separate endpoints.
9. **Long work**: bounded synchronous queries + progress first; Tasks as an opt-in extra, because host support is nearly absent.

---

## Sources

All URLs accessed 2026-12-12.

**MCP specification, revision 2026-07-28** (revision date 2026-07-28):
[Architecture](https://modelcontextprotocol.io/specification/2026-07-28/architecture/index.md) ·
[Key Changes](https://modelcontextprotocol.io/specification/2026-07-28/changelog.md) ·
[Deprecated Features](https://modelcontextprotocol.io/specification/2026-07-28/deprecated.md) ·
[Versioning](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning.md) ·
[Streamable HTTP](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http.md) ·
[stdio](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio.md) ·
[Authorization](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/index.md) ·
[Authorization Server Discovery](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/authorization-server-discovery.md) ·
[Client Registration](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/client-registration.md) ·
[Authorization Security](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/security-considerations.md) ·
[Discovery](https://modelcontextprotocol.io/specification/2026-07-28/server/discover.md) ·
[Tools](https://modelcontextprotocol.io/specification/2026-07-28/server/tools.md) ·
[Resources](https://modelcontextprotocol.io/specification/2026-07-28/server/resources.md) ·
[Prompts](https://modelcontextprotocol.io/specification/2026-07-28/server/prompts.md) ·
[Pagination](https://modelcontextprotocol.io/specification/2026-07-28/server/utilities/pagination.md) ·
[Caching](https://modelcontextprotocol.io/specification/2026-07-28/server/utilities/caching.md) ·
[Progress](https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/progress.md)

**MCP docs and extensions:**
[Client Best Practices (docs 2026-07-28)](https://modelcontextprotocol.io/docs/2026-07-28/develop/clients/client-best-practices.md) ·
[Understanding MCP servers (docs 2026-07-28)](https://modelcontextprotocol.io/docs/2026-07-28/learn/server-concepts.md) ·
[Extensions Overview](https://modelcontextprotocol.io/extensions/overview.md) ·
[Extension Support Matrix](https://modelcontextprotocol.io/extensions/client-matrix.md) ·
[Tasks](https://modelcontextprotocol.io/extensions/tasks/overview.md) ·
[Skills](https://modelcontextprotocol.io/extensions/skills/overview.md) ·
[OAuth Client Credentials](https://modelcontextprotocol.io/extensions/auth/oauth-client-credentials.md) ·
[SEP-991](https://modelcontextprotocol.io/seps/991-enable-url-based-client-registration-using-oauth-c.md) ·
[SEP-1046](https://modelcontextprotocol.io/seps/1046-support-oauth-client-credentials-flow-in-authoriza.md) ·
[Progressive Disclosure WG charter (changelog 2026-09-21)](https://modelcontextprotocol.io/community/working-groups/progressive-disclosure.md) ·
[Security IG](https://modelcontextprotocol.io/community/interest-groups/security.md) ·
[Authorization IG](https://modelcontextprotocol.io/community/interest-groups/auth.md)

**Client and provider documentation:**
[Claude Code MCP (accessed 2026-12-12; v2.1.x gates cited inline)](https://code.claude.com/docs/en/mcp) ·
[Anthropic tool search tool (accessed 2026-12-12)](https://platform.claude.com/docs/en/agents-and-tools/tool-use/tool-search-tool) ·
[Anthropic, "Code execution with MCP", 2025-11-04](https://www.anthropic.com/engineering/code-execution-with-mcp) ·
[OpenAI tool search (accessed 2026-12-12)](https://developers.openai.com/api/docs/guides/tools-tool-search)

**Comparable servers (READMEs and issues, dates per item):**
[neo4j-contrib/mcp-neo4j](https://github.com/neo4j-contrib/mcp-neo4j) ·
[#303](https://github.com/neo4j-contrib/mcp-neo4j/issues/303) ·
[#305](https://github.com/neo4j-contrib/mcp-neo4j/issues/305) ·
[#296](https://github.com/neo4j-contrib/mcp-neo4j/issues/296) ·
[#298](https://github.com/neo4j-contrib/mcp-neo4j/issues/298) ·
[#299](https://github.com/neo4j-contrib/mcp-neo4j/issues/299) ·
[#309](https://github.com/neo4j-contrib/mcp-neo4j/issues/309) ·
[neo4j/mcp](https://github.com/neo4j/mcp) ·
[memgraph/ai-toolkit mcp-memgraph](https://github.com/memgraph/ai-toolkit/tree/main/integrations/mcp-memgraph) ·
[kuzudb/kuzu-mcp-server](https://github.com/kuzudb/kuzu-mcp-server) ·
[sib-swiss/sparql-llm](https://github.com/sib-swiss/sparql-llm) ·
[sbl-sdsc/mcp-proto-okn](https://github.com/sbl-sdsc/mcp-proto-okn) ·
[#19](https://github.com/sbl-sdsc/mcp-proto-okn/issues/19) ·
[#10](https://github.com/sbl-sdsc/mcp-proto-okn/issues/10) ·
[emekaokoye/mcp-rdf-explorer](https://github.com/emekaokoye/mcp-rdf-explorer) ·
[keonchennl/mcp-server-graphdb](https://github.com/keonchennl/mcp-server-graphdb) ·
[stardog-union/stardog-cloud-mcp](https://github.com/stardog-union/stardog-cloud-mcp) ·
[ThHanke/ontosphere](https://github.com/ThHanke/ontosphere) ·
[anthropics/claude-code#26675 (2026-02-18)](https://github.com/anthropics/claude-code/issues/26675)
