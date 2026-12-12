Type: grilling
Status: open
Blocked by: 02

## Question

Which graph-RAG lineage does this service descend from, and what does "provider specialization" mean concretely?

Settle:

- Is there an existing graph-rag codebase, framework, or product this specializes — or is "graph-rag" here the generic technique and the service is standalone? If an upstream exists, name it and say which interface we implement.
- If the word "provider" is the seam: provider of what — storage backend (RDF store, property-graph DB), ontology (schema source), extraction (how triples are produced), or retrieval strategy (how a query becomes a subgraph)?
- Which of the researched architectures is the skeleton: entity-graph plus community summaries, temporal knowledge graph, incremental property-graph index, or ontology-first traversal — and what is the one-sentence reason the others were rejected?
- Is the graph built ahead of time (index-time) or assembled per query (retrieval-time)? This determines whether the service owns an ingest pipeline at all.

An answer here should make it obvious which of the research report's systems we would be extending and which we are not.
