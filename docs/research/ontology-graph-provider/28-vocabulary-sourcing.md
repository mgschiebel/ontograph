# Vocabulary sourcing: what exists to consume, and why the service should pin rather than resolve

Research for ticket [#28](https://github.com/mgschiebel/graph-rag/issues/28), compiled 12 December 2026.
Every claim carries the date of the document it comes from; live endpoints carry an access date of
2026-12-12. Licences are recorded because a container image redistributes bytes, and several of the
vocabularies below are share-alike.

**Scope.** This report answers one question: given an offline-capable container that installers bring
their own schema and corpus to, what may it *consume* from the open vocabulary ecosystem, and on what
terms? It does **not** re-argue which formalism to use — that is
[03-ontology-in-practice.md](03-ontology-in-practice.md) — nor RDF spec status
([20-rdf-stack.md](20-rdf-stack.md)), nor identity and SSRF basics
([22-agentic-web-iri.md](22-agentic-web-iri.md)). Those are cited, not repeated.

**Reading note — the owner's constraint is narrower than it sounds.** "Do not ship vocabularies you
could consume at runtime" is a rule about *domain* vocabularies, which are living documents on someone
else's release schedule. It is not a rule about *frozen* standards, which have not changed in a decade
and cannot go stale. §1.2 draws that line, and it is the load-bearing distinction in the whole report:
**frozen specifications are safe to embed, living vocabularies are only safe to pin.**

---

## 0. The short version

1. **There is no shortage of vocabulary to consume; there is a shortage of *stability*.** Between
   schema.org (~4 releases/year), 924 catalogued vocabularies in LOV, 269 in the OBO registry, and the
   frozen W3C family, the problem is not supply. It is that the supply moves on a clock the installer
   does not control.
2. **The frozen half is genuinely frozen.** RDFS (2014), OWL 2 (2012), SKOS (2009), PROV-O (2013),
   DCMI Terms (last modified 2012-06-14), SOSA/SSN (2017), SHACL (2017). None has changed in the last
   decade. Embedding a *label table* for these costs kilobytes and cannot rot.
3. **The living half is not safe to resolve at runtime.** schema.org shipped seven releases between
   2025-03-24 and 2026-09-16; one of them (30.0, 2026-03-19) changed a supertype, and two patch
   releases (29.1, 29.2) existed only to repair 29.0. A service that resolves `https://schema.org`
   live inherits that churn into an installation whose data was ingested against a different term set.
4. **PROV-O covers roughly half of the service's core semantics, and the missing half is the product.**
   Actor, derivation, attribution and timing are PROV-O (`prov:Agent`, `prov:wasAttributedTo`,
   `prov:wasDerivedFrom`, `prov:generatedAtTime`) and it is a Recommendation from 2013-04-30. **PROV-O
   contains no concept of approval, decision, or business validity** — the strings do not appear in
   the specification at all. Those terms must be minted by the service.
5. **Runtime resolution is not needed to store IRIs.** An ontology service stores and returns terms
   without dereferencing them. Resolution is a separate, privileged, offline operation. The RDF family
   even sanctions the offline form: OWL 2 says an import IRI "might be redirected to
   `file:///usr/local/ontologies/imported.v20.owl` … without changing the ontology document"
   (OWL 2 Structural Specification §3.4, 2012-12-11). That is the pack mechanism, specified in 2012.
6. **The honest trade is: pin a verified snapshot, runtime resolution opt-in.** That is what npm, Go,
   OCI and Nix all converged on, and the transferable part is the *lock* (name, version, digest,
   origin), not the *registry* — because the vocabulary ecosystem has no equivalent of a registry with
   a transparency log.
7. **A pack is a manifest of pinned references plus verbatim bytes, not a directory of Turtle.** This
   is the answer to the deferred #6 Q2, and it falls out of OWL's import redirection, OCI's
   descriptor model (digest + size, verified on consumption), and the share-alike licences that forbid
   redistributing an *altered* vocabulary under its original IRIs.
8. **On agentic-web vocabulary resources: there is nothing.** A2A Agent Cards, the MCP registry, and
   Google's new ARD `/.well-known/ard.json` all catalogue *capabilities*, not vocabularies; none has a
   field for meaning. The newest of them (ARD v0.91, 2026-08-26) explicitly leaves vocabulary "open at
   the edges" rather than supplying one. Do not manufacture the category.

---

## 1. What genuinely exists, and what each thing is for

### 1.1 The inventory

"Machine-consumable" below means: a stable URL returns RDF/JSON with a declared media type, and no
account, key, or human mediation is required. Licence is the one stated by the publisher, not inferred.

| Vocabulary / artefact | What it is actually for | Status, date | Licence | Machine-consumable | Ships safely? |
|---|---|---|---|---|---|
| **schema.org** | Shared names for people, places, products, works; search-display vocabulary | V30.1, 2026-09-16; 77 releases since 2011 ([releases](https://schema.org/docs/releases.html)) | **CC BY-SA 3.0** ([terms](https://schema.org/docs/terms.html)) | Yes, as dated dumps; **not** via content negotiation (§3.2) | No: living, share-alike |
| **schema.org extensions** (`pending`, `bib`, `auto`, `health-lifesci`, `meta`, plus host-org extensions) | Adding terms without touching core; each subdomain releases independently | Ongoing; separate release feeds | Inherits schema.org terms | Yes, per subdomain | No: same churn, more of it |
| **SKOS** | Labels, synonyms, informal hierarchy; explicitly not logic | Recommendation, 2009-08-18 | W3C Document Licence (use unrestricted) | Yes, 4 redirects to `skos.rdf` | **Yes** — frozen 17 years |
| **RDFS** | Classes, `subClassOf`, `domain`/`range` as inference licences | Recommendation, 2014-02-25 | W3C | Yes | **Yes** |
| **OWL 2** (incl. Profiles) | Class expressions, property characteristics, consistency checking; also the `owl:imports` mechanism | Recommendation, 2012-12-11 | W3C | Yes | **Yes** |
| **SHACL** | Closed-world validation over a data graph; emits `sh:ValidationReport` | Recommendation, 2017-07-20; 1.2 is five Working Drafts (2026-11-16 → 2026-12-09) | W3C | Yes | **Yes** (1.1) |
| **PROV-O** + PROV-DM | Who asserted/derived/generated what, when, on whose behalf | Recommendation, **2013-04-30** | W3C | Yes, `text/turtle` from `w3.org/ns/prov-o` | **Yes** — frozen 13 years |
| **DCAT 3** | Describing datasets, distributions, catalogues — **including digests and versions** | Recommendation, **2024-08-22** ([DCAT 3](https://www.w3.org/TR/vocab-dcat-3/)) | W3C | Yes, `w3.org/ns/dcat` → turtle | Yes (new, but stable) |
| **DCMI Metadata Terms** | 98 generic descriptive properties (`title`, `creator`, `date`, `provenance`, `license`, `hasVersion`, `dateAccepted`) | Terms issued 2008-01-14; **graph last modified 2012-06-14**, 98 terms | DCMI; free use | Yes as `.ttl`, **no** via the namespace IRI (§3.2) | **Yes** |
| **SOSA/SSN** | Observations, sensors, samples, actuators; the lightweight core is SOSA | Recommendation, 2017-10-19 | W3C | Yes, `w3.org/ns/sosa/` → turtle | Yes, domain-specific |
| **BFO / ISO 21838-2** | Upper ontology: continuants, occurrents, qualities; the reference upper level for OBO | BFO 2020; ISO/IEC 21838-2:2021 (ISO text paywalled) | OWL artefacts **CC BY 4.0** (`BFO-2020/README.md`) | Yes, via `purl.obolibrary.org/obo/bfo.owl` → GitHub | Yes, but it buys almost nothing at level 1–2 |
| **OBO Foundry** | 269 biomedical ontologies with a registry and PURL policy; the model for a curated vocabulary ecosystem | Registry JSON-LD, 269 entries, fetched 2026-12-12 | Heterogeneous: 169 CC BY 3.0/4.0, 43 CC0, **47 undeclared**, plus GPL-3.0/Artistic/Apache | Yes: `obofoundry.org/registry/ontologies.jsonld` (619 KB) | Per-ontology only |
| **GIST** | Minimalist upper ontology for enterprise modelling; 14.x is a deliberate break from 13.x | 14.1.0 current; 14.0.0 released 2025-10-31 | **CC BY 4.0**, with a no-squatting condition on the gist namespace | Yes: `w3id.org/.../gistCore` → 303 → turtle | No: living, versioned yearly |
| **Dublin Core (ISO 15836)** | The 15-element cross-domain description set | ISO 15836-1:2017 / -2:2019; DCMI Terms as above | DCMI | As above | Yes |

### 1.2 The distinction that decides everything: frozen vs living

The owner's premise — "vocabulary in an emergent space goes stale fast" — is true of the second column
and false of the first:

| | Frozen | Living |
|---|---|---|
| Examples | RDFS, OWL 2, SKOS, SHACL 1.1, PROV-O, DCMI Terms, SOSA | schema.org, gist, OBO ontologies, domain vocabs |
| Last change | 2009–2017 (DCMI graph: 2012-06-14) | schema.org: 2026-09-16; gist 14.1.0; OBO daily |
| Failure if you embed it | None; you embedded the final text | You embedded a superseded term set |
| Failure if you resolve it | N/A | Semantic drift, plus SSRF and supply chain |
| Correct treatment | **Ship a term table** (IRIs + labels) | **Pin a verified snapshot** |

A term table for the frozen set is small: roughly 60 terms covers RDF/RDFS/OWL/SKOS/SHACL/PROV-O/
DCMI/`xsd` for display and tool descriptions. That is kilobytes, not a vocabulary bundle, and it is
the only vocabulary the service can honestly embed.

Note the sharpest evidence for "living": schema.org's own release history. Version 30.0 (2026-03-19)
changed `Quantity`'s supertype from `Intangible` to `DataType` — a structural change, not an addition —
and 29.1/29.2 were patch releases whose stated purpose was fixing 29.0
([releases page](https://schema.org/docs/releases.html), accessed 2026-12-12; the breaking change is
analysed in [03 §3.2](03-ontology-in-practice.md)). A vocabulary that needs two patch releases for one
minor version is not something to dereference from inside an installed service.

### 1.3 Core service semantics: does a standard already have them? Definitive answer

The four the ticket names, checked against the closest standard (PROV-O, Recommendation 2013-04-30):

| Concept | In PROV-O? | Exact terms | Verdict |
|---|---|---|---|
| **Actor** | **Yes** | `prov:Agent`, `prov:Person`, `prov:Organization`, `prov:SoftwareAgent`, `prov:actedOnBehalfOf`, `prov:wasAttributedTo` | Use PROV-O directly. A software caller is `prov:SoftwareAgent`; delegation is `prov:actedOnBehalfOf`. |
| **Assertion** | **Partly** | No "assertion" construct. `prov:Entity` + `prov:wasGeneratedBy` + `prov:wasAttributedTo` describes *the asserted thing and its origin*, not the statement. | On RDF 1.1: one named graph per source/ingest run + PROV-O attribution. On RDF 1.2: a reifier (`rdf:reifies`) — but that is a CR Draft (2026-11-16), not stable. |
| **Approval** | **No** | — | **Absent.** The specification contains zero occurrences of "approval" or "decision" (verified by text search of the PROV-O REC, 2026-12-12). |
| **Validity** | **No** | `prov:invalidatedAtTime`, `prov:generatedAtTime` | These are *record* lifetime in the provenance store — when the entity existed in the system. They are **not** the interval during which a claim was true in the world. Conflating them is the classic error. |

So the answer to "does the core semantics already exist in a standard" is **half yes**:

- **Adopt**: PROV-O for the provenance spine. It is frozen, small, W3C-Recommendation-grade, and
  already the recommendation in [22 §4.3](22-agentic-web-iri.md).
- **Mint**: approval and validity. There is no standard for "a named agent accepted this assertion at
  time T under policy P", and no standard for "this triple was true from A to B". The nearest things
  that *exist* are:
  - **ActivityStreams 2.0** `Accept` / `TentativeAccept` / `Reject` (W3C Recommendation, 2017-05-23):
    literally "the actor accepts the object", with actor, object and time. It is a social-feed activity
    vocabulary, and importing it to model graph approval means carrying a feed ontology into a
    provenance layer. Usable as a *shape*, not as a dependency.
  - **VC Data Model 2.0** (Recommendation, 2025-05-15): the right container if an approval must be
    verifiable by a third party — an issuer signs a credential attesting the decision. Heavier, and it
    only pays off when approvals leave the installation.
  - **OWL-Time** (Recommendation, 2017-10-19; a second edition is a Candidate Recommendation Draft,
    2022-11-15) describes intervals (`time:ProperInterval`, `time:hasBeginning`) but does not attach
    them to statements.

This is a useful result for the product: **the part of the model that no standard supplies is exactly
the part that distinguishes this service.** Assertion-with-approval-and-validity is the differentiator,
so it belongs in the service's own namespace and its own spec — not hidden behind a borrowed
vocabulary that would be, at best, a near-fit.

Practical consequence: the service needs roughly a dozen terms of its own (`:assertedBy`, `:approvedBy`,
`:approvalPolicy`, `:validFrom`, `:validTo`, `:supersedes`, `:retractedBy`, `:confidence`, …) and
reuses PROV-O for the rest. Its own vocabulary is API, so it is versioned like API, not like a
vocabulary.

### 1.4 What each upper/cross-domain vocabulary is *for*, in one line each

Because "upper ontology" is used for four different jobs:

- **BFO / ISO 21838-2** — a philosophical upper level that makes OBO ontologies mutually consistent.
  Its value is *within* a family that agreed to it. For a generic service it is a dependency with no
  payoff at the level-1/level-2 ceiling established in [03 §6.1](03-ontology-in-practice.md).
- **GIST** — an enterprise-modelling upper ontology with a deliberately small term count, plus
  migration tooling between majors. Useful if an installer is already a gist shop; shipping it would
  pick a side in a modelling argument the service has no business having.
- **schema.org** — a *display* vocabulary for the open web. It is RDFS-shaped, has no axioms worth
  reasoning over, and its maintainers describe it as "simply a site where we document the schemas that
  several major search engines will support". Consume it as names, never as constraints.
- **SKOS** — the cheapest useful thing in the stack: labels, synonyms, hierarchy, `exactMatch`. It is
  what a generic service should *shape* an installer's vocabulary like when the installer has only a
  term list.
- **DCAT 3** — the one vocabulary here that is *infrastructure* rather than domain: it can describe a
  distribution with a media type, a byte size, a checksum (`spdx:checksum`) and a version chain
  (`dcat:version`, `dcat:previousVersion`, `dcat:hasCurrentVersion`). That makes it the natural
  serialisation for a pack manifest (§8).
- **DCMI Terms** — 98 generic properties, frozen since 2012, of which a handful (`dcterms:creator`,
  `dcterms:license`, `dcterms:hasVersion`, `dcterms:provenance`, `dcterms:dateAccepted`) are genuinely
  useful and the rest are noise.
- **SOSA/SSN** — the correct vocabulary *if* the corpus is sensor observations. That is an installer
  decision, not a service default.

None of these is a "core service vocabulary". They are all either domain-specific, philosophical, or
display-oriented.

---

## 2. Registries and resolution: which are machine-consumable, and what they actually are

### 2.1 The registry inventory

| Registry | What it indexes | Machine API? | Auth | Licence / terms | Runtime-usable? |
|---|---|---|---|---|---|
| **LOV** (Linked Open Vocabularies) | **924 vocabularies** with prefix, namespace, versions, tags, incoming-link counts | **Yes** — `/dataset/api/v2/vocabulary/list` (367 KB JSON), `/search`, `/term/autocompleteLabels` | None | **CC BY 4.0** for code and data; hosted by OEG, UPM | Yes, as a *catalogue*; it does not mirror every document |
| **OBO Foundry registry** | 269 ontologies with licence, PURL, products, dependencies | **Yes** — `obofoundry.org/registry/ontologies.jsonld` | None | Per-ontology (see §1.1) | Yes, and it is the best-designed one |
| **EBI OLS4** | 296 ontologies, daily reload, per-term search | **Yes** — `ebi.ac.uk/ols4/api/ontologies` | **None** | Mixed; records `fileHash` per ontology | Yes, the most usable general API |
| **BioPortal** | A large ontology catalogue with mappings and annotations | Yes, REST (`totalElements` not retrievable without a key) | **API key required** (`401` without) | Per-ontology, plus BioPortal terms | No: an account is a runtime dependency |
| **prefix.cc** | Prefix → namespace shorthand | Historically a JSON API | None | — | **Not reliably reachable** (§2.2) |
| **`w3id.org`** | Permanent redirects for namespaces | Redirects only; "it redirects, it does not host files" | None | CC0-style community service | Yes, but it is a *redirect*, not a registry |
| **schema.org releases** | The vocabulary's own version list | Yes: `/version/<v>/schemaorg-current-https.{ttl,jsonld}` | None | CC BY-SA 3.0 | Yes, and it is the one host with clean versioned URLs |
| **Wikidata** | Entities and properties, not vocabulary documents | Yes (SPARQL, API) | None | CC0 | Different job entirely |
| **BARTOC / FAIRsharing** | Human catalogues of thesauri / standards | No practical API for this purpose | — | — | No |

Three observations that matter for design:

1. **Only LOV and OBO are registries in the sense that helps**: they tell you a vocabulary exists, what
   its namespace is, and (for OBO) where its bytes live and under what licence. Neither guarantees
   byte stability.
2. **The registries do not mirror the documents.** LOV says "this vocabulary is at this namespace";
   fetching it is still a separate network operation against the publisher's host. So a registry does
   not solve availability — it only solves discovery.
3. **The API path itself is not stable.** The long-documented LOV path `/dataset/lov/api/v2/…` now
   returns 404; the working path is `/dataset/api/v2/…` (verified 2026-12-12). A service that hard-codes
   a registry path inherits exactly the failure mode it was trying to avoid.

### 2.2 Empirical: what the namespace hosts actually do (probed 2026-12-12)

This is the part that turns "content negotiation" from a slogan into a budget. Every row was fetched
with `Accept: text/turtle, application/rdf+xml;q=0.9, */*;q=0.1`.

| Namespace IRI | Result | What it means |
|---|---|---|
| `https://www.w3.org/ns/prov-o` | 301 → **200 `text/turtle`** | Works, one hop. |
| `https://www.w3.org/ns/sosa/` | **200 `text/turtle`** | Works, no redirect. |
| `https://www.w3.org/ns/dcat` | **200 `text/turtle`** | Works. |
| `https://www.w3.org/ns/shacl` | 301 → 200 `text/turtle` | Works. |
| `https://www.w3.org/ns/org` | **200 `text/turtle`** | Works. |
| `http://www.w3.org/2004/02/skos/core` | 301 → **303** → `TR/skos-reference/skos.rdf` → 301 | **Four hops** to reach the graph. |
| `http://xmlns.com/foaf/0.1/` | 302 → 200 **`application/rdf+xml`** | Serves RDF/XML regardless of preference. |
| `https://w3id.org/semanticarts/ontology/gistCore` | **303** → 200 `text/turtle` | Textbook behaviour; versioned siblings exist (`gistCore13.0.0`). |
| `http://purl.org/dc/terms/` | 302 → 307 → 302 → **`text/html`** | The canonical namespace does **not** yield the machine document; you must know the `.ttl` URL. |
| `http://purl.obolibrary.org/obo/bfo.owl` | 302 → **raw.githubusercontent.com**, `text/plain` | The "authoritative" OBO URL is a redirect to a Git tag on GitHub, served with the wrong media type. |
| `https://schema.org/` (any `Accept`) | **200 `text/html`** | schema.org does **no** RDF content negotiation at all. |
| `https://schema.org/Person` (any `Accept`) | **200 `text/html`** | Same: the term page is HTML, not the term's RDF. |
| `http://vocab.deri.ie/void` | **TCP timeout after 12 s** (DNS resolves to 140.203.155.206) | **A dead namespace host that still resolves.** The worst case: no fast failure. |

Two conclusions:

- **Content negotiation is a courtesy, not a contract.** Across thirteen probes of twelve namespaces,
  three ignore it outright (schema.org twice, and DCMI's redirect chain ends at HTML), one needs four
  redirects, one returns RDF/XML, one serves `text/plain` from a code host, and one is a black hole. A
  resolver has to handle
  all of that, which is the argument for doing resolution once, offline, with a human looking at the
  result — not per query.
- **The "authoritative document" is often a redirect to a mutable host.** OBO → GitHub is the clearest
  case: the vocabulary's authority is an institution, but the bytes come from a tag on a commercial
  code host. That is a supply-chain fact, not a criticism.

### 2.3 Which hosts let you pin by URL

Only some do:

| Host | Versioned URL by pattern | Example verified |
|---|---|---|
| schema.org | Yes: `/version/<major.minor>/schemaorg-current-https.{ttl,jsonld}` | `/version/29.4/…` and `/version/30.1/…` both 200, with distinct byte lengths |
| gist | Yes: version appended to the term (`gistCore13.0.0`) | Documented on the gist page |
| OBO | Yes, by ontology release IRI, not by the `bfo.owl` alias | The alias resolves to a pinned Git tag today; not guaranteed |
| W3C `/ns/*` | **No** — the namespace always serves the current version | `w3.org/ns/prov-o` is fine only because PROV-O is frozen |
| LOV / OLS / BioPortal | Catalogue-level version metadata, not byte-level URLs | — |

So pinning by URL is possible for the living vocabularies that matter (schema.org, gist, OBO), and
unnecessary for the frozen ones. That is a luckier result than it first appears.

---

## 3. Runtime resolution mechanics, concretely

### 3.1 Caching validators cannot be trusted as identity

schema.org returns the **same ETag** (`"QyCvUQ"`) for `schemaorg-current-https.jsonld` at v29.4 and
v30.1, and for the Turtle and JSON-LD serialisations of the same release (verified 2026-12-12). An ETag
that is identical across different content is not a content identity. The only safe check is
**hash the bytes you received**.

This is not a schema.org-specific complaint; it is the general rule from OCI, which gets it right: a
descriptor's `digest` "acts as a content identifier … If the digest can be communicated in a secure
manner, one can verify content from an insecure source by recalculating the digest independently"
([OCI Image Spec v1.1.1, descriptor.md](https://github.com/opencontainers/image-spec/blob/v1.1.1/descriptor.md),
2025-03-03). HTTP caching validators (RFC 9111, June 2022) are an optimisation; digests are the identity.

### 3.2 Air-gapped install: the mechanism already exists and is specified

The service's host has no network at install. If an installer's ontology contains
`owl:imports <http://example.org/other>`, a naive parser will try to fetch it and hang or fail.

OWL 2 solved this in 2012, and the text is worth quoting because it is the pack design:

> "The IRIs identifying the ontology documents of the directly imported ontologies can be redirected …
> For example, in order to access the above mentioned ontology document from a local cache, the IRI
> `<http://www.example.com/my/2.0>` might be redirected to
> `<file:///usr/local/ontologies/imported.v20.owl>`. Note that this can be done without changing the
> ontology document of the importing ontology."
> — [OWL 2 Structural Specification §3.4](https://www.w3.org/TR/owl2-syntax/), Recommendation,
> 2012-12-11

And §3.2 is equally permissive about what an "ontology document" even is:

> "OWL 2 tools … are free to devise other types of ontology documents — that is, to introduce other
> ways of physically storing ontologies."

So: **an import map is not a workaround, it is the standard's own caching mechanism.** The pack carries
the map; the parser never touches the network; the installer's ontology is unmodified. This is the
single most useful finding in the report for #6.

The same applies to JSON-LD. JSON-LD 1.1 (§4.10 Loading Documents, §11 Security Considerations) defines
a `documentLoader` hook precisely so that "loading remote documents can be problematic" can be handled
by the host, and recommends caching remote contexts. A service that parses JSON-LD without supplying a
pack-backed `documentLoader` is a fetch proxy by accident.

### 3.3 What happens when a host vanishes

Three distinct failure modes, all observed:

1. **Fast failure** — NXDOMAIN. Easy: parse error, report the missing import.
2. **Slow failure** — `vocab.deri.ie` still resolves and times out. A resolver with no wall-clock cap
   hangs the install. (12 s connect timeout observed; the default is often 75 s.)
3. **Silent substitution** — the domain lapses and a new owner serves different definitions for the
   same IRIs. Nothing in HTTP signals this. This is namespace hijacking, and the harm is that every
   consumer that dereferences inherits the new meaning
   ([22 §5.1](22-agentic-web-iri.md); [W3C wiki, NamespaceHijacking](https://www.w3.org/wiki/NamespaceHijacking)).

The mitigation for (3) is not a better fetcher; it is a **recorded digest and origin** at pin time. A
pinned snapshot is immune to substitution *by construction*: you verified the bytes once and kept them.

### 3.4 What "runtime resolution" would have to look like if it were allowed

Not recommended, but for completeness, an opt-in resolver needs:

- HTTPS only; the SSRF policy in [22 §5.2](22-agentic-web-iri.md) (resolve, validate, pin the address,
  cap redirects and bytes, no credentials);
- an allowlist of hosts, not a blocklist — because the vocabulary ecosystem is finite and known;
- a `documentLoader`/import map that consults the pack **first** and the network only for names
  explicitly marked "resolvable";
- a digest recorded for whatever comes back, and the fetch logged as a *provenance event* on the
  resulting graph (`prov:wasGeneratedBy` an activity whose agent is the operator);
- a hard refusal to resolve during a query. Resolution is an ingest-side or admin-side operation.

The last bullet is the important one: **an ontology service does not need to resolve IRIs in order to
store them.** `https://schema.org/Person` is a valid subject whether or not anyone ever fetches it.

---

## 4. The security surface

### 4.1 A fetched vocabulary is SSRF plus supply chain plus semantic poison

Three separate attacks, often discussed as one:

| Attack | Vector | Precondition | Mitigation |
|---|---|---|---|
| **SSRF** | Any dereference of an IRI the installer or corpus supplied | Service has network egress | [22 §5.2](22-agentic-web-iri.md) policy: scheme, address, redirect, size, time, content-type, no credentials |
| **Supply-chain substitution** | The host serves different bytes later, or a redirect target changes | Trust in the host, no digest | Pin the digest; ship the bytes; record origin |
| **Semantic poisoning** | `rdfs:label` / `skos:definition` / `rdfs:comment` used as instructions, or a poisoned term redirecting inference | Service renders vocabulary text into prompts or tool descriptions | Labels are data, never instructions ([22 §5.3](22-agentic-web-iri.md); Oracle Poisoning, arXiv:2605.09822, 2026) |

The fetch vectors are more numerous than "the namespace IRI":

- `owl:imports` — transitive import closure (OWL 2 §3.4/§3.6). One malicious import in an installer's
  ontology is a fetch.
- JSON-LD remote `@context` and `@import` — a fetch per document, with the schema.org context being the
  canonical example.
- SHACL shapes that import or reference a shapes graph; SHACL 1.2 turns import collisions into a
  well-formedness error, which at least surfaces them.
- **SPARQL `SERVICE`** — federated query dereferences an arbitrary endpoint. If the service exposes
  SPARQL at all, `SERVICE` must be disabled and `FROM`/`FROM NAMED` restricted to known graph IRIs.
  This is a one-line config that is easy to forget and is a complete SSRF bypass.

### 4.2 What verification has to look like

Five levels, cheapest first. The service needs the first two; the rest are for when vocabularies are
distributed to third parties.

1. **Digest of the bytes.** SHA-256 over the exact document, recorded in the manifest alongside the
   size. This is OCI's model (`digest` + `size`, "verified against this digest when consumed via
   untrusted sources"), npm's (`integrity`: SRI `sha512`), Go's (`go.sum` `h1:`), Nix's (`narHash`).
2. **Origin record.** The URL fetched, the HTTP status chain, the date, the media type *as served*, and
   the licence as stated by the publisher. A digest without an origin cannot be re-audited.
3. **Publisher signature** (optional) — cosign/Sigstore over the manifest, or an OCI referrer
   attestation. Worth it only when a pack crosses organisational boundaries.
4. **Transparency log** (optional) — the property Go's checksum database gives you: a published
   version cannot be silently rewritten, because the rewrite would be visible in a Merkle tree. The
   vocabulary ecosystem has **no equivalent**, which is why (1) matters more here than in software
   packaging.
5. **Update security** (only if the service ever auto-updates a pack) — TUF (spec v1.0.37, 2026-10-08)
   is the standard answer to "how do I refresh safely when the repository may be compromised":
   threshold signatures, expiry, and rollback protection. Overkill for a manual `pack update` command,
   and the honest reason to skip it.

**Licence is part of verification.** OBO Foundry principle 1 permits redistribution only if the
ontology is unaltered: it must be usable "without any constraint other than (a) its origin must be
acknowledged and (b) it is not to be altered and subsequently redistributed in altered form under the
original name or with the same identifiers". gist adds the same condition explicitly: gist concepts
must stay in the gist namespace and consumers must not define their own terms there. schema.org is
CC BY-SA 3.0, so a redistributed *adaptation* inherits ShareAlike.

The design rule that follows is unusually clean: **pinned vocabularies are stored byte-verbatim, and
every local addition goes in the service's or the installer's own namespace.** Never patch a pinned
term. This is also the rule that keeps a pack's digest meaningful.

---

## 5. Obsolescence versus staleness

Two different failures, and only one of them is dangerous:

- **Stale** — your copy no longer matches the publisher's current document. A pinned schema.org 30.1 in
  December 2027 is stale. Consequence: missing terms, so extraction cannot use a new type. The data you
  already have remains internally consistent.
- **Obsolete** — the term set no longer describes the world (a deprecated type, a merged concept).
  Consequence: modelling debt, addressed by a deliberate migration.

Resolving at runtime converts the first into a third thing: **inconsistent** — the terms in the store
came from one release, the terms in the prompt and the validator came from another, and nothing records
which. That is strictly worse than stale, because staleness is measurable and inconsistency is not.

The numbers make the trade concrete. schema.org shipped **seven releases** between 2025-03-24 and
2026-09-16 (29.0, 29.1, 29.2, 29.3, 29.4, 30.0, 30.1 — [releases](https://schema.org/docs/releases.html)).
Roughly four a year. If an installation ingests in January against `latest` and re-validates in July
against `latest`, it has silently validated two different schemas. If it pins 30.1 and re-validates in
July against the *same bytes*, every difference is a real difference.

What that implies for the model — and this is a requirement, not a preference:

- **Every assertion carries the vocabulary snapshot it was ingested against.** [03 §3.3](03-ontology-in-practice.md)
  already reached this: "every assertion needs a schema version stamp if you ever intend to
  re-validate. Nothing in RDF/OWL/LPG gives you this for free." A pack gives it a name: the snapshot
  digest.
- **The snapshot is graph-scoped, not service-scoped.** Named graphs already carry no semantics by
  design ([20 §3](20-rdf-stack.md)), so "which pack produced this graph" is a metadata triple, not a
  protocol feature.
- **Upgrading a vocabulary is a migration with a diff**, not a refresh. gist's 14.0.0 release shipped
  migration scripts and documentation for exactly this reason, and it is a small upper ontology.

---

## 6. The lockfile pattern, and how much of it transfers

### 6.1 What four ecosystems actually do

| Ecosystem | Lock artefact | Identity | Registry role | Offline story | Transferable? |
|---|---|---|---|---|---|
| **npm** | `package-lock.json`, `lockfileVersion: 3` | `integrity`: SRI `sha512` per package | npm registry; provenance attestations via Sigstore | `npm ci`, cache, vendored `node_modules` | Yes: the `name@version` + sha512 + resolved URL triple |
| **Go** | `go.sum` | `h1:` SHA-256 over a canonical file list | Module proxy **plus a checksum database** (transparency log) | `go mod vendor`, `GOPROXY=off` | Yes, and the transparency log is the part vocabulary lacks |
| **OCI** | image **manifest** referenced by `@sha256:…` | digest of the manifest; each layer a descriptor with digest+size | Registry; tags are mutable, digests are not | `docker save` / `skopeo copy` / `oras` to a tar | **Yes — this is the closest fit for a pack** |
| **Nix** | `flake.lock` (format v7) | `locked.rev` + `narHash` (SHA-256 SRI of the NAR) | Git hosts, binary caches | `nix copy`, local store | Yes: "locked attributes are considered *final*" |

The Nix manual states the property that matters in one sentence: `narHash` "specifies the expected
contents of the tree in the Nix store", and "the attributes in `locked` are considered 'final'"
([nix flake reference](https://nix.dev/manual/nix/latest/command-ref/new-cli/nix3-flake)). That is what
a vocabulary lock needs to be: final, content-derived, and sufficient to reconstruct the thing without
asking the network.

### 6.2 What does not transfer

- **No registry to point at.** npm has one registry; Go has one proxy and one sumdb; OCI has registries.
  Vocabularies live on 900+ independent hosts, many of which are one academic's server (see
  `vocab.deri.ie`). There is no "vocabulary registry" with availability guarantees, so a lock's
  "resolved" URL is a best-effort note, not a guarantee.
- **No transparency log.** Nothing publishes an append-only record of what a vocabulary URL served on a
  given date. So a publisher *can* rewrite history, and the only defence is your own recorded digest.
- **Version numbers are inconsistent.** schema.org uses `V30.1` and a URL path; gist appends the version
  to the term IRI; OBO uses release IRIs per ontology; some vocabularies have no version at all and
  their namespace IRI is the only identifier. A pack manifest must therefore record *both* the
  publisher's version string (whatever it is) and the digest, and treat the digest as authoritative.

### 6.3 The honest answer

Yes, the answer is "vendor a pinned snapshot, verify by hash, and offer an update command", with runtime
resolution as opt-in. But say it precisely, because three things are often bundled:

1. **Pin the bytes, not the URL.** The URL is a provenance note. The digest is the identity.
2. **Pin at pack-build time, on a machine with network, by a person who can read the licence.** Not at
   install, not at query.
3. **Update is an explicit command that produces a diff and a new snapshot**, never a background
   refresh. A refresh that changes terms under existing data is a silent schema migration, and §5 is
   the argument for why that is the worst outcome available.

---

## 7. Pack format: the deferred #6 Q2

### 7.1 The claim

**A pack is a manifest of pinned references plus verbatim local bytes.** It is not a directory of
Turtle, and it is not an ontology. It is a lockfile with payloads.

The reasoning is forced by four independent constraints, which is why the conclusion is safe:

1. **OWL requires an import map** to work offline at all (§3.2), so the pack must carry
   `remote IRI → local file` — i.e. a manifest.
2. **Digests are the only identity** that survives host substitution (§4.2), so the manifest must carry
   digest + size per file.
3. **Licences forbid altering pinned vocabularies under their original IRIs** (§4.2), so payloads are
   byte-verbatim blobs, not "cleaned up" copies.
4. **OCI already models exactly this** — a manifest of descriptors, each with media type, digest and
   size, verified on consumption — so the container has a native place to put it.

### 7.2 The shape

A pack is one JSON document plus a content-addressed blob directory:

```json
{
  "pack": "acme-ssdlc",
  "packVersion": "2",
  "created": "2026-12-12T09:14:00Z",
  "serviceVocabulary": { "version": "1.0.0", "digest": "sha256:…" },
  "entries": [
    {
      "role": "schema",
      "iri": "https://schema.org/version/30.1/schemaorg-current-https.ttl",
      "namespace": "https://schema.org/",
      "publisherVersion": "30.1",
      "mediaType": "text/turtle",
      "digest": "sha256:…",
      "size": 1088235,
      "fetchedAt": "2026-12-12T09:10:02Z",
      "httpChain": ["200"],
      "license": { "id": "CC-BY-SA-3.0", "url": "https://schema.org/docs/terms.html" },
      "file": "blobs/sha256/…"
    },
    {
      "role": "shapes",
      "iri": "https://acme.example/onto/shapes.ttl",
      "mediaType": "text/turtle",
      "digest": "sha256:…",
      "size": 4211,
      "license": { "id": "proprietary-local" }
    }
  ],
  "importMap": {
    "http://purl.obolibrary.org/obo/bfo.owl": "blobs/sha256/…",
    "https://schema.org/": "blobs/sha256/…"
  },
  "refusals": [
    { "iri": "http://vocab.deri.ie/void", "reason": "unreachable at pin time (2026-12-12)" }
  ]
}
```

Points that are deliberate, not decoration:

- `namespace` is separate from `iri`: the resolution key (namespace) and the document you fetched
  (iri) are different things, and conflating them is how you get a pack that resolves one release but
  labels itself another.
- `refusals` is part of the artefact. A pack that silently drops an import is worse than one that
  records that it could not get it.
- `role` distinguishes what the file is *for* (`schema`, `shapes`, `labels`, `context`) because the same
  bytes can serve two roles and the validator needs to know which.
- No `latest`. A pack with a floating reference is not a pack.

### 7.3 Inside a container image

The pack maps to OCI with almost no impedance:

- Each payload is a **layer** (or a blob in an OCI artifact), referenced by a descriptor with
  `mediaType`, `digest`, `size`. OCI's rule — "retrieved content SHOULD be verified against this digest
  when consumed via untrusted sources" — is exactly the verification the pack needs.
- The manifest JSON is the **config blob** of an OCI artifact (`artifactType` set,
  `application/vnd.oci.empty.v1+json` config if there is no config), or a layer with its own media type.
  Either is legal; the artifact form is cleaner because the pack is not a runnable image.
- Pack identity is a **manifest digest** (`registry/pack@sha256:…`), so `docker pull`-style distribution
  gives content addressing for free, and `skopeo copy` / `docker save` gives the air-gap story.
- Custom metadata goes in **annotations** under a namespaced key (`dev.graphrag.pack.version`), never in
  `org.opencontainers.*`, which the OCI spec reserves.

Three deployment shapes, and the differences are real:

| Shape | How the pack arrives | Consequence |
|---|---|---|
| **Baked into the service image** | Pack layers are additional layers under the app's filesystem | Simplest; every vocabulary update needs a new service image; `FROM scratch` still works |
| **Separate OCI artefact, mounted** | `pack@sha256:…` pulled at deploy, mounted read-only at `/pack` | Vocabulary lifecycle decoupled from binary lifecycle — the right default |
| **Initramfs / microVM volume** | Pack files are copied into the initramfs or a volume at build time | Matches [#16](16-microvm-spike.md); no registry client in the guest, which is the point of the no-base-image shape |

For the base-image-less microVM specifically: the guest has no package manager, no shell, and no
registry client, so **the pack must be materialised before boot** — into the initramfs or onto the
volume. That makes "pin a snapshot" not merely preferable but structurally necessary: there is nothing
in the guest that *could* resolve a vocabulary at runtime.

### 7.4 What the pack is not

- **Not a directory of Turtle.** A directory has no digests, no provenance, no refusals, and no way to
  tell a fetched document from a hand-edited one.
- **Not an ontology.** It contains ontologies; it is not one. It has no terms of its own.
- **Not a merge.** Two packs are two snapshots. If a corpus needs schema.org 29.4 and 30.1, that is two
  graphs and two stamps, not a union.
- **Not a validator.** Shapes are an entry with `role: "shapes"`; whether they run is #6's policy.

---

## 8. Agentic-web resources: plainly, there is nothing

The ticket asks whether equivalent agentic-web resources exist to consume. Having checked the current
inventory, the answer is no, and the reasons are specific:

| Artefact | What it actually contains | Why it is not a vocabulary source |
|---|---|---|
| **A2A Agent Card** (`/.well-known/agent-card.json`, v1.0.0, 2026-03-12) | Name, description, skills, endpoint, `securitySchemes` | Describes *what an agent can do*, in free text. No term set, no IRIs for meanings. |
| **MCP registry** (`server.json`) | Name, ≤100-char description, version, packages/remotes | Package metadata; "hosts metadata about packages, not the package code or binaries" ([17 §1](17-distribution-install.md)). No semantic layer. |
| **ARD / `ai-catalog.json` → `ard.json`** (v0.91, 2026-08-26, status **Proposal**, Apache 2.0) | JSON-LD entries for agents, MCP servers, skills, APIs, nested catalogues, at `/.well-known/ard.json` | Catalogues *capabilities*. Its own design principle 3.4 keeps "the vocabulary open at the edges" — it lets a publisher add terms and tells consumers to "process the terms it recognizes and preserve the others". That is the opposite of supplying a vocabulary. |
| **Google Cloud Agent Registry** (2026) | Six resource types (Agent, McpServer, Endpoint, …) | Capability governance. One vendor's secondary write-up puts it well: "What it records is the capability. What your data actually means is a different layer, and no registry reaches it." |
| **`llms.txt`** | Markdown index for crawlers | A proposal, not a standard; nothing in MCP or A2A reads it ([22 §6.2](22-agentic-web-iri.md)). |
| **Agentic commerce protocols (ACP / AP2 / UCP, 2025–2026)** | Product feeds, payment mandates, checkout flows | They *consume* schema.org `Product`; they do not publish a vocabulary for anything but commerce. |

ARD deserves one extra sentence because it is the newest and the most likely to be mistaken for the
thing: **it is a discovery format for capabilities, and it was renamed mid-2026** (the well-known path
moved from `/.well-known/ai-catalog.json` to `/.well-known/ard.json` in v0.91, and the spec says a
resource that remains only at the old path "may not be found"). A layer that changes its own entry point
inside three months is not a stable source for term definitions, and it does not claim to be.

The honest summary: **the agentic web standardised how to find an agent and how to call it. It did not
standardise what anything means, and nothing in it publishes vocabularies.** That gap is precisely the
gap this service occupies — which is a strategic point, not a complaint.

---

## 9. Where the evidence is thin

1. **No measurement of "stale vocabulary" harm.** The argument in §5 is a consistency argument, not an
   experiment. Nobody has measured extraction quality against a pinned vs floating schema.org over a
   year. The asymmetry (stale is measurable, inconsistent is not) is the defensible part.
2. **No published digest history for any vocabulary.** I found no vocabulary host that publishes
   checksums or a transparency log (schema.org publishes neither; OBO relies on Git tags; LOV records
   metadata, not bytes). The "verify by hash" recommendation therefore has to be *self-supplied*, which
   is a real cost: the first pin is trust-on-first-use.
3. **Licence statements are publisher claims.** schema.org says CC BY-SA 3.0; OBO says CC BY 3.0+ or
   CC0; gist says CC BY 4.0 with a namespace condition. I did not obtain legal advice, and the pack
   design (§7) is chosen partly to keep the question simple (verbatim redistribution).
4. **OBO's 47 undeclared licences** (17% of 269) mean a general "consume OBO" story is impossible
   without per-ontology checking. That is a fact about the registry, verified 2026-12-12, not a guess.
5. **ARD is a Proposal, not a standard,** and its adoption is unmeasured. Secondary sources give
   "~0% of sites publish one"; that figure is not auditable.
6. **The "no vocabulary in the agentic web" conclusion is a negative claim** and therefore time-bound.
   It holds for December 2026. If a vocabulary registry with content digests appears, §8 changes.

---

## 10. Decision inputs for #6

### 10.1 What ships

1. **The service's own vocabulary** — approximately 12–20 terms in the service's namespace covering
   assertion, actor, approval, validity, retraction, confidence and snapshot. This is API, versioned
   like API. Justified by §1.3: no standard covers approval or business validity, so these cannot be
   borrowed.
2. **A frozen-term label table** — IRIs and English labels for the ~60 terms the service actually emits
   or interprets, drawn from RDF, RDFS, OWL, SKOS, SHACL, PROV-O, DCMI Terms and `xsd`. Not the
   documents; the terms. Justified by §1.2: these have not changed since 2009–2017 and cannot go stale.
3. **Nothing else.** No schema.org, no gist, no BFO, no OBO ontology, no domain vocabulary, no prefix
   map. The owner's instruction is satisfiable *exactly*, and this is where it bites.

A useful test for "is it allowed to ship": *has the document changed in ten years?* If no, ship the
terms it defines. If yes, it is an installer input.

### 10.2 What resolves

4. **Nothing at query time.** No tool, no SPARQL `SERVICE`, no lazy import, no remote `@context`. The
   guest has no network anyway (§7.3), so this is consistency rather than policy.
5. **Nothing at install time by default.** Install is `pack open` → verify digests → load. If the pack
   is absent or a digest fails, install fails loudly with the manifest's `refusals` list.
6. **Fetching happens in one place: a `pack build` command** run by the operator on a networked machine.
   It takes a list of IRIs (or an installer's ontology with `owl:imports`), applies the §4.1 policy,
   records digest/origin/licence/chain, writes the manifest, and prints the refusals. This is the only
   component that is an HTTP client, and it is not in the serving path.
7. **A `pack update` command** produces a diff (terms added, terms removed, terms re-typed) and a new
   snapshot. It never edits in place and never runs automatically.

### 10.3 What pins

8. **The pack manifest is the unit of pinning**: pack digest → entries → each entry's digest + size +
   origin + licence + publisher version. Pin the bytes; treat the URL as provenance.
9. **Every ingested graph records the pack digest it was ingested under**, in the graph's metadata, and
   every answer that cites a term carries the snapshot identity. This is the #6 requirement that
   follows from §5, and it is the same rule [22 §8.1](22-agentic-web-iri.md) already sets for answers
   ("carry the identity of the source, not just the entity").
10. **Pinned payloads are byte-verbatim.** Local additions go in the service's or installer's namespace.
    Never patch a pinned term (§4.2 — OBO and gist both forbid it under the original IRIs).
11. **Re-validation after a pack update is explicit and produces a report**, keyed by the old and new
    digests. A silent re-validation against a moved target is the failure this whole design exists to
    prevent.

### 10.4 What is refused

12. **Refuse to resolve at query time, ever.** Including `owl:imports`, JSON-LD remote contexts, SHACL
    imports and SPARQL `SERVICE`. `SERVICE` in particular must be disabled at the parser/engine level,
    not merely documented as discouraged.
13. **Refuse a pack entry with no digest, or with a digest that does not match its bytes.** No
    exceptions, no "trust on first use at install" — TOFU happens once, at `pack build`, by a human.
14. **Refuse to ship a vocabulary whose licence forbids verbatim redistribution or is undeclared.**
    That excludes 47 of 269 OBO ontologies and at least one GPL-3.0 ontology from any *bundled* pack,
    though an installer may still build a private pack for their own use.
15. **Refuse a floating reference** (`latest`, a branch, an unversioned mutable URL) as a pack entry.
    schema.org's `/version/<v>/` URLs are acceptable; `https://schema.org/` is not.
16. **Refuse to treat any vocabulary literal as an instruction.** Labels, comments and definitions are
    data; they never enter `server/discover.instructions` or a tool description
    ([22 §5.3](22-agentic-web-iri.md)).

### 10.5 Open sub-questions this leaves for #6

- Whether the pack manifest is JSON (as sketched) or DCAT 3 (`dcat:Distribution` + `spdx:checksum` +
  `dcat:version`). DCAT is the standard-blessed form and costs a few more triples; JSON is easier to
  diff. **Recommendation: JSON as the source of truth, with a DCAT export**, so the pack is
  describable to any catalogue without being *dependent* on an RDF serialisation to boot.
- Whether the service ships a default pack at all. **Recommendation: no.** An empty pack plus a
  `pack build` recipe is more honest than a starter vocabulary that will be six months old at first
  release, and it makes the "bring your own schema" contract literal.

---

## Sources

All URLs accessed 2026-12-12 unless a publication date is given. Status labels are the document's own.

**Vocabularies and their publication**

- schema.org, *Releases* (V30.1 2026-09-16; 77 releases; dates extracted from the page) —
  https://schema.org/docs/releases.html
- schema.org, *Terms of Service* (CC BY-SA 3.0) — https://schema.org/docs/terms.html
- schema.org, *FAQ* — https://schema.org/docs/faq.html
- schema.org dumps: `/version/latest/schemaorg-current-https.ttl` (1,088,235 B) and
  `.jsonld` (1,521,575 B), fetched 2026-12-12; no `owl:Ontology` or `owl:versionIRI` triple in the graph
- W3C, *RDF Schema 1.1*, Recommendation, 2014-02-25 — https://www.w3.org/TR/rdf-schema/
- W3C, *OWL 2 Structural Specification and Functional-Style Syntax*, Recommendation, 2012-12-11 —
  §3.2 Ontology Documents, §3.4 Imports — https://www.w3.org/TR/owl2-syntax/
- W3C, *SKOS Reference*, Recommendation, 2009-08-18 — https://www.w3.org/TR/skos-reference/
- W3C, *SHACL*, Recommendation, 2017-07-20 — https://www.w3.org/TR/shacl/
- W3C, *PROV-O*, Recommendation, 2013-04-30 — https://www.w3.org/TR/prov-o/
- W3C, *PROV-DM*, Recommendation, 2013-04-30 — https://www.w3.org/TR/prov-dm/
- W3C, *DCAT 3*, Recommendation, 2024-08-22 (adds `spdx:checksum`, `dcat:version`,
  `dcat:previousVersion`, `dcat:hasCurrentVersion`) — https://www.w3.org/TR/vocab-dcat-3/
- DCMI, *Metadata Terms*, graph modified 2012-06-14, 98 terms —
  https://www.dublincore.org/specifications/dublin-core/dcmi-terms/ and `dublin_core_terms.ttl`
- W3C, *Semantic Sensor Network Ontology* (SOSA/SSN), Recommendation, 2017-10-19 —
  https://www.w3.org/TR/vocab-ssn/
- W3C, *Time Ontology in OWL*, Recommendation, 2017-10-19; 2nd ed. Candidate Recommendation Draft,
  2022-11-15 — https://www.w3.org/TR/2017/REC-owl-time-20171019/ ; https://www.w3.org/TR/owl-time/
- W3C, *ActivityStreams 2.0 Vocabulary*, Recommendation, 2017-05-23 (`Accept`, `TentativeAccept`,
  `Reject`) — https://www.w3.org/TR/activitystreams-vocabulary/
- W3C, *Verifiable Credentials Data Model 2.0*, Recommendation, 2025-05-15 —
  https://www.w3.org/TR/vc-data-model-2.0/
- W3C, *JSON-LD 1.1*, Recommendation, 2020-07-16 — §4.10 Loading Documents, §11 Security
  Considerations — https://www.w3.org/TR/json-ld11/
- BFO 2020, CC BY 4.0 (`README.md`), ISO/IEC 21838-2:2021 (ISO text paywalled) —
  https://github.com/BFO-ontology/BFO-2020
- Semantic Arts, *gist* 14.1.0 (14.0.0 released 2025-10-31), CC BY 4.0, namespace condition —
  https://www.semanticarts.com/gist/
- OBO Foundry, *Principle 1: Open* (CC BY 3.0+ or CC0; no altered redistribution under the original
  identifiers) — https://obofoundry.org/principles/fp-001-open.html

**Registries**

- LOV, catalogue (924 vocabularies) and API at `/dataset/api/v2/vocabulary/list`, `/search`, CC BY 4.0
  for code and data — https://lov.linkeddata.es/dataset (API path verified 2026-12-12; the older
  `/dataset/lov/api/v2/…` path returns 404)
- OBO Foundry registry, 269 ontologies, 619,101 B JSON-LD, fetched 2026-12-12 —
  https://obofoundry.org/registry/ontologies.jsonld
- EBI OLS4 API (no key; per-ontology `fileHash`, daily reload) — https://www.ebi.ac.uk/ols4/api/
- BioPortal API (401 without `apikey`) — https://data.bioontology.org/ontologies
- w3id.org — https://w3id.org/ (redirects only; "it does not host files")

**HTTP, caching and integrity**

- RFC 9111, *HTTP Caching*, June 2022 — https://www.rfc-editor.org/rfc/rfc9111
- RFC 8246, *HTTP Immutable Responses*, May 2017 — https://www.rfc-editor.org/rfc/rfc8246
- RFC 9530, *Digest Fields*, February 2024 — https://www.rfc-editor.org/rfc/rfc9530
- W3C, *Subresource Integrity*, Recommendation, 2016-06-23 — https://www.w3.org/TR/SRI/

**Lockfiles and supply chain**

- npm, `package-lock.json` (`lockfileVersion: 3`, `integrity`: SRI `sha512`) —
  https://github.com/npm/cli/blob/latest/docs/lib/content/configuring-npm/package-lock-json.md
- Go, *Modules reference* (`go.sum`, checksum database, `GOPRIVATE`/`GONOSUMDB`, `go mod vendor`,
  `go mod verify`) — https://go.dev/ref/mod
- OCI, *Image Specification* v1.1.0 (2024-02-15) and v1.1.1 (2025-03-03); `descriptor.md` digests,
  `manifest.md` `artifactType`, `annotations.md` reserved namespaces —
  https://github.com/opencontainers/image-spec
- Nix, *nix flake* reference: `flake.lock` format v7, `narHash`, "locked attributes are considered
  final" — https://nix.dev/manual/nix/latest/command-ref/new-cli/nix3-flake
- TUF specification v1.0.37 (2026-10-08) — https://theupdateframework.github.io/specification/latest/

**Agentic web**

- A2A Protocol v1.0.0 (2026-03-12) — https://a2a-protocol.org/latest/specification/
- MCP specification, revision 2026-07-28 — https://modelcontextprotocol.io/specification/2026-07-28/
- ARD specification v0.91, status Proposal, 2026-08-26, Apache 2.0; `/.well-known/ard.json`,
  principle 3.4 "JSON-LD Entries and Namespaces" — https://agenticresourcediscovery.org/spec
- Google Developers Blog, *Announcing the Agentic Resource Discovery specification* (2026-06-17) —
  https://developers.googleblog.com/announcing-the-agentic-resource-discovery-specification

**Secondary or vendor (flagged; not used as measurement)**

- "A2A Registry: Complete Guide (2026)" — registry counts and vendor comparisons, agentresourcedb.com
- "What is Google Agent Registry?" — six resource types, trybrain.com
- "The agent registry landscape in 2026" — tobira.ai
- Agentic-commerce material reusing schema.org `Product` — vendor and SEO writing, treated as
  directional only

**Internal, read and not repeated here**

- [03-ontology-in-practice.md](03-ontology-in-practice.md) — formalism ladder, why systems stop at
  SHACL, schema.org's breaking 30.0 release, the schema-version-stamp requirement
- [20-rdf-stack.md](20-rdf-stack.md) — RDF 1.1 vs 1.2 status, named graphs carry no semantics
- [22-agentic-web-iri.md](22-agentic-web-iri.md) — SSRF policy, namespace squatting, poisoning,
  discovery documents, `sameAs` discipline
- [17-distribution-install.md](17-distribution-install.md) — MCP registry is metadata-only; versioning
  and rollback
- [16-microvm-spike.md](16-microvm-spike.md) — the base-image-less guest has no shell and no package
  manager
