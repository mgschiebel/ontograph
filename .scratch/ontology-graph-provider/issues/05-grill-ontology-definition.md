Type: grilling
Status: open
Blocked by: 03

## Question

What is the ontology in *this* service: who authors it, what does it constrain, and how does it change?

Decide between the live options the research surfaces (fixed formal schema, lightweight property-graph schema, SKOS-style taxonomy, or a metamodel that describes documents rather than domain entities), and answer:

- Authorship: domain experts, the agents themselves, you alone, or an imported standard (schema.org, an industry model).
- Granularity: classes and relation types only, or also constraints, cardinalities, and property ranges that reject bad extractions at ingest.
- Versioning: what happens to a graph built under ontology v1 when v2 lands, and whether consumers see one ontology or many.
- The refusal case: an assertion that fits the graph store but violates the ontology — rejected, quarantined, or admitted with a flag.

An answer that cannot say what the service *refuses to store* has not settled this.
