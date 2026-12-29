// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! `server/discover` result (service spec §3.1, ticket #40).
//!
//! Every MUST field is populated by the server itself, because the client SDK silently defaults
//! a missing `ttlMs`/`cacheScope`/`resultType` (#15). The manifest is published under
//! `_meta[MANIFEST_KEY]` by the JSON layer (#42); this module only builds the typed payload.
//! Pack identity is derived at call time (settled on #76): the #66 binding is the digest
//! authority, the install sidecar supplies `id`/`version`, and `unconfigured`/`mismatch` are
//! explicit states. Counts are read from a store snapshot at call time, so an empty store still
//! discovers.

use crate::model::{Quad, Term};
use crate::response::{PAGE_CAP_BYTES, STATE_HANDLE_TTL_SECONDS};
use crate::store::{Store, StoreError};

use std::collections::HashSet;

/// MCP revisions this server speaks. Only the sessionless `2026-07-28` revision (#15).
pub const SUPPORTED_VERSIONS: &[&str] = &["2026-07-28"];

/// `_meta` key the manifest travels under.
pub const MANIFEST_KEY: &str = "ontograph/manifest";

/// Freshness window for the discover and tools/list results (#15 makes `ttlMs` explicit).
pub(crate) const DISCOVER_TTL_MS: u64 = 60_000;

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";

/// Whether the graph has actually been checked against SHACL shapes (service spec §4.4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Validation {
    /// Nothing has validated the graph, so it must be disclosed as unchecked.
    #[default]
    Unvalidated,
    /// A validation pass produced a result for this graph: shapes were supplied and the batch
    /// produced zero violations (#44). Presence of a shape triple alone is not a result.
    Validated,
    /// Shapes were supplied and violations were committed under the warn/quarantine policy
    /// (#54). The state is readable from a sidecar today; nothing produces it before #54.
    Violations,
}

/// Pack identity derived at call time (#76): the #66 binding supplies the digest, the install
/// sidecar `id`/`version`, and `unconfigured`/`mismatch` are explicit states.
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WritePolicy {
    /// The installation refuses every transform.
    #[default]
    Disabled,
    /// `transform` is served; the #101 W2 gate (declared terms and ranges) still applies.
    Enabled,
}

/// The installation's violation policy (#33/#54): where a failing batch may go.
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum ViolationPolicy {
    /// Refuse the batch; zero state.
    #[default]
    Fail,
    /// Commit the batch and record its violations.
    Warn,
    /// Keep the batch out of target graphs; write it and its violations to quarantine.
    Quarantine,
}

impl ViolationPolicy {
    /// The stricter of the installation floor and a transform's request.
    pub fn bounded_by(self, installation: Self) -> Self {
        self.min(installation)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fail => "fail",
            Self::Warn => "warn",
            Self::Quarantine => "quarantine",
        }
    }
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
    /// #101 W4: the paged `schema` tool is served (declared classes and properties).
    pub schema: bool,
}

/// One tool, its one-line semantics, and the JSON Schema `tools/list` publishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolDescriptor {
    pub name: &'static str,
    pub semantics: &'static str,
    /// `inputSchema` for `tools/list`, as JSON text; the transport parses it on a list call.
    pub input_schema: &'static str,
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
    pub violation_policy: ViolationPolicy,
}

/// `_meta[ontograph/manifest]`: pack identity, counts, tools, limits and policies (#8, #15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoverManifest {
    pub pack: PackIdentity,
    pub counts: PackCounts,
    pub tools: Vec<ToolDescriptor>,
    pub limits: ManifestLimits,
    pub policies: ManifestPolicies,
    pub capabilities: ManifestCapabilities,
    /// #86: how a read names its graphs. The mechanism, never a set: the workspace is
    /// client-side.
    pub graphs: ManifestGraphs,
    pub validation: Validation,
    pub refusals: Vec<Refusal>,
}

/// One installed graph and the pack that seeded it (#101 W8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledGraph {
    pub iri: String,
    /// `schema` when the graph declares classes or properties, else `data`.
    pub role: &'static str,
    pub pack: PackIdentity,
}

/// #86: the attach mechanism a client reads from `server/discover`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestGraphs {
    /// The argument reads accept: `per-call` `graphs`, or `urn:graph:default` when omitted.
    pub scope: &'static str,
    pub default: &'static str,
    /// #101 W8: every graph carrying a pack binding, with its pack identity.
    pub installed: Vec<InstalledGraph>,
}

/// #101 W8: one graph's pack binding, as the deployment config records it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphBinding {
    pub graph: String,
    pub pack: PackIdentity,
}

/// A manifest-declared import refusal: a loadable caveat, reported by install and discover.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Refusal {
    pub iri: String,
    #[serde(default)]
    pub reason: String,
}

/// Deployment inputs the caller owns; the service derives everything else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoverConfig {
    pub pack: PackIdentity,
    pub writes: WritePolicy,
    pub mode: PolicyMode,
    pub refusals: Vec<Refusal>,
    pub validation: Validation,
    pub violation_policy: ViolationPolicy,
    /// #101 W8: the per-graph pack bindings; empty derives one default entry from `pack`.
    pub graph_bindings: Vec<GraphBinding>,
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

/// The served tools (settled 2026-12-13 on #76; `as_of` joined in #55); there is no Update
/// tool. `ask`/`validate` join the list with their slices.
pub(crate) const TOOLS: [ToolDescriptor; 7] = [
    ToolDescriptor {
        name: "query",
        semantics: "Bounded, read-only SPARQL query; no Update.",
        input_schema: QUERY_SCHEMA,
    },
    ToolDescriptor {
        name: "as_of",
        semantics: "The bounded query over a pinned commit version or RFC3339 instant.",
        input_schema: AS_OF_SCHEMA,
    },
    ToolDescriptor {
        name: "describe",
        semantics: "Details on one class or predicate: counts, properties and usage; pinnable to a commit.",
        input_schema: DESCRIBE_SCHEMA,
    },
    ToolDescriptor {
        name: "trace",
        semantics: "Path from one entity to another, marking stale edges explicitly; pinnable to a commit.",
        input_schema: TRACE_SCHEMA,
    },
    ToolDescriptor {
        name: "explain",
        semantics: "Provenance and derivation for a node, assertion or path; pinnable to a commit.",
        input_schema: EXPLAIN_SCHEMA,
    },
    ToolDescriptor {
        name: "transform",
        semantics: "Opt-in write of assertions and retractions with actor, validity and policy.",
        input_schema: TRANSFORM_SCHEMA,
    },
    ToolDescriptor {
        name: "schema",
        semantics: "Declared classes and properties with their kind and rdfs:domain/rdfs:range; paged and pinnable.",
        input_schema: SCHEMA_SCHEMA,
    },
];

const QUERY_SCHEMA: &str = r#"{
    "type": "object",
    "properties": {
        "sparql": {"type": "string"},
        "graphs": {"type": "array", "items": {"type": "string"}, "description": "Attach set; omitted means urn:graph:default only."},
        "handle": {"type": "string"},
        "cursor": {"type": "string"}
    }
}"#;

const AS_OF_SCHEMA: &str = r#"{
    "type": "object",
    "required": ["sparql"],
    "properties": {
        "sparql": {"type": "string"},
        "version": {"type": "integer", "description": "Commit version to pin."},
        "at": {"type": "string", "description": "RFC3339 UTC instant to pin."},
        "graphs": {"type": "array", "items": {"type": "string"}, "description": "Attach set; omitted means urn:graph:default only."},
        "handle": {"type": "string"},
        "cursor": {"type": "string"}
    }
}"#;

const DESCRIBE_SCHEMA: &str = r#"{
    "type": "object",
    "required": ["iri"],
    "properties": {
        "iri": {"type": "string"},
        "graphs": {"type": "array", "items": {"type": "string"}, "description": "Attach set; omitted means urn:graph:default only."},
        "version": {"type": "integer", "description": "Commit version to pin."},
        "at": {"type": "string", "description": "RFC3339 UTC instant to pin."}
    }
}"#;

const TRACE_SCHEMA: &str = r#"{
    "type": "object",
    "properties": {
        "from": {"type": "string"},
        "to": {"type": "string"},
        "graphs": {"type": "array", "items": {"type": "string"}, "description": "Attach set; omitted means urn:graph:default only."},
        "handle": {"type": "string"},
        "cursor": {"type": "string"},
        "version": {"type": "integer", "description": "Commit version to pin."},
        "at": {"type": "string", "description": "RFC3339 UTC instant to pin."}
    }
}"#;

const EXPLAIN_SCHEMA: &str = r#"{
    "type": "object",
    "properties": {
        "iri": {"type": "string"},
        "from": {"type": "string"},
        "graphs": {"type": "array", "items": {"type": "string"}, "description": "Attach set; omitted means urn:graph:default only."},
        "handle": {"type": "string"},
        "cursor": {"type": "string"},
        "version": {"type": "integer", "description": "Commit version to pin."},
        "at": {"type": "string", "description": "RFC3339 UTC instant to pin."}
    }
}"#;

const TRANSFORM_SCHEMA: &str = r#"{
    "type": "object",
    "required": ["actor"],
    "properties": {
        "actor": {"type": "string"},
        "client_id": {"type": "string"},
        "expected_head": {"type": "integer"},
        "policy": {"type": "string", "enum": ["fail", "warn", "quarantine"]},
        "at": {"type": "string"},
        "valid_from": {"type": "string"},
        "valid_to": {"type": "string"},
        "assert": {"type": "array", "items": {"type": "object"}},
        "retract": {"type": "array", "items": {"type": "string"}},
        "reinstate": {"type": "array", "items": {"type": "string"}},
        "trust": {"type": "string", "enum": ["curated", "machine-extracted"]}
    }
}"#;

const SCHEMA_SCHEMA: &str = r#"{
    "type": "object",
    "properties": {
        "graphs": {"type": "array", "items": {"type": "string"}, "description": "Attach set; omitted means urn:graph:default only."},
        "version": {"type": "integer", "description": "Commit version to pin."},
        "at": {"type": "string", "description": "RFC3339 UTC instant to pin."},
        "handle": {"type": "string"},
        "cursor": {"type": "string"}
    }
}"#;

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
    let bindings: Vec<GraphBinding> = if config.graph_bindings.is_empty() {
        // Older callers (and tests) pass only a single pack identity; treat it as the default
        // graph's binding unless it is an unconfigured/mismatch sentinel.
        if config.pack.digest.starts_with("sha256:")
            && !matches!(
                config.pack.digest.as_str(),
                "sha256:unconfigured" | "sha256:mismatch"
            )
        {
            vec![GraphBinding {
                graph: crate::query::DEFAULT_GRAPH.to_owned(),
                pack: config.pack.clone(),
            }]
        } else {
            Vec::new()
        }
    } else {
        config.graph_bindings.clone()
    };
    let mut installed: Vec<InstalledGraph> = bindings
        .iter()
        .map(|binding| InstalledGraph {
            iri: binding.graph.clone(),
            role: graph_role(&quads, &binding.graph),
            pack: binding.pack.clone(),
        })
        .collect();
    installed.sort_by(|left, right| left.iri.cmp(&right.iri));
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
                violation_policy: config.violation_policy,
            },
            capabilities: ManifestCapabilities {
                as_of: true,
                trace: true,
                transform: writes_enabled,
                schema: true,
            },
            graphs: ManifestGraphs {
                scope: "per-call",
                default: crate::query::DEFAULT_GRAPH,
                installed,
            },
            validation: config.validation,
            refusals: config.refusals.clone(),
        },
    })
}

const TERM_KINDS: [&str; 10] = [
    "http://www.w3.org/2000/01/rdf-schema#Class",
    "http://www.w3.org/2002/07/owl#Class",
    "http://www.w3.org/1999/02/22-rdf-syntax-ns#Property",
    "http://www.w3.org/2002/07/owl#ObjectProperty",
    "http://www.w3.org/2002/07/owl#DatatypeProperty",
    "http://www.w3.org/2002/07/owl#AnnotationProperty",
    "http://www.w3.org/2002/07/owl#FunctionalProperty",
    "http://www.w3.org/2002/07/owl#InverseFunctionalProperty",
    "http://www.w3.org/2002/07/owl#TransitiveProperty",
    "http://www.w3.org/2002/07/owl#SymmetricProperty",
];

/// A graph's role for `graphs.installed`: `schema` when it declares classes or properties,
/// else `data`.
fn graph_role(quads: &[Quad], graph: &str) -> &'static str {
    let declares = quads.iter().any(|quad| {
        crate::query::graph_text(&quad.graph_name) == graph
            && quad.predicate.as_str() == RDF_TYPE
            && matches!(&quad.object, Term::NamedNode(kind) if TERM_KINDS.contains(&kind.as_str()))
    });
    if declares { "schema" } else { "data" }
}

fn counts_from(quads: &[Quad]) -> PackCounts {
    let mut classes = HashSet::new();
    let mut properties = HashSet::new();
    let mut nodes: HashSet<Term> = HashSet::new();
    let mut edges = 0;
    for quad in quads {
        if is_service_graph(&quad.graph_name) {
            continue;
        }
        edges += 1;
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
        edges,
    }
}

fn is_service_graph(graph: &crate::model::GraphName) -> bool {
    matches!(
        graph,
        crate::model::GraphName::NamedNode(node)
            if matches!(
                node.as_str(),
                "urn:graph:shapes" | "urn:graph:quarantine"
            )
    )
}
