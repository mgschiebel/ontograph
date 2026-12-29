// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Stdio JSON-RPC transport (service spec §3.1/§3.5, ticket #39).
//!
//! One JSON-RPC 2.0 value per LF-terminated line, in both directions. There is no `initialize`
//! handshake and no session state: the first call is `server/discover` and every call is
//! self-contained. A malformed frame gets `-32700` with `id: null` and does not poison the stream.
//!
//! `StdioClient` is library code so later slices (#40, #51, #52) reuse it instead of writing
//! another client.

use crate::discover::{
    self, CacheScope, DiscoverConfig, DiscoverManifest, DiscoverResult, MANIFEST_KEY, PolicyMode,
    ResultType, UndeclaredTerms, Validation, WritePolicy,
};
use crate::page::{PageConfig, PageStore};
use crate::response::{
    ENVELOPE_RESERVE_BYTES, PAGE_CAP_BYTES, STATE_HANDLE_TTL_SECONDS, ToolResponse,
};
use crate::store::Store;
use crate::tools::{self, ToolRegistry, ToolRequest};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

/// The only MCP revision this service speaks (#15).
pub const PROTOCOL_VERSION: &str = "2026-07-28";

/// Revisions the classic `initialize` handshake may answer with (#101). The handshake is fallback
/// compatibility: a 2026-07-28 client goes `server/discover` -> `tools/list` and never sends it,
/// but a client whose discover yields nothing usable falls back to `initialize`, and such a
/// client drops the connection when the result names `PROTOCOL_VERSION`. So the native revision is
/// never echoed. Newest first: the default when the client asks for something unsupported.
const HANDSHAKE_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18"];

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const INTERNAL_ERROR: i64 = -32603;
/// Implementation-defined server error (JSON-RPC §5.1): a coordinator cap, not a protocol fault.
pub(crate) const SERVER_BUSY: i64 = -32001;

/// A typed capacity reply (#85): a capped session ends with an error an agent can read, not a
/// bare close that looks like a daemon death.
pub(crate) fn busy_reply(id: Value, message: &str) -> Value {
    error_reply(id, SERVER_BUSY, message.to_owned())
}

/// Payload budget under a page cap: the cap minus the envelope reserve, saturating at zero.
pub fn usable_payload_bytes(page_cap: usize) -> usize {
    page_cap.saturating_sub(ENVELOPE_RESERVE_BYTES)
}

#[derive(Debug)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

#[derive(Debug)]
pub struct RpcReply {
    pub jsonrpc: String,
    pub id: Value,
    pub result: Option<Value>,
    pub error: Option<RpcError>,
}

#[derive(Debug)]
pub enum ClientError {
    Io(std::io::Error),
    Protocol(String),
    UnsupportedVersion(String),
}

/// A line-framed JSON-RPC peer: an in-memory stream or a spawned stdio server process.
pub struct StdioClient {
    reader: Box<dyn BufRead + Send>,
    writer: Box<dyn Write + Send>,
    next_id: u64,
    // Kept so the spawned process lives as long as the client; dropping the writer closes stdin.
    _child: Option<Child>,
}

impl StdioClient {
    pub fn new(reader: impl BufRead + Send + 'static, writer: impl Write + Send + 'static) -> Self {
        Self {
            reader: Box::new(reader),
            writer: Box::new(writer),
            next_id: 1,
            _child: None,
        }
    }

    pub fn spawn(command: &mut Command) -> std::io::Result<Self> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| std::io::Error::other("spawned server has no piped stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| std::io::Error::other("spawned server has no piped stdout"))?;
        Ok(Self {
            reader: Box::new(BufReader::new(stdout)),
            writer: Box::new(stdin),
            next_id: 1,
            _child: Some(child),
        })
    }

    /// Send one request frame and read one reply frame. Every request carries an id (no
    /// notifications), which is what makes a reply unambiguous on a single stream.
    pub fn request(&mut self, method: &str, params: Value) -> std::io::Result<RpcReply> {
        let id = self.next_id;
        self.next_id += 1;
        let frame = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        self.exchange(&frame.to_string())
    }

    /// Send a raw (possibly malformed) frame; used to pin the server's error framing.
    pub fn send_frame(&mut self, frame: &str) -> std::io::Result<RpcReply> {
        self.exchange(frame)
    }

    /// `server/discover` with no handshake; refuses a server that does not offer
    /// [`PROTOCOL_VERSION`], including one that omits `supportedVersions`.
    pub fn discover(&mut self) -> Result<Value, ClientError> {
        let reply = self
            .request("server/discover", json!({}))
            .map_err(ClientError::Io)?;
        if let Some(error) = reply.error {
            return Err(ClientError::Protocol(format!(
                "server/discover failed: {} ({})",
                error.message, error.code
            )));
        }
        let result = reply
            .result
            .ok_or_else(|| ClientError::Protocol("server/discover returned no result".into()))?;
        let offers_version = result["supportedVersions"]
            .as_array()
            .is_some_and(|versions| {
                versions
                    .iter()
                    .any(|version| version.as_str() == Some(PROTOCOL_VERSION))
            });
        if !offers_version {
            return Err(ClientError::UnsupportedVersion(format!(
                "server must offer {PROTOCOL_VERSION} in supportedVersions, got {}",
                result["supportedVersions"]
            )));
        }
        Ok(result)
    }

    fn exchange(&mut self, frame: &str) -> std::io::Result<RpcReply> {
        writeln!(self.writer, "{frame}")?;
        self.writer.flush()?;
        let mut line = String::new();
        if self.reader.read_line(&mut line)? == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "the peer closed the stream before replying",
            ));
        }
        parse_reply(line.trim_end())
            .map_err(|message| std::io::Error::new(std::io::ErrorKind::InvalidData, message))
    }
}

fn parse_reply(line: &str) -> Result<RpcReply, String> {
    let value: Value =
        serde_json::from_str(line).map_err(|error| format!("malformed reply frame: {error}"))?;
    let jsonrpc = value["jsonrpc"]
        .as_str()
        .ok_or("reply frame carries no jsonrpc version")?
        .to_owned();
    Ok(RpcReply {
        jsonrpc,
        id: value["id"].clone(),
        result: value.get("result").cloned(),
        error: value.get("error").map(|error| RpcError {
            code: error["code"].as_i64().unwrap_or(0),
            message: error["message"].as_str().unwrap_or_default().to_owned(),
        }),
    })
}

/// Serve newline-delimited JSON-RPC until the input closes.
///
/// Dispatch is `server/discover` plus the registered `tools/call` handlers: every other method,
/// including `initialize`, is `-32601`. Errors are per-frame; a bad line never ends the loop.
pub fn serve(
    store: &(dyn Store + Send + Sync),
    config: &DiscoverConfig,
    reader: impl BufRead,
    writer: impl Write,
) -> std::io::Result<()> {
    let pages = Mutex::new(PageStore::new(PageConfig {
        page_bytes: PAGE_CAP_BYTES,
        ttl_seconds: STATE_HANDLE_TTL_SECONDS,
    }));
    serve_with_pages(store, config, &pages, usize::MAX, reader, writer)
}

/// Serve one stream against shared page state: what the coordinator uses so a handle minted on
/// one connection can be followed on another (§3.4). `max_requests` caps one connection.
pub fn serve_with_pages(
    store: &(dyn Store + Send + Sync),
    config: &DiscoverConfig,
    pages: &Mutex<PageStore>,
    max_requests: usize,
    mut reader: impl BufRead,
    mut writer: impl Write,
) -> std::io::Result<()> {
    let registry = tools::service_registry(
        store,
        config.mode,
        pages,
        config.writes,
        config.violation_policy,
        config.validation,
    );
    let mut line = String::new();
    let mut served = 0usize;
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            return Ok(());
        }
        if served >= max_requests {
            // Answer the frame that trips the cap with a typed error, then end the connection. The
            // shim never reconnects; the caller sees a limit, not a death.
            let id = serde_json::from_str::<Value>(line.trim_end())
                .ok()
                .and_then(|frame| frame.get("id").cloned())
                .unwrap_or(Value::Null);
            let reply = busy_reply(
                id,
                "coordinator request cap reached on this connection; the session ended",
            );
            writeln!(writer, "{reply}")?;
            writer.flush()?;
            return Ok(());
        }
        served += 1;
        let reply = match serde_json::from_str::<Value>(line.trim_end()) {
            Ok(value) => handle_request(store, config, &registry, &value),
            Err(error) => Some(error_reply(
                Value::Null,
                PARSE_ERROR,
                format!("malformed JSON-RPC frame: {error}"),
            )),
        };
        if let Some(reply) = reply {
            writeln!(writer, "{reply}")?;
            writer.flush()?;
        }
    }
}

pub(crate) fn handle_request(
    store: &(dyn Store + Send + Sync),
    config: &DiscoverConfig,
    registry: &ToolRegistry<'_>,
    value: &Value,
) -> Option<Value> {
    let Some(object) = value.as_object() else {
        // JSON-RPC has no batch frame here: anything but one object is a parse error.
        return Some(error_reply(
            Value::Null,
            PARSE_ERROR,
            "a frame is exactly one JSON object".to_owned(),
        ));
    };
    let id = object.get("id")?; // no id: a notification, which gets no reply.
    let Some(method) = object["method"].as_str() else {
        return Some(error_reply(
            id.clone(),
            INVALID_REQUEST,
            "request has no method".to_owned(),
        ));
    };
    match method {
        "server/discover" => match discover::discover(store, config) {
            Ok(result) => Some(result_reply(id.clone(), discover_value(&result))),
            Err(error) => Some(error_reply(id.clone(), INTERNAL_ERROR, error.to_string())),
        },
        "tools/call" => Some(call_tool(id, registry, object.get("params"))),
        // Fallback compatibility (#101): not a session, and not on the fast path -- a 2026-07-28
        // client goes `server/discover` -> `tools/list`. Only a client whose discover yields
        // nothing usable reaches `initialize`, and then this is the difference between attaching
        // and dying.
        "initialize" => Some(result_reply(
            id.clone(),
            initialize_value(object.get("params")),
        )),
        // A server that declares the tools capability MUST answer tools/list (MCP tools §
        // "Capabilities"); the catalog is discover's served-tool table, which is static.
        "tools/list" => Some(result_reply(id.clone(), tools_list_value())),
        unknown => Some(error_reply(
            id.clone(),
            METHOD_NOT_FOUND,
            format!("unknown method: {unknown}"),
        )),
    }
}

/// `tools/call` by tool name: the `arguments` object is the handler's input. A refusal is a
/// result whose envelope carries `status: "refused"`; only a genuine fault is a typed per-frame
/// error, never a drop. An unknown tool is a JSON-RPC error.
fn call_tool(id: &Value, registry: &ToolRegistry<'_>, params: Option<&Value>) -> Value {
    let params = params.unwrap_or(&Value::Null);
    let Some(name) = params["name"].as_str() else {
        return error_reply(
            id.clone(),
            INVALID_PARAMS,
            "tools/call requires a tool name".to_owned(),
        );
    };
    let arguments = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let request = ToolRequest {
        tool: name.to_owned(),
        input: arguments.to_string(),
    };
    match registry.dispatch(&request) {
        Some(Ok(response)) => result_reply(id.clone(), carried_value(&response)),
        Some(Err(error)) => error_reply(id.clone(), INTERNAL_ERROR, error.to_string()),
        None => error_reply(id.clone(), INVALID_PARAMS, format!("unknown tool: {name}")),
    }
}

/// The `tools/call` result the transport emits (#84): the §3.3 envelope plus its carrier copies.
/// The pager measures pages by this value, so the wire shape cannot drift from the size check.
pub(crate) fn carried_value(response: &ToolResponse) -> Value {
    tool_result_carrier(
        serde_json::to_value(response).expect("a ToolResponse serializes to a JSON object"),
    )
}

/// The standard MCP tool-result carrier, alongside the §3.3 envelope (#84): one `text` block
/// whose text is the envelope's JSON, plus the same object as `structuredContent`.
fn tool_result_carrier(mut envelope: Value) -> Value {
    let text = envelope.to_string();
    let structured = envelope.clone();
    let object = envelope
        .as_object_mut()
        .expect("a ToolResponse serializes to a JSON object");
    // Revision 2026-07-28: every result MUST carry `resultType` (basic § Result).
    object.insert("resultType".to_owned(), json!("complete"));
    object.insert(
        "content".to_owned(),
        json!([{"type": "text", "text": text}]),
    );
    object.insert("structuredContent".to_owned(), structured);
    envelope
}

fn result_reply(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn error_reply(id: Value, code: i64, message: String) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// The `initialize` result: a classic handshake answered with a revision such a client accepts
/// (#101). It carries no `resultType`: the caller asked for a pre-2026-07-28 revision, and the
/// field belongs to the native one.
fn initialize_value(params: Option<&Value>) -> Value {
    let requested = params.and_then(|params| params["protocolVersion"].as_str());
    let version = requested
        .filter(|version| HANDSHAKE_VERSIONS.contains(version))
        .unwrap_or(HANDSHAKE_VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": {"tools": {}},
        "serverInfo": {"name": "ontograph", "version": env!("CARGO_PKG_VERSION")},
    })
}

/// The `tools/list` result: the same six tools the manifest names, with their `inputSchema`.
/// The set is static, so the caching hints are the discover TTL and a public scope.
fn tools_list_value() -> Value {
    let tools: Vec<Value> = discover::TOOLS
        .iter()
        .map(|tool| {
            json!({
                "name": tool.name,
                "description": tool.semantics,
                "inputSchema": serde_json::from_str::<Value>(tool.input_schema)
                    .expect("a tool inputSchema is valid JSON"),
            })
        })
        .collect();
    json!({
        "resultType": "complete",
        "ttlMs": discover::DISCOVER_TTL_MS,
        "cacheScope": "public",
        "tools": tools,
    })
}

/// Typed discover payload to its MCP wire form (service spec §3.1). The typed
/// `DiscoverCapabilities.tools` is a bool; MCP's `tools` capability is an object.
fn discover_value(result: &DiscoverResult) -> Value {
    json!({
        "supportedVersions": result.supported_versions,
        "capabilities": {"tools": {}},
        "ttlMs": result.ttl_ms,
        "cacheScope": cache_scope(result.cache_scope),
        "resultType": result_type(result.result_type),
        "instructions": result.instructions,
        "_meta": {MANIFEST_KEY: manifest_value(&result.manifest)},
    })
}

fn manifest_value(manifest: &DiscoverManifest) -> Value {
    let tools: Vec<Value> = manifest
        .tools
        .iter()
        .map(|tool| json!({"name": tool.name, "semantics": tool.semantics}))
        .collect();
    json!({
        "pack": {
            "id": manifest.pack.id,
            "version": manifest.pack.version,
            "digest": manifest.pack.digest,
        },
        "counts": {
            "classes": manifest.counts.classes,
            "properties": manifest.counts.properties,
            "nodes": manifest.counts.nodes,
            "edges": manifest.counts.edges,
        },
        "tools": tools,
        "limits": {
            "max_page_bytes": manifest.limits.max_page_bytes,
            "state_handle_ttl_seconds": manifest.limits.state_handle_ttl_seconds,
        },
        "policies": {
            "mode": policy_mode(manifest.policies.mode),
            "writes": write_policy(manifest.policies.writes),
            "undeclared_terms": undeclared_terms(manifest.policies.undeclared_terms),
            "violation_policy": manifest.policies.violation_policy.as_str(),
        },
        "capabilities": {
            "as_of": manifest.capabilities.as_of,
            "trace": manifest.capabilities.trace,
            "transform": manifest.capabilities.transform,
            "schema": manifest.capabilities.schema,
        },
        "graphs": {
            "scope": manifest.graphs.scope,
            "default": manifest.graphs.default,
            "installed": manifest
                .graphs
                .installed
                .iter()
                .map(|graph| {
                    json!({
                        "iri": graph.iri,
                        "role": graph.role,
                        "pack": {
                            "id": graph.pack.id,
                            "version": graph.pack.version,
                            "digest": graph.pack.digest,
                        },
                    })
                })
                .collect::<Vec<_>>(),
        },
        "validation": validation(manifest.validation),
        "refusals": manifest
            .refusals
            .iter()
            .map(|refusal| json!({"iri": refusal.iri, "reason": refusal.reason}))
            .collect::<Vec<_>>(),
    })
}

fn validation(validation: Validation) -> &'static str {
    match validation {
        Validation::Unvalidated => "unvalidated",
        Validation::Validated => "validated",
        Validation::Violations => "violations",
    }
}

fn cache_scope(scope: CacheScope) -> &'static str {
    match scope {
        CacheScope::Public => "public",
        CacheScope::Private => "private",
    }
}

fn result_type(result_type: ResultType) -> &'static str {
    match result_type {
        ResultType::Complete => "complete",
        ResultType::Partial => "partial",
    }
}

fn policy_mode(mode: PolicyMode) -> &'static str {
    match mode {
        PolicyMode::Strict => "strict",
        PolicyMode::Lenient => "lenient",
    }
}

fn write_policy(writes: WritePolicy) -> &'static str {
    match writes {
        WritePolicy::Disabled => "disabled",
        WritePolicy::Enabled => "enabled",
    }
}

fn undeclared_terms(terms: UndeclaredTerms) -> &'static str {
    match terms {
        UndeclaredTerms::Refused => "refused",
        UndeclaredTerms::Flagged => "flagged",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discover::{PackIdentity, PolicyMode, ViolationPolicy, WritePolicy};
    use crate::store::MemoryStore;
    use std::path::Path;

    fn config() -> DiscoverConfig {
        DiscoverConfig {
            graph_bindings: Vec::new(),
            pack: PackIdentity {
                id: "urn:ex:pack".into(),
                version: "v1".into(),
                digest: "sha256:x".into(),
            },
            writes: WritePolicy::Disabled,
            mode: PolicyMode::Strict,
            refusals: Vec::new(),
            validation: Validation::Unvalidated,
            violation_policy: ViolationPolicy::Fail,
        }
    }

    #[test]
    fn the_request_cap_answers_the_extra_frame_with_a_typed_limit_error() {
        let store = MemoryStore::open(Path::new(".")).unwrap();
        let config = config();
        let pages = Mutex::new(PageStore::new(PageConfig {
            page_bytes: PAGE_CAP_BYTES,
            ttl_seconds: STATE_HANDLE_TTL_SECONDS,
        }));
        let input = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"server/discover\",\"params\":{}}\n\
                     {\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"server/discover\",\"params\":{}}\n";
        let mut output = Vec::new();
        serve_with_pages(&store, &config, &pages, 1, input.as_bytes(), &mut output).unwrap();
        let lines: Vec<Value> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines.len(), 2, "one served reply, one limit reply");
        assert!(
            lines[0].get("result").is_some(),
            "the first request is served: {}",
            lines[0]
        );
        assert_eq!(lines[1]["id"], 2, "the limit reply names the caller's id");
        assert_eq!(
            lines[1]["error"]["code"], SERVER_BUSY,
            "the cap is a typed limit error, not a death: {}",
            lines[1]
        );
    }

    #[test]
    fn discover_wire_form_uses_mcp_shapes_not_the_typed_bools() {
        let store = MemoryStore::open(Path::new(".")).unwrap();
        let config = config();
        let wire = discover_value(&discover::discover(&store, &config).unwrap());

        assert_eq!(
            wire["capabilities"]["tools"],
            json!({}),
            "tools is an MCP object"
        );
        assert_eq!(wire["cacheScope"], "public");
        assert_eq!(wire["resultType"], "complete");
        let manifest = &wire["_meta"][MANIFEST_KEY];
        assert_eq!(manifest["policies"]["mode"], "strict");
        assert_eq!(manifest["policies"]["writes"], "disabled");
        assert_eq!(manifest["policies"]["undeclared_terms"], "refused");
        let mut advertised: Vec<&str> = manifest["tools"]
            .as_array()
            .expect("manifest tools is an array")
            .iter()
            .map(|tool| tool["name"].as_str().expect("each tool has a name"))
            .collect();
        advertised.sort_unstable();
        let mut served = [
            "query",
            "as_of",
            "describe",
            "schema",
            "trace",
            "explain",
            "transform",
        ];
        served.sort_unstable();
        assert_eq!(
            advertised, served,
            "discover advertises exactly the served tool set"
        );
        for unserved in ["ask", "validate"] {
            assert!(
                !advertised.contains(&unserved),
                "unserved tool {unserved} must not be advertised"
            );
        }
    }
}
