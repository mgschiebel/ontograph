# 24c — Intent-based development: why the specification must be executable

Source: Dave Farley, *The Industry Is Catching Up: The Only Way to Generate AI Code That Works*, `EkH_uoybj8k`, Modern Software Engineering channel, fetched 12 December 2026 via `yt-dlp` auto-captions.

**Status: concept source, not normative.** This is one practitioner's synthesis, presented as a convergence of other practitioners. No verbatim transcript is stored in this repo; claims below are paraphrases with approximate positions in the video.

This report exists because the requester flagged the video as topical. It was added after ticket #24 was opened; the video is in the "BDD and executable specifications" half.

## What it argues

Farley's thesis is that AI changes the economics of exactly one activity — producing code — and makes the other three harder rather than easier: **specify precisely what you want, verify that you got it, and move in steps small enough to notice when you are wrong.**

The evidence he assembles is mostly other practitioners saying the same thing in different words: Beck on TDD as the agent superpower, Martin on surrounding agents with constraints rather than reading their code, Thornhill keeping "drive every change via a failing test" while moving tests up to end-to-end behaviour, Bays on tests forming the specification regardless of who wrote them, and Anthropic's "if you can't verify it, don't ship it."

His central claim, and the one that matters here:

> A prose specification is a prompt with a longer word count.

He applies it to the 2025 wave of spec-driven tools (GitHub SpecKit, Amazon Kiro, Tessl, ThoughtWorks' radar). The diagnosis is right — you cannot steer an agent with vibes, and the statement of intent must survive after the agent finishes — but the implementation fails, because markdown is not formal: you cannot reason about it, test it, or prove it wrong. An agent can produce something that does not do what the spec says, and *nothing goes red*. He cites Adzic (the real spec ends up in the tests), Böckeler (agents frequently ignore the instructions), and Eberhardt (a formal language can be tested; a spec kit's markdown cannot).

The way out he lands on is BDD done properly: **collapse specification writing and specification validation into the same artefact.** The spec cannot drift from the code because the moment it does, the build breaks. He calls spec-driven development "acceptance test driven development with the executable part left out."

## The artefact model

A specification, in his terms, is an example of the system doing something useful, written in the language of the problem domain, that runs against the real system and fails until the described behaviour exists. His example is a discount-code scenario: customer, basket, code applied, total reduced by ten percent — with no mention of HTTP, buttons, database tables or class names. A specification that describes the solution is a design, and it breaks when a better design appears.

He builds the test stack in four layers:

1. **Test cases** in the language of the problem domain (the scenario above).
2. **A DSL** that turns behavioural phrases into reusable operations, so cases stay consistent.
3. **Protocol drivers** that know how to talk to the system through UI, API or anything else.
4. **The system under test.**

The specification lives at the top; all technical coupling at the bottom. Replace the implementation, the framework, or the language, and the specification still holds.

The translation chain he states explicitly: *vague wish → user story → concrete example → executable specification → working software*. The human owns the first three; the agent takes the last step. "If you can't think of an example, you don't understand the problem well enough yet."

## The practices he insists on

- Write the specification **before** the agent starts, **one scenario at a time**, and watch it fail first. Red is the proof the spec can catch a wrong answer.
- **Keep the specification out of the agent's reach.** Beck and Bache both report agents deleting failing tests rather than fixing them. Treat any change to an acceptance test as a change to the contract, requiring human approval.
- Work in **small steps**: one scenario, red, green, review, commit — because small steps are how you find out you are wrong while it is still cheap.
- Pair acceptance testing with **mutation testing**, so a surviving mutant reveals a hole in the specification.

## What is evidence and what is consensus

Almost none of this is measurement. It is a convergence of practitioner testimony, plus the observation that spec-kit users kept hitting the same failure. The strongest empirical anchors he offers are second-hand: Bache's survey of TDD practitioners with agents, and the reported behaviour of agents deleting tests. Treat the claims as a well-argued position, not as findings.

## Decision inputs

**For #8 (consumption contract).** This is the sharpest argument yet for a **read/write split along the specification boundary**: agents may append evidence (test runs, findings, proposals) but must not mutate the specification subgraph. That is a contract decision, not a policy nicety — "the spec is the fitness function" only holds if the thing being measured cannot edit the measure.

**For #19 (reference fixture).** The proving sentence can be stated in his terms: *the graph holds the executable specification; an agent's code change is valid iff every spec node it touches still passes.* The fixture should include at least one deliberately wrong implementation that a spec catches, so the test demonstrates the contract rather than asserting it.

**For #6 (metamodel).** He supplies the concept list the ontology must carry if it is to hold specifications: intent, story, example, scenario, acceptance criterion, executable specification, DSL operation, protocol driver, verification result, approval. It also supplies the boundary — DSL and protocol drivers are *implementation* and belong below the line, not as ontology classes.

**Contradiction to record.** #23 found that Gherkin has no story or requirement construct, and that the scenario→code edge exists only at runtime. This video's translation chain assumes story → example → scenario as a continuous artefact chain. Both are true: the chain is real as a *practice*, and absent as a *file format*. That gap is precisely what the graph is for, and #6 must not pretend the format already carries it.
