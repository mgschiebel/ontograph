# The "agentic web" and IRI identity: what is specified, what is marketing, and what a generic ontology service must decide

Research for ticket [#22](https://github.com/mgschiebel/graph-rag/issues/22), compiled 12 December 2026.
Read alongside [04-mcp-agent-consumption.md](04-mcp-agent-consumption.md) (MCP `2026-07-28` and its
authorization model) and [03-ontology-in-practice.md](03-ontology-in-practice.md) (IRIs, SKOS,
identifier practice). This report does not repeat their protocol detail; it covers the layer above:
who an agent is when it calls, and what identity an entity carries when it is stored.

**What "current" means here.** Every protocol claim carries the revision or publication date from the
document itself. The newest MCP revision is `2026-07-28`; A2A's latest release is `1.0.0`; W3C
Documents are cited by their status on the date shown (Recommendation, Candidate Recommendation,
Community Group Draft). Living pages are cited with an access date of 2026-12-12. Preprints are
labelled preprints; vendor blogs are labelled vendor blogs and their numbers are not treated as
measurements.

**Reading note — two questions that get conflated.** "Agent identity" in this ticket means two
different things, and the industry answers them with different machinery:

1. **The caller**: which software, on whose authority, is making this request. Answered today by
   OAuth, sometimes by DIDs or signed HTTP requests.
2. **The thing**: which entity in the graph is this row about. Answered by IRIs, and by nothing the
   agent protocols added.

No agent protocol in this report defines the second. That is the gap this ticket has to close for a
generic ontology service, because the service is the only party that can hold both identities at once.

---

## 0. Verdict up front

- **"Agentic web" is not a specification.** It is an umbrella term used by a W3C Community Group in
  its mission statement (2025-05-08), by a 2026 arXiv position paper, and by infrastructure vendors
  selling agent traffic management (Cloudflare, 2026-09-30). No SDO defines it, no protocol version
  is named after it, and no conformance clause depends on it.
- **The plumbing under the label is real.** MCP has a published revision (`2026-07-28`), A2A has a
  `1.0.0` release (2026-03-12) with IANA registrations, and the W3C identity stack has a
  Recommendation (VC 2.0, 2025-05-15) and a Candidate Recommendation (DID 1.1, 2026-03-05). ANP and
  Solid are real documents but not W3C Standards.
- **Caller identity has converged on OAuth client identity.** MCP and A2A both treat the agent as an
  OAuth client; neither accepts a DID. The IETF is consolidating that practice (WIMSE AIMS,
  `draft-ietf-wimse-aims-01`, 2026-11-02), not inventing a new agent identifier.
- **Entity identity has not moved.** RDF's rules are unchanged: absolute IRIs, codepoint equality, no
  normalization, owner says what the IRI means. The agent boom added no new IRI rules; it added new
  ways to attack dereferencing and ingestion.
- **The honest summary**: the label is marketing, the protocols are real, and the identity story that
  matters to this project — entity identity plus provenance — is still the installer's and the
  service's problem to solve, not something an agent protocol will hand over.

---

## 1. Who uses the term, and what is actually specified

### 1.1 The inventory

| Artifact | What it is | Status and date | Identity mechanism it defines | Discovery it expects |
|---|---|---|---|---|
| **MCP** | Agent-to-tool protocol | Published revision `2026-07-28`; governed under the Linux Foundation's Agentic AI Foundation (AAIF) alongside A2A ([A2A announcement, 2026-08-27](https://a2a-protocol.org/latest/blog/2026/08/27/a-new-chapter-for-a2a-joining-the-agentic-ai-foundation/)) | OAuth 2.1 resource server; client identified by OAuth `client_id`, preferably a Client ID Metadata Document URL ([Client Registration, rev 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/client-registration.md)) | JSON-RPC `server/discover`; RFC 9728 protected-resource metadata. No MCP-specific well-known URI |
| **A2A** | Agent-to-agent protocol | Latest released version `1.0.0`; v1.0 announced 2026-03-12; accepted as an AAIF Growth Stage project 2026-08-27 ([A2A specification](https://a2a-protocol.org/latest/specification/); [v1.0 post](https://a2a-protocol.org/latest/blog/2026/03/12/a2a-protocol-ships-v10-production-ready-standard-for-agent-to-agent-communication/)) | "A2A treats agents as standard enterprise applications … Identity information is handled at the protocol layer, not within A2A semantics" (§7); `securitySchemes` in the Agent Card; TLS for server identity | `/.well-known/agent-card.json`; signed Agent Card optional (JWS + RFC 8785) |
| **ANP** | Agent Network Protocol, with its own DID method | ANP `1.2` is the current published set; ANP-06 (meta-protocol) and ANP-10 (payments) are marked Draft, messaging P6 Candidate ([ANP specifications](https://agent-network-protocol.com/specs/)) | `did:wba` / native `did:web` plus a DID authentication protocol | `/.well-known/agent-descriptions` (plural), JSON-LD |
| **W3C AI Agent Protocol CG** | Community Group, not a Working Group | Launched 2025-05-08; drafts dated 2025-08-19; 295 participants; chaired by Gaowei Chang and Song Xu ([CG home](https://www.w3.org/community/agentprotocol/)) | Scope includes "agent identity models … based on open standards", but the published drafts are a use-case document and a protocol draft, not a Recommendation | Not specified in the published drafts |
| **Solid** | Personal data pod protocol | Draft Community Group Report, version `0.11.0`, 12 May 2024; explicitly "not a W3C Standard nor … on the W3C Standards Track" ([Solid Protocol](https://solidproject.org/TR/protocol)) | An agent is "a person, social entity, or software identified by a URI"; WebID plus Solid-OIDC | WebID profile document; storage discovered via `Link` headers and `pim:Storage`, not a well-known agent document |
| **W3C DID 1.1** | Decentralized identifier syntax and data model | Candidate Recommendation Snapshot, 5 March 2026; still a CR, not a Recommendation ([DID 1.1](https://www.w3.org/TR/did-1.1/)) | `did:` URI resolving to a DID document with verification methods | `did:web` uses `/.well-known/did.json` (IANA provisional since 2023-01-31) |
| **W3C VC 2.0** | Verifiable credential data model | Recommendation, 15 May 2025 ([VC Data Model 2.0](https://www.w3.org/TR/vc-data-model-2.0/)) | Issuer/holder/subject/verifier; credentials are secured by a proof | Not applicable; credentials are presented, not discovered |
| **IETF WIMSE AIMS** | Best-practice framework for agent authn/authz | `draft-ietf-wimse-aims-01`, 2 November 2026, Informational, WIMSE WG document ([datatracker](https://datatracker.ietf.org/doc/draft-ietf-wimse-aims/)) | WIMSE identifier (a URI, e.g. a SPIFFE ID), WIT/WIC credentials, OAuth access tokens | OAuth discovery only (AS metadata, PRM, client metadata) |
| **IETF Web Bot Auth** | Signed HTTP requests for automated traffic | `draft-meunier-webbotauth-httpsig-protocol-00`, 26 June 2026, Informational, individual draft; the earlier architecture draft was replaced 2026-03-02 ([datatracker](https://datatracker.ietf.org/doc/draft-meunier-web-bot-auth-architecture/); [draft text](https://www.ietf.org/archive/id/draft-meunier-webbotauth-httpsig-protocol-00.html)) | HTTP Message Signatures plus a key directory; `Signature-Agent` header | HTTP Message Signatures Directory at a registered well-known URI |
| **"Agentic web" as a term** | Umbrella / position paper | arXiv preprint 2606.10711, v1 9 June 2026, v2 15 July 2026 ([abs](https://arxiv.org/abs/2606.10711)) | None; argues the missing piece is *normative* infrastructure (law, terms, norms), not protocols | None |

### 1.2 What is a specification and what is a position

- **Published specifications with normative force**: MCP `2026-07-28`; A2A `1.0.0`; RDF 1.1/1.2 and
  the RDF-family Recommendations; VC 2.0 Recommendation. These have conformance language and, in
  A2A's case, IANA registrations.
- **Drafts with normative ambition but no Standard status**: DID 1.1 (CR), WIMSE AIMS
  (Informational draft), Web Bot Auth (individual draft), ANP 1.2 (community spec), Solid 0.11.0
  (CG draft). None of these can be cited as "the standard" today.
- **Community-group work with no published deliverable yet**: the W3C AI Agent Protocol CG. Its
  mission statement uses the phrase that matters here — "the technical foundations for the emerging
  **Agentic Web**" — and lists "Agent identity models" as scope, but its drafts are dated 2025 and it
  has produced no Recommendation. This is the only standards-body use of the term found, and it is a
  CG mission statement, not a definition.
- **Marketing**: Cloudflare's September 2026 post is an infrastructure vendor's pitch. Its claims are
  directional, not auditable: "more than half of Internet traffic wasn't human", agent requests up
  "more than 1,700%" year over year, "more than 500 billion verified bot requests each week"
  ([Cloudflare, "The Internet has a second audience", 2026-09-30](https://blog.cloudflare.com/agentic-web/)).
  The same post is candid that its products (Pay Per Use, Monetization Gateway) are bets and that
  "pricing and discovery aren't solved yet". Treat the numbers as vendor-reported.
- **Academic position paper**: the arXiv paper's thesis is that agent access is blocked by law, terms
  of service, and informal practices rather than by missing protocols — "it needs not only the
  technical infrastructure of protocols and interfaces, but the normative infrastructure of a
  broadly-accepted … set of laws, norms and practices". That is a useful corrective, and it is a
  preprint, not evidence about what is deployed.

**Plainly**: "agentic web" is a label for a market and a policy argument. If you strip the label, you
get MCP + A2A + OAuth + (optionally) DIDs, which are four separately specified things with four
separate governance stories.

---

## 2. How an agent is identified as a caller today

### 2.1 The four mechanisms actually in use

| Mechanism | What it proves | Where it is specified | What it does **not** prove |
|---|---|---|---|
| **OAuth 2.1 access token** | The bearer was authorized by a named authorization server, for a named resource (`aud`), with named scopes; `client_id` names the client, `sub` names the delegating principal | MCP `2026-07-28` Authorization; A2A §7 via `securitySchemes`; WIMSE AIMS §10 | That the software is well-behaved, that the `client_id` is unique across IdPs, or that a human consented to this specific call |
| **DID / WebID (a URI that resolves to a document with keys)** | Control of the DID/WebID, by signing a challenge with a key in the document | DID 1.1 (CR); Solid Protocol §9–10; ANP DID auth | A legal identity, an organizational affiliation, or that MCP/A2A will accept it (they will not) |
| **Key thumbprint / HTTP Message Signature** | Possession of a private key bound to this request; integrity of the signed components | RFC 7638 (JWK thumbprint, 2015); RFC 9449 (DPoP, 2023); Web Bot Auth (2026 draft) | Who the key belongs to, unless the verifier already has a trust anchor for it |
| **Mutual TLS** | Possession of a certificate chaining to a CA the server trusts | Deployment layer; A2A allows an `mTLS` security scheme; WIMSE AIMS §9.1 | An agent identity in the protocol sense; MCP explicitly keeps mTLS out of its authorization model (see 04 §3) |

### 2.2 MCP: the caller is an OAuth client, full stop

MCP has no agent identifier object. The spec's authorization model makes the server an OAuth 2.1
resource server, and the client an OAuth client acting for a resource owner. The client obtains a
`client_id` by pre-registration, by a **Client ID Metadata Document** (an HTTPS URL used as the
`client_id`), or by Dynamic Client Registration, now deprecated. The server must validate that the
token was issued for it as the intended audience and must not transit any other token. Scope-filtered
tool lists are explicitly legal, which is how a service exposes different ontology slices to
different callers ([Client Registration](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/client-registration.md);
[Authorization](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/index.md)).

Consequence for this project: **the durable agent identifier you can rely on is the `client_id`**, and
the principal behind it is `sub`. Both come from a token you validated, not from the request body.

### 2.3 A2A: identity is deliberately outside the protocol

The A2A specification is explicit: "A2A treats agents as standard enterprise applications, relying on
established web security practices. Identity information is handled at the protocol layer, not within
A2A semantics" (§7). Server identity is "validating its TLS certificate against trusted certificate
authorities" (§7.2). Client authentication is out-of-band: read `securitySchemes` from the Agent Card,
obtain credentials however that scheme says, send them on every request (§7.3). Supported schemes
include OAuth 2.0, OpenID Connect, API key, HTTP auth, and mutual TLS.

Agent Cards *may* be signed with JWS, canonicalized with RFC 8785 JCS, with the key located by `kid`
and `jku` (§8.4). That gives integrity and key continuity. It does not give third-party-attested
identity: the card names its own key URL, and clients "MAY maintain a trusted key store for known
agent providers" (§8.4.3). A signed card is a self-signed business card, not a passport.

### 2.4 ANP and Solid: URI-shaped identity that the other protocols do not read

ANP is the only agent protocol here whose identity is cryptographic and URI-based by design:
`did:wba`, native `did:web` compatibility, a DID authentication protocol, and agent descriptions at
`/.well-known/agent-descriptions` ([ANP specs](https://agent-network-protocol.com/specs/)). Solid
likewise defines an agent as "a person, social entity, or software identified by a URI" and uses
WebID plus Solid-OIDC.

Neither is consumed by MCP or A2A. That is not a criticism of the specs; it is the interoperability
fact that matters for a service that wants to be callable by "any agent".

### 2.5 The IETF's consolidation is the clearest statement of intent

`draft-ietf-wimse-aims-01` is the most useful document in this whole area because it says what an
agent identifier is supposed to be, in one place, and composes existing standards rather than
inventing a new one:

- An agent is a **workload**. "Agents MUST be uniquely identified in order to support authentication,
  authorization, auditing, and delegation."
- "The WIMSE identifier … is the primary identifier for agents in this framework." It is **a URI**
  that uniquely identifies a workload within a trust domain; SPIFFE's `spiffe://<trust-domain>/<path>`
  is the mature instance. "An agent … MUST be assigned exactly one WIMSE identifier, which MAY be a
  SPIFFE ID."
- Identifiers outlive credentials: "Credentials are short-lived and expire while the identifier
  persists. When an agent is retired, its identifier must not be reassigned to a different agent."
- Credentials are cryptographically bound to the identifier (WIT or X.509 WIC).
- "Static API keys are an antipattern for agent identity."
- In OAuth terms, "The access token includes the Agent identity as the `client_id` claim"; the
  delegating user or system is `sub`.

That is the same answer MCP reached operationally, stated as a framework. It also confirms the gap:
the WIMSE identifier is an *internal* workload identity, not something a public MCP server can demand
from Claude Code or ChatGPT today.

### 2.6 What actually travels through a call

- **MCP**: the bearer token, plus per-request metadata. Tool arguments are model-authored; `_meta` is
  available but there is no identity field in the protocol that the model cannot forge. Anything in
  the tool call is *data*, not identity.
- **A2A**: the bearer/credential for the declared scheme, plus free-form `Message.metadata`. The
  spec does not define an identity claim in the message.
- **Both**: the only trustworthy statement about the caller is the one the server derives from the
  validated token (or the TLS client certificate, if it terminates mTLS itself).

### 2.7 The convergence nobody named

MCP's Client ID Metadata Document is an HTTPS URL that resolves to client metadata. A2A's `jku` is an
HTTPS URL that resolves to a JWKS. Web Bot Auth's directory is an HTTPS URL that resolves to a JWK
Set. `did:web` is an HTTPS URL that resolves to a DID document. WebID is an HTTPS URL that resolves to
a profile.

Four protocols, one pattern: **a URL-shaped identifier that dereferences to key material**. They do
not agree on the document format, the trust anchor, or who fetches it. That is the real state of
"agent identity" in December 2026.

---

## 3. IRI as identity for things

### 3.1 What RDF requires, and why a service must not "clean up" IRIs

RDF 1.2 Concepts (Candidate Recommendation Draft, 16 November 2026) is unambiguous:

- An IRI in the abstract syntax "MUST be resolved per RFC 3986 and MUST NOT be a relative reference."
- "IRI equality: Two IRIs are equal if and only if they consist of the same sequence of Unicode code
  points … Further normalization MUST NOT be performed before this comparison." (§3.3)

So `https://example.org/Acme`, `https://example.org/acme`, and `https://example.org/acme/` are three
different entities. A service that lowercases, strips trailing slashes, or percent-decodes on ingest
silently forks identity. The rule for this project is one line: **store and return the IRI verbatim**.

### 3.2 Ownership and collision

The Architecture of the World Wide Web (W3C Recommendation, 15 December 2004) defines the two
properties everything else rests on:

- **URI collision** (§2.2.1): "By design, a URI identifies one resource. Using the same URI to
  directly identify different resources produces a URI collision."
- **URI ownership** (§2.2.2.1): ownership is "a relation between a URI and a social entity", giving
  that entity the right to allocate the URI and to delegate it.

RDF 1.2 restates the practical consequence: "By social convention, the IRI owner gets to say what the
intended (or usual) referent of an IRI is" (§1.3). And for change over time: "An IRI, once minted,
should never change its intended referent" (§1.6). That sentence is a SHOULD in a draft
Recommendation, but it is the norm the whole Linked Data practice runs on.

### 3.3 Dereferenceable HTTP IRIs: 200 vs 303, hash vs slash

The W3C Interest Group Note *Cool URIs for the Semantic Web* (3 December 2008) is still the operative
guidance, and it is old enough that its assumptions (static Apache, content negotiation by hand) are
the ones a Rust service will have to reimplement:

- **303 URIs.** A URI for a thing returns `303 See Other` with a `Location` pointing at a document
  that describes the thing. This came from the TAG's `httpRange-14` resolution: a `200` means the URI
  identifies an information resource, so a thing-URI should not return `200` directly. 303 is
  flexible (the target can differ per resource) but costs a round trip per entity.
- **Hash URIs.** `http://example.org/about#alice` — the fragment is stripped before the request, so
  one document describes many things. Cheap (one request), but a client that wants one entity loads
  all of them.
- **The recommendation**: "Hash URIs should be preferred for rather small and stable sets of
  resources that evolve together. The ideal case are RDF Schema vocabularies and OWL ontologies …
  303 URIs may also be used for such data sets, making neater-looking URIs, but with an impact on
  run-time performance and server load."

For an ontology service this maps cleanly: **ontology terms** (classes, properties) are a small,
stable, co-evolving set → hash IRIs under the vocabulary's namespace. **Instance entities** in a
corpus are large and independent → slash IRIs with 303 (or a documented "no representation"
policy), never hash IRIs that force the whole corpus into one document.

The `Accept` header and `Content-Location` details are in the same note; the practical minimum is
`text/turtle` and `application/ld+json` for RDF, `text/html` for humans, and a stable redirect target.

### 3.4 "Persistent identifier" in practice

| Scheme | Who runs it | Cost / gate | Dereferenceable | Fit for a customer's private corpus |
|---|---|---|---|---|
| **w3id.org** | W3C Permanent Identifier Community Group; PR-based; HTTPS-only; "redirects; it does not host files" ([w3id.org](https://w3id.org/), accessed 2026-12-12) | Free, but public PR and a permanent public namespace | Yes, via redirect | **No.** Public by construction, and you do not own the prefix |
| **purl.org** | Internet Archive PURL service (`purl.archive.org`); account required to create a domain ([purl.org](https://purl.org/), accessed 2026-12-12) | Free account | Yes, via redirect | No, for the same reason |
| **ARK** | ARK Alliance, open community; "15.3 billion ARKs … over 1900 organizations"; resolver at `n2t.net` ([arks.org](https://arks.org/), accessed 2026-12-12) | Free, no paywall; organization registers as a name-assigning authority | Yes | Only if the installer is the publishing organization and intends the data to be public |
| **DOI** | DOI Foundation; registration via agencies; ISO 26324 (approved 2010, published 2012, revised 2022); **the ISO text is paywalled**, resolution is free ([doi.org](https://www.doi.org/the-identifier/what-is-a-doi/), accessed 2026-12-12) | Paid registration through an agency | Yes, via Handle System | No. It identifies published objects, not rows |
| **`tag:` URI** | RFC 4151 (Informational, October 2005) | Free | Not by itself | A fallback when there is no HTTP namespace at all: `tag:example.org,2026:entity/123` |
| **`ni:` URI** | RFC 6920 (April 2013) defines `ni:` hash URIs | Free | Not by itself | Content addressing only; the identifier changes when content changes |

Two conclusions:

1. These schemes solve **publication persistence** — an organization promising that a public
   identifier keeps resolving. They are not a solution for minting identifiers for a customer's
   private entities, and the service must not put customer data under `w3id.org` or any other
   namespace it does not control.
2. A DOI is the only one here whose defining standard is paywalled, which is a good reason for this
   project to consume DOIs as opaque IRIs (they are valid `https://doi.org/...` URLs) but not to
   depend on ISO 26324 for anything.

### 3.5 `owl:sameAs` and its known abuse

`owl:sameAs` is not "similar to". It is identity: symmetric, transitive, and substitutive. If
`ex:a owl:sameAs ex:b`, every statement about `a` is a statement about `b`, including provenance,
labels, and contradictions. Under OWL's open-world semantics that does not produce an error; it
produces a bigger, inconsistent-looking graph.

The canonical analysis is Halpin, Hayes, McCusker, McGuinness and Thompson, "When `owl:sameAs` Isn't
the Same: An Analysis of Identity in Linked Data" (ISWC 2010): `owl:sameAs` "can be viewed as
encoding only one point on a scale of similarity, one that is often too strong for many of its current
uses", and an empirical sample of `owl:sameAs` statements from the Web of data showed misuse
([Springer chapter](https://link.springer.com/chapter/10.1007/978-3-642-17746-0_20)). de Melo's "Not
Quite the Same: Identity Constraints for the Web of Linked Data" (AAAI 2013) then did the first
web-scale quality assessment of `sameAs` links in the wild
([AAAI](https://ojs.aaai.org/index.php/AAAI/article/view/8468)). Both predate LLM ingestion; no
2025–26 measurement of `sameAs` abuse at agent scale was found.

What to use instead, depending on the claim:

- **Vocabulary alignment** (two ontologies' terms are equivalent): `skos:exactMatch` /
  `skos:closeMatch`, which are assertions about concepts, not about instances.
- **Provenance / revision** (this record is a version or a copy of that one): `prov:alternateOf`,
  `prov:specializationOf`, `prov:wasDerivedFrom`.
- **Instance identity across sources**: an explicit link statement that carries who asserted it, when,
  and on what evidence — a reified triple or a link set — not a bare `sameAs`.

The rule: **never auto-merge on `sameAs` from a source you did not vet.** Keep both IRIs; record the
link; let the merge be a query-time decision with provenance attached.

### 3.6 What an IRI does and does not prove

A dereferenceable IRI proves that *whoever controls that domain* chose to serve that document. It does
not prove the entity is who the document says, and it stops proving anything the day the domain
lapses or the redirect changes. This is the same limitation as a signed Agent Card: key continuity is
not identity. Both are claims by an owner, and the consumer's job is to decide whether to trust the
owner.

---

## 4. Minting IRIs for a third party's data

### 4.1 The question is "who is the authority", not "what string"

If an installer supplies entities with IRIs, the installer is the authority and the service is a
store. If the installer supplies entities without IRIs, the service becomes the authority by default,
and every consequence below follows from that. The service cannot avoid the decision; it can only
make it explicitly and record it.

### 4.2 Schemes, and what each one does to identity

| Scheme | Example | Stable under edit? | Dedupes on re-ingest? | Dereferenceable? | Main risk |
|---|---|---|---|---|---|
| **Installer-supplied** | `https://acme.example/id/person/42` | Yes, if the installer keeps it | Yes | Maybe | Service cannot verify the installer owns the namespace; a typo becomes a permanent fork |
| **Service path + slug** | `{base}/id/person/acme-corp` | Yes, until the label changes | Only if the slug is stable | Yes, if `{base}` is served | Identity tied to a mutable label; two entities with the same name collide |
| **Service path + UUIDv7** | `{base}/id/person/0192f3a1-...` | Yes | Only with a stored mapping | Yes, if `{base}` is served | Opaque; no human meaning; leaks creation time (usually harmless) |
| **Content hash** | `{base}/id/sha256/...` or `ni:///sha-256;...` | **No** — a corrected fact is a new IRI | Yes, by construction | Not without a resolver | Confuses *version* identity with *entity* identity; a label fix creates a "new entity" |
| **Skolem IRI** | `{base}/.well-known/genid/{uuid}` | Yes, within the store | No | Recognizable, not meant to be fetched | Only for blank nodes; do not use for real entities |
| **URN / `tag:`** | `urn:uuid:...`, `tag:acme.example,2026:person/42` | Yes | Only with a mapping | No (URN) / not by itself (tag) | Honest about non-dereferenceability; poor tooling support in some RDF stacks |

The useful split:

- **UUIDv7** (RFC 9562, May 2024) is the best default opaque local identifier: 74 bits of randomness
  plus a millisecond timestamp, time-ordered, and explicitly recommended over v1/v6
  ([RFC 9562](https://www.rfc-editor.org/rfc/rfc9562.html)).
- **Content hashes** are for *versions, signatures and dedup*, not for entity identity. RDFC-1.0
  (W3C Recommendation, 21 May 2024) gives a canonical form so that two isomorphic datasets hash the
  same, which is exactly what you want for "has this graph changed?" and exactly what you do not want
  for "is this the same person?"
  ([RDF Dataset Canonicalization](https://www.w3.org/TR/rdf-canon/)).
- **Skolem IRIs** are the standard's own answer for blank nodes: "Systems … MAY systematically
  replace some or all of the blank nodes … with IRIs", and systems that want them recognizable
  outside their boundary "SHOULD use a well-known IRI … whose path component starts with
  `/.well-known/genid/`" (RDF 1.1 Concepts §3.5). The spec is careful: this identifies the blank node
  *within that store*, not across stores. Do not present a Skolem IRI as a global entity identity.

### 4.3 Consequences for provenance

Every minted IRI should be accompanied by, at minimum:

- **who minted it** (`prov:wasAttributedTo` the installer or the service),
- **from what** (`prov:wasDerivedFrom` the source document or upload),
- **when and by which run** (`prov:wasGeneratedBy` an ingest activity, `prov:startedAtTime` /
  `prov:endedAtTime`),
- **under which ontology version** (the ontology's `owl:versionIRI`).

PROV-O is a W3C Recommendation (30 April 2013) and covers exactly this with a small vocabulary
([PROV-O](https://www.w3.org/TR/prov-o/)). The practical implementation is one named graph per source
or per ingest run, with the provenance triples in the default graph or a metadata graph. That way a
consumer can answer "where did this fact come from" without the service having to invent a
per-triple annotation model.

### 4.4 Consequences for merging

- **Keep both IRIs.** A merge is a link, not a deletion.
- **Link explicitly, with evidence.** Record the predicate (`skos:exactMatch`, a custom
  `:sameEntityAs`, or a reified link), the asserting agent, the time, and the evidence (a shared
  external ID, a curator's decision).
- **Never merge on a label.** Labels are mutable and non-unique.
- **Preserve the loser's statements** in its own source graph, or a merge becomes data loss.
- **Make merge reversible.** If the link is a triple, retracting it restores the two entities.

### 4.5 The base IRI is a promise

If the service mints `https://host/id/...`, then `host` must keep resolving for the life of the data.
For a local install that may be a laptop, that promise cannot be kept. The honest options are:

- a base IRI under the operator's real, long-lived domain, if one exists;
- a `urn:uuid:` or `tag:` namespace, documented as **not dereferenceable**, so no consumer wastes a
  request and no one mistakes it for a web identity;
- a `https://` base the install actually serves for its lifetime, documented as installation-scoped
  and not persistent.

What is not acceptable is minting `https://w3id.org/...` or `https://purl.org/...` paths the operator
does not control, or minting an `https://` URL under a host that never serves it while presenting it
as persistent.

---

## 5. Security and abuse

### 5.1 IRI squatting and namespace squatting

Two related behaviours:

- **Namespace squatting**: minting IRIs inside a namespace you do not control. The W3C wiki's
  NamespaceHijacking page (last edited 2005, now split into NamespaceSquatting and
  NamespaceDistortion) is the origin of the term and the canonical example: a group invents
  `http://www.w3.org/2002/02/30/.../clique-ontology#` for its own vocabulary, inside W3C's namespace
  ([W3C Wiki](https://www.w3.org/wiki/NamespaceHijacking)). The Semantic Arts guidance states the rule
  plainly: mint "within a namespace you have control over. Minting an IRI in someone else's namespace
  is called 'namespace squatting'"
  ([w3id.org/semanticarts](https://w3id.org/semanticarts/ns/ontology/gist), accessed 2026-12-12).
- **IRI squatting proper**: claiming a specific IRI, or the domain that serves it, ahead of the party
  that should own it — including registering a lapsed domain and inheriting every vocabulary term
  under it. The harm is not just a broken link: the new owner can serve different definitions for the
  same terms, and every consumer that dereferences them now imports the new meaning. LintedData ships
  a `NamespaceHijackingCheck` that compares the namespace of `rdf:type` subjects against the
  ontology's declared base IRI, which is a reasonable static check
  ([DLR LintedData](https://gitlab.com/dlr-dw/linteddata/-/commit/ed673de25b0d461e053360788b33dc7c2650fa98),
  accessed 2026-12-12).

For this project: mint only under a namespace the operator controls, record the claimed owner of any
installer-supplied IRI, and never treat "the term's IRI dereferences" as evidence that the term means
what the local ontology says it means.

### 5.2 SSRF via dereference

The moment a service fetches an IRI supplied by an installer, an agent, or a document, it becomes an
SSRF proxy. This is no longer theoretical in the MCP ecosystem: the Neo4j Labs MCP server has an open
report of SSRF through a "read-only" Cypher tool (#296, opened 2026-07-08) and a follow-up asking it
to reject `LOAD CSV` (see 04 §5).

Two primary sources give the mitigation list:

- **MCP Security Best Practices, rev `2026-07-28`** — written for OAuth metadata fetching, but the
  threat model is identical for IRI dereferencing. It names direct internal IP access, cloud metadata
  endpoints (`169.254.169.254`), localhost services, DNS rebinding, and redirect chains, and the
  mitigations are: require HTTPS (except loopback in development), block private IP ranges, and treat
  every fetched URL as attacker-controlled
  ([MCP Security Best Practices](https://modelcontextprotocol.io/specification/2026-07-28/basic/security_best_practices)).
- **Web Bot Auth `-00`, §5.8** — the same problem for key directories, with concrete limits: reject
  responses over a byte limit after decoding, cap key count, apply a wall-clock timeout, limit
  redirect depth, and "prevent directory fetches to private, loopback, and link-local address ranges"
  ([draft §5.8](https://www.ietf.org/archive/id/draft-meunier-webbotauth-httpsig-protocol-00.html)).

A concrete refusal policy for a service that dereferences IRIs:

- **Scheme**: `http` and `https` only. No `file:`, `ftp:`, `gopher:`, `data:`, `javascript:`, `jar:`.
- **Address**: reject loopback, private (RFC 1918), link-local (including `169.254.169.254`),
  unique-local IPv6, multicast, unspecified, and any address that changes after the check. Resolve,
  validate, then connect to the validated address (pin it) to defeat DNS rebinding.
- **Redirects**: follow at most a small fixed number, re-validating every hop; never follow a redirect
  from a public address to a private one.
- **Size and time**: byte cap after content decoding, wall-clock timeout, no streaming an unbounded
  body into memory.
- **Content**: only parse the media types you asked for; reject HTML when you asked for RDF; never
  execute anything from the response.
- **Credentials**: send none. No cookies, no `Authorization`, no ambient cloud identity.
- **Default**: do not dereference at ingest at all. Fetch offline, pin the bytes, record the source
  and the hash. Dereference-on-query is an opt-in feature with the policy above, not the default.

That last point is the important design decision: an ontology service does not need to resolve IRIs to
store them. Resolution is a separate, privileged operation.

### 5.3 Vocabulary and data poisoning

The newest and most relevant evidence is about knowledge graphs that agents query at runtime, which is
exactly this project's shape:

- **Oracle Poisoning** (arXiv 2605.09822, 2026) demonstrates attacks against "a production
  42-million-node code knowledge graph", with agents invoking a graph query tool across nine models
  from three providers. At moderate attacker sophistication, "every tested model trusts poisoned data
  at 100%", with 269 of 270 trials accepting fabricated security claims under directed queries.
  The authors' framing is the useful part: this is not prompt injection — it "manipulates the data
  agents reason over, not their instructions", producing "incorrect conclusions through correct
  reasoning" ([arXiv](https://arxiv.org/abs/2605.09822)).
- **KEPo** (arXiv 2603.11501, 2026) targets GraphRAG specifically by evolving poisoned knowledge over
  time so it survives ingestion-time checks ([arXiv](https://arxiv.org/pdf/2603.11501v1)).
- A 2026 study characterizes the "blast radius" of triple-level poisoning — how many queries one
  corrupted fact can affect through inference paths
  ([Springer, 2026](https://link.springer.com/article/10.1007/s44163-026-02733-8)).

The mechanism matters for design: an agent trusts retrieved facts because retrieval is the trust
boundary. A service that returns a triple without provenance gives the agent no way to discount it.
Mitigations that follow:

- **Provenance on every fact** (source graph, ingest run, trust tier), so the agent can see whether a
  claim came from a vetted document or an unvetted upload.
- **Trust tiers per namespace/source**, not per row. Quarantine unreviewed namespaces.
- **Do not treat `rdfs:label`, `rdfs:comment`, `skos:definition`, or any literal as instructions.**
  They are data. A service that concatenates ontology text into `instructions` or a tool description
  is handing an attacker a prompt-injection channel.
- **Constrain inference.** `sameAs` and broad OWL rules turn one poisoned triple into many derived
  ones. Materialize less; record more.
- **Expose the source with the answer**, and make "no provenance" visible rather than implicit.

### 5.4 Dataset poisoning and denial of service

RDFC-1.0's Security Considerations warn that canonicalization is graph isomorphism and that "some
datasets may be constructed to prevent this algorithm from terminating in a reasonable amount of
time"; the algorithm text requires implementers to "defend against potential denial-of-service attacks
by raising suitable exceptions and terminating early" (§4.4.3, §7.1, [RDF Dataset
Canonicalization](https://www.w3.org/TR/rdf-canon/)).
Anything that hashes, signs, diffs, or canonicalizes an installer-supplied graph inherits that rule.
The same applies to OWL reasoning and to `sameAs` closure: both can explode on adversarial input.

---

## 6. Crawlability and discovery: who expects what

### 6.1 The registry facts

The IANA Well-Known URIs registry (last updated 2026-12-10) is the authoritative list for what a
`.well-known` path means:

| URI suffix | Registered | Status | Change controller | Relevant here? |
|---|---|---|---|---|
| `agent-card.json` | 2025-08-01 | permanent | Linux Foundation | Yes, if the service is an A2A server |
| `agent-descriptions` | — | **not registered** | — | ANP uses it anyway |
| `oauth-protected-resource` | 2024-10-22 (RFC 9728) | permanent | IETF | Yes, for a remote MCP server |
| `genid` | 2012-11-15 (RDF 1.1) | permanent | W3C | Yes, for Skolem IRIs |
| `did.json` | 2023-01-31 | provisional | W3C CCG | Only if the service has a `did:web` |
| `did-configuration.json` | 2023-01-31 | provisional | DIF | No |
| `webfinger` | 2013-03-15 (RFC 7033) | permanent | IETF | No |
| **any MCP-specific entry** | — | **none** | — | MCP has no well-known server-discovery document |

Sources: [IANA Well-Known URIs](https://www.iana.org/assignments/well-known-uris/well-known-uris.xhtml);
A2A §14.3 ([spec](https://a2a-protocol.org/latest/specification/)); RDF 1.1 §3.5
([RDF 1.1 Concepts](https://www.w3.org/TR/rdf11-concepts/)).

### 6.2 What each protocol actually expects

- **MCP**: no agent card, no vocabulary index. A server describes itself through the JSON-RPC
  `server/discover` response (`supportedVersions`, `capabilities`, `serverInfo`, `instructions`) and,
  if remote and authenticated, publishes RFC 9728 protected-resource metadata. That is it. A service
  that is MCP-only should not publish an A2A agent card; nobody will read it, and it advertises a
  protocol it does not speak.
- **A2A**: an Agent Card at `https://{domain}/.well-known/agent-card.json` is mandatory for an A2A
  server ("A2A Servers **MUST** make an Agent Card available", §8). It may be signed; discovery can
  also be via a curated registry, but "the current A2A specification does not prescribe a standard API
  for curated registries" ([Agent Discovery](https://a2a-protocol.org/latest/topics/agent-discovery/)).
- **ANP**: `/.well-known/agent-descriptions` (plural) as an active discovery entry point, plus
  submission to search services. Not IANA-registered.
- **Solid**: no agent card. The storage is discovered by walking up the URI path and looking for the
  `pim:Storage` link type; identity is the WebID profile.
- **The "agentic web" vendors**: robots.txt, Content-Signal, `llms.txt`, and Web Bot Auth directories.
  These are crawler/publisher conventions, not ontology or vocabulary discovery. `llms.txt` is a
  proposal, not a standard; nothing in MCP or A2A reads it.

### 6.3 A vocabulary index is a convention, not an expectation

There is no standard "vocabulary index" document that an agent protocol fetches. What exists:

- **VoID** (W3C Note, 2011) describes an RDF dataset: where it is, how to access it, its statistics.
- **DCAT** describes datasets and catalogues.
- **SHACL** shapes describe constraints.
- **MCP resources** can serve the ontology document itself (`schema://...`), but hosts decide whether
  to read resources at all (see 04 §2).

So a service can publish its ontology as an RDF document plus a VoID/DCAT description and a SHACL
shapes graph, and that is good practice — but it should not expect discovery. The thing an agent
actually reads is the MCP `server/discover.instructions` string and the tool descriptions, or the A2A
Agent Card's skills. That is where the ontology has to be *described*, not just published.

---

## 7. Where the evidence is thin

1. **"Agentic web" has no agreed definition.** The only standards-body use is a CG mission statement;
   the only definitional paper is an arXiv preprint. Any claim about "what the agentic web requires"
   is an argument, not a citation.
2. **Adoption numbers are self-reported.** A2A's "150 organizations" and Cloudflare's traffic figures
   come from the parties selling the infrastructure. No independent measurement was found.
3. **There is no interop test between MCP identity and A2A identity.** They compose in principle
   (both are OAuth clients) but no specification says how one agent's MCP identity relates to its A2A
   identity, and no implementation was found that carries one across.
4. **DID/VC adoption in agent protocols is near zero.** ANP uses DIDs; Solid uses WebIDs; MCP and A2A
   do not. The W3C stack is real and standardized, but not what a Claude Code or ChatGPT caller will
   present in 2026.
5. **The `sameAs` evidence is old.** The two canonical studies are 2010 and 2013. Nobody has measured
   `sameAs` abuse at LLM-ingestion scale; the risk is inferred from semantics, which is strong, but the
   prevalence is unknown.
6. **Poisoning magnitudes are from one system.** Oracle Poisoning's 100% trust figure comes from one
   42-million-node graph and nine models under directed queries; the authors themselves report trust
   dropping to 3–55% under open-ended prompts. The direction is convincing; the number is not
   generalizable.
7. **A2A's signed Agent Card trust model is underspecified in practice.** The spec defines the
   signature format and a `jku`, and says clients MAY keep a trusted key store. It does not define how
   a key becomes trusted. That is a real gap, not a reading of it.
8. **Web Bot Auth is deployed but not standardized.** It is an individual draft with a mailing list,
   and its deployment claims come from its authors' employer. It may become the de facto caller
   identity for crawler-like traffic; it is not a standard today.

---

## 8. Decision inputs

### 8.1 For #8 — what identity travels through a call

1. **Caller identity is the validated OAuth token, and nothing else.** Derive `iss`, `client_id`,
   `sub`, `scope`, `aud`, and `exp` from the token the server validated. Do not accept an agent name,
   agent IRI, DID, or "agent card URL" from a tool argument as authentication.
2. **Treat `client_id` as the durable agent identifier** and `sub` as the delegating principal. That is
   the operational reading of WIMSE AIMS §10.3 and of MCP's client-registration model.
3. **If a host presents a DID or WebID** (ANP, Solid), store it as an asserted claim attached to the
   call's provenance — never as the authentication decision. There is no MCP/A2A mechanism that makes
   it verifiable to this service.
4. **Advertise PRM and challenge correctly** (`401` / `403` + `WWW-Authenticate` with
   `resource_metadata` and `scope`), audience-bind tokens, and refuse passthrough. This is already
   settled in 04 §8 and does not change here.
5. **Entity identity is the IRI, carried verbatim.** No case folding, no trailing-slash rewriting, no
   percent-decoding, no "canonicalization" beyond what RFC 3987 simple string comparison allows. RDF
   1.2 is explicit that further normalization MUST NOT happen before equality comparison.
6. **Every answer should carry the identity of the *source*, not just the entity**: source graph,
   ontology version IRI, and — if the service minted the IRI — who minted it. That is the identity the
   consuming agent needs in order to decide whether to trust the fact, and it is the defence against
   the poisoning class in §5.3.
7. **Tool arguments take IRIs, not row ids.** If an opaque handle is needed (a subgraph handle, a
   cursor), it is a handle with a lifetime, not an entity identity. Do not let a handle leak into a
   result as if it were an IRI.
8. **Do not echo the caller's identity into the answer** unless a tool is explicitly "who am I". Keep
   audit identity server-side; the answer's identity payload is about the data.
9. **In a multi-tenant remote deployment, the tenant comes from a token claim**, never from a tool
   argument. This is the same rule as 04's scope-filtered tool lists.

### 8.2 For #18 — who mints IRIs

1. **Installer-supplied IRIs are accepted if absolute, stored verbatim, and never dereferenced at
   ingest.** Record the claimed owner (the IRI's authority) and the source document. Do not "fix" a
   supplied IRI, even if it looks wrong; surface it instead.
2. **If an entity has no IRI, the service mints one — but only under a base IRI the operator
   controls.** Refuse to mint under `w3id.org`, `purl.org`, another organization's domain, or any host
   the operator cannot keep resolving. This is the namespace-squatting rule from §5.1.
3. **Default scheme: `{base}/id/{type}/{opaque-id}`,** where `opaque-id` is a UUIDv7 or a slug plus an
   immutable suffix. Never derive identity from a mutable label alone; keep the slug as a display
   alias, not as the identifier.
4. **Use content hashes for versions and dedup, not for entity identity.** RDFC-1.0 canonicalization
   is the right tool for "has this graph changed" and for signing; it is the wrong tool for "is this
   the same entity", because any edit changes the hash.
5. **Blank nodes are skolemized at the boundary** under `{base}/.well-known/genid/{uuid}` per RDF 1.1
   §3.5, and never exposed as `_:` labels in results. Document that Skolem IRIs are store-scoped, not
   global identities.
6. **Record provenance at mint time**: who minted (`prov:wasAttributedTo`), from what
   (`prov:wasDerivedFrom`), when and by which run (`prov:wasGeneratedBy`, times), under which ontology
   version. One named graph per source or ingest run.
7. **Export must include the IRI map and the provenance.** If the service minted the identifiers, say
   plainly in the install contract that they are installation-scoped and will die with the install
   unless the operator takes over the base IRI. That is the only honest position for a laptop install.
8. **Never auto-merge.** A merge is an explicit link with evidence, asserted by a named party, keeping
   both IRIs and both source graphs. `owl:sameAs` from an unvetted source is not evidence; it is an
   unreviewed claim that will propagate.
9. **For data meant to outlive the installation, the installer registers the identifier under their
   own control** (w3id/PURL/ARK, or a DOI for a published object) and the service consumes it. The
   service never mints in a persistent-identifier service on someone else's behalf.
10. **Prefer a non-dereferenceable scheme to a fake one.** If the installation has no long-lived HTTPS
    host, mint `urn:uuid:` or `tag:` IRIs and document that they do not dereference, rather than
    minting `https://` URLs that will 404.

---

## Sources

All URLs accessed 2026-12-12 unless a publication date is given. Status labels are the document's own.

**Protocol specifications and their governance**

- [MCP specification, revision 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/) —
  [Authorization](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/index.md),
  [Client Registration](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/client-registration.md),
  [Security Best Practices](https://modelcontextprotocol.io/specification/2026-07-28/basic/security_best_practices),
  [Discovery](https://modelcontextprotocol.io/specification/2026-07-28/server/discover.md)
- [A2A Protocol specification, latest released 1.0.0](https://a2a-protocol.org/latest/specification/) —
  §7 Authentication and Authorization, §8 Agent Discovery, §8.4 signatures, §14 IANA considerations
- [A2A v1.0 announcement, 2026-03-12](https://a2a-protocol.org/latest/blog/2026/03/12/a2a-protocol-ships-v10-production-ready-standard-for-agent-to-agent-communication/)
- [A2A joins the Agentic AI Foundation, 2026-08-27](https://a2a-protocol.org/latest/blog/2026/08/27/a-new-chapter-for-a2a-joining-the-agentic-ai-foundation/)
- [A2A Agent Discovery](https://a2a-protocol.org/latest/topics/agent-discovery/)
- [ANP specifications, 1.2](https://agent-network-protocol.com/specs/) —
  [Agent Discovery Protocol](https://agent-network-protocol.com/specs/1.2/agent-discovery)
- [W3C AI Agent Protocol Community Group](https://www.w3.org/community/agentprotocol/) — launched
  2025-05-08, drafts 2025-08-19
- [Solid Protocol 0.11.0, Draft Community Group Report, 2024-05-12](https://solidproject.org/TR/protocol)
- [Solid-OIDC](https://solidproject.org/TR/oidc) (seen at solidproject.org, accessed 2026-12-12)

**Identity standards**

- [Decentralized Identifiers (DIDs) v1.1, Candidate Recommendation Snapshot, 2026-03-05](https://www.w3.org/TR/did-1.1/)
- [Verifiable Credentials Data Model 2.0, W3C Recommendation, 2025-05-15](https://www.w3.org/TR/vc-data-model-2.0/)
- [WIMSE AI Identity Management System, draft-ietf-wimse-aims-01, 2026-11-02](https://datatracker.ietf.org/doc/draft-ietf-wimse-aims/)
- [Web Bot Auth: HTTP Message Signatures for automated traffic, draft-meunier-webbotauth-httpsig-protocol-00, 2026-06-26](https://www.ietf.org/archive/id/draft-meunier-webbotauth-httpsig-protocol-00.html)
- [Web Bot Auth architecture draft (replaced 2026-03-02)](https://datatracker.ietf.org/doc/draft-meunier-web-bot-auth-architecture/)
- [RFC 7638, JSON Web Key (JWK) Thumbprint, 2015](https://www.rfc-editor.org/rfc/rfc7638)
- [RFC 9449, OAuth 2.0 Demonstrating Proof of Possession (DPoP), 2023](https://www.rfc-editor.org/rfc/rfc9449)
- [RFC 9728, OAuth 2.0 Protected Resource Metadata, 2024](https://www.rfc-editor.org/rfc/rfc9728)

**Web architecture, IRIs, and persistent identifiers**

- [Architecture of the World Wide Web, Volume One, W3C Recommendation, 2004-12-15](https://www.w3.org/TR/webarch/) —
  §2.2.1 URI collision, §2.2.2.1 URI ownership, §3.5.1 URI persistence
- [Cool URIs for the Semantic Web, W3C Interest Group Note, 2008-12-03](https://www.w3.org/TR/cooluris/) —
  303 vs hash URIs, content negotiation, the "small stable vocabularies" recommendation
- [RDF 1.1 Concepts and Abstract Syntax, W3C Recommendation, 2014-02-25](https://www.w3.org/TR/rdf11-concepts/) —
  §3.5 Replacing Blank Nodes with IRIs, `genid`
- [RDF 1.2 Concepts and Abstract Data Model, Candidate Recommendation Draft, 2026-11-16](https://www.w3.org/TR/rdf12-concepts/) —
  §1.3 referent and IRI ownership, §1.6 "once minted", §3.3 IRI equality
- [RDF Dataset Canonicalization (RDFC-1.0), W3C Recommendation, 2024-05-21](https://www.w3.org/TR/rdf-canon/) —
  §7.1 Dataset Poisoning
- [PROV-O: The PROV Ontology, W3C Recommendation, 2013-04-30](https://www.w3.org/TR/prov-o/)
- [RFC 9562, Universally Unique IDentifiers (UUIDs), 2024-05](https://www.rfc-editor.org/rfc/rfc9562)
- [RFC 4151, The 'tag' URI Scheme, 2005-10](https://www.rfc-editor.org/rfc/rfc4151)
- [RFC 6920, Naming Things with Hashes, 2013-04](https://www.rfc-editor.org/rfc/rfc6920)
- [IANA Well-Known URIs registry, last updated 2026-12-10](https://www.iana.org/assignments/well-known-uris/well-known-uris.xhtml)
- [w3id.org — Permanent Identifiers for the Web](https://w3id.org/) (W3C Permanent Identifier Community Group)
- [purl.org — PURL Administration](https://purl.org/) (Internet Archive)
- [ARK Alliance](https://arks.org/)
- [DOI Foundation, "What is a DOI?"](https://www.doi.org/the-identifier/what-is-a-doi/) — ISO 26324
  (2012, revised 2022; standard text paywalled, resolution free)

**Identity and sameAs analysis**

- Halpin, Hayes, McCusker, McGuinness, Thompson, "When `owl:sameAs` Isn't the Same: An Analysis of
  Identity in Linked Data", ISWC 2010 —
  [Springer](https://link.springer.com/chapter/10.1007/978-3-642-17746-0_20)
- de Melo, "Not Quite the Same: Identity Constraints for the Web of Linked Data", AAAI 2013 —
  [AAAI](https://ojs.aaai.org/index.php/AAAI/article/view/8468)
- [W3C Wiki, NamespaceHijacking](https://www.w3.org/wiki/NamespaceHijacking) (2005; split into
  NamespaceSquatting and NamespaceDistortion)
- [Semantic Arts, "The Ontology Namespace vs the Ontology IRI"](https://w3id.org/semanticarts/ns/ontology/gist)
- [DLR LintedData `NamespaceHijackingCheck`](https://gitlab.com/dlr-dw/linteddata/-/commit/ed673de25b0d461e053360788b33dc7c2650fa98)
- [OWASP, Server-Side Request Forgery Prevention Cheat Sheet](https://cheatsheetseries.owasp.org/cheatsheets/Server_Side_Request_Forgery_Prevention_Cheat_Sheet.html)

**"Agentic web": usage and security evidence**

- Pattison, Boulos, Kolt, Li, Piccardi, Lazar, "The Agentic Web Requires New Normative Infrastructure",
  arXiv:2606.10711, v1 2026-06-09, v2 2026-07-15 (preprint) — [abs](https://arxiv.org/abs/2606.10711)
- [Cloudflare, "The Internet has a second audience", 2026-09-30](https://blog.cloudflare.com/agentic-web/)
  (vendor blog; traffic and deployment figures are Cloudflare's own)
- Kereopa-Yorke et al., "Oracle Poisoning: Corrupting Knowledge Graphs to Weaponise AI Agent
  Reasoning", arXiv:2605.09822, 2026 — [abs](https://arxiv.org/abs/2605.09822)
- "KEPo: Knowledge Evolution Poison on Graph-based Retrieval-Augmented Generation", arXiv:2603.11501,
  2026 — [PDF](https://arxiv.org/pdf/2603.11501v1)
- "Characterizing the blast radius of triple level poisoning attacks in knowledge graph retrieval
  augmented generation systems", Springer, 2026 —
  [article](https://link.springer.com/article/10.1007/s44163-026-02733-8)
