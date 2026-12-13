//! OAuth 2.1 resource-server posture (service spec §3.5, ticket #52).
//!
//! The remote Streamable HTTP surface is a resource server: it advertises RFC 9728
//! protected-resource metadata taken verbatim from the operator's config, and it turns an
//! `Authorization: Bearer` header into a [`Caller`] whose identity is the OAuth `client_id`
//! (glossary: Agent). Token validation itself is the [`TokenVerifier`] seam; expiry is the
//! resource server's own job, compared against the wall clock. A deployment with no
//! authorization server may instead configure one [`StaticBearer`], and that fallback survives
//! a verifier that refuses the token. Local stdio never reaches this module: it has no auth.

use serde::Serialize;
use std::time::{SystemTime, UNIX_EPOCH};

/// Everything the operator configured; nothing here is derived or invented.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthConfig {
    pub resource: String,
    pub authorization_servers: Vec<String>,
    pub scopes_supported: Vec<String>,
}

/// A single operator-issued bearer token for deployments with no authorization server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaticBearer {
    pub token: String,
    pub client_id: String,
    pub scopes: Vec<String>,
}

/// What a verified token says; the resource server still checks `expires_at`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenClaims {
    pub client_id: String,
    /// Unix seconds.
    pub expires_at: u64,
    pub scopes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthError {
    /// No `Authorization` header.
    Missing,
    /// Not `Bearer <token>`.
    Malformed,
    /// The verifier refused the token.
    Invalid,
    /// `expires_at` is not in the future.
    Expired,
}

/// The authorization-server seam: a real deployment plugs a token validator in here.
pub trait TokenVerifier: Send + Sync {
    fn verify(&self, token: &str) -> Result<TokenClaims, AuthError>;
}

/// RFC 9728 protected-resource metadata. `authorization_servers` is OPTIONAL in RFC 9728, so an
/// empty list is how a static-bearer-only deployment names no authorization server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProtectedResourceMetadata {
    pub resource: String,
    pub authorization_servers: Vec<String>,
    pub scopes_supported: Vec<String>,
    pub bearer_methods_supported: Vec<String>,
}

/// The authenticated caller, identified by OAuth `client_id` and never a DID or WebID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    pub client_id: String,
    pub scopes: Vec<String>,
}

pub struct ResourceServer {
    config: AuthConfig,
    verifier: Option<Box<dyn TokenVerifier>>,
    static_bearer: Option<StaticBearer>,
}

impl ResourceServer {
    pub fn new(config: AuthConfig) -> Self {
        Self {
            config,
            verifier: None,
            static_bearer: None,
        }
    }

    pub fn with_verifier(mut self, verifier: Box<dyn TokenVerifier>) -> Self {
        self.verifier = Some(verifier);
        self
    }

    pub fn with_static_bearer(mut self, bearer: StaticBearer) -> Self {
        self.static_bearer = Some(bearer);
        self
    }

    pub fn protected_resource_metadata(&self) -> ProtectedResourceMetadata {
        ProtectedResourceMetadata {
            resource: self.config.resource.clone(),
            authorization_servers: self.config.authorization_servers.clone(),
            scopes_supported: self.config.scopes_supported.clone(),
            bearer_methods_supported: vec!["header".to_owned()],
        }
    }

    /// `None` is a request with no Authorization header.
    pub fn authorize(&self, authorization: Option<&str>) -> Result<Caller, AuthError> {
        let token = bearer_token(authorization)?;

        let refused = match &self.verifier {
            Some(verifier) => match verifier.verify(token) {
                Ok(claims) if claims.expires_at <= unix_seconds() => {
                    return Err(AuthError::Expired);
                }
                Ok(claims) => {
                    return Ok(Caller {
                        client_id: claims.client_id,
                        scopes: claims.scopes,
                    });
                }
                Err(error) => error,
            },
            // With no verifier only the operator's static token can authorize.
            None => AuthError::Invalid,
        };

        match &self.static_bearer {
            Some(bearer) if constant_time_eq(token, &bearer.token) => Ok(Caller {
                client_id: bearer.client_id.clone(),
                scopes: bearer.scopes.clone(),
            }),
            _ => Err(refused),
        }
    }
}

fn bearer_token(authorization: Option<&str>) -> Result<&str, AuthError> {
    // RFC 6750: the scheme is `Bearer` in any case, followed by one space and the token.
    let (scheme, token) = authorization
        .ok_or(AuthError::Missing)?
        .split_once(' ')
        .ok_or(AuthError::Malformed)?;
    if !scheme.eq_ignore_ascii_case("Bearer") || token.is_empty() {
        return Err(AuthError::Malformed);
    }
    Ok(token)
}

fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// A static bearer is a secret; compare without an early exit on the first differing byte.
fn constant_time_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    a.len() == b.len() && a.iter().zip(b).fold(0, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_bearer_is_compared_exactly() {
        assert!(constant_time_eq("token", "token"));
        assert!(!constant_time_eq("token", "toke"));
        assert!(!constant_time_eq("token", "Token"));
    }

    #[test]
    fn bearer_scheme_is_case_insensitive_but_the_token_is_not() {
        assert_eq!(bearer_token(Some("bearer abc")), Ok("abc"));
        assert_eq!(bearer_token(Some("BEARER abc")), Ok("abc"));
        assert_eq!(bearer_token(Some("Bearer abc def")), Ok("abc def"));
        assert_eq!(bearer_token(Some("Bearer ")), Err(AuthError::Malformed));
        assert_eq!(bearer_token(Some("Bearer")), Err(AuthError::Malformed));
        assert_eq!(bearer_token(None), Err(AuthError::Missing));
    }
}
