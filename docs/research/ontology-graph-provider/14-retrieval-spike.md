# Spike 14 — ontology-then-traversal vs vector-only retrieval

**Verdict: PASS on #14's frozen diagnostic criterion — the delta is positive
(strict 1.00 vs 0.64, +0.36) — but this is a direction/ceiling diagnostic, not a
shippable result, and it cannot satisfy #9's gate.** The traversal path is given
the authored typed plan, so its 25/25 is by construction; the measurable result is
that the semantic vector baseline recovers the full answer plus every citation on
16/25 questions, and the gap is concentrated at 3+ hops. The #9 threshold
(60–100 questions, ≥5 discordant wins on the reference fixture, no T3 failures,
the two-direction factory trace test) is **not claimed**. See Limitations.

Frozen at 2026-12-12T22:33Z in `HYPOTHESIS.md`; the criterion was not edited after
the first run. Elapsed to final report: **~4 min wall clock** (22:31:20Z →
22:35Z; the 120-minute box was not approached). The report was written after the
runs; no question or gold path was retuned. One evidence-collection bug in the
traversal output was fixed before scoring (reverse-edge start nodes were omitted
from the returned evidence); that fix is a defect fix, not a tuning change, and
is described under Surprises.

## 1. Frozen criterion

- Corpus: 60 documents from a synthetic stand-in corpus (not the #19 fixture).
- 25 questions, each with an authored answer set and a unique shortest gold path.
- **Primary (strict, #9's shape):** 1 per question only if all gold answer nodes are
  in the returned evidence **and** all gold path triples are cited by that evidence;
  else 0. Paired over the same 25 questions. Pass = positive mean delta.
- Secondary: schema rejection at ingest, p95 latency.
- Fail is valid; a small delta is inconclusive, not rounded up.

## 2. Corpus

`corpus/docs/` — 60 Markdown documents, 65 edges. Origin: authored synthetically for
this spike on 2026-12-12 (fictional agentic build factory), **CC0-1.0**, no ISO/CIS or
third-party text, reproducible with `python3 corpus/gen.py`. Not the #19 fixture and
not represented as real artefacts.

| Type | Count | Outgoing edges |
|---|---|---|
| Requirement | 12 | — |
| Story | 12 | `refines`→Requirement; 4 × `dependsOn`→Story |
| Example | 12 | `refines`→Story |
| Scenario | 10 | `refines`→Story; 3 × `dependsOn`→Scenario |
| Test | 8 | 2 × `validates` (Scenario and Requirement) |
| Code | 4 | `dependsOn`→Test |
| Commit | 2 | `dependsOn`→Code |

Documents state **outgoing edges only**, in prose under `## Links`; incoming edges are
discoverable only from the child document. That is what makes 3-hop questions require
more than one retrieved document.

## 3. Ontology and ingest

`ontology.ttl` (classes + `refines`/`validates`/`dependsOn`) and `shapes.ttl` (SHACL,
documentation form). The executable form is the typed Rust validator in
`crate/src/main.rs`: id/prefix/type agreement, known type, title 10–120 chars, body
≥40 chars, allowed `(subject type, predicate, object type)` triples, referential
integrity, no self edges, duplicate-id refusal.

This spike **isolates retrieval, not extraction**: node types and edges are curated in
the document front matter, not inferred from prose. A real ingest would extract them.

Ingest result: **60/60 valid documents admitted (0 false rejects)**; **10/10
deliberately invalid mutants rejected (100%)** — unknown type, id/type mismatch,
missing title, short title, empty body, illegal edge, self edge, dangling target,
duplicate id, malformed id. 185 triples in an in-memory Oxigraph 0.5.14 store; ingest
plus mutant checking 0.8 ms. Each mutant was tested against the resident valid corpus.

## 4. Retrieval methods (exact)

**Traversal (product path, Rust).** Parse front matter → validate → Oxigraph quads
(`rdf:type`, `title`, typed edges) → per question, a typed plan (start entity, ordered
`(relation, direction)` steps, target class) → SPARQL adjacency step per hop → shortest
paths → return nodes and triples. In-memory store; no C, no Python in this path.

**Vector-only (comparator, Python stdlib + local Ollama).**
`nomic-embed-text:latest` (768-dim, Ollama), **whole-document embeddings, no chunking,
no rerank, no query expansion**; Nomic task prefixes `search_document: ` /
`search_query: `; cosine similarity; **top-5 documents**. Doc embedding build 0.95 s
for 60 documents (amortized). This is a **semantic** embedding, not a lexical
TF-IDF/BM25 baseline. Query embedding + ranking p50 17.0 ms, p95 19.6 ms including the
local HTTP round-trip. Exact method is also in `vector/method.json`.

Both paths return document identifiers as evidence. For the vector path a gold triple
is cited only if both endpoints are retrieved **and** the relation is stated in a
retrieved document (all relations are stated in the source document). This is
deliberately citation-strict.

**Asymmetry, stated plainly:** traversal receives the authored typed plan (start,
relation sequence, target class); the vector path receives only the natural-language
question. That is what "typed vocabulary + traversal" *is* — the ontology encodes the
query — but it means traversal cannot fail on this corpus unless the plan is wrong.
End-to-end question→plan parsing is out of scope here (it belongs to #19's fixture and
resolver). The honest reading of the delta is: *with a correct plan, typed traversal
returns the full gold path every time; vector-only top-5 reproduces answer and
citations on 16/25, and fails 6 of the 7 questions at 3+ hops.*

## 5. The 25 questions, paired outcomes

`T` = traversal strict, `V` = vector strict. Full evidence lists and paths:
`METRICS.json`; authored gold: `questions.json`.

| Q | Hops | Gold answer | Gold path | T | V | Vector evidence (top-5) |
|---|---|---|---|---|---|---|
| q01 | 1 | R-0001 | S-0001—refines→R-0001 | 1 | 1 | E-0001, R-0001, S-0001, SC-0001, T-0001 |
| q02 | 1 | R-0010 | S-0010—refines→R-0010 | 1 | 1 | E-0010, R-0010, S-0010, SC-0009, T-0008 |
| q03 | 1 | T-0007 | T-0007—validates→SC-0007 | 1 | 1 | E-0008, R-0008, S-0008, SC-0007, T-0007 |
| q04 | 1 | S-0007 | E-0007—refines→S-0007 | 1 | 1 | E-0007, R-0007, S-0007, SC-0006, T-0006 |
| q05 | 1 | CM-0002 | CM-0002—dependsOn→C-0002 | 1 | 1 | C-0002, CM-0001, CM-0002, S-0003, SC-0002 |
| q06 | 1 | C-0001, C-0003 | CM-0001—dependsOn→C-0001 ; CM-0001—dependsOn→C-0003 | 1 | 0 | C-0004, CM-0001, CM-0002, R-0009, S-0009 |
| q07 | 1 | SC-0005 | T-0005—validates→SC-0005 | 1 | 1 | E-0006, R-0005, S-0006, SC-0005, T-0005 |
| q08 | 1 | S-0005 | SC-0004—refines→S-0005 | 1 | 1 | E-0005, S-0005, SC-0003, SC-0004, T-0004 |
| q09 | 2 | R-0002 | SC-0002—refines→S-0003 → S-0003—refines→R-0002 | 1 | 0 | E-0003, S-0003, SC-0002, SC-0007, T-0002 |
| q10 | 2 | R-0008 | E-0008—refines→S-0008 → S-0008—refines→R-0008 | 1 | 1 | E-0008, R-0008, S-0008, SC-0007, T-0007 |
| q11 | 2 | SC-0004 | C-0003—dependsOn→T-0004 → T-0004—validates→SC-0004 | 1 | 1 | C-0003, E-0005, S-0005, SC-0004, T-0004 |
| q12 | 2 | R-0002 | C-0002—dependsOn→T-0002 → T-0002—validates→R-0002 | 1 | 1 | C-0002, CM-0002, E-0003, R-0002, T-0002 |
| q13 | 2 | R-0005 | S-0007—dependsOn→S-0006 → S-0006—refines→R-0005 | 1 | 0 | S-0007, S-0009, S-0010, SC-0006, T-0006 |
| q14 | 2 | E-0004 | SC-0003—refines→S-0004 → E-0004—refines→S-0004 | 1 | 1 | E-0004, S-0004, SC-0003, SC-0007, SC-0010 |
| q15 | 2 | T-0003 | S-0004—refines→R-0003 → T-0003—validates→R-0003 | 1 | 1 | E-0004, R-0003, S-0004, SC-0003, T-0003 |
| q16 | 2 | R-0004 | E-0005—refines→S-0005 → S-0005—refines→R-0004 | 1 | 1 | E-0005, R-0004, S-0005, SC-0003, SC-0004 |
| q17 | 2 | R-0009 | SC-0008—refines→S-0009 → S-0009—refines→R-0009 | 1 | 1 | R-0004, R-0005, R-0009, S-0009, SC-0008 |
| q18 | 2 | C-0004 | T-0006—validates→SC-0006 → C-0004—dependsOn→T-0006 | 1 | 1 | C-0004, SC-0005, SC-0006, SC-0008, T-0006 |
| q19 | 3 | R-0005 | E-0007—refines→S-0007 → S-0007—dependsOn→S-0006 → S-0006—refines→R-0005 | 1 | 0 | E-0007, R-0007, S-0007, SC-0006, T-0006 |
| q20 | 3 | R-0009 | SC-0002—dependsOn→SC-0008 → SC-0008—refines→S-0009 → S-0009—refines→R-0009 | 1 | 0 | R-0006, R-0009, SC-0002, SC-0007, SC-0008 |
| q21 | 3 | S-0005 | C-0003—dependsOn→T-0004 → T-0004—validates→SC-0004 → SC-0004—refines→S-0005 | 1 | 1 | C-0003, E-0005, S-0005, SC-0004, T-0004 |
| q22 | 4 | S-0003, S-0007 | CM-0002—dependsOn→C-0002 → C-0002—dependsOn→T-0002 → T-0002—validates→SC-0002 → SC-0002—refines→S-0003 ; CM-0002—dependsOn→C-0004 → C-0004—dependsOn→T-0006 → T-0006—validates→SC-0006 → SC-0006—refines→S-0007 | 1 | 0 | CM-0002, SC-0003, SC-0005, SC-0006, SC-0008 |
| q23 | 3 | R-0004, R-0008 | CM-0001—dependsOn→C-0003 → C-0003—dependsOn→T-0004 → T-0004—validates→R-0004 ; CM-0001—dependsOn→C-0001 → C-0001—dependsOn→T-0007 → T-0007—validates→R-0008 | 1 | 0 | CM-0001, R-0005, R-0006, R-0009, T-0003 |
| q24 | 3 | SC-0004, SC-0007 | CM-0001—dependsOn→C-0003 → C-0003—dependsOn→T-0004 → T-0004—validates→SC-0004 ; CM-0001—dependsOn→C-0001 → C-0001—dependsOn→T-0007 → T-0007—validates→SC-0007 | 1 | 0 | CM-0001, SC-0003, SC-0005, SC-0007, SC-0008 |
| q25 | 3 | R-0002, R-0007 | CM-0002—dependsOn→C-0002 → C-0002—dependsOn→T-0002 → T-0002—validates→R-0002 ; CM-0002—dependsOn→C-0004 → C-0004—dependsOn→T-0006 → T-0006—validates→R-0007 | 1 | 0 | CM-0002, R-0005, R-0006, R-0009, R-0010 |

Aggregate:

| Metric | Traversal | Vector-only | Delta |
|---|---|---|---|
| **Primary strict (frozen)** | **1.000** | **0.640** | **+0.360** |
| Answer present (all answer nodes) | 1.000 | 0.680 | +0.320 |
| Path/citation accuracy (mean triple coverage) | 1.000 | 0.687 | +0.313 |
| Gold-node recall (mean) | 1.000 | 0.775 | +0.225 |
| Strict, 1 hop (n=8) | 1.000 | 0.875 | +0.125 |
| Strict, 2 hops (n=10) | 1.000 | 0.800 | +0.200 |
| Strict, 3 hops (n=6) | 1.000 | 0.167 | +0.833 |
| Strict, 4 hops (n=1) | 1.000 | 0.000 | +1.000 |

Paired: **9 traversal wins, 0 vector wins, 16 ties**; one-sided sign test on the 9
discordant pairs p = 0.002. The arithmetic would nominally meet the "≥5 discordant
wins" number, but n = 25 with a supplied plan is not the #9 gate.

### Fairness sensitivities (post hoc, not part of the frozen verdict)

- **Evidence budget.** The frozen vector budget is top-5. Four multi-answer questions
  (q22–q25) have 7–9 gold evidence documents, so no top-5 retriever can cite them in
  full. On the 21 questions whose gold evidence fits 5 documents: traversal 1.000,
  vector 0.762, delta **+0.238**, 5 wins / 0 losses (p = 0.031).
- **k = 10** on the same embeddings: vector strict 0.760, delta **+0.240**; it still
  fails q13, q19 and the four multi-answer questions. So the direction survives the
  budget objection; the headline +0.36 is inflated by the 5-document cap.
- q20 is the citation-vs-answer case: vector retrieved the right requirement (R-0009)
  but missed the intermediate story (S-0009), so the answer was right and the citation
  incomplete → strict 0. That is exactly the distinction #9 gates on.

## 6. Metrics

| Measure | Result |
|---|---|
| Primary strict delta | **+0.360** (1.000 vs 0.640) |
| Schema rejection rate (invalid) | **10/10 = 100%** |
| False rejection rate (valid) | **0/60 = 0%** |
| Traversal latency p50 / p95 | 0.021 / 0.064 ms (25 queries, in-process) |
| Vector latency p50 / p95 | 16.99 / 19.63 ms (embedding HTTP + cosine, local Ollama) |
| Vector doc embedding build | 0.95 s for 60 docs |
| Ingest + mutants | 0.8 ms, 185 triples, Oxigraph in-memory |
| Est. vertex density | 65 edges / 60 docs |

Traversal latency is not comparable to a network embedding service in absolute terms
and is measured in-process; it is under 0.1 ms because the graph is 185 triples and the
plan is typed. Do not extrapolate either p95 to a corpus or plan resolver of realistic
size. Ingest latency is likewise in-memory and tiny; the p2 fork's 6.7–7.0× load ratio
is the relevant disk figure from #27.

## 7. Limitation versus #9 (frozen)

#9 requires the 60–100-question reference fixture with gold graph paths, seeded stale /
executable-but-not-requirement-bearing / retracted traces, the skills second domain,
≥5 discordant wins at p < 0.05, no T3 call failures on gold paths, and the
two-direction factory trace test. **None of that is satisfied here.** This corpus is a
synthetic stand-in; 25 questions is a smoke test (5 discordant wins gives p = 0.031
only by construction); there is no T3 model call, no stale/retracted trace, no second
domain. The report must be read as: *typed traversal with a correct plan is a
promising retrieval substrate; vector-only top-5 is weak beyond two hops on this
stand-in*. The next test belongs to #19's real fixture.

## 8. Surprises

1. **Vector is competitive on 1–2 hops: 15/18 strict.** Whole-document embeddings plus
   prose link sections make shallow chains easy; the gap is almost entirely at 3+ hops
   (vector 1/7). A 25-question set weighted toward deep chains would overstate the
   effect; this one is deliberately mixed.
2. **Citation strictness changes the answer.** q20 shows vector can retrieve the right
   answer node while missing the intermediate that proves the path. If #9 scored only
   answers, one more tie; with gold-path accuracy it is a loss. The metric choice
   matters more than the embedding model here.
3. **The multi-answer questions exceeded the frozen 5-document budget.** The gold path
   union for q22–q25 is 7–9 documents (q06 also has two 1-hop answers, but fits the
   budget). This is a design defect of my question set against my own evidence budget —
   and the frozen HYPOTHESIS overclaimed "exactly one shortest gold path" for these five
   questions; the truth is disclosed here rather than retro-fitted into the frozen file.
   The 21-question sensitivity (+0.238) is the cleaner number, and both are reported
   rather than hiding one.
4. **Traversal being perfect is a statement about the plan, not the retrieval.** It
   found every authored path in ≤0.06 ms. The unsolved half of the hypothesis is the
   resolver: turning an English question into that typed plan. #14's framing ("this
   spike isolates retrieval") makes that explicit, but it also means the +0.36 cannot
   be read as end-to-end QA quality.
5. Two implementation defects were found by the data, not by review: the validator was
   first rejecting two valid stories because their titles echoed their requirements
   (duplicate-title check removed — not in the frozen shape); and traversal evidence
   first omitted start nodes reached through a reverse edge, which scored three
   correct traversals as path failures. Both were fixed before the frozen score; the
   fix moved traversal from 0.80 to 1.00 strict, so the traversal number is sensitive
   to output completeness, as it should be.

## 9. Housekeeping evidence

- Rust-only product path: `crate/` (Oxigraph 0.5.14, in-memory, `default-features =
  false`); 133-line `cargo tree` with **no `cc`, `bindgen`, `rocksdb` or `*-sys`**;
  0 `*.o` objects and no `build.rs`/`*.c` in the crate. The binary links only libc and
  libgcc_s.
- Semgrep 1.189.0 `--config auto` on `crate/src/main.rs`: **0 findings** (`semgrep.json`).
- Corpus, questions, code and results are self-contained; `corpus/gen.py` regenerates
  the corpus and questions. The final tree is copied to `.scratch/spike-14-retrieval`
  (gitignored); no tracked repo file and no git command was touched.

## 10. Files

`HYPOTHESIS.md`, `REPORT.md`, `corpus/` (docs, mutants, graph.json, ORIGIN.md,
gen.py), `questions.json`, `ontology.ttl`, `shapes.ttl`, `crate/` (Cargo.toml,
src/main.rs, out/ingest.json, out/traversal.json), `vector/` (run_vector.py,
method.json, results.json, doc_embeddings.json, sensitivity_k10.py,
sensitivity_k10.json), `eval.py`, `METRICS.json`, `semgrep.json`.
