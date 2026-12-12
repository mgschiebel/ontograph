Type: research
Status: resolved
Blocked by: —

## Question

What does the current graph-RAG landscape actually offer, and what would "specializing a graph-rag with an ontology graph provider" mean in it?

Cover, with sources and dates:

- The named systems and their models: Microsoft GraphRAG (entity graph + community summaries), LightRAG, Graphiti/Zep (temporal knowledge graph), neo4j-graphrag, LlamaIndex PropertyGraphIndex, Cognee, TrustGraph, OntoRAG, and any comparable ontology-driven retrieval work.
- The two data models in play: RDF/OWL triple stores vs property graphs. Who chooses which, and why.
- What an extension point or "provider" looks like in each: is there a real provider interface to specialize, or would this be standalone? What is the plugin seam (storage backend, extractor, retriever ranking)?
- Documented failure modes and costs: extraction quality, community-summary staleness, graph drift, indexing cost, latency of multi-hop queries, and the reported answer-quality deltas versus plain vector RAG.
- Where ontology-first approaches differ from emergent-entity-graph approaches, and what evidence exists that the schema constraint helps.

Deliverable: a report that lets a decision be made about which lineage this service descends from, and whether "provider specialization" is a real seam or a metaphor.

## Answer

The closest lineage is ontology-first RDF retrieval: TrustGraph's OntologyRAG (OWL import, domain/range rejection, RDF-star/named-graph provenance, SPARQL, bearer-auth MCP), the `ontorag/ontorag` tool (versioned Schema Card, RDF canonical, per-fact `orp:Mention` provenance, knowledge and ontology-catalog MCP servers), Cognee's OWL grounding plus Pydantic graph model, and OG-RAG's ontology-grounded hypergraph. For freshness and agent-memory behavior, the complementary precedents are Graphiti/Zep's bi-temporal facts and contradiction-driven invalidation, and LightRAG's incremental dual-level entity/relation retrieval. Microsoft GraphRAG contributes the community-summary/global-search idea and the clearest "providers & factories" vocabulary, but its reference implementation is in maintenance mode and its 3.3.0 incremental update has open stale-hierarchy bugs (issue #2632, Nov 2026). The Rust corner (GraphRAG-rs, Cognee-RS) proves embedded Rust graph/vector storage is viable but neither is ontology-first, so it supplies the substrate, not the design. A defensible descent is therefore E+B/C: ontology as the governing artifact and provenance model, incremental entity/relation indexing and hybrid retrieval for freshness, with GraphRAG-style community summaries only if corpus-level sensemaking is a named job.

"Provider specialization" is a real seam inside each Python framework and a metaphor at the ecosystem level. GraphRAG literally names LLM/input/cache/logger/storage/vector-store/workflow providers and factories; LightRAG exposes four storage roles; Graphiti exposes a graph driver plus LLM/embedder/cross-encoder; neo4j-graphrag exposes Retriever/LLMBase/Embedder/EntityRelationExtractor/KGWriter; LlamaIndex exposes PropertyGraphStore/kg_extractors/CustomPGRetriever; TrustGraph exposes flow processors and treats the ontology as importable data. But none defines an "ontology graph provider" interface, and none can host a Rust implementation as a plugin. For a standalone Rust service, the real cross-language seam is the agent-facing one (MCP tools or HTTP), plus whatever internal storage/extractor/retriever seams the service defines for itself. The phrase names the service's role — it is the graph/ontology provider to agents — not an interface it implements.

The evidence is strong on mechanism and weak on comparative quality. Cost, staleness, extraction fragility, schema-guidance-versus-enforcement, and graph poisoning are all documented by the projects themselves (GraphRAG's "expensive indexing" and ~75% extraction share; its 281-minute/1M-token run; LightRAG's 610k-token versus <100-token retrieval; GraphRAG #2632; Graphiti's JSON-schema failures; neo4j-graphrag's "guidance, not constraints"; GragPoison's 98% success). The headline answer-quality numbers are mostly system-authored, LLM-judged, and small-scale, and the independent RAG-vs-GraphRAG benchmark finds task-dependent results rather than a winner. Ontology-first is coherent, implementable, and has promising results (OG-RAG +55% recall, OntoRAG 85%/75% comprehensiveness wins), but no independent at-scale study isolates the ontology constraint from graph structure and retrieval design. That is enough to choose a lineage; it is not enough to promise a quality win.
