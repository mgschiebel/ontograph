# 21 — Ontology as a product category: what Palantir, Fabric, Databricks, Snowflake and SAP actually build

Research ticket: GitHub issue #21 ("Ontology as a product category: Palantir, Fabric, and the open alternatives").
Written 12 December 2026. All sources accessed 12 December 2026 unless a publication or revision date is given.

**Method and limits.** Every claim below is traced to the vendor's own documentation, source tree, release notes or standards text. Where the only source is a product page with no data model, that is labelled *marketing*. No hands-on testing was done: no Palantir enrollment, Fabric capacity, Databricks workspace, Snowflake account or SAP tenant was used, so statements about behaviour are statements about what the documentation says, not what the products do under load. Preview features change weekly; every "not documented" is a claim about 12 December 2026 only.

This report deliberately does not repeat the graph-RAG landscape ([02](02-graphrag-landscape.md)) or the MCP protocol analysis ([04](04-mcp-agent-consumption.md)). It uses them for the open-source lineage (TrustGraph, `ontorag`, Cognee) and for what a remote MCP endpoint owes a client.

---

## 0. The short version

1. **"Ontology" is now a product category at five incumbents, and the word means a different thing at each.** Palantir sells an operational object model with actions; Microsoft sells a business semantic model bound to OneLake; Databricks sells a retrieval-context layer built from snippets; Snowflake sells a governed glossary with typed nodes; SAP sells an RDF knowledge graph inside HANA plus curated "domain views". Only SAP's is RDF at rest. Only Palantir's is an action system. None is a schema document you can hand to another engine.
2. **MCP is table stakes by late 2026, not a differentiator.** Palantir ships two MCP servers (one for builders, one for data consumers), Fabric exposes each ontology item as an MCP endpoint, Databricks has the Genie One MCP server, Snowflake has the managed MCP server, and GraphDB and TerminusDB ship MCP servers. SAP is the exception: it uses MCP internally and deliberately exposes A2A instead.
3. **What differs is what the tools operate on.** Palantir exposes object reads, per-action writes and query functions; Fabric exposes two read/search tools; Databricks exposes natural-language Q&A; Snowflake exposes Cortex Analyst/Agent tools; SAP exposes Joule, not the graph.
4. **The open-source comparables are engines, not services.** Jena/Fuseki and Oxigraph have no first-party MCP server; GraphDB's MCP is real but the product is proprietary; TerminusDB's HTTP MCP is enterprise-only; n10s is a Neo4j plugin. None is a generic, self-contained ontology service.
5. **The defensible gap is packaging and neutrality, not features.** The claim that survives contact with the evidence is in [§6](#6-the-checkable-gap): no OSI-licensed, single-artifact service serves an arbitrary uploaded ontology over an authenticated remote MCP endpoint with ontology-aware tools. Decision inputs for #7 are in [§8](#8-decision-inputs-for-7).

---

## 1. Palantir Foundry: the ontology is the product

### 1.1 The model: object types, link types, action types, functions, interfaces

Palantir's own definition is explicit about what the Ontology is for:

> "The Palantir **Ontology** is an operational layer for the organization. … In many settings, the Ontology serves as a **digital twin of the organization**, containing both the semantic elements (objects, properties, links) and kinetic elements (actions, functions, dynamic security) needed to enable use cases of all types."
> — [Ontology building, Palantir docs](https://www.palantir.com/docs/foundry/ontology/overview/), accessed 12 Dec 2026 (living docs, undated)

The primitives ([Types reference](https://www.palantir.com/docs/foundry/object-link-types/type-reference/), accessed 12 Dec 2026):

| Primitive | What it is | Backing |
|---|---|---|
| **Object type** | "a schema definition of a real-world entity or event"; objects are instances with a primary key and property values | a Foundry dataset ("backing datasource") or created through actions |
| **Property / shared property** | a characteristic of an object type; shared properties are reusable across types | columns/derived values |
| **Link type** | "the schema definition of a relationship between two object types" | join/backing datasource or actions |
| **Action type** | "the schema definition of a set of changes or edits to objects, property values, and links that a user can make all at once", plus side effects | writeback dataset |
| **Function** | arbitrary business logic; function-backed actions; ontology edits from functions | TypeScript/Python functions |
| **Interface** | a type describing the shape and capabilities of object types; object-type polymorphism | implemented by object types |
| **Value type** | semantic wrapper around a field type with constraints (email, URL, UUID, enum) | metadata + validation |

Two things follow that matter for #7.

**First, it is a dataset-backed object model, not an RDF store.** The only relation to RDF/OWL is acknowledged in the docs: "Data types in Foundry are inspired by similar concepts in RDF, OWL and XSD" ([Types reference](https://www.palantir.com/docs/foundry/object-link-types/type-reference/)). No triple store, SPARQL endpoint, or external OWL import is documented. "Ontology" here means *typed objects plus behaviour*, not *a logical theory*.

**Second, actions are first-class and that is the differentiator.** An action is "a single transaction that changes the properties of one or more objects" with validation, parameters, submission criteria, notifications, webhooks and a writeback dataset ([Action types](https://www.palantir.com/docs/foundry/action-types/overview/), accessed 12 Dec 2026). The ontology is therefore a write surface, not just a read schema. That is the thing no open-source comparable offers out of the box ([§5](#5-open-source-comparables-what-each-is-and-what-it-lacks)).

### 1.2 How it is authored

- **Ontology Manager** is the authoring UI; ontologies are containers with branching and proposal review ([Ontologies overview](https://www.palantir.com/docs/foundry/ontologies/ontologies-overview/), linked from the docs nav, accessed 12 Dec 2026).
- **Export/import is a proprietary JSON working state**, and Palantir warns against depending on it: "You should not depend on the exported JSON schema as it may change over time." Conditional-formatting rules cannot be imported into a different ontology ([Export, edit, and import an Ontology](https://www.palantir.com/docs/foundry/ontology-manager/export-import/), accessed 12 Dec 2026). That is a concrete, checkable portability limit.
- **Ontology-as-code** exists, but through Palantir's own SuperRepo/OSDK mechanism, not an open schema language ([OSDK overview](https://www.palantir.com/docs/foundry/ontology-sdk/overview/), accessed 12 Dec 2026).
- **OSDK** generates typed clients for TypeScript, Python, Java, and an OpenAPI spec, scoped to the subset of the ontology the app may touch ([OSDK overview](https://www.palantir.com/docs/foundry/ontology-sdk/overview/)).

### 1.3 How it reaches agents: two MCP servers, deliberately separated

Palantir is the most mature example in the set and the clearest statement of a pattern the others are converging on: **builder access and consumer access are different products**.

**Palantir MCP (PMCP) — for builders.** "70+ tools for building and modifying ontology types (object types, link types, action types), but cannot write actual ontology data." It also runs transforms, searches documentation and edits Developer Console applications ([Ontology MCP overview](https://www.palantir.com/docs/foundry/ontology-mcp/overview/), accessed 12 Dec 2026; [Palantir MCP overview](https://www.palantir.com/docs/foundry/palantir-mcp/overview/), accessed 12 Dec 2026).

**Ontology MCP (OMCP) — for consumers.** A Developer Console application *becomes* an MCP server. The mapping is mechanical ([Sample architecture](https://www.palantir.com/docs/foundry/ontology-mcp/sample-architecture/), accessed 12 Dec 2026):

| Ontology resource | MCP shape |
|---|---|
| Object types in the app | reachable through **a SQL tool** that queries the exposed object types |
| Each action type | **its own MCP tool**, so the agent invokes one predefined action |
| Query functions | **their own tools** |
| AIP Logic functions / chatbots | **agents as tools** |

The docs show generated names like `search-osdk-todo-task` and `create-osdk-todo-task` ([MCP tools and agent configuration](https://www.palantir.com/docs/foundry/ontology-mcp/mcp-tools-and-agent-configuration/), accessed 12 Dec 2026). Tool descriptions are editable in Ontology Manager specifically to steer agent choice — "provide specific guidance to AI agents about when and how to use each action". The same page documents wiring OMCP into Claude Skills, Microsoft Copilot Studio and Adaptive Cards.

**Auth and scoping are the platform's own.** OMCP uses the Developer Console application's OAuth 2.0 configuration — authorization-code for user-acting agents, client-credentials for service-to-service — with no separate MCP auth system. Access is the intersection of the signed-in user's Foundry permissions, the OAuth scopes, and (for restricted apps) the app's resource/operation restrictions and marking restrictions ([Authentication and authorization](https://www.palantir.com/docs/foundry/ontology-mcp/authentication-and-authorization/), accessed 12 Dec 2026). On **3 December 2026** Palantir added *user-scoped* OMCP servers that skip per-resource app configuration and rely purely on Foundry permissions, with markings still excludable ([December 2026 announcements](https://www.palantir.com/docs/foundry/announcements/2026-12/), published 2026-12-03).

**The AIP layer above it.** AIP Logic, Chatbot Studio and Evals build agents "on top of the Ontology and developer toolchain" ([AIP overview](https://www.palantir.com/docs/foundry/aip/overview/), accessed 12 Dec 2026). AIP's framing is decision-centric: data, logic, action, security, with agents and humans using the same governed primitives ([Why create an Ontology?](https://www.palantir.com/docs/foundry/ontology/why-ontology/), accessed 12 Dec 2026). That page is argumentative product positioning, not documentation of mechanism; treat its claims about "decision lineage" as marketing until independently verified.

### 1.4 Proprietary versus standard

| Layer | Status |
|---|---|
| Object/link/action/function/interface model | proprietary |
| Storage (Foundry datasets, object storage, writeback) | proprietary |
| Export format (Ontology JSON) | proprietary and explicitly unstable |
| OSDK / generated clients | proprietary, emits OpenAPI |
| OAuth 2.0 | standard |
| MCP | standard |
| OpenAPI | standard |

Palantir therefore proves the category is real and that agents can read *and write* an ontology through MCP. It does not prove that an ontology is portable, and its own documentation says it is not.

---

## 2. Microsoft Fabric / OneLake: ontology as a semantic layer over bound data

### 2.1 What OneLake has to do with it

Nothing directly. OneLake is the storage layer — "the data foundation for all Microsoft Fabric items" ([What is Fabric IQ?](https://learn.microsoft.com/en-us/fabric/iq/overview), accessed 12 Dec 2026). The ontology is a **Fabric IQ item**, and Fabric IQ was announced in preview at Ignite in November 2025 as an extension of "the unified semantic layer already provided by Power BI" ([Ignite 2025 Book of News](https://news.microsoft.com/ignite-2025-book-of-news/), November 2025).

So the ticket's phrase "OneLake ontology" names a storage product plus a semantic item; there is no ontology *in* OneLake.

### 2.2 The model

An ontology item defines "entity types, properties, relationships, rules, and metrics", with namespaces, inheritance, shared properties and named versions, and **binds** them to enterprise data ([What is ontology?](https://learn.microsoft.com/en-us/fabric/iq/ontology/overview), accessed 12 Dec 2026).

The critical sentence for the category:

> "It stores and serves ontology definitions and bindings (**it isn't itself a general-purpose data-query engine**). Agent and visualization experiences use the ontology as context and execute against the appropriate bound data sources."
> — [What is ontology?](https://learn.microsoft.com/en-us/fabric/iq/ontology/overview)

Bindings can point at semantic models, lakehouses, eventhouses, warehouses, SQL databases, mirrored databases, and OneLake shortcuts/views. Source data stays where it is; the ontology is a virtual context layer. **Rules are natural-language statements** linked to concepts — not machine-checkable constraints. **Metrics are DAX measures owned by a Power BI semantic model**, carried into ontology context so agents reuse them.

Graph is optional and has two layers: a schema graph is created automatically with the ontology item, but instance data is materialised only on opt-in, and "the graph isn't required, and Fabric doesn't materialize it without your input" ([Materialize a graph](https://learn.microsoft.com/en-us/fabric/iq/ontology/how-to-use-ontology-graph), accessed 12 Dec 2026; [Glossary](https://learn.microsoft.com/en-us/fabric/iq/ontology/resources-glossary), last updated 2026-09-29).

### 2.3 RDF/OWL is an import/export convenience, not the model

Fabric can import `.ttl`, `.rdf` or `.owl` into an **empty** ontology and export to Turtle or RDF/XML. The mapping is a documented subset ([Import and export ontologies](https://learn.microsoft.com/en-us/fabric/iq/ontology/how-to-import-export), accessed 12 Dec 2026):

- `owl:Class` → entity type; `owl:ObjectProperty` → relationship type; `owl:DatatypeProperty` → property only if `rdfs:domain` resolves, otherwise skipped.
- labels/comments/`altLabel` → display name, description, synonym.
- multiple inheritance collapses to one parent; unsupported data types become strings.
- **OWL restrictions are not imported and "aren't reported separately."**

The docs are unusually honest about the consequence: "A Preserved status or 100% import success doesn't guarantee that all source semantics were retained." That is the single best evidence for the portability claim in [§6](#6-the-checkable-gap).

### 2.4 Agent surface

Each ontology item can act as an MCP server at a data-plane URL of the form `https://api.fabric.microsoft.com/v1/mcp/dataPlane/workspaces/<workspace>/items/<item>/ontologyEndpoint` ([Consume ontology as an MCP server](https://learn.microsoft.com/en-us/fabric/iq/ontology/how-to-use-ontology-mcp-server), last updated 2026-12-04). Documented caveats:

- the endpoint URL "is subject to change"; consumers should not hardcode it;
- **Service Principal access is not supported** ("due to a known issue");
- a paid F2+ capacity is required.

The documented tool set is **two tools**: `list_ontology_entity_types` and `search_ontology` ([Create an Ontology agent in Copilot Studio](https://learn.microsoft.com/en-us/fabric/iq/ontology/how-to-create-agent-copilot-studio), accessed 12 Dec 2026). No write/action tool is documented. Microsoft's own MCP-server catalogue describes the server as giving "the business entities, relationships, and definitions from an ontology" ([Fabric MCP servers list](https://learn.microsoft.com/en-us/rest/api/fabric/articles/mcp-servers/fabric-mcp-servers-list), accessed 12 Dec 2026) — read-oriented, not an action surface.

Above MCP there is a family of consumers ([Agent integration](https://learn.microsoft.com/en-us/fabric/iq/ontology/concepts-agent-integration), accessed 12 Dec 2026): the built-in ontology agent (queries via DAX, KQL, SQL or GQL), Fabric data agent, Fabric operations agent, Foundry IQ agent (ontology as a knowledge source), Copilot Studio, and custom agents over MCP. This is the broadest *host* coverage in the set and the narrowest *tool* surface.

**Preview churn is a category fact.** The "old experience" of ontology retires on 31 January 2027, and Microsoft instructs users to migrate ([What is ontology?](https://learn.microsoft.com/en-us/fabric/iq/ontology/overview)). A product whose model changed within a year is a warning for anyone building on a vendor ontology as a stable artifact.

---

## 3. Databricks, Snowflake, SAP: three more meanings of "ontology"

### 3.1 Databricks — Genie Ontology is a retrieval-context layer, not a schema

Databricks shipped **Genie Ontology** in public preview on **4 June 2026**, enabled it by default on **6 August 2026**, and made ontology snippets available to all customers on **13 August 2026** ([AI/BI and Genie One release notes 2026](https://docs.databricks.com/aws/en/ai-bi/release-notes/2026), entries dated 2026-06-04, 2026-08-06, 2026-08-13).

It combines two things ([Genie Ontology docs](https://docs.databricks.com/aws/en/genie/genie-ontology), accessed 12 Dec 2026):

- **Modeled knowledge** — "context that you define, govern, and certify through Unity Catalog semantics features such as metric views, domains, Pages, and certification."
- **Learned knowledge** — "a map of snippets that Genie automatically extracts and maintains from your existing assets and usage, including metric views, dashboards, SQL queries, and Genie Agents", plus queries external tools such as dbt run.

Snippets carry an authority score, are gated by Unity Catalog permissions, and are ranked and conflict-resolved at question time. You cannot edit a learned snippet; you override it by adding modeled knowledge. The page never defines entity types, relationships, classes or properties. **This is not a graph and not a schema** — it is a governed retrieval index over business definitions, with an LLM maintaining the index.

The agent surface is the **Genie One MCP server**: a natural-language question in, an answer plus SQL and citations out. Tools documented in the Python example are `genie_ask` and `genie_poll_response`, with `conversation_id` for follow-ups. It is served over Streamable HTTP at a Unity Gateway URL, accepts a Databricks bearer token, enforces Unity Catalog permissions, and the older Beta endpoint is retired on 30 November 2026 ([Genie One MCP server](https://docs.databricks.com/aws/en/agents/mcp-tools/genie-mcp), accessed 12 Dec 2026). An agent calling it cannot inspect the ontology, enumerate entity types or traverse relationships; it can only ask questions.

### 3.2 Snowflake — Business Ontology is a governed glossary with a graph underneath

Snowflake's **Business Ontology** is a Horizon Catalog preview; the page is labelled "Preview Feature — Open" ([Business Ontology](https://docs.snowflake.com/en/user-guide/snowflake-horizon/business-ontology), accessed 12 Dec 2026).

Model:

- Nodes are typed: **term, metric, entity, dimension, policy**.
- Nodes connect by **relationships** (e.g. `Order has part Line Item`).
- Nodes bind to real assets through **representations**: a table, view, column, or a specific part of a Semantic View (entity, dimension, fact, metric, derived metric, variable, relationship).
- Lifecycle: draft → approved → deprecated. "Only approved nodes are treated as canonical and served to Cortex."

Snowflake states the boundaries more plainly than any other vendor:

> "In industry terms it's a business glossary with a pragmatic ontology underneath … **It isn't a formal OWL inference engine, a standalone knowledge graph database, or an operational action layer.**"
> — [Business Ontology](https://docs.snowflake.com/en/user-guide/snowflake-horizon/business-ontology)

The three context layers are explicitly separated: **Business Ontology** (meaning across models), **Semantic Views** (executable metrics per domain), **Cortex Sense** (AI-derived context for unmodelled data) ([Business Ontology](https://docs.snowflake.com/en/user-guide/snowflake-horizon/business-ontology); [Semantic views](https://docs.snowflake.com/en/user-guide/views-semantic/overview), accessed 12 Dec 2026).

Agent access is not an ontology MCP. It is the **Snowflake-managed MCP server**, where you declare tools of type `CORTEX_ANALYST_MESSAGE`, `CORTEX_SEARCH_SERVICE_QUERY`, `CORTEX_AGENT_RUN`, `SYSTEM_EXECUTE_SQL`, `GENERIC` (UDFs/procedures) or `CODING_AGENT`, with Snowflake OAuth or External OAuth and per-tool RBAC ([Snowflake-managed MCP server](https://docs.snowflake.com/en/user-guide/snowflake-cortex/cortex-agents-mcp), accessed 12 Dec 2026). The ontology is reached indirectly, through the semantic views and Cortex agents that consume it.

### 3.3 SAP — an actual RDF knowledge graph, and no public MCP

SAP is the only incumbent whose ontology is RDF at rest. The SAP HANA Cloud Knowledge Graph engine "uses knowledge graphs based on RDF (Resource Description Framework) and the SPARQL query language", supports SPARQL–SQL interoperability, and stores triples natively ([SAP HANA Cloud Feature Scope Description 2026 QRC1, §3.2.3](https://help.sap.com/doc/feature-scope-description-for-sap-hana-cloud-2026-qrc1/hanacloud/en-US/Feature_Scope_Description_SAP_HANA_Cloud_en_2026_QRC1.pdf), 2026).

SAP's architecture guidance describes the graph as the semantic backbone: it links natural-language input to "API and service metadata", "business semantics", "data product metadata" and "customer-specific extensions", and the long-term vision is "a customer-specific knowledge graph with a shared enterprise ontology" where domain graphs connect through shared concepts ([Foundation Layer, SAP Architecture Center](https://architecture.learning.sap.com/docs/ai-native-north-star-architecture/foundation-layer), last updated 2026-10-23).

**SAP BDC Ontology Manager** — announced at TechEd Berlin on **29 October 2026** — creates "domain-specific views of SAP Knowledge Graph for applications, agents, or defined business scenarios" ([SAP News, 29 Oct 2026](https://news.sap.com/2026/10/sap-lakehouse-new-data-fabric-innovations-sap-bdc-autonomous-enterprise)). It is **beta planned for November 2026**, with general availability "planned for Q1 2027" for the expanded Knowledge Graph capabilities ([SAP TechEd 2026 Innovation News Guide](https://www.sap.com/topics/events/teched/innovation-news-guide-2026), October 2026). The SAP product page is marketing — "avoid hallucinations", "pre-populated knowledge graphs" — and gives no data model ([SAP Knowledge Graph product page](https://www.sap.com/products/artificial-intelligence/knowledge-graph.html), accessed 12 Dec 2026).

The agent story is the most closed of the five, and SAP says so:

> "SAP uses MCP **internally** to provide Joule Agents with semantically enriched access to SAP business capabilities, including domain knowledge from SAP Knowledge Graph. … For external interoperability between vendors and third-party agents, SAP prioritizes A2A over direct MCP server exposure."
> — [Build AI Agents on SAP Business AI Platform, SAP Architecture Center](https://architecture.learning.sap.com/docs/golden-path/ai-golden-path/build-and-deliver/build-ai-agents), accessed 12 Dec 2026

So SAP has the most standards-native *storage* model and the least agent-accessible *service* model. Its ontology is reachable through Joule, not through a documented MCP endpoint.

### 3.4 The five side by side

| | Palantir Foundry | Microsoft Fabric IQ | Databricks Genie | Snowflake Business Ontology | SAP BDC / Knowledge Graph |
|---|---|---|---|---|---|
| **What "ontology" is** | object/link/action model over datasets | entity/relationship semantic model bound to sources | modeled knowledge + learned snippets | glossary nodes + relationships + asset bindings | RDF triples in HANA + curated domain views |
| **Formal schema** | proprietary typed model; no OWL | proprietary entity types; OWL subset in/out | none (metric views, Pages, certification) | typed nodes; no OWL | RDF/RDFS/OWL-capable; SPARQL |
| **Reasoning** | none formal | none documented | none | explicitly none | RDF entailment possible; app-level semantics |
| **Portable export** | JSON, unstable, same-ontology only | TTL/RDF, lossy (OWL restrictions dropped) | not documented | not documented | RDF (in HANA) |
| **Agent surface** | MCP: SQL reads, per-action writes, functions | MCP: 2 read/search tools | MCP: NL Q&A only | MCP: Cortex tools, not the ontology | Joule; MCP internal; A2A external |
| **Runs on** | Foundry | Fabric capacity + OneLake | Databricks + Unity Catalog | Snowflake + Horizon | HANA Cloud / BDC |

---

## 4. The agent-facing layer, compared

The question "how does the ontology reach an LLM" now has a near-uniform answer at the transport level — **MCP over HTTP, usually with OAuth or bearer credentials** — and five different answers at the semantic level.

| System | MCP server | Tools operate on | Write? | Per-caller scope | Notable limit |
|---|---|---|---|---|---|
| Palantir OMCP | yes, per Developer Console app | object types (SQL), each action, query functions, agents | **yes, via actions** | Foundry permissions + scopes + app restrictions + markings | requires Foundry enrollment and app config |
| Palantir PMCP | yes | 70+ builder tools over ontology *types*, datasets, transforms | modifies schema, not data | developer credentials | builder-only; not a consumer surface |
| Fabric ontology MCP | yes, per ontology item | `list_ontology_entity_types`, `search_ontology` | not documented | Fabric/Entra permissions | no service principal; URL may change; F2+ capacity |
| Databricks Genie One MCP | yes, `system.ai.genie_one_mcp` | natural-language question → answer/SQL/citations | no | Unity Catalog + Unity Gateway OAuth | no schema or traversal tools |
| Snowflake managed MCP | yes, `CREATE MCP SERVER` | Cortex Analyst / Search / Agents / SQL / UDFs | depends on tool | OAuth + RBAC per tool | ontology not directly exposed |
| SAP | no public endpoint | — | — | Joule/A2A | MCP "internal"; A2A preferred externally |
| GraphDB 11.5 | yes, `/mcp` | SPARQL, full-text, IRI/similarity search, schema extraction, prompts | query only | GraphDB repository ACLs | proprietary product |
| TerminusDB | HTTP MCP **enterprise-only**; stdio community | schema, query, write, git, admin | yes | API key/JWT (HTTP) | remote MCP is a paid feature |
| TrustGraph | yes, bearer token | ontology RAG retrieval flows | ingest | bearer | Python multi-service stack ([02 §1.7](02-graphrag-landscape.md)) |
| `ontorag` | yes, two servers | KG + ontology catalog | ingest | not documented | experimental, Python ([02 §1.8](02-graphrag-landscape.md)) |

Three observations that a product decision can use:

1. **There is no "semantic layer protocol."** Every vendor exposes its own resource taxonomy through MCP tool names and descriptions. The closest thing to a standard is MCP's `server/discover.instructions` free text plus tool metadata ([04 §2](04-mcp-agent-consumption.md)). A generic service that defines a *conventional* tool vocabulary for ontologies would be inventing a de facto standard, not implementing one.
2. **Read-heavy vs write-capable is the real product split.** Palantir and TerminusDB let an agent change state; Fabric, Databricks and (for ontology nodes) Snowflake do not. Write access is where governance cost lands, and it is why Palantir's MCP work is mostly permissions engineering.
3. **The tool surface tracks the underlying engine, not the ontology.** Palantir exposes SQL because object sets are queried like tables; GraphDB exposes SPARQL because it is a triple store; Databricks exposes questions because Genie is a QA engine. An ontology-aware tool surface (`find_types`, `describe_type`, `find_entities`, `traverse`, `validate`) exists nowhere as a first-class convention — only as ad-hoc tools in GraphDB, Memgraph and proto-okn ([04 §5](04-mcp-agent-consumption.md)).

---

## 5. Open-source comparables: what each is, and what it lacks

Repository metadata is from the GitHub API on 12 December 2026; versions are the latest release on that date unless stated.

| Project | Licence | Model / engine | First-party MCP? | What it is | What it lacks as a *generic agent-facing* service |
|---|---|---|---|---|---|
| **Apache Jena / Fuseki** 6.3.0 | Apache-2.0 | RDF, SPARQL 1.1, TDB2, OWL reasoners, SHACL | **no** (community `mcp-jena`, 9★, MIT) | complete Java RDF framework + SPARQL server with Shiro auth | JVM service to operate; no agent tool surface; no ontology upload workflow; dataset configuration, not self-service tenancy |
| **Oxigraph** 0.5.14 | Apache-2.0 | RDF, SPARQL 1.1, RocksDB | **no** (community `mcp-server-oxigraph`, 5★, MIT) | Rust graph database + SPARQL HTTP server; single binary | no built-in auth (README recommends nginx basic auth), no SHACL, no reasoning, no MCP |
| **Eclipse RDF4J** 6.1.0 | BSD-3-Clause | RDF, SPARQL, SHACL | no | Java library/server framework | library, not a service; no agent layer |
| **Ontotext GraphDB** 11.5 | proprietary (free edition is non-commercial, 2 concurrent queries) | RDF, SPARQL, OWL/RDFS reasoning, SHACL | **yes**, built-in `/mcp` | commercial RDF database with LLM tools | not open source; free edition non-commercial and limited; Java + licence install; vendor platform |
| **Stardog** | proprietary (Essentials/Enterprise) | RDF, SPARQL, reasoning, virtualization | **yes**, via Voicebox | commercial knowledge-graph platform with NL→SPARQL | not open source; Voicebox is a licensed add-on; self-managed or cloud |
| **Neo4j neosemantics (n10s)** 2025.06.1 | Apache-2.0 | RDF import/export into Neo4j LPG; SHACL; limited inferencing | no | Neo4j Labs plugin | not a service; requires Neo4j; RDF is a bolt-on; no MCP |
| **TerminusDB** 12.0.9 | Apache-2.0 | JSON-LD document graph, WOQL, datalog, git-like versioning | **yes**, but HTTP MCP is enterprise-only; stdio is community | versioned knowledge-graph database | remote agent access is paid; Prolog runtime; its schema is TerminusDB's, not arbitrary OWL |
| **QLever** 0.7.0 | Apache-2.0 | RDF, SPARQL 1.1, very fast | no | research/engineering SPARQL engine | no auth, no MCP, no ontology tooling; index-build deployment model |
| **Blazegraph** | GPL-2.0 | RDF/SPARQL | no | formerly popular triplestore | archived April 2023; dead |
| **Virtuoso Open Source** | GPL-2.0 | RDF/SPARQL, SQL/relational | no | multi-model RDBMS | heavy; no agent layer; GPL |

### 5.1 The two that look closest, and why they are not the gap

**GraphDB** is the feature match: it ships an MCP server on the same HTTP port as the database, exposing repository listing, full-text search, IRI discovery, retrieval search, autocomplete, similarity search, SPARQL, ontology schema extraction and similarity-options discovery, plus administrator-defined MCP prompts that embed SPARQL templates as resources ([Using GraphDB's LLM tools with external clients](https://graphdb.ontotext.com/documentation/11.5/using-graphdb-llm-tools-with-external-clients.html), GraphDB 11.5 docs, accessed 12 Dec 2026). It supports Streamable HTTP and legacy SSE, and enforces repository ACLs. This is a better agent surface than most of the SaaS incumbents.

But: it is proprietary. GraphDB is "offered under several different licenses, including a free-to-use non-commercial option"; GraphDB Free "supports a limit of two concurrent queries", and from version 11.0 "you must first request a free license … and manually install it before use" ([Licensing](https://graphdb.ontotext.com/documentation/11.5/licensing.html), accessed 12 Dec 2026). The MCP page does not state which editions include MCP. It is a Java server with a repository-administration model, not a single binary you point at a schema file.

**TerminusDB** is the open-licence match, and its MCP implementation is explicit about the commercial boundary. The source comment reads:

> "HTTP: POST /api/mcp, stateless streamable-HTTP, application/json. **Enterprise-only**: routes register only under `TERMINUSDB_ENTERPRISE`. … stdio: `terminusdb mcp` … **Community. No port is opened.**"
> — [`builtin_plugins/mcp.pl`](https://github.com/terminusdb/terminusdb/blob/main/builtin_plugins/mcp.pl), accessed 12 Dec 2026

That is a vendor betting that *remote* agent access is the paid feature. It is also direct evidence that the category gap is real and commercially interesting.

**Jena and Oxigraph** are the "just add MCP" cases. Neither project documents an MCP server; the only ones found are third-party wrappers with single-digit stars ([`ramuzes/mcp-jena`](https://github.com/ramuzes/mcp-jena), 9★, last push 2025-06-02; [`identimoji/mcp-server-oxigraph`](https://github.com/identimoji/mcp-server-oxigraph), 5★, last push 2025-11-06). A weekend wrapper is not a service: it inherits the engine's auth story (Oxigraph has none; Fuseki's Shiro is per-server), its single-tenant deployment model, and raw SPARQL as the only tool.

### 5.2 What "lightweight" buys and does not

Oxigraph is the strongest primitive for a Rust service: embedded library, SPARQL 1.1, RDF 1.1, RocksDB, single binary, Apache-2.0, actively released (0.5.14 on 9 December 2026) ([README](https://github.com/oxigraph/oxigraph), accessed 12 Dec 2026). It gives storage and query, and nothing above them. The missing layers are exactly the product: authentication, tenancy, schema lifecycle, validation, typed tools, result shaping ([04 §4](04-mcp-agent-consumption.md)), and an install story ([17](17-distribution-install.md)).

---

## 6. The checkable gap

### 6.1 Claims that do **not** survive

These are worth stating because they are the obvious pitches, and each is false:

- **"No one exposes ontologies to agents over MCP."** False. Palantir ships two servers; Fabric, Databricks, Snowflake, GraphDB, TerminusDB and TrustGraph all ship one.
- **"Open-source graph databases have no MCP."** False for TerminusDB (stdio, enterprise HTTP) and for the Python ontology-first projects (TrustGraph, `ontorag`). True for Jena and Oxigraph first-party.
- **"Vendors' ontologies are just property graphs."** Half-true. Palantir and Fabric are object/entity models, Databricks is a text/snippet index, Snowflake is a typed glossary, SAP is RDF. Calling them all property graphs hides the differences that matter.
- **"An open service would win on features."** Not established. GraphDB's MCP tool surface is already broader than Fabric's, and Palantir's write path has no open equivalent.

### 6.2 The claim that survives

> **G1.** As of 12 December 2026, no OSI-licensed project ships a **single self-contained artifact** that serves a **user-supplied RDFS/OWL/SHACL bundle** to agents over an **authenticated remote MCP endpoint** with **ontology-aware tools**, without a JVM, Python/Prolog runtime, external database, or vendor cloud.

Definitions, so the claim can be checked rather than argued:

- *single self-contained artifact* — one process/binary; no sidecar database, message bus, or language runtime to install;
- *user-supplied bundle* — an arbitrary schema file, not a fixed domain model compiled into the product;
- *authenticated remote MCP* — Streamable HTTP with per-caller credentials, not stdio, not nginx basic auth as the only option;
- *ontology-aware tools* — at least schema search/describe, typed entity/relationship query, and validation; raw SPARQL alone does not qualify.

**Falsification test.** Find one repository that satisfies all four. The nearest candidates and the clause each fails:

| Candidate | Fails |
|---|---|
| Oxigraph | no MCP, no auth, no SHACL/validation |
| Jena/Fuseki | not self-contained (JVM), no first-party MCP |
| TerminusDB | remote MCP enterprise-only; Prolog runtime; schema is its own |
| GraphDB | not OSI-licensed |
| Stardog | not OSI-licensed |
| TrustGraph | Python multi-service stack; tools are fixed RAG flows, not generic typed query |
| `ontorag` | Python, experimental, not a single artifact |
| n10s | not a service; requires Neo4j |

Supporting claims, each independently checkable:

> **G2.** Every incumbent's ontology is non-portable in practice: the authoritative definition only executes inside the vendor's platform. Fabric drops OWL restrictions on import and warns that 100% import success does not mean semantics were retained; Palantir tells users not to depend on its JSON schema and blocks cross-ontology import of some rules; Snowflake binds every node to Snowflake assets; Databricks derives its ontology from Unity Catalog assets; SAP's graph lives in HANA.
>
> **G3.** Agent access to an incumbent ontology is mediated by the vendor's identity and query engine. There is no incumbent where an agent can be pointed at *just the schema* and query it; every path requires platform credentials (Foundry, Entra/Fabric capacity, Unity Catalog workspace, Snowflake account, Joule).

### 6.3 What would make the gap *not* real

- Oxigraph or Jena shipping a first-party, authenticated MCP server with a schema-tool convention. That would collapse G1 to "packaging", which is still a product but a weaker one.
- A funded open project (e.g. a TrustGraph release) becoming a single-binary, schema-first service rather than a pipeline platform.
- A standards body defining a conventional ontology tool vocabulary over MCP, which would make the tool layer commoditised before this service ships.

### 6.4 Evidence for #19

What would show the category gap is real, rather than assumed:

1. **A registry census.** Query the official MCP registry, Glama and Smithery for servers tagged `rdf`, `sparql`, `ontology`, `knowledge-graph`; record licence, transport, auth and tool list. Prediction under G1: zero satisfy all four clauses; several are stdio wrappers.
2. **Demand signal that distinguishes "no demand" from "no packaging".** Star counts alone are ambiguous: `mcp-jena` at 9★ and `mcp-server-oxigraph` at 5★ could mean nobody wants it or nobody can install it. Look for install attempts (downloads, Docker pulls), issues asking for auth/remote transport, and forum threads asking how to connect Claude to a local `.ttl` file.
3. **Vendor pricing as revealed preference.** TerminusDB gating HTTP MCP to Enterprise, GraphDB bundling MCP into a commercial product, and Palantir shipping two MCP servers are three independent bets that agent access to an ontology is worth money. That is stronger evidence than survey answers.
4. **A time-boxed build spike.** Implement the G1 minimum on Oxigraph + a Rust MCP SDK: load one OWL/SHACL bundle, expose `find_types`/`describe_type`/`find_entities`/`traverse`, add bearer auth and per-caller scoping. If it lands in days, the gap is distribution and design, not research; the project's claim should be "the missing packaging", not "a new capability".
5. **A portability test.** Round-trip a small ontology with `owl:Restriction`, multiple inheritance and datatype properties through Fabric import/export and Palantir JSON export. If restrictions vanish (Fabric says they do), G2 is demonstrated with a reproducible artefact.

---

## 7. Category language: what the words actually mean

The ticket asks how vendor language maps to data models. It maps badly, and consistently in the vendor's favour.

| Word | Who uses it | What it actually is there | What the word implies but is not true |
|---|---|---|---|
| **Ontology** | all five | Palantir: object/action model. Fabric: entity/relationship semantic model. Databricks: snippets + metric views. Snowflake: typed glossary. SAP: RDF graph. | that there is a shared formal schema, or that the artifact is portable |
| **Semantic layer** | Microsoft, Snowflake, Databricks, Stardog | a query/metric abstraction over physical tables (Power BI measures, Semantic Views, metric views) | that it contains entities, relationships or instance data |
| **Knowledge graph** | SAP, Stardog, GraphDB, Neo4j, Databricks marketing | SAP/GraphDB/Stardog: an RDF triplestore with SPARQL. Databricks: a retrieval index. Palantir: rarely used. | that the graph is queryable as a graph by an agent |
| **Digital twin** | Palantir explicitly; SAP in manufacturing contexts | an operational model with state, actions and writeback | that there is simulation or physical-asset synchronisation; Palantir documents the write path, the others do not |
| **Context layer** | Microsoft ("universal context layer"), Databricks | whatever is retrieved into the prompt | that it is a schema, or that it is inspectable |
| **Business ontology** | Snowflake, SAP | Snowflake: glossary + typed nodes + bindings. SAP: domain views over the KG. | that it is OWL or inference-capable; Snowflake says it is not |

Three practical consequences:

1. **Do not adopt the incumbents' words.** "Ontology", "semantic layer" and "knowledge graph" each carry a different promise at each vendor. A generic service should name its artifact precisely (schema bundle? ontology document?) and say which standard it accepts.
2. **"Semantic layer" is the BI/metrics job, and it is a different product.** If this service says "semantic layer", buyers will expect DAX/metric-view behaviour and warehouse execution. It is not that ([§8](#8-decision-inputs-for-7)).
3. **"Digital twin" is the operational job.** It implies writeback, state synchronisation and action governance — Palantir's territory. A read-mostly ontology service should refuse the label.

---

## 8. Decision inputs for #7

Not decisions. The facts #7 has to fit when it says what this service deliberately is not.

### 8.1 Candidate non-goals, each with the incumbent that owns the job

1. **Not an ontology authoring IDE or code-generation SDK.** Palantir's PMCP has 70+ builder tools and OSDK generates typed clients; Fabric has an ontology agent that proposes changes; Snowflake's steward lifecycle runs in Snowsight/CoCo. Authoring is a staffed, UI-heavy role ([03 §6.2](03-ontology-in-practice.md)). This service should *consume* a schema bundle, not be where it is written.
2. **Not an operational action/writeback system.** Palantir action types, submission criteria, side effects and writeback datasets; SAP's "business actions … defined on ontology concepts"; TerminusDB writes. Actions encode domain logic and permissions that a generic service cannot own. If write is in scope at all, it should be data writes under a schema, not modelled business actions.
3. **Not a BI semantic/metrics layer.** Fabric metrics are DAX measures owned by Power BI; Snowflake Semantic Views execute metrics; Databricks metric views are Unity Catalog objects. Do not compute revenue. Serve the concepts and instances that metrics are defined over.
4. **Not a data catalog, virtualization or governance layer.** OneLake bindings, Unity Catalog, Horizon, BDC data products: all of them inherit permissions, lineage and freshness from a platform. A generic service has no connectors and no entitlement graph; per-caller scoping has to come from its own auth model ([04 §3](04-mcp-agent-consumption.md)).
5. **Not an OWL DL reasoner.** None of the five sells general OWL DL inference as part of the ontology product: Snowflake says explicitly it is not an inference engine, Palantir documents no formal entailment, and Fabric imports a lossy subset. GraphDB and Stardog do reasoning, and that is their product. The evidence in [03 §5](03-ontology-in-practice.md) says SHACL-style validation is the tractable layer; claim validation, not entailment.
6. **Not a digital twin or system of record.** Palantir's framing is decision-centric and real-time; it owns writeback and state. A service that answers "which tests cover requirement X" is an evidence service, not a twin.
7. **Not a vendor cloud with a proprietary object model.** The incumbents' value is partly lock-in: Foundry datasets, OneLake, Unity Catalog, Horizon, HANA. An open service whose schema only runs inside itself would reproduce the problem it is answering.
8. **Not an LLM extraction pipeline as the core product.** The incumbents' ingest is platform-native (Foundry pipelines, Power BI semantic models, Unity Catalog assets, Snowflake tables, SAP data products). Graph-RAG extraction is a crowded, well-documented technique ([02](02-graphrag-landscape.md)); if the service owns ingest, that is a scope decision for #7, not a category requirement.
9. **Not a general SPARQL endpoint.** Jena/Fuseki, Oxigraph, QLever and GraphDB already are. A generic service that exposes only SPARQL has no agent-facing reason to exist; its tools must operate on ontology concepts, not query strings ([04 §5](04-mcp-agent-consumption.md)).
10. **Not a standards body.** No "semantic layer protocol" or ontology-tool convention exists. Shipping one is a design choice that other clients will not infer; it must be documented in `server/discover.instructions` and tool descriptions, and treated as a convention, not a standard.

### 8.2 The minimum bar to be credible against this set

If the service claims the G1 gap, it has to demonstrate:

- **BYO schema**: loads an arbitrary RDFS/OWL/SHACL bundle from the user, not a built-in domain model; reports what it dropped or could not represent (the Fabric lesson).
- **Ontology-aware tools**: schema search → describe → typed entity/relationship query → validation, with bounded results and a `total/returned/truncated` envelope ([04 §4](04-mcp-agent-consumption.md)).
- **Remote, authenticated MCP**: Streamable HTTP `2026-07-28`, OAuth 2.1 resource-server behaviour, per-caller scopes; stdio only as a local harness ([04 §3, §8](04-mcp-agent-consumption.md)).
- **Portability**: the authoritative ontology is a file the user owns, exportable without proprietary loss.
- **Self-contained deployment**: one artifact, no external DB or runtime — the property that separates it from Jena, GraphDB, TerminusDB and TrustGraph.
- **Honest absence**: no actions, no metrics, no catalog, no reasoner, stated in the product's own words.

### 8.3 Questions this report leaves to #7

- **Ingest.** Does the service own extraction (documents → triples), or only serve a graph someone else built? The incumbents all own ingest because they own the platform; an open service can choose either, and the choice decides whether it competes with GraphRAG pipelines or with graph stores.
- **Write.** Read-only is the cheap, safe, Fabric/Databricks-shaped choice. Palantir and TerminusDB show write is valuable and expensive. If write is deferred, say so; if included, it needs a transaction and permission model ([03 §4](03-ontology-in-practice.md)).
- **Schema scope.** RDFS-only, RDFS+SHACL, or OWL-subset? Each buys a different class of user, and the import-fidelity promise depends on it ([03 §1, §6](03-ontology-in-practice.md)).
- **Tenancy.** The incumbents get per-user scoping from a platform identity system. A local-first service may have one user; a remote one needs the OAuth model in [04 §3](04-mcp-agent-consumption.md). #17 already found no MCP multi-tenancy primitive ([17](17-distribution-install.md)).

### 8.4 One-sentence positioning this evidence supports

> An open, self-contained ontology service that any agent can point at a schema and corpus — not a platform, not a semantic layer, not a reasoner, not an action system.

The incumbents own the platform, the metrics and the actions. The unowned position is the portable schema-and-corpus service, and the evidence says it is unowned because it is unglamorous, not because it is technically hard.

---

## Sources

All URLs accessed 12 December 2026. Vendor docs are living and mostly undated; dates are given where the page or release note supplies one.

**Palantir** — [Ontology building](https://www.palantir.com/docs/foundry/ontology/overview/) · [Why create an Ontology?](https://www.palantir.com/docs/foundry/ontology/why-ontology/) · [Types reference](https://www.palantir.com/docs/foundry/object-link-types/type-reference/) · [Object types](https://www.palantir.com/docs/foundry/object-link-types/object-types-overview/) · [Action types](https://www.palantir.com/docs/foundry/action-types/overview/) · [Export/import ontology](https://www.palantir.com/docs/foundry/ontology-manager/export-import/) · [OSDK](https://www.palantir.com/docs/foundry/ontology-sdk/overview/) · [Palantir MCP](https://www.palantir.com/docs/foundry/palantir-mcp/overview/) · [Ontology MCP](https://www.palantir.com/docs/foundry/ontology-mcp/overview/) · [OMCP sample architecture](https://www.palantir.com/docs/foundry/ontology-mcp/sample-architecture/) · [OMCP auth](https://www.palantir.com/docs/foundry/ontology-mcp/authentication-and-authorization/) · [OMCP tools/config](https://www.palantir.com/docs/foundry/ontology-mcp/mcp-tools-and-agent-configuration/) · [December 2026 announcements (2026-12-03)](https://www.palantir.com/docs/foundry/announcements/2026-12/) · [AIP overview](https://www.palantir.com/docs/foundry/aip/overview/)

**Microsoft** — [What is Fabric IQ?](https://learn.microsoft.com/en-us/fabric/iq/overview) · [What is ontology?](https://learn.microsoft.com/en-us/fabric/iq/ontology/overview) · [Agent integration](https://learn.microsoft.com/en-us/fabric/iq/ontology/concepts-agent-integration) · [Ontology as MCP server (updated 2026-12-04)](https://learn.microsoft.com/en-us/fabric/iq/ontology/how-to-use-ontology-mcp-server) · [Import/export](https://learn.microsoft.com/en-us/fabric/iq/ontology/how-to-import-export) · [Materialize a graph](https://learn.microsoft.com/en-us/fabric/iq/ontology/how-to-use-ontology-graph) · [Glossary (updated 2026-09-29)](https://learn.microsoft.com/en-us/fabric/iq/ontology/resources-glossary) · [Copilot Studio agent](https://learn.microsoft.com/en-us/fabric/iq/ontology/how-to-create-agent-copilot-studio) · [Fabric MCP servers list](https://learn.microsoft.com/en-us/rest/api/fabric/articles/mcp-servers/fabric-mcp-servers-list) · [Ignite 2025 Book of News](https://news.microsoft.com/ignite-2025-book-of-news/)

**Databricks** — [Genie Ontology](https://docs.databricks.com/aws/en/genie/genie-ontology) · [Genie One MCP server](https://docs.databricks.com/aws/en/agents/mcp-tools/genie-mcp) · [AI/BI and Genie One release notes 2026](https://docs.databricks.com/aws/en/ai-bi/release-notes/2026) (entries 2026-06-04, 2026-08-06, 2026-08-13, 2026-09-10, 2026-11-20, 2026-12-10)

**Snowflake** — [Business Ontology (preview)](https://docs.snowflake.com/en/user-guide/snowflake-horizon/business-ontology) · [Semantic views](https://docs.snowflake.com/en/user-guide/views-semantic/overview) · [Snowflake-managed MCP server](https://docs.snowflake.com/en/user-guide/snowflake-cortex/cortex-agents-mcp)

**SAP** — [SAP HANA Cloud Feature Scope Description 2026 QRC1, §3.2.3](https://help.sap.com/doc/feature-scope-description-for-sap-hana-cloud-2026-qrc1/hanacloud/en-US/Feature_Scope_Description_SAP_HANA_Cloud_en_2026_QRC1.pdf) · [Foundation Layer, SAP Architecture Center (updated 2026-10-23)](https://architecture.learning.sap.com/docs/ai-native-north-star-architecture/foundation-layer) · [Build AI Agents on SAP BAI Platform](https://architecture.learning.sap.com/docs/golden-path/ai-golden-path/build-and-deliver/build-ai-agents) · [SAP News, 2026-10-29](https://news.sap.com/2026/10/sap-lakehouse-new-data-fabric-innovations-sap-bdc-autonomous-enterprise) · [TechEd 2026 Innovation News Guide](https://www.sap.com/topics/events/teched/innovation-news-guide-2026) · [SAP Knowledge Graph product page (marketing)](https://www.sap.com/products/artificial-intelligence/knowledge-graph.html)

**Open source** — [apache/jena](https://github.com/apache/jena) (Apache-2.0; Jena 6.3.0) · [Fuseki](https://jena.apache.org/documentation/fuseki2/) · [Jena inference](https://jena.apache.org/documentation/inference/) · [oxigraph/oxigraph](https://github.com/oxigraph/oxigraph) (Apache-2.0; 0.5.14, 2026-12-09) · [Oxigraph CLI auth note](https://github.com/oxigraph/oxigraph/blob/main/cli/README.md) · [eclipse-rdf4j/rdf4j](https://github.com/eclipse-rdf4j/rdf4j) (BSD-3-Clause; 6.1.0) · [GraphDB licensing](https://graphdb.ontotext.com/documentation/11.5/licensing.html) · [GraphDB MCP/LLM tools](https://graphdb.ontotext.com/documentation/11.5/using-graphdb-llm-tools-with-external-clients.html) · [Stardog platform](https://www.stardog.com/platform/) · [Voicebox developer guide](https://docs.stardog.com/voicebox/voicebox-dev-guide) · [neo4j-labs/neosemantics](https://github.com/neo4j-labs/neosemantics) (Apache-2.0; 2025.06.1) · [terminusdb/terminusdb](https://github.com/terminusdb/terminusdb) (Apache-2.0; 12.0.9) · [TerminusDB `mcp.pl`](https://github.com/terminusdb/terminusdb/blob/main/builtin_plugins/mcp.pl) · [ad-freiburg/qlever](https://github.com/ad-freiburg/qlever) (Apache-2.0; 0.7.0) · [blazegraph/database](https://github.com/blazegraph/database) (GPL-2.0; archived) · [openlink/virtuoso-opensource](https://github.com/openlink/virtuoso-opensource) (GPL-2.0)

**Repository metadata** — GitHub REST API, 12 Dec 2026: stars, licences, latest release tags and push dates. Star counts and issue lists are a biased sample, not a usage measure.

**Earlier reports in this series** — [02 graph-RAG landscape](02-graphrag-landscape.md) for the TrustGraph/`ontorag`/Cognee lineage and the provider-seam finding; [03 ontology in practice](03-ontology-in-practice.md) for the OWL/SHACL cost ladder and the retreat evidence; [04 MCP agent consumption](04-mcp-agent-consumption.md) for transport, auth and payload limits; [17 distribution](17-distribution-install.md) for install and tenancy.
