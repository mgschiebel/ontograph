// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Tool-handler contract and dispatch table. The eight MCP tools (service spec §3.2) each
//! implement [`ToolHandler`]; the `query`, `describe` and `trace` adapters are registered here so
//! a transport can answer `tools/call` without knowing about any of those modules (ticket #70).

use crate::asof;
use crate::describe;
use crate::discover::{PolicyMode, Validation, ViolationPolicy, WritePolicy};
use crate::explain;
use crate::model::{GraphName, Literal, NamedNode, Quad, Term};
use crate::page::{PageError, PageStore};
use crate::policy::PolicyChecks;
use crate::query::{self, QueryConfig, QueryError, QueryErrorKind, QueryResult};
use crate::response::{Completeness, ExtractionTrust, Fact, ResponseMeta, Status, ToolResponse};
use crate::schema;
use crate::scope::Scope;
use crate::store::{Store, StoreError};
use crate::trace;
use crate::transform::{self, Transform, TransformError};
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

/// The tools this slice serves: `query`, `as_of`, `describe`, `trace`, `explain` and `transform`
/// (service spec §3.2).
/// `pages` is the server's one page store, shared by every transport so a handle minted on one
/// connection can be followed on the next (§3.4).
pub fn service_registry<'a>(
    store: &'a (dyn Store + Send + Sync),
    mode: PolicyMode,
    pages: &'a Mutex<PageStore>,
    writes: WritePolicy,
    violation_policy: ViolationPolicy,
    validation: Validation,
) -> ToolRegistry<'a> {
    let mut registry = ToolRegistry::new();
    registry.register(QueryTool { store, mode, pages });
    registry.register(AsOfTool { store, mode, pages });
    registry.register(DescribeTool { store });
    registry.register(SchemaTool { store, pages });
    registry.register(TraceTool { store, pages });
    registry.register(ExplainTool { store, pages });
    registry.register(TransformTool {
        store,
        mode,
        writes,
        violation_policy,
        validation,
    });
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
    /// #86: the attach set; omitted means `urn:graph:default` only.
    #[serde(default)]
    graphs: Option<Vec<String>>,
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
        let scope = match Scope::parse(arguments.graphs) {
            Ok(scope) => scope,
            Err(error) => return query_failure(error),
        };
        let query = match query::parse(&sparql) {
            Ok(query) => query,
            Err(error) => return query_failure(error),
        };
        let result = match query::execute_dyn(
            self.store,
            &query,
            &QueryConfig { mode: self.mode },
            &scope,
        ) {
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

/// `as_of` is the pinned query (#55): `{"sparql", "graphs"?, "version" xor "at"}`, or a follow-up
/// page's `{"handle", "cursor"}`. It evaluates the bounded subset against a commit snapshot and
/// reports the resolved pin as `_meta["ontograph/as_of"]`.
struct AsOfTool<'a> {
    store: &'a (dyn Store + Send + Sync),
    mode: PolicyMode,
    pages: &'a Mutex<PageStore>,
}

#[derive(serde::Deserialize)]
struct AsOfArguments {
    #[serde(default)]
    sparql: Option<String>,
    #[serde(default)]
    version: Option<u64>,
    #[serde(default)]
    at: Option<String>,
    #[serde(default)]
    handle: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
    /// #86: the attach set; omitted means `urn:graph:default` only.
    #[serde(default)]
    graphs: Option<Vec<String>>,
}

impl ToolHandler for AsOfTool<'_> {
    fn name(&self) -> &'static str {
        "as_of"
    }

    fn handle(&self, request: &ToolRequest) -> Result<ToolResponse, ToolError> {
        let arguments: AsOfArguments = arguments(request)?;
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
                "as_of arguments: missing `sparql` or a `handle` with `cursor`".to_owned(),
            ));
        };
        let scope = match Scope::parse(arguments.graphs) {
            Ok(scope) => scope,
            Err(error) => return query_failure(error),
        };
        let pin = match asof::resolve(self.store, arguments.version, arguments.at.as_deref()) {
            Ok(Some(pin)) => pin,
            // A time before the first commit (or between the install and the first transform) is an
            // answer, not a fault (§4.2).
            Ok(None) => {
                return self
                    .pages
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .first(no_results(), now_seconds())
                    .or_else(page_failure);
            }
            Err(error) => return query_failure(error),
        };
        let query = match query::parse(&sparql) {
            Ok(query) => query,
            Err(error) => return query_failure(error),
        };
        let result = match query::execute_pinned(
            self.store,
            &query,
            &QueryConfig { mode: self.mode },
            &scope,
            &pin,
        ) {
            Ok(result) => result,
            Err(error) => return query_failure(error),
        };
        let mut response = query_response(result);
        response.meta = Some(ResponseMeta { as_of: pin });
        self.pages
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .first(response, now_seconds())
            .or_else(page_failure)
    }
}

fn no_results() -> ToolResponse {
    ToolResponse {
        status: Status::NoResults,
        facts: Vec::new(),
        citations: Vec::new(),
        path: Vec::new(),
        ontology_terms: Vec::new(),
        completeness: Completeness {
            returned: 0,
            offset: 0,
            total_matches: 0,
            remaining: 0,
            complete: true,
            handle: None,
            next_cursor: None,
            full_result_bytes: None,
            note: None,
        },
        meta: None,
    }
}

/// `describe` takes the pinned `{"iri": "..."}` arguments (#51, research #22), and optionally a
/// commit pin (`version` xor `at`, #55's `as_of` semantics).
struct DescribeTool<'a> {
    store: &'a (dyn Store + Send + Sync),
}

#[derive(serde::Deserialize)]
struct DescribeArguments {
    iri: String,
    /// #86: the attach set; omitted means `urn:graph:default` only.
    #[serde(default)]
    graphs: Option<Vec<String>>,
    /// The pin: a commit version, or an RFC3339 UTC instant. At most one; omitted means now.
    #[serde(default)]
    version: Option<u64>,
    #[serde(default)]
    at: Option<String>,
}

impl ToolHandler for DescribeTool<'_> {
    fn name(&self) -> &'static str {
        "describe"
    }

    fn handle(&self, request: &ToolRequest) -> Result<ToolResponse, ToolError> {
        let arguments: DescribeArguments = arguments(request)?;
        let scope = match Scope::parse(arguments.graphs) {
            Ok(scope) => scope,
            Err(error) => return query_failure(error),
        };
        let pin = match read_pin(self.store, arguments.version, arguments.at.as_deref()) {
            Ok(ReadPin::Current) => None,
            Ok(ReadPin::At(pin)) => Some(pin),
            // A time before the first commit: nothing had been committed yet (§4.2).
            Ok(ReadPin::BeforeFirst) => return Ok(no_results()),
            Err(error) => return query_failure(error),
        };
        match describe::describe_in(self.store, &arguments.iri, &scope, pin.as_ref()) {
            Ok(response) => Ok(pinned(response, pin.as_ref())),
            Err(error) => query_failure(error),
        }
    }
}

/// A read's pin: absent means the current state; present resolves to a commit, or to no commit at
/// all when the instant precedes the store's first (#55).
enum ReadPin {
    Current,
    BeforeFirst,
    At(asof::Pin),
}

fn read_pin(
    store: &dyn Store,
    version: Option<u64>,
    at: Option<&str>,
) -> Result<ReadPin, QueryError> {
    if version.is_none() && at.is_none() {
        return Ok(ReadPin::Current);
    }
    Ok(match asof::resolve(store, version, at)? {
        Some(pin) => ReadPin::At(pin),
        None => ReadPin::BeforeFirst,
    })
}

/// A pinned read reports the pin it resolved as `_meta["ontograph/as_of"]` (#55).
fn pinned(mut response: ToolResponse, pin: Option<&asof::Pin>) -> ToolResponse {
    if let Some(pin) = pin {
        response.meta = Some(ResponseMeta { as_of: pin.clone() });
    }
    response
}

/// `schema` (#101 W4): the declared classes and properties of the attach set with their kind and
/// `rdfs:domain`/`rdfs:range`, paged like `query` and pinnable like `describe`. A skill learns the
/// vocabulary here instead of being refused by strict mode first.
struct SchemaTool<'a> {
    store: &'a (dyn Store + Send + Sync),
    pages: &'a Mutex<PageStore>,
}

#[derive(serde::Deserialize)]
struct SchemaArguments {
    /// #86: the attach set; omitted means `urn:graph:default` only.
    #[serde(default)]
    graphs: Option<Vec<String>>,
    #[serde(default)]
    version: Option<u64>,
    #[serde(default)]
    at: Option<String>,
    #[serde(default)]
    handle: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
}

impl ToolHandler for SchemaTool<'_> {
    fn name(&self) -> &'static str {
        "schema"
    }

    fn handle(&self, request: &ToolRequest) -> Result<ToolResponse, ToolError> {
        let arguments: SchemaArguments = arguments(request)?;
        if let (Some(handle), Some(cursor)) = (&arguments.handle, &arguments.cursor) {
            return self
                .pages
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .follow(handle, cursor, now_seconds())
                .or_else(page_failure);
        }
        let scope = match Scope::parse(arguments.graphs) {
            Ok(scope) => scope,
            Err(error) => return query_failure(error),
        };
        let pin = match read_pin(self.store, arguments.version, arguments.at.as_deref()) {
            Ok(ReadPin::Current) => None,
            Ok(ReadPin::At(pin)) => Some(pin),
            Ok(ReadPin::BeforeFirst) => return Ok(no_results()),
            Err(error) => return query_failure(error),
        };
        match schema::schema(self.store, &scope, pin.as_ref()) {
            Ok(response) => self
                .pages
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .first(pinned(response, pin.as_ref()), now_seconds())
                .or_else(page_failure),
            Err(error) => query_failure(error),
        }
    }
}

/// `trace` takes `{"from": "<iri>"}` for an outgoing path or `{"to": "<iri>"}` for a reverse path,
/// or `{"handle": "...", "cursor": "..."}` to continue a paged path (§3.4), and optionally a
/// commit pin (`version` xor `at`).
struct TraceTool<'a> {
    store: &'a (dyn Store + Send + Sync),
    pages: &'a Mutex<PageStore>,
}

#[derive(serde::Deserialize)]
struct TraceArguments {
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    handle: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
    /// #86: the attach set; omitted means `urn:graph:default` only.
    #[serde(default)]
    graphs: Option<Vec<String>>,
    /// The pin: a commit version, or an RFC3339 UTC instant. At most one; omitted means now.
    #[serde(default)]
    version: Option<u64>,
    #[serde(default)]
    at: Option<String>,
}

impl ToolHandler for TraceTool<'_> {
    fn name(&self) -> &'static str {
        "trace"
    }

    fn handle(&self, request: &ToolRequest) -> Result<ToolResponse, ToolError> {
        let arguments: TraceArguments = arguments(request)?;
        if let (Some(handle), Some(cursor)) = (&arguments.handle, &arguments.cursor) {
            return self
                .pages
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .follow(handle, cursor, now_seconds())
                .or_else(page_failure);
        }
        let scope = match Scope::parse(arguments.graphs) {
            Ok(scope) => scope,
            Err(error) => return query_failure(error),
        };
        let pin = match read_pin(self.store, arguments.version, arguments.at.as_deref()) {
            Ok(ReadPin::Current) => None,
            Ok(ReadPin::At(pin)) => Some(pin),
            Ok(ReadPin::BeforeFirst) => {
                return self
                    .pages
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .first_path(no_results(), now_seconds())
                    .or_else(page_failure);
            }
            Err(error) => return query_failure(error),
        };
        match trace::trace_in(
            self.store,
            arguments.from.as_deref(),
            arguments.to.as_deref(),
            &scope,
            pin.as_ref(),
        ) {
            Ok(response) => self
                .pages
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .first_path(pinned(response, pin.as_ref()), now_seconds())
                .or_else(page_failure),
            Err(error) => query_failure(error),
        }
    }
}

/// `explain` takes `{"iri": "<iri>"}` for a node or assertion, or `{"from": "<iri>"}` for a path
/// (service spec §3.2, #59), or `{"handle": "...", "cursor": "..."}` to continue a paged path
/// explanation (#75), and optionally a commit pin (`version` xor `at`).
struct ExplainTool<'a> {
    store: &'a (dyn Store + Send + Sync),
    pages: &'a Mutex<PageStore>,
}

#[derive(serde::Deserialize)]
struct ExplainArguments {
    #[serde(default)]
    iri: Option<String>,
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    handle: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
    /// #86: the attach set; omitted means `urn:graph:default` only.
    #[serde(default)]
    graphs: Option<Vec<String>>,
    /// The pin: a commit version, or an RFC3339 UTC instant. At most one; omitted means now.
    #[serde(default)]
    version: Option<u64>,
    #[serde(default)]
    at: Option<String>,
}

impl ToolHandler for ExplainTool<'_> {
    fn name(&self) -> &'static str {
        "explain"
    }

    fn handle(&self, request: &ToolRequest) -> Result<ToolResponse, ToolError> {
        let arguments: ExplainArguments = arguments(request)?;
        if let (Some(handle), Some(cursor)) = (&arguments.handle, &arguments.cursor) {
            return self
                .pages
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .follow(handle, cursor, now_seconds())
                .or_else(page_failure);
        }
        let scope = match Scope::parse(arguments.graphs) {
            Ok(scope) => scope,
            Err(error) => return query_failure(error),
        };
        let pin = match read_pin(self.store, arguments.version, arguments.at.as_deref()) {
            Ok(ReadPin::Current) => None,
            Ok(ReadPin::At(pin)) => Some(pin),
            // A time before the first commit: nothing had been committed yet (§4.2).
            Ok(ReadPin::BeforeFirst) => return Ok(no_results()),
            Err(error) => return query_failure(error),
        };
        match explain::explain_in(
            self.store,
            arguments.iri.as_deref(),
            arguments.from.as_deref(),
            &scope,
            pin.as_ref(),
        ) {
            Ok(response) if arguments.from.is_some() => self
                .pages
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .first_path(pinned(response, pin.as_ref()), now_seconds())
                .or_else(page_failure),
            Ok(response) => self
                .pages
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .single_frame(pinned(response, pin.as_ref()))
                .or_else(page_failure),
            Err(error) => query_failure(error),
        }
    }
}

/// `transform` is the opt-in write over the #43 primitive: the arguments are the primitive's
/// fields (service spec §3.2/§4.1), and approval is deliberately not one of them.
struct TransformTool<'a> {
    store: &'a (dyn Store + Send + Sync),
    mode: PolicyMode,
    writes: WritePolicy,
    violation_policy: ViolationPolicy,
    validation: Validation,
}

#[derive(serde::Deserialize)]
struct TransformArguments {
    actor: String,
    client_id: String,
    #[serde(default)]
    expected_head: Option<u64>,
    policy: String,
    at: String,
    valid_from: String,
    #[serde(default)]
    valid_to: Option<String>,
    #[serde(default)]
    assert: Vec<AssertionArguments>,
    #[serde(default)]
    retract: Vec<String>,
    #[serde(default)]
    reinstate: Vec<String>,
    #[serde(default)]
    trust: Option<String>,
}

#[derive(serde::Deserialize)]
struct AssertionArguments {
    subject: String,
    predicate: String,
    object: ObjectArguments,
    #[serde(default)]
    graph: Option<String>,
}

/// An assertion object is an IRI string, or a literal `{"literal", "datatype"?, "language"?}`.
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum ObjectArguments {
    Iri(String),
    Literal {
        literal: String,
        #[serde(default)]
        datatype: Option<String>,
        #[serde(default)]
        language: Option<String>,
    },
}

impl ToolHandler for TransformTool<'_> {
    fn name(&self) -> &'static str {
        "transform"
    }

    fn handle(&self, request: &ToolRequest) -> Result<ToolResponse, ToolError> {
        if self.writes == WritePolicy::Disabled {
            return Ok(refusal(
                Some("writes are disabled for this deployment"),
                Vec::new(),
            ));
        }
        let raw: serde_json::Value = serde_json::from_str(&request.input)
            .map_err(|error| ToolError(format!("transform arguments: {error}")))?;
        // Approval is a separate dated assertion (§3.5), never a transform field.
        if raw.get("approval").is_some() {
            return Ok(refusal(
                Some(
                    "approval is not a transform field; assert approval as its own dated assertion",
                ),
                Vec::new(),
            ));
        }
        let arguments: TransformArguments = serde_json::from_value(raw)
            .map_err(|error| ToolError(format!("transform arguments: {error}")))?;
        // `policy` is free-form JSON; only the settled values may reach the hook. The
        // installation floor bounds the request, and the effective policy is what is recorded.
        let requested = match arguments.policy.as_str() {
            "fail" => ViolationPolicy::Fail,
            "warn" => ViolationPolicy::Warn,
            "quarantine" => ViolationPolicy::Quarantine,
            other => {
                return Ok(refusal(
                    Some(&format!(
                        "unsupported policy {other:?}: use \"fail\", \"warn\" or \"quarantine\""
                    )),
                    Vec::new(),
                ));
            }
        };
        let effective = requested.bounded_by(self.violation_policy);
        let trust = match arguments.trust.as_deref() {
            None => ExtractionTrust::Curated,
            Some("curated") => ExtractionTrust::Curated,
            Some("machine-extracted") => ExtractionTrust::MachineExtracted,
            Some(other) => {
                return Ok(refusal(
                    Some(&format!(
                        "unsupported extraction trust {other:?}: use \"curated\" or \"machine-extracted\""
                    )),
                    Vec::new(),
                ));
            }
        };

        let assert: Vec<Quad> = arguments
            .assert
            .iter()
            .map(assertion_quad)
            .collect::<Result<_, _>>()?;
        for graph in arguments
            .assert
            .iter()
            .filter_map(|assertion| assertion.graph.as_deref())
        {
            if matches!(
                graph,
                "urn:graph:shapes" | "urn:graph:quarantine" | "urn:graph:provenance"
            ) {
                return Ok(refusal(
                    Some(&format!(
                        "graph <{graph}> is service structure and cannot be a transform target"
                    )),
                    Vec::new(),
                ));
            }
        }
        // #55: stored instants are compared and canonicalised as UTC; an offset-bearing time
        // would sort wrongly, so it is refused at the boundary.
        for (name, instant) in [
            ("at", Some(arguments.at.as_str())),
            ("valid_from", Some(arguments.valid_from.as_str())),
            ("valid_to", arguments.valid_to.as_deref()),
        ] {
            let Some(instant) = instant else { continue };
            if !crate::asof::is_utc_rfc3339(instant) {
                return Ok(refusal(
                    Some(&format!(
                        "`{name}` {instant:?} is not an RFC3339 UTC instant"
                    )),
                    Vec::new(),
                ));
            }
        }
        validate_iri(&arguments.actor)?;
        for iri in arguments.retract.iter().chain(arguments.reinstate.iter()) {
            validate_iri(iri)?;
        }
        let retract: Vec<&str> = arguments.retract.iter().map(String::as_str).collect();
        let reinstate: Vec<&str> = arguments.reinstate.iter().map(String::as_str).collect();

        let transform = Transform {
            actor: &arguments.actor,
            client_id: &arguments.client_id,
            expected_head: arguments.expected_head,
            policy: effective.as_str(),
            at: &arguments.at,
            valid_from: &arguments.valid_from,
            valid_to: arguments.valid_to.as_deref(),
            assert: &assert,
            retract: &retract,
            reinstate: &reinstate,
        };
        let hook = PolicyChecks::new(
            self.store,
            self.mode,
            self.violation_policy,
            requested,
            self.validation,
        );
        match transform::commit_with_trust(self.store, &hook, &transform, trust) {
            Ok(_) => Ok(write_response()),
            Err(TransformError::Rejected(violations)) => Ok(refusal(
                Some(&format!("transform rejected by policy: {violations:?}")),
                Vec::new(),
            )),
            Err(TransformError::Store(StoreError::DuplicateTransform(id))) => Ok(refusal(
                Some(&format!(
                    "duplicate transform id <{id}>: replay rejected without effects"
                )),
                Vec::new(),
            )),
            Err(TransformError::Store(StoreError::Stale { expected, actual })) => Ok(refusal(
                Some(&format!(
                    "stale expected_head: expected {expected}, actual {actual}; rebase and retry"
                )),
                Vec::new(),
            )),
            Err(TransformError::Store(error)) => Err(tool_error(error)),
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
        meta: None,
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

fn assertion_quad(assertion: &AssertionArguments) -> Result<Quad, ToolError> {
    let graph = match &assertion.graph {
        Some(graph) => GraphName::NamedNode(validate_iri(graph)?),
        None => GraphName::DefaultGraph,
    };
    let object = match &assertion.object {
        ObjectArguments::Iri(iri) => Term::NamedNode(validate_iri(iri)?),
        ObjectArguments::Literal {
            literal,
            datatype,
            language,
        } => Term::Literal(match (datatype, language) {
            (Some(datatype), _) => Literal::new_typed_literal(literal, validate_iri(datatype)?),
            (None, Some(language)) => Literal::new_language_tagged_literal(literal, language)
                .map_err(|error| {
                    ToolError(format!("invalid literal language {language:?}: {error}"))
                })?,
            (None, None) => Literal::new_simple_literal(literal),
        }),
    };
    Ok(Quad::new(
        validate_iri(&assertion.subject)?,
        validate_iri(&assertion.predicate)?,
        object,
        graph,
    ))
}

fn validate_iri(value: &str) -> Result<NamedNode, ToolError> {
    NamedNode::new(value).map_err(|error| ToolError(format!("invalid IRI {value:?}: {error}")))
}

/// A committed transform is an `ok` with no facts; the activity record carries its provenance.
fn write_response() -> ToolResponse {
    ToolResponse {
        meta: None,
        status: Status::Ok,
        facts: Vec::new(),
        citations: Vec::new(),
        path: Vec::new(),
        ontology_terms: Vec::new(),
        completeness: Completeness {
            returned: 0,
            offset: 0,
            total_matches: 0,
            remaining: 0,
            complete: true,
            handle: None,
            next_cursor: None,
            full_result_bytes: None,
            note: None,
        },
    }
}

/// One fact per row, carrying that row's cited trust; the counts come from the rows themselves.
fn query_response(result: QueryResult) -> ToolResponse {
    let facts: Vec<Fact> =
        result
            .rows
            .iter()
            .map(|row| {
                let mut text = row
                    .bindings
                    .iter()
                    .map(|(name, term)| format!("?{name} = {}", describe::term_text(term)))
                    .collect::<Vec<_>>()
                    .join(" ; ");
                if row.stale {
                    text.push_str(if row.not_yet_valid {
                        " [stale: not yet valid]"
                    } else {
                        " [stale: validity closed]"
                    });
                }
                Fact {
                    // ADR-0005 item 5: any machine-extracted support makes the row so.
                    extraction_trust: if row.citations.iter().any(|citation| {
                        citation.extraction_trust == ExtractionTrust::MachineExtracted
                    }) {
                        ExtractionTrust::MachineExtracted
                    } else {
                        ExtractionTrust::Curated
                    },
                    text,
                }
            })
            .collect();
    let citations = result
        .rows
        .iter()
        .flat_map(|row| row.citations.iter().cloned())
        .collect();
    let total_matches = result.rows.len();
    let returned = facts.len();
    ToolResponse {
        meta: None,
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
