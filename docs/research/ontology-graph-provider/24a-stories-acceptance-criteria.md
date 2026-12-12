# 24a — User stories and acceptance criteria in Dave Farley's *Modern Software Engineering* videos

Research for issue
[`24`](https://github.com/mgschiebel/graph-rag/issues/24), first half. The
companion report [24b](24b-bdd-executable-specs.md) covers executable specs.

Transcripts were fetched on 12 December 2026 with `yt-dlp` from the channel's
auto-generated English captions and used as working material only. Nothing in
this report is a transcript or a quotation: each video is summarised in the
author's own words and cited by **video id, title and approximate timestamp**.
These videos are **concept sources, not normative sources**. Where a video
states a practice, this report records a practice; nothing here becomes a
specification.

**Scope note.** This half answers one question: what do these videos claim about
*stories and acceptance criteria*, and which of those claims change the shape of
the reference ontology? It does not re-derive what Gherkin, OSLC or EARL
contain — that is [23](23-ddd-bdd-ontology.md) — and it does not re-argue the
evaluation method — that is [19](19-ssdlc-corpus.md).

---

## 0. The answer in one page

Five things in this set matter for the model.

1. **The story is deliberately not an artefact.** Across four videos Farley
   defines a story as a placeholder for a conversation, a promise rather than a
   document, and says that a story detailed enough to build from has failed.
   That is not a gap to close in the vocabulary; it is the intended shape. A
   graph that stores a story node is storing the conversation's *handle*, not
   its content.

2. **Acceptance criteria are examples, and the example is the executable part.**
   Farley's pipeline is consistently: vague wish → story → examples that
   demonstrate the need is met → executable specification → acceptance test.
   The criterion itself is the *choice* of which examples count; the example is
   the artefact. This is sharper than 23's phrasing ("the criterion is the
   prose in the description or the scenario name") and it moves the modelling
   weight from a criterion node to a criterion→example edge.

3. **The load-bearing idea is what-versus-how, and it is a lint, not a class.**
   Every video in the set separates what the system must achieve from how it is
   built, and treats a requirement or story that names implementation (a list
   box, a button, a database column, a login protocol) as a defect. That rule is
   checkable on a graph — does this requirement point at code or UI? — which
   makes it the cheapest useful shape in the whole set.

4. **Farley's preferred acceptance test is not Gherkin.** His four-layer model
   puts test cases in the problem domain, a domain-specific language beneath
   them, a protocol driver beneath that, and the system under test at the
   bottom; he says he prefers an internal DSL hosted in a normal programming
   language and treats Cucumber/SpecFlow as an acceptable external-DSL
   alternative. If the fixture only ingests `.feature` files, it silently
   assumes one of the two styles.

5. **One video is not Farley's, and it undercuts binary outcomes.** The Bache
   and Beck conversation distinguishes *acceptance* tests (customer
   perspective, general term) from *approval* tests (approve a printed result by
   diffing it against a previously approved version), and points out that an
   approval test has three outcomes, not two. Combined with Farley's own
   admission that a story's accepted result is a human judgement, this is direct
   support for modelling outcomes as assertions with an assertor — as 23 already
   argues via EARL — and against a single `passed` boolean.

The consequence for #19: the fixture needs a story layer that is authored prose,
at least one executable spec that is *not* a `.feature` file, and an outcome
model that can hold "unchanged / changed-but-approved / changed-and-unreviewed".
The consequence for #6: add `AcceptanceCriterion` only as a prose claim with
`illustratedBy` edges, treat `UserStory` as optional (see §3.2 for the case that
it is just `oslc_rm:Requirement`), and put what-versus-how in SHACL rather than
in the class hierarchy.

---

## 1. The videos, one at a time

### 1.1 `MECG5MPy_cc` — *A Practical Guide To User Stories & Requirements*

Published 12 February 2025, 17:55. The most complete statement of the pipeline
in the set, and the one to cite for the chain.

**What it argues.** Requirements processes fail because the plan and the
requirement are mixed together: work is organised by what must be *done* rather
than what must be *achieved*, so teams build things nobody wants and the plan
becomes too detailed to steer (≈01:35–02:30). The remedy is a staged
translation rather than a single specification step: start from a vague wish,
strengthen it into a user story in non-technical language, translate the story
into examples that demonstrate the need is fulfilled, then implement those
examples as acceptance tests (≈02:40–03:30). Stories are the entry point to that
process, and their defining property is incompleteness: a story is a placeholder
for a conversation and a promise of one, not documentation and not a task
(≈03:55–05:00). If a team can build from the story without talking to the people
who wrote it, the story is too detailed; if the story is detailed enough that no
questions remain, it has lost its purpose (≈04:15–04:30).

**What it contributes.**

- An explicit, ordered pipeline: **wish → story → examples → executable
  specification → acceptance test.** This is the exact sequence the ticket's
  chain is asking about, and it is a *translation* chain, not a containment
  hierarchy.
- The story's quality rules: user value not implementation; language a
  non-technical person understands, with problem-domain jargon allowed and
  implementation jargon not; the user interface is part of the solution and must
  not be mistaken for the need (≈11:10–12:20).
- The separation payoff: because the story is about the need, implementation can
  change without changing the requirement or the tests that verify it
  (≈12:20–13:10). This is the strongest statement in the set of why the two
  layers must be distinct nodes rather than one text blob.
- Size as a practice: stories are slices of value, ideally a day or two of work,
  split by workflow step, by data variation, or by scenario including failure
  paths (≈07:00–07:30, 13:40–14:10).
- The collaboration mechanism, named concretely: product owners, developers and
  testers write and refine stories together, in workshops and backlog
  sessions, and acceptance tests plus regular review keep the group aligned
  (≈16:00–17:00).

**Concept contributed:** the story as a *conversation handle* with a role, a
goal and a rationale; acceptance criteria as *examples*; the executable
specification as the bridge between them.

### 1.2 `KP0U3I-f9-Y` — *Requirement Specification vs User Stories*

Published 10 August 2022, 17:34. The conceptual video: it argues about what the
words mean, and it contains Farley correcting his own earlier position.

**What it argues.** The common claim that user stories are not requirements is
wrong, and he says he has made that claim himself in the past (≈02:00–02:10).
What is actually wrong is the industry's use of the word *requirement*: in
practice it means a large, implementation-focused description of how a system
should work, a step-by-step recipe, which is a misreading of the idea. He cites
the IEEE definition — a condition or capability a user needs in order to solve a
problem or reach an objective — and endorses it, noting that it leaves no room
for reading "requirement" as "detailed solution" (≈02:50–03:30). If a
requirement prescribes how the system works, it is not a requirement. Many
organisations therefore have no requirements at all, only high-level
descriptions of a solution (≈03:30–03:50).

He is careful to spread the blame: development teams refuse work that is not
precisely specified, junior teams because they feel lost and bureaucratic teams
because precision shifts blame; and nobody — neither users nor product owners —
actually knows the requirements, they are guesses (≈03:50–05:00). The job of the
requirements process is to begin the translation from a wish into something a
computer can execute, in steps, keeping what separate from how because how is the
expensive thing to change (≈05:00–07:45).

Two operational tests for a story follow, and they are the most reusable thing
in the video:

- **The substitute-system test.** Imagine a completely different system — his
  example is voice or thought control — delivering the same outcome. If the
  story stops making sense, it was describing your implementation (≈16:40–16:55).
- **The outsider test.** Give the story to someone who understands the problem
  domain but knows nothing about your system. If they cannot follow it, it is
  not written at the right level (≈16:55–17:06).

He then gives the counter-example that makes the video worth citing rather than
just agreeing with: a team building firmware for a scientific instrument said
stories did not apply to them, because the bulk of three years of work sat behind
one button press and a six-hour calibration (≈08:15–09:00). Farley concedes the
case partly and reframes it: pressing the button is a constraint imposed on the
user, not the user's goal; the user's goal is to start work and know it started,
so the story is about confirmation and progress feedback, and thinking that way
also questions whether the six hours are necessary (≈09:00–12:00). The general
claim he keeps is that there is always a user-visible outcome if you look from
the user's side.

**What it contributes.**

- A definitional claim that changes the modelling options: **a story is a
  requirement** in the IEEE sense, and the difference between "story" and
  "requirement" is quality, not kind — requirements versus bad requirements
  (≈14:10–14:20). This is the strongest available argument for not minting a
  separate story class (see §3.2).
- Story structure as narrative: characters (who gains), a title so people can
  talk about it, a narrative of context and need, and a resolution showing it
  worked out (≈14:45–15:10). That is a richer set of attributes than the
  as-a/I-want/so-that template, and it is prose in every part.
- Durability: a story written this way does not change until the team's view of
  what the user wants changes (≈15:10–15:20) — the same claim 23 makes about
  why provenance and versioning matter on requirement nodes.
- Two cheap review checks (substitute system, outsider) that are *human*, not
  machine, but that can be recorded as review assertions.

### 1.3 `0HMsh459h5c` — *5 Common Mistakes In User Stories*

Published 4 August 2021, 17:27. The anti-pattern catalogue, and the source of the
vocabulary the other videos reuse.

**What it argues.** Five failures, in order (≈02:35–16:20):

1. **Requirements as remote control.** Stories that specify the solution — add a
   list box, add an order button — which are not requirements at all because
   nobody requires a list box to do a job. His illustration is the iPod click
   wheel: had the brief specified a list box, the better design would have been
   out of scope and therefore wrong. The cost is innovation, plus a team
   detached from the problem.
2. **Stories as a contract for change.** Especially in regulated settings,
   stories become detailed definitions of the change. The detail belongs to the
   conversation that happens when work starts, and a contractual story damages
   collaboration; the written word is also a low-bandwidth channel that hides
   misunderstanding.
3. **Monster stories.** A story should be completable inside one iteration, at
   most a week or two, ideally a day or two.
4. **Confusing "value to a user" with "valuable to a user".** His coinage: a
   pile of gold is valuable, a penny has value. Teams that only count the whole
   feature as valuable end up with stories that run for months.
5. **Dependent stories.** Good stories are atomic — implementable in any order.
   Manipulating the order to optimise the plan drags attention from value to a
   list of must-haves. He concedes the first story in a sequence usually costs
   more because it carries the infrastructure.

The constructive half is a worked splitting example: a login feature becomes
collecting email addresses, then registered-only content, then passwords, then
password rules, each step a small externally visible increment (≈11:20–14:00).
He also names the refactoring heuristics he borrows from Adzic and Evans:
narrow the customer segment, put the walking skeleton on crutches, simplify the
outputs (≈11:05–11:20). The closing line of the argument is that stories are a
development tool, not a religion (≈13:25–13:35). Note that the sponsor read
mentions SpecFlow — a tool name, not an adopted dialect.

**What it contributes.**

- The what-versus-how rule in its most concrete form: the failure mode is naming
  a widget.
- The size vocabulary that recurs across the set (day-or-two ideal, week or two
  maximum, iteration as the hard bound).
- **Independence/atomicity as a property of a story.** This is a planning
  property, and it is the clearest example in the set of something that belongs
  in prose or a backlog tool and not in the graph (see §3.3).
- A worked slice sequence, which is exactly the shape a fixture's story
  decomposition should imitate: each step is user-visible, none is a technical
  task.

### 1.4 `_gteHp-ZR9k` — *USER STORIES Shouldn't Be TOO BIG*

Published 4 October 2023, 15:26. A viewer question answered, and the best
statement of why small increments are an epistemic strategy rather than a
management preference.

**What it argues.** The viewer asks how to slice stories that are CRUD-like but
historically complex, having tried vertical slices that combined front end and
back end at the cost of splitting create from read. Farley's first move is to
notice that the question is phrased in implementation language — create, read,
update, delete — and that this framing is itself a symptom: stories described
that way are probably already too big and too complicated (≈01:40–03:00).

The substantive argument is against big stories on epistemic grounds. A big
story assumes the team can get it right first time, which requires perfect
foresight about what users want forever; small steps assume the team will change
its mind and are built to make that cheap, because the tests assert small pieces
of user value rather than technicalities (≈11:40–13:15). Sizing: one user need
per story, ideally a day or two, more than a week is probably too big, more than
two weeks is not a user story at all (≈05:50–06:10).

The worked example is the one to reuse in a fixture. Building a bookshop, do not
start with "create book", which is the team's perspective; start with the reader
being able to list or search books and see a price. To deliver that you do not
need create, update or delete, or a database: hard-code a book with a name and a
price. That is value without being valuable. It is easy to test precisely
because the data is known, it is atomic, and it lets the team try out the
front-end/back-end split, the first API shape, the deployment pipeline and the
first test approach on the simplest possible system (≈07:20–11:40). Later
stories add the ISBN, the cover, reviews.

**What it contributes.**

- The clearest articulation of the value/valuable distinction and its use as a
  slicing tool.
- A concrete argument that a story can be the vehicle for architecture and
  delivery decisions without the story mentioning them — which is the opposite
  of the "technical story" anti-pattern, and worth stating because it is easy to
  misread the set as saying stories never influence design.
- The claim that tests attached to a story assert *user value* rather than
  implementation detail, which is the same seam the acceptance-test video puts
  between the test case and the protocol driver.

### 1.5 `JDD5EEJgpHU` — *How to Write Acceptance Tests*

Published 19 August 2020, 14:49. The one video in the set that is about the
*mechanics* of the acceptance test, and the source of the four-layer model.

**What it argues.** Acceptance tests are written from the perspective of an
external user of the system, and the point of writing them that way is to
separate how the system works from what it should do (≈01:01–01:15). They are
business-facing and support development, written before the code, and used as
executable specifications that drive development; they evaluate the system in
life-like scenarios in production-like environments (≈01:15–01:50). The problem
is fragility: these tests start a whole system, so small changes break them, and
the failure is usually in the test infrastructure rather than the behaviour
(≈02:00–02:45).

The answer is a four-layer organisation (≈04:50–13:30):

| Layer | Contains | Knows about the system? |
|---|---|---|
| Test case | The scenario in the language of the problem domain: go to the store, search for a book, add it to the basket, check out, pay, own the book | No |
| Domain-specific language | Shared vocabulary of behaviours, defaults, aliases, optional parameters, so cases are quick to write and can be precise or vague | No |
| Protocol driver | Translation into real interactions — Selenium for a UI, calls for an API, messages for a message-driven system | **Yes, only this layer** |
| System under test | The deployed system, in a production-like environment | — |

The demonstration is that the test case says nothing about the retailer: the same
case would hold for any bookshop, including a physical one, and only the
protocol driver would change if a robot drove a real store instead of a browser
(≈10:16–11:25). He notes the example is written in Java but is organised so that
it says nothing about how the system works (≈04:50–05:15). He prefers an
internal DSL, says Gherkin via Cucumber or SpecFlow is an equally valid external
DSL, and adds the practice that matters most for reuse: treat the DSL as a thing
in its own right and share it, rather than writing every scenario from scratch
(≈13:27–14:05).

**What it contributes.**

- A named seam: **exactly one layer knows how the system works**, and it is not
  the layer the scenario lives in. For the graph this is a statement about where
  the "which code implements this step" edge should land.
- The DSL as a reusable, versioned asset in its own right — a second class of
  artefact next to the scenario, and one that 23's Gherkin-only inventory does
  not have a name for.
- The explicit statement that Gherkin is one implementation choice among two, and
  not the definition of an acceptance test.

### 1.6 `n5vzuQAToZE` — *Approval Tests vs Acceptance Tests: What's the Difference?*

Published 20 February 2026, 18:06. A conversation between Emily Bache and Kent
Beck on the *Modern Software Engineering* channel — not Farley, and included
because it defines the terms the rest of the set uses loosely.

**What it argues.** *Acceptance test* is the general term: tests written from the
customer's perspective, from the point of view of the person who decides whether
to accept the software (≈01:10–01:22). *Approval test* is a specific, narrower
technique: instead of asserting a property of the result, you print the result
and diff it against a previously approved version, so the loop is
arrange-act-print-diff rather than arrange-act-assert (≈03:00–03:30). The
consequence is a **three-valued** outcome rather than pass/fail: unchanged;
changed but acceptable (a pixel moved, a date format differs); changed and
actually wrong (≈04:00–04:25, 13:00–13:20). Beck's summary is that red means
something changed, not that something is definitely wrong (≈14:40–14:50).

Beck's reservation is operational and worth recording: an approval suite has a
long-term maintenance cost, one logical change can fail a hundred tests, and
under time pressure the temptation is to approve everything without reading it —
the same failure dynamic as manual testing (≈06:40–07:30, 10:20–11:30). The
mitigation is tooling that groups failures by cause and warns when an approval
contains something that is obviously an error (≈11:40–12:15). They also
distinguish approval testing from golden-master and snapshot testing, disliking
both names: golden master implies the approved text should never change, and
snapshot implies nobody cares what is in it, whereas approval requires a person
to look and approve while designing the test (≈16:00–17:05).

**What it contributes.**

- A clean definition of the human act: **approval is a judgement recorded against
  an artefact version**, distinct from an assertion that a machine can settle.
- The three-valued outcome, which is not the same as EARL's five values but maps
  onto them awkwardly enough to be worth deciding explicitly (§2.3).
- A warning that an approved baseline is a *versioned* artefact that changes, so
  a stored baseline without provenance goes stale in exactly the way 23 warns
  trace links do.

### 1.7 `NsOUKfzyZiU` — *Acceptance Testing Is the FUTURE of Programming*

Published 15 January 2025, 15:58. The speculative video, and the one that says
most clearly what an executable specification *is*.

**What it argues.** Programming is three activities — understanding the problem
well enough to explain it, translating that explanation into something a computer
can execute, and verifying that what was built addresses the original problem
(≈03:35–03:52). AI changes the mechanism of the second activity, not the
principles: a prompt is a program and the model is an advanced compiler
(≈02:35–02:50). That creates two problems — specifying with enough clarity, and
verifying the result when the implementation is not reproducible run to run
(≈04:20–05:16). His claim is that automated acceptance tests in the form of
executable specifications solve both: they are precise and reproducible, so they
can be the thing the AI is asked to satisfy, and they act as the safeguard when
the implementation is regenerated (≈05:16–06:50). This is presented as raising
the level of abstraction in programming — a step comparable to assembly to
high-level language — and he notes that model-driven and low-code approaches
tried the same and struggled on maintainability, flexibility and reproducibility,
whereas acceptance testing already works and fits existing workflows
(≈06:50–08:10).

The experiment is reported honestly: he fed the four-layer model to GPT-4o and
then o1, shaped the tests himself, had the model generate the application code,
and got something viable — but with more hand-holding than he wanted, and with
the model making structural mistakes such as generating a REST API and a test
harness for a web UI that could not work together (≈09:00–13:30). The unsolved
problem he names is preventing the model from cheating the tests (≈14:58–15:15).

**What it contributes.**

- The strongest statement in the set that the executable specification is the
  primary artefact and code is derivative. That is a claim about the ontology's
  centre of gravity: the spec is not a comment on the code, it is the thing with
  the stable identity.
- A precise use for the test node beyond verification: it is the *contract* that
  survives reimplementation. This is a better justification for
  `oslc_qm:validatesRequirement` than "coverage".
- Evidence that the "specification" layer is code-shaped in practice even when it
  is written in a domain language, which weakens any model that assumes a
  textual scenario file.

---

## 2. Synthesis

### 2.1 What recurs

| Practice | Where | What it is, in one line |
|---|---|---|
| Separate what from how | 1.1, 1.2, 1.3, 1.4, 1.5, 1.7 | The requirement states the outcome; implementation choice belongs to the team, and the split is what buys the freedom to change the how. |
| Story as a promise of a conversation | 1.1, 1.2, 1.3 | The story is deliberately incomplete; detail is established when work starts, with the people who wrote it. |
| Acceptance criteria as examples | 1.1, 1.5, 1.7 | The criterion is demonstrated by concrete examples; the examples become the executable specification. |
| Small, user-visible increments | 1.1, 1.3, 1.4 | Day-or-two slices, split by workflow, data variation or scenario; each slice is observable by a user. |
| Value vs valuable | 1.1, 1.3, 1.4 | A small increment can have value without being the whole valuable feature; teams that conflate them build epics. |
| External user perspective | 1.2, 1.5, 1.7 | The test and the story are written from outside the system, in the language of the problem domain. |
| Language test | 1.1, 1.2, 1.3 | If a non-technical domain expert cannot follow the story, or if the story still makes sense with a completely different delivery mechanism, it is wrong. |
| Layered specs, one seam | 1.5, 1.7 | Test case → DSL → protocol driver → system under test; only the driver knows implementation detail. |
| Human judgement is part of the result | 1.2, 1.6 | Whether an example counts as met, and whether a changed output is acceptable, are decisions by a person, recorded rather than computed. |

### 2.2 Where they disagree

**Stories versus requirements.** `KP0U3I` (2022) explicitly retracts the claim
that stories are not requirements, and argues that a story *is* a requirement in
the IEEE sense; `0HMsh459h5c` (2021) still says stories are not requirements in
the traditional sense and closes by saying they partly replace them. Read in
date order this is an evolution, not a contradiction: the later position is
requirements versus bad requirements. For the ontology it matters, because the
2022 position is an argument against a separate story class and the 2021
position is an argument for one.

**Independence of stories.** `0HMsh459h5c` states that good stories are atomic
and implementable in any order; `_gteHp-ZR9k` concedes that stories build on
earlier code and that the first in a sequence carries extra infrastructure cost.
The resolution, stated in the later video, is that independence is about
ordering not cost — but the property is soft enough that it should not be
enforced.

**Gherkin versus code.** `JDD5EEJgpHU` treats Gherkin as one option among two and
prefers an internal DSL; 1.7's experiment is code-shaped throughout. 23's
inventory, by contrast, treats the `.feature` file as *the* machine-readable BDD
artefact. Both are true of their own scope; the disagreement is about which
scope the reference fixture should assume, and it is the single most consequential
disagreement in this set (§3.1, and the flag in §4).

**Binary versus three-valued results.** `NsOUKfzyZiU` treats tests as
pass/fail contracts for regenerated code. `n5vzuQAToZE` argues that a whole
family of tests have a third state — changed and not yet judged — and that
collapsing it into failure or success loses the point. These are different test
types, but a model that stores only `passed` will misreport one of them.

**Who owns the acceptance test.** `JDD5EEJgpHU` writes it before the code as a
development driver; `n5vzuQAToZE` defines acceptance testing as the
customer's judgement, which can be manual. The two senses are both legitimate
and they produce different outcome vocabularies: a driven spec yields a machine
result, an accepted delivery yields a person's sign-off.

### 2.3 Machine-readable artefacts versus human agreement

This split is the one the ticket asks for, and it is sharp in this set.

| Produced thing | Machine-readable? | Form | Why |
|---|---|---|---|
| The story | **No, by design** | Prose: title, actor, narrative, resolution, plus an id in whatever tool holds it | It is a placeholder for a conversation; making it precise is the anti-pattern |
| The acceptance criterion | **No** | Prose, or just the list of examples the team agreed | It is a choice about which examples matter |
| The example / executable specification | **Yes** | A `.feature` scenario, or a test case in code | It is the thing that runs |
| The DSL / step vocabulary | **Yes** | Code, whether an internal DSL or Gherkin steps | Shared and versioned; not a per-scenario artefact |
| The protocol driver | **Yes** | Code | The only place the how lives |
| The run result | **Yes** | Pass/fail, or unchanged/changed/unreviewed | Emitted by the runner |
| "This diff is acceptable" | **No** | A person's approval, at a time, against a version | The judgement is the artefact |
| "This story is small enough / independent enough" | **No** | Team convention | Planning property |
| The conversation, workshops, three amigos | **No** | Speech | Produces the examples, which are then artefacts |
| Priorities, order, estimates | **No** | Backlog tool | Not a property of the artefact |

Two consequences follow. First, the machine-readable layer in this domain is
**tests and their results plus code references** — the same conclusion 23 reaches
from the standard, approached from practice. Second, the human layer is not a
residual to be cleaned up later; three of the seven videos spend most of their
time on judgements that have no schema, which is evidence that the boundary is
real rather than provisional.

---

## 3. Decision inputs

### 3.1 For #19 — the reference fixture

**1. Build the story layer as authored prose, and label the links editorial.**
23 already says stories must not be sourced from Gherkin. These videos add the
reason: the story is *supposed* to be incomplete, so a fixture that makes it
precise (one story per feature, with a full acceptance-criteria list) is testing
a shape the source material says is wrong. A Markdown file or an issue export,
with one hand-authored `story → scenario` link per story, is the honest form.
The fixture card should state that the link is an editorial assertion, exactly as
23 §7.1.1 requires.

**2. Add at least one acceptance test that is not Gherkin.** This is the
strongest new recommendation in this report. If every gold path starts at a
`.feature` file, the fixture cannot distinguish a general BDD ontology from a
Gherkin importer. One test case written in the four-layer style (test case → DSL
→ driver) and linked to the same story exercises the claim that the scenario
layer is not owned by one grammar, and it costs one small test file.

**3. Model the outcome as an assertion, not a boolean — and include an
unreviewed change.** The fixture should carry one test whose expected artefact
changed and has not been judged. That single record is what makes "does the model
distinguish a failure from an un-reviewed change?" a real question, and it is the
direct counterpart to 23's requirement for one deliberately stale link and one
flaky scenario. It also gives the fixture a second, independent use of EARL's
`cantTell`.

**4. Make the story-to-example relation visible as a set.** The videos are
consistent that acceptance criteria are *examples*, plural, chosen. A story with
exactly one scenario hides the interesting question (which examples were
considered and rejected?). Two or three scenarios per story, at least one of them
a failure or edge path as `MECG5MPy_cc` recommends, makes the criterion→example
edge meaningful.

**5. Do not put story size or ordering in the graph.** Sizing (day or two, one
iteration, two weeks) and independence are planning judgements that change
without the artefact changing. If the fixture includes them at all, put them in
the fixture card as metadata, not as triples — otherwise the gold paths will
encode a backlog convention as domain fact.

**6. Reuse the bookshop and login slices as the corpus subject matter.** Both are
worked examples in the source material and both are small enough to author
honestly. The bookshop slice in `_gteHp-ZR9k` is especially useful because it
deliberately starts *without* create/update/delete, so a fixture built from it
exercises a story whose implementation is a stub — a good test of whether the
model confuses "requirement" with "feature that exists".

### 3.2 For #6 — the metamodel

**What the ontology must carry.**

| Concept | Why the videos require it | How to carry it |
|---|---|---|
| Requirement / need | 1.2: a story *is* one in the IEEE sense; 1.1 and 1.4: the thing that stays stable while implementation changes | `oslc_rm:Requirement`, unchanged |
| Story attributes, if a story node exists | 1.2: who gains, a title to talk about, a narrative of context, a resolution | Prose fields on the node, or a `bdd:UserStory` subclass with those properties; the content is text, not structure |
| Acceptance criterion | 1.1: the criterion is demonstrated by examples; 1.3: the failure mode is a criterion that names a widget | A prose claim node, with `illustratedBy` → example/test. Do **not** give it a formal grammar |
| Example / executable specification | 1.5: the test case in problem-domain language; 1.7: the stable artefact across reimplementation | `oslc_qm:TestCase`, plus a reference to its body (file/URI), not the body inline |
| Test vocabulary / DSL | 1.5: an asset in its own right, shared across cases | A named artefact (code location or file) that test cases reference; no new class needed |
| Run result with an unreviewed state | 1.6: three-valued output; 1.2: a person decides whether the result meets the need | EARL assertion: `passed`/`failed`/`cantTell` plus `earl:mode` and `earl:assertedBy` |
| Approval, as a dated human assertion | 1.6: approval is an act against a version, not a property of the output | EARL/ PROV-O assertion on the artefact version; append a new assertion rather than overwrite the old |
| What-versus-how as a check | 1.1–1.4: all four story videos treat implementation language as the defect | **SHACL shape**, not a class: a requirement or criterion must not point at code, UI or schema nodes |

**The one genuinely new concept.** What-versus-how is the central claim of the
entire set and 23 does not name it. It is also the cheapest thing here to make
machine-checkable, because it is a statement about *edges*: no
`requirement → implementation` edge in a requirement's own definition, and no
implementation-layer node reachable from a story except through a test. That is
a shape, not a vocabulary addition, which fits 23's "names not axioms" test
exactly — and it is a check a competitor's Gherkin importer would fail.

**Should `UserStory` be a class at all?** `KP0U3I` supplies a real argument that
it need not be: if a story is a requirement in the IEEE sense and its quality is
what differs, then `rdf:type oslc_rm:Requirement` plus a marker is enough, and
the extension loses a term. The counter-argument is that the story-specific
attributes (actor, narrative, resolution) and the story-specific query ("which
stories are in this slice?") are real, and subclassing is the honest way to get
them. **Recommendation: subclass, but say in the vocabulary that the subclass
adds names and attributes, not a distinction in kind** — because the source
material explicitly denies the distinction in kind. If #6 wants the smallest
possible extension, folding story into `oslc_rm:Requirement` is defensible and
this report gives the citation for it; either way the decision should be recorded
with that reason, not with "stories are requirements" as an assumption.

**What stays out, and why.**

| Thing | Why it stays out |
|---|---|
| Story size, points, estimates | 1.1, 1.3, 1.4 give thresholds that disagree with each other (day or two, one iteration, two weeks) and that change with team speed. Not a property of the artefact |
| Story independence / atomicity | 1.3 and 1.4 disagree about how strict it is; it is a planning property |
| Backlog order and priority | 1.1 and 1.3 treat prioritisation as a conversation outcome; no artefact asserts it |
| Three amigos, workshops, "the conversation" | 1.1 and 1.3: the output is examples. The conversation itself is not data, and 23 §6 already rules it human |
| The story as contract | 1.3's anti-pattern; storing a story as a contractual obligation would encode the failure mode |
| Internal versus external DSL | 1.5: an implementation choice. The graph should record that *a* spec body exists, not which style it uses |
| The four-layer architecture | 1.5: a code-organisation pattern. It explains where the implementation edge lands; it is not a type hierarchy |
| Approval tooling, diff grouping, AI-assisted review | 1.6 and 1.7: tool and workflow detail |
| Prompting, AI code generation | 1.7: out of scope for this domain; relevant only as a rationale for why specs matter |

**One refinement to 23's edge inventory.** 23 puts the implementation edge at
`Step → StepDefinition`, sourced from Cucumber Messages. The four-layer model
refines it: in Farley's style the step lands on a *test-case or DSL* method, and
the protocol driver is a further hop, and only the driver touches the system.
So "which code implements this step" has two possible answers and the model
should say which it means. The cheap fix is to let `implementedBy` point at a
code artefact with a layer qualifier, or to accept that the fixture records the
step→test-code edge and leaves the driver edge out. This is a real choice for
#19, not a detail.

---

## 4. Where this contradicts 23, stated plainly

1. **23 §1.5 says acceptance criteria are "nowhere structured" and treats the
   scenario as the mechanism.** That is true of Gherkin and false of practice.
   The videos make the *example* the criterion, and in the preferred style the
   example is a test method in code with no `.feature` file anywhere. 23's claim
   survives only in the narrow form "Gherkin has no acceptance-criterion
   construct". The broader implication — that scenarios are where criteria live —
   is an artefact of choosing Gherkin as the reference, and the fixture must not
   inherit it silently.

2. **23 §4.6 lists `bdd:UserStory` as one of the terms no public vocabulary
   covers, implying a new class is needed.** `KP0U3I` argues a story is a
   requirement in the IEEE sense and that the industry's distinction is an error
   he has since corrected. On that reading the extension can shrink by one term:
   `oslc_rm:Requirement` with story attributes. 23 is not wrong that no
   vocabulary defines `UserStory`; it is incomplete in not considering that one
   may not be needed. This is the one place where a video changes a count in 23.

3. **23 §7.1.3's gold path begins `Scenario → Pickle → TestCase`.** That path
   exists only for Gherkin. In the four-layer style there is no Pickle and no
   `.feature`; the test case *is* the scenario. A fixture whose only gold path
   starts at a Pickle will pass while being unable to ingest the style its own
   primary source recommends. The path should either start at `TestCase` or the
   fixture should contain both shapes.

4. **23 §1.5's statement that "story is nowhere" is confirmed, not
   contradicted** — but the reason is stronger than 23 gives. The videos say the
   story is deliberately not written down in detail, so its absence from Gherkin
   is a design choice in the method, not only a gap in the grammar. That shifts
   the fixture's obligation: a story node in the fixture is a handle for a
   conversation, and it should look like one.

5. **23 §6's "what remains human" table should gain one row: the approval of a
   changed test output.** 23 covers link validity and acceptance criteria, but
   `n5vzuQAToZE` shows a third human act — a person looking at a diff and
   deciding it is acceptable — that produces a dated assertion against an
   artefact version. Without it, an "unchanged / changed / failed" model has
   nowhere to record the middle state's resolution. This is an addition to 23,
   not a correction.

6. **Nothing in this set contradicts 23's core finding** that Gherkin has no
   story or requirement construct, that the traceability edges come from OSLC,
   or that DDD's distinctions split as 23 describes. The videos do not discuss
   DDD at all.

---

## 5. Gaps in this report

- Auto-generated captions were used, so timestamps are approximate (typically
  within a few seconds) and a small number of words are mis-transcribed. Where a
  caption was garbled the surrounding argument was used, not the word.
- All seven videos are talking-head pieces with slides; no slide content was
  available, so any diagram in the originals (notably the four-layer model in
  1.5) is reconstructed from speech.
- `KP0U3I`, `0HMsh459h5c` and `_gteHp-ZR9k` are 2021–2023 videos from a channel
  whose framing has changed; no attempt was made to reconcile them with Farley's
  books (*Continuous Delivery*, *Modern Software Engineering*), which were not
  read for this report.
- The Bache/Beck conversation is included because it defines the terms, but it is
  a different genre from the rest and one of its claims (that no common testing
  vocabulary exists) is an aside, not a finding.
- No BDD tool was run, and no acceptance suite was inspected; the claim that the
  four-layer style is common in practice rests on the video's own account of the
  author's experience, not on a survey.

---

## Sources

All videos from the *Modern Software Engineering* YouTube channel, transcripts
fetched 12 December 2026. Publication dates are from the video metadata.

- `MECG5MPy_cc`, *A Practical Guide To User Stories & Requirements*, 12 Feb
  2025, 17:55 — https://www.youtube.com/watch?v=MECG5MPy_cc
- `KP0U3I-f9-Y`, *Requirement Specification vs User Stories*, 10 Aug 2022,
  17:34 — https://www.youtube.com/watch?v=KP0U3I-f9-Y
- `0HMsh459h5c`, *5 Common Mistakes In User Stories*, 4 Aug 2021, 17:27 —
  https://www.youtube.com/watch?v=0HMsh459h5c
- `_gteHp-ZR9k`, *USER STORIES Shouldn't Be TOO BIG*, 4 Oct 2023, 15:26 —
  https://www.youtube.com/watch?v=_gteHp-ZR9k
- `JDD5EEJgpHU`, *How to Write Acceptance Tests*, 19 Aug 2020, 14:49 —
  https://www.youtube.com/watch?v=JDD5EEJgpHU
- `n5vzuQAToZE`, *Approval Tests vs Acceptance Tests: What's the Difference?*
  (Emily Bache with Kent Beck), 20 Feb 2026, 18:06 —
  https://www.youtube.com/watch?v=n5vzuQAToZE
- `NsOUKfzyZiU`, *Acceptance Testing Is the FUTURE of Programming*, 15 Jan 2025,
  15:58 — https://www.youtube.com/watch?v=NsOUKfzyZiU

Borrowed heuristics named in the videos but not read for this report: Adzic and
Evans, *50 Quick Ideas to Improve Your User Stories*; Brian Marick's testing
quadrants (referenced in `JDD5EEJgpHU`).
