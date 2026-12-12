# 24b — BDD itself, and what "executable specification" actually claims

Research for issue [`24`](https://github.com/mgschiebel/graph-rag/issues/24), second
half. The first half — stories and acceptance criteria — is
[24a](24a-stories-acceptance-criteria.md); this report covers the eight videos
assigned to it: what BDD is claimed to be, and what an executable specification
is claimed to be.

Transcripts were fetched on 12 December 2026 with `yt-dlp` from the channel's
auto-generated English captions and used as working material only. Nothing here is
a transcript or a long quotation: each video is summarised in the author's own
words and cited by **video id, title and approximate timestamp**, with short
phrases quoted only where the wording itself is the claim. These videos are
**concept sources, not normative sources**. Where one states a practice, this
report records a practice; nothing here becomes a specification, and no tool's
dialect is adopted as the shape.

**Scope note.** This report does not re-derive what Gherkin, Cucumber Messages,
OSLC or EARL contain — that is [23](23-ddd-bdd-ontology.md) — and does not re-argue
the fixture's arithmetic — that is [19](19-ssdlc-corpus.md). It asks a narrower
question: *if BDD is the practice, which of its outputs are artefacts a service can
read, and which are the residue of a conversation?*

---

## 0. The answer in one page

Six findings decide the shape.

1. **The corpus is unanimous that BDD is not a tool category.** All eight videos
   separate the practice from Cucumber, SpecFlow and Gherkin, and the harshest
   statement comes from the person who wrote the first BDD runner: the move to
   plain-text feature files was, in his account, a mistake
   (`YUkk2lGLxjA`, 02:33–02:41 and 11:36–11:51). Nobody in the set defends the
   file format as the definition of the method. 23's grammar facts are untouched
   by this; 23's implicit *priority* — `.feature` as the BDD artefact — is not
   what the sources say.

2. **The chain in practice is a translation ladder, not a containment tree**:
   vague wish → user story → concrete examples → the examples written down as
   scenarios → the scenarios made executable → a passing test. Every video that
   describes the chain describes it as refinement, in that order, and says the
   early rungs must not contain implementation
   (`gXh0iUt4TXA`, 16:38–17:51; `Ju50D11EIoE`, 07:02–09:00). Gherkin's grammar
   joins at the rung where the examples are written down, which is why the story
   is absent from it — not because BDD forgot, but because the story is upstream
   of the grammar by design.

3. **The acceptance criterion has a concrete historical shape: a table on the
   back of a story card.** Dan North's account of the origin is that a story went
   on the front and a two-column "I do this / this happens" table on the back;
   Chris Matts objected that the outcome depends on context, so the table gained
   a context column and became Given / When / Then (`YUkk2lGLxjA`,
   08:18–09:16). That makes the *example* the row of a table attached to a story,
   and Gherkin's `Scenario` the same row, serialised. This is the single most
   useful fact in the set for the metamodel (§2.4).

4. **"Executable" is a property of a runner and some glue, not of the text.** The
   same specification can be expressed as Gherkin over an external DSL or as a
   test case in code over an internal DSL; the author prefers the second, calls
   the first acceptable, and both produce the same run result
   (`5CXSEINRojM`, 04:19–05:23; `YAZr3LsCzn0`, 12:22–12:33). A graph that
   assumes the scenario body is a `.feature` file has silently chosen a style the
   primary source does not prefer.

5. **Which scenarios exist is a judgement, and every video says so.** Scenario
   selection is a diminishing-returns curve around "the next most important
   thing" (`YUkk2lGLxjA`, 01:04–01:53), or the set that establishes
   "releasability" (`Z9fGG1k6P40`, 07:12–08:32), and explicitly *not* exhaustive
   coverage (`YAZr3LsCzn0`, 13:22–14:27). The scenario set is editorial; the run
   result is data. A model that treats "the scenarios in the repository" as a
   coverage claim is modelling a claim nobody made.

6. **The quality that makes a specification good is not computable, and the
   failure modes are all failures of that quality.** A scenario full of clicks and
   field names is "not a specification at all, it's a design"
   (`YAZr3LsCzn0`, 04:16–04:22). No parser can tell the two apart; only the test
   "would this survive replacing the implementation?" can
   (`YAZr3LsCzn0`, 06:44–06:52; `Z9fGG1k6P40`, 09:17–10:03). That is a human
   review, and it is the honest reason 23's trace-link validity problem is real
   rather than academic.

The consequence for #19: the fixture needs **two mechanically different
specification sources** feeding one test node, one scenario that is a design
rather than a specification, and a record of an example that was considered and
not automated. The consequence for #6: **`TestCase` is the canonical executable
unit and `Scenario` is a source form that compiles into it** — not two parallel
classes — and the judgement "this scenario states a requirement" is an assertion
with an assertor, not an inferred property.

---

## 1. The videos, one at a time

### 1.1 `gXh0iUt4TXA` — *An Ultimate Guide To BDD*

Published 14 December 2022, 18:53. The clearest single statement of what BDD is
claimed to be, and the one to cite for the ladder.

**What it argues.** BDD is widely misunderstood, and the misunderstanding is
tool-shaped: people hear "BDD" and think Cucumber or SpecFlow, which he compares
to thinking about gear sticks when the subject is driving — tools you may use, not
the thing itself (≈00:04–00:26). Collaboration and the three amigos are part of
where the value comes from, but also do not define the approach (≈00:33–00:48). What does define
it is a change of words: specification instead of test case, scenario instead of
test (≈05:49–06:04), and a change of viewpoint — describe what the software does
for whoever uses it, not how it works (≈06:11–07:05).

The argument then becomes a translation argument. Teams fail because they jump
from a wish straight to a specification of the solution; BDD is a series of
smaller steps: capture the wish as a user story that is only slightly more
precise and says nothing about mechanism, derive concrete examples that would
demonstrate the need is met, call those acceptance criteria, collect them as the
specification, then implement the plumbing that makes them run
(≈16:38–17:51). Vagueness at the start is not a defect — he says an early guess
that is more specific is more likely to be wrong (≈15:28–15:37) — and the end
state is precision enough that a computer can follow the steps (≈16:05–16:17).

Two supporting claims matter downstream. A specification written this way stays
*true* when the implementation breaks it: the test is wrong, the specification is
not (≈11:23–11:41). And the same discipline applies at unit level, not only to
whole-system acceptance tests (≈11:56–12:03, 18:01–18:06).

**Concepts contributed:** specification vs test; scenario vs test case; the
ordered ladder wish → story → example → criterion → scenario → executable;
vagueness as a feature of the early rungs; durability of a specification across
implementation change; BDD as applicable at every level of test granularity.

### 1.2 `5CXSEINRojM` — *BDD (Behavior Driven Development) | Better Executable Specifications*

Published 23 September 2020, 26:04. The video about *how* a specification becomes
executable, and the source of the external-versus-internal DSL distinction.

**What it argues.** BDD reduces the coupling between the specification and the
system under test so that the specification keeps its value when the system
changes (≈02:43–02:56); it requires no particular technology, is not only about
acceptance testing, and can be applied from the finest-grained unit test to a
whole-system functional test (≈03:15–03:36). It is about design more than
testing (≈03:40–03:41). The language of a specification should be the ubiquitous
language of the problem domain, but deliberately *not* natural language: what is
wanted is "some kind of computable simplified grammar" that a domain expert can
read and a machine can execute (≈04:19–04:40).

That grammar can be hosted two ways. External DSLs have their own parser and
tools — Gherkin as used by Cucumber and SpecFlow, FitNesse historically, JBehave
as the first genuine BDD toolkit (≈04:52–06:03). Internal DSLs host the grammar
inside an ordinary programming language (≈06:08–07:04). He states a preference
for the internal kind, on grounds of familiarity, tooling, growth and execution
speed, and says explicitly that he has no real argument against the external kind
(≈07:04–07:13). The rest is craft advice that all points the same way: naming is
design (≈10:09–11:00); use the domain's words everywhere including in code
(≈11:45–11:58); one behaviour per test, one assertion, test complexity of one
(≈15:52–17:03); name a test as the subject of a sentence beginning "should"
(≈16:33–18:09). The specification is then a readable sentence about the system
that a non-programmer can follow, whether it is written in code or in Gherkin.

The closing claim is the one to hold onto: BDD "has little to do with tools",
and the ideas matter more than the technology (≈24:49–25:31).

**Concepts contributed:** external vs internal DSL as the two encodings of one
specification concept; the DSL as a shareable, growing asset rather than
per-scenario text; "computable grammar in domain words" as the definition of the
specification language; readability for non-programmers as a property of the
*wording*, not of the file format.

### 1.3 `Xvnzclx_jIU` — *BDD's REAL Role In Software Testing*

Published 10 March 2024, 4:38. A conversation clip (the captions carry no speaker
labels; one speaker is the channel's host, the other an unnamed practitioner who
mentions revamping integration tests against a database, so treat the claims as
shared rather than individually attributed).

**What it argues.** The point of BDD is "getting the words right", and the point
of the tests is to make sure the software does what it is *meant* to do, not that
it still does what it already does (≈00:00–00:44). Given / When / Then is
presented as a *structuring device inside ordinary test code*, not as a framework
feature: it separates setup, the action under test, and the assertion, and the
speakers note that this can be done with comments in a test method rather than
with any BDD tool (≈01:04–02:04). The payoff is diagnostic: when a large
integration test fails you cannot tell whether the setup broke or the behaviour
did; when it is split, you can (≈01:30–01:50). The "ideal test" is three lines —
given this, when this happens, then that should be the outcome (≈02:24–02:38) —
and a test should have one reason to fail (≈03:02–03:08). Test names matter
because the CI failure list is read by a person: a name should tell you what
broke before you open the log (≈03:28–04:12).

**Concepts contributed:** Given/When/Then as a *thinking scaffold* available
without any BDD tooling; the three-line test as the target shape; one reason to
fail per test; the test name as the human-readable line that appears in a result
feed. The last one is a small but real modelling point: the name is not decoration
on the result, it is the part a human queries.

### 1.4 `zYj70EsD7uI` — *BDD Explained (Behaviour Driven Development)*

Published 27 May 2020, 16:28. The "what it originally was" video, and the source
of the most concrete anti-pattern in the set.

**What it argues.** BDD has become a synonym for user-focused functional testing,
which is not how it started: it was conceived as a way of teaching TDD better, and
"BDD meant test driven development done right" (≈02:37–02:43). The word changes
are the method: specification for test, scenario for test case, and set-up /
action / outcome rendered as Given / When / Then (≈03:06–03:36). Starting every
test with "should" is a deliberate trick to force the writer into stating a
desirable outcome rather than naming a method (≈03:54–04:08). Two ideas complete
the picture: the ubiquitous language, so that requirement, specification and code
share one vocabulary (≈04:43–05:48), and acceptance-test-driven development, which
lets the executable specification exist before the code and act as the business
acceptance gate (≈06:34–07:30).

The critique is the memorable part. He shows a Gherkin scenario that says the user
enters numbers and presses "add", and then asks why the specification assumes a
button: a voice- or thought-controlled calculator would satisfy the same need. The
phrase "on the screen" is the same leak (≈10:02–11:19). Then he shows what
organisations actually write — navigate here, type into this field, press that
button — and calls it "clickety-clickety" testing that does not say what is being
tested at all (≈11:31–12:19). The abstraction is what makes the specification
durable, and the format guarantees nothing.

**Concepts contributed:** BDD as a discipline inside TDD rather than a test level;
"should" as a forcing function; ubiquitous language as the reason the scenario
reads like the business; implementation leakage as the characteristic defect;
durability as the reason leakage matters. He also insists the same discipline
applies to unit tests, with the "user" of a method being another programmer
(≈13:41–15:21).

### 1.5 `YAZr3LsCzn0` — *When Behaviour Driven Development Goes WRONG!*

Published 9 February 2022, 15:18. The failure catalogue, and the most useful
video for deciding what a model can and cannot check.

**What it argues.** BDD's core is separating the specification from the
implementation and describing what the system should do without saying how
(≈01:24–01:42); doing so forces collaboration with people who understand the
problem, and forces the needs into a consistent domain language which can then be
automated into executable specifications (≈01:42–03:08). Five ways teams miss it:

1. **Confusing UI interaction with behaviour.** The typical Gherkin scenario that
   logs in by typing a username into a field "isn't really a specification at
   all, it's a design": it says what we will give the user, not what the user
   wants (≈03:58–04:25). His own fingerprint login is the counter-example, and the
   corrected scenario is shorter and more general — the user can access their
   account — which stays true across any authentication mechanism
   (≈05:13–06:37).
2. **Programming by remote control.** Specifying the solution marginalises the
   developer's actual job, which is solving the problem, and locks the team into
   an over-simple or over-complex answer (≈06:57–08:19).
3. **Long-running scenarios.** A scenario that accumulates everything the author
   thought of while they were there hides the requirement, is fragile, and is
   really several tests; the advice is one outcome per scenario
   (≈08:41–10:00).
4. **No step reuse.** Scenarios written from scratch each time signal that the
   author is not thinking in domain terms; the fix is a deliberate DSL layer and
   a four-layer test organisation — test cases in problem-domain language, the
   DSL that defines and shares that language, protocol drivers that translate it
   into real interactions, and the system under test. Only the drivers know how
   the system works (≈10:29–13:14).
5. **Scenario overload.** Using BDD scenarios as the only automated testing, or
   delegating them to a separate QA group, leads to trying to cover every case;
   that is not the job of a specification, which should drive development from
   the outside in and leave exhaustive input coverage to unit tests
   (≈13:22–14:27).

He borrows a review test from John Ferguson Smart that is worth recording because
it is checkable by a person in seconds: can you imagine this specification as an
example in your system's documentation? (≈10:09–10:21). And the closing line is
the whole argument in four words: focus on what, not how (≈15:04).

**Concepts contributed:** specification-versus-design as a distinction *inside*
the same artefact type; one outcome per scenario; the four-layer organisation and
its single implementation seam; scenario overload as the reason a scenario set is
not a coverage claim; a named, human review question for abstraction quality.

### 1.6 `YUkk2lGLxjA` — *The TRUTH About Cucumber & Behavior Driven Development (BDD)*

Published 19 September 2025, 12:39. A clip from the channel's podcast with **Dan
North** as the guest — the person who wrote JBehave and the first story runner.
The captions have no speaker labels, but the guest narrates writing JBehave and
being at the bank where the idea started, so the origin account is his. This is
the most important video in the set, because it is the originator disagreeing with
how the practice is usually modelled.

**What it argues.** The part people get right is that BDD is about communication
in order to get work done (≈00:04–00:14). The way he coaches it is by asking what
the next most important thing the system does not yet do is, and then how complete
the answer needs to be: the scenarios are the enumeration of the cases that matter
for *that* increment, chosen on a diminishing-returns curve — the most important
first, then less and less value — and anything not covered is a future piece of
work, not a gap (≈01:04–02:11). The part people miss is that "it really isn't
about writing plain text files" (≈02:33–02:41).

The history is the argument. The practice started as an internal DSL in Ruby:
Given/When/Then blocks in code, with givens reusable across scenarios and the
runner rendering step names so the suite documented itself
(≈09:47–10:54). Others wanted to round-trip the scenario into plain text and match
it with regular expressions; a grammar was then written to make that less ugly, and
that became the first Cucumber (≈10:54–11:36). North says he told them it was a
bad idea, for two reasons: the business analysts were not going to write the files,
and it introduced several levels of indirection between the text and the code
(≈11:36–11:59).

He also supplies the missing origin of acceptance criteria. A story went on the
front of an index card; on the back, a line down the middle, "I do this / this
happens" — and Chris Matts's objection was that the second column is not
determined by the first, it depends on context. Adding the context column is where
Given / When / Then came from (≈08:18–09:16). He also notes the card was small on
purpose, so the story could only be a summary (≈08:18–08:33).

**Concepts contributed:** the scenario set as a marginal-value selection, not a
coverage target; the plain-text file as an *optional serialisation* of a
specification that began life as an internal DSL; Given/When/Then as a
three-column example table whose first column is the context that makes the
outcome determinate; the story card as the
artefact that carried both the story and its examples; self-documenting step names
as an original design goal.

### 1.7 `Z9fGG1k6P40` — *TDD or BDD When It Comes To Automated Testing?*

Published 27 December 2023, 12:44. The adoption-order video, and the source of
"releasability" as the criterion for which scenarios to write.

**What it argues.** The ideal is both, but organisations with existing code should
start with BDD/ATDD because it retrofits more easily: TDD changes the shape of the
code it is applied to, so introducing it to old code is disruptive, whereas an
acceptance-level specification can be hung on almost any system as long as inputs
can be faked and outputs collected (≈04:41–06:19). The goal is not testing
perfection but eliminating dependence on manual regression testing: match what the
humans did, then run it as often as you like (≈06:19–07:12).

The method is then: learn how the organisation currently decides a release is
acceptable — its "releasability" — build a first DSL around one core behaviour
that shows the system is up and working, and grow the DSL as scenarios are added,
using the four-layer separation so that test cases never learn implementation
detail (≈07:12–09:15). His check for the right abstraction is the same substitute
test as elsewhere, stated as an engineering criterion: could I replace the whole
system with a different technology and change nothing but the protocol drivers?
(≈09:17–10:03). The remaining barrier is determinism, and he is explicit that
flaky results come from uncontrolled variables, not from automation
(≈10:30–11:47).

**Concepts contributed:** "releasability" as the human gate that decides which
scenarios matter; the DSL as the thing that grows; the substitute-system test as a
repeatable review question; determinism as the precondition for any claim about a
result.

### 1.8 `Ju50D11EIoE` — *Domain Driven Design with BDD*

Published 28 July 2021, 16:21. The only video that joins the BDD chain to DDD
explicitly, and the one that states the chain with the most precise vocabulary.

**What it argues.** Software development is modelling, and the model should be
based on the problem domain (≈02:50–03:47). The ubiquitous language is the
language a team agrees on, used everywhere, corrected when someone drifts, and
made definitive and unambiguous over time (≈03:52–05:15). BDD's contribution is to
give that language a place to live: it is the language the stories are written in,
the language the examples are written in, and the language the executable
specification is written in (≈05:45–06:20). Written that way, software that
matches the model in non-technical people's heads is easier to change, and the
product owner's "this should be easy" is usually right (≈06:03–06:31).

The chain is then stated step by step. Write down a simple behavioural idea from
the perspective of whoever benefits — if that makes you think of user stories, you
are on the right track — and if your stories mention buttons or text colours you
are doing it wrong (≈07:02–07:37). Think of an example in which the user benefits:
"this is an acceptance criteria for your story", and there may be several, each a
different way the user benefits (≈08:12–08:32). Write the scenario down and say
how you would tell the user got what they wanted: "this is a specification", and
if the system could do this you could tell the requirement inherent in the story
was met (≈08:32–08:50). Then make it executable (≈08:52–09:00).

Two claims are load-bearing. The specification is durable *because* it says
nothing about how: the only reason it changes is that the business goal changes,
and the system could be thrown away and rewritten and the spec would still be true
(≈09:06–09:40). And the translation between spec and system is a separate concern
with its own four layers — executable specifications, the DSL that defines the
shared language, protocol drivers, system under test — demonstrated by swapping a
web implementation for a function call while changing nothing but the driver
(≈10:57–14:44).

**Concepts contributed:** the chain in prose with named artefacts (story, example,
acceptance criterion, specification, executable specification); the requirement
"inherent in the story" as the thing the specification evidences; ubiquity of
language as the mechanism that makes durability possible; the four-layer seam as
the place where the implementation edge belongs; the three amigos named as the
collaboration (≈00:00–00:16).

---

## 2. Synthesis

### 2.1 What BDD is claimed to be

There is one claim everyone makes and several that only some make.

| Claim | Who makes it | Where it bites the model |
|---|---|---|
| BDD is the discipline of describing *what* a system must do, separately from *how* | all eight | The one rule the whole set agrees on, and the only one that is checkable on a graph (does this node reach code/UI?) |
| BDD is not the tools; Cucumber/SpecFlow are optional | 1.1, 1.2, 1.4, 1.5, 1.6, 1.7 | `.feature` is one serialisation of a scenario, not the definition of one |
| BDD is a way of teaching/doing TDD, not a test level | 1.1, 1.2, 1.4, 1.7 | A "BDD scenario" can be a unit test; there is no acceptance-only class of scenario |
| The specification language is a computable domain grammar, not English | 1.2, 1.4, 1.5 | Step text is formal enough to match, informal enough to read; it is not NL to be parsed semantically |
| The example is the acceptance criterion | 1.1, 1.6, 1.8 (and 24a) | Criterion → example is the edge, not a criterion node with a grammar |
| Scenario choice is a judgement about marginal value | 1.6, 1.7, 1.5 | The scenario set is editorial; only results are facts |
| A good specification survives a change of implementation | 1.1, 1.2, 1.4, 1.5, 1.7, 1.8 | Durability is the quality the review asserts; it is why 23's link validity problem exists |

### 2.2 Where the presenters disagree

**Tools, and who is allowed to be annoyed about them.** The set is not
single-minded. `5CXSEINRojM` (2020) says BDD "has little to do with tools" and
that he has no argument against external DSLs. `YAZr3LsCzn0` (2022) says you can
do it effectively in Gherkin while preferring an internal DSL.
`YUkk2lGLxjA` (2025) — the originator — says the plain-text direction was a bad
idea and gives two concrete reasons. Read in order, this looks like a drift from
tolerance to regret. It matters for #19 because 23 chose the external form as the
fixture's spine, and the source closest to the invention regards that form as the
compromised one.

**What BDD is *for*.** North's centre of gravity is communication and the choice
of the next most important thing; Farley's is the specification as a design
instrument. `Ju50D11EIoE` sits between them by making the ubiquitous language the
bridge. This is not a fixable disagreement — it is a difference in what the
practice is optimised for — and it produces two different things to store: a
record of *agreement reached* versus a record of *what the system must do*. A
service that stores only the second loses North's half; one that stores only the
first has nothing executable.

**What decides the scenario set.** North: marginal value around the next most
important increment. `Z9fGG1k6P40`: whatever the organisation uses to decide
releasability. `YAZr3LsCzn0`: not exhaustive coverage, and not a QA-owned suite.
These agree in shape and disagree in criterion; the honest conclusion is that the
criterion is organisational and does not belong in the graph.

**Whether the scenario is a test.** `Xvnzclx_jIU` and `5CXSEINRojM` treat the
scenario as a test with better words — structure, naming, one assertion.
`YAZr3LsCzn0` and `gXh0iUt4TXA` insist it is *not* a test: its job is to define
behaviour and only incidentally verify it. The disagreement is about which
artefact owns the identity, and the split matters: if a scenario is a test, its
result is the point; if it is a specification, its result is evidence that the
specification still holds.

**A conflict of interest to state plainly.** Two videos in the set carry a
sponsor read for a Gherkin tool vendor while arguing that BDD is not about
tools — `YAZr3LsCzn0` and `Ju50D11EIoE`. `5CXSEINRojM`'s sponsor list does not
include one. That does not make the anti-tool claims wrong — the origin account in
`YUkk2lGLxjA` is independent evidence — but it does mean the "tools don't matter"
line is partly funded by the tools, and a reader should weigh the origin account
more heavily than the sponsored framing.

### 2.3 Executable artefact versus collaboration ritual

This is the split the ticket asks for, and these eight videos draw it cleanly.

| Produced thing | Kind | Form | Notes |
|---|---|---|---|
| The wish / goal | ritual | Speech, or a line in a backlog tool | "Always vague"; the vagueness is correct at this rung |
| The user story | ritual (handle) | Prose, on a card, in a tracker | 24a §2.3; in this set it appears only as the rung above the example |
| The examples that would demonstrate the need | **both** — a judgement *and* an artefact | A table, a list, or a paragraph | The choice is human; once written down, each row is an artefact |
| The acceptance criterion | ritual | The set of examples plus the reason for choosing them | Nobody in the set ever writes "the criterion" as its own document |
| The scenario (as written) | executable artefact | Gherkin text, or a test case in code | May also be a *design* rather than a specification (1.5, first failure mode) |
| The DSL / step vocabulary | executable artefact | Code, or step definitions | Shared, versioned, grows; explicitly an asset in its own right |
| The protocol driver / glue | executable artefact | Code | The only layer that knows how the system works |
| The run result | executable artefact | Runner output (messages, XML, log) | The only thing here a service can read without judgement |
| The step → code edge | executable artefact, at run time | `sourceReference` in a message stream | Static analysis can guess it; only a run states it |
| "This scenario is a specification, not a design" | ritual | A person's review, at a moment, against a version | The central judgement of the whole method |
| "This scenario would survive replacing the system" | ritual | The substitute-system question, asked by a person | Repeatable wording, not a check |
| "This example is one we considered and rejected" | ritual | Usually lost; occasionally a comment | The gap the fixture can make visible |
| Three amigos, example mapping, the conversation | ritual | Speech | Produces the examples; is not data |
| "This release is acceptable" | ritual | A person's decision against a build | "Releasability"; the criterion the scenario set exists to serve |
| Naming, "should", one assertion per test | craft | Visible in the artefact, checkable by reading | Style advice; not a modelling constraint |

The general shape: **the artefact layer is text-plus-glue-plus-results, and every
judgement about whether the text is any good sits outside it.** BDD's own
literature is a long argument that the artefact is worthless without the
judgement, which is the opposite of a reason to omit the judgement from the model
— it is the reason to record it as an assertion with an assertor, as 23 §6 already
argues via EARL.

### 2.4 The one structural claim that changes the model

North's card is the reconciliation 23 does not have. It resolves the apparent
conflict between "Gherkin has no story construct" and "BDD's chain starts at a
story", without inventing anything:

- The **story** is the front of the card. It is not in the file because the card
  is not the file.
- The **examples** are the rows of the table on the back. Each row is: context,
  action, expected outcome — which is exactly Given / When / Then.
- The **scenario** is one row, written in the grammar. A Gherkin `Scenario` and a
  row of the back-of-card table are the same object at different levels of
  formality.
- The **executable specification** is the row plus the glue that makes it run.

So the relation between an acceptance criterion and a scenario is not
"requirement contains test". It is **"story is illustrated by examples; each
example is realised as a scenario"** — one story to many rows, one row to one
scenario, one scenario to one or more executable units once outlines expand.

That is compatible with 23's grammar facts and sharper than 23's phrasing, and it
produces a naming trap worth flagging loudly, because Gherkin creates it:

> **`Example` is a homonym inside the BDD stack.** In Gherkin, `Example` is a
> synonym for `Scenario` (23 §1.2). In BDD practice, "an example" is the thing an
> acceptance criterion consists of — the row *before* it is written in the
> grammar, and the thing that may be considered and never automated. These are
> the same word for two different objects at two different levels.

23 already flags a `Feature` homonym (document grouping versus product-line
variability unit). This is the second one, and it is closer to the model's centre:
a vocabulary that names both things `Example` will be unusable in exactly the
conversations this service is for.

---

## 3. Decision inputs

### 3.1 For #19 — the reference fixture

1. **Two specification sources, one test node.** At least one `.feature` run with
   Cucumber Messages, and at least one test written in the internal-DSL style with
   no `.feature` file. If every gold path enters through a `Pickle`, the fixture
   cannot distinguish a general BDD ontology from a Gherkin importer, and the
   style the primary source prefers is untested. This is the same recommendation
   as 24a §3.1.2, reached from the executable side; it is the most important
   single item in either report.

2. **Include one scenario that is a design, not a specification.** A
   click-through scenario that names fields and buttons, linked to a story but
   *not* asserted to validate any requirement. The gold path
   "which requirements are validated by tests" must exclude it. This is the
   cheapest test of the claim that validation is asserted rather than inferred
   from containment, and it is the direct counterpart of 23's deliberately stale
   link. If a shape in the fixture would reject this scenario outright, record
   that as the answer instead — but decide it deliberately, because the source
   material says this is the single most common real-world case.

3. **Include one example that was considered and not automated.** A second or
   third row for a story, present as an example, with no test case and no result.
   It gives the criterion→example edge something to hang on, it makes "what is
   not covered" a queryable question, and it is the only way the model can
   represent the selection judgement North describes without storing the
   judgement itself.

4. **Use a change of implementation, not a change of requirement, for the stale
   case.** The videos supply the concrete mechanism: a specification stays true
   when the protocol driver is swapped (web page → function call,
   `Ju50D11EIoE` 12:09–14:44). That is a *link that should remain valid* across
   a change. Pair it with a second link that should go stale (requirement text
   edited, scenario untouched). One of each is a real test of 23 §5.2.2; two of
   the same is not.

5. **Exercise the example table at both levels.** A `Scenario Outline` with an
   `Examples` table is a table of parameter sets *inside* a scenario; the
   story-card table is a set of chosen cases *above* it. They look alike and mean
   different things. Including both makes "is an `Examples` row the same kind of
   object as an acceptance criterion?" a question the fixture answers rather than
   assumes. The answer the sources imply is no: outline rows are data variations
   of one case; criteria are distinct cases the team chose to care about.

6. **Do not model the scenario selection, the releasability gate, or the
   abstraction review.** Put them in the fixture card as prose, and if the fixture
   needs them as data at all, as assertions with an assertor and a date (§3.2).
   Encoding "this set of scenarios is the release criterion" as a graph fact is
   exactly the kind of back-office convention 19 warns about.

7. **Keep the result model independent of the source style.** The `.feature` run
   and the internal-DSL test should both produce the same shape of outcome, so
   that one adapter can ingest both. 23 already establishes the two encodings
   (Cucumber Messages, Open Test Reporting) that make this possible; the fixture
   is where the claim gets tested.

### 3.2 For #6 — the metamodel

**The one structural recommendation: `TestCase` is the unit, `Scenario` is a
source form.**

23's chain already runs `Scenario → Pickle → TestCase`, so the compile step
exists. The videos say the same compile step exists in the other style, with the
test case as the hand-written artefact. Reading both together gives the cheapest
honest model:

| Node | Role | Why |
|---|---|---|
| `oslc_qm:TestCase` | **the canonical executable unit** | Both styles produce one; OSLC QM already defines it; existing `validatesRequirement` hangs off it |
| `gherkin:Scenario` | a source form that compiles to a `TestCase` | Preserves 23's grammar vocabulary without making it the only entrance |
| a test case in code | a source form that *is* a `TestCase` | No new class needed; it is the same node with no compile step |
| `oslc_qm:TestScript` | **the DSL / glue layer** | 23 lists it as a class with no job; the four-layer model gives it one — the shared, versioned vocabulary a test case runs through, distinct from the driver |
| `oslc_qm:TestResult` + `earl:outcome` | the outcome | Unchanged from 23; `earl:mode` distinguishes machine-run from human-judged |

Two consequences. First, the model has **one** test node and two ingest paths,
which is what stops the fixture from being a Gherkin importer. Second,
`TestScript` stops being dead vocabulary: the DSL is the thing that makes a
scenario easy to write, it is shared across cases, and it is exactly what the
four-layer model says should be a first-class asset.

**The validation edge must be asserted, never inferred.** `oslc_qm:validatesRequirement`
should require a recorded assertor (EARL) or at minimum a provenance trail,
because a scenario can exist, pass, and validate nothing — that is the entire
subject of `YAZr3LsCzn0`'s first failure mode. The tempting shape "every scenario
under a feature validates that feature's requirement" is false in exactly the case
that matters most.

**What the ontology must carry, added to 23 §4.6's gap list:**

| Concept | Source | How |
|---|---|---|
| Specification (as distinct from test) | 1.1, 1.2, 1.4, 1.8 | `oslc_qm:TestCase` plus a type or tag marking intended use; not a new class |
| Scenario as source form | 1.6, 1.4 | `gherkin:Scenario` with a compile edge to `TestCase` |
| Example as criterion instance | 1.6, 1.8 | A node (or an edge) above the scenario: story → example → scenario; this is the new relation 23 lacks |
| DSL / step vocabulary | 1.2, 1.5, 1.8 | `oslc_qm:TestScript`, referenced by the cases that use it |
| Protocol driver | 1.5, 1.7, 1.8 | A code artefact with a layer qualifier on `implementedBy`, not a class |
| Scenario selection / releasability | 1.6, 1.7 | Prose, or an assertion with assertor; not a graph property |
| Abstraction quality ("spec vs design") | 1.5, 1.7 | An EARL-style assertion about the scenario, made by a reviewer, at a version |
| The scenario set's non-coverage | 1.5, 1.6 | Explicitly *not* modelled; absence is not a claim |

**What stays out, and why.**

| Thing | Why it stays out |
|---|---|
| External versus internal DSL | An implementation choice; the graph records that a spec body exists and what it runs through, not which style |
| The four-layer architecture as types | A code-organisation pattern; it explains where the edge lands, it is not a taxonomy |
| "Should" naming, one assertion, cyclomatic complexity of a test | Craft advice, visible in the source, not a property of the artefact |
| The three amigos / example mapping ritual | Produces the examples; the conversation itself is not data (23 §6 already rules it human) |
| Scenario selection criteria and the releasability gate | Organisational, changes without the artefact changing |
| Exhaustive input coverage | Explicitly the wrong goal for a specification; modelling it would encode the anti-pattern |
| Cucumber-style step-definition *patterns* as schema | The pattern language is a tool detail; `sourceReference` is the fact |

**One refinement to 23's edge inventory.** 23 answers "which code implements this
step?" with a single hop, `Step → StepDefinition`. The four-layer model makes it
two: step → DSL/test-code, and test-code → protocol driver → system. Only the
second hop touches the implementation. A model that collapses both into one edge
will answer "which code implements this requirement?" with the driver, which is
true and useless. Let `implementedBy` carry a layer qualifier and say which hop is
meant. (24a §3.2 reaches the same refinement from the story side; this is the
executable-side statement of it.)

**One thing this report does *not* recommend.** Do not add a `Specification` class
alongside `TestCase`. The sources use "specification" as a *quality* claim about a
test — this one states behaviour rather than mechanism — and two classes would
encode a distinction the method insists is a matter of degree. The distinction
lives in the assertion and the review, exactly as 23's one-line rule says: what
things *are* goes in the graph; what a person *judged* goes in an assertion.

---

## 4. Where this contradicts 23, stated plainly

1. **23 §1.3 and §7.1 treat `.feature` files as *the* machine-readable BDD
   artefact.** The originator of BDD says the move to plain-text files was a bad
   idea, and that BDD "really isn't about writing plain text files"
   (`YUkk2lGLxjA`, 02:33, 11:36). 23's *facts* are unaffected — Gherkin is still
   the only BDD artefact with a grammar, and it is still what a service can read
   from a repository. What is contradicted is the priority: the format is a
   serialisation choice, and 23's inventory reads as though it were the domain.

2. **23 §1.5's diagram starts at `Feature` and descends.** That is the *document*
   chain. The chain the sources actually describe ascends from a wish and joins
   the grammar at the example: wish → story → example → scenario → executable
   (`gXh0iUt4TXA` 16:38–17:51, `Ju50D11EIoE` 07:02–09:00). Both are true of
   different things; the report's framing makes the document chain look like the
   domain chain, and the fixture must not inherit that.

3. **23 §5.1 says the missing edge is `Requirement → Feature`, nearest
   `oslc_rm:elaboratedBy`.** For the reference use that is the wrong edge to
   chase. The requirement-bearing unit in practice is the story, and what attaches
   to it is a set of examples; the edge that matters is
   **story → example → scenario**, and 23's inventory has no row for it. This is
   the largest gap either report finds, and it is a gap in the *edge list*, not in
   the standards.

4. **23 §6 says acceptance criteria are human but "the scenario is the executable
   part".** That is too generous. A scenario can be executable and validate
   nothing, because it describes a design rather than a requirement
   (`YAZr3LsCzn0`, 04:16). "Executable" and "requirement-bearing" are independent
   properties, and 23's sentence fuses them.

5. **23 §4.6 lists nine missing terms and implies the gap is a fixed set.** The
   videos add a tenth candidate — the *example* as the instance of an acceptance
   criterion — and simultaneously show that one existing term (`Example`) already
   means something else in Gherkin (§2.4). The count is not the issue; the homonym
   is, because no amount of adding terms fixes a word used for two objects.

6. **23's treatment of `Rule` needs one caveat.** 23 calls `Rule` "the closest
   thing Gherkin has to a requirement", which is right within the grammar. But in
   the practice described here, the requirement lives one level above the file, in
   the story, and `Rule` is a grouping of scenarios under a business rule. A model
   that promotes `Rule` to the requirement slot would put the requirement *inside*
   the document and lose the story layer entirely. 23's claim is defensible as
   stated; it becomes wrong the moment it is read as "use `Rule` for requirements",
   and the fixture should avoid that reading explicitly.

7. **Nothing here contradicts** 23's core findings: Gherkin has no story or
   requirement construct; the trace edges come from OSLC RM/QM; EARL is the right
   shape for outcomes; the step keyword is presentation rather than semantics. On
   the last point the origin account in `YUkk2lGLxjA` (08:18–09:16) is positive
   corroboration — Given/When/Then was introduced as *context, action, outcome*
   columns, which is precisely what `PickleStep.type` encodes.

---

## 5. Gaps in this report

- Auto-generated captions were used throughout, so timestamps are approximate
  (typically within a few seconds) and occasional words are mis-transcribed. Where
  a caption was garbled, the surrounding argument was used and the word dropped.
- All eight are talking-head videos with slides. No slide content was available,
  so the four-layer diagram and the story-card layout are reconstructed from
  speech, not read from an image.
- Two videos are podcast clips (`Xvnzclx_jIU`, `YUkk2lGLxjA`). Captions carry no
  speaker labels; the Dan North attribution rests on the guest narrating writing
  JBehave and being at the bank where the idea started. The second speaker in
  `Xvnzclx_jIU` is unidentified and is quoted only for claims the host also makes
  elsewhere.
- No BDD tool was run and no acceptance suite was inspected. The claim that the
  internal-DSL style is common in practice rests on the presenter's own account
  and preference, not on a survey; `YAZr3LsCzn0`'s "I see this all the time" about
  click-through Gherkin is the only frequency claim in the set, and it is
  unmeasured.
- Freely available material only. The books these ideas come from — *BDD in
  Action*, *Specification by Example*, *The Cucumber Book* — were not read, and
  the licensing note in 23 applies: they are trade books and could not be
  committed even if read.
- The report deliberately does not adjudicate the disagreement in §2.2. "What BDD
  is for" is a values question, and #6 needs a decision, not a verdict.

---

## Sources

All videos from the *Modern Software Engineering* YouTube channel, transcripts
fetched 12 December 2026. Publication dates are from video metadata.

- `gXh0iUt4TXA`, *An Ultimate Guide To BDD*, 14 Dec 2022, 18:53 —
  https://www.youtube.com/watch?v=gXh0iUt4TXA
- `5CXSEINRojM`, *BDD (Behavior Driven Development) | Better Executable
  Specifications*, 23 Sep 2020, 26:04 —
  https://www.youtube.com/watch?v=5CXSEINRojM
- `Xvnzclx_jIU`, *BDD's REAL Role In Software Testing*, 10 Mar 2024, 4:38 —
  https://www.youtube.com/watch?v=Xvnzclx_jIU
- `zYj70EsD7uI`, *BDD Explained (Behaviour Driven Development)*, 27 May 2020,
  16:28 — https://www.youtube.com/watch?v=zYj70EsD7uI
- `YAZr3LsCzn0`, *When Behaviour Driven Development Goes WRONG!*, 9 Feb 2022,
  15:18 — https://www.youtube.com/watch?v=YAZr3LsCzn0
- `YUkk2lGLxjA`, *The TRUTH About Cucumber & Behavior Driven Development (BDD)*
  (Dan North, in conversation), 19 Sep 2025, 12:39 —
  https://www.youtube.com/watch?v=YUkk2lGLxjA
- `Z9fGG1k6P40`, *TDD or BDD When It Comes To Automated Testing?*, 27 Dec 2023,
  12:44 — https://www.youtube.com/watch?v=Z9fGG1k6P40
- `Ju50D11EIoE`, *Domain Driven Design with BDD*, 28 Jul 2021, 16:21 —
  https://www.youtube.com/watch?v=Ju50D11EIoE

Named in the videos but not read for this report: John Ferguson Smart's
specification-review talk (`YAZr3LsCzn0`); the origin descriptions on the early
BDD wiki and in Dan North's *Introducing BDD* (CC BY 3.0, cited in 23).
