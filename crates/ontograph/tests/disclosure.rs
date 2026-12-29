// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! #50 red tests: honest disclosure of validation and policy in the install report and
//! `server/discover` (service spec §3.1, §4.4).
//!
//! What these tests lock down, and nothing more:
//! - an install whose pack carries no SHACL shapes reports **unvalidated**, in the typed
//!   discover manifest, on the `server/discover` wire, and in the install report;
//! - an install that does hold a `sh:NodeShape` is still not claimed validated: a shape triple is
//!   not a validation result, and the store is writable, so the disclosure cannot be flipped by
//!   asserting one (#44 owns the eventual validated state);
//! - the strict/lenient undeclared-predicate policy is visible in discover and enforced in query:
//!   strict refuses and names the term, lenient answers and flags it;
//! - write mode and the `as_of`/`trace`/`transform` capabilities are reported honestly on both
//!   surfaces.
//!
//! The seams these tests assume — the builder fills them in, not the writer:
//!
//! ```ignore
//! // ontograph::discover
//! pub enum Validation {
//!     /// No validation result exists, so nothing has checked the graph (§4.4).
//!     Unvalidated,
//!     /// A validation result exists; the graph was checked against SHACL shapes.
//!     ///
//!     /// Unreachable until #44 produces that result.
//!     Validated,
//! }
//! pub struct DiscoverManifest { /* … */ pub validation: Validation }
//! // Shapes are deployment data, not configuration, and presence of a shape is not a validation
//! // result: until #44 ships the engine the manifest reports `Unvalidated` whatever the store
//! // holds, including a `sh:NodeShape` asserted through the agent-writable store. The MCP wire
//! // manifest under `_meta["ontograph/manifest"]` carries the word "unvalidated" too, so a client
//! // that only reads `server/discover` is not told the graph is checked.
//!
//! // ontograph::install — the disclosure part of #64's machine-readable install report.
//! pub struct InstallReport {
//!     pub pack: ontograph::discover::PackIdentity,
//!     pub validation: Validation,
//!     pub policies: ontograph::discover::ManifestPolicies,
//!     pub capabilities: ontograph::discover::ManifestCapabilities,
//! }
//! pub fn install_report(
//!     store: &dyn ontograph::store::Store,
//!     config: &ontograph::discover::DiscoverConfig,
//! ) -> Result<InstallReport, ontograph::store::StoreError>;
//! ```
//!
//! No new `DiscoverConfig` input is introduced: adding a field would break the existing
//! `DiscoverConfig` literals in `discover.rs`, `transport.rs` and the binary, and the store
//! already holds whatever shapes the installer loaded.

use ontograph::discover::{
    DiscoverConfig, ManifestCapabilities, ManifestPolicies, PackIdentity, PolicyMode,
    UndeclaredTerms, Validation, ViolationPolicy, WritePolicy, discover,
};
use ontograph::install::install_report;
use ontograph::model::{GraphName, NamedNode, Quad};
use ontograph::pack::load_pack;
use ontograph::query::{QueryConfig, QueryErrorKind, execute, parse};
use ontograph::store::{MemoryStore, Store, TransformRequest};
use ontograph::transport;
use serde_json::Value;
use std::path::{Path, PathBuf};

const FX: &str = "https://graph-rag.example/t37/pack#";
const PREFIXES: &str = "PREFIX fx: <https://graph-rag.example/t37/pack#>\n";
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const SH_NODE_SHAPE: &str = "http://www.w3.org/ns/shacl#NodeShape";
const UNDECLARED_PREDICATE: &str = "https://graph-rag.example/t37/pack#mystery";
const PACK_DIGEST: &str = "0000000000000000000000000000000000000000000000000000000000000000";

fn fixture_pack_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/test-pack")
}

fn config(mode: PolicyMode) -> DiscoverConfig {
    DiscoverConfig {
        graph_bindings: Vec::new(),
        pack: PackIdentity {
            id: "https://graph-rag.example/t37/pack".into(),
            version: "1".into(),
            digest: format!("sha256:{PACK_DIGEST}"),
        },
        writes: WritePolicy::Disabled,
        mode,
        refusals: Vec::new(),
        validation: Validation::Unvalidated,
        violation_policy: ViolationPolicy::Fail,
    }
}

fn memory() -> MemoryStore {
    MemoryStore::open(Path::new(".")).expect("in-memory store")
}

/// An install of the fixture pack: it carries an ontology (classes and properties) and facts,
/// but no SHACL shapes at all.
fn installed_store() -> MemoryStore {
    let store = memory();
    load_pack(&fixture_pack_dir(), &store).expect("the #37 fixture pack loads");
    store
}

fn commit(store: &MemoryStore, add: &[Quad], transform_id: &str) {
    let expected_head = store.commit_version().expect("head version");
    store
        .commit_transform(&TransformRequest {
            add,
            retract: &[],
            expected_head: Some(expected_head),
            transform_id,
        })
        .expect("test data commits");
}

fn quad(subject: &str, predicate: &str, object: &str) -> Quad {
    Quad::new(
        NamedNode::new(subject).expect("absolute subject IRI"),
        NamedNode::new(predicate).expect("absolute predicate IRI"),
        NamedNode::new(object).expect("absolute object IRI"),
        GraphName::DefaultGraph,
    )
}

/// The same install plus one SHACL node shape. It is still `Unvalidated`: a shape triple is not a
/// validation result (#44), so this install and `installed_store()` disclose the same state.
fn installed_store_with_a_shape() -> MemoryStore {
    let store = installed_store();
    let shape = quad(&format!("{FX}StoryShape"), RDF_TYPE, SH_NODE_SHAPE);
    commit(&store, &[shape], "install-shapes");
    store
}

/// One data quad the pack does not declare, so the undeclared-predicate policy applies to it.
fn store_with_undeclared_predicate() -> MemoryStore {
    let store = installed_store();
    let fact = quad(
        &format!("{FX}story-1"),
        UNDECLARED_PREDICATE,
        &format!("{FX}untyped-object"),
    );
    commit(&store, &[fact], "undeclared-predicate");
    store
}

fn discover_request() -> &'static str {
    "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"server/discover\"}\n"
}

// ---------------------------------------------------------------------------
// AC 1 and 4: a no-shapes install is unvalidated, on every surface, and never
// presented as validated.
// ---------------------------------------------------------------------------

#[test]
fn no_shapes_install_is_unvalidated_in_discover() {
    let result = discover(&installed_store(), &config(PolicyMode::Strict))
        .expect("an installed graph discovers");

    assert_eq!(
        result.manifest.validation,
        Validation::Unvalidated,
        "the fixture install carries an ontology and facts but no SHACL shapes; \
         discovered policies must not imply the graph was checked"
    );
    assert!(
        result.manifest.counts.classes > 0 && result.manifest.counts.edges > 0,
        "the install is non-empty, so 'unvalidated' means no validation result, not an empty store"
    );
}

#[test]
fn an_installed_shape_is_not_claimed_validated() {
    let store = installed_store_with_a_shape();
    let installed = config(PolicyMode::Strict);

    let shape = quad(&format!("{FX}StoryShape"), RDF_TYPE, SH_NODE_SHAPE);
    assert!(
        store
            .snapshot()
            .expect("a snapshot")
            .contains(&shape)
            .expect("the snapshot answers"),
        "the shape-carrying store must actually hold its sh:NodeShape quad"
    );

    let discovered = discover(&store, &installed).expect("an installed graph discovers");
    let report = install_report(&store, &installed).expect("an install report is produced");

    assert_eq!(
        discovered.manifest.validation,
        Validation::Unvalidated,
        "a bare sh:NodeShape quad is not a validation result (#44), so discover must not claim \
         the graph was checked"
    );
    assert_eq!(
        report.validation,
        Validation::Unvalidated,
        "the install report must not claim validation from the presence of a shape triple"
    );

    let mut output = Vec::new();
    transport::serve(
        &store,
        &installed,
        discover_request().as_bytes(),
        &mut output,
    )
    .expect("the server answers one discover frame");
    let reply: Value = serde_json::from_slice(&output).expect("the reply is one JSON document");
    let manifest = &reply["result"]["_meta"]["ontograph/manifest"];
    let wire = manifest.to_string().to_lowercase();
    assert!(
        wire.contains("unvalidated"),
        "the wire manifest must say the graph is unvalidated: {manifest}"
    );
    assert!(
        !wire.contains("\"validated\":true") && !wire.contains("\"validated\": true"),
        "the wire manifest must not claim validation on a shape triple alone: {manifest}"
    );
}

#[test]
fn server_discover_says_unvalidated_over_the_wire() {
    let mut output = Vec::new();
    transport::serve(
        &installed_store(),
        &config(PolicyMode::Strict),
        discover_request().as_bytes(),
        &mut output,
    )
    .expect("the server answers one discover frame");

    let reply: Value = serde_json::from_slice(&output).expect("the reply is one JSON document");
    let manifest = &reply["result"]["_meta"]["ontograph/manifest"];
    let wire = manifest.to_string().to_lowercase();
    assert!(
        wire.contains("unvalidated"),
        "a client that only reads server/discover must be told the graph is unvalidated: {manifest}"
    );
    assert!(
        !wire.contains("\"validated\":true") && !wire.contains("\"validated\": true"),
        "the wire form must not claim validation for a shape-less install: {manifest}"
    );
}

#[test]
fn no_shapes_install_is_unvalidated_in_the_install_report() {
    let store = installed_store();
    let installed = config(PolicyMode::Strict);
    let report = install_report(&store, &installed).expect("an install report is produced");
    let discovered = discover(&store, &installed).expect("discover succeeds");

    assert_eq!(
        report.validation,
        Validation::Unvalidated,
        "the machine-readable install report must say the install runs unvalidated"
    );
    assert_eq!(
        report.validation, discovered.manifest.validation,
        "the install report and server/discover must not contradict each other"
    );
    assert_eq!(report.pack, installed.pack);
}

// ---------------------------------------------------------------------------
// AC 3: write mode and capability disclosure are honest on both surfaces.
// ---------------------------------------------------------------------------

#[test]
fn install_report_reports_write_mode_and_capabilities_honestly() {
    let store = installed_store();

    let read_only = config(PolicyMode::Strict);
    let report = install_report(&store, &read_only).expect("an install report is produced");
    assert_eq!(report.policies.writes, WritePolicy::Disabled);
    assert_eq!(
        report.policies,
        ManifestPolicies {
            mode: PolicyMode::Strict,
            writes: WritePolicy::Disabled,
            undeclared_terms: UndeclaredTerms::Refused,
            violation_policy: ViolationPolicy::Fail,
        },
        "the install report carries the deployment's policy, including write mode"
    );
    assert_eq!(
        report.capabilities,
        ManifestCapabilities {
            as_of: true,
            trace: true,
            transform: false,
            schema: true,
        },
        "as_of and trace are served read-only, and transform is advertised only with writes on"
    );

    let writable = DiscoverConfig {
        graph_bindings: Vec::new(),
        writes: WritePolicy::Enabled,
        ..config(PolicyMode::Strict)
    };
    let report = install_report(&store, &writable).expect("an install report is produced");
    let discovered = discover(&store, &writable).expect("discover succeeds");
    assert_eq!(report.policies.writes, WritePolicy::Enabled);
    assert!(
        report.capabilities.transform,
        "writes enabled means transform is advertised"
    );
    assert_eq!(
        report.capabilities, discovered.manifest.capabilities,
        "the install report and server/discover agree on as_of/trace/transform"
    );
    assert_eq!(report.policies, discovered.manifest.policies);
}

// ---------------------------------------------------------------------------
// AC 2: strict/lenient is visible in discover and enforced in query.
// ---------------------------------------------------------------------------

#[test]
fn strict_undeclared_predicate_policy_is_visible_in_discover_and_enforced_in_query() {
    let store = store_with_undeclared_predicate();
    let strict = config(PolicyMode::Strict);

    let discovered = discover(&store, &strict).expect("discover succeeds");
    assert_eq!(discovered.manifest.policies.mode, PolicyMode::Strict);
    assert_eq!(
        discovered.manifest.policies.undeclared_terms,
        UndeclaredTerms::Refused,
        "strict mode is advertised as refusing an undeclared predicate"
    );

    let sparql = format!("{PREFIXES}SELECT ?o WHERE {{ fx:story-1 fx:mystery ?o }}");
    let query = parse(&sparql).expect("the query is inside the bounded subset");
    let error = execute(
        &store,
        &query,
        &QueryConfig {
            mode: PolicyMode::Strict,
        },
    )
    .expect_err("strict mode must refuse the undeclared predicate the manifest advertises");
    assert_eq!(error.kind(), QueryErrorKind::UndeclaredTerm);
    assert!(
        error.to_string().contains(UNDECLARED_PREDICATE),
        "the refusal names the undeclared predicate: {error}"
    );
}

#[test]
fn lenient_undeclared_predicate_policy_is_visible_in_discover_and_flags_in_query() {
    let store = store_with_undeclared_predicate();
    let lenient = config(PolicyMode::Lenient);

    let discovered = discover(&store, &lenient).expect("discover succeeds");
    assert_eq!(discovered.manifest.policies.mode, PolicyMode::Lenient);
    assert_eq!(
        discovered.manifest.policies.undeclared_terms,
        UndeclaredTerms::Flagged,
        "lenient mode is advertised as answering and flagging an undeclared predicate"
    );

    let sparql = format!("{PREFIXES}SELECT ?o WHERE {{ fx:story-1 fx:mystery ?o }}");
    let query = parse(&sparql).expect("the query is inside the bounded subset");
    let result = execute(
        &store,
        &query,
        &QueryConfig {
            mode: PolicyMode::Lenient,
        },
    )
    .expect("lenient mode answers instead of refusing");
    assert!(
        !result.rows.is_empty(),
        "lenient mode must not refuse the advertised predicate: {result:?}"
    );
    assert_eq!(
        result.undeclared_terms,
        vec![UNDECLARED_PREDICATE.to_owned()],
        "the answered row is flagged with exactly the undeclared predicate it used"
    );
}
