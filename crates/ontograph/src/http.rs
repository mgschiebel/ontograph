// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Streamable HTTP transport (service spec §3.1/§3.5, ticket #51, research #15).
//!
//! One `POST /mcp` endpoint, one self-contained JSON-RPC frame per request, answered as one
//! `application/json` object. There is no session (`Mcp-Session-Id` is ignored, never minted),
//! no cookie, no `initialize` handshake, and no standalone stream: `GET` and `DELETE` answer
//! `405`. The listener is plain `std` on the operator-supplied address; TLS and auth are other
//! tickets.
//!
//! Dispatch is the #70 registry, not a fork: the page-following route lives in `tools::QueryTool`,
//! so `handle_request` is reused verbatim over this transport.

use crate::discover::DiscoverConfig;
use crate::page::{PageConfig, PageStore};
use crate::response::{PAGE_CAP_BYTES, STATE_HANDLE_TTL_SECONDS};
use crate::store::Store;
use crate::tools;
use crate::transport;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::time::Duration;

const ENDPOINT: &str = "/mcp";
const PROTOCOL_HEADER: &str = "mcp-protocol-version";
const PROTOCOL_META: &str = "io.modelcontextprotocol/protocolVersion";
/// MCP's "unsupported protocol version" JSON-RPC error code.
const UNSUPPORTED_PROTOCOL_VERSION: i64 = -32020;
/// Bounds that keep one stalled or hostile client from consuming the listener (#89).
const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 1024 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(5);

/// Serve Streamable HTTP until the process is killed. Every accepted connection gets one
/// request-read, one dispatch and one reply; the page store lives for the whole server so a
/// handle minted by one POST can be followed by the next.
pub fn serve(
    store: &(dyn Store + Send + Sync),
    config: &DiscoverConfig,
    address: &str,
) -> std::io::Result<()> {
    let listener = TcpListener::bind(address)?;
    let pages = Mutex::new(PageStore::new(PageConfig {
        page_bytes: PAGE_CAP_BYTES,
        ttl_seconds: STATE_HANDLE_TTL_SECONDS,
    }));
    let registry = tools::service_registry(
        store,
        config.mode,
        &pages,
        config.writes,
        config.violation_policy,
        config.validation,
    );
    let port = address
        .rsplit_once(':')
        .and_then(|(_, port)| port.parse::<u16>().ok())
        .unwrap_or(0);
    for stream in listener.incoming() {
        let mut stream = stream?;
        // A stalled client must not hold the listener forever (#89).
        let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
        let _ = stream.set_write_timeout(Some(READ_TIMEOUT));
        // A client that vanishes mid-request must not take the listener down.
        let _ = handle_connection(store, config, &registry, &mut stream, port);
    }
    Ok(())
}

fn handle_connection(
    store: &(dyn Store + Send + Sync),
    config: &DiscoverConfig,
    registry: &tools::ToolRegistry<'_>,
    stream: &mut TcpStream,
    port: u16,
) -> std::io::Result<()> {
    let request = match read_request(stream) {
        Ok(Some(request)) => request,
        Ok(None) => return Ok(()),
        Err((status, reason)) => return respond(stream, status, reason, &[]),
    };
    let mut parts = request.line.split_whitespace();
    let verb = parts.next().unwrap_or_default();
    let path = parts.next().unwrap_or_default();

    match (verb, path) {
        ("POST", ENDPOINT) => answer_post(store, config, registry, stream, &request, port),
        ("GET" | "DELETE", ENDPOINT) => respond(stream, 405, "Method Not Allowed", &[]),
        ("GET" | "DELETE", _) | ("POST", _) => respond(stream, 404, "Not Found", &[]),
        _ => respond(stream, 405, "Method Not Allowed", &[]),
    }
}

fn answer_post(
    store: &(dyn Store + Send + Sync),
    config: &DiscoverConfig,
    registry: &tools::ToolRegistry<'_>,
    stream: &mut TcpStream,
    request: &Request,
    port: u16,
) -> std::io::Result<()> {
    // A browser sends `Origin`; absent is a non-browser client and allowed. A present origin
    // must be this loopback listener, so a web page cannot drive the local service (#89).
    if let Some(origin) = request.header("origin")
        && !allowed_origin(origin, port)
    {
        return respond(stream, 403, "Forbidden", &[]);
    }
    let json = request
        .header("content-type")
        .is_some_and(|value| value.to_ascii_lowercase().starts_with("application/json"));
    if !json {
        return respond(stream, 415, "Unsupported Media Type", &[]);
    }
    let body: Value = match serde_json::from_slice(&request.body) {
        Ok(body) => body,
        Err(_) => {
            let error = json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": {"code": -32700, "message": "malformed JSON-RPC frame"},
            });
            return respond(stream, 400, "Bad Request", error.to_string().as_bytes());
        }
    };

    // The 2026-07-28 transport requires the version header and the body's `_meta` to agree.
    let header_version = request.header(PROTOCOL_HEADER);
    let body_version = body["params"]["_meta"][PROTOCOL_META].as_str();
    if let (Some(header), Some(meta)) = (header_version, body_version)
        && header != meta
    {
        let error = json!({
            "jsonrpc": "2.0",
            "id": body.get("id").cloned().unwrap_or(Value::Null),
            "error": {
                "code": UNSUPPORTED_PROTOCOL_VERSION,
                "message": format!(
                    "MCP-Protocol-Version `{header}` does not match the request's `{meta}`"
                ),
            },
        });
        return respond(stream, 400, "Bad Request", error.to_string().as_bytes());
    }

    match transport::handle_request(store, config, registry, &body) {
        Some(reply) => respond(stream, 200, "OK", reply.to_string().as_bytes()),
        // A notification has no reply; HTTP acknowledges it without inventing one.
        None => respond(stream, 202, "Accepted", &[]),
    }
}

fn respond(stream: &mut TcpStream, status: u16, reason: &str, body: &[u8]) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()?;
    let _ = stream.shutdown(std::net::Shutdown::Write);
    Ok(())
}

struct Request {
    line: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(candidate, _)| candidate.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// A present `Origin` must name this loopback listener and its port.
fn allowed_origin(origin: &str, port: u16) -> bool {
    let Some(rest) = origin.strip_prefix("http://") else {
        return false;
    };
    let (host, candidate) = rest.split_once(':').unwrap_or((rest, "80"));
    matches!(host, "127.0.0.1" | "localhost" | "[::1]") && candidate == port.to_string()
}

/// Read one HTTP/1.1 request. `Ok(None)` means the peer closed without one (a probe).
/// `Err((status, reason))` is a transport refusal the caller answers and closes.
fn read_request(stream: &mut TcpStream) -> Result<Option<Request>, (u16, &'static str)> {
    let mut raw = Vec::new();
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        if let Some(position) = find(&raw, b"\r\n\r\n") {
            break position;
        }
        if raw.len() > MAX_HEADER_BYTES {
            return Err((431, "Request Header Fields Too Large"));
        }
        match stream.read(&mut chunk) {
            Ok(0) => return Ok(None),
            Ok(read) => raw.extend_from_slice(&chunk[..read]),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                return Err((408, "Request Timeout"));
            }
            Err(_) => return Err((400, "Bad Request")),
        }
    };

    let head = String::from_utf8_lossy(&raw[..head_end]).to_string();
    if head_end > MAX_HEADER_BYTES {
        return Err((431, "Request Header Fields Too Large"));
    }
    let mut lines = head.split("\r\n");
    let line = lines.next().unwrap_or_default().to_owned();
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| {
            line.split_once(':')
                .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
        })
        .collect();

    let length = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.parse::<usize>().ok())
        .unwrap_or(0);
    if length > MAX_BODY_BYTES {
        return Err((413, "Payload Too Large"));
    }
    let mut body = raw[head_end + 4..].to_vec();
    while body.len() < length {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => body.extend_from_slice(&chunk[..read]),
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                return Err((408, "Request Timeout"));
            }
            Err(_) => return Err((400, "Bad Request")),
        }
    }
    body.truncate(length);

    Ok(Some(Request {
        line,
        headers,
        body,
    }))
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}
