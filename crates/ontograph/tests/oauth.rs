// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! OAuth 2.1 resource-server contract (ticket #52; service spec §3.5, #17).
//!
//! What these tests lock down, and nothing more:
//! - the protected-resource metadata (RFC 9728) is advertised, and advertises exactly what the
//!   operator configured — no authorization server is invented;
//! - a valid token is accepted; an invalid or expired token is rejected with a typed error;
//! - the static-bearer fallback works when no authorization server is configured;
//! - caller identity surfaces as the OAuth `client_id`, never a DID or WebID;
//! - local stdio needs no MCP auth.
//!
//! Everything here is local: no authorization server is contacted, no network call is made and
//! no dependency is added. Token verification is a seam (`TokenVerifier`) that the tests drive
//! with a fake, so the behaviour under test is the resource server's own work — header parsing,
//! expiry and the static fallback — not a JWT parser's.
//!
//! The seam these tests assume — the builder fills it in `ontograph::oauth`:
//!
//! ```ignore
//! #[derive(Debug, Clone, PartialEq, Eq)]
//! pub enum AuthError {
//!     Missing,   // no Authorization header
//!     Malformed, // not `Bearer <token>`
//!     Invalid,   // the verifier refused the token
//!     Expired,   // the token's `expires_at` is not in the future
//! }
//!
//! #[derive(Debug, Clone, PartialEq, Eq)]
//! pub struct TokenClaims {
//!     pub client_id: String,
//!     /// Unix seconds; the resource server compares it with the current time.
//!     pub expires_at: u64,
//!     pub scopes: Vec<String>,
//! }
//!
//! pub trait TokenVerifier: Send + Sync {
//!     fn verify(&self, token: &str) -> Result<TokenClaims, AuthError>;
//! }
//!
//! #[derive(Debug, Clone, PartialEq, Eq)]
//! pub struct AuthConfig {
//!     pub resource: String,
//!     pub authorization_servers: Vec<String>,
//!     pub scopes_supported: Vec<String>,
//! }
//!
//! #[derive(Debug, Clone, PartialEq, Eq)]
//! pub struct StaticBearer {
//!     pub token: String,
//!     pub client_id: String,
//!     pub scopes: Vec<String>,
//! }
//!
//! #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
//! pub struct ProtectedResourceMetadata {
//!     pub resource: String,
//!     pub authorization_servers: Vec<String>,
//!     pub scopes_supported: Vec<String>,
//!     pub bearer_methods_supported: Vec<String>,
//! }
//!
//! #[derive(Debug, Clone, PartialEq, Eq)]
//! pub struct Caller {
//!     pub client_id: String,
//!     pub scopes: Vec<String>,
//! }
//!
//! impl ResourceServer {
//!     pub fn new(config: AuthConfig) -> Self;
//!     pub fn with_verifier(self, verifier: Box<dyn TokenVerifier>) -> Self;
//!     pub fn with_static_bearer(self, bearer: StaticBearer) -> Self;
//!     pub fn protected_resource_metadata(&self) -> ProtectedResourceMetadata;
//!     /// `None` is a request with no Authorization header.
//!     pub fn authorize(&self, authorization: Option<&str>) -> Result<Caller, AuthError>;
//! }
//! ```

use ontograph::discover::{
    DiscoverConfig, PackIdentity, PolicyMode, Validation, ViolationPolicy, WritePolicy,
};
use ontograph::oauth::{
    AuthConfig, AuthError, ResourceServer, StaticBearer, TokenClaims, TokenVerifier,
};
use ontograph::store::{MemoryStore, Store};
use ontograph::transport;
use serde_json::{Value, json};
use std::io::Cursor;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const RESOURCE: &str = "https://graph.example/mcp";
const AS: &str = "https://as.example";
const CLIENT: &str = "https://agent.example/app";
const STATIC_CLIENT: &str = "https://ci.example/runner";
const STATIC_TOKEN: &str = "ci-static-token";
const SCOPE: &str = "graph.read";

/// Stands in for an authorization-server token verifier; the resource server owns the rest.
struct FakeVerifier {
    answer: Result<TokenClaims, AuthError>,
}

impl TokenVerifier for FakeVerifier {
    fn verify(&self, _token: &str) -> Result<TokenClaims, AuthError> {
        self.answer.clone()
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the test clock is after the epoch")
        .as_secs()
}

fn claims(client_id: &str) -> TokenClaims {
    TokenClaims {
        client_id: client_id.to_owned(),
        expires_at: now() + 3_600,
        scopes: vec![SCOPE.to_owned()],
    }
}

fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

/// The operator's deployment inputs: one resource, one trusted authorization server, one scope.
fn operator_config() -> AuthConfig {
    AuthConfig {
        resource: RESOURCE.to_owned(),
        authorization_servers: vec![AS.to_owned()],
        scopes_supported: vec![SCOPE.to_owned()],
    }
}

fn static_bearer() -> StaticBearer {
    StaticBearer {
        token: STATIC_TOKEN.to_owned(),
        client_id: STATIC_CLIENT.to_owned(),
        scopes: vec![SCOPE.to_owned()],
    }
}

fn server_with_verifier(answer: Result<TokenClaims, AuthError>) -> ResourceServer {
    ResourceServer::new(operator_config()).with_verifier(Box::new(FakeVerifier { answer }))
}

fn static_only_server() -> ResourceServer {
    ResourceServer::new(AuthConfig {
        resource: RESOURCE.to_owned(),
        authorization_servers: vec![],
        scopes_supported: vec![SCOPE.to_owned()],
    })
    .with_static_bearer(static_bearer())
}

#[test]
fn protected_resource_metadata_is_advertised() {
    let metadata = ResourceServer::new(operator_config()).protected_resource_metadata();

    assert_eq!(
        metadata.resource, RESOURCE,
        "RFC 9728: the metadata names the protected resource"
    );
    assert_eq!(
        metadata.authorization_servers,
        vec![AS.to_owned()],
        "the resource names the authorization server it trusts"
    );
    assert_eq!(
        metadata.bearer_methods_supported,
        vec!["header".to_owned()],
        "RFC 6750: the bearer token travels in the Authorization header"
    );

    let wire = serde_json::to_value(&metadata).expect("the metadata is served as JSON");
    assert_eq!(wire["resource"], RESOURCE);
    assert_eq!(wire["authorization_servers"][0], AS);
    assert_eq!(wire["scopes_supported"][0], SCOPE);
    assert_eq!(wire["bearer_methods_supported"][0], "header");
}

#[test]
fn metadata_advertises_what_the_operator_configured() {
    let configured = operator_config();
    let metadata = ResourceServer::new(configured.clone()).protected_resource_metadata();

    assert_eq!(metadata.resource, configured.resource);
    assert_eq!(
        metadata.authorization_servers, configured.authorization_servers,
        "the advertised authorization servers are the configured ones"
    );
    assert_eq!(
        metadata.scopes_supported, configured.scopes_supported,
        "the advertised scopes are the configured ones"
    );

    let static_metadata = static_only_server().protected_resource_metadata();
    assert!(
        static_metadata.authorization_servers.is_empty(),
        "a static-bearer deployment names no authorization server it does not have: {:?}",
        static_metadata.authorization_servers
    );
    assert_eq!(
        static_metadata.scopes_supported,
        vec![SCOPE.to_owned()],
        "the configured scopes are advertised with no authorization server"
    );
}

#[test]
fn a_valid_token_is_accepted() {
    let caller = server_with_verifier(Ok(claims(CLIENT)))
        .authorize(Some(&bearer("valid-token")))
        .expect("a valid token authorizes the caller");

    assert_eq!(caller.client_id, CLIENT);
    assert_eq!(caller.scopes, vec![SCOPE.to_owned()]);
}

#[test]
fn an_invalid_token_is_rejected_with_a_typed_error() {
    let rejecting = server_with_verifier(Err(AuthError::Invalid));
    assert_eq!(
        rejecting.authorize(Some(&bearer("nonsense"))),
        Err(AuthError::Invalid),
        "the verifier's refusal is a typed error"
    );

    let accepting = server_with_verifier(Ok(claims(CLIENT)));
    assert_eq!(
        accepting.authorize(None),
        Err(AuthError::Missing),
        "no Authorization header is a challenge, not a caller"
    );
    assert_eq!(
        accepting.authorize(Some("Basic dXNlcjpwYXNz")),
        Err(AuthError::Malformed),
        "only the Bearer scheme is accepted (RFC 6750)"
    );
    assert_eq!(
        accepting.authorize(Some("Bearer")),
        Err(AuthError::Malformed),
        "a Bearer header with no token is malformed"
    );
}

#[test]
fn an_expired_token_is_rejected_with_a_typed_error() {
    let mut stale = claims(CLIENT);
    stale.expires_at = now() - 60;

    let server = server_with_verifier(Ok(stale));
    assert_eq!(
        server.authorize(Some(&bearer("expired-token"))),
        Err(AuthError::Expired),
        "the verifier accepted the token; the resource server still refuses it after `exp`"
    );
    assert_ne!(
        AuthError::Expired,
        AuthError::Invalid,
        "expiry and invalidity are distinct typed errors"
    );
}

#[test]
fn the_static_bearer_fallback_accepts_the_operator_token() {
    let server = static_only_server();

    let caller = server
        .authorize(Some(&bearer(STATIC_TOKEN)))
        .expect("the configured static bearer is accepted with no authorization server");

    assert_eq!(caller.client_id, STATIC_CLIENT);
    assert_eq!(caller.scopes, vec![SCOPE.to_owned()]);
    assert_eq!(
        server.authorize(Some(&bearer("not-the-token"))),
        Err(AuthError::Invalid),
        "the fallback is one token, not a wildcard"
    );
    assert_eq!(server.authorize(None), Err(AuthError::Missing));
}

#[test]
fn the_static_bearer_fallback_survives_an_authorization_server() {
    let server = server_with_verifier(Err(AuthError::Invalid)).with_static_bearer(static_bearer());

    assert!(
        server.authorize(Some(&bearer(STATIC_TOKEN))).is_ok(),
        "the fallback still works when token verification refuses the token"
    );
}

#[test]
fn caller_identity_surfaces_as_client_id_never_a_did_or_webid() {
    let caller = server_with_verifier(Ok(claims(CLIENT)))
        .authorize(Some(&bearer("valid-token")))
        .expect("a valid token authorizes the caller");

    assert_eq!(
        caller.client_id, CLIENT,
        "identity is the OAuth client_id the token was issued to (glossary: Agent)"
    );
    assert!(
        !caller.client_id.starts_with("did:"),
        "a DID is not a caller identity: {}",
        caller.client_id
    );
    assert!(
        !caller.client_id.to_lowercase().contains("webid"),
        "a WebID is not a caller identity: {}",
        caller.client_id
    );

    let static_caller = static_only_server()
        .authorize(Some(&bearer(STATIC_TOKEN)))
        .expect("the static bearer authorizes the caller");
    assert_eq!(static_caller.client_id, STATIC_CLIENT);
}

#[test]
fn local_stdio_requires_no_mcp_auth() {
    let store = MemoryStore::open(Path::new(".")).expect("memory store opens");
    let config = DiscoverConfig {
        graph_bindings: Vec::new(),
        pack: PackIdentity {
            id: "urn:ex:pack".to_owned(),
            version: "v1".to_owned(),
            digest: "sha256:x".to_owned(),
        },
        writes: WritePolicy::Disabled,
        mode: PolicyMode::Strict,
        refusals: Vec::new(),
        validation: Validation::Unvalidated,
        violation_policy: ViolationPolicy::Fail,
    };
    let request = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "server/discover",
        "params": {},
    })
    .to_string()
        + "\n";

    let mut output = Vec::new();
    transport::serve(&store, &config, Cursor::new(request), &mut output)
        .expect("stdio serves without an Authorization header");

    let reply: Value = serde_json::from_slice(&output).expect("one JSON-RPC reply");
    assert!(
        reply.get("error").is_none(),
        "an unauthenticated stdio call is not refused: {reply}"
    );
    assert_eq!(
        reply["result"]["supportedVersions"][0], "2026-07-28",
        "discover works over stdio with no auth in sight"
    );
}
