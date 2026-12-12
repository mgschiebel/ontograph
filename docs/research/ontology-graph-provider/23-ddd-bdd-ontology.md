# 23 — DDD and BDD as an ontology: what is specified, what is open, and what is not

Research for issue
[`23-ddd-bdd-ontology`](https://github.com/mgschiebel/graph-rag/issues/23).

Written 12 December 2026. Sources were read on 12 December 2026 unless a
publication or revision date is given. Every claim about what a specification
contains is traced to the publisher's own text, schema, or file; where the only
available evidence is a vendor page or an academic abstract, that is said in the
text.

**Scope note.** This report does not re-argue ontology form or validation — that
is [03](03-ontology-in-practice.md) — and does not re-specify the evaluation
method or the 25-versus-60 arithmetic — that is [19](19-ssdlc-corpus.md). It
answers the narrower question #23 asks: *for the BDD/DDD reference use, which
artefacts are machine-readable, which vocabularies already exist in the open, and
which of DDD's distinctions survive being written down as triples.*

**The licensing tension, stated up front.** DDD's two canonical texts — Evans,
*Domain-Driven Design* (Addison-Wesley, 2003) and Vernon, *Implementing
Domain-Driven Design* (Addison-Wesley, 2013) — are commercially published books.
They are the primary source for the vocabulary and they are cited as such
throughout, but **no text from them may be redistributed**. The same is true of
most BDD guidance: *The Cucumber Book*, *Specification by Example*, and *BDD in
Action* are all trade books. This matters because the repo rule is open standards
only. The tension resolves better than expected, and the resolution is the single
most useful finding in this report:

- **Evans placed the pattern summaries in the Creative Commons in 2006.** The
  [DDD Reference](https://www.domainlanguage.com/ddd/reference/) (2015) is a
  free PDF under **CC BY 4.0**, and the underlying "Domain-Driven Design Pattern
  Summaries" have been **CC BY 3.0** since 2006. Its own pages state that the
  summaries were "extracted from the original text of the book, edited for
  brevity, but otherwise unmodified" and "placed in the Creative Commons to
  encourage the creation of derivative works"
  ([same page](https://www.domainlanguage.com/ddd/reference/), accessed 12 Dec
  2026). So the *definitions* of bounded context, aggregate, entity, value
  object, domain event and ubiquitous language **are** redistributable with
  attribution. The books are not.
- **BDD's originating article is CC BY 3.0.** Dan North, "Introducing BDD",
  20 September 2006, licensed CC BY 3.0
  ([dannorth.net/introducing-bdd](https://dannorth.net/introducing-bdd),
  first published in *Better Software*, March 2006). It contains the story
  template, the Given/When/Then framing, and the claim that "acceptance criteria
  should be executable".
- **The grammar itself is MIT-licensed code plus prose docs.** See §1.

So: cite Evans and Vernon as the primary source of the *ideas*, treat the
CC-licensed DDD Reference as the citable, quotable, committable statement of the
*same* definitions, and never vendor book prose into the fixture.

---

## 0. The answer in one page

Four findings decide the shape of the reference fixture.

**1. Gherkin is specified by an implementation, not by a document.** There is no
ISO, OMG or W3C specification for Gherkin. The normative definition is spread
across four artefacts in `github.com/cucumber/gherkin` — a ~1.7 KB grammar file,
a 60 KB JSON keyword table, a conformance corpus of good and bad `.feature`
files, and a prose reference on cucumber.io — all MIT-licensed. That is *more*
machine-readable than a PDF standard, not less. (v43.1.0, released 1 Dec 2026.)

**2. The BDD chain in the ticket is one link longer than the grammar supports.**
Gherkin's grammar starts at `Feature`, then `Rule`, then `Scenario`. **There is
no user story in Gherkin.** "Feature → requirement → story → scenario" is
therefore not a chain you can read out of the files; the story and the
acceptance criteria are prose, and the scenario→step-definition edge only exists
at run time. The chain that *is* machine-readable is shorter and more useful:
`Feature/Rule → Scenario → Pickle → TestCase → TestCaseStarted → TestStepResult`.

**3. The traceability edges are already standardised in the open, and the node
types are not.** OSLC RM (OASIS Standard, 21 June 2021) gives 2 classes and 15
properties, including exactly the edges people want: `satisfiedBy`,
`validatedBy`, `implementedBy`, `decomposedBy`, `trackedBy`. OSLC QM (OASIS
Standard, 19 January 2022) gives 5 classes — `TestCase`, `TestScript`,
`TestPlan`, `TestExecutionRecord`, `TestResult` — and the property
`validatesRequirement`. Both ship as Turtle under Apache-2.0 with CC BY 4.0
prose, plus machine-readable shape files. **No public vocabulary defines
`Feature`, `Rule`, `Scenario`, `ScenarioOutline`, `Examples`, `Step` or
`StepDefinition` in the Gherkin sense.** That is the gap, and it is six to nine
names wide, not a metamodel.

**4. DDD's distinctions split cleanly into three groups.** Two map to RDF
directly (domain event → event/activity node with a time; entity vs value object
→ named IRI vs value equality). Two map only as *scoping conventions* and are
actively fought by RDF's global-IRI model (bounded context → graph or module
boundary; ubiquitous language → one SKOS scheme **per context**). One does not
map at all and should not be attempted: **aggregate is a transactional
consistency boundary, and no RDF/OWL/SHACL construct expresses "these writes are
atomic".**

The consequence for #19: the fixture can be built entirely from MIT/CC/Apache
artefacts *plus* a small, explicitly-declared Gherkin vocabulary, and the
interesting gold paths are exactly the ones that cross from a Gherkin node into
an OSLC node.

The consequence for #6: **yes, with one admitted extension.** The service can
express this domain in open vocabularies as long as "inventing a private
metamodel" is read as *adding a typed vocabulary that imports the open ones*,
which OSLC explicitly permits ("Requirements Management servers *MAY* augment
this vocabulary with additional classes, properties, and individuals", [OSLC RM
§2](https://docs.oasis-open-projects.org/oslc-op/rm/v2.1/os/requirements-management-vocab.html),
21 Jun 2021). It cannot be done with zero new terms.

---

## 1. BDD as written

### 1.1 What Gherkin actually is, normatively

The repository root of [`cucumber/gherkin`](https://github.com/cucumber/gherkin)
contains, at the time of writing (release **v43.1.0, published 2026-12-01**):

| File | Size | What it is |
|---|---|---|
| `gherkin.berp` | 1,731 B | The grammar, in Berp's BNF-ish notation. The parser is generated from this. |
| `gherkin-languages.json` | 59,951 B | Every keyword in every spoken language, machine-readable. |
| `testdata/` | — | Good and bad `.feature` inputs with expected NDJSON output; the conformance corpus. |
| `README.md` | 16,823 B | Architecture, AST class diagram, Pickle semantics. |
| `MARKDOWN_WITH_GHERKIN.md` | 4,731 B | The Markdown dialect. |
| `LICENSE` | MIT | |

The grammar file is small enough that its structure can be quoted almost
entirely — this is the whole of it, less the description/table/doc-string
helper rules:

```
GherkinDocument! := Feature?
Feature! := FeatureHeader Background? ScenarioDefinition* Rule*
Rule! := RuleHeader Background? ScenarioDefinition*
ScenarioDefinition! [#Empty|#Comment|#TagLine->#ScenarioLine]:= Tags? Scenario
Scenario! := #ScenarioLine DescriptionHelper Step* ExamplesDefinition*
Examples! := #ExamplesLine DescriptionHelper ExamplesTable?
Step! := #StepLine StepArg?
```

([`gherkin.berp`, read 12 Dec 2026](https://github.com/cucumber/gherkin/blob/main/gherkin.berp).)

There is **no separate specification document**. The prose reference lives at
[cucumber.io/docs/gherkin/reference](https://cucumber.io/docs/gherkin/reference/)
("Last updated on Dec 10, 2026"), and it is a user guide, not a normative text —
it uses "should" and "recommend", and it tells you that descriptions "have no
special meaning to Cucumber". The spec is the parser plus the test corpus. Two
consequences:

- There is nothing to cite as "the Gherkin standard", and nothing to violate.
  The de facto conformance test is "does your parser produce the same AST/NDJSON
  as `testdata/` expects".
- It is fully redistributable under MIT, which is the opposite of the usual
  standards problem.

### 1.2 What Gherkin actually specifies

From the grammar and the prose reference, the complete syntactic surface is:

- `Feature` — exactly one per file ("You can only have a single `Feature` in a
  `.feature` file").
- `Rule` — "part of Gherkin since v6"; groups scenarios under one business rule.
- `Scenario` / `Example` — synonyms; a list of steps.
- `Scenario Outline` / `Scenario Template` — a template; **must** contain one or
  more `Examples` sections and is "never directly run".
- `Examples` / `Scenarios` — a table; each row becomes a Pickle.
- `Background` — one per `Feature` or `Rule`; steps run before each scenario.
- Steps `Given` / `When` / `Then` / `And` / `But` / `*`.
- `"""` doc strings (with optional media type), `|` data tables, `@` tags,
  `#` comments.
- `# language:` header on line 1, defaulting to `en`; over 70 languages.

Two details that matter for modelling and are easy to get wrong:

1. **The step keyword is not semantically load-bearing at match time.** "Keywords
   are not taken into account when looking for a step definition … you cannot
   have a `Given`, `When`, `Then`, `And` or `But` step with the same text as
   another step" ([reference](https://cucumber.io/docs/gherkin/reference/)).
   `Given`/`When`/`Then` is presentation. The *semantic* phase is recovered
   downstream: Cucumber Messages carries `Step.keywordType`
   (`Context`/`Action`/`Outcome`/`Continuation`/`Unknown`) and `PickleStep.type`
   (`context`/`action`/`outcome`), and notes that `*` maps to `Unknown` in every
   dialect. A model that types steps by parsing the keyword will disagree with a
   model that types them from the message stream.
2. **`Rule` is the closest thing Gherkin has to a requirement.** It is "one
   *business rule* that should be implemented". It is the only grouping level
   that is a claim about the domain rather than a grouping of examples.

### 1.3 Which artefacts are machine-readable

| Artefact | Machine-readable? | Form | Notes |
|---|---|---|---|
| `.feature` files | **Yes** | The grammar above | One `Feature` per file; `# language:` header |
| Scenario outlines + `Examples` | **Yes** | Grammar; each row → one Pickle | Expansion happens at compile time, not authoring time |
| Tags | **Yes** | `@name` strings, inherited down the tree | No vocabulary; tag meaning is convention |
| Gherkin AST | **Yes** | JSON, one node type per grammar rule, 1-indexed locations | Every node has a `Location`; AST "must have a JSON representation" |
| Keywords, all languages | **Yes** | `gherkin-languages.json` | |
| Step definitions | **No, not statically** | Code, in the host language | Only appear in the *runtime* message stream |
| Free-form descriptions under `Feature`/`Rule`/`Scenario` | **No** | Prose, optionally Markdown | "ignored by Cucumber at runtime, but available for reporting" |
| User story, acceptance criteria, story points | **Not in Gherkin at all** | — | See §1.5 |

### 1.4 Cucumber Messages: the part that is a real protocol

[Cucumber Messages](https://github.com/cucumber/messages) (**v35.0.0, published
2026-11-12**) is the actual interchange format, and it is the only part of the
BDD stack with a versioned schema.

- **JSON Schema per message type** in the `jsonschema/` directory, plus a
  human-readable `messages.md` generated from the same source.
- **Encoding is NDJSON**: "Each message in a message stream is of type
  `Envelope`", one field set per envelope.
- **Protocol version is in the stream**: `Meta.protocolVersion` is a SEMVER
  string, alongside `implementation`, `runtime`, `os`, `cpu`, and optional `ci`
  with a `Git` revision.
- **Emitted by** Cucumber-JVM ≥ 6.0.0, Cucumber-Ruby ≥ 4.0.0, Cucumber.js ≥
  7.0.0, Reqnroll ≥ 3.0.0.

The message set that matters for a graph:

| Message | Carries | Edge it creates |
|---|---|---|
| `Source` | `uri`, `data`, `mediaType` | file → document |
| `GherkinDocument` | the AST, `uri` | document → `Feature`/`Rule`/`Scenario`/`Step` |
| `Pickle` | `uri`, `astNodeIds`, `tags` | scenario (or `Examples` row) → executable unit |
| `TestCase` | `pickleId`, `testSteps` | Pickle → concrete steps |
| `StepDefinition` | `pattern` (`source` + `type`), `sourceReference{uri, location}` | **step text → code location** |
| `ParameterType` | name, regexps, `sourceReference` | step text → typed parameter |
| `TestCaseStarted` / `TestCaseFinished` | `testCaseId`, `attempt`, timestamps | attempt identity (retries are separate attempts) |
| `TestStepFinished` | `testStepId`, `result{status, duration, message, exception}` | step → outcome |
| `TestRunFinished` | `success`, `timestamp`, `exception` | run → outcome |
| `Attachment` | `mediaType`, `body` or `url`, `testCaseStartedId`, `testStepId` | result → evidence |

The README is refreshingly blunt about *why* this exists: the old `json`
formatter "does not have a formal schema", and "while there isn't an official
schema for JUnit XML, there are a few defacto ones around which are very
limited". That is a first-party statement that the xUnit family has no
standard.

**The step-definition edge is the interesting one.** `StepDefinition` carries a
`sourceReference` with a `uri` and a `Location`, so *at run time* the stream
contains a real edge from a Gherkin step to a line of code. Statically, there is
no such edge: a `.feature` file says nothing about which code implements it. For
a service that ingests a repository rather than a CI artefact, the
scenario→implementation link is therefore **derived, not read** — you either
parse step-definition patterns out of source, or you require a message stream.

### 1.5 The chain the ticket assumes, and the chain that exists

The ticket asks for `feature → requirement → story → scenario → test → run
result`. What the artefacts actually support:

```
Feature  ──contains──▶  Rule  ──contains──▶  Scenario
   │                                          │
   │ (prose description)                      │ (expands to)
   ▼                                          ▼
 "user story" (prose, or an issue tracker)  Pickle ──▶ TestCase ──▶ TestCaseStarted ──▶ TestStepResult
```

- **Feature → Rule → Scenario** is in the grammar.
- **Scenario → run result** is in Cucumber Messages, but only if you capture a
  run.
- **Story** is nowhere. Gherkin has no story construct. A user story lives in
  Jira, in a Markdown file, or in the `Feature` description as prose.
- **Requirement** is nowhere. The nearest Gherkin construct is `Rule`, which is
  *a* business rule, not *a* requirement in the OSLC/ReqIF sense.
- **Acceptance criteria** are nowhere structured. Dan North's article argues they
  "should be executable", and scenarios are the mechanism, but the criterion
  itself is the prose in the `Feature`/`Rule` description or the scenario *name*.

This is not a defect to fix. It is the reason the ontology needs both layers: a
small BDD vocabulary for what the grammar owns, and OSLC/ReqIF for the
requirement layer those artefacts *don't* own.

**A homonym to avoid.** Gherkin's `Feature` is "a high-level description of a
software feature, and to group related scenarios". That is not a feature in the
product-line/feature-model sense (a selectable configuration unit). Sharing one
`Feature` class between the two senses would conflate a *document grouping* with
a *variability decision*. If the generic second schema in #19 ever touches
product lines, this is the collision point.

---

## 2. Requirements traceability formats

### 2.1 ReqIF — an open specification of a tool-shaped metamodel

**ReqIF 1.2**, OMG, document status *formal*, publication **July 2016**, file ID
`formal/16-07-01`
([omg.org/spec/ReqIF/1.2](https://www.omg.org/spec/ReqIF/1.2/), accessed 12 Dec
2026). IPR mode: **RF-Limited**. The normative machine-readable documents are an
XML Schema (`reqif.xsd`, `dtc/11-04-05`), a driver schema (`driver.xsd`), and a
CMOF/XMI model.

ReqIF is *open* in the sense that matters here — the specification and the XSD
are free to download and free to implement — but it is not an RDF vocabulary and
it does not give you a domain model. It gives you a **serialization of somebody
else's class model**:

| Element | Role |
|---|---|
| `REQ-IF-HEADER` | `TITLE`, `CREATION-TIME`, `REQ-IF-TOOL-ID`, `SOURCE-TOOL-ID`, `REPOSITORY-ID` |
| `SPEC-OBJECT` | one requirement-ish item, typed by `SPEC-OBJECT-TYPE` |
| `SPEC-OBJECT-TYPE` | user-defined; its `SPEC-ATTRIBUTES` are `ATTRIBUTE-DEFINITION-*` |
| `SPEC-RELATION` | a typed link between two `SPEC-OBJECT`s, via `SPEC-RELATION-TYPE` |
| `SPECIFICATION` + `SPEC-HIERARCHY` | a document tree over the same objects |
| `DATATYPE-DEFINITION-*` | boolean, date, enumeration, integer, real, string, XHTML |

Two structural facts decide everything downstream:

1. **The classes are data, not schema.** There is no `Requirement` class in
   ReqIF. There is `SPEC-OBJECT-TYPE` with a `LONG-NAME` of "Requirement" and
   whatever attributes the exporting tool happened to define. Ingesting ReqIF is
   therefore *schema induction*, not mapping — every file can define a different
   `Requirement`. This is why ReqIF is good at moving data between two
   installations of the same tool and bad at being a shared model.
2. **Identity is document-scoped.** `IDENTIFIER` is `xsd:ID`, i.e. unique within
   the XML document; cross-document identity rides on the opaque
   `REPOSITORY-ID` string. There is no URI, no global identifier, and nothing
   that survives a re-export from another tool.

The vendor documentation is unusually candid about what that costs. PTC
Codebeamer's own "ReqIF Limitations" page states that the import deliberately
bypasses permissions, mandatory-field rules, reference-target configuration,
allowed choice values, and workflow guards, because "this is not a bug, but
intentional, in order for the ReqIF import to succeed"
([support.ptc.com — ReqIF Limitations](https://support.ptc.com/help/codebeamer/r2.1/en/codebeamer/user_guide/13516390.html),
accessed 12 Dec 2026). In other words: ReqIF is a **bulk transport**, and every
semantic constraint is re-imposed (or not) by the receiving tool.

### 2.2 OSLC RM and OSLC QM — the open RDF answer, and the best one

This is the part of the lifecycle-tooling world that chose RDF, Turtle and
Linked Data, and it is directly usable.

**OSLC Requirements Management 2.1** — OASIS Standard, **21 June 2021**
([spec](https://docs.oasis-open-projects.org/oslc-op/rm/v2.1/os/requirements-management-spec.html))
— is deliberately tiny. Part 2 defines **2 classes and 15 properties**
([vocab](https://docs.oasis-open-projects.org/oslc-op/rm/v2.1/os/requirements-management-vocab.html)):

- Classes: `oslc_rm:Requirement` ("Statement of need."),
  `oslc_rm:RequirementCollection`.
- Properties, in inverse pairs plus three singletons: `satisfiedBy`/`satisfies`,
  `decomposedBy`/`decomposes`, `elaboratedBy`/`elaborates`,
  `specifiedBy`/`specifies`, `constrainedBy`/`constrains`, and
  `implementedBy`, `trackedBy`, `affectedBy`, `validatedBy`, `uses`.

The vocabulary document's own conformance clause is the licence the whole model
needs: "Requirements Management servers *MAY* augment this vocabulary with
additional classes, properties, and individuals."

**OSLC Quality Management 2.1** — OASIS Standard, **19 January 2022**
([vocab](https://docs.oasis-open-projects.org/oslc-op/qm/v2.1/os/quality-management-vocab.html))
— defines **5 classes and 16 properties**:

- Classes: `oslc_qm:TestCase`, `oslc_qm:TestScript`, `oslc_qm:TestPlan`,
  `oslc_qm:TestExecutionRecord`, `oslc_qm:TestResult`.
- The edges that make the requirement→test→result path work:
  `validatesRequirement`, `validatesRequirementCollection`,
  `reportsOnTestCase`, `reportsOnTestPlan`, `producedByTestExecutionRecord`,
  `executesTestScript`, `runsTestCase`, `usesTestCase`, `usesTestScript`,
  `testsChangeRequest`, `affectedByChangeRequest`, `blockedByChangeRequest`,
  `relatedChangeRequest`, `runsOnTestEnvironment`, `executionInstructions`,
  `status`.

**Licensing is the best in this report.** OASIS Open Project specifications are
published under **CC BY 4.0**, and "portions of this specification are also
provided under the **Apache License 2.0**" — the Turtle vocabulary files carry
an Apache-2.0 header in the file itself (verified in
[`requirements-management-vocab.ttl`](https://docs.oasis-open-projects.org/oslc-op/rm/v2.1/os/requirements-management-vocab.ttl)).
Both are committable.

**OSLC Core 3.0** — OASIS Standard, **26 August 2021**
([overview](https://docs.oasis-open-projects.org/oslc-op/core/v3.0/oslc-core.html))
— supplies the transport and the constraint language: LDP over HTTP, the
`oslc.properties`/`oslc.prefix` selective-retrieval grammar, and **Resource
Shape**, with the explicit note that "Servers *MAY* use other constraint
languages such as [SHACL]" (`CORE-1`). That matters for #6: an OSLC-shaped
ingest can be validated with SHACL without adopting OSLC's transport.

**What OSLC does not define**, checked against the vocabulary files: no
`Feature`, no `Rule`, no `Scenario`, no `Step`, no `UserStory`, no
`AcceptanceCriterion`. `oslc_rm:Requirement` is a single flat class with no
subtypes and no attributes — no text, no status, no priority, no version.

### 2.3 DOORS and Codebeamer — vendor-shaped, but instructive

Neither is open, and both are worth reading because they show what the edge
metadata actually costs.

**Reachability.** IBM DOORS Next is an OSLC provider, and IBM's own docs describe
traceability against "link types" you define, plus linking "to artifacts in
Jazz-based products"
([Traceability, DOORS Next 7.1, last updated 2025-07-25](https://www.ibm.com/docs/en/engineering-lifecycle-management-suite/doors-next/7.1?topic=requirements-traceability)).
PTC Codebeamer consumes and emits ReqIF
([Importing ReqIF](https://support.ptc.com/help/codebeamer/r2.1/en/codebeamer/user_guide/ug_import_reqif.html)).
So the de facto interchange is: OSLC where both ends are IBM-shaped, ReqIF
everywhere else.

**The mechanism worth stealing is "suspect".** DOORS marks a link suspect when
the object it points at changes: "Linked objects are marked as having suspect
links if the object that they are linked to has changed … Objects that have been
changed are not marked as having suspect links"
([DOORS 9.7.2, last updated 2026-01-29](https://www.ibm.com/docs/en/engineering-lifecycle-management-suite/doors/9.7.2?topic=data-suspect-links-changed-objects)).
Clearing it is an explicit human act, and only attributes flagged "Affect change
dates" trigger it. DOORS Next adds **link validity**: a status on the link
"to indicate whether the contents of two artifacts meet the intended meaning of
their link"
([Link validity, DOORS Next 7.2.0](https://www.ibm.com/docs/en/engineering-lifecycle-management-suite/doors-next/7.2.0?topic=projects-link-validity)).

That is the honest model, and it is not a graph feature: **a trace link is a
claim that can go stale, and staleness is detected from edits and resolved by a
person.** §5 and §6 build on this.

### 2.4 SysML v2 — the strongest open machine-readable requirement model that is not RDF

OMG **SysML 2.0**, formal, publication **September 2025** (current PDF file ID
`formal/26-03-02`), IPR mode Non-Assert
([omg.org/spec/SysML/2.0](https://www.omg.org/spec/SysML/2.0/)). It ships a
**JSON schema for the JSON representation of the SysML abstract syntax**
(`SysML.json`, `ptc/25-04-32`), a MOF/XMI model, and separate KerML model
libraries including a **Requirement Derivation Domain Library**
(`ptc/25-04-30`).

SysML v2 is a real requirement modelling language with typed requirement
definitions and `satisfy`/`verify` relationships, and it is free to read and
implement. It is **not** a candidate for this project's model: it is a systems
engineering language, its serialization is JSON/XMI rather than RDF, and
adopting it would make the service a SysML tool. It is worth one line in the
report because it is the answer to "is there an open, machine-readable,
non-RDF requirement standard?" — yes, and it is not for this.

### 2.5 Openness verdict

| Format | Spec open? | Machine-readable model? | Global identity? | Redistributable? | Verdict |
|---|---|---|---|---|---|
| Gherkin | de facto: MIT code + prose | Yes: grammar, JSON AST, keyword table, testdata | File path + line | **Yes, MIT** | Use |
| Cucumber Messages | Yes: JSON Schema, SEMVER protocol | Yes: versioned NDJSON envelopes | UUIDs per run | **Yes** | Use |
| OSLC RM 2.1 | OASIS Standard, CC BY 4.0 | Yes: Turtle vocab + shapes | **IRI** | **Yes, + Apache-2.0** | Use |
| OSLC QM 2.1 | OASIS Standard, CC BY 4.0 | Yes: Turtle vocab + shapes | **IRI** | **Yes, + Apache-2.0** | Use |
| EARL 1.0 | W3C WG Note | Yes: RDF Schema | **IRI** | Yes (W3C doc licence) | Use for outcomes |
| Open Test Reporting | Apache-2.0, XSD | Yes: XSD, event + hierarchy | per-run ids | **Yes** | Use for xUnit |
| ReqIF 1.2 | OMG formal, RF-Limited | Yes: XSD, but classes-as-data | **No** (XML ID) | Free to download; not a content licence | Import only |
| SysML v2 | OMG formal, Non-Assert | Yes: JSON schema + XMI | model-scoped | Free to download | Out of scope |
| DOORS / Codebeamer | No | No | tool-local | No | Reference only |

---

## 3. DDD distinctions that must survive modelling

### 3.1 The five constructs, one at a time

The definitions below are Evans' (2003), restated in the CC BY 4.0 DDD Reference
(2015). They are summarised, not quoted.

#### Bounded context

*What it is:* the boundary within which a particular model is defined and
applicable. The same word means different things on either side of it — "Customer"
in Sales is not "Customer" in Billing. It is a **scope of meaning**, and the
strategic patterns that follow from it (shared kernel, customer-supplier,
conformist, anticorruption layer, open host service, published language) are all
about *how meanings cross a boundary*.

*What it maps to:* a **named graph, a dataset, or an ontology module** —
something that scopes a set of terms, not a set of instances. In RDF terms the
honest encoding is one vocabulary (or one graph) per context, with an explicit
translation edge at the boundary.

*What does not map:* RDF's model is one global identifier space; `ex:Customer`
means the same thing everywhere it appears. A bounded context **contradicts**
that, and the contradiction is real, not pedantic: if you mint one `Customer`
class and use it in two contexts, you have silently asserted that the two models
agree. The correct encoding is boring and must be enforced by convention:
context-prefixed IRIs (`sales:Customer`, `billing:Customer`) plus a
`skos:closeMatch`-style mapping that a human maintains. No OWL construct will
stop you from using one IRI in both places.

#### Aggregate

*What it is:* a cluster of associated objects treated as a unit for data
changes, with one root and one boundary; invariants hold inside the boundary and
references across boundaries are by identity only.

*What it maps to:* **a role on a class, and nothing else.** You can store
`ex:isAggregateRootOf` and you can shape-validate "aggregates reference other
aggregates by IRI, not by containment". That last one is genuinely useful and is
expressible in SHACL.

*What does not map:* the *invariant*. "Order total equals the sum of its lines"
is not a statement about a graph; it is a statement about a transaction. There is
no OWL/SHACL construct for "these writes are atomic" or "this invariant held at
commit time". OWL 2's `owl:hasKey` is the nearest thing in the stack and it is
about inference, not enforcement — and it is a classic way to push an ontology
out of a tractable profile.

**Recommendation: store aggregates as a naming and boundary convention, record
the invariant as prose attached to the root, and do not claim the graph enforces
it.** The moment an ingest shape claims to enforce an invariant, #6's "what the
service refuses to store" question becomes a false promise.

#### Entity vs value object

*What it is:* an entity is defined by its identity, which persists across
attribute changes; a value object is defined by its attributes and has no
identity — two `Money(10, EUR)` are the same value.

*What it maps to:* **this is the cleanest mapping in the whole exercise.**
- Entity → a named IRI that stays stable while its properties change. PROV-O
  gives the versioning vocabulary for free: successive states are
  `prov:specializationOf` a stable "latest" IRI, or `prov:wasRevisionOf` each
  other.
- Value object → a blank node, or (better, for querying) a named node with no
  identity claim, compared by value. `owl:hasKey` on the value class is the
  formal version and is *appropriate here* — value equality is exactly what a
  key expresses.

*What does not map:* "no identity" is a discipline, not a property. RDF lets you
name anything, so a modeller who mints an IRI for a `Money` has quietly promoted
a value object to an entity and nothing will complain. This is a **review
checklist item**, not a constraint.

#### Domain event

*What it is:* something that happened in the domain, named in the past tense,
immutable, carrying the data needed to describe what happened.

*What it maps to:* **well.** An event is a node with a time and a type —
`prov:Activity` with `prov:startedAtTime`/`prov:endedAtTime`, or a plain event
node. Immutability is the natural graph discipline (append-only; correct by
superseding, not overwriting), which is the same shape as the bi-temporal pattern
already recorded in [03 §4.2](03-ontology-in-practice.md).

*What does not map:* "the event is the only thing consumers may depend on"
(Published Language at the event level). That is an architectural rule.

#### Ubiquitous language

*What it is:* a single, rigorous language shared by developers and domain experts
*within one bounded context*, with the same term used in speech, in code, and in
the model.

*What it maps to:* **SKOS, one concept scheme per context.** `skos:prefLabel`,
`skos:altLabel`, `skos:definition`, `skos:broader`, per scheme. This is the
cheapest and highest-value thing in the whole report — [03 §1.4](03-ontology-in-practice.md)
already established SKOS as the biggest cheap win, and a per-context concept
scheme is exactly the shape DDD asks for.

*What does not map:* the *negotiation*. The ubiquitous language is agreed in
conversation, and disagreement about a word is a signal about the model, not a
data-quality defect. SKOS will faithfully store a term that three people define
three ways; it cannot tell you they disagree.

### 3.2 The mapping table

| DDD construct | Ontology construct | Strength | What is lost |
|---|---|---|---|
| Bounded context | named graph / ontology module / context-prefixed IRI namespace | Convention only | RDF's global IRI semantics actively contradicts it |
| Aggregate | a role/annotation on a class; SHACL shape for reference-by-IRI | Partial | The invariant; atomicity; "held at commit" |
| Entity | named IRI + PROV-O revision/specialization chain | **Strong** | Nothing structural; discipline required |
| Value object | blank node or keyed node; `owl:hasKey` | **Strong** | "No identity" is unenforceable |
| Domain event | event/`prov:Activity` node + timestamp; append-only | **Strong** | "Consumers depend only on this" is architectural |
| Ubiquitous language | one SKOS concept scheme per context | **Strong** | The agreement itself |

### 3.3 The one-line rule for #6

> A DDD distinction belongs in the ontology if it is a statement about *what
> things are*; it stays in prose if it is a statement about *what a transaction
> guarantees* or *what a team agreed*.

By that rule, entity/value-object/domain-event/ubiquitous-language are
modelling; aggregate invariants and context boundaries are process — and context
boundaries are process that still needs a *container*, which is why the graph
boundary is worth having even though it cannot be enforced.

---

## 4. Existing vocabulary work

### 4.1 What is covered, layer by layer

| Layer | Public vocabulary | Node types it gives you | Edges it gives you |
|---|---|---|---|
| Feature / rule / scenario / step | **None** (Gherkin grammar only) | — | containment, from the AST |
| Step → code | Cucumber Messages `StepDefinition` | `StepDefinition`, `ParameterType` | `sourceReference{uri, location}` |
| Requirement | **OSLC RM** | `Requirement`, `RequirementCollection` | `satisfiedBy`, `validatedBy`, `implementedBy`, `decomposedBy`, `trackedBy`, `elaboratedBy`, `specifiedBy`, `constrainedBy`, `affectedBy`, `uses` |
| Test artefact | **OSLC QM** | `TestCase`, `TestScript`, `TestPlan`, `TestExecutionRecord`, `TestResult` | `validatesRequirement`, `reportsOnTestCase`, `producedByTestExecutionRecord`, `executesTestScript`, `runsTestCase` |
| Test outcome (RDF-native) | **EARL 1.0** | `Assertion`, `Assertor`, `TestSubject`, `TestCriterion` (`TestRequirement`, `TestCase`), `TestResult`, `TestMode`, `OutcomeValue` | `earl:assertedBy`, `subject`, `test`, `result`, `mode`, `outcome` |
| Test outcome (xUnit XML) | **Open Test Reporting** | containers, tests, results, infrastructure | parent/child, `result@status` |
| Provenance | **PROV-O** | `Entity`, `Activity`, `Agent`, `Plan`, `Bundle`, `Collection` | `wasGeneratedBy`, `wasDerivedFrom`, `wasAttributedTo`, `used`, `wasRevisionOf`, `specializationOf`, `hadMember` |
| Vocabulary / naming | **SKOS** | `Concept`, `ConceptScheme` | `prefLabel`, `altLabel`, `definition`, `broader`, `exactMatch`/`closeMatch` |
| Requirement text (academic) | **SPEC**, CORE, GORO, SWORE, RSRO | `Requirement`, `Statement`, `Aspect`, `Category`, `Bindingness`, `Stakeholder`, … | `hasAspect`, `hasCategory`, `isDerivedFrom`, `refersTo` |

### 4.2 EARL: the outcome vocabulary almost nobody uses

EARL 1.0 Schema is a **W3C Working Group Note, 2 February 2017**, *not* a
Recommendation, and the status section says why: the working group "reached the
end of its Charter" and "there are not sufficient implementations to complete
EARL 1.0 Schema as a W3C Recommendation"
([w3.org/TR/EARL10-Schema](https://www.w3.org/TR/EARL10-Schema/)).

That is a caution, not a disqualification. EARL's model is precisely the
test-result assertion a BDD run produces, and it is domain-neutral by design:
"EARL is not a comprehensive vocabulary for describing test procedures, test
criteria, or test requirements but, rather, for describing the outcomes from such
testing." It defines:

- `earl:Assertion` with `assertedBy` (who/what ran it), `subject` (what was
  tested), `test` (the criterion), `result`, `mode`
  (`automatic`/`manual`/`semiAuto`/`undisclosed`/`unknown`).
- `earl:TestCriterion` with the subclasses **`earl:TestRequirement`** ("a
  higher-level requirement that is tested by executing one or more sub-tests")
  and **`earl:TestCase`** ("an atomic test").
- `earl:TestResult` with `outcome` ∈ {`passed`, `failed`, `cantTell`,
  `inapplicable`, `untested`}, plus `earl:info` and `earl:pointer`.

Note the vocabulary, because it is better than most: `cantTell`, `inapplicable`
and `untested` are exactly the three states compliance-shaped reporting usually
collapses into `failed`. And `earl:manual` vs `earl:automatic` is a first-class
distinction — which is the modelling hook for "the acceptance criterion was
judged by a person".

### 4.3 Test results: JUnit XML has no standard, and the JUnit team says so

- JUnit Platform's own docs describe its legacy XML output as "compatible with
  **the de facto standard** for JUnit 4 based test reports that was made popular
  by the Ant build system"
  ([JUnit 6.1.3, JUnit Platform Reporting](https://docs.junit.org/6.1.3/advanced-topics/junit-platform-reporting.html)).
- Cucumber Messages' README says "there isn't an official schema for JUnit XML".
- The replacement is **Open Test Reporting** (OTR), maintained by the JUnit team
  at `ota4j-team/open-test-reporting`, **Apache-2.0**, with XSDs at
  `schemas.opentest4j.org`. It defines a **core** schema plus two formats —
  **event-based** (one record per state change, for streaming) and
  **hierarchical** (nested containers, for human consumption) — plus language
  extensions (Java, Git, JUnit Platform) and an explicit rule that frameworks
  "are encouraged to define their own similar framework-specific extensions".
  Current: reporting version 0.3.0, schema version 0.2.0.
- JUnit 6.1.3 writes the event-based format via
  `OpenTestReportGeneratingListener` (`junit.platform.reporting.open.xml.enabled=true`).

**For the fixture**: OTR is the right target for xUnit-shaped results, and it has
the same structural idea as Cucumber Messages (events with ids, parents, and
timestamps). That means one adapter can ingest both.

### 4.4 Published ontologies for requirements: many, none adopted

There is a real body of academic work, and the honest summary is in the
systematic literature review: Dermeval, Vilela, Bittencourt, Castro, Isotani,
Brito, Silva, "Applications of ontologies in requirements engineering: a
systematic review of the literature", *Requirements Engineering* **21**(4):405–437,
published online 14 February 2015. Its seventh finding: "a great variety of RE
ontologies were identified; nevertheless, **none of them has been broadly adopted
by the community**"
([doi:10.1007/s00766-015-0222-6](https://doi.org/10.1007/s00766-015-0222-6),
abstract read 12 Dec 2026; full text paywalled).

The named lineage, from the one current and permissively licensed artefact:

- **SPEC ontology**, v1.2, dated **31 January 2025**, **CC BY 4.0**, at
  `https://w3id.org/spec-ontology/spec` with a Turtle distribution
  ([docs.crow.nl/spec-ontology](https://docs.crow.nl/spec-ontology), read 12 Dec
  2026). Classes: `Requirement`, `Statement`, `Aspect`, `AspectValue`,
  `AspectUoM`, `Category`, `Bindingness` (with `spec-bind:Must`/`MustNot`/
  `Should`/`ShouldNot`/`May`), `Condition`, `Performance`, `Margin`,
  `Stakeholder`, `System`, `Container`. It is built for *deconstructing a written
  requirement into its parts* (verb, aspect, condition, performance, margin),
  which is a different job from tracing one.
- **CORE** (Jureta, Mylopoulos, Faulkner, *Applied Ontology* 4(3–4), 2009),
  **GORO 2.0** (goal-oriented, ER 2019), **SWORE** (SoftWiki, 2007),
  **RSRO** (Duarte et al., *Applied Ontology* 13, 2018), and the **SEON**
  network (SwO / RSRO / RRO) — all cited by SPEC's own "prior art" section, all
  academic, none with a maintained public endpoint comparable to OSLC's.

**The pattern to notice**: the academic ontologies model *requirement
statements* and *goal structure*; the OASIS vocabularies model *artefacts and
links*. Neither models Gherkin. And OSLC's vocabulary is smaller, older, and
maintained by a standards body — which is why it is the better base for a
service that has to ingest third-party corpora rather than publish a paper.

### 4.5 SKOS and the naming job

SKOS (W3C Recommendation, 18 August 2009) is already covered in
[03 §1.4](03-ontology-in-practice.md) and is not re-argued here. One point is
specific to this domain: **the ubiquitous language is per bounded context**, so
the unit of curation is a `skos:ConceptScheme` per context, not one global
thesaurus. A single global scheme would be a *shared kernel*, which is a
deliberate DDD pattern and not the default.

### 4.6 Coverage: the six-to-nine-node gap

Everything above leaves exactly this hole, and it is worth stating as a list
because #6 has to decide what to do about it:

| Missing term | Owned by | Why no public vocabulary has it |
|---|---|---|
| `gherkin:Feature` | Gherkin grammar | BDD tools publish parsers, not vocabularies |
| `gherkin:Rule` | Gherkin grammar (v6+) | Same; also brand new relative to OSLC's 2021 freeze |
| `gherkin:Scenario` | Gherkin grammar | Same |
| `gherkin:ScenarioOutline`, `gherkin:Examples` | Gherkin grammar | Expansion is a compile step; nobody models the template |
| `gherkin:Step` (+ `keywordType`) | Gherkin grammar / Messages | The keyword is presentation, so it needed a runtime protocol to type it |
| `gherkin:StepDefinition` | Cucumber Messages | It is code; only the message stream names it |
| `bdd:UserStory` | Nothing | Not a Gherkin construct at all |
| `bdd:AcceptanceCriterion` | Nothing | Deliberately prose |
| `bdd:Tag` | Nothing meaningful | Tags are untyped strings by design |

## 5. The traceability edges people actually need

### 5.1 The edge inventory

Stated as the questions a consumer asks, with the predicate that answers each:

| Question | Edge | Predicate | Source |
|---|---|---|---|
| Which scenarios illustrate this rule? | Rule → Scenario | containment | Gherkin AST |
| Which requirement does this feature serve? | Requirement → Feature | *no public predicate*; nearest `oslc_rm:elaboratedBy` | invented |
| Which requirement does this test verify? | TestCase → Requirement | `oslc_qm:validatesRequirement` | OSLC QM |
| Which requirement does this test *satisfy*? | Requirement → implementation | `oslc_rm:satisfiedBy` / `implementedBy` | OSLC RM |
| What did this test run produce? | TestResult → TestCase, and TestResult → TestExecutionRecord | `oslc_qm:reportsOnTestCase`, `oslc_qm:producedByTestExecutionRecord` | OSLC QM |
| Did it pass, and by whose judgement? | Result → outcome | `earl:outcome` + `earl:mode` + `earl:assertedBy` | EARL |
| Which code implements this step? | Step → StepDefinition | `sourceReference{uri, location}` | Cucumber Messages |
| What changed since this link was made? | Link → staleness | no standard predicate; DOORS calls it *suspect*, DOORS Next calls it *link validity* | vendor |
| Where did this artefact come from? | Artefact → source | `prov:wasDerivedFrom`, `prov:wasGeneratedBy`, `prov:wasAttributedTo` | PROV-O |
| Which version of the requirement did this test run against? | Artefact → version | `prov:wasRevisionOf`, `prov:specializationOf` | PROV-O |

### 5.2 What breaks when each layer lives in a different tool

This is the section that decides #19's fixture, so it is stated as failure modes
rather than as a diagram.

1. **Identity does not cross the boundary.** ReqIF uses `xsd:ID` plus an opaque
   `REPOSITORY-ID`; DOORS uses an Object ID plus a module path; a Git repo uses a
   path plus a line. Nothing in the ReqIF or DOORS model survives a round trip
   through another tool with its identity intact unless the tool maintains a
   mapping. **OSLC's IRI is the only one of the four that is designed to be
   global** — which is the strongest single argument for OSLC-shaped storage
   rather than ReqIF-shaped storage.
2. **The link outlives its truth.** The target requirement is edited, the test
   still passes, and the link still exists. DOORS' answer is to mark it suspect
   and make a human clear it; DOORS Next's is a link-validity status asserted by
   a person. **No format in this report carries staleness.** A graph that stores
   only "A validates B" is storing a claim with no freshness, and any query over
   it silently reports stale coverage as current. That is the single most
   important design consequence in this report: *the edge needs a provenance and
   a validity, not just a direction.*
3. **The story layer has no schema at all**, so it is whatever the issue tracker
   exports. This is where "which requirement does this feature serve?" breaks
   first — not because the edge is hard, but because there is no artefact that
   asserts it. In practice it is a Jira link, a checkbox in a template, or a
   convention in a branch name.
4. **The step-definition layer is code, and code moves.** A Cucumber Messages
   stream records `sourceReference{uri, location}` at run time; a month later
   that line is different. Coverage assertions built on step-definition locations
   are only valid for the commit they were captured at.
5. **Retries destroy the naive mapping.** `TestCaseStarted.attempt` starts at 0
   and increments per retry; a flaky scenario has several outcomes for one
   scenario. A model with one `TestResult` per `Scenario` is wrong on the first
   flaky test.
6. **Bulk transport re-imposes semantics at the far end.** Codebeamer's ReqIF
   import deliberately bypasses the receiving project's permissions, mandatory
   fields, reference constraints and workflow guards. Whatever validation the
   sending tool performed is not carried in the file.

---

## 6. What remains human

Listing this explicitly is what stops #6 from promising enforcement it cannot
deliver.

| Thing | Why it is not data | What the graph can hold |
|---|---|---|
| **Acceptance criteria** | The criterion is a judgement about what "done" means. Dan North's article argues they should be executable; the scenario is the executable part, but the choice of scenario is the judgement. | The scenario, the prose description, and who approved it |
| **Story splitting** | Decomposition is a design decision about what is independently valuable and independently deliverable. There is no fact of the matter. | The resulting stories and a `decomposedBy`/`decomposes` edge once someone has decided |
| **Bounded-context boundaries** | Where the boundary goes is a social and economic decision, and it moves. | The boundary as a graph/module, and the mapping edges across it, each with an owner |
| **Ubiquitous-language agreement** | A term is ubiquitous when the team actually uses it that way. | The preferred label, the definition, the synonyms, and per-context schemes |
| **Aggregate invariants** | "These writes are atomic and this must hold" is a transactional claim. | The invariant as prose on the aggregate root; a shape for reference-by-IRI |
| **Link validity / suspicion** | Whether a link still means what it meant is a reading of two texts. DOORS makes a human clear it. | A status with an assertor and a timestamp — i.e. an EARL assertion about a link |
| **Three amigos / example mapping** | A conversation whose output is examples. | The examples, after the conversation |
| **Tags** | `@wip`, `@smoke` have meaning by team convention only. | The literal tag string, and a mapping to a concept only if someone curates it |

The general rule: **anything whose value is "a person decided" should be stored
as an assertion with an assertor and a time, not as a bare fact.** That is what
EARL is for, and it is why EARL belongs in the model even though it is only a
Working Group Note.

---

## 7. Decision inputs

### 7.1 For #19 — the reference fixture

**What the fixture can be made of, entirely from redistributable sources:**

| Component | Source | Licence | Why it earns its place |
|---|---|---|---|
| `.feature` files | Authored, validated against `cucumber/gherkin` `testdata` conventions | MIT (tooling) | The only machine-readable BDD artefact; exercises `Rule`, `Scenario Outline`, `Examples`, `Background`, tags, doc strings, data tables, non-English keywords |
| Cucumber Messages NDJSON | Generated by a real Cucumber run over those features | MIT | The only source of `StepDefinition`, `TestCase`, attempts, and per-step outcomes |
| Requirements | Authored, or adapted from an OSLC-shaped export | — | The layer Gherkin does not own |
| Requirement vocabulary | OSLC RM 2.1 Turtle | Apache-2.0 / CC BY 4.0 | 2 classes, 15 edges, zero invention |
| Test vocabulary | OSLC QM 2.1 Turtle | Apache-2.0 / CC BY 4.0 | 5 classes, 16 edges, including `validatesRequirement` |
| Shapes | OSLC RM/QM `-shapes.ttl` | Apache-2.0 | Machine-readable constraints for the OSLC subset already exist |
| Outcomes | EARL, or OTR XML, or both | W3C licence / Apache-2.0 | Two independent encodings of the same facts — a real interop test |
| Provenance | PROV-O | W3C Rec | Version and derivation of every artefact |

**Concrete decisions #19 must make, each with the evidence behind it:**

1. **Seed the traces at the layer that can assert them.** The
   `requirement → scenario` edge does not exist in any file format. If the
   fixture needs it, it must be authored as a graph assertion (or in the
   requirement's own text), and the fixture card must say so — otherwise the
   gold path is testing our own editorial choice while looking like a fact.
2. **Include at least one deliberately stale link and one flaky scenario.**
   These are the two failure modes (§5.2 items 2 and 5) that a naive model gets
   wrong, and they are the only way "what changes if feature Y changes" becomes a
   real question rather than a traversal.
3. **Make at least one gold path cross the invented boundary.** A path that is
   entirely OSLC tests traversal; a path that is entirely Gherkin tests parsing.
   The interesting path crosses both, and it has to follow the real predicate
   directions:
   `Scenario → Pickle → TestCase → validatesRequirement → Requirement →
   satisfies → Requirement`, plus `TestResult → reportsOnTestCase → TestCase`
   and `TestResult → earl:outcome`. That path needs the extension vocabulary for
   its first two hops and therefore tests #6's answer.
4. **State the second schema.** #19 already requires one. The cheapest genuinely
   *different* schema here is a **different UML/OSLC domain over the same
   installation** (e.g. OSLC Change Management: `ChangeRequest` linked
   `affectsRequirement`), not a fake domain — it proves the service is generic
   across vocabularies rather than across invented examples.
5. **Do not source "user stories" from Gherkin.** If the fixture has stories,
   they come from a Markdown file or an issue export, and their links to features
   are authored. Say so.
6. **Count the questions against the effect, per
   [19 §6.3](19-ssdlc-corpus.md)** — nothing in this report changes that
   arithmetic.

**Reuse note.** [19](19-ssdlc-corpus.md) already established the two-layer
pattern (normative + evidence) and the corpus card. This fixture has the same
shape with different nouns: the *normative* layer is the vocabulary (OSLC/EARL/
PROV-O, tiny and committable), and the *evidence* layer is the actual features,
runs and requirements. The same warning applies: a fixture made only of the
vocabulary tests whether the model can recite OSLC.

### 7.2 For #6 — can this be modelled with open vocabularies without inventing a private metamodel?

**Yes, if "private metamodel" means *axioms*, no; if it means *names*, yes — and
the distinction is the decision.**

The evidence for each half:

**Covered by open vocabularies, no invention needed (this is the majority):**

- Every requirement-side edge a consumer asks for: `satisfiedBy`, `validatedBy`,
  `implementedBy`, `decomposedBy`, `trackedBy` (OSLC RM, 15 properties).
- Every test-side node and edge: 5 classes and 16 properties (OSLC QM), including
  the requirement→test edge.
- Every outcome, including the three states that are usually lost (`cantTell`,
  `inapplicable`, `untested`) and the human/automatic distinction (`earl:mode`).
- Every provenance and versioning question (PROV-O).
- Every naming/synonym/hierarchy question (SKOS).
- The constraints, for free: OSLC RM and QM both publish `-shapes.ttl`, and OSLC
  Core explicitly permits SHACL as an alternative constraint language.

**Not covered, and must be declared (this is the extension):**

- 6–9 Gherkin node types (`Feature`, `Rule`, `Scenario`, `ScenarioOutline`,
  `Examples`, `Step`, `StepDefinition`), plus `UserStory` /
  `AcceptanceCriterion` if the model wants them.
- No new *edges*: containment comes from the Gherkin AST, and the
  requirement-linking edges are OSLC's. The extension is a type vocabulary, not a
  relation vocabulary.

**The precedents that make this legitimate rather than a private metamodel:**

- OSLC RM's own conformance clause permits augmentation.
- OSLC QM says the same: "Servers may define additional root subclasses and
  provide additional properties as needed."
- The academic lineage (§4.4) consists of ontologies that each extend a common
  core — SPEC extends SPAR; GORO/RSRO/RRO extend SEON. Extending is the normal
  practice, not a failure of standards adoption.
- The distinction that matters for a *generic* service: a private metamodel
  asserts *axioms* about a domain (cardinalities, disjointness, equivalences that
  drive inference). A declared vocabulary asserts *names*. The former makes the
  service domain-specific; the latter is what every OSLC domain spec already is.

**The three things #6 should refuse, with reasons from this report:**

1. **Do not claim to enforce aggregate invariants.** No construct exists (§3.1).
2. **Do not model bounded contexts as one global IRI space.** Context-prefixed
   IRIs, or the model has silently asserted cross-context agreement (§3.1).
3. **Do not store a trace link without provenance and validity.** DOORS and
   DOORS Next both treat a link as a claim that can go stale, and no interchange
   format carries that (§5.2). An edge without freshness will report stale
   coverage as current, which is the failure mode that matters in a
   requirements-to-tests query.

**The one sentence for #6:** the ontology the service ships should be
`oslc_rm + oslc_qm + earl + prov + skos` bound together by a **declared,
versioned, SHACL-shaped vocabulary** for the BDD node types that no standard
covers — and the service should say out loud that this vocabulary adds names, not
axioms, so a third party can replace it without changing the graph's meaning.

---

## 8. Gaps in this report

- I did not read the body of the DDD Reference PDF (the fetch returned
  "unsupported content type"). The DDD summaries in §3.1 are standard glosses of
  Evans' patterns, attributed to the books and to the CC-licensed reference; they
  are not quotations, and the licensing conclusion rests on the
  domainlanguage.com page's own statement, which I did read.
- I did not read Evans 2003 or Vernon 2013 (paywalled). Any claim about "what DDD
  says" is therefore second-hand from the CC-licensed summaries and general
  knowledge of the patterns, not from the books.
- I did not read the ReqIF 1.2 PDF (PDF-only, and the fetch tool cannot read
  PDFs). The element model in §2.1 is read from the normative `reqif.xsd`, which
  is the machine-readable normative artefact, and the "classes are data"
  conclusion follows from the XSD's structure rather than from the prose.
- I did not verify OMG's IPR-mode definitions ("RF-Limited", "Non-Assert") from
  OMG's own IPR page — the request returned 522. The mode *names* are from the
  per-specification pages; what each mode permits is stated here only as "free to
  download and implement", which is what the pages themselves support.
- The Dermeval et al. SLR is paywalled; I read the abstract, which contains the
  "none broadly adopted" finding verbatim. The full study's counts are not
  reproduced.
- I did not run a Cucumber suite, so the shape of a real message stream is from
  the schema and the README examples, not from a captured run. #19 will produce
  one.
- I did not check whether any BDD tool ships an RDF export. None was found in
  searching, but absence of evidence from a search is weak evidence, and the
  claim "no BDD tool emits RDF" is not made.

---

## Sources

All accessed 12 December 2026 unless a publication or revision date is given.

**Gherkin / BDD**

- Cucumber, `cucumber/gherkin`, release **v43.1.0**, published 2026-12-01;
  `gherkin.berp`, `gherkin-languages.json`, `testdata/`, `LICENSE` (MIT) —
  https://github.com/cucumber/gherkin
- Cucumber, *Gherkin Reference*, last updated 2026-12-10 —
  https://cucumber.io/docs/gherkin/reference/
- Cucumber, `cucumber/messages`, release **v35.0.0**, published 2026-11-12;
  `jsonschema/`, `messages.md`, README —
  https://github.com/cucumber/messages
- North, D., *Introducing BDD*, 20 September 2006, CC BY 3.0 —
  https://dannorth.net/introducing-bdd

**DDD**

- Evans, E., *Domain-Driven Design: Tackling Complexity in the Heart of
  Software*, Addison-Wesley, 2003. Paywalled; cited as primary source.
- Vernon, V., *Implementing Domain-Driven Design*, Addison-Wesley, 2013.
  Paywalled; cited as primary source.
- Evans, E., *DDD Reference*, 2015, **CC BY 4.0**; underlying pattern summaries
  **CC BY 3.0** since 2006 —
  https://www.domainlanguage.com/ddd/reference/ ;
  PDF — https://www.domainlanguage.com/wp-content/uploads/2016/05/DDD_Reference_2015-03.pdf

**Requirements / traceability standards**

- OMG, *Requirements Interchange Format (ReqIF) 1.2*, formal, July 2016,
  `formal/16-07-01`, IPR mode RF-Limited —
  https://www.omg.org/spec/ReqIF/1.2/ ;
  normative XSD — https://www.omg.org/spec/ReqIF/20110401/reqif.xsd
- OASIS, *OSLC Requirements Management Version 2.1*, OASIS Standard,
  21 June 2021 — spec
  https://docs.oasis-open-projects.org/oslc-op/rm/v2.1/os/requirements-management-spec.html ;
  vocabulary
  https://docs.oasis-open-projects.org/oslc-op/rm/v2.1/os/requirements-management-vocab.html ;
  Turtle
  https://docs.oasis-open-projects.org/oslc-op/rm/v2.1/os/requirements-management-vocab.ttl
- OASIS, *OSLC Quality Management Version 2.1*, OASIS Standard, 19 January
  2022 —
  https://docs.oasis-open-projects.org/oslc-op/qm/v2.1/os/quality-management-vocab.html
- OASIS, *OSLC Core Version 3.0. Part 1: Overview*, OASIS Standard,
  26 August 2021 —
  https://docs.oasis-open-projects.org/oslc-op/core/v3.0/oslc-core.html
- OMG, *SysML 2.0*, formal, September 2025, PDFs `formal/26-03-02` and
  `formal/26-03-03`, JSON schema `ptc/25-04-32`, Requirement Derivation Domain
  Library `ptc/25-04-30` —
  https://www.omg.org/spec/SysML/2.0/

**Vendor documentation (flagged as vendor-shaped)**

- IBM, *Suspect links and changed objects*, DOORS 9.7.2, last updated
  2026-01-29 —
  https://www.ibm.com/docs/en/engineering-lifecycle-management-suite/doors/9.7.2?topic=data-suspect-links-changed-objects
- IBM, *Link validity*, DOORS Next 7.2.0 — https://www.ibm.com/docs/en/engineering-lifecycle-management-suite/doors-next/7.2.0?topic=projects-link-validity
- IBM, *Traceability*, DOORS Next 7.1, last updated 2025-07-25 —
  https://www.ibm.com/docs/en/engineering-lifecycle-management-suite/doors-next/7.1?topic=requirements-traceability
- PTC, *ReqIF Limitations*, Codebeamer
  r2.1 — https://support.ptc.com/help/codebeamer/r2.1/en/codebeamer/user_guide/13516390.html
- PTC, *Importing ReqIF*, Codebeamer
  r2.1 — https://support.ptc.com/help/codebeamer/r2.1/en/codebeamer/user_guide/ug_import_reqif.html

**Vocabularies**

- W3C, *Evaluation and Report Language (EARL) 1.0 Schema*, Working Group Note,
  2 February 2017 — https://www.w3.org/TR/EARL10-Schema/
- W3C, *PROV-O: The PROV Ontology*, Recommendation, 30 April 2013 —
  https://www.w3.org/TR/prov-o/
- W3C, *SKOS Reference*, Recommendation, 18 August 2009 —
  https://www.w3.org/TR/skos-reference/
- JUnit team, *Open Test Reporting*, Apache-2.0, reporting 0.3.0 / schema
  0.2.0 — https://github.com/ota4j-team/open-test-reporting
- JUnit, *JUnit Platform Reporting* (JUnit 6.1.3), EPL-2.0 —
  https://docs.junit.org/6.1.3/advanced-topics/junit-platform-reporting.html
- CROW, *Specifications Ontology (SPEC)*, v1.2, 31 January 2025, CC BY 4.0 —
  https://docs.crow.nl/spec-ontology

**Literature**

- Dermeval, D., Vilela, J., Bittencourt, I. I., Castro, J., Isotani, S., Brito, P.,
  Silva, A., "Applications of ontologies in requirements engineering: a
  systematic review of the literature", *Requirements Engineering* 21(4):405–437,
  published online 14 February 2015 — doi:10.1007/s00766-015-0222-6
- Jureta, I., Mylopoulos, J., Faulkner, S., "A core ontology for requirements",
  *Applied Ontology* 4(3–4):169–244, 2009 — doi:10.3233/AO-2009-0069
- Duarte, B. B., et al., "Ontological foundations for software requirements with a
  focus on requirements at runtime", *Applied Ontology* 13:1–33, 2018 —
  doi:10.3233/AO-180197
- Bernabé, C. H., et al., "GORO 2.0: Evolving an Ontology for Goal-Oriented
  Requirements Engineering", ER 2019 workshops, LNCS 11787 —
  doi:10.1007/978-3-030-34146-6_15
- Riechert, T., Lauenroth, K., Lehmann, J., "SWORE — SoftWiki Ontology for
  Requirements Engineering", CSSW 2007
