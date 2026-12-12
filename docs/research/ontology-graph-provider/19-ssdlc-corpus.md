# 19 — The SSDLC corpus: what a consumer can reason over, and what makes an evaluation defensible

Research for issue
[`19-reference-consumer-and-evaluation-scope`](https://github.com/mgschiebel/graph-rag/issues/19).

Written 12 December 2026. Sources were read on 12 December 2026 unless a
publication or revision date is given. The rule applied throughout: a claim
about what a standard contains is traced to the publisher's own page, file, or
download; where the only available source is a practitioner summary (mainly for
paywalled ISO counts), that is said in the text.

**Scope note.** This report does not re-argue ontology form or validation —
that is [03](03-ontology-in-practice.md) — and does not re-survey graph-RAG
systems or their evaluation weakness — that is [02](02-graphrag-landscape.md).
It answers the narrower question #19 needs: *which documents could an
SSDLC-focused consumer actually reason over, which of them can be committed as
a test fixture, and what would make the resulting evaluation credible?*

---

## 0. The answer in one page

An SSDLC consumer reasons over **two layers, not one**:

1. **The normative layer** — what the standards require: SSDF, NIST 800-53,
   ISO/IEC 27001/27002, ASVS, SLSA, CIS, CWE, ATT&CK.
2. **The evidence layer** — what a particular product actually did: policies,
   architecture decisions, threat models, SBOMs, provenance attestations, CI
   configuration, SAST/DAST findings, vulnerability reports, audit evidence.

The second layer is the corpus in the sense that matters. The first is closer
to a schema plus a body of prose. A retrieval service that ingests only the
normative layer is testing whether the model can recall public standards it was
probably trained on. A service that ingests both is testing the join that the
consumer actually needs: *this finding, in this artifact, against this control,
assessed by this procedure.*

The licensing split is sharp and decides what can be committed:

- **Committable**: NIST publications (US government public domain), NIST OSCAL
  content (CC0), SLSA (Community Specification License 1.0, with attribution),
  OWASP ASVS/Top 10/SAMM (CC BY-SA 4.0, with attribution), OpenSSF OSPS
  Baseline (Apache-2.0), MITRE CWE and ATT&CK (free commercial use with the
  copyright notice and license reproduced).
- **Not committable**: ISO/IEC 27001, 27002, 27034, 29147, 30111 and IEC
  62443-4-1 (all rights reserved; ISO prohibits copying, scanning, and
  distribution); CIS Benchmarks (CC BY-NC-SA 4.0, plus terms that forbid
  posting and derivative works); CIS Controls (CC BY-NC-ND 4.0).

The evaluation consequence: a committed fixture should be the **public-domain
subset plus synthetic evidence**, with paywalled standards referenced by
identifier only. If ISO realism is required, it runs as a separate,
git-ignored local corpus under the tester's own license, and is not part of the
reproducible test.

And the statistical consequence: **25 questions is a smoke test, not a gate.**
With 25 paired questions, a one-sided sign test only reaches p < 0.05 when at
least five more questions favour one system than the other (5 discordant wins
gives p = 0.031; 4 gives p = 0.063). A 95% Wilson interval around 20/25 is
roughly 61–91%. That cannot resolve the 10-point difference #14 is hoping to
measure. A gate needs 60–100 questions, or an explicit decision to treat #14 as
inconclusive when the delta is small.

---

## 1. What an SSDLC consumer actually asks

The concrete consumer named in the map is a multi-agent harness for secure
software development lifecycle work. Its agents do five kinds of retrieval, and
they differ in how many documents and relations a correct answer must cross:

| Question family | Example | Sources crossed | What has to exist in the corpus |
|---|---|---|---|
| Definition | "What does SSDF task PS.3.2 require?" | 1 | The task text and its ID |
| Cross-standard | "Which 800-53 control corresponds to SSDF PS.3.2?" | 2 + crosswalk | Both documents, plus a mapping edge |
| Evidence | "Does this repository's provenance satisfy PS.3.2?" | norm + artifact + policy | The attestation, the control, and a policy that says what counts |
| Diagnosis | "This SAST finding is CWE-287; which ASVS 5.0 chapter covers it, and which 800-53 family assesses it?" | 3–4 | Finding → CWE → ASVS → 800-53 |
| Version | "Did 800-53 Release 5.2.0 change SI-7(12), and what does the current assessment objective say?" | 2 versions | Both catalog versions, or a change log |

Only the first family is a lookup. The other four are joins. That is the
factual basis for expecting a graph to help — and the reason a corpus made only
of prose documents cannot test the hypothesis. A vector index retrieves a
passage; it does not, by itself, establish that control A is the crosswalk
target of task B and that artifact C is the evidence for A.

Two honest qualifications before the catalogue:

- Several of these joins are **materialised in published crosswalks** (NIST's
  OLIR program publishes an 800-53-to-ISO/IEC 27001:2022 mapping). If the
  crosswalk is already a table, graph traversal is a cheap lookup, and the hard
  work is validating the crosswalk, not traversing it.
- NIST warns about exactly that: "Do not assume equivalency based solely on
  relationship tables; mappings and crosswalks are not always one-to-one and
  relationship analysis can be subjective"
  ([SP 800-53 Rev. 5 page](https://csrc.nist.gov/pubs/sp/800/53/r5/upd1/final),
  accessed 12 Dec 2026). A gold path built from a coarse crosswalk inherits that
  coarseness.

---

## 2. The candidate corpora, one by one

### 2.1 NIST SSDF — SP 800-218, version 1.1 (February 2022)

**What it contains.** Four practice groups — Prepare the Organization (PO),
Protect the Software (PS), Produce Well-Secured Software (PW), Respond to
Vulnerabilities (RV) — containing **19 practices and 42 tasks**. Each task has a
unique identifier (`PO.1.1`, `PS.3.2`, `PW.4.4`, `RV.3.3`), a statement, one or
more notional implementation examples, and a list of reference codes into other
documents. The references name **29 source documents**, including BSAFSS,
BSIMM, CNCF supply-chain guidance, EO 14028, IEC 62443-4-1, ISO/IEC 27034,
ISO/IEC 29147, ISO/IEC 30111, NIST CSF, OWASP ASVS, OWASP SAMM, OWASP SCVS,
PCI Secure Software Lifecycle, and several SAFECode papers.

**Size and form.** 36-page PDF (739,891 bytes) plus a machine-readable Excel
table and a separate Excel table of references
([NIST SP 800-218](https://csrc.nist.gov/pubs/sp/800/218/final), published
February 2022; counts above are from NIST's published
`nist.sp.800-218.ssdf-table.xlsx`, read 12 Dec 2026).

**Structure.** Identifier-addressed, shallow hierarchy (group → practice →
task), plus reference edges to external documents. There are no typed relations
between tasks, no formal ontology, and no machine-readable reference graph yet.
NIST lists "moving reference mappings to an interactive online repository for
ease of use and to provide a machine-readable format" as an action *under
consideration*, not a shipped artifact
([SSDF project page](https://csrc.nist.gov/projects/ssdf), updated 6 Oct 2026).

NIST also frames the practices as outcome-based and customizable: "The intention
of the SSDF is not to create a checklist to follow, but instead to provide a
basis for planning and implementing a risk-based approach" (same page). That has
an evaluation consequence: "Is PS.3.2 satisfied?" has no answer from the SSDF
alone. The organization's policy supplies the acceptance criteria, which is why
the evidence layer is not optional.

**License.** A work of the US government; NIST says information on its sites
"may be distributed or copied" with credit requested
([NIST Copyrights & Disclaimers](https://www.nist.gov/copyrights-disclaimers),
updated 2 Jun 2026). Committable.

**Verdict.** The right anchor vocabulary for an SSDLC fixture, and the wrong
thing to test on alone. It is small (42 tasks), prose-heavy in the task bodies,
and its most interesting edges point at documents that are not freely
redistributable.

### 2.2 SSDF Community Profile for AI — SP 800-218A (26 July 2024)

**What it contains.** A profile that augments SSDF 1.1 with practices, tasks,
recommendations, considerations, notes, and informative references specific to
generative-AI and dual-use foundation-model development. 30-page PDF
([NIST SP 800-218A](https://csrc.nist.gov/pubs/sp/800/218/a/final), final
26 Jul 2024).

**Structure and license.** Same shape and same public-domain status as the
parent. Useful if the harness's SSDLC scope includes AI systems; not a
substitute for the base SSDF.

### 2.3 NIST SP 800-53 Rev. 5 and its machine-readable catalog

**What it contains.** 20 control families, **324 base controls and 872 control
enhancements (1,196 items)** in the current OSCAL catalog. Release 5.2.0
(27 Aug 2025) added SA-15(13), SA-24, SI-02(07), revised SI-07(12), and updated
discussion and related-control links
([SP 800-53 Rev. 5 page](https://csrc.nist.gov/pubs/sp/800/53/r5/upd1/final),
accessed 12 Dec 2026; the 5.2.0 note is dated 27 Aug 2025).

**Machine-readable form.** NIST publishes the catalog as OSCAL JSON, XML, and
YAML. The JSON I read is titled "Electronic (OSCAL) Version of NIST SP 800-53
Rev 5.2.0 Controls and SP 800-53A Rev 5.2.0 Assessment Procedures", version
5.2.0, last modified 2026-10-22. It is 10.4 MB and contains:

- 1,196 controls/enhancements;
- 3,512 `related` links, 838 `reference` links, 715 `required` links, 166
  `incorporated-into` links, 34 `moved-to` links (**5,265 typed links**);
- **3,720 assessment objectives, 2,931 assessment methods, and 2,931
  assessment objects** — the 800-53A procedures are in the same file;
- parameter definitions (`organization-defined` slots) that can be instantiated
  per organization.

(Counts from
[`NIST_SP-800-53_rev5_catalog.json`](https://github.com/usnistgov/oscal-content),
read 12 Dec 2026.)

**License.** NIST OSCAL content is public domain in the US and CC0 1.0
worldwide ([OSCAL content LICENSE](https://github.com/usnistgov/oscal-content/blob/main/LICENSE.md),
accessed 12 Dec 2026). The underlying publication is a US government work.
Committable, including the 10 MB catalog.

**Also available.** SP 800-53B baselines, and NIST's OLIR informative-reference
catalog, which includes an 800-53-to-ISO/IEC 27001:2022 crosswalk linked from
the 800-53 page. The crosswalk gives a public source of cross-standard edges
without redistributing ISO text — subject to NIST's non-equivalence caveat above.

**Verdict.** The best public fixture in the set. It is already a graph, so
ingesting it tests parsing, typing, and traversal rather than LLM extraction.
It is also big enough to force a real design decision about chunking: 1,196
control nodes will not fit #14's "30–100 documents" if every control is a
document.

### 2.4 ISO/IEC 27001:2022 and ISO/IEC 27002:2022

**What they contain.** 27001 is the ISMS requirements standard, 19 pages,
Edition 3, published 25 October 2022, CHF 155, with a free Amendment 1:2024 on
climate action ([ISO catalogue](https://www.iso.org/standard/27001), accessed
12 Dec 2026). 27002 is the controls guidance, 152 pages, Edition 3, published
15 February 2022 (corrected March 2022), CHF 227
([ISO catalogue](https://www.iso.org/standard/75652.html), accessed
12 Dec 2026).

**Structure.** Annex A of 27001 lists **93 controls in four themes** —
organisational (37), people (8), physical (14), technological (34) — replacing
the 2013 edition's 114 controls in 14 domains. 27002 gives implementation
guidance for the same 93 controls and adds attribute tables (control type,
information-security properties, cybersecurity concepts, operational
capabilities, security domains). The 93/37/8/14/34 counts are repeated across
practitioner summaries; I could not verify them against the normative text
because it is paywalled. Treat them as a well-corroborated secondary fact, e.g.
[certifyhub](https://certifyhub.au/insights/iso-27001-2022-annex-a-controls)
(accessed 12 Dec 2026).

**License.** Explicitly restrictive: "All content on ISO Online is copyright
protected … Any use of the content, including copying of it in whole or in part
… is prohibited and would require written permission from ISO. … Any
unauthorized use such as copying, scanning or distribution is prohibited"
([ISO Copyright](https://www.iso.org/copyright.html), accessed 12 Dec 2026).

**Verdict.** Cannot be committed. Control identifiers and titles are short, and
whether short identifiers are copyrightable is jurisdiction-dependent; the safe
course is to store **identifiers and our own mapping assertions**, not the text.
If the harness genuinely needs ISO text, the tester must supply a licensed copy
locally.

**The trap.** SSDF's own reference column points at ISO/IEC 27034, 29147, and
30111, and at IEC 62443-4-1 and PCI's secure software lifecycle — at least five
of its 29 references are paywalled or license-restricted. A fixture that tries
to follow SSDF's references end-to-end hits the same wall.

### 2.5 SLSA v1.2 (approved 24 November 2025)

**What it contains.** Two tracks: Build (L0–L3, provenance and isolation) and
Source (L1–L4, version control through two-party review). Build requirements
cover provenance existence, authenticity, unforgeability, hosted builds, and
isolation; Source requirements cover version control, history and provenance,
continuous technical controls, and review
([SLSA v1.2 specification](https://slsa.dev/spec/v1.2/), approved; announcement
[24 Nov 2025](https://slsa.dev/blog/2025/11/announce-slsa-v1.2)).

**Structure.** Normative prose with named requirement tables and level
matrices; **no stable requirement IDs** comparable to `AC-2` or `V6.2.1`. The
build track has eight named requirements (three producer, three provenance, two
isolation); the source track adds its own, larger requirement set by level. The
attestation formats, by contrast, are concrete JSON structures: provenance and
verification-summary attestations with fields and predicates. The spec source
is Markdown in a public Git repository, so its size is a handful of pages, not a
catalogue.

**License.** Community Specification License 1.0. Section 1.1 grants everyone a
perpetual copyright license "to reproduce, prepare derivative works of, publicly
display, publicly perform, and distribute any materials"; Section 1.2 requires
attribution to the working group with the material's name, version, and source
([CSL 1.0](https://github.com/slsa-framework/governance/blob/main/1._Community_Specification_License-v1.md),
read 12 Dec 2026). Committable with attribution.

**Verdict.** Small, committable, and most useful when paired with actual
provenance/attestation artifacts. On its own it is a short normative document
with a weak identifier surface; the graph value comes from the artifact joins,
not from the spec text.

### 2.6 OWASP ASVS 5.0.0 (May 2025)

**What it contains.** 17 chapters, 80 sections, and **345 verification
requirements**. Level tags are L1 = 70, L2 = 183, L3 = 92 requirements. The
chapters run from V1 Encoding and Sanitization through V17 WebRTC; the largest
are V6 Authentication (47), V10 OAuth and OIDC (36), V3 Web Frontend Security
(31), and V1 (30).

**Machine-readable form.** The project ships CSV, JSON, XML, flat JSON, and
CycloneDX JSON in the repository, plus the PDF
([ASVS 5.0 docs](https://github.com/OWASP/ASVS/tree/master/5.0/docs_en), read
12 Dec 2026). The JSON exposes `Shortcode`, `Description`, and `L` only — no
cross-reference field, no CWE mapping. The structure is a tree
(chapter → section → requirement), 120 pages, 514,062 bytes
([PDF](https://github.com/OWASP/ASVS/blob/master/5.0/OWASP_Application_Security_Verification_Standard_5.0.0_en.pdf)).

**License.** CC BY-SA 4.0: "This document is released under the Creative
Commons Attribution-ShareAlike 4.0 International License. For any reuse or
distribution, you must clearly communicate the license terms of this work to
others" (frontispiece, version 5.0.0, May 2025). Committable with attribution;
adaptations must stay BY-SA, so keep it in its own directory with its own
LICENSE rather than treating it as repo-licensed content.

**Verdict.** The most convenient public checklist, and the least graph-shaped
of the structured corpora. A tree is what vector search already handles well.
Its graph value appears only when someone adds the edges (ASVS ↔ CWE ↔ 800-53),
and those edges would be ours, not OWASP's.

### 2.7 CIS Benchmarks and CIS Controls

**Benchmarks.** More than 100 configuration guides across 25+ product families
(operating systems, cloud, databases, Kubernetes, browsers, network devices),
with per-technology recommendation IDs, profile levels, audit procedures, and
remediation text, distributed as PDF and Excel
([CIS Benchmarks](https://www.cisecurity.org/cis-benchmarks), accessed
12 Dec 2026).

**Controls.** CIS Critical Security Controls v8.1: **18 controls and 153
safeguards**, with Implementation Groups IG1–IG3 and mappings to NIST CSF 2.0
([CIS Controls v8.1](https://www.cisecurity.org/controls/v8-1), accessed
12 Dec 2026). The 18/153 count is repeated consistently across practitioner
summaries, but CIS's landing page does not print the number, so treat it as a
secondary count.

**License.** CIS Benchmarks PDFs are CC BY-NC-SA 4.0; CIS Controls and
associated guidance are CC BY-NC-ND 4.0. The non-member terms additionally say
you may not "post any Non-Member CIS Product on any website, bulletin board, ftp
server, newsgroup, or other similar mechanism", may not "create any derivative
work based directly on" the product, and may not represent a level of compliance
([CIS Terms of Use for Non-Member Products](https://www.cisecurity.org/terms-of-use-for-non-member-cis-products),
accessed 12 Dec 2026).

**Verdict.** No. NonCommercial is incompatible with a fixture used to test a
commercial product (an engineering reading, not legal advice); NoDerivatives
blocks the normalisation a graph ingest needs; the posting ban blocks
committing it. Link only.

### 2.8 Other public secure-development material

| Corpus | What it is, size | Structure | License | Commit? |
|---|---|---|---|---|
| [NIST CSF 2.0](https://www.nist.gov/cyberframework) (CSWP 29, Feb 2024) | 32 pp; six functions (per NIST), 22 categories, 106 subcategories (categories and subcategories counted from the PDF) | ID'd hierarchy (`GV.OC-01`), outcomes, profiles | US government public domain | Yes |
| [OWASP Top 10:2025](https://top10.owasp.org/2025/en/) (released November–December 2025) | 10 risk categories with prose and examples | Flat list, IDs `A01`–`A10` | CC BY-SA 4.0 ([repo license](https://github.com/OWASP/Top10)) | Yes, with attribution |
| [OWASP SAMM 2.0.3](https://owaspsamm.org/) | 5 business functions, 15 security practices, 3 maturity levels, streams | ID'd practice/activity tree | CC BY-SA 4.0 | Yes, with attribution |
| [OpenSSF OSPS Baseline v2026.08.28](https://baseline.openssf.org/) | **41 controls, 8 families**, with maturity-tagged assessment requirements (67 entries in the release YAML, including retired ones) | YAML/Gemara; control → assessment requirement → maturity; published crosswalks | Apache-2.0 repository license; the project also declares CC-BY-4.0 for content | Yes |
| [MITRE CWE 5.0](https://cwe.mitre.org/) (2026-10-28) | **984 weaknesses, 1,622 typed relations, 1,081 external references** (counted from `cwec_latest.xml`) | XML/CSV/JSON API; `ChildOf`, `CanPrecede`, `PeerOf`, `Requires`, `CanAlsoBe`; mitigations, examples | Free for research, development, and **commercial** use; copies must reproduce MITRE's copyright and license ([terms](https://cwe.mitre.org/about/termsofuse.html)) | Yes, with notice |
| [MITRE ATT&CK](https://attack.mitre.org/) | Enterprise, Mobile, ICS matrices; tactics, techniques, sub-techniques, software, groups, mitigations | STIX 2.1 JSON ([attack-stix-data](https://github.com/mitre-attack/attack-stix-data)) | Free for research, development, commercial use; copies must reproduce the notice ([license](https://github.com/mitre/cti/blob/master/LICENSE.txt)) | Yes, with notice |
| [CISA Secure by Design](https://www.cisa.gov/resources-tools/resources/secure-by-design) (Apr 2023) | Principles and recommended practices for software manufacturers | Prose, few IDs | US government public domain | Yes |
| SBOM / findings / provenance artifacts | CycloneDX or SPDX SBOMs; SARIF findings; SLSA/in-toto provenance; OSV/NVD vulnerability records | JSON, typed objects and relations | Varies by source; the formats are open | Yes, if generated or synthetic |

CWE deserves a second sentence: it is the most graph-shaped public artifact in
the list after 800-53. Its 1,622 relations are typed, directional, and
published, and its external references connect weaknesses to standards and
research. If a fixture needs to demonstrate multi-hop traversal on a
*non-government* corpus, CWE is the strongest candidate.

---

## 3. Machine-readability: which corpora actually reward a graph

The useful distinction is not "prose versus JSON". It is whether the corpus
**already contains identifier-addressed nodes and typed edges** — in which case
ingest is parsing — or whether the edges must be extracted from prose by an LLM,
in which case every extracted edge is a possible false gold path.

| Corpus | Stable IDs | Explicit typed relations | Open machine format | Graph payoff | Ingest risk |
|---|---|---|---|---|---|
| NIST 800-53 + 800-53A/B | Yes (`AC-2`, `SI-7(12)`) | 5,265 links in OSCAL; assessment objectives/methods in the same catalog; 800-53B baselines as separate files | OSCAL JSON/XML/YAML | **Very high** | Low (parse) |
| MITRE CWE 5.0 | Yes (`CWE-287`) | 1,622 typed relations; mitigations; examples | XML/CSV/JSON | **Very high** | Low (parse) |
| MITRE ATT&CK | Yes (`T1078`, `T1078.004`) | STIX relationships (`uses`, `mitigates`, `attributed-to`, `targets`) | STIX 2.1 JSON | **High** | Low (parse) |
| OpenSSF OSPS | Yes (`OSPS-BR-01.01`) | Control → AR → maturity; crosswalk documents | YAML/Gemara | **Medium-high** | Low (parse) |
| NIST SSDF | Yes (`PS.3.2`) | Group → practice → task; 29 external reference targets | PDF + Excel (no formal ontology) | Medium | Medium (extract references) |
| ISO 27001/27002 | Yes (`A.8.2`, `5.15`) | Control themes; 27002 attribute facets; textual cross-references | None open | High *if licensed* | Medium, and legally blocked |
| SLSA v1.2 | Level/track names; no requirement IDs | Level → requirement matrix; attestation fields | Markdown + JSON attestations | Medium | Medium (no stable IDs) |
| OWASP ASVS 5.0 | Yes (`V6.2.1`) | Tree only (17 → 80 → 345); **no cross-references in the JSON** | JSON/CSV/XML | Low-medium | Low, but edges absent |
| CIS Benchmarks | Yes (`1.1.1`) | Recommendation → profile → audit/remediation | PDF/Excel | Medium | Legally blocked |
| CIS Controls v8.1 | Yes (`1.1`) | Control → safeguard → IG | PDF/Excel | Medium | Legally blocked |
| NIST CSF 2.0 | Yes (`GV.OC-01`) | Function → category → subcategory; profiles | PDF (OSCAL availability not checked) | Low-medium | Low |

Three conclusions follow.

**3.1 The graph is only as good as the edges, and the best edges are already
published.** 800-53's 5,265 links and CWE's 1,622 relations are authored by the
standards bodies. Ingesting them is a parsing problem with a known ground truth.
By contrast, a graph over ASVS requires inventing ASVS-to-CWE and ASVS-to-800-53
edges; those edges are hypotheses, and a "gold path" through them is only as
credible as the expert who approved it. That is the difference between testing
retrieval and testing our own mapping.

**3.2 A single-document tree does not need a graph.** ASVS is the clearest
case: 345 requirements in a three-level tree, with no cross-references in the
machine-readable export. Vector search over 345 short requirement texts is
close to the ideal case for embeddings. If the evaluation corpus is ASVS alone,
a negative result for the graph is expected and uninformative. The same applies
to a corpus of SSDF task prose without its references.

**3.3 The consumer's questions decide, not the document format.** The joins in
§1 are cross-document. A graph earns its keep when the answer requires
establishing a path (control → related control → assessment objective →
evidence artifact) and when the path itself must be shown to the user. It does
not earn its keep on "find the passage that says X". Any evaluation that mixes
the two must report them separately, or a strong vector baseline on lookups will
mask the graph's advantage on joins — and vice versa.

A caution that belongs in the design, not the sales pitch: NIST's own
crosswalk disclaimer (§1) means the graph's cross-standard edges are the
weakest, most subjective part of the fixture. The defensible move is to treat
published crosswalks as **asserted edges with provenance and a confidence**, not
as ground truth, and to make the evaluation distinguish "the system found the
published edge" from "the system inferred a new one".

---

## 4. Licensing: what may be committed, and what must be fetched

### 4.1 The rule set

1. **US government works**: public domain in the US; NIST permits distribution
   and copying with credit. OSCAL content is additionally CC0 worldwide.
2. **CC0 / Apache-2.0**: commit freely, keep the notice.
3. **CC BY-SA 4.0**: commit verbatim with attribution and a visible license;
   adaptations must be BY-SA. Keep the material in its own directory with its
   own LICENSE so the repository's license is not misread as covering it.
   This is an engineering reading, not legal advice.
4. **CC BY-NC-SA / CC BY-NC-ND**: do not commit. NonCommercial is incompatible
   with a fixture used to test a commercial product; NoDerivatives is
   incompatible with normalisation; CIS's terms separately forbid posting.
5. **All rights reserved (ISO/IEC)**: do not commit, do not scan, do not
   redistribute. Store identifiers and our own assertions; keep the text out of
   the repository.
6. **MITRE CWE/ATT&CK**: commit with the copyright designation and license text
   reproduced in the copy, as the terms require.
7. **Community Specification License 1.0 (SLSA)**: commit with attribution
   (name, version, source).

### 4.2 Two corpora, not one

The licensing split forces a design that is also better for evaluation:

- **`fixtures/public/`** — committed. NIST 800-53/800-53A/800-53B/SSDF/218A/CSF,
  ASVS, SLSA, OSPS, CWE subset, ATT&CK subset, OWASP Top 10. Reproducible by
  anyone who clones the repo. This is the corpus the pass/fail number is
  computed on.
- **`fixtures/local/`** — git-ignored, never CI. Any licensed ISO/IEC or CIS
  material the tester owns. Used for a realism check, reported separately, and
  never used to claim reproducibility.

This is the only way to have both a committable fixture and an honest ISO
question. It also matches the product constraint recorded in #13: the corpus is
a deployment input, not something the service ships.

### 4.3 Corpus manifest

Every committed document should carry, in one manifest file:

```yaml
- path: corpus/nist/sp800-53r5.2.0_catalog.json
  source: https://github.com/usnistgov/oscal-content
  version: "5.2.0"
  retrieved: 2026-12-12
  sha256: "..."
  license: CC0-1.0
  redistributable: true
  notes: "Title says it includes 800-53A Rev 5.2.0 assessment procedures"
```

The manifest is what makes the corpus defensible: version, hash, license, and a
retrieval date. Without it, a later reader cannot tell whether a changed answer
is a system regression or a standards revision.

---

## 5. Prior art: systems answering multi-hop questions over standards

There is no published benchmark for multi-hop question answering over SSDLC
standards with gold graph paths. The closest work splits into four families.

| Work | Corpus and size | Question/eval design | Gold | What to borrow | What it does not give |
|---|---|---|---|---|---|
| **CyberMetric** (Tihanyi et al., [arXiv:2402.07688](https://arxiv.org/abs/2402.07688), Feb 2024) | 10,000 multiple-choice questions generated from 500+ guidelines, standards, books, papers (~100,000 pages) | Single-hop MCQ; LLM accuracy | Correct option only | Proof that standards QA is a real task; a question-generation method | No multi-hop, no evidence, no paths; generation from the same documents risks answer leakage |
| **PACE** (Saha & Shukla, [arXiv:2605.07515](https://arxiv.org/abs/2605.07515), v3 28 Sep 2026) | 1,007 NIST 800-53 controls; two real organizational policy corpora | Retrieve policy evidence; classify full/partial/absent coverage; identify gaps | Expert review; F1 88.54% and 82.31% | Evidence-grounding and the full/partial/absent rubric; expert validation | It is coverage assessment, not QA; no graph-path gold; policies are private |
| **IntelliAudit** (Wilson et al., [arXiv:2608.07688](https://arxiv.org/abs/2608.07688), 7 Aug 2026) | ISO/IEC 27001; multiple simulated organizations | Multi-agent retrieve → assess → challenge → adjudicate; expert auditor review and audit-readiness feedback | Expert auditor judgment | The challenge/adjudication pattern; the finding that human oversight is required for sufficiency judgments | No gold paths, no reproducible corpus, no quantitative primary metric; ISO text is licensed |
| **GraphRAG-Bench** (Xiao et al., [arXiv:2506.02404](https://arxiv.org/abs/2506.02404), 3 Jun 2025; ICLR'26) | 1,018 college-level questions, 5 question types, 16 disciplines, 20 textbooks (~7M words) | Multi-hop reasoning; evaluates graph construction, retrieval, and generation; gold rationales | Gold answer + rationale | The strongest methodology template: stratified types, gold rationales, pipeline-level metrics | Textbooks, not standards; no compliance joins; path gold is rationale text, not a typed path |
| **MultiHop-RAG** (Tang & Yang, [arXiv:2401.15391](https://arxiv.org/abs/2401.15391), Jan 2024; COLM 2024) | 2,556 queries, 609 news articles | Multi-hop queries with supporting evidence distributed over 2–4 documents | Gold answer + gold evidence documents | The evidence-document gold standard and the 2–4 document hop design | News domain; evidence is documents, not typed graph paths |
| **GNN-RAG** (Mavromatis & Karypis, [arXiv:2405.20139](https://arxiv.org/abs/2405.20139), 30 May 2024) | WebQSP and CWQ (Freebase KGQA) | Retrieval of shortest paths between question entities and answer candidates; path verbalised for the LLM | Gold answers; shortest reasoning paths | The precedent for **path-level** evaluation and for treating the path as part of the answer | KGQA entities are clean; standards controls are not entities in the same sense |

Two evaluation-methodology sources are worth importing even though they are not
compliance systems:

- **RAGChecker** ([arXiv:2408.08067](https://arxiv.org/abs/2408.08067), Aug 2024)
  scores claim-level precision and recall and reports better correlation with
  human judgment than aggregate metrics. That is the right shape for compliance
  answers, which are multi-claim.
- **ARES** ([arXiv:2311.09476](https://arxiv.org/abs/2311.09476), 2024) combines
  LLM judges with a small human-labelled validation set and prediction-powered
  inference to produce confidence intervals. It is the best published answer to
  "the judge is noisy; how do I report a number I can defend?"

**The gap.** CyberMetric shows that standards QA can be mass-produced, but its
questions are single-hop and answer-only. PACE and IntelliAudit show that
compliance work is evidence-mapping and expert-scored, but neither publishes a
reproducible multi-hop corpus or gold paths. GraphRAG-Bench shows how to build a
defensible graph-RAG benchmark, but on textbooks. Nobody has published the
intersection: **multi-hop SSDLC-standard questions with gold answers, gold
evidence, and gold graph paths, over a committable corpus.** That is the thing
#14 has to build, and it is why the corpus question is not administrative.

---

## 6. What a defensible evaluation set looks like

### 6.1 The corpus card

Before any question is written, the corpus needs a one-page card:

- **Provenance**: publisher, title, version, publication date, URL, retrieval
  date, SHA-256 per file.
- **License**: per document, with `redistributable: true/false` and the notice
  text.
- **Composition**: document count by type; source files vs graph nodes; the
  number of nodes and typed edges after ingest; ontology coverage (which node
  and edge types the ontology can represent, and how many source items fall
  outside it).
- **Scope decisions**: which families/chapters are included; what was excluded
  and why (size, license, irrelevance).
- **Known defects**: extraction errors, unresolved entities, ambiguous
  crosswalks, version mismatches.

The card is the difference between "a bag of PDFs" and a fixture. It also makes
the graph's coverage measurable: an ontology that cannot represent "assessment
objective" or "evidence artifact" will silently drop the edges the questions
need.

### 6.2 Questions: strata, gold answers, gold paths

Each question should be a record, not a sentence in a spreadsheet:

```json
{
  "id": "Q-014",
  "stratum": "3-hop-evidence",
  "question": "A build produces signed provenance from a developer workstation. Which SLSA build level is not met, which SSDF task covers hardening the development environment, and which 800-53 control family owns the corresponding configuration control?",
  "gold_answer": [
    "SLSA Build L2 (hosted build platform) is not met",
    "SSDF PO.5.2 (secure and harden development endpoints)",
    "800-53 CM (Configuration Management)"
  ],
  "gold_path": [
    "SLSA:build-L2",
    "SSDF:PO.5.2",
    "NIST800-53:CM-6"
  ],
  "acceptable_alternatives": [
    "CM-2 where the answer cites baseline configuration rather than settings"
  ],
  "source_versions": {
    "SLSA": "v1.2",
    "SSDF": "1.1",
    "NIST800-53": "5.2.0"
  },
  "unanswerable": false
}
```

The SSDF→800-53 edge in that example is **authored, not published**: SSDF does
not ship an official crosswalk to 800-53, and NIST's own crosswalks are
explicitly non-equivalent. Any gold path that crosses standards has to be
approved as a domain assertion, not treated as a fact read off a table.

Design rules that follow from the prior art:

- **Stratify by hop count and by document boundary**, not by topic. Five
  single-hop, five two-hop, five three-hop, five negative, five version-sensitive
  is a usable 25; scale each stratum proportionally for a 60–100 set.
- **Gold answers are atomic claims**, not paragraphs. "PS.3.2", "SR-4", and
  "provenance must be collected and shared" are three separately scorable
  claims.
- **Gold paths are node/edge sequences**, with equivalence classes for
  acceptable alternatives. If the path is only "the right document", it is not a
  graph metric.
- **Include negative and abstention items**: a control that is absent, an
  artifact that does not exist, a version where the requirement changed. A
  system that always answers should lose points here.
- **Include version-sensitive items**: 800-53 5.1 vs 5.2.0, ASVS 4.0.3 vs 5.0,
  SLSA 1.1 vs 1.2, SSDF 1.0 vs 1.1. This tests whether the graph and the
  metadata carry version identity, which is exactly where vector search over
  mixed-version PDFs fails.
- **Write the questions before seeing system output**, and record who wrote and
  reviewed them. A gold path authored by the person who designed the graph is
  circular unless a second person checks it against the sources.

### 6.3 Size: why 25 is a smoke test

With paired per-question outcomes, the simplest defensible test is the sign
test on discordant pairs (or McNemar's test with continuity correction). If the
graph wins on *d* questions that the baseline loses and never the reverse, the
one-sided p-value is 2^-d:

| Discordant net wins | One-sided p |
|---|---|
| 3 | 0.125 |
| 4 | 0.063 |
| 5 | 0.031 |
| 6 | 0.016 |
| 7 | 0.008 |
| 8 | 0.004 |

So at n = 25, the smallest result that clears p < 0.05 is **five net wins** —
20 percentage points. A 10-point true effect (2–3 questions) is
indistinguishable from noise. The confidence interval is just as blunt: 20/25
gives a 95% Wilson interval of about 61–91%, a half-width of ±15 points; 80/100
gives about 71–87%, a half-width of ±8.

This is arithmetic, not a citation. It has a direct consequence for #14: the
ticket's 25 questions can only detect a large effect. If the expected advantage
is modest, #14 should either raise the count to 60–100 or pre-register
"inconclusive" as an allowed outcome and let #9 set the gate on a larger set.
Using 25 and declaring victory on a 2-question difference would be a false
positive.

### 6.4 Scoring

A defensible scoring stack, in order of preference:

1. **Deterministic checks** for IDs, counts, paths, citations: normalized
   string match for control IDs, set comparison for path nodes, exact match for
   version numbers.
2. **Claim-level scoring** for free text: split the gold answer into atomic
   claims, check each against the response (a judge or a textual entailment
   model), and report precision and recall. RAGChecker's result is the reason to
   prefer this over one holistic score.
3. **Path F1**: compare the returned node/edge sequence to the gold path,
   allowing declared equivalence classes. Report separately from answer
   correctness, because a right answer with no path is a different failure from
   a wrong answer with a plausible path.
4. **Citation faithfulness**: every claim in the answer must map to a retrieved
   node or passage; unsupported claims are errors even if true.
5. **Abstention accuracy**: on negative items, the correct behaviour is "not in
   the corpus", not a plausible guess.
6. **LLM judge** only for the residual free-text dimension, calibrated on a
   human-labelled sample, with position swapping and a pinned judge version.

Report the primary metric with a confidence interval, the number of questions,
and the exclusions. A bare percentage is not a result.

### 6.5 Failure modes of LLM-judged scoring

| Failure | Evidence | Mitigation |
|---|---|---|
| **Position bias** — the judge prefers the first (or last) answer | Shi et al., 15 judges, ~150,000 instances, bias is not chance and varies by judge and task ([IJCNLP-AACL 2025](https://aclanthology.org/2025.ijcnlp-long.18/)) | Randomise order; score both orders and average; report the flip rate |
| **Verbosity and self-enhancement bias** | MT-Bench documents position, verbosity, and self-enhancement biases and limited reasoning in judges ([arXiv:2306.05685](https://arxiv.org/abs/2306.05685), 2023) | Length-normalise; use a judge from a different family; prefer reference-based grading |
| **Raw agreement overstates chance-corrected agreement** | Method: exact-match agreement does not correct for chance | Report Cohen's κ on a human-labelled sample, not percent agreement |
| **Judges cannot verify a graph path or a citation** | Structural claim; not a preference judgment | Use deterministic path/citation checks; never let a judge be the only scorer of a path |
| **Reference-free judges reward fluent plausible prose** | ARES exists precisely to calibrate judges against human labels with confidence intervals ([arXiv:2311.09476](https://arxiv.org/abs/2311.09476)) | Gold-answer grading; a few hundred human labels; PPI intervals |
| **Non-determinism and judge drift** | Standard property of LLM APIs; versions change | Pin model version; fixed temperature/seed where available; repeat runs and report variance |
| **Contamination** | Public standards are in pretraining data; benchmark contamination is a documented field ([survey, arXiv:2406.04244](https://arxiv.org/abs/2406.04244), Jun 2024) | Closed-book baseline; private/synthetic evidence; questions whose answer requires a specific version or a local artifact |
| **Prompt injection through judged text** | The corpus is third-party text; an answer can contain instructions | Treat all corpus and answer text as data; strip/escape before judging; test a poisoned document |

The deepest problem is not any single bias. It is that a judge can confirm a
wrong answer that sounds like a compliance answer. In a domain where the output
is "this control is satisfied", a plausible-sounding false positive is the
failure that matters. That is why the primary metric should be answer/path
correctness against authored gold, with the judge as a fallback for prose, not
the other way round.

### 6.6 Contamination and the closed-book baseline

Every public standard in this report is likely in a frontier model's training
data. A model can answer "what does PS.3.2 require?" without retrieving
anything. That makes a normative-only corpus a test of memory, not retrieval.

Three controls:

- **Closed-book baseline**: run the same questions with retrieval disabled. If
  the score barely moves, the corpus is not doing the work.
- **Version pinning**: ask questions whose answer depends on the version in the
  corpus (5.2.0 vs 5.1, ASVS 5.0 vs 4.0.3, SLSA 1.2 vs 1.1). Memory of the
  general standard will not reliably produce the version-specific answer.
- **Private evidence layer**: questions that require the synthetic product's
  policy, SBOM, provenance, or findings. No model has seen those.

This is also the strongest argument for the two-layer corpus: the public layer
supplies the vocabulary and the joins; the private layer supplies the
information that must actually be retrieved.

### 6.7 Baselines and fairness

A graph-vs-vector comparison is only credible if the only difference is
retrieval:

- same documents, same chunking, same embedding model, same top-k, same answer
  model, same prompt budget, same temperature;
- a BM25 baseline as a sanity check (if BM25 beats both, the embeddings are
  broken);
- a hybrid baseline (vector entry + graph expansion) if the product will ship
  one — otherwise the comparison is against a strawman;
- the same question set, with the graph system not given the gold paths at
  query time;
- ingest cost, query latency (p50/p95), and schema rejection rate recorded as
  diagnostics, not folded into the primary metric.

#14's criterion already names multi-hop correctness as primary and schema
rejection rate and p95 latency as secondary. That is the right shape. The
missing piece is a pre-registered threshold: "positive delta" is not a
criterion, because a 1-question delta at n=25 is noise.

### 6.8 What would invalidate the result

- The corpus is public standards only, and the closed-book baseline scores the
  same as retrieval. The test measured memory.
- The questions are single-hop lookups. Vector search is expected to win or tie;
  the graph hypothesis was not tested.
- The gold paths were authored by the graph's designer and never independently
  checked. The test measured agreement with its own assumptions.
- The "vector baseline" uses worse chunking or a weaker model. The delta is a
  configuration artifact.
- The judge is the only scorer, and no human-labelled calibration set exists.
  The number is a preference poll, not a compliance measurement.
- Paywalled standards are in the committed fixture without a license. The
  fixture cannot be redistributed, so the result cannot be reproduced.

---

## 7. Recommendation for #14, and what it means for #19

### 7.1 A concrete fixture

A fixture that fits #14's 30–100 document limit, is committable, and exercises
both layers:

**Layer A — public normative (about 20–25 source files, thousands of nodes):**

| Source | Files | What it contributes |
|---|---|---|
| NIST SP 800-218 (SSDF 1.1) | 1 | 19 practices, 42 tasks, 29 reference targets |
| NIST SP 800-218A | 1 | AI-profile tasks |
| NIST 800-53 Rev. 5.2.0 OSCAL, families SA/SI/CM/PS/SR | 1–5 | ~300–400 controls/enhancements, related links, assessment objectives |
| NIST 800-53B baselines | 1 (separate NIST file) | Baseline membership edges |
| OWASP ASVS 5.0 JSON | 1 | 345 requirements, level tags |
| SLSA v1.2 build + source + threats | 1–3 | Levels, requirements, threat/mitigation edges |
| OpenSSF OSPS Baseline v2026.08.28 | 8 YAML | 41 controls, maturity-tagged assessment requirements |
| MITRE CWE 5.0 (relevant subset) | 1 | Weakness nodes and typed relations |
| OWASP Top 10:2025 | 1 | 10 categories |
| NIST CSF 2.0 | 1 | 6/22/106 outcome hierarchy |

**Layer B — synthetic product evidence (about 30–40 files):**

- 5–8 policy documents (secure development policy, vulnerability management,
  access control, supplier management, AI use).
- 3–5 architecture decision records and a threat model (STRIDE or LINDDUN).
- CI configuration, branch-protection settings, and a build script.
- A CycloneDX or SPDX SBOM for the synthetic product.
- A SLSA provenance attestation (one conformant, one deliberately deficient).
- SAST/DAST output in SARIF, including at least one CWE-mapped finding.
- A Statement of Applicability listing ISO control IDs (IDs only, no ISO text).
- A vulnerability report and a remediation ticket.
- A supplier questionnaire and a component inventory.

**Layer C — questions:** 60–100, stratified as in §6.2, with gold answers, gold
paths, acceptable alternatives, and 10–15 negative/version items.

If the fixture must stay near 30 documents, cut Layer A to SSDF + one 800-53
family + ASVS, and cut Layer B to 15 files. The shape matters more than the
count.

### 7.2 Who assembles it

The repo owner can assemble Layer A mechanically (download, hash, manifest) and
author Layer B. The gold paths need a second reviewer with SSDLC/audit
experience; without one, the paths are the weakest link. #13's answer says the
harness is "used by the requester" and that no failure log exists yet, so the
first question set will be authored, not observed. That is acceptable for a
spike, but it must be stated: the questions are a proxy for the harness's
questions, not a sample of them.

### 7.3 What #14 can and cannot conclude

With 25 questions and a paired design, #14 can conclude:

- a large effect (≥5 net questions) in either direction, with p < 0.05;
- whether the ontology can represent the corpus at all (schema rejection rate);
- whether the path is feasible in Rust (latency, ingest cost);
- which question families fail, qualitatively.

It cannot conclude:

- that the graph is better by a small or moderate margin;
- that the result generalises beyond the chosen standards and the synthetic
  product;
- that the harness would see the same delta on its own corpus.

That is not a reason to skip #14. It is a reason to write "inconclusive" into
the expected outcomes and to let #9 set the larger gate.

### 7.4 The decision inputs for #19

- **Is the harness a real reference consumer?** Only if its questions are the
  evidence-plus-normative joins in §1. If its questions are single-hop lookups,
  the graph has no predicted advantage, and #14's hypothesis is mis-specified
  for the consumer it claims to serve.
- **Which corpus?** A committed public normative layer plus synthetic evidence,
  with a git-ignored local ISO check if needed. The corpus is assembled for the
  test; it is not shipped, consistent with #13.
- **What stands in for the harness in #14?** A scripted question set over that
  corpus, with the questions and gold paths written down. It is a proxy, and
  should be labelled as one.
- **What would make this effort fail its own test?** If, three months from now,
  the only runnable corpus is a set of public standards the model already
  memorised, the only questions are lookups vector search already answers, and
  the only evidence is synthetic documents written by the same person who wrote
  the graph — then the prototype will have demonstrated its own plumbing and
  nothing about the consumer. That is the sentence to keep.

---

## 8. Gaps in this report

- I did not read the normative text of ISO/IEC 27001:2022 or 27002:2022; the
  93-control structure is from practitioner summaries, and the license terms
  are from ISO's copyright page. The conclusion (do not commit) does not depend
  on the counts.
- I did not verify the license terms of PCI's secure software lifecycle or
  BSIMM; both are referenced by SSDF and should be checked before any use.
- I did not verify whether NIST CSF 2.0 has an OSCAL distribution; the counts
  are from the PDF.
- I did not run any retrieval system, so the claims about graph advantage are
  hypotheses grounded in corpus structure, not measurements.
- The "who assembles it" recommendation assumes a second reviewer is available;
  if not, the evaluation should report that the gold paths are single-author.

---

## Sources

All accessed 12 December 2026 unless a publication/revision date is given.

**NIST**

- NIST, *SP 800-218, Secure Software Development Framework (SSDF) Version 1.1*,
  February 2022 — https://csrc.nist.gov/pubs/sp/800/218/final ; SSDF table
  (xlsx) — https://csrc.nist.gov/files/pubs/sp/800/218/final/docs/nist.sp.800-218.ssdf-table.xlsx
- NIST, *SSDF project page*, updated 6 October 2026 — https://csrc.nist.gov/projects/ssdf
- NIST, *SP 800-218A, SSDF Community Profile for Generative AI*, final
  26 July 2024 — https://csrc.nist.gov/pubs/sp/800/218/a/final
- NIST, *SP 800-53 Rev. 5*, September 2020 (updates 10 December 2020);
  Release 5.2.0 note dated 27 August 2025 —
  https://csrc.nist.gov/pubs/sp/800/53/r5/upd1/final
- NIST, *OSCAL content*, catalog version 5.2.0, last modified 2026-10-22 —
  https://github.com/usnistgov/oscal-content ; license (CC0) —
  https://github.com/usnistgov/oscal-content/blob/main/LICENSE.md
- NIST, *OLIR informative reference catalog* — https://csrc.nist.gov/projects/olir
- NIST, *CSF 2.0 (CSWP 29)*, February 2024 —
  https://nvlpubs.nist.gov/nistpubs/CSWP/NIST.CSWP.29.pdf
- NIST, *Copyrights & Disclaimers*, updated 2 June 2026 —
  https://www.nist.gov/copyrights-disclaimers

**ISO/IEC**

- ISO, *ISO/IEC 27001:2022*, Edition 3, published 25 October 2022, 19 pp.,
  CHF 155 — https://www.iso.org/standard/27001
- ISO, *ISO/IEC 27002:2022*, Edition 3, published 15 February 2022, 152 pp.,
  CHF 227 — https://www.iso.org/standard/75652.html
- ISO, *Copyright* — https://www.iso.org/copyright.html
- ISO, *ISO/IEC 27001:2022/Amd 1:2024* (free) —
  https://www.iso.org/standard/88435.html

**SLSA / OpenSSF / OWASP**

- SLSA, *Specification v1.2*, approved 24 November 2025 —
  https://slsa.dev/spec/v1.2/ ; announcement —
  https://slsa.dev/blog/2025/11/announce-slsa-v1.2
- SLSA, *Build requirements* — https://slsa.dev/spec/v1.2/build-requirements ;
  *Tracks* — https://slsa.dev/spec/v1.2/tracks
- SLSA, *Community Specification License 1.0* —
  https://github.com/slsa-framework/governance/blob/main/1._Community_Specification_License-v1.md
- OWASP, *ASVS 5.0.0*, May 2025 —
  https://owasp.org/www-project-application-security-verification-standard ;
  JSON/CSV/XML — https://github.com/OWASP/ASVS/tree/master/5.0/docs_en ;
  frontispiece/license —
  https://github.com/OWASP/ASVS/blob/master/5.0/en/0x01-Frontispiece.md
- OWASP, *Top 10:2025*, final December 2025 — https://top10.owasp.org/2025/en/ ;
  license — https://github.com/OWASP/Top10
- OWASP, *SAMM 2.0.3* — https://owaspsamm.org/ (CC BY-SA 4.0)
- OpenSSF, *OSPS Baseline v2026.08.28* —
  https://baseline.openssf.org/versions/2026-08-28 ; repository/license —
  https://github.com/ossf/security-baseline

**CIS / MITRE / CISA**

- CIS, *CIS Benchmarks* — https://www.cisecurity.org/cis-benchmarks
- CIS, *CIS Controls v8.1* — https://www.cisecurity.org/controls/v8-1
- CIS, *Terms of Use for Non-Member CIS Products* —
  https://www.cisecurity.org/terms-of-use-for-non-member-cis-products
- MITRE, *CWE 5.0*, 2026-10-28 — https://cwe.mitre.org/ ; terms —
  https://cwe.mitre.org/about/termsofuse.html ; XML —
  https://cwe.mitre.org/data/xml/cwec_latest.xml.zip
- MITRE, *ATT&CK* — https://attack.mitre.org/ ; STIX data —
  https://github.com/mitre-attack/attack-stix-data ; license —
  https://github.com/mitre/cti/blob/master/LICENSE.txt
- CISA, *Secure by Design*, April 2023 —
  https://www.cisa.gov/resources-tools/resources/secure-by-design

**Prior art and evaluation method**

- Tihanyi et al., *CyberMetric*, arXiv:2402.07688, February 2024 —
  https://arxiv.org/abs/2402.07688
- Saha & Shukla, *AI-Assisted Cybersecurity Policy Assessment (PACE)*,
  arXiv:2605.07515, v1 8 May 2026, v3 28 September 2026 —
  https://arxiv.org/abs/2605.07515
- Wilson et al., *IntelliAudit*, arXiv:2608.07688, 7 August 2026 —
  https://arxiv.org/abs/2608.07688
- Xiao et al., *GraphRAG-Bench*, arXiv:2506.02404, 3 June 2025 (ICLR'26) —
  https://arxiv.org/abs/2506.02404
- Tang & Yang, *MultiHop-RAG*, arXiv:2401.15391, January 2024 (COLM 2024) —
  https://arxiv.org/abs/2401.15391
- Mavromatis & Karypis, *GNN-RAG*, arXiv:2405.20139, 30 May 2024 —
  https://arxiv.org/abs/2405.20139
- Ru et al., *RAGChecker*, arXiv:2408.08067, August 2024 —
  https://arxiv.org/abs/2408.08067
- Saad-Falcon et al., *ARES*, arXiv:2311.09476, 2024 —
  https://arxiv.org/abs/2311.09476
- Zheng et al., *Judging LLM-as-a-Judge with MT-Bench and Chatbot Arena*,
  arXiv:2306.05685, 2023 — https://arxiv.org/abs/2306.05685
- Shi et al., *Judging the Judges: A Systematic Study of Position Bias in
  LLM-as-a-Judge*, IJCNLP-AACL 2025, pp. 292–314 —
  https://aclanthology.org/2025.ijcnlp-long.18/
- *Benchmark Data Contamination of Large Language Models: A Survey*,
  arXiv:2406.04244, June 2024 — https://arxiv.org/abs/2406.04244
- Gebru et al., *Datasheets for Datasets*, CACM 64(12), December 2021 —
  https://doi.org/10.1145/3458723

**Evidence formats**

- CycloneDX — https://cyclonedx.org/
- SPDX — https://spdx.dev/
- SARIF 2.1.0 — https://docs.oasis-open.org/sarif/sarif/v2.1.0/
- OSV — https://osv.dev/
- in-toto attestation — https://github.com/in-toto/attestation
- `gh issue view 13` (closed), *Agent inventory and failure log* — no inventory
  exists; the harness is planned, not observed.
