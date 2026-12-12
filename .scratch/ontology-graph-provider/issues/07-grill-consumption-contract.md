Type: grilling
Status: open
Blocked by: 01, 04

## Question

What exactly do the agents call, and what must every answer carry?

Settle:

- Tool surface: does the agent ask a natural-language question, a structured graph query, or a mix? If a mix, what stops the agent from authoring queries the ontology does not sanction?
- Response contract: for each call, what comes back — ranked facts, a subgraph, paths with explanations, citations to source documents, confidence scores, or ontology terms used. Which of these does an agent need to act safely, and which is decoration?
- Read-only or write: may agents assert facts into the graph, and if so, what validation stands between the agent and the store?
- Size discipline: what happens when the answer exceeds the context window — truncate, paginate, summarise, or refuse.
- Failure honesty: what does the service return when the ontology has no path to the answer, and how does that differ from "no results".

An answer here should be specific enough that a tool schema could be sketched from it.
