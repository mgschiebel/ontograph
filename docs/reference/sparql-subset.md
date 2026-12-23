# SPARQL subset

`query` and `as_of` do not run general SPARQL: they parse the query, validate it against a named
subset, and refuse anything outside it before a store is read. That is deliberate — the service
bounds output (32 KiB pages, 100 rows), refuses rather than truncates, and a refused construct
never reaches the graph. This page is the contract, and
`crates/ontograph/tests/subset_contract.rs` runs one probe per row and fails if the service stops
matching it.

Two rules follow from the table:

- **Every construct is supported or refused by name.** Nothing is silently ignored. A supported
  construct that returns no rows is `no_results`, which is an answer, not a gap.
- **Refusals are results**, not JSON-RPC errors: `status: "refused"` with the hint below in
  `completeness.note`. Only a malformed frame or an argument fault is an error frame.

## The subset

<!-- docs-contract:subset -->
- supported | bgp
- supported | optional
- supported | filter-equality
- supported | order-by
- supported | limit
- supported | offset
- supported | path-sequence
- supported | path-inverse
- supported | path-alternative
- supported | path-zero-or-more
- supported | path-one-or-more
- refused | zero-or-one-path | use the supported property paths /, ^, |, *, +
- refused | negated-property-set | express the positive property path with alternatives (|) instead
- supported | minus
- refused | exists | write the anti-join as MINUS instead of FILTER NOT EXISTS
- refused | union | use a property path alternative (|) instead of UNION
- refused | graph | query the default graph instead of a GRAPH block
- refused | bind | put the condition in FILTER instead of BIND
- refused | values | write the IRI directly in the triple pattern instead of VALUES
- refused | distinct | use SELECT without DISTINCT/REDUCED
- refused | subquery | use a single SELECT without a subquery
- refused | count | use SELECT with LIMIT and count rows client-side
- refused | group-by | use SELECT with LIMIT and count rows client-side
- supported | strstarts
- supported | strends
- supported | contains
- refused | regex | use =, !=, &&, || or BOUND in FILTER
- refused | ask | select
- refused | describe | describe
- refused | from | remove the dataset clause and query the installed graphs
- refused | limit-over-cap | reduce LIMIT to 100 or fewer
- refused | service | remove SERVICE and query the installed graphs
<!-- /docs-contract:subset -->

What counts as `filter-equality`: `=`, `!=`, `&&`, `||`, `NOT`, `sameTerm` and `BOUND` over
variables, IRIs and literals. `STRSTARTS`, `STRENDS` and `CONTAINS` are evaluated over string
literals (simple or `xsd:string`); a non-string argument is a type error, which makes that FILTER
false rather than refusing the query. `REGEX` and every other function — arithmetic, `IF`,
`COALESCE`, `IN`, `EXISTS` — are refused.

`MINUS` is supported and evaluates as SPARQL specifies: a left row is removed only when a right
row is compatible with it **and shares at least one variable**, so a pattern with a disjoint
variable set removes nothing. `FILTER NOT EXISTS` is refused with a hint to write `MINUS`; the
anti-join is the same question, and one spelling is enough for a bounded subset.

Property paths are the exception worth stating twice, because this is where a reader guessed
wrong: `/`, `^`, `|`, `*` and `+` are **supported and evaluated** (`path-one-or-more` is a real
traversal, not a parse that returns nothing). `?` and `!` are refused. `<p>+` returning no rows
means no path exists in the data — it does not mean the construct was ignored.

## Rows, ordering and the cap

- `LIMIT` may ask for fewer rows than the cap, never more: `LIMIT 101` is `limit-over-cap`.
- `OFFSET` is supported, and a bound the query chooses is not an error at 100 rows.
- `ORDER BY` is deterministic: specificity, then validity, then a rendered-row tiebreak. The same
  query on the same version returns the same order.
- A query with no `LIMIT` that matches more than 100 rows is refused (`OverLimit`), not truncated,
  so `completeness.total_matches` is the true count up to the cap.
- `ASK`, `DESCRIBE`, `CONSTRUCT` and SPARQL Update are not served: the tools are `query` and
  `as_of`, and `describe` is a tool, not a query form.

## Strict mode

Under `mode: strict` every IRI in a triple pattern, predicate or `FILTER` must be declared by the
loaded pack, by the service vocabulary (`urn:tg:`), or be an RDF/RDFS/OWL/XSD builtin. An
undeclared term is `refused` before evaluation with the term named in `ontology_terms`. Under
`lenient` the query answers and lists the term there instead. See
[tools.md](tools.md#query) and [vocabulary.md](vocabulary.md).

Source: `src/query.rs` (`validate`, `validate_path`, `validate_expression`); spec §§3.2–3.3; #46.
