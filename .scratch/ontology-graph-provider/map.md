# Map: Ontology graph provider for graph-rag

## Destination

A defensible specification for a service that provides an *ontology graph provider* specialization of graph-rag to agents: the problem domain understood on its own terms (what "ontology" and "graph-rag" mean here, what jobs the agents hire it for, what good retrieval looks like), the industry landscape surveyed rather than assumed, and the hard constraints (Rust, base-image-less microVM, authenticated encrypted web endpoint) assessed for feasibility. Reaching this destination means the service can be specified and handed off; it does not mean the service is built.

## Notes

- Greenfield: this repo has no code yet. Domain language is unformed, so domain-modeling matters as much as engineering.
- Skills every session should consult: `grilling` (HITL decisions), `research` (AFK facts), `domain-modeling` (terms, glossary, ADRs).
- Every grilling resolution that settles vocabulary must land in `GLOSSARY.md` at the repo root, in the same session.
- Offer an ADR only for a decision that is hard to reverse, surprising without context, and the result of a real trade-off.
- Standing preference for this effort: no implementation choice (crate, store, protocol, deployment shape) is settled before the domain question it serves is answered. The constraint lines (Rust, microVM, encrypted endpoint) are inputs from the requester, not conclusions to be optimised early.
- Pending confirmation: whether building the service is in this map or a follow-on effort. Until confirmed, the map stops at the spec.

## Decisions so far

- [Graph-RAG landscape: whether "provider specialization" is a real seam](issues/02-research-graphrag-landscape.md): real seam inside each Python framework, but no cross-language "ontology graph provider" interface exists — for a standalone Rust service the real seam is MCP/HTTP. Closest prior art is ontology-first RDF retrieval (TrustGraph/OntoRAG family), not Microsoft GraphRAG.
- [Ontology in practice: cost of formality, authorship, evolution](issues/03-research-ontology-in-practice.md): a light typed vocabulary plus closed-world ingest shapes buys precision and consistency at the cost of recall; no reasoner. Every assertion must carry provenance, schema version and trust state, and the "does not fit" escape hatch must be designed in.
- [How agents consume graph services over MCP](issues/04-research-mcp-agent-consumption.md): current spec is 2026-07-28 (no sessions, mandatory `server/discover`, explicit state handles); no protocol result-size limit, so bounding output is the server's job; mTLS sits outside the MCP auth model; no standard schema-discovery pattern exists yet.
- [What no-base-image microVM actually costs](issues/09-research-microvm-no-base-image.md): a preference with a cheap hard core — keep a distro userland out of the production artifact, drop the literal "no base image"; static-musl Rust as sole Firecracker guest process with in-app rustls is the low-cost shape.

## Not yet specified

<!-- in-scope fog: suspected areas not yet sharp enough to ticket -->

- Authentication and encryption design for the endpoint: waits on what the consumption contract actually requires (ticket 07).
- Advisory agent trust boundary: when the graph says X but a human says Y, which wins, and what provenance must travel with every assertion. Waits on ontology authorship.
- Multi-tenant isolation and ontology versioning across tenants — undecided whether tenants share one ontology.
- Source corpus acquisition: which documents/data actually ground the graph, and who supplies them. Depends on jobs (ticket 01).
- Operational story for base-image-less deployment: upgrades, rollback, telemetry, incident response. Depends on microVM feasibility.
- Distribution model: internal platform service, product, or research vehicle. Shapes everything above and is unstated.

## Out of scope

<!-- none yet -->
