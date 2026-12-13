//! Tool-handler contract and dispatch table. The eight MCP tools (service spec §3.2) each
//! implement [`ToolHandler`]; the `query`, `describe` and `trace` adapters are registered here so
//! a transport can answer `tools/call` without knowing about any of those modules (ticket #70).

use crate::describe;
use crate::discover::PolicyMode;
use crate::page::{PageError, PageStore};
use crate::query::{self, QueryConfig, QueryError, QueryErrorKind, QueryResult};
use crate::response::{Completeness, ExtractionTrust, Fact, Status, ToolResponse};
use crate::store::Store;
use crate::trace;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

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

/// The tools this slice serves: `query`, `describe` and `trace` (service spec §3.2). `pages` is
/// the server's one page store, shared by every transport so a handle minted on one connection can
/// be followed on the next (§3.4).
pub fn service_registry<'a>(
    store: &'a (dyn Store + Send + Sync),
    mode: PolicyMode,
    pages: &'a Mutex<PageStore>,
) -> ToolRegistry<'a> {
    let mut registry = ToolRegistry::new();
    registry.register(QueryTool { store, mode, pages });
    registry.register(DescribeTool { store });
    registry.register(TraceTool { store });
    registry
}

/// `query` takes the pinned `{"sparql": "..."}` arguments (#51), or a follow-up page's
/// `{"handle": "...", "cursor": "..."}` with no `sparql` (§3.4, #15).
struct QueryTool<'a> {
    store: &'a (dyn Store + Send + Sync),
    mode: PolicyMode,
    pages: &'a Mutex<PageStore>,
}

#[derive(serde::Deserialize)]
struct QueryArguments {
    #[serde(default)]
    sparql: Option<String>,
    #[serde(default)]
    handle: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
}

impl ToolHandler for QueryTool<'_> {
    fn name(&self) -> &'static str {
        "query"
    }

    fn handle(&self, request: &ToolRequest) -> Result<ToolResponse, ToolError> {
        let arguments: QueryArguments = arguments(request)?;
        // A page frame is routed by its handle before any `sparql` parsing: it carries neither
        // `sparql` nor the original query, only the state the server minted.
        if let (Some(handle), Some(cursor)) = (&arguments.handle, &arguments.cursor) {
            return self
                .pages
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .follow(handle, cursor, now_seconds())
                .or_else(page_failure);
        }
        let Some(sparql) = arguments.sparql else {
            return Err(ToolError(
                "query arguments: missing `sparql` or a `handle` with `cursor`".to_owned(),
            ));
        };
        let query = match query::parse(&sparql) {
            Ok(query) => query,
            Err(error) => return query_failure(error),
        };
        let result = match query::execute_dyn(self.store, &query, &QueryConfig { mode: self.mode }) {
            Ok(result) => result,
            Err(error) => return query_failure(error),
        };
        self.pages
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .first(query_response(result), now_seconds())
            .or_else(page_failure)
    }
}

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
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
        match describe::describe(self.store, &arguments.iri) {
            Ok(response) => Ok(response),
            Err(error) => query_failure(error),
        }
    }
}

/// `trace` takes `{"from": "<iri>"}` for an outgoing path or `{"to": "<iri>"}` for a reverse path.
struct TraceTool<'a> {
    store: &'a (dyn Store + Send + Sync),
}

#[derive(serde::Deserialize)]
struct TraceArguments {
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    to: Option<String>,
}

impl ToolHandler for TraceTool<'_> {
    fn name(&self) -> &'static str {
        "trace"
    }

    fn handle(&self, request: &ToolRequest) -> Result<ToolResponse, ToolError> {
        let arguments: TraceArguments = arguments(request)?;
        match trace::trace(
            self.store,
            arguments.from.as_deref(),
            arguments.to.as_deref(),
        ) {
            Ok(response) => Ok(response),
            Err(error) => query_failure(error),
        }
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

/// A refusal is an answer the agent can correct (§3.4): a result carrying `status: "refused"` and
/// the error's narrowing hint. Only a genuine fault becomes a protocol error.
fn query_failure(error: QueryError) -> Result<ToolResponse, ToolError> {
    if is_refusal(error.kind()) {
        Ok(refusal_response(&error))
    } else {
        Err(tool_error(error))
    }
}

/// Every `QueryErrorKind` is a refusal the agent can correct except `Store`; classify by that
/// exception rather than a whitelist so a kind added later is a refusal by default and can never
/// silently become `-32603`. Argument deserialisation faults are separate `ToolError`s.
fn is_refusal(kind: QueryErrorKind) -> bool {
    kind != QueryErrorKind::Store
}

/// A refusal names the offending term or graph as `<iri>` in its message; surface that IRI (§3.2).
fn named_terms(error: &QueryError) -> Vec<String> {
    if !matches!(
        error.kind(),
        QueryErrorKind::UndeclaredTerm | QueryErrorKind::Uncited
    ) {
        return Vec::new();
    }
    error
        .to_string()
        .split('<')
        .skip(1)
        .filter_map(|rest| rest.split_once('>').map(|(term, _)| term.to_owned()))
        .collect()
}

/// A page refusal is an answer the caller can correct (§3.4, #48): an over-cap result or a dead
/// handle yields the refusal carrier with its recovery hint, never a truncated page or `-32603`.
fn page_failure(error: PageError) -> Result<ToolResponse, ToolError> {
    Ok(refusal(error.hint(), Vec::new()))
}

fn refusal_response(error: &QueryError) -> ToolResponse {
    refusal(error.hint(), named_terms(error))
}

fn refusal(hint: Option<&str>, ontology_terms: Vec<String>) -> ToolResponse {
    ToolResponse {
        status: Status::Refused,
        facts: Vec::new(),
        citations: Vec::new(),
        path: Vec::new(),
        ontology_terms,
        completeness: Completeness {
            returned: 0,
            offset: 0,
            total_matches: 0,
            remaining: 0,
            complete: true,
            handle: None,
            next_cursor: None,
            full_result_bytes: None,
            note: hint.map(str::to_owned),
        },
    }
}

/// One curated fact per row, cited by that row; the counts come from the rows themselves.
fn query_response(result: QueryResult) -> ToolResponse {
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
        ontology_terms: result.undeclared_terms,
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
