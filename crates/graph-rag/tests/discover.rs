//! `server/discover` result tests (ticket #40; rules from service spec §3.1 and the #15 spike).
//!
//! The contract under test is the typed discover payload, not its JSON-RPC framing (ticket #39).
//! The server must populate every MUST field itself: the #15 spike showed the client SDK silently
//! defaults a missing `ttlMs`/`cacheScope`/`resultType`, so a payload that leans on the client
//! looks connected but is not conformant.
//!
//! Pack identity is supplied by the deployment (the pack loader is ticket #41); counts come from
//! the graph at call time, so an empty store still yields a valid discover result.

use graph_rag::discover::{
    CacheScope, DiscoverConfig, MANIFEST_KEY, ManifestCapabilities, PackCounts, PackIdentity,
    PolicyMode, ResultType, SUPPORTED_VERSIONS, UndeclaredTerms, WritePolicy, discover,
};
use graph_rag::model::{GraphName, NamedNode, Quad};
use graph_rag::response::PAGE_CAP_BYTES;
use graph_rag::store::{MemoryStore, Store, TransformRequest};
use std::path::Path;

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
/// Service spec §3.4 validated baseline: state handles expire after 900 s.
const STATE_HANDLE_TTL_SECONDS: u64 = 900;

fn sample_config() -> DiscoverConfig {
    DiscoverConfig {
        pack: PackIdentity {
            id: "https://example.org/payments".into(),
            version: "v1".into(),
            digest: "sha256:6f3a1c".into(),
        },
        writes: WritePolicy::Disabled,
        mode: PolicyMode::Strict,
    }
}

fn quad(subject: &str, predicate: &str, object: &str) -> Quad {
    Quad::new(
        NamedNode::new(subject).unwrap(),
        NamedNode::new(predicate).unwrap(),
        NamedNode::new(object).unwrap(),
        GraphName::DefaultGraph,
    )
}

fn open_store() -> MemoryStore {
    MemoryStore::open(Path::new(".")).expect("memory store opens")
}

fn seeded_store() -> MemoryStore {
    let store = open_store();
    let quads = [
        quad("urn:ex:alice", RDF_TYPE, "urn:ex:Person"),
        quad("urn:ex:alice", "urn:ex:knows", "urn:ex:bob"),
        quad("urn:ex:bob", "urn:ex:knows", "urn:ex:carol"),
    ];
    store
        .commit_transform(&TransformRequest {
            add: &quads,
            retract: &[],
            expected_head: Some(0),
            transform_id: "t1",
        })
        .expect("seed three quads");
    store
}

#[test]
fn every_discover_must_field_is_present() {
    let result = discover(&open_store(), &sample_config()).expect("discover succeeds");

    assert_eq!(
        result.supported_versions,
        SUPPORTED_VERSIONS
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>(),
        "supportedVersions is mandatory and lists only 2026-07-28"
    );
    assert!(
        result.capabilities.tools,
        "the tools capability is declared"
    );
    assert!(
        !result.instructions.is_empty(),
        "instructions are populated"
    );
    assert!(
        !result.manifest.tools.is_empty(),
        "_meta[graph-rag/manifest] is populated, not left to the client"
    );
}

#[test]
fn must_fields_are_explicit_not_left_to_sdk_defaults() {
    let result = discover(&open_store(), &sample_config()).expect("discover succeeds");

    assert!(
        result.ttl_ms > 0,
        "the spike's SDK defaulted a missing ttlMs to 0; the server must send a real freshness window"
    );
    assert_eq!(
        result.cache_scope,
        CacheScope::Public,
        "cacheScope is sent explicitly"
    );
    assert_eq!(
        result.result_type,
        ResultType::Complete,
        "resultType is sent explicitly"
    );
}

#[test]
fn supported_versions_are_pinned_to_the_2026_07_28_revision() {
    assert_eq!(SUPPORTED_VERSIONS, &["2026-07-28"]);

    let result = discover(&open_store(), &sample_config()).expect("discover succeeds");
    assert_eq!(result.supported_versions, vec!["2026-07-28".to_string()]);
}

#[test]
fn manifest_is_published_under_the_meta_key() {
    assert_eq!(MANIFEST_KEY, "graph-rag/manifest");
}

#[test]
fn manifest_reports_pack_identity() {
    let config = sample_config();
    let result = discover(&open_store(), &config).expect("discover succeeds");

    assert_eq!(result.manifest.pack, config.pack);
    assert_eq!(result.manifest.pack.id, "https://example.org/payments");
    assert_eq!(result.manifest.pack.version, "v1");
    assert_eq!(result.manifest.pack.digest, "sha256:6f3a1c");
}

#[test]
fn manifest_reports_counts_from_the_graph() {
    let result = discover(&seeded_store(), &sample_config()).expect("discover succeeds");

    let counts = &result.manifest.counts;
    assert_eq!(counts.classes, 1, "one rdf:type object declares one class");
    assert_eq!(
        counts.properties, 2,
        "rdf:type and ex:knows are the predicates"
    );
    assert_eq!(
        counts.nodes, 4,
        "alice, Person, bob and carol are the nodes"
    );
    assert_eq!(counts.edges, 3, "the graph holds three edges");
}

#[test]
fn manifest_lists_all_eight_tools_with_semantics() {
    let result = discover(&open_store(), &sample_config()).expect("discover succeeds");

    let names: Vec<&str> = result.manifest.tools.iter().map(|tool| tool.name).collect();
    assert_eq!(names.len(), 8, "service spec §3.2: eight tools");
    for expected in [
        "ask",
        "query",
        "describe",
        "trace",
        "explain",
        "as_of",
        "validate",
        "transform",
    ] {
        assert!(
            names.contains(&expected),
            "the tool list is missing {expected}: {names:?}"
        );
    }
    assert!(
        !names.contains(&"update"),
        "there is no Update tool (service spec §3.2)"
    );

    let semantics: Vec<&str> = result
        .manifest
        .tools
        .iter()
        .map(|tool| tool.semantics)
        .collect();
    for (name, semantics) in names.iter().zip(&semantics) {
        assert!(
            !semantics.trim().is_empty(),
            "{name} ships a one-line semantic description"
        );
    }
}

#[test]
fn manifest_limits_match_the_service_baseline() {
    let result = discover(&open_store(), &sample_config()).expect("discover succeeds");

    assert_eq!(result.manifest.limits.max_page_bytes, PAGE_CAP_BYTES);
    assert_eq!(
        result.manifest.limits.state_handle_ttl_seconds, STATE_HANDLE_TTL_SECONDS,
        "the spike's validated state-handle TTL is 900 s"
    );
}

#[test]
fn manifest_policies_follow_the_deployment_configuration() {
    let strict = discover(&open_store(), &sample_config()).expect("discover succeeds");
    assert_eq!(strict.manifest.policies.mode, PolicyMode::Strict);
    assert_eq!(strict.manifest.policies.writes, WritePolicy::Disabled);
    assert_eq!(
        strict.manifest.policies.undeclared_terms,
        UndeclaredTerms::Refused,
        "strict refuses an undeclared term and names it"
    );

    let lenient = DiscoverConfig {
        writes: WritePolicy::Enabled,
        mode: PolicyMode::Lenient,
        ..sample_config()
    };
    let lenient = discover(&open_store(), &lenient).expect("discover succeeds");
    assert_eq!(lenient.manifest.policies.mode, PolicyMode::Lenient);
    assert_eq!(lenient.manifest.policies.writes, WritePolicy::Enabled);
    assert_eq!(
        lenient.manifest.policies.undeclared_terms,
        UndeclaredTerms::Flagged,
        "lenient answers but flags the undeclared term"
    );
}

#[test]
fn manifest_capabilities_follow_the_served_tools() {
    let disabled = discover(&open_store(), &sample_config()).expect("discover succeeds");
    assert_eq!(
        disabled.manifest.capabilities,
        ManifestCapabilities {
            as_of: true,
            trace: true,
            transform: false,
        },
        "writes are off by default, so transform is not advertised as available"
    );

    let writes_on = DiscoverConfig {
        writes: WritePolicy::Enabled,
        ..sample_config()
    };
    let enabled = discover(&open_store(), &writes_on).expect("discover succeeds");
    assert!(
        enabled.manifest.capabilities.transform,
        "transform is advertised only when writes are enabled"
    );
}

#[test]
fn instructions_state_two_step_schema_guidance() {
    let result = discover(&open_store(), &sample_config()).expect("discover succeeds");
    let instructions = result.instructions.to_lowercase();

    assert!(
        instructions.contains("two-step"),
        "instructions name schema use as two steps: {}",
        result.instructions
    );
    assert!(
        instructions.contains("describe"),
        "the second step is a describe call on one class or predicate: {}",
        result.instructions
    );
}

#[test]
fn instructions_carry_the_completeness_marker() {
    let result = discover(&open_store(), &sample_config()).expect("discover succeeds");

    assert!(
        result.instructions.to_lowercase().contains("complete"),
        "instructions tell the agent to read the completeness marker: {}",
        result.instructions
    );
}

#[test]
fn instructions_rule_out_update_and_sessions() {
    let result = discover(&open_store(), &sample_config()).expect("discover succeeds");
    let instructions = result.instructions.to_lowercase();

    assert!(
        instructions.contains("no sparql update") || instructions.contains("no update"),
        "instructions state that SPARQL Update is not available: {}",
        result.instructions
    );
    assert!(
        instructions.contains("no session"),
        "instructions state that the server keeps no sessions: {}",
        result.instructions
    );
}

#[test]
fn empty_store_still_returns_a_valid_discover_result() {
    let result = discover(&open_store(), &sample_config()).expect("an empty store still discovers");

    assert_eq!(result.manifest.counts, PackCounts::default());
    assert_eq!(result.manifest.counts.classes, 0);
    assert_eq!(result.manifest.counts.properties, 0);
    assert_eq!(result.manifest.counts.nodes, 0);
    assert_eq!(result.manifest.counts.edges, 0);
    assert_eq!(result.manifest.pack, sample_config().pack);
    assert_eq!(result.manifest.tools.len(), 8);
    assert!(
        !result.instructions.is_empty(),
        "guidance does not depend on graph contents"
    );
    assert_eq!(result.supported_versions, vec!["2026-07-28".to_string()]);
    assert!(result.ttl_ms > 0);
}
