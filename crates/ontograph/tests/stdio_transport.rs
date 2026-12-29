// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Stdio transport contract (ticket #39, service spec §3.1/§3.5, #15).
//!
//! What these tests lock down, and nothing more:
//! - newline-delimited JSON-RPC 2.0 framing in both directions;
//! - a malformed frame gets the typed JSON-RPC error envelope (`-32700`, `id: null`) and does
//!   not poison the connection;
//! - a page cap keeps at least 4 KiB for the envelope under any cap (§3.3, #15);
//! - discover-first, no `initialize` handshake, no session state;
//! - the client negotiates only `2026-07-28`.
//!
//! Discover *payload semantics* (manifest, instructions, MUST-field defaults) belong to #40 and
//! are deliberately not asserted here. Request routing beyond discover is likewise #40's.
//!
//! The seam these tests assume — the builder fills it in `ontograph::transport`:
//!
//! ```ignore
//! pub const PROTOCOL_VERSION: &str = "2026-07-28";
//! pub fn usable_payload_bytes(page_cap: usize) -> usize;
//!
//! #[derive(Debug)]
//! pub struct RpcReply {
//!     pub jsonrpc: String,
//!     pub id: serde_json::Value,
//!     pub result: Option<serde_json::Value>,
//!     pub error: Option<RpcError>,
//! }
//! #[derive(Debug)]
//! pub struct RpcError { pub code: i64, pub message: String }
//! #[derive(Debug)]
//! pub enum ClientError { Io(std::io::Error), Protocol(String), UnsupportedVersion(String) }
//!
//! impl StdioClient {
//!     pub fn new(reader: impl BufRead + Send + 'static, writer: impl Write + Send + 'static) -> Self;
//!     pub fn spawn(command: &mut std::process::Command) -> std::io::Result<Self>;
//!     pub fn request(&mut self, method: &str, params: serde_json::Value) -> std::io::Result<RpcReply>;
//!     pub fn send_frame(&mut self, frame: &str) -> std::io::Result<RpcReply>;
//!     pub fn discover(&mut self) -> Result<serde_json::Value, ClientError>;
//! }
//! ```
//!
//! `StdioClient` is library code (`ontograph::transport::StdioClient`), not test-only, so later
//! slices (#40, #51, #52) import it instead of writing another one.

use ontograph::response::{ENVELOPE_RESERVE_BYTES, PAGE_CAP_BYTES};
use ontograph::transport::{ClientError, PROTOCOL_VERSION, StdioClient, usable_payload_bytes};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

// ---------------------------------------------------------------------------
// Reusable stub peer: exercises the client without a server process.
// ---------------------------------------------------------------------------

/// In-memory peer. Reads one newline-terminated frame per request, replies with `handler`'s
/// value, and reports every frame it saw. The socket read timeout keeps a mis-framed client from
/// hanging the suite; the channel reports frames without joining the reader thread.
fn stub(
    handler: impl Fn(&Value) -> Value + Send + 'static,
) -> (StdioClient, mpsc::Receiver<Vec<Value>>) {
    let (client_end, server_end) = UnixStream::pair().expect("socketpair");
    client_end
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("read timeout");

    let (seen_tx, seen_rx) = mpsc::channel();
    thread::spawn(move || {
        let mut reader = BufReader::new(server_end.try_clone().expect("clone peer"));
        let mut writer = server_end;
        let mut frames = Vec::new();
        loop {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            assert!(
                line.ends_with('\n'),
                "client frame is not newline-terminated: {line:?}"
            );
            assert!(
                !line.ends_with("\r\n"),
                "stdio framing is LF, not CRLF: {line:?}"
            );
            let request: Value = serde_json::from_str(line.trim_end()).unwrap_or_else(|e| {
                panic!("client wrote more than one JSON value per line: {line:?}: {e}")
            });
            frames.push(request.clone());
            let response = handler(&request);
            // Report before replying, so a test that has its reply can read every frame.
            let _ = seen_tx.send(frames.clone());
            writeln!(writer, "{response}").expect("stub writes the response line");
        }
    });

    (
        StdioClient::new(
            BufReader::new(client_end.try_clone().expect("clone client")),
            client_end,
        ),
        seen_rx,
    )
}

fn reply_with(request: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": request["id"].clone(), "result": result})
}

fn discover_with(result: Value) -> Result<Value, ClientError> {
    let (mut client, _seen) = stub(move |request| reply_with(request, result.clone()));
    client.discover()
}

fn recorded(seen: &mpsc::Receiver<Vec<Value>>) -> Vec<Value> {
    let mut latest = seen
        .recv_timeout(Duration::from_secs(5))
        .expect("the stub saw no request frame");
    while let Ok(next) = seen.try_recv() {
        latest = next;
    }
    latest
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

// ---------------------------------------------------------------------------
// Reusable stub peer: the real stdio server process.
// ---------------------------------------------------------------------------

fn temp_store(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ontograph-t39-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp store dir");
    dir
}

fn server_command(store: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ontograph"));
    command.arg(store);
    command
}

// ---------------------------------------------------------------------------
// Criterion: the client sends a request and parses the response.
// ---------------------------------------------------------------------------

#[test]
fn client_sends_one_newline_delimited_jsonrpc_request_and_parses_the_reply() {
    let (mut client, seen) =
        stub(|request| reply_with(request, json!({"supportedVersions": [PROTOCOL_VERSION]})));

    let reply = client
        .request("server/discover", json!({}))
        .expect("one request gets one parsed reply");

    assert_eq!(reply.jsonrpc, "2.0", "JSON-RPC 2.0 envelope");
    assert!(reply.error.is_none(), "unexpected error: {:?}", reply.error);
    let request_id = reply.id.clone();
    let result = reply.result.expect("result field");
    assert_eq!(result["supportedVersions"][0], PROTOCOL_VERSION);

    let frames = recorded(&seen);
    assert_eq!(
        frames.len(),
        1,
        "one request frame, not a batch or a preamble"
    );
    assert_eq!(frames[0]["jsonrpc"], "2.0");
    assert_eq!(frames[0]["method"], "server/discover");
    assert_eq!(
        frames[0]["id"], request_id,
        "the reply echoes the request id"
    );
    assert_no_session_keys(&frames[0]);
    drop(client);
}

// ---------------------------------------------------------------------------
// Criterion: a malformed frame returns a typed JSON-RPC error.
// ---------------------------------------------------------------------------

#[test]
fn malformed_frame_returns_a_typed_parse_error_and_keeps_the_stream_alive() {
    let store = temp_store("malformed");
    let mut client = StdioClient::spawn(&mut server_command(&store)).expect("server spawns");

    // Truncated JSON: valid prefix, no closing brace.
    let reply = client
        .send_frame("{\"jsonrpc\":\"2.0\",\"id\":1")
        .expect("a malformed frame still gets one reply frame");

    assert_eq!(reply.jsonrpc, "2.0");
    assert_eq!(
        reply.id,
        Value::Null,
        "a parse error cannot know the request id"
    );
    assert!(reply.result.is_none(), "an error reply carries no result");
    let error = reply
        .error
        .expect("malformed frame yields the JSON-RPC error envelope");
    assert_eq!(error.code, -32700, "JSON-RPC parse error");
    assert!(
        !error.message.is_empty(),
        "the error is typed and explained"
    );

    // The bad frame poisons only itself; the connection keeps framing.
    let next = client
        .request("server/discover", json!({}))
        .expect("follow-up request on the same connection");
    assert!(
        next.error.is_none(),
        "stream did not survive: {:?}",
        next.error
    );
    assert!(
        next.result.is_some(),
        "discover still answers after a bad frame"
    );

    let _ = std::fs::remove_dir_all(&store);
}

#[test]
fn initialize_is_a_compat_handshake_that_never_names_the_native_revision() {
    let store = temp_store("initialize");
    let mut client = StdioClient::spawn(&mut server_command(&store)).expect("server spawns");

    // The legacy fallback path: a client whose discover returned nothing usable asks with the
    // revision it wants. Echoing it is what makes such a client attach.
    let reply = client
        .request("initialize", json!({"protocolVersion": "2025-11-25"}))
        .expect("a request gets a reply frame");
    let result = reply.result.expect("initialize is served (#101)");
    assert_eq!(result["protocolVersion"], "2025-11-25");
    assert_eq!(result["serverInfo"]["name"], "ontograph");
    assert_eq!(result["capabilities"]["tools"], json!({}));

    // The native revision makes such a client drop the connection silently, so it is never
    // answered, and a missing or unknown request falls back to the newest accepted one.
    for params in [
        json!({"protocolVersion": PROTOCOL_VERSION}),
        json!({"protocolVersion": "2001-01-01"}),
        json!({}),
    ] {
        let reply = client
            .request("initialize", params.clone())
            .expect("a request gets a reply frame");
        let result = reply.result.expect("initialize is served for any params");
        assert_eq!(
            result["protocolVersion"], "2025-11-25",
            "initialize must not echo {params}"
        );
        assert!(
            result.get("resultType").is_none(),
            "a 2025-revision result carries no 2026-07-28 field: {result}"
        );
    }

    // The handshake is not a session: tools/list follows with no session id, and so does a
    // second one.
    for _ in 0..2 {
        let reply = client
            .request("tools/list", json!({}))
            .expect("tools/list is served after the handshake");
        assert_eq!(
            reply.result.expect("tools/list answers")["tools"][0]["name"],
            "query"
        );
    }

    let _ = std::fs::remove_dir_all(&store);
}

// ---------------------------------------------------------------------------
// Criterion: no initialize handshake and no session state.
// ---------------------------------------------------------------------------

#[test]
fn handshake_is_discover_first_with_no_initialize_and_no_session_state() {
    let (mut client, seen) =
        stub(|request| reply_with(request, json!({"supportedVersions": [PROTOCOL_VERSION]})));

    let first = client
        .discover()
        .expect("discover succeeds without an initialize handshake");
    let second = client
        .discover()
        .expect("a second discover needs no session from the first");
    assert_no_session_keys(&first);
    assert_no_session_keys(&second);

    let frames = recorded(&seen);
    assert_eq!(
        frames.len(),
        2,
        "exactly the two discovers, no handshake preamble"
    );
    assert_eq!(
        frames[0]["method"], "server/discover",
        "discover is the first frame"
    );
    for frame in &frames {
        assert_ne!(frame["method"], "initialize", "no initialize handshake");
        assert!(
            frame.get("id").is_some(),
            "every request is a request, not a notification"
        );
        assert_no_session_keys(frame);
    }
    drop(client);
}

#[test]
fn server_serves_repeated_discover_without_session_state() {
    let store = temp_store("sessions");
    let mut client = StdioClient::spawn(&mut server_command(&store)).expect("server spawns");

    let first = client.discover().expect("first discover");
    let second = client
        .discover()
        .expect("second discover on the same connection");
    assert_no_session_keys(&first);
    assert_no_session_keys(&second);

    let _ = std::fs::remove_dir_all(&store);
}

// ---------------------------------------------------------------------------
// Criterion: the client accepts only 2026-07-28.
// ---------------------------------------------------------------------------

#[test]
fn client_accepts_only_spec_version_2026_07_28() {
    assert_eq!(PROTOCOL_VERSION, "2026-07-28");

    let accepted = discover_with(json!({"supportedVersions": ["2026-07-28"]}))
        .expect("the supported version is accepted");
    assert_eq!(accepted["supportedVersions"][0], "2026-07-28");

    let legacy = discover_with(json!({"supportedVersions": ["2025-06-18"]}))
        .expect_err("a legacy-only server must be refused");
    assert!(
        matches!(legacy, ClientError::UnsupportedVersion(_)),
        "refusal is typed, got {legacy:?}"
    );

    let mixed = discover_with(json!({"supportedVersions": ["2025-06-18", "2026-07-28"]}))
        .expect("2026-07-28 is negotiable when the server offers it");
    assert!(
        mixed["supportedVersions"]
            .as_array()
            .expect("supportedVersions is an array")
            .iter()
            .any(|version| version == "2026-07-28")
    );

    let missing =
        discover_with(json!({})).expect_err("a missing supportedVersions must not be defaulted");
    assert!(
        matches!(missing, ClientError::UnsupportedVersion(_)),
        "missing version is a typed refusal, got {missing:?}"
    );
}

// ---------------------------------------------------------------------------
// Criterion: at least 4 KiB envelope reserve under any page cap.
// ---------------------------------------------------------------------------

#[test]
fn every_page_cap_keeps_at_least_4_kib_for_the_jsonrpc_envelope() {
    assert!(
        ENVELOPE_RESERVE_BYTES >= 4_096,
        "service spec §3.3 requires a >= 4 KiB envelope reserve (#15)"
    );

    for cap in [4_096, 8_192, PAGE_CAP_BYTES, 65_536, 1 << 20, 16 << 20] {
        let usable = usable_payload_bytes(cap);
        assert!(usable <= cap, "cap {cap} must not be over-allocated");
        assert!(
            cap - usable >= 4_096,
            "cap {cap} reserves only {} bytes for the envelope; #15 exceeded its cap by counting rows only",
            cap - usable
        );
    }

    assert_eq!(
        usable_payload_bytes(1_024),
        0,
        "a cap below the reserve leaves no payload budget rather than underflowing"
    );
}
