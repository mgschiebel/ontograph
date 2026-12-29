// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Streamable HTTP transport contract (ticket #51, service spec §3.1/§3.3/§3.5, #15).
//!
//! What these tests lock down, and nothing more:
//! - one POST endpoint answers `server/discover` and `tools/call`, so a remote client can
//!   discover `2026-07-28` and call at least `query` and `describe`;
//! - a large legal result pages and every HTTP frame parses as JSON, either as one
//!   `application/json` object or as a request-scoped `text/event-stream` carrying it;
//! - no session is invented: no `Mcp-Session-Id`, no cookies, repeated connections need no
//!   prior call, an incoming session header is ignored, GET/DELETE have no stream to serve and
//!   there is no `initialize` handshake;
//! - local stdio is unchanged and HTTP is opt-in operator configuration.
//!
//! The operator seam these tests assume (the builder fills it in `src/bin/ontograph.rs`):
//!
//! ```ignore
//! ontograph <store-dir>                      # stdio, unchanged, the default
//! ontograph <store-dir> --http 127.0.0.1:<port>  # Streamable HTTP at POST /mcp
//! ```
//!
//! The tool arguments are not settled by #51: `query` takes `{"sparql": "..."}`, `describe`
//! takes `{"iri": "..."}` (research #22: tool arguments take IRIs), and a subsequent page takes
//! only `{"handle": "...", "cursor": "..."}` (service spec §3.4, #15). Tool taxonomy itself is
//! #46/#47/#48; these tests only exercise it through the transport.
//!
//! Everything binds `127.0.0.1` and runs with no network access.

use ontograph::model::{GraphName, Literal, NamedNode, Quad, Term};
use ontograph::response::PAGE_CAP_BYTES;
use ontograph::store::{RedbStore, Store, TransformRequest};
use ontograph::transport::{PROTOCOL_VERSION, StdioClient};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const ENDPOINT: &str = "/mcp";
/// One id for every request: each HTTP POST is self-contained, so ids never need a session.
const REQUEST_ID: i64 = 1;

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const OWL_CLASS: &str = "http://www.w3.org/2002/07/owl#Class";
const OWL_OBJECT_PROPERTY: &str = "http://www.w3.org/2002/07/owl#ObjectProperty";
const OWL_DATATYPE_PROPERTY: &str = "http://www.w3.org/2002/07/owl#DatatypeProperty";
const PROV_DERIVED_FROM: &str = "http://www.w3.org/ns/prov#wasDerivedFrom";
const PROV_VALUE: &str = "http://www.w3.org/ns/prov#value";
const PROVENANCE_GRAPH: &str = "urn:graph:provenance";
const DEFAULT_GRAPH: &str = "urn:graph:default";

// ---------------------------------------------------------------------------
// Fixtures: a durable store the HTTP server opens, then seeds
// ---------------------------------------------------------------------------

fn node(iri: &str) -> NamedNode {
    NamedNode::new(iri).expect("test IRI is absolute")
}

/// The #66 per-graph pack digest binding, so query rows are citable and not `Uncited`.
fn binding_quads() -> Vec<Quad> {
    let digest = "0".repeat(64);
    let pack = format!("urn:graph:pack:{digest}");
    let provenance = GraphName::NamedNode(node(PROVENANCE_GRAPH));
    vec![
        Quad::new(
            node(DEFAULT_GRAPH),
            node(PROV_DERIVED_FROM),
            Term::NamedNode(node(&pack)),
            provenance.clone(),
        ),
        Quad::new(
            node(&pack),
            node(PROV_VALUE),
            Term::Literal(Literal::new_simple_literal(format!("sha256:{digest}"))),
            provenance,
        ),
    ]
}

/// A small declared ontology with three instances, enough for `query` and `describe`.
fn account_quads() -> Vec<Quad> {
    let mut quads = vec![
        Quad::new(
            node("urn:ex:Account"),
            node(RDF_TYPE),
            Term::NamedNode(node(OWL_CLASS)),
            GraphName::DefaultGraph,
        ),
        Quad::new(
            node("urn:ex:hasTransaction"),
            node(RDF_TYPE),
            Term::NamedNode(node(OWL_OBJECT_PROPERTY)),
            GraphName::DefaultGraph,
        ),
    ];
    for index in 0..3 {
        quads.push(Quad::new(
            node(&format!("urn:ex:account{index}")),
            node("urn:ex:hasTransaction"),
            Term::NamedNode(node(&format!("urn:ex:transaction{index}"))),
            GraphName::DefaultGraph,
        ));
    }
    quads.extend(binding_quads());
    quads
}

/// More than one page at the 32 KiB cap: 120 rows of ~700-byte literals.
fn large_quads() -> Vec<Quad> {
    let filler = "x".repeat(700);
    // `urn:ex:label` must be declared or strict policy refuses the query instead of paging it.
    let mut quads: Vec<Quad> = vec![Quad::new(
        node("urn:ex:label"),
        node(RDF_TYPE),
        Term::NamedNode(node(OWL_DATATYPE_PROPERTY)),
        GraphName::DefaultGraph,
    )];
    quads.extend((0..120).map(|index| {
        Quad::new(
            node(&format!("urn:ex:item{index}")),
            node("urn:ex:label"),
            Term::Literal(Literal::new_simple_literal(format!("{index:03}-{filler}"))),
            GraphName::DefaultGraph,
        )
    }));
    quads.extend(binding_quads());
    quads
}

fn temp_store(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ontograph-t51-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp store dir");
    dir
}

fn seed(dir: &Path, quads: Vec<Quad>) {
    let store = RedbStore::open(dir).expect("redb store opens");
    let head = store.commit_version().expect("head version");
    store
        .commit_transform(&TransformRequest {
            add: &quads,
            retract: &[],
            expected_head: Some(head),
            transform_id: "t51-seed",
        })
        .expect("seed data commits");
    drop(store);
}

// ---------------------------------------------------------------------------
// The server process under test
// ---------------------------------------------------------------------------

struct HttpServer {
    child: Child,
    dir: PathBuf,
    port: u16,
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn free_localhost_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("ephemeral localhost port");
    listener.local_addr().expect("bound address").port()
}

fn spawn_http(name: &str, quads: Vec<Quad>) -> HttpServer {
    // `free_localhost_port` releases its listener before the child binds, so another process on a
    // busy runner can take the port in between. A failed bind exits the child at once, so a retry
    // with a fresh port turns that race into a flake-free startup.
    for attempt in 1..=5 {
        match try_spawn_http(name, quads.clone()) {
            Ok(server) => return server,
            Err(message) => {
                eprintln!("HTTP server spawn attempt {attempt} failed: {message}");
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
    panic!("no HTTP server bound after 5 attempts");
}

fn try_spawn_http(name: &str, quads: Vec<Quad>) -> Result<HttpServer, String> {
    let dir = temp_store(name);
    seed(&dir, quads);
    let port = free_localhost_port();
    let address = SocketAddr::from(([127, 0, 0, 1], port));

    let mut child = Command::new(env!("CARGO_BIN_EXE_ontograph"))
        .arg(&dir)
        .arg("--http")
        .arg(address.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .map_err(|error| format!("the deliverable binary did not spawn: {error}"))?;

    // A closed probe connection proves the listener exists; the server must tolerate it.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if TcpStream::connect_timeout(&address, Duration::from_millis(100)).is_ok() {
            // The probe may have reached a port thief. A bind failure is immediate, so a short
            // settle tells this child apart from a healthy listener.
            std::thread::sleep(Duration::from_millis(50));
            if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
                std::fs::remove_dir_all(&dir).ok();
                return Err(format!(
                    "the port was taken before the server bound ({status})"
                ));
            }
            return Ok(HttpServer { child, dir, port });
        }
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            std::fs::remove_dir_all(&dir).ok();
            return Err(format!(
                "ontograph --http exited before listening ({status}): Streamable HTTP transport is not implemented"
            ));
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            std::fs::remove_dir_all(&dir).ok();
            return Err(format!("never accepted a connection on {address}"));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

// ---------------------------------------------------------------------------
// A minimal HTTP/1.1 client: one POST per connection, JSON or SSE reply
// ---------------------------------------------------------------------------

struct HttpReply {
    status: u16,
    headers: Vec<(String, String)>,
    messages: Vec<Value>,
    body: String,
}

impl HttpReply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(candidate, _)| candidate.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// The JSON-RPC reply carrying this request's id, wherever the transport framed it.
    fn rpc(&self) -> Value {
        self.messages
            .iter()
            .find(|message| message["id"] == json!(REQUEST_ID))
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "no JSON-RPC reply for id {REQUEST_ID} (HTTP {}): {:?}",
                    self.status, self.messages
                )
            })
    }
}

fn request_headers<'a>(method: &'a str, tool: Option<&'a str>) -> Vec<(&'a str, &'a str)> {
    let mut headers = vec![
        ("Content-Type", "application/json"),
        ("Accept", "application/json, text/event-stream"),
        ("MCP-Protocol-Version", PROTOCOL_VERSION),
        ("Mcp-Method", method),
    ];
    if let Some(tool) = tool {
        headers.push(("Mcp-Name", tool));
    }
    headers
}

fn post(port: u16, method: &str, params: &Value, tool: Option<&str>) -> HttpReply {
    post_with(port, method, params, tool, &[])
}

fn post_with(
    port: u16,
    method: &str,
    params: &Value,
    tool: Option<&str>,
    extra: &[(&str, &str)],
) -> HttpReply {
    // The 2026-07-28 transport requires the version header to match the body's `_meta`; a
    // compliant server rejects a mismatch with 400/-32020.
    let mut params = params.clone();
    if let Some(object) = params.as_object_mut() {
        object.insert(
            "_meta".to_owned(),
            json!({"io.modelcontextprotocol/protocolVersion": PROTOCOL_VERSION}),
        );
    }
    let body = json!({
        "jsonrpc": "2.0",
        "id": REQUEST_ID,
        "method": method,
        "params": params,
    })
    .to_string();
    let mut headers = request_headers(method, tool);
    headers.extend_from_slice(extra);
    exchange(port, "POST", ENDPOINT, Some(&body), &headers)
}

fn exchange(
    port: u16,
    verb: &str,
    path: &str,
    body: Option<&str>,
    extra: &[(&str, &str)],
) -> HttpReply {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5))
        .unwrap_or_else(|error| panic!("no HTTP server on {address}: {error}"));
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("read timeout");
    stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .expect("write timeout");

    let mut request =
        format!("{verb} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n");
    for (name, value) in extra {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    if let Some(body) = body {
        request.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    request.push_str("\r\n");
    if let Some(body) = body {
        request.push_str(body);
    }
    stream
        .write_all(request.as_bytes())
        .expect("request is written");
    let _ = stream.flush();

    read_reply(&mut stream)
}

fn read_reply(stream: &mut TcpStream) -> HttpReply {
    let mut raw = Vec::new();
    let mut chunk = [0u8; 8192];

    let header_end = loop {
        if let Some(position) = find(&raw, b"\r\n\r\n") {
            break position;
        }
        match stream.read(&mut chunk) {
            Ok(0) => panic!(
                "server closed before sending headers: {}",
                String::from_utf8_lossy(&raw)
            ),
            Ok(read) => raw.extend_from_slice(&chunk[..read]),
            Err(error) => panic!(
                "reading response headers: {error}; got {}",
                String::from_utf8_lossy(&raw)
            ),
        }
    };

    let head = String::from_utf8_lossy(&raw[..header_end]).to_string();
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .unwrap_or_else(|| panic!("malformed HTTP status line: {status_line:?}"));
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| {
            line.split_once(':')
                .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
        })
        .collect();

    let mut body = raw[header_end + 4..].to_vec();
    let chunked = header(&headers, "transfer-encoding")
        .is_some_and(|value| value.to_ascii_lowercase().contains("chunked"));
    if chunked {
        read_to_end(stream, &mut body, &mut chunk);
        body = dechunk(&body);
    } else if let Some(length) =
        header(&headers, "content-length").and_then(|value| value.parse::<usize>().ok())
    {
        while body.len() < length {
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(read) => body.extend_from_slice(&chunk[..read]),
            }
        }
        body.truncate(length);
    } else {
        read_to_end(stream, &mut body, &mut chunk);
    }

    let text = String::from_utf8_lossy(&body).to_string();
    let content_type = header(&headers, "content-type")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let messages = if content_type.contains("text/event-stream") {
        sse_messages(&text)
    } else if text.trim().is_empty() {
        Vec::new()
    } else {
        vec![
            serde_json::from_str(text.trim())
                .unwrap_or_else(|error| panic!("reply body is not JSON: {error}: {text}")),
        ]
    };

    HttpReply {
        status,
        headers,
        messages,
        body: text,
    }
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(candidate, _)| candidate.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn read_to_end(stream: &mut TcpStream, body: &mut Vec<u8>, chunk: &mut [u8]) {
    loop {
        match stream.read(chunk) {
            Ok(0) => break,
            Ok(read) => body.extend_from_slice(&chunk[..read]),
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock
                    || error.kind() == std::io::ErrorKind::TimedOut =>
            {
                break;
            }
            Err(_) => break,
        }
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Decode `Transfer-Encoding: chunked` after reading the whole body.
fn dechunk(data: &[u8]) -> Vec<u8> {
    let mut decoded = Vec::new();
    let mut position = 0;
    while let Some(line_end) = find(&data[position..], b"\r\n") {
        let line = String::from_utf8_lossy(&data[position..position + line_end]).to_string();
        let size = line
            .split(';')
            .next()
            .and_then(|size| usize::from_str_radix(size.trim(), 16).ok())
            .unwrap_or(0);
        position += line_end + 2;
        if size == 0 {
            break;
        }
        let end = (position + size).min(data.len());
        decoded.extend_from_slice(&data[position..end]);
        position = (position + size + 2).min(data.len());
    }
    decoded
}

fn sse_messages(body: &str) -> Vec<Value> {
    let normalized = body.replace("\r\n", "\n");
    let mut messages = Vec::new();
    for event in normalized.split("\n\n") {
        let data: Vec<&str> = event
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .map(|line| line.strip_prefix(' ').unwrap_or(line))
            .collect();
        if data.is_empty() {
            continue;
        }
        let payload = data.join("\n");
        messages.push(
            serde_json::from_str(&payload)
                .unwrap_or_else(|error| panic!("SSE data is not JSON: {error}: {payload}")),
        );
    }
    messages
}

// ---------------------------------------------------------------------------
// Shared assertions
// ---------------------------------------------------------------------------

fn rpc_result(reply: &HttpReply) -> Value {
    let rpc = reply.rpc();
    assert_eq!(rpc["jsonrpc"], "2.0", "JSON-RPC 2.0 envelope");
    assert!(
        rpc.get("error").is_none(),
        "unexpected JSON-RPC error: {}",
        rpc["error"]
    );
    rpc.get("result")
        .cloned()
        .unwrap_or_else(|| panic!("reply carries no result: {rpc}"))
}

/// The §3.3 tool envelope, whether the server returns it directly, as `structuredContent`, or
/// as the serialized text block (the spike's client accepted all three shapes).
fn tool_envelope(reply: &HttpReply) -> Value {
    let result = rpc_result(reply);
    if result.get("status").is_some() {
        return result;
    }
    if result["structuredContent"].get("status").is_some() {
        return result["structuredContent"].clone();
    }
    if let Some(blocks) = result["content"].as_array() {
        for block in blocks {
            if let Some(text) = block["text"].as_str()
                && let Ok(envelope) = serde_json::from_str::<Value>(text)
                && envelope.get("status").is_some()
            {
                return envelope;
            }
        }
    }
    panic!("tools/call result carries no §3.3 envelope: {result}");
}

fn discover(port: u16) -> Value {
    let reply = post(port, "server/discover", &json!({}), None);
    assert_eq!(
        reply.status, 200,
        "POST {ENDPOINT} server/discover returned HTTP {}: {}",
        reply.status, reply.body
    );
    assert_no_session(&reply);
    rpc_result(&reply)
}

fn assert_no_session(reply: &HttpReply) {
    for forbidden in ["mcp-session-id", "set-cookie"] {
        assert!(
            reply.header(forbidden).is_none(),
            "HTTP response carries {forbidden}: {:?}",
            reply.headers
        );
    }
    for message in &reply.messages {
        assert_no_session_keys(message);
    }
}

fn assert_no_session_keys(value: &Value) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                for forbidden in [
                    "session",
                    "sessionId",
                    "session_id",
                    "mcpSessionId",
                    "Mcp-Session-Id",
                ] {
                    assert!(
                        key != forbidden,
                        "session state on the wire: {key} in {value}"
                    );
                }
                assert_no_session_keys(child);
            }
        }
        Value::Array(items) => items.iter().for_each(assert_no_session_keys),
        _ => {}
    }
}

fn manifest_tool_names(discover: &Value) -> Vec<String> {
    discover["_meta"]["ontograph/manifest"]["tools"]
        .as_array()
        .unwrap_or_else(|| panic!("discover carries no manifest tool list: {discover}"))
        .iter()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect()
}

// ---------------------------------------------------------------------------
// Criterion: a remote client discovers 2026-07-28 and calls query and describe.
// ---------------------------------------------------------------------------

#[test]
fn remote_client_discovers_2026_07_28_and_calls_query_and_describe() {
    let server = spawn_http("remote", account_quads());

    let discovered = discover(server.port);
    assert_eq!(
        discovered["supportedVersions"],
        json!([PROTOCOL_VERSION]),
        "the remote endpoint negotiates only the sessionless revision"
    );
    assert!(
        discovered["capabilities"]["tools"].is_object(),
        "tools capability is advertised: {discovered}"
    );
    let tools = manifest_tool_names(&discovered);
    for required in ["query", "describe"] {
        assert!(
            tools.iter().any(|tool| tool == required),
            "discover manifest must list {required}: {tools:?}"
        );
    }

    let query = post(
        server.port,
        "tools/call",
        &json!({
            "name": "query",
            "arguments": {
                "sparql": "SELECT ?s ?o WHERE { ?s <urn:ex:hasTransaction> ?o } LIMIT 100"
            }
        }),
        Some("query"),
    );
    assert_eq!(query.status, 200, "tools/call query: {}", query.body);
    assert_no_session(&query);
    let envelope = tool_envelope(&query);
    assert_eq!(envelope["status"], "ok", "query envelope: {envelope}");
    assert!(
        envelope["completeness"]["total_matches"]
            .as_u64()
            .is_some_and(|total| total >= 3),
        "the remote query sees the seeded graph: {envelope}"
    );

    let describe = post(
        server.port,
        "tools/call",
        &json!({"name": "describe", "arguments": {"iri": "urn:ex:Account"}}),
        Some("describe"),
    );
    assert_eq!(
        describe.status, 200,
        "tools/call describe: {}",
        describe.body
    );
    assert_no_session(&describe);
    let envelope = tool_envelope(&describe);
    assert!(
        matches!(envelope["status"].as_str(), Some("ok" | "no_results")),
        "describe answers with a tool status, not a protocol error: {envelope}"
    );
}

// ---------------------------------------------------------------------------
// Criterion: framing and streaming survive a large paged result.
// ---------------------------------------------------------------------------

#[test]
fn large_paged_result_frames_and_streams_without_truncation() {
    let server = spawn_http("paged", large_quads());

    let mut arguments = json!({
        "sparql": "SELECT ?s ?o WHERE { ?s <urn:ex:label> ?o } LIMIT 100"
    });
    let mut pages = 0usize;
    let mut returned = 0usize;
    let mut offset = 0usize;
    let mut total_matches = 0usize;
    let mut wire_bytes = 0usize;

    let mut complete = false;
    while !complete {
        let reply = post(
            server.port,
            "tools/call",
            &json!({"name": "query", "arguments": arguments}),
            Some("query"),
        );
        assert_eq!(reply.status, 200, "tools/call query page: {}", reply.body);
        assert_no_session(&reply);
        wire_bytes += reply.body.len();
        assert!(
            reply.body.len() <= PAGE_CAP_BYTES,
            "page {} is {} bytes, over the declared {} byte cap",
            pages + 1,
            reply.body.len(),
            PAGE_CAP_BYTES
        );

        let envelope = tool_envelope(&reply);
        assert_eq!(envelope["status"], "ok", "page {}: {envelope}", pages + 1);
        let completeness = &envelope["completeness"];
        let page_returned = completeness["returned"]
            .as_u64()
            .unwrap_or_else(|| panic!("page {} has no returned count: {envelope}", pages + 1))
            as usize;
        total_matches = completeness["total_matches"]
            .as_u64()
            .unwrap_or_else(|| panic!("page {} has no total_matches: {envelope}", pages + 1))
            as usize;
        assert_eq!(
            completeness["offset"].as_u64(),
            Some(offset as u64),
            "page {} continues the page offsets: {envelope}",
            pages + 1
        );

        returned += page_returned;
        offset += page_returned;
        pages += 1;

        complete = completeness["complete"] == json!(true);
        if !complete {
            assert_eq!(
                completeness["remaining"].as_u64().unwrap_or(0) > 0,
                true,
                "page {} marks itself partial with remaining rows: {envelope}",
                pages
            );
            let handle = completeness["handle"]
                .as_str()
                .or_else(|| envelope["handle"].as_str())
                .unwrap_or_else(|| panic!("page {} mints no state handle: {envelope}", pages));
            let cursor = completeness["next_cursor"]
                .as_str()
                .or_else(|| envelope["next_cursor"].as_str())
                .unwrap_or_else(|| panic!("page {} has no next_cursor: {envelope}", pages));
            // Page two is self-contained: only the explicit handle and cursor.
            arguments = json!({"handle": handle, "cursor": cursor});
        }
        // Convergence guard, not a contract: #72 stopped sending citations for the whole
        // result, so this fixture now pages in ~4 pages. 40 is ten times that headroom and
        // still catches the ~100-page runaway the old per-page citation payload caused.
        assert!(pages < 40, "paging never converged: {} pages", pages);
    }

    assert!(pages > 1, "a >32 KiB result must page, got {pages} page(s)");
    assert_eq!(returned, total_matches, "every row arrived exactly once");
    assert!(
        wire_bytes > PAGE_CAP_BYTES,
        "the reassembled result is larger than one page: {wire_bytes} wire bytes"
    );
}

// ---------------------------------------------------------------------------
// Criterion: no session semantics are introduced.
// ---------------------------------------------------------------------------

#[test]
fn http_transport_introduces_no_sessions_and_no_handshake() {
    let server = spawn_http("sessions", account_quads());

    // Two discovers on separate connections, with no prior call to carry state.
    let first = discover(server.port);
    let second = discover(server.port);
    assert_eq!(first["supportedVersions"], second["supportedVersions"]);

    // A caller-supplied session header is ignored, not echoed or required.
    let with_header = post_with(
        server.port,
        "server/discover",
        &json!({}),
        None,
        &[("Mcp-Session-Id", "bogus-session")],
    );
    assert_eq!(with_header.status, 200, "{}", with_header.body);
    assert_no_session(&with_header);
    assert_eq!(
        rpc_result(&with_header)["supportedVersions"],
        json!([PROTOCOL_VERSION])
    );

    // The compat handshake answers over HTTP identically: an accepted revision, never the native
    // one, and no session is created.
    let initialize = post(
        server.port,
        "initialize",
        &json!({"protocolVersion": PROTOCOL_VERSION}),
        None,
    );
    let rpc = initialize.rpc();
    assert_eq!(
        rpc["result"]["protocolVersion"], "2025-11-25",
        "initialize answers a revision the caller accepts, never the native one: {rpc}"
    );

    // No standalone GET stream and no session to DELETE.
    let get = exchange(server.port, "GET", ENDPOINT, None, &[]);
    assert_eq!(get.status, 405, "GET has no stream to serve");
    let delete = exchange(server.port, "DELETE", ENDPOINT, None, &[]);
    assert_eq!(delete.status, 405, "there is no session to terminate");
}

// ---------------------------------------------------------------------------
// Criterion: local stdio is unchanged; transport choice is configuration.
// ---------------------------------------------------------------------------

#[test]
fn local_stdio_is_unchanged_and_http_is_operator_configuration() {
    // Default invocation, no transport flag: a stdio server, exactly as before.
    let stdio_dir = temp_store("stdio");
    seed(&stdio_dir, account_quads());
    let mut command = Command::new(env!("CARGO_BIN_EXE_ontograph"));
    command.arg(&stdio_dir);
    let mut client =
        StdioClient::spawn(&mut command).expect("default invocation is a stdio server");
    let stdio_discover = client.discover().expect("stdio discover");
    assert_eq!(
        stdio_discover["supportedVersions"],
        json!([PROTOCOL_VERSION])
    );
    let mut advertised = manifest_tool_names(&stdio_discover);
    advertised.sort();
    let mut served = [
        "query",
        "as_of",
        "describe",
        "schema",
        "trace",
        "explain",
        "transform",
    ]
    .map(str::to_owned);
    served.sort();
    assert_eq!(
        advertised, served,
        "stdio discover advertises exactly the served tool set"
    );
    for unserved in ["ask", "validate"] {
        assert!(
            !advertised.iter().any(|tool| tool == unserved),
            "unserved tool {unserved} must not be advertised: {advertised:?}"
        );
    }
    drop(client);
    let _ = std::fs::remove_dir_all(&stdio_dir);

    // Same binary, same store shape: the operator opts into HTTP with the flag.
    let server = spawn_http("config", account_quads());
    let http_discover = discover(server.port);
    assert_eq!(
        http_discover["supportedVersions"], stdio_discover["supportedVersions"],
        "the transport changes, the protocol surface does not"
    );
    assert_eq!(
        http_discover["_meta"]["ontograph/manifest"]["pack"],
        stdio_discover["_meta"]["ontograph/manifest"]["pack"],
        "the same deployment configuration answers over both transports"
    );
}

// ---------------------------------------------------------------------------
// Criterion: a page refusal answers on the wire, it is not a protocol error.
//
// §3.4 and the closed #48 contract: an over-cap result, an unknown state handle or an expired
// one is "a refusal with a narrowing hint, not a partial answer". `size_discipline.rs` pins the
// refusal on `PageError` and leaves the wire mapping to the tool handler; these tests pin that
// mapping through `POST /mcp`.
// ---------------------------------------------------------------------------

/// One legal fact larger than the usable page body, so `query` cannot page it without cutting.
fn over_cap_quads() -> Vec<Quad> {
    let mut quads = vec![Quad::new(
        node("urn:ex:body"),
        node(RDF_TYPE),
        Term::NamedNode(node(OWL_DATATYPE_PROPERTY)),
        GraphName::DefaultGraph,
    )];
    quads.push(Quad::new(
        node("urn:ex:document"),
        node("urn:ex:body"),
        Term::Literal(Literal::new_simple_literal("y".repeat(PAGE_CAP_BYTES))),
        GraphName::DefaultGraph,
    ));
    quads.extend(binding_quads());
    quads
}

fn completeness_note(envelope: &Value) -> String {
    envelope["completeness"]["note"]
        .as_str()
        .unwrap_or_else(|| panic!("a refusal carries no completeness.note hint: {envelope}"))
        .to_owned()
}

#[test]
fn an_unknown_state_handle_is_a_refused_result_with_a_recovery_hint() {
    // `large_quads` is paged here only for a realistic server; the handle below was never minted.
    let server = spawn_http("unknown-handle", large_quads());

    let reply = post(
        server.port,
        "tools/call",
        &json!({
            "name": "query",
            "arguments": {
                "handle": "not-a-minted-handle",
                "cursor": "not-a-minted-handle.000000000001"
            }
        }),
        Some("query"),
    );
    assert_eq!(reply.status, 200, "tools/call query: {}", reply.body);
    assert_no_session(&reply);

    // `tool_envelope` asserts the reply is a JSON-RPC result: today the handler maps the page
    // error to `-32603`, which is exactly what this test must catch.
    let envelope = tool_envelope(&reply);
    assert_eq!(
        envelope["status"], "refused",
        "an unknown handle is a refusal the caller can recover from, not a protocol fault: \
         {envelope}"
    );
    let note = completeness_note(&envelope);
    assert!(
        note.to_lowercase().contains("repeat"),
        "the refusal tells the caller how to recover (repeat the query for a fresh result), \
         got {note:?}"
    );
}

#[test]
fn a_query_whose_single_fact_exceeds_a_page_is_refused_with_a_narrowing_hint() {
    let server = spawn_http("over-cap-fact", over_cap_quads());

    let reply = post(
        server.port,
        "tools/call",
        &json!({
            "name": "query",
            "arguments": {
                "sparql": "SELECT ?s ?o WHERE { ?s <urn:ex:body> ?o } LIMIT 100"
            }
        }),
        Some("query"),
    );
    assert_eq!(reply.status, 200, "tools/call query: {}", reply.body);
    assert_no_session(&reply);

    let envelope = tool_envelope(&reply);
    assert_eq!(
        envelope["status"], "refused",
        "one fact over the usable page body is a refusal, not `-32603`: {envelope}"
    );
    let note = completeness_note(&envelope);
    assert!(
        note.to_lowercase().contains("narrow"),
        "the refusal carries the narrowing hint §3.4 requires, got {note:?}"
    );
    // A refusal is not a partial answer: no clipped fact may ride along as a page.
    let facts = envelope["facts"]
        .as_array()
        .unwrap_or_else(|| panic!("the refusal has no facts array: {envelope}"));
    assert!(
        facts.is_empty(),
        "an over-cap refusal must not emit a truncated page of facts: {envelope}"
    );
}

#[test]
fn ordinary_paging_across_separate_posts_returns_ok_and_every_row_once() {
    let server = spawn_http("paging-guard", large_quads());

    let mut arguments = json!({
        "sparql": "SELECT ?s ?o WHERE { ?s <urn:ex:label> ?o } LIMIT 100"
    });
    let mut texts: Vec<String> = Vec::new();
    let mut expected_total = None;
    let mut pages = 0usize;

    loop {
        let reply = post(
            server.port,
            "tools/call",
            &json!({"name": "query", "arguments": arguments}),
            Some("query"),
        );
        assert_eq!(reply.status, 200, "tools/call query page: {}", reply.body);
        let envelope = tool_envelope(&reply);
        pages += 1;
        assert_eq!(
            envelope["status"], "ok",
            "an ordinary page is still answered, page {pages}: {envelope}"
        );

        let completeness = &envelope["completeness"];
        let total = completeness["total_matches"]
            .as_u64()
            .unwrap_or_else(|| panic!("page {pages} has no total_matches: {envelope}"))
            as usize;
        match expected_total {
            Some(expected) => assert_eq!(total, expected, "paging keeps one total"),
            None => expected_total = Some(total),
        }
        for fact in envelope["facts"]
            .as_array()
            .unwrap_or_else(|| panic!("page {pages} has no facts: {envelope}"))
        {
            texts.push(
                fact["text"]
                    .as_str()
                    .unwrap_or_else(|| panic!("page {pages} fact has no text: {fact}"))
                    .to_owned(),
            );
        }

        if completeness["complete"] == json!(true) {
            break;
        }
        let handle = completeness["handle"]
            .as_str()
            .or_else(|| envelope["handle"].as_str())
            .unwrap_or_else(|| panic!("page {pages} mints no handle: {envelope}"));
        let cursor = completeness["next_cursor"]
            .as_str()
            .or_else(|| envelope["next_cursor"].as_str())
            .unwrap_or_else(|| panic!("page {pages} has no next_cursor: {envelope}"));
        arguments = json!({"handle": handle, "cursor": cursor});
        // Convergence guard, not a contract: #72 stopped sending citations for the whole
        // result, so this fixture now pages in ~4 pages. 40 is ten times that headroom and
        // still catches the ~100-page runaway the old per-page citation payload caused.
        assert!(pages < 40, "paging never converged: {pages} pages");
    }

    assert!(pages > 1, "the fixture must page, got {pages} page(s)");
    let mut unique = texts.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(
        unique.len(),
        texts.len(),
        "a row arrived more than once across separate POSTs: {texts:?}"
    );
    assert_eq!(
        Some(texts.len()),
        expected_total,
        "every row arrived exactly once across {} pages",
        pages
    );
}

// ---------------------------------------------------------------------------
// #89: the loopback listener validates browser-originated requests and bounds input.
// ---------------------------------------------------------------------------

#[test]
fn a_post_without_a_json_content_type_is_rejected() {
    let server = spawn_http("media-type", account_quads());
    let body = json!({
        "jsonrpc": "2.0",
        "id": REQUEST_ID,
        "method": "server/discover",
        "params": {}
    })
    .to_string();
    let reply = exchange(
        server.port,
        "POST",
        ENDPOINT,
        Some(&body),
        &[("Accept", "application/json")],
    );
    assert_eq!(
        reply.status, 415,
        "a non-JSON request must not be parsed as JSON-RPC"
    );
}

#[test]
fn a_foreign_browser_origin_is_forbidden() {
    let server = spawn_http("foreign-origin", account_quads());
    let reply = post_with(
        server.port,
        "server/discover",
        &json!({}),
        None,
        &[("Origin", "http://evil.example")],
    );
    assert_eq!(
        reply.status, 403,
        "a web page must not be able to drive the local service"
    );
}

#[test]
fn the_loopback_origin_is_allowed() {
    let server = spawn_http("loopback-origin", account_quads());
    let origin = format!("http://127.0.0.1:{}", server.port);
    let reply = post_with(
        server.port,
        "server/discover",
        &json!({}),
        None,
        &[("Origin", &origin)],
    );
    assert_eq!(reply.status, 200, "the listener's own origin is allowed");
    assert_eq!(
        reply.rpc()["result"]["supportedVersions"],
        json!([PROTOCOL_VERSION])
    );
}

#[test]
fn an_oversized_header_block_is_rejected() {
    let server = spawn_http("big-headers", account_quads());
    let filler = "x".repeat(20 * 1024);
    let reply = exchange(
        server.port,
        "POST",
        ENDPOINT,
        Some("{}"),
        &[("Content-Type", "application/json"), ("X-Fill", &filler)],
    );
    assert_eq!(reply.status, 431, "a 16 KiB header cap is enforced");
}
