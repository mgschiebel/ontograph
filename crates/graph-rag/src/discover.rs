//! `server/discover` result (service spec §3.1, ticket #40).
//!
//! Every MUST field is populated by the server itself, because the client SDK silently defaults
//! a missing `ttlMs`/`cacheScope`/`resultType` (#15). The manifest is published under
//! `_meta[MANIFEST_KEY]` by the JSON layer (#42); this module only builds the typed payload.
//! Pack identity comes from the deployment configuration (the loader is ticket #41); counts are
//! read from a store snapshot at call time, so an empty store still discovers.

use crate::model::{Quad, Term};
use crate::response::{PAGE_CAP_BYTES, STATE_HANDLE_TTL_SECONDS};
use crate::store::{Store, StoreError};
use std::collections::HashSet;

/// MCP revisions this server speaks. Only the sessionless `2026-07-28` revision (#15).
pub const SUPPORTED_VERSIONS: &[&str] = &["2026-07-28"];

/// `_meta` key the manifest travels under.
pub const MANIFEST_KEY: &str = "graph-rag/manifest";

/// Freshness window for the discover result (#15 makes `ttlMs` explicit).
const DISCOVER_TTL_MS: u64 = 60_000;

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const SH_NODE_SHAPE: &str = "http://www.w3.org/ns/shacl#NodeShape";

/// Whether the install carries SHACL shapes (service spec §4.4). Shapes are deployment data,
/// not configuration: the disclosure is derived from the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Validation {
    /// No SHACL shapes are installed, so nothing checks the graph.
    Unvalidated,
    /// SHACL shapes are installed; the graph is subject to them.
    Validated,
}

/// Deployment-supplied pack identity; the loader (#41) supplies the real values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackIdentity {
    pub id: String,
    pub version: String,
    pub digest: String,
}

/// Graph shape at the time of the call: distinct classes/properties/nodes and stored quads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PackCounts {
    pub classes: u64,
    pub properties: u64,
    pub nodes: u64,
    pub edges: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheScope {
    Public,
    Private,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultType {
    Complete,
    Partial,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyMode {
    Strict,
    Lenient,
}

/// How a query naming a term the pack does not declare is handled (service spec §3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UndeclaredTerms {
    Refused,
    Flagged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WritePolicy {
    Disabled,
    Enabled,
}

/// Capabilities advertised directly on the discover result (service spec §3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiscoverCapabilities {
    pub tools: bool,
}

/// Capabilities advertised in the manifest (service spec §3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManifestCapabilities {
    pub as_of: bool,
    pub trace: bool,
    pub transform: bool,
}

/// One tool and its one-line semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolDescriptor {
    pub name: &'static str,
    pub semantics: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManifestLimits {
    pub max_page_bytes: usize,
    pub state_handle_ttl_seconds: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManifestPolicies {
    pub mode: PolicyMode,
    pub writes: WritePolicy,
    pub undeclared_terms: UndeclaredTerms,
}

/// `_meta[graph-rag/manifest]`: pack identity, counts, tools, limits and policies (#8, #15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoverManifest {
    pub pack: PackIdentity,
    pub counts: PackCounts,
    pub tools: Vec<ToolDescriptor>,
    pub limits: ManifestLimits,
    pub policies: ManifestPolicies,
    pub capabilities: ManifestCapabilities,
    pub validation: Validation,
}

/// Deployment inputs the caller owns; the service derives everything else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoverConfig {
    pub pack: PackIdentity,
    pub writes: WritePolicy,
    pub mode: PolicyMode,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoverResult {
    pub supported_versions: Vec<String>,
    pub capabilities: DiscoverCapabilities,
    pub ttl_ms: u64,
    pub cache_scope: CacheScope,
    pub result_type: ResultType,
    pub instructions: String,
    pub manifest: DiscoverManifest,
}

/// The eight tools (service spec §3.2); there is no Update tool.
const TOOLS: [ToolDescriptor; 8] = [
    ToolDescriptor {
        name: "ask",
        semantics: "Natural-language question to ranked facts, citations and an explanation path.",
    },
    ToolDescriptor {
        name: "query",
        semantics: "Bounded, read-only SPARQL query; no Update.",
    },
    ToolDescriptor {
        name: "describe",
        semantics: "Details on one class or predicate: counts, properties and usage.",
    },
    ToolDescriptor {
        name: "trace",
        semantics: "Path from one entity to another, marking stale edges explicitly.",
    },
    ToolDescriptor {
        name: "explain",
        semantics: "Provenance and derivation for a node, assertion or path.",
    },
    ToolDescriptor {
        name: "as_of",
        semantics: "State at a pinned commit version or validity time.",
    },
    ToolDescriptor {
        name: "validate",
        semantics: "Conformance of supplied data against the installed shapes and policy.",
    },
    ToolDescriptor {
        name: "transform",
        semantics: "Opt-in write of assertions and retractions with actor, validity and policy.",
    },
];

const INSTRUCTIONS: &str = "This server answers from its RDF graph. Use the schema in two-step: \
read the class and property counts in the discover manifest, then call describe on one class or \
predicate before querying it. Every result carries a completeness marker: when complete is false, \
page with the returned handle or narrow the question; never present a partial result as the whole \
answer. There is no SPARQL Update: writes go only through the transform tool when the deployment \
enables them. This server has no sessions: every call is self-contained and no per-client state is \
kept.";

/// Build the discover result for the deployment.
///
/// # Errors
/// Propagates the store error when no snapshot can be read.
pub fn discover(store: &dyn Store, config: &DiscoverConfig) -> Result<DiscoverResult, StoreError> {
    let quads = store.snapshot()?.quads()?;
    let counts = counts_from(&quads);
    let writes_enabled = config.writes == WritePolicy::Enabled;
    Ok(DiscoverResult {
        supported_versions: SUPPORTED_VERSIONS
            .iter()
            .map(|version| (*version).to_owned())
            .collect(),
        capabilities: DiscoverCapabilities { tools: true },
        ttl_ms: DISCOVER_TTL_MS,
        cache_scope: CacheScope::Public,
        result_type: ResultType::Complete,
        instructions: INSTRUCTIONS.to_owned(),
        manifest: DiscoverManifest {
            pack: config.pack.clone(),
            counts,
            tools: TOOLS.to_vec(),
            limits: ManifestLimits {
                max_page_bytes: PAGE_CAP_BYTES,
                state_handle_ttl_seconds: STATE_HANDLE_TTL_SECONDS,
            },
            policies: ManifestPolicies {
                mode: config.mode,
                writes: config.writes,
                undeclared_terms: match config.mode {
                    PolicyMode::Strict => UndeclaredTerms::Refused,
                    PolicyMode::Lenient => UndeclaredTerms::Flagged,
                },
            },
            capabilities: ManifestCapabilities {
                as_of: true,
                trace: true,
                transform: writes_enabled,
            },
            validation: validation_from(&quads),
        },
    })
}

fn validation_from(quads: &[Quad]) -> Validation {
    let has_shapes = quads.iter().any(|quad| {
        quad.predicate.as_str() == RDF_TYPE
            && matches!(&quad.object, Term::NamedNode(node) if node.as_str() == SH_NODE_SHAPE)
    });
    if has_shapes {
        Validation::Validated
    } else {
        Validation::Unvalidated
    }
}

fn counts_from(quads: &[Quad]) -> PackCounts {
    let mut classes = HashSet::new();
    let mut properties = HashSet::new();
    let mut nodes: HashSet<Term> = HashSet::new();
    for quad in quads {
        properties.insert(quad.predicate.clone());
        nodes.insert(quad.subject.clone().into());
        nodes.insert(quad.object.clone());
        if quad.predicate.as_str() == RDF_TYPE {
            classes.insert(quad.object.clone());
        }
    }
    PackCounts {
        classes: classes.len() as u64,
        properties: properties.len() as u64,
        nodes: nodes.len() as u64,
        edges: quads.len() as u64,
    }
}
