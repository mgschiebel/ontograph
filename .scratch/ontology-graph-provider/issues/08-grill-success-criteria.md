Type: grilling
Status: open
Blocked by: 01

## Question

What does good look like, and how would we know the service is working?

Settle:

- The evaluation corpus: which documents and which questions? If it does not exist yet, who builds it and from what material.
- The baseline to beat: vector-only retrieval on the same corpus, an existing graph-RAG product, or a human expert's answer.
- Metrics that matter: answer correctness, hop/graph-path accuracy, citation faithfulness, ontology conformance, latency budget, ingest cost. Which one is the primary gate and which are diagnostics.
- The threshold for "shippable": what number on the primary metric, measured how, and over what corpus, counts as done.
- Regression discipline: what we re-run when the ontology changes, and what we accept as drift.

An answer here should be testable: a number, a corpus, and a procedure.
