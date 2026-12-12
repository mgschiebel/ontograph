# Spike #15 — #8 tool surface against a real MCP client

**Verdict: PASS.** A real MCP client negotiated spec `2026-07-28` via `server/discover`, called search, traversal and schema tools, and paged a 779 KB result through 28 bounded pages with no malformed JSON. The client is a protocol client, **not an LLM agent**.

## Frozen criterion

From issue #15, copied verbatim into `HYPOTHESIS.md` before building:

> - A real agent client (not a hand-rolled JSON client) completes `server/discover`, then a search call, a traversal call, and a schema-introspection call against the spike.
> - A deliberately oversized result (target: one that serialises past 200 KB) is returned in a form the client accepts and can page through, with no truncated JSON.
> - Latency and payload sizes recorded per call. A client-side rejection or a malformed truncation is a fail.

## Client and server

| Item | Value |
|---|---|
| Client | Official Python `mcp` SDK **2.3.0** (`mcp_types` 2.3.0), `Client(mode="auto")` over stdio |
| Negotiation | `server/discover` first (not `initialize`); negotiated `2026-07-28` |
| Client kind | **Protocol client, not LLM agent** |
| Server | Single-file Rust binary, stdio, no sessions, no async runtime |
| Store | Synthetic in-memory pack: 1,831 nodes, 3,631 edges, 6 classes, 5 predicates |
| State | Explicit server-minted handle `sh_N` + opaque cursor `p:<offset>`, TTL 900 s |
| Bounding | 32,768-byte page cap, 4 KiB reserved for envelope; ask 20 rows; query LIMIT ≤ 100; depth ≤ 4 |

Reproduce:

```bash
cd /tmp/opencode/spike-15-mcp-client
cargo build --release --manifest-path server/Cargo.toml
.venv/bin/python client.py 2> logs/server.log
```

Server log and full 37-call table: `logs/server.log`, `logs/measurements.json`, `logs/client-transcript.md`.

## `server/discover` payload

Wire size **2,089 bytes**; connect+discover **7.46 ms** (includes subprocess spawn; server handler 785 µs). One discover call, zero `initialize` calls.

```json
{
  "supportedVersions": ["2026-07-28"],
  "capabilities": {"tools": {}},
  "ttlMs": 60000,
  "cacheScope": "public",
  "resultType": "complete",
  "_meta": {
    "io.modelcontextprotocol/serverInfo": {"name": "graph-rag-spike15", "version": "0.1.0"},
    "graph-rag/manifest": {
      "pack": {"id": "https://example.org/payments", "version": "v1", "digest": "sha256:6f3a…"},
      "counts": {"classes": 6, "properties": 5, "nodes": 1831, "edges": 3631},
      "tools": [ 8 entries with semantics ],
      "limits": {"max_page_bytes": 32768, "state_handle_ttl_seconds": 900},
      "policies": {"mode": "strict", "writes": "disabled", "undeclared_terms": "refused"},
      "capabilities": {"as_of": true, "trace": true, "transform": false}
    }
  },
  "instructions": "Graph service… two-step schema… complete=true/false… no SPARQL Update, no sessions."
}
```

The manifest is 1,424 bytes inside `_meta`; the client preserved it (`discover.meta["graph-rag/manifest"]` round-tripped). `tools/list` returned all eight #8 tools: `ask`, `query`, `describe`, `trace`, `explain`, `as_of`, `validate`, `transform`.

## Per-call latency and payload

Wire bytes are the server's exact serialized JSON-RPC line; client bytes are the parsed model re-serialized. Full 37-row table in the transcript.

| Call | Latency ms | Wire bytes |
|---|---:|---:|
| connect+`server/discover` | 7.46 | 2,089 |
| `tools/list` | 0.92 | 2,942 |
| `ask` (“transactions on acc:0007”) | 0.87 | 5,011 |
| `describe` Account | 0.21 | 573 |
| `describe` hasTransaction | 0.17 | 536 |
| `trace` page 1 (mints handle) | 9.40 | 29,322 |
| `trace` page 2 | 2.75 | 29,318 |
| `trace` page 28 (final) | 1.12 | 9,114 |
| `query` SELECT LIMIT 5 | 0.25 | 1,571 |
| `query` DELETE (refused, `isError`) | 0.16 | 377 |
| `trace` missing node (`no_path`) | 0.14 | 341 |
| `transform` (writes disabled, `isError`) | 0.13 | 461 |

All 28 trace pages: median **1.47 ms**, p95 **1.91 ms**, max **9.40 ms** (first page does the BFS and mints the handle). Whole session: 37 calls, **817,425 bytes** written by the server.

## Oversized result

`trace(from="pack:payments", depth=2)` returns **3,631 rows**, full row serialization **779,431 bytes** (target was >200 KB).

- Page cap 32,768 bytes → **28 pages**; max actual page **29,461 bytes**; no page exceeds the declared cap.
- Page 1: `offset=0, returned=134, total_matches=3631, remaining=3497, complete=false, handle="sh_1", next_cursor="p:134", full_result_bytes=779431`.
- Page 2 uses **only** `{"handle":"sh_1","cursor":"p:134"}` — no session, no implicit state.
- Page 28: `offset=3592, returned=39, complete=true, next_cursor=null, remaining=0`.
- Client reassembled **3,631 / 3,631** rows; every page parsed as JSON; every intermediate page had `complete=false`, the last `complete=true`; no duplicate or dropped offsets.
- Pages totalled 802,888 client bytes (envelope overhead repeated per page).

Sample envelopes (trimmed):

```json
// page 1
{"status":"ok","rows":[134 rows],"returned":134,"offset":0,"total_matches":3631,
 "remaining":3497,"complete":false,"handle":"sh_1","next_cursor":"p:134",
 "full_result_bytes":779431,
 "citations":[{"graph":"https://example.org/payments","assertor":"did:example:pack-authority",
                "validity":{"from":"2026-01-01T00:00:00Z","to":null},"packDigest":"sha256:6f3a…"}],
 "ontology_terms":["contains","hasTransaction","postedTo"],
 "completeness_note":"partial page; continue with handle+cursor"}

// page 28
{"status":"ok","rows":[39 rows],"returned":39,"offset":3592,"total_matches":3631,
 "remaining":0,"complete":true,"handle":"sh_1","next_cursor":null,...}
```

The response contract is present on every envelope: facts/rows, citations with graph/assertor/validity/pack digest, ontology terms, completeness marker, and distinct `status` values `ok` / `no_results` / `no_path`. `trace("acc:9999")` returned `no_path` naming the missing declaration, not `no_results`. `query` refused SPARQL Update with `isError`; `transform` refused because writes are disabled.

## Gates

| Gate | Result | Evidence |
|---|---|---|
| `server/discover` completed | **PASS** | `supportedVersions=["2026-07-28"]`, negotiated `2026-07-28`, server log line 1 is discover; no `initialize` |
| Search call | **PASS** | `ask` → 20 bounded rows, citations, `complete=false` |
| Traversal call | **PASS** | `trace` → 28 pages, 3,631 rows, explicit handle+cursor |
| Schema introspection | **PASS** | `describe(Account)` → count 30, 3 properties; `describe(hasTransaction)` → 1,800 uses |
| Oversized result accepted and paged | **PASS** | 779 KB full result, 28 pages, max 29.4 KB/page, client reassembled all rows |
| No truncated/malformed JSON | **PASS** | every page parsed; negative control below is rejected, not accepted |
| Latency and payload recorded | **PASS** | 37 calls in `logs/measurements.json`, exact wire bytes in `logs/server.log` |
| Client-side rejection | **none** | no protocol or validation errors during the run |

Negative control: a fake server that writes a deliberately truncated JSON-RPC line did **not** get accepted. The client surfaced `MCPError(-32001, "Request 'tools/call' timed out")` inside an `ExceptionGroup` after the read timeout. Truncating a serialized result is therefore not a recoverable shape for this client.

## What the real client rejected or forced the server to change

- It called `server/discover` on connect in `mode="auto"` and adopted `2026-07-28`; no legacy handshake was attempted. This is the strongest evidence for #8's discover-first contract.
- It accepted `structuredContent` with **no `outputSchema`**; no schema validation error. Tool results can stay schema-free while the envelope carries the contract.
- It accepted 33.6 KB pages without complaint, but the server had declared a 32 KiB cap. That was our bug, not a client limit: the first implementation counted rows only and let envelope overhead push responses over. Fixed by reserving 4 KiB for the envelope; max page is now 29,461 bytes.
- The SDK **leniently defaulted** missing `ttlMs`, `cacheScope` and `resultType` on `server/discover` (negative control: discover with only `supportedVersions` + `capabilities` connected, with `ttlMs=0`, `cacheScope="private"`, `resultType="complete"` filled in). The spec marks these MUST, but this client does not enforce them. The spike server sends them explicitly.
- `tools/call` has no protocol-level pagination or result-size limit. Cursor paging is a tool-level convention; the client only needed the server to keep each result parseable. Confirms the research finding in `04-mcp-agent-consumption.md`.
- The high-level `Client` has no `errlog` argument (harness API detail); server stderr was captured with a shell redirect. Not a protocol issue.

## Purity and security

- `cargo tree -e normal,build`: `serde_json`, `itoa`, `memchr`, `serde_core`, `zmij` — **no `cc`, no C/C++ build crate**, no `.o` files; gcc was not required.
- `semgrep scan --config p/rust --metrics=off server/src/main.rs` → exit 0, no findings.
- No git commands were run; the repo's tracked files were not edited. The only repo write is the `.scratch` copy, as instructed.

## Elapsed

~10 minutes wall clock from first read/write to this report, well inside the 120-minute timebox. The spike was small because the store is synthetic and the server is one file.

## Limitations

- Synthetic in-memory graph, not the Oxigraph/redb fork; it exercises the tools and wire contract, not storage latency.
- The client is the official SDK, not an LLM host; it validates protocol acceptance and paging, not model behaviour or Claude Code's 25k-token output cap.
- Ranking is declared as "validity, recency, specificity" but the synthetic store returns deterministic traversal order; ranking quality was not exercised.
- `explain`, `as_of`, `validate` are present but shallow; the gate only required search, traversal and schema introspection.
