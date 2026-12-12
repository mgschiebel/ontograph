# 02 — The graph-RAG landscape: systems, seams, data models, and failure modes

Research ticket: `.scratch/ontology-graph-provider/issues/02-research-graphrag-landscape.md`
Written: 12 December 2026. All web sources accessed 12 December 2026 unless a publication/revision date is given.

## What this report answers

1. What the named systems actually are, and which data model each commits to.
2. Whether any of them exposes a real "provider" seam that an ontology graph specialization could plug into.
3. What they document about cost, extraction quality, staleness, drift, latency, and answer quality versus plain vector RAG.
4. Where ontology-first systems differ from emergent-entity-graph systems, and how strong the evidence is that a schema constraint helps.

The short version is in §7; the per-system evidence is in §§1–6.

---

## 1. The systems and their models

### 1.1 Microsoft GraphRAG

**What it is.** A Python data pipeline that uses an LLM to extract entities, relationships, and optionally claims from text; runs Leiden community detection over the entity graph; generates bottom-up community summaries; and answers queries by map-reduce over those summaries (global search), by entity-neighborhood expansion (local search), or by a combined DRIFT search ([GraphRAG docs, home](https://microsoft.github.io/graphrag/), accessed 12 Dec 2026; [Edge et al., “From Local to Global”, arXiv:2404.16130v2](https://arxiv.org/abs/2404.16130), revised 19 Feb 2025).

**Status.** The GitHub README now says the project “is largely in maintenance mode, and won't be accepting new PRs or implementing new features,” with bug fixes and dependency/CVE updates only ([microsoft/graphrag README](https://github.com/microsoft/graphrag), accessed 12 Dec 2026). That is a material landscape fact, not a quality judgment: the reference implementation is stable but no longer evolving.

**Model.** Property-graph-shaped entity/relationship tables plus a community hierarchy; outputs are Parquet tables (`entities`, `relationships`, `text_units`, `communities`, `community_reports`), not a graph database ([GraphRAG outputs docs](https://microsoft.github.io/graphrag/index/outputs/), accessed 12 Dec 2026). It can ingest an existing graph only by supplying those tables in GraphRAG's schema (“Bring Your Own Graph”) ([GraphRAG BYOG docs](https://microsoft.github.io/graphrag/index/byog/), accessed 12 Dec 2026).

**Documented cost.** The README warns that “GraphRAG indexing can be an expensive operation” ([README](https://github.com/microsoft/graphrag), accessed 12 Dec 2026). The docs estimate graph extraction is “roughly 75% of indexing cost” ([Indexing Methods](https://microsoft.github.io/graphrag/index/methods/), accessed 12 Dec 2026). In the paper's experiment, indexing a ~1M-token podcast corpus took 281 minutes on a 16 GB VM with GPT-4 Turbo ([arXiv:2404.16130v2](https://arxiv.org/abs/2404.16130), §4.1.3, revised 19 Feb 2025). Microsoft's own cheaper variant, LazyGraphRAG, reports indexing cost “identical to vector RAG and 0.1% of the costs of full GraphRAG,” and global-query cost “more than 700 times lower” at comparable quality ([Microsoft Research blog, 25 Nov 2024](https://www.microsoft.com/en-us/research/blog/lazygraphrag-setting-a-new-standard-for-quality-and-cost/)).

**Answer-quality claim.** Against vector RAG on global sensemaking questions, GraphRAG reports comprehensiveness win rates of 72–83% and diversity win rates of 62–82% across two ~1M-token corpora, judged by an LLM ([arXiv:2404.16130v2](https://arxiv.org/abs/2404.16130), §5.1, revised 19 Feb 2025). Those numbers are for global/thematic questions, not single-fact lookup; the same paper notes vector RAG produces the most “direct” answers.

**Known quality limits.** The paper uses exact string matching for entity resolution, with softer matching left as an adjustment ([arXiv:2404.16130v2](https://arxiv.org/abs/2404.16130), §3.1.3). The README says out-of-the-box prompts “may not yield the best possible results” and recommends prompt tuning ([README](https://github.com/microsoft/graphrag), accessed 12 Dec 2026).

### 1.2 LightRAG

**What it is.** A Python graph-RAG framework with a dual-level retrieval scheme: low-level retrieval over specific entities/relations, high-level retrieval over broader relation keywords, plus a `mix` mode that adds naive vector chunk retrieval ([Guo et al., “LightRAG”, arXiv:2410.05779v3](https://arxiv.org/abs/2410.05779), revised 28 Apr 2025; [HKUDS/LightRAG README](https://github.com/HKUDS/LightRAG), accessed 12 Dec 2026). The repo labels it EMNLP 2025.

**Model.** A knowledge graph plus vectors, split across four storage roles: KV (LLM cache, chunks, extraction results), vector (chunks, entities, relations), graph, and document-status ([README](https://github.com/HKUDS/LightRAG), accessed 12 Dec 2026). Defaults are in-process/JSON/NetworkX/NanoVectorDB and the README says they are “suitable only for small-scale testing and evaluation, not for production” ([README](https://github.com/HKUDS/LightRAG), accessed 12 Dec 2026).

**Cost/latency claims.** On the Legal dataset the paper compares GraphRAG's global search at 610 community summaries × ~1,000 tokens (610k tokens, hundreds of API calls) with LightRAG at “fewer than 100 tokens” and one API call ([arXiv:2410.05779v3](https://arxiv.org/abs/2410.05779), §4.5, revised 28 Apr 2025). It also argues GraphRAG's incremental update requires dismantling and regenerating community reports at roughly 1,399 × 2 × 5,000 tokens, while LightRAG unions new entities/relations into the existing graph ([same paper](https://arxiv.org/abs/2410.05779), §3.1 and §4.5).

**Answer-quality claim.** In LLM-judged win rates over four UltraDomain corpora, LightRAG reports overall win rates of roughly 60–85% against naive RAG, RQ-RAG, and HyDE, and much narrower margins against GraphRAG (≈50–55% overall), with the largest gaps on the Legal corpus ([arXiv:2410.05779v3](https://arxiv.org/abs/2410.05779), Table 1, revised 28 Apr 2025). This is a system-authored evaluation on one benchmark family.

**Operational/security posture.** The README warns that `lightrag-server` binds `0.0.0.0` and ships with authentication off; users must set `LIGHTRAG_API_KEY` or account auth before exposing it ([README](https://github.com/HKUDS/LightRAG), accessed 12 Dec 2026). That is directly relevant to the requester's authenticated-endpoint constraint: authentication is an add-on, not a default.

### 1.3 Graphiti / Zep

**What it is.** Graphiti is an open-source Python framework for a temporal context graph; Zep is the commercial context layer built on it ([getzep/graphiti README](https://github.com/getzep/graphiti), accessed 12 Dec 2026; [Rasmussen et al., “Zep”, arXiv:2501.13956v1](https://arxiv.org/abs/2501.13956), 20 Jan 2025).

**Model.** Three tiers: episode subgraph (raw messages/text/JSON with provenance), semantic entity subgraph (entities and fact edges), and community subgraph (label-propagation communities with summaries) ([arXiv:2501.13956v1](https://arxiv.org/abs/2501.13956), §2, 20 Jan 2025). Facts carry four timestamps: transaction created/expired and valid/invalid, i.e. bi-temporal validity ([same paper](https://arxiv.org/abs/2501.13956), §2.2.3). New contradicting facts invalidate old edges rather than deleting them ([same](https://arxiv.org/abs/2501.13956)).

**Ontology posture.** The README says the framework supports “both prescribed and learned ontology”: entity and edge types can be declared as Pydantic models, or structure can emerge from data ([README](https://github.com/getzep/graphiti), accessed 12 Dec 2026). There are entity/edge type hierarchies and `identity_properties` for matching ([same README](https://github.com/getzep/graphiti)). This is a lightweight typed schema, not OWL/RDFS.

**Cost/latency claims.** In LongMemEval, Zep reports +15.2% (GPT-4o-mini) and +18.5% (GPT-4o) accuracy over a full-context baseline, with ~90% lower response latency (2.58–3.20 s vs 28.9–31.3 s) and ~1.6k context tokens vs ~115k ([arXiv:2501.13956v1](https://arxiv.org/abs/2501.13956), Table 2, 20 Jan 2025). The README makes stronger vendor claims: Zep “sub-200ms performance at scale,” Graphiti “typically sub-second latency” ([README](https://github.com/getzep/graphiti), accessed 12 Dec 2026). Treat the README numbers as vendor claims; the paper numbers are measured against full-context, not vector RAG.

**Known limits.** Graphiti's README says it works best with LLMs that support structured output; smaller/local models frequently emit JSON that does not match the schema, surfacing as extraction failures ([README](https://github.com/getzep/graphiti), accessed 12 Dec 2026). Its community updates use label propagation, which the paper says makes communities diverge from a full run and requires periodic refreshes ([arXiv:2501.13956v1](https://arxiv.org/abs/2501.13956), §2.3). The reference MCP and REST servers explicitly have “no authentication, no authorization, and no prompt-injection protection” and must not be exposed to an untrusted network ([README](https://github.com/getzep/graphiti), accessed 12 Dec 2026).

### 1.4 neo4j-graphrag

**What it is.** Neo4j's first-party Python package for GraphRAG, renamed from `neo4j-genai` ([Neo4j GraphRAG for Python docs](https://neo4j.com/docs/neo4j-graphrag-python/current/), accessed 12 Dec 2026). It provides retrievers, LLM/embedder wrappers, and an experimental knowledge-graph builder pipeline.

**Model.** Neo4j property graph, queried with Cypher; vector and full-text indexes live in Neo4j, with optional external vector stores (Weaviate, Pinecone, Qdrant) ([User Guide: RAG](https://neo4j.com/docs/neo4j-graphrag-python/current/user_guide_rag.html), accessed 12 Dec 2026). The KG builder adds a lexical graph of Document/Chunk nodes plus extracted entities/relations, with optional entity resolution ([User Guide: KG Builder](https://neo4j.com/docs/neo4j-graphrag-python/current/user_guide_kg_builder.html), accessed 12 Dec 2026).

**Schema posture — important.** The docs are explicit that the schema is “a guiding structure” and “does not impose strict constraints on the model's output”: the LLM may emit extra labels, relationship types, or properties, and by default all extracted elements are retained ([KG Builder docs, “Schema Guidance and Graph Filtering”](https://neo4j.com/docs/neo4j-graphrag-python/current/user_guide_kg_builder.html), accessed 12 Dec 2026). Strictness is opt-in via `additional_node_types`, `additional_relationship_types`, `additional_patterns`, and `EXISTENCE` constraints, with pruning of violations ([same docs](https://neo4j.com/docs/neo4j-graphrag-python/current/user_guide_kg_builder.html)). That is a primary admission that “schema-guided” is not the same as “schema-enforced.”

**Quality controls.** Entity resolution is a separate step with three resolvers: exact label+name, spaCy semantic similarity, or RapidFuzz; the docs warn that the similarity resolvers replace nodes and trade precision for speed ([KG Builder docs](https://neo4j.com/docs/neo4j-graphrag-python/current/user_guide_kg_builder.html), accessed 12 Dec 2026). Structured output is supported for OpenAI/Vertex/Anthropic and improves extraction reliability; other providers raise on structured-output requests ([User Guide: RAG, “Structured Output”](https://neo4j.com/docs/neo4j-graphrag-python/current/user_guide_rag.html), accessed 12 Dec 2026).

### 1.5 LlamaIndex PropertyGraphIndex

**What it is.** A library orchestration layer: `PropertyGraphIndex` runs one or more `kg_extractors` over chunks, attaches entities/relations to node metadata, stores them in a `PropertyGraphStore`, and queries through one or more `PGRetriever` sub-retrievers ([LlamaIndex “Using a Property Graph Index” docs](https://docs.llamaindex.ai/en/stable/module_guides/indexing/lpg_index_guide/), accessed 12 Dec 2026).

**Model.** Labeled property graph (`EntityNode`, `Relation`, `LabeledNode`), with stores for SimplePropertyGraphStore (in-memory/disk), Neo4j, Nebula, TiDB, and FalkorDB ([same docs](https://docs.llamaindex.ai/en/stable/module_guides/indexing/lpg_index_guide/)). Retrievers include LLM synonym keyword lookup, vector context, text-to-Cypher, Cypher template, and custom subclasses ([same docs](https://docs.llamaindex.ai/en/stable/module_guides/indexing/lpg_index_guide/)).

**Schema posture.** `DynamicLLMPathExtractor` accepts allowed entity/relation types but “will help guide the LLM, but will not enforce exactly those types.” `SchemaLLMPathExtractor` is the strict option: Pydantic models, structured outputs, per-path validation, `strict=True` to reject triples outside the schema, `raise_on_error` to control failure behavior ([same docs](https://docs.llamaindex.ai/en/stable/module_guides/indexing/lpg_index_guide/)). This is the clearest “schema as a dial” design in the landscape.

### 1.6 Cognee

**What it is.** An open-source Python “AI memory” SDK, not a graph-RAG service: `remember` / `recall` / `improve` / `forget` over documents, conversations, and code ([topoteretes/cognee README](https://github.com/topoteretes/cognee), accessed 12 Dec 2026). Current release notes run to v1.6.12 on 4 Dec 2026 ([same README](https://github.com/topoteretes/cognee)).

**Ontology support.** Cognee can ground extraction against an OWL ontology via `RDFLibOntologyResolver` ([Cognee “Ontology Quickstart” docs](https://docs.cognee.ai/guides/ontology-support), accessed 12 Dec 2026). Important limits from the docs: it reads only `owl:Class`, `rdf:type`, `rdfs:subClassOf`, and `owl:ObjectProperty`; it ignores `owl:DatatypeProperty`; default `annotate` mode keeps unmatched entities, and `strict` mode drops them and their edges; the ontology file is parsed once at initialization with no hot reload ([same docs](https://docs.cognee.ai/guides/ontology-support)). The docs warn that strict mode on a real corpus can drop most of what extraction produces unless the ontology covers the vocabulary ([same docs](https://docs.cognee.ai/guides/ontology-support)).

**Model choice.** Cognee is hybrid: a Pydantic `DataPoint` graph model constrains extraction shape before the LLM runs, while the OWL ontology grounds names afterwards; its docs describe these as complementary ([Cognee “Custom Graph Model” docs](https://docs.cognee.ai/guides/custom-graph-model), accessed 12 Dec 2026). It also ships a Rust sibling, `cognee-rs`, an embedded AI memory engine using SQLite + Ladybug + LanceDB ([topoteretes/cognee-rs README](https://github.com/topoteretes/cognee-rs), accessed 12 Dec 2026) — see §1.10.

### 1.7 TrustGraph

**What it is.** An open-source “ontology hypergraph toolkit for AI agents”: RDF/RDF-star/named-graph store, OWL ontology import, SHACL-AF policy evaluation, PROV-O lineage, SPARQL 1.1, GraphRAG/DocumentRAG/OntologyRAG flows, and an MCP server ([trustgraph-ai/trustgraph README](https://github.com/trustgraph-ai/trustgraph), accessed 12 Dec 2026). Apache-2.0.

**Ontology-first, concretely.** The Ontology RAG guide defines the ingest flow as: chunk documents → load an OWL ontology into memory → extract entities/relations using the ontology → embed entities → store relations in a knowledge graph → retrieve by similarity then traverse → generate ([TrustGraph Ontology RAG guide](https://docs.trustgraph.ai/guides/ontology-rag/), accessed 12 Dec 2026). The README adds that extracted triples are checked against ontology domain/range and subclass constraints and “triples that break the rules are rejected”; a similarity-based selector picks the relevant ontology fragment per chunk ([README](https://github.com/trustgraph-ai/trustgraph), accessed 12 Dec 2026). It also states plainly: “It is not a full OWL reasoner” ([same README](https://github.com/trustgraph-ai/trustgraph)).

**Why RDF rather than a property graph.** TrustGraph's README argues that “flat property graphs and vector databases cannot solve enterprise AI alone” and uses named graphs + RDF-star to version ontologies, logic, prompts, configs, policies, and data in one store with cross-graph PROV-O lineage ([README](https://github.com/trustgraph-ai/trustgraph), accessed 12 Dec 2026). This is a vendor rationale, but it is the clearest articulation of what the RDF model buys: global identifiers, statement-about-statement, named-graph versioning, and standards-based provenance.

**Cost.** TrustGraph publishes an ingest benchmark on the 1.55M-token NASA Challenger report: 8.5 minutes on 8× Intel Gaudi 2 with Llama-3.3-70B, up to 289 minutes on a 128-core Xeon with the same model ([TrustGraph Benchmarks](https://docs.trustgraph.ai/benchmarks.html), accessed 12 Dec 2026). The Ontology RAG guide warns that “it can take many minutes or hours to process large documents” ([guide](https://docs.trustgraph.ai/guides/ontology-rag/), accessed 12 Dec 2026).

**Agent surface.** TrustGraph's MCP server includes bearer-token authentication ([README](https://github.com/trustgraph-ai/trustgraph), accessed 12 Dec 2026), unlike Graphiti's reference server. That makes it the closest published example of an ontology-first graph backend with an authenticated agent endpoint.

### 1.8 OntoRAG — a name collision, and three different things

This ticket's “OntoRAG” resolves to at least three distinct projects. They should not be conflated:

1. **The arXiv paper** (Tiwari, Lone, Pal), “OntoRAG: Enhancing Question-Answering through Automated Ontology Derivation from Unstructured Knowledge Bases,” 31 May 2025. It automates ontology derivation from electrical-relay PDFs and reports a comprehensiveness win rate of 85% against vector RAG and 75% against GraphRAG's best configuration ([arXiv:2506.00664](https://arxiv.org/abs/2506.00664), 31 May 2025). It is a pipeline paper, not a maintained service; the abstract describes web scraping, PDF parsing, hybrid chunking, extraction, KG construction, and ontology creation.
2. **`ontorag/ontorag`** — an Apache-2.0 Python CLI/library that describes itself as “an ontology-first alternative to traditional RAG.” It builds RDF, uses a versioned “Schema Card” with LLM-proposed classes/properties and deterministic merge, extracts instances with per-fact provenance (Web Annotation `orp:Mention` with quote/page/section), serves SPARQL, projects optionally to Neo4j as a parallel serving target, and ships two MCP servers (knowledge graph + ontology catalog) ([ontorag/ontorag README](https://github.com/ontorag/ontorag), accessed 12 Dec 2026). Status: “experimental but functional” ([same README](https://github.com/ontorag/ontorag)). This is the closest published shape to the requester's stated concept.
3. **`schwallergroup/ontorag`** — an MIT-licensed research package for ontology-grounded Q&A in scientific discovery, with an `OntoGen` ontology-generation subpackage ([schwallergroup/ontorag README](https://github.com/schwallergroup/ontorag), accessed 12 Dec 2026; citation year 2025).

The existence of (2) matters for the decision: an ontology-first RAG with MCP servers and provenance already exists in Python, at small scale. It is prior art to descend from or deliberately diverge from, not a green field.

### 1.9 Comparable ontology-driven retrieval work

- **OG-RAG** (Sharma, Kumar, Li; EMNLP 2025): builds a hypergraph of domain documents with hyperedges grounded in a domain ontology, then retrieves a minimal set of hyperedges. Reports +55% recall of accurate facts, +40% response correctness, +27% fact-based reasoning accuracy, and 30% faster attribution vs baselines across four LLMs ([ACL Anthology 2025.emnlp-main.1674](https://aclanthology.org/2025.emnlp-main.1674/), November 2025; code at `microsoft/ograg2`).
- **KAG** (Ant Group): a professional-domain knowledge-service framework with LLM-friendly knowledge representation, mutual indexing between graph and chunks, and a logical-form-guided hybrid reasoning engine. Reports relative F1 improvements of 19.6% on 2Wiki and 33.5% on HotpotQA over prior RAG methods, and production use in E-Government/E-Health Q&A ([Liang et al., arXiv:2409.13731v3](https://arxiv.org/abs/2409.13731), 26 Sep 2024). It is ontology-adjacent rather than a pure OWL system, but it is the strongest production-scale example of schema-aware graph retrieval in the set.

### 1.10 The Rust corner of the landscape

Two Rust projects matter because they prove parts of the constraint are already served, while also showing what is missing:

- **GraphRAG-rs** (`automataIA/graphrag-rs`, MIT): a Rust library/CLI that turns text into a searchable graph. The maintained 0.3 path is deliberately local: hash embeddings, lexical retrieval, rule-based entity extraction, no LLM or network service required; LLM and Qdrant integrations are opt-in ([README](https://github.com/automataIA/graphrag-rs), accessed 12 Dec 2026). The repo contains a `graphrag-server` crate ([repo tree](https://github.com/automataIA/graphrag-rs), accessed 12 Dec 2026), but the README does not document an ontology layer, SPARQL, or MCP.
- **Cognee-RS** (`topoteretes/cognee-rs`, Apache-2.0/MIT): an embedded Rust AI-memory engine with SQLite + Ladybug graph + LanceDB, a `remember`/`recall`/`improve`/`forget` API, and language bindings. It targets fast boot (~350 ms) and searches (~260 ms) and explicitly matches Python Cognee's single-owning-process model for file-backed graph stores; cross-process locking is out of scope ([README](https://github.com/topoteretes/cognee-rs), accessed 12 Dec 2026).

Neither is ontology-first. Neither exposes an MCP server in its README. So the Rust ecosystem supplies embedded storage/retrieval precedent, not an ontology-graph provider lineage.

---

## 2. RDF/OWL versus property graphs: who chooses which, and why

### 2.1 What each model actually is

**RDF.** A statement is a subject–predicate–object triple; subjects/objects are IRIs or blank nodes, objects can also be literals with datatypes or language tags; IRIs are global identifiers; RDF datasets can group statements into named graphs; RDFS adds classes, properties, domain/range, subclass/subproperty; OWL is an RDF vocabulary for richer modeling; RDF's model-theoretic semantics permits entailment ([W3C RDF 1.1 Primer](https://www.w3.org/TR/rdf11-primer/), 24 June 2014, §3–§6). The primer's stated value proposition is exchange and interlinking across applications without loss of meaning, plus inference.

**Property graph.** Nodes and edges with labels and key/value properties, queried by graph pattern matching. It became an ISO standard as GQL, ISO/IEC 39075:2024, published 17 April 2024 ([GQL Standards site](https://www.gqlstandards.org/), 17 Apr 2024). SQL/PGQ puts property-graph pattern matching inside SQL; the two share a graph pattern language ([same site](https://www.gqlstandards.org/); [Libkin et al., “GQL and SQL/PGQ”, PVLDB 18](https://www.vldb.org/pvldb/vol18/p1798-libkin.pdf), 2025).

### 2.2 Who picks which

| System | Storage model | Schema formalism | Why (as documented) |
|---|---|---|---|
| Microsoft GraphRAG | Entity/relationship tables with a property-graph shape | None formal; optional `entity_types` hint list | Pipeline output is Parquet tables; BYOG accepts its table schema, not arbitrary graphs ([docs](https://microsoft.github.io/graphrag/index/byog/), accessed 12 Dec 2026) |
| LightRAG | Property graph (NetworkX/Neo4j/Memgraph) + vectors | None formal | Four pluggable stores; graph used for traversal, vectors for entry ([README](https://github.com/HKUDS/LightRAG), accessed 12 Dec 2026) |
| Graphiti/Zep | Property graph (Neo4j/FalkorDB/Neptune/Relate) | Pydantic entity/edge types; prescribed or learned | Framework supplies graph driver, LLM, embedder; app supplies service ([README](https://github.com/getzep/graphiti), accessed 12 Dec 2026) |
| neo4j-graphrag | Neo4j property graph | Optional node/relationship/pattern schema; guidance by default | Neo4j is the storage and query engine ([docs](https://neo4j.com/docs/neo4j-graphrag-python/current/user_guide_kg_builder.html), accessed 12 Dec 2026) |
| LlamaIndex | Property graph stores | Optional Pydantic schema; strict or guided extractors | Graph store abstraction is LPG-shaped ([docs](https://docs.llamaindex.ai/en/stable/module_guides/indexing/lpg_index_guide/), accessed 12 Dec 2026) |
| Cognee | Pydantic DataPoint graph + OWL grounding | OWL classes/object properties for grounding; graph model for extraction shape | Hybrid; OWL ignored for datatype properties ([docs](https://docs.cognee.ai/guides/ontology-support), accessed 12 Dec 2026) |
| TrustGraph | RDF/RDF-star + named graphs | OWL/RDFS imported; SHACL-AF policies; not a full OWL reasoner | Vendor argues flat property graphs collapse context and cannot version/provenance natively ([README](https://github.com/trustgraph-ai/trustgraph), accessed 12 Dec 2026) |
| OntoRAG tool | RDF/Turtle canonical; optional Neo4j projection | OWL/TTL baselines + versioned Schema Card | RDF for governance/provenance; Neo4j as parallel serving target, not canonical ([README](https://github.com/ontorag/ontorag), accessed 12 Dec 2026) |
| OG-RAG | Hypergraph grounded in a domain ontology | Domain ontology | Retrieval over hyperedges, not a graph database ([ACL 2025](https://aclanthology.org/2025.emnlp-main.1674/), Nov 2025) |

**Interpretation, not a source claim:** the split tracks the query and governance job. Teams that need fast local traversal, shortest-path-style queries, and a mature operational database choose LPG (Neo4j/Cypher/GQL). Teams that need shared global identifiers, schema semantics, statement-level provenance, named-graph versioning, and interchange with other datasets choose RDF. The strongest documented case for RDF in this set is TrustGraph's versioning/provenance/policy argument; the strongest documented case for LPG is the simple fact that most of the retrieval frameworks are built on Neo4j or NetworkX and inherit its query model.

### 2.3 What this means for an "ontology graph provider"

If the service's ontology is meant to be a real, shared, inspectable artifact — with class/property semantics, versioning, and per-fact provenance — the RDF lineage is the one with vocabulary for it (RDFS/OWL, named graphs, PROV-O, SHACL). If the ontology is only an extraction hint list, an LPG with typed nodes/edges is sufficient and cheaper to operate. The landscape contains both, and several systems blur the line (Cognee, OntoRAG's Neo4j projection). The choice is therefore about what the ontology *is for*, not about which graph database is fashionable.

---

## 3. Is there a real "provider" seam?

### 3.1 What each system exposes

| System | Named extension points | Granularity | Could an external Rust process plug in? |
|---|---|---|---|
| Microsoft GraphRAG | Factories for language model, input reader, cache, logger, storage, vector store, pipeline/workflows ([Indexing Architecture, “Providers & Factories”](https://microsoft.github.io/graphrag/index/architecture/), accessed 12 Dec 2026) | Python classes registered by string name; custom `run_workflow` | No. It is an in-process Python library; there is no network provider protocol. A Rust service could only imitate the pipeline or emit/consume its tables. |
| LightRAG | `KV_STORAGE`, `VECTOR_STORAGE`, `GRAPH_STORAGE`, `DOC_STATUS_STORAGE`; LLM binding; parser engines; chunker callback ([README](https://github.com/HKUDS/LightRAG), accessed 12 Dec 2026) | Python storage classes implementing four roles | No cross-language contract; graph storage classes are Python implementations. |
| Graphiti | `graph_driver` (Neo4j/FalkorDB/Neptune/Relate), `llm_runtime`/`llm_transport`, embedder, cross-encoder, `entity_types`/`edge_types` ([README](https://github.com/getzep/graphiti), accessed 12 Dec 2026) | Python driver/client classes; Pydantic type models | No. Contributing a graph driver means writing Python against its driver interface. |
| neo4j-graphrag | `Retriever` base class, `LLMBase`, `Embedder`, `EntityRelationExtractor`, `KGWriter`, pipeline components ([RAG guide](https://neo4j.com/docs/neo4j-graphrag-python/current/user_guide_rag.html); [KG Builder guide](https://neo4j.com/docs/neo4j-graphrag-python/current/user_guide_kg_builder.html), accessed 12 Dec 2026) | Python ABCs; Neo4j storage fixed | No. You would subclass Python interfaces; the database is Neo4j. |
| LlamaIndex | `PropertyGraphStore`, `kg_extractors`, `CustomPGRetriever`/`BasePGRetriever`, graph stores ([docs](https://docs.llamaindex.ai/en/stable/module_guides/indexing/lpg_index_guide/), accessed 12 Dec 2026) | Python subclasses and pluggable stores | No. Library-level seam only. |
| Cognee | `RDFLibOntologyResolver`, `graph_model` (Pydantic/JSON schema), custom tasks/pipelines, storage/LLM adapters ([ontology docs](https://docs.cognee.ai/guides/ontology-support); [custom graph model docs](https://docs.cognee.ai/guides/custom-graph-model), accessed 12 Dec 2026) | Python interfaces and data models | No. It is an SDK/API service; the Rust sibling is a separate implementation. |
| TrustGraph | `AsyncProcessor`, `FlowProcessor`, service base classes, flow specifications, custom processing ([Extending TrustGraph](https://docs.trustgraph.ai/reference/extending/), accessed 12 Dec 2026) | Python processor classes composed into flows; ontology is data, not code | No direct plugin ABI, but the seam is coarser (flow processors) and the ontology is an importable file, so an external service can interoperate at the data/protocol level. |
| OntoRAG tool | `GraphBackend` ABC (`SparqlBackend`, local/remote), MCP backends, pluggable ingest engines, ontology catalog ([README](https://github.com/ontorag/ontorag), accessed 12 Dec 2026) | Python ABC + MCP tool surface | It already exposes MCP; an agent can consume it, but a Rust process cannot be its backend without implementing Python. |

### 3.2 The word "provider" in GraphRAG is real — but narrower than it sounds

GraphRAG's architecture page explicitly calls these “Providers & Factories” and says they allow “deep customization to support your own implementations of models, storage, and so on” ([Indexing Architecture](https://microsoft.github.io/graphrag/index/architecture/), accessed 12 Dec 2026). So “provider” is not invented by this effort. But the provider units are *LLM, input reader, cache, logger, storage, vector store, workflow* — not “ontology graph.” The “knowledge model” is described as “an abstraction over the underlying data storage technology” ([same page](https://microsoft.github.io/graphrag/index/architecture/)), yet a custom storage provider still has to store GraphRAG's tables; it is not a general graph-provider contract.

The same pattern repeats elsewhere: every mature system has a seam for storage, extraction, retrieval, or LLM calls. None has a named “ontology provider” interface. The closest named concepts are:

- TrustGraph's **Ontology RAG flow** (a retrieval method, not an interface) ([guide](https://docs.trustgraph.ai/guides/ontology-rag/), accessed 12 Dec 2026);
- OntoRAG's **ontology catalog** and **Schema Card** (data artifacts plus MCP tools) ([README](https://github.com/ontorag/ontorag), accessed 12 Dec 2026);
- Cognee's **ontology resolver** (a Python class that reads OWL) ([docs](https://docs.cognee.ai/guides/ontology-support), accessed 12 Dec 2026).

### 3.3 The seam that actually exists for this service

For a standalone Rust service, the only seam that crosses the language boundary is the agent-facing one: MCP tools or an HTTP API. That is where the “provider” role is real — the service provides graph/ontology retrieval *to agents*. Graphiti ships a reference MCP server ([README](https://github.com/getzep/graphiti), accessed 12 Dec 2026), TrustGraph ships an authenticated MCP server ([README](https://github.com/trustgraph-ai/trustgraph), accessed 12 Dec 2026), OntoRAG ships two MCP servers ([README](https://github.com/ontorag/ontorag), accessed 12 Dec 2026), and Cognee documents an MCP server ([README](https://github.com/topoteretes/cognee), accessed 12 Dec 2026). None of those MCP servers is itself an “ontology provider” contract; they are tool surfaces over their own stores.

So: **“provider specialization” is a real seam inside each Python framework, and a metaphor at the ecosystem level.** A Rust service cannot specialize GraphRAG, LightRAG, Graphiti, or LlamaIndex in the sense of implementing their provider interface. It can descend from their architectures, borrow their pipeline shapes, and expose its own provider seam to agents.

---

## 4. Documented failure modes and costs

### 4.1 Extraction quality

- **Exact-match entity resolution.** GraphRAG's paper uses exact string matching for entity matching ([arXiv:2404.16130v2](https://arxiv.org/abs/2404.16130), §3.1.3, revised 19 Feb 2025). Names that differ by case, aliasing, or transliteration become separate nodes; the paper argues duplicate entities are “generally” clustered together later, but this is a known weak point.
- **Prompt sensitivity.** GraphRAG's README says defaults may not yield the best results and recommends prompt tuning ([README](https://github.com/microsoft/graphrag), accessed 12 Dec 2026). LightRAG's README similarly says extraction quality depends heavily on the extraction LLM and recommends a non-thinking, cost-effective model for extraction and a stronger model for answering ([README](https://github.com/HKUDS/LightRAG), accessed 12 Dec 2026).
- **Structured-output dependence.** Graphiti says small/local models frequently emit JSON that does not match the requested schema, causing extraction failures; it exposes `json_schema` vs `json_object` modes because some providers do not actually constrain output ([README](https://github.com/getzep/graphiti), accessed 12 Dec 2026). neo4j-graphrag makes structured output available only for OpenAI/Vertex/Anthropic and raises for others ([RAG guide](https://neo4j.com/docs/neo4j-graphrag-python/current/user_guide_rag.html), accessed 12 Dec 2026).
- **Schema is guidance by default.** neo4j-graphrag explicitly says the model may emit extra labels/types/properties and all are retained by default ([KG Builder docs](https://neo4j.com/docs/neo4j-graphrag-python/current/user_guide_kg_builder.html), accessed 12 Dec 2026). LlamaIndex's `DynamicLLMPathExtractor` “will help guide the LLM, but will not enforce exactly those types” ([docs](https://docs.llamaindex.ai/en/stable/module_guides/indexing/lpg_index_guide/), accessed 12 Dec 2026).
- **Entity-resolution trade-offs.** neo4j-graphrag offers exact, semantic, and fuzzy resolvers; the docs warn the similarity resolvers replace nodes and trade precision for speed ([KG Builder docs](https://neo4j.com/docs/neo4j-graphrag-python/current/user_guide_kg_builder.html), accessed 12 Dec 2026). Zep uses an LLM for entity resolution and edge deduplication, constrained to edges between the same entity pair to reduce search space ([arXiv:2501.13956v1](https://arxiv.org/abs/2501.13956), §2.2, 20 Jan 2025).

### 4.2 Indexing and ingest cost

| System | Documented cost | Source |
|---|---|---|
| GraphRAG | “indexing can be an expensive operation”; graph extraction ~75% of indexing cost; 281 min for ~1M tokens with GPT-4 Turbo | [README](https://github.com/microsoft/graphrag); [Indexing Methods](https://microsoft.github.io/graphrag/index/methods/); [paper §4.1.3](https://arxiv.org/abs/2404.16130) |
| GraphRAG (Lazy) | indexing = vector RAG cost, 0.1% of full GraphRAG; global query cost 700× lower | [MSR blog, 25 Nov 2024](https://www.microsoft.com/en-us/research/blog/lazygraphrag-setting-a-new-standard-for-quality-and-cost/) |
| LightRAG | extraction is one LLM call per chunk; retrieval <100 tokens/1 call vs GraphRAG's 610k tokens/610 calls; incremental avoids community rebuild | [arXiv:2410.05779v3](https://arxiv.org/abs/2410.05779), §3.1, §4.5, revised 28 Apr 2025 |
| TrustGraph | 1.55M-token corpus: 8.5 min on 8× Gaudi 2; 289 min on 128-core Xeon (same 70B model) | [Benchmarks](https://docs.trustgraph.ai/benchmarks.html), accessed 12 Dec 2026 |
| Zep/Graphiti | 20 concurrent LLM calls default; 429 rate limits are the stated scaling constraint | [README](https://github.com/getzep/graphiti), accessed 12 Dec 2026 |

The consistent shape: entity/relation extraction dominates ingest cost; community summarization adds another full pass; incremental update is where architectures diverge most.

### 4.3 Staleness and graph drift

- **GraphRAG incremental update is still buggy in late 2026.** Issue #2632 (opened 16 Nov 2026, GraphRAG 3.3.0) reports that incremental updates “leave stale hierarchy and member references in communities and community reports,” verified against standard incremental indexing Parquet outputs ([microsoft/graphrag issue #2632](https://github.com/microsoft/graphrag/issues/2632), 16 Nov 2026). Issue #741, the long-running incremental-indexing tracker, contains a July 2025 user report that the update flow failed with a `KeyError` and that the workaround was full re-indexing ([issue #741 comment, 8 Jul 2025](https://github.com/microsoft/graphrag/issues/741#issuecomment-3048147921)).
- **The structural reason is documented by a competitor.** LightRAG's paper argues that when new data arrives, GraphRAG must dismantle its community structure and regenerate reports, at roughly 1,399 × 2 × 5,000 tokens for the Legal dataset ([arXiv:2410.05779v3](https://arxiv.org/abs/2410.05779), §4.5, revised 28 Apr 2025). Even if the exact number is a competitor's estimate, the mechanism is real: communities are global partitions, so local edits can invalidate them.
- **Graphiti accepts drift and schedules refresh.** Its label-propagation communities let a new node join the plurality community of its neighbors, but the paper says the resulting communities “gradually diverge” from a full run, so “periodic community refreshes remain necessary” ([arXiv:2501.13956v1](https://arxiv.org/abs/2501.13956), §2.3, 20 Jan 2025).
- **Ontology staleness is a separate problem.** Cognee parses the OWL file once at initialization and does not watch the filesystem; changes are not picked up while running (query grounding is the exception) ([docs](https://docs.cognee.ai/guides/ontology-support), accessed 12 Dec 2026). TrustGraph uses named graphs to version ontologies and configs ([README](https://github.com/trustgraph-ai/trustgraph), accessed 12 Dec 2026). OntoRAG versions its Schema Card with an ISO timestamp and requires human approval before extraction ([README](https://github.com/ontorag/ontorag), accessed 12 Dec 2026). These are three different answers to the same governance question.

### 4.4 Query latency and query cost

| System/query mode | Reported cost/latency | Source |
|---|---|---|
| GraphRAG global search (C0–C3) | 26,657–746,100 tokens per query on Podcast; 39,770–1,140,266 on News; root level uses 97% fewer tokens than text summarization | [arXiv:2404.16130v2](https://arxiv.org/abs/2404.16130), Table 2, revised 19 Feb 2025 |
| GraphRAG local search | entity fan-out + neighbor context; no single latency number in the paper | [GraphRAG docs](https://microsoft.github.io/graphrag/query/local_search/), accessed 12 Dec 2026 |
| LightRAG | <100 tokens and one API call for retrieval (Legal dataset); `mix` mode slightly slower than naive | [arXiv:2410.05779v3](https://arxiv.org/abs/2410.05779), §4.5; [README](https://github.com/HKUDS/LightRAG), accessed 12 Dec 2026 |
| Zep | 2.58 s (GPT-4o) / 3.20 s (GPT-4o-mini) vs 28.9/31.3 s full-context; ~90% lower latency | [arXiv:2501.13956v1](https://arxiv.org/abs/2501.13956), Table 2, 20 Jan 2025 |
| Graphiti/Zep (vendor) | “sub-200ms at scale” (Zep), “typically sub-second” (Graphiti) | [README](https://github.com/getzep/graphiti), accessed 12 Dec 2026 |
| TrustGraph | ingest, not query: 8.5–289 min depending on hardware | [Benchmarks](https://docs.trustgraph.ai/benchmarks.html), accessed 12 Dec 2026 |

The comparison is not apples-to-apples: GraphRAG's numbers are tokens sent to an LLM, LightRAG's are retrieval tokens, Zep's are end-to-end response latency against full-context. What is consistent is that community-summary global search is the expensive mode and entity/relation retrieval is the cheap mode.

**Multi-hop latency specifically is poorly documented.** No system in this set publishes a clean per-query latency table for multi-hop questions across corpora. The independent RAG-vs-GraphRAG benchmark reports GraphRAG's quality advantage on reasoning-intensive/multi-hop questions but also analyzes efficiency trade-offs and evaluation bias rather than a single latency number ([arXiv:2502.11371v4](https://arxiv.org/abs/2502.11371), revised 7 Nov 2026). Architecturally, GraphRAG local search fans out to entity neighbors in one retrieval step, while global search is a map-reduce over many community summaries; LightRAG avoids per-query LLM traversal by retrieving entities/relations through vectors; Zep combines BM25, cosine, and bounded breadth-first search then reranks ([GraphRAG docs](https://microsoft.github.io/graphrag/query/local_search/), accessed 12 Dec 2026; [arXiv:2410.05779v3](https://arxiv.org/abs/2410.05779), §3.2; [arXiv:2501.13956v1](https://arxiv.org/abs/2501.13956), §3.1). The honest statement is: multi-hop quality is measured, multi-hop latency is mostly inferred from architecture and single-system benchmarks.

### 4.5 Answer-quality deltas versus plain vector RAG

| Study | Comparison | Reported delta | Caveat |
|---|---|---|---|
| GraphRAG paper | global sensemaking vs vector RAG | comprehensiveness 72–83%, diversity 62–82% win rates | LLM judge; two ~1M-token corpora; global questions only ([arXiv:2404.16130v2](https://arxiv.org/abs/2404.16130), §5.1) |
| LightRAG paper | vs naive RAG/RQ-RAG/HyDE/GraphRAG on UltraDomain | 60–85% vs naive/RQ-RAG/HyDE; ≈50–55% vs GraphRAG | system-authored; LLM judge; four corpora ([arXiv:2410.05779v3](https://arxiv.org/abs/2410.05779), Table 1) |
| RAG vs GraphRAG benchmark | unified RAG vs GraphRAG across QA and summarization | RAG stronger on single-hop/detail; GraphRAG stronger on multi-hop/reasoning and corpus-level summaries; design choices (local vs global) strongly affect outcomes | independent academic benchmark; the authors emphasize heterogeneous protocols and evaluation bias ([Han et al., arXiv:2502.11371v4](https://arxiv.org/abs/2502.11371), revised 7 Nov 2026) |
| Zep paper | LongMemEval vs full-context | +15.2%/+18.5% accuracy; ~90% lower latency | baseline is full-context, not vector RAG ([arXiv:2501.13956v1](https://arxiv.org/abs/2501.13956)) |
| OntoRAG paper | vs vector RAG and GraphRAG | 85% comprehensiveness win vs vector RAG; 75% vs GraphRAG best config | one domain (electrical relays); LLM judge; 31 May 2025 ([arXiv:2506.00664](https://arxiv.org/abs/2506.00664)) |
| OG-RAG | ontology-grounded hypergraph retrieval vs baselines | +55% fact recall, +40% response correctness, +27% fact-based reasoning | four LLMs; domain corpora; EMNLP 2025 ([ACL](https://aclanthology.org/2025.emnlp-main.1674/)) |
| KAG | multi-hop QA vs prior RAG | +19.6% F1 on 2Wiki, +33.5% on HotpotQA (relative) | Ant Group; professional domains ([arXiv:2409.13731v3](https://arxiv.org/abs/2409.13731)) |

**Plain reading:** graph-RAG tends to win on corpus-level, multi-hop, and reasoning-heavy questions; plain vector RAG tends to win on direct single-fact lookup and is cheaper. The magnitude depends heavily on the query mix, the judge, and the graph construction quality. No study in this set shows graph-RAG dominating vector RAG across the board.

### 4.6 Security and poisoning

- **GraphRAG under Fire** (IEEE S&P 2026): GragPoison exploits shared relations in the graph to poison multiple queries at once, with up to 98% attack success using less than 68% poisoning text; existing RAG poisoning attacks are actually *less* effective under GraphRAG, but the graph creates new shared-relation attack surfaces ([Liang et al., arXiv:2501.14050v4](https://arxiv.org/abs/2501.14050), revised 14 Oct 2025).
- **A Few Words Can Distort Graphs**: modifying fewer than 0.05% of source text can collapse QA accuracy from 95% to 50%; targeted attacks achieve 93.1% success at controlling specific answers; state-of-the-art defenses fail to detect them ([Wen et al., arXiv:2508.04276v2](https://arxiv.org/abs/2508.04276), 12 Aug 2025).
- **Reference servers are not secure by default.** Graphiti's MCP/REST examples have no auth, no authorization, and no prompt-injection protection, by design ([README](https://github.com/getzep/graphiti), accessed 12 Dec 2026). LightRAG's server binds all interfaces with auth off unless configured ([README](https://github.com/HKUDS/LightRAG), accessed 12 Dec 2026). TrustGraph is the outlier with bearer-token MCP auth and SHACL-AF policy evaluation ([README](https://github.com/trustgraph-ai/trustgraph), accessed 12 Dec 2026).

For an agent-facing graph provider, poisoning is not a theoretical concern: the graph is the trust boundary, and provenance alone does not stop a malicious source from being cited.

### 4.7 Maintenance and ecosystem risk

- GraphRAG is in maintenance mode ([README](https://github.com/microsoft/graphrag), accessed 12 Dec 2026).
- LightRAG is actively developed, with 2026 features (OpenSearch backend, role-specific LLMs, smart heading) ([README](https://github.com/HKUDS/LightRAG), accessed 12 Dec 2026).
- Graphiti is at 1.0 with a stated semantic-versioning policy; 0.x gets CVE patches only ([README](https://github.com/getzep/graphiti), accessed 12 Dec 2026).
- TrustGraph is at 2.4 with IAM, workspace multi-tenancy, and an MCP server ([release note](https://trustgraph.ai/news/release-2-4/), accessed 12 Dec 2026; [README](https://github.com/trustgraph-ai/trustgraph)).
- Cognee ships frequently (v1.6.12 on 4 Dec 2026) ([README](https://github.com/topoteretes/cognee), accessed 12 Dec 2026).
- The Rust projects are early: GraphRAG-rs is at 0.3 with a deliberately local core ([README](https://github.com/automataIA/graphrag-rs), accessed 12 Dec 2026); Cognee-RS is at 0.1 with a single-process graph-store model ([README](https://github.com/topoteretes/cognee-rs), accessed 12 Dec 2026).

---

## 5. Ontology-first versus emergent entity graphs

### 5.1 The difference in practice

| Dimension | Emergent entity graph | Ontology-first graph |
|---|---|---|
| Where the schema comes from | LLM invents types/relations per chunk; maybe a hint list or auto-extracted schema | A human- or standards-authored ontology exists before extraction |
| Type consistency | Varies by chunk and model; dedup/merge is heuristic | Types come from a shared vocabulary; domain/range and subclass checks are possible |
| Facts outside the schema | Accepted by default | Rejected, annotated, or dropped depending on mode |
| Query surface | Free-form entity/relation traversal; text-to-Cypher is risky | Typed traversal; SPARQL-style queries; policy filters |
| Provenance | Usually chunk IDs or source text | Can be statement-level (named graphs, PROV-O, Web Annotation) |
| Cost | Lower up-front; quality depends on extraction | Higher up-front (ontology authoring/alignment); better consistency if the ontology fits |
| Failure mode | Noisy, inconsistent graph; entity sprawl | Recall loss for out-of-schema facts; ontology maintenance burden |

The landscape's own documentation supports this table. TrustGraph says ontology extraction yields “conformant knowledge graphs” and “very precise retrieval,” but lists ontology creation as a con ([guide](https://docs.trustgraph.ai/guides/ontology-rag/), accessed 12 Dec 2026). Cognee warns that strict grounding can drop most of a real document set unless the ontology covers the vocabulary ([docs](https://docs.cognee.ai/guides/ontology-support), accessed 12 Dec 2026). neo4j-graphrag says schema guidance is not enforcement by default ([docs](https://neo4j.com/docs/neo4j-graphrag-python/current/user_guide_kg_builder.html), accessed 12 Dec 2026).

### 5.2 Evidence that the schema constraint helps

**Supporting evidence:**

- **OG-RAG** reports +55% fact recall and +40% correctness from ontology-grounded hypergraph retrieval ([EMNLP 2025](https://aclanthology.org/2025.emnlp-main.1674/)).
- **OntoRAG** reports 85% comprehensiveness win vs vector RAG and 75% vs GraphRAG's best config ([arXiv:2506.00664](https://arxiv.org/abs/2506.00664), 31 May 2025).
- **KAG** reports double-digit F1 gains on multi-hop QA with a schema-aware, logic-guided retrieval engine ([arXiv:2409.13731v3](https://arxiv.org/abs/2409.13731), 26 Sep 2024).
- **TrustGraph** reports conformant graphs and precise retrieval as design outcomes, but its public evidence is documentation and an ingest benchmark, not a head-to-head QA study ([guide](https://docs.trustgraph.ai/guides/ontology-rag/); [benchmarks](https://docs.trustgraph.ai/benchmarks.html), accessed 12 Dec 2026).
- **Strict extractors are implementable and used.** LlamaIndex's `SchemaLLMPathExtractor(strict=True)` validates each path against a Pydantic schema ([docs](https://docs.llamaindex.ai/en/stable/module_guides/indexing/lpg_index_guide/), accessed 12 Dec 2026). neo4j-graphrag can prune undefined node/relationship types and enforce existence constraints ([docs](https://neo4j.com/docs/neo4j-graphrag-python/current/user_guide_kg_builder.html), accessed 12 Dec 2026). TrustGraph rejects domain/range violations ([README](https://github.com/trustgraph-ai/trustgraph), accessed 12 Dec 2026).

**Counter-evidence and caveats:**

- **Schema is a dial, not a binary.** Dynamic extraction, auto-extracted schemas, and “annotate” modes all exist because strict schemas cost recall ([LlamaIndex docs](https://docs.llamaindex.ai/en/stable/module_guides/indexing/lpg_index_guide/); [Cognee docs](https://docs.cognee.ai/guides/ontology-support); [neo4j docs](https://neo4j.com/docs/neo4j-graphrag-python/current/user_guide_kg_builder.html), all accessed 12 Dec 2026).
- **Graphiti and neo4j-graphrag explicitly support learned/guided schemas** rather than requiring a formal ontology ([Graphiti README](https://github.com/getzep/graphiti); [neo4j docs](https://neo4j.com/docs/neo4j-graphrag-python/current/user_guide_kg_builder.html), accessed 12 Dec 2026).
- **Independent evidence is thin.** The strongest numbers (OG-RAG, OntoRAG, KAG, GraphRAG, LightRAG) are system-authored, use LLM judges, and evaluate on a handful of corpora. The independent RAG-vs-GraphRAG benchmark finds task-dependent results and warns about evaluation bias ([arXiv:2502.11371v4](https://arxiv.org/abs/2502.11371), revised 7 Nov 2026). I found no independent, at-scale study that isolates “ontology constraint” from “graph structure” and “retrieval design.” That is a real gap, not a rhetorical one.
- **Ontology quality dominates.** Cognee's strict-mode warning and TrustGraph's “ontology creation can be a complex process” both imply that the constraint only helps if the ontology fits the corpus ([Cognee docs](https://docs.cognee.ai/guides/ontology-support); [TrustGraph guide](https://docs.trustgraph.ai/guides/ontology-rag/), accessed 12 Dec 2026).

---

## 6. Candidate lineages and what each commits the service to

This section is a factual map of commitments, not a recommendation.

### Lineage A — Microsoft GraphRAG (community-summary global sensemaking)

**Inherits:** LLM extraction → Leiden communities → community summaries → map-reduce global search; local/DRIFT search; Parquet outputs.
**Commitments:** expensive ingest; a global index that is hard to update (documented stale-reference bugs in 3.3.0); a batch/offline feel; Python reference implementation in maintenance mode.
**Best fit:** corpus-level “what are the themes / what are the implications” questions over a relatively stable corpus. Weak fit for frequently changing facts or low-latency entity lookup.

### Lineage B — LightRAG (dual-level entity/relation retrieval, incremental)

**Inherits:** one LLM extraction pass per chunk; entity/relation/keyword vectors; low-level + high-level + naive retrieval; incremental union of new graph data; four pluggable stores.
**Commitments:** simpler index, cheaper queries; less global-summary machinery; production storage must be added (defaults are explicitly non-production); extraction quality depends on the LLM.
**Best fit:** mixed local/global questions with a changing corpus, where cost and freshness matter more than precomputed thematic reports.

### Lineage C — Graphiti/Zep (temporal context graph)

**Inherits:** episodes as non-lossy provenance; bi-temporal facts; contradiction-driven invalidation; hybrid semantic+BM25+graph retrieval; driver plugins; prescribed or learned entity/edge types.
**Commitments:** a graph driver (Neo4j/FalkorDB/Neptune/Relate in Python); an LLM that supports structured output; periodic community refresh; entity-centric rather than ontology-centric modeling.
**Best fit:** agent memory and changing real-world facts where “what was true when” matters. Weak fit for formal ontology reasoning or SPARQL-style querying.

### Lineage D — neo4j-graphrag / LlamaIndex (library toolkit)

**Inherits:** retriever abstractions, schema-guided extractors, graph stores, text-to-Cypher, entity resolution, structured output.
**Commitments:** Neo4j (neo4j-graphrag) or a supported property-graph store (LlamaIndex); Python in-process extension; no service protocol.
**Best fit:** teams already on Neo4j/LlamaIndex who want to assemble a pipeline. It supplies the clearest “provider” seams but no standalone service shape.

### Lineage E — ontology-first (TrustGraph, OntoRAG tool, Cognee ontology mode, OG-RAG)

**Inherits:** OWL/RDFS ontology as a first-class artifact; schema-constrained extraction; domain/range/subclass validation; RDF/named graphs/PROV-O provenance; SPARQL; MCP/agent surfaces.
**Commitments:** ontology authoring/alignment and versioning; a policy for out-of-schema facts; heavier ingest; RDF tooling (or a deliberate LPG projection like OntoRAG's Neo4j sink).
**Best fit:** domains where the vocabulary is the point — regulated, scientific, intelligence, or enterprise contexts where typed consistency, provenance, and inspectability matter more than raw recall. Weak fit when the ontology is vague, fast-changing, or unavailable.

### Lineage F — Rust embedded (GraphRAG-rs, Cognee-RS)

**Inherits:** Rust libraries, local persistence, embedded graph/vector stores, optional LLM providers.
**Commitments:** early-stage projects; limited ontology/schema support; single-process storage assumptions (Cognee-RS); no MCP server documented in the READMEs.
**Best fit:** the implementation substrate for a standalone service. It does not supply the ontology-first design; that has to come from lineage E.

**Most defensible descent, given the stated constraints:** a fusion of E (ontology as the governing artifact, RDF or a deliberately projected LPG, per-fact provenance) with B/C (incremental entity/relation indexing and hybrid retrieval), borrowing A's community summaries only if corpus-level sensemaking is a named job. The Rust corner supplies the substrate, not the design. This is a statement about which lineage has the concepts the service needs, not a claim that any of them can be plugged in.

---

## 7. Direct answers

**Which lineage could this service descend from?**
The closest published lineage is ontology-first RDF retrieval: TrustGraph's OntologyRAG, the `ontorag/ontorag` tool (RDF + Schema Card + provenance + MCP), Cognee's OWL grounding, and OG-RAG's ontology-grounded hypergraph. For freshness and agent-memory behavior, Graphiti/Zep's bi-temporal model and LightRAG's incremental dual-level retrieval are the relevant precedents. Microsoft GraphRAG contributes the community-summary/global-search idea and the clearest “providers & factories” vocabulary, but its reference implementation is in maintenance mode and its incremental update is documented as buggy in 3.3.0. The Rust projects (GraphRAG-rs, Cognee-RS) establish that embedded Rust graph/vector storage is viable, but neither is ontology-first.

**Is “provider specialization” a real seam or a metaphor?**
Both, at different levels. Inside each Python framework there is a real provider seam — GraphRAG's LLM/input/cache/logger/storage/vector-store/workflow factories, LightRAG's four storage roles, Graphiti's graph driver and LLM runtime, neo4j-graphrag's retriever/extractor/writer ABCs, LlamaIndex's graph stores/extractors/retrievers, Cognee's ontology resolver and graph model, TrustGraph's flow processors. But none of them defines an “ontology graph provider” interface, and none can host a Rust implementation as a plugin. For a standalone Rust service, “provider specialization” names an architectural role — the service is the graph/ontology provider *to agents* — not an interface it implements. The real cross-language seam is the agent-facing one (MCP tools or HTTP), plus whatever internal storage/extractor/retriever seams the service defines for itself.

**How strong is the evidence?**
Strong on mechanism (cost, staleness, poisoning, schema-guidance-vs-enforcement are all documented by the projects themselves). Weak on comparative quality: most headline numbers are system-authored, LLM-judged, and small-scale; the independent benchmark finds task-dependent results. Ontology-first is a coherent, implementable design with promising but not independent evidence of superiority over emergent graphs. That is enough to choose a lineage; it is not enough to promise a quality win.

---

## Sources

Primary project docs/repos and papers used above, with dates:

- Microsoft GraphRAG: [README](https://github.com/microsoft/graphrag) (accessed 12 Dec 2026); [docs home](https://microsoft.github.io/graphrag/) (accessed 12 Dec 2026); [Indexing Architecture](https://microsoft.github.io/graphrag/index/architecture/) (accessed 12 Dec 2026); [Indexing Methods](https://microsoft.github.io/graphrag/index/methods/) (accessed 12 Dec 2026); [Detailed Configuration](https://microsoft.github.io/graphrag/config/yaml/) (accessed 12 Dec 2026); [Bring Your Own Graph](https://microsoft.github.io/graphrag/index/byog/) (accessed 12 Dec 2026); [Edge et al., arXiv:2404.16130v2](https://arxiv.org/abs/2404.16130) (revised 19 Feb 2025); [LazyGraphRAG blog](https://www.microsoft.com/en-us/research/blog/lazygraphrag-setting-a-new-standard-for-quality-and-cost/) (25 Nov 2024); [issue #2632](https://github.com/microsoft/graphrag/issues/2632) (16 Nov 2026); [issue #741](https://github.com/microsoft/graphrag/issues/741) (comment 8 Jul 2025).
- LightRAG: [README](https://github.com/HKUDS/LightRAG) (accessed 12 Dec 2026); [Guo et al., arXiv:2410.05779v3](https://arxiv.org/abs/2410.05779) (revised 28 Apr 2025).
- Graphiti/Zep: [README](https://github.com/getzep/graphiti) (accessed 12 Dec 2026); [Rasmussen et al., arXiv:2501.13956v1](https://arxiv.org/abs/2501.13956) (20 Jan 2025).
- neo4j-graphrag: [package docs](https://neo4j.com/docs/neo4j-graphrag-python/current/) (accessed 12 Dec 2026); [RAG user guide](https://neo4j.com/docs/neo4j-graphrag-python/current/user_guide_rag.html) (accessed 12 Dec 2026); [KG Builder user guide](https://neo4j.com/docs/neo4j-graphrag-python/current/user_guide_kg_builder.html) (accessed 12 Dec 2026).
- LlamaIndex: [Property Graph Index guide](https://docs.llamaindex.ai/en/stable/module_guides/indexing/lpg_index_guide/) (accessed 12 Dec 2026).
- Cognee: [README](https://github.com/topoteretes/cognee) (accessed 12 Dec 2026); [Ontology Quickstart](https://docs.cognee.ai/guides/ontology-support) (accessed 12 Dec 2026); [Custom Graph Model](https://docs.cognee.ai/guides/custom-graph-model) (accessed 12 Dec 2026).
- TrustGraph: [README](https://github.com/trustgraph-ai/trustgraph) (accessed 12 Dec 2026); [Ontology RAG guide](https://docs.trustgraph.ai/guides/ontology-rag/) (accessed 12 Dec 2026); [Benchmarks](https://docs.trustgraph.ai/benchmarks.html) (accessed 12 Dec 2026); [release 2.4](https://trustgraph.ai/news/release-2-4/) (accessed 12 Dec 2026).
- OntoRAG: [paper, arXiv:2506.00664](https://arxiv.org/abs/2506.00664) (31 May 2025); [`ontorag/ontorag`](https://github.com/ontorag/ontorag) (accessed 12 Dec 2026); [`schwallergroup/ontorag`](https://github.com/schwallergroup/ontorag) (accessed 12 Dec 2026).
- OG-RAG: [ACL Anthology 2025.emnlp-main.1674](https://aclanthology.org/2025.emnlp-main.1674/) (November 2025).
- KAG: [Liang et al., arXiv:2409.13731v3](https://arxiv.org/abs/2409.13731) (26 Sep 2024).
- Evaluations/security: [Han et al., arXiv:2502.11371v4](https://arxiv.org/abs/2502.11371) (revised 7 Nov 2026); [Liang et al., arXiv:2501.14050v4](https://arxiv.org/abs/2501.14050) (revised 14 Oct 2025); [Wen et al., arXiv:2508.04276v2](https://arxiv.org/abs/2508.04276) (12 Aug 2025).
- Data-model standards: [W3C RDF 1.1 Primer](https://www.w3.org/TR/rdf11-primer/) (24 June 2014); [GQL Standards site / ISO/IEC 39075:2024](https://www.gqlstandards.org/) (published 17 Apr 2024); [Libkin et al., PVLDB 18](https://www.vldb.org/pvldb/vol18/p1798-libkin.pdf) (2025).
- Rust prior art: [GraphRAG-rs README](https://github.com/automataIA/graphrag-rs) (accessed 12 Dec 2026); [Cognee-RS README](https://github.com/topoteretes/cognee-rs) (accessed 12 Dec 2026).
