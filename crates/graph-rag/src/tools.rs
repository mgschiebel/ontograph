//! Tool-handler contract and dispatch table. The eight MCP tools (service spec §3.2) each
//! implement [`ToolHandler`]; the `query` and `describe` adapters are registered here so a
//! transport can answer `tools/call` without knowing about either module (ticket #70).

use crate::describe;
use crate::discover::PolicyMode;
use crate::query::{self, QueryConfig, QueryResult};
use crate::response::{Completeness, ExtractionTrust, Fact, Status, ToolResponse};
use crate::store::Store;

pub struct ToolRequest {
    pub tool: String,
    pub input: String,
}

#[derive(Debug)]
pub struct ToolError(pub String);

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ToolError {}

pub trait ToolHandler: Send + Sync {
    fn name(&self) -> &'static str;
    fn handle(&self, request: &ToolRequest) -> Result<ToolResponse, ToolError>;
}

/// A transport-agnostic dispatch table: one handler per tool name, `None` for an unknown name.
#[derive(Default)]
pub struct ToolRegistry<'a> {
    handlers: Vec<Box<dyn ToolHandler + 'a>>,
}

impl<'a> ToolRegistry<'a> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, handler: impl ToolHandler + 'a) {
        self.handlers.push(Box::new(handler));
    }

    pub fn dispatch(&self, request: &ToolRequest) -> Option<Result<ToolResponse, ToolError>> {
        self.handlers
            .iter()
            .find(|handler| handler.name() == request.tool)
            .map(|handler| handler.handle(request))
    }
}

/// The tools this slice serves: `query` and `describe` (service spec §3.2).
pub fn service_registry<'a>(
    store: &'a (dyn Store + Send + Sync),
    mode: PolicyMode,
) -> ToolRegistry<'a> {
    let mut registry = ToolRegistry::new();
    registry.register(QueryTool { store, mode });
    registry.register(DescribeTool { store });
    registry
}

/// `query` takes the pinned `{"sparql": "..."}` arguments (#51).
struct QueryTool<'a> {
    store: &'a (dyn Store + Send + Sync),
    mode: PolicyMode,
}

#[derive(serde::Deserialize)]
struct QueryArguments {
    sparql: String,
}

impl ToolHandler for QueryTool<'_> {
    fn name(&self) -> &'static str {
        "query"
    }

    fn handle(&self, request: &ToolRequest) -> Result<ToolResponse, ToolError> {
        let arguments: QueryArguments = arguments(request)?;
        let query = query::parse(&arguments.sparql).map_err(tool_error)?;
        let result = query::execute_dyn(self.store, &query, &QueryConfig { mode: self.mode })
            .map_err(tool_error)?;
        Ok(query_response(result))
    }
}

/// `describe` takes the pinned `{"iri": "..."}` arguments (#51, research #22).
struct DescribeTool<'a> {
    store: &'a (dyn Store + Send + Sync),
}

#[derive(serde::Deserialize)]
struct DescribeArguments {
    iri: String,
}

impl ToolHandler for DescribeTool<'_> {
    fn name(&self) -> &'static str {
        "describe"
    }

    fn handle(&self, request: &ToolRequest) -> Result<ToolResponse, ToolError> {
        let arguments: DescribeArguments = arguments(request)?;
        describe::describe(self.store, &arguments.iri).map_err(tool_error)
    }
}

/// The `arguments` object is the handler's input, as compact JSON.
fn arguments<T: serde::de::DeserializeOwned>(request: &ToolRequest) -> Result<T, ToolError> {
    serde_json::from_str(&request.input)
        .map_err(|error| ToolError(format!("{} arguments: {error}", request.tool)))
}

fn tool_error(error: impl std::fmt::Display) -> ToolError {
    ToolError(error.to_string())
}

/// One curated fact per row, cited by that row; the counts come from the rows themselves.
fn query_response(result: QueryResult) -> ToolResponse {
    // shortcut: lenient `undeclared_terms` are not carried (the envelope has no warning field),
    // add the field and surface them when #8 pins lenient flagging.
    let facts: Vec<Fact> = result
        .rows
        .iter()
        .map(|row| Fact {
            text: row
                .bindings
                .iter()
                .map(|(name, term)| format!("?{name} = {}", describe::term_text(term)))
                .collect::<Vec<_>>()
                .join(" ; "),
            extraction_trust: ExtractionTrust::Curated,
        })
        .collect();
    let citations = result.rows.iter().map(|row| row.citation.clone()).collect();
    let total_matches = result.rows.len();
    let returned = facts.len();
    ToolResponse {
        status: if returned == 0 {
            Status::NoResults
        } else {
            Status::Ok
        },
        facts,
        citations,
        path: Vec::new(),
        ontology_terms: Vec::new(),
        completeness: Completeness {
            returned,
            offset: 0,
            total_matches,
            remaining: total_matches.saturating_sub(returned),
            complete: returned >= total_matches,
            handle: None,
            next_cursor: None,
            full_result_bytes: None,
            note: None,
        },
    }
}
