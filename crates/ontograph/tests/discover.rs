// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! `server/discover` result tests (ticket #40; rules from service spec §3.1 and the #15 spike).
//!
//! The contract under test is the typed discover payload, not its JSON-RPC framing (ticket #39).
//! The server must populate every MUST field itself: the #15 spike showed the client SDK silently
//! defaults a missing `ttlMs`/`cacheScope`/`resultType`, so a payload that leans on the client
//! looks connected but is not conformant.
//!
//! Pack identity is derived at call time (#76: the #66 binding is the digest authority, the
//! install sidecar supplies `id`/`version`, and `unconfigured`/`mismatch` are explicit states);
//! counts come from the graph at call time, so an empty store still yields a valid discover
//! result.

use ontograph::discover::{
    CacheScope, DiscoverConfig, DiscoverManifest, MANIFEST_KEY, ManifestCapabilities, PackCounts,
    PackIdentity, PolicyMode, ResultType, SUPPORTED_VERSIONS, UndeclaredTerms, Validation,
    ViolationPolicy, WritePolicy, discover,
};
use ontograph::model::{GraphName, NamedNode, Quad};
use ontograph::response::PAGE_CAP_BYTES;
use ontograph::store::{MemoryStore, Store, TransformRequest};
use ontograph::transport::StdioClient;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
/// Service spec §3.4 validated baseline: state handles expire after 900 s.
const STATE_HANDLE_TTL_SECONDS: u64 = 900;

fn sample_config() -> DiscoverConfig {
    DiscoverConfig {
        graph_bindings: Vec::new(),
        pack: PackIdentity {
            id: "https://example.org/payments".into(),
            version: "v1".into(),
            digest: "sha256:6f3a1c".into(),
        },
        writes: WritePolicy::Disabled,
        mode: PolicyMode::Strict,
        refusals: Vec::new(),
        validation: Validation::Unvalidated,
        violation_policy: ViolationPolicy::Fail,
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

/// The tools the server actually serves (settled 2026-12-13 on #76, extended by #55): `discover`
/// advertises only what the registry serves. `ask`/`validate` join the list with their slices.
const SERVED_TOOLS: [&str; 7] = [
    "query",
    "as_of",
    "describe",
    "trace",
    "explain",
    "transform",
    "schema",
];

fn assert_manifest_advertises_served_tools(manifest: &DiscoverManifest) {
    let tools = &manifest.tools;
    let names: Vec<&str> = tools.iter().map(|tool| tool.name).collect();

    let advertised: BTreeSet<&str> = names.iter().copied().collect();
    let served: BTreeSet<&str> = SERVED_TOOLS.into_iter().collect();
    assert_eq!(
        advertised, served,
        "the manifest lists exactly the served tools (settled 2026-12-13): {names:?}"
    );

    for tool in tools {
        assert!(
            !tool.semantics.trim().is_empty(),
            "{} ships a one-line semantic description",
            tool.name
        );
    }

    for unserved in ["ask", "validate"] {
        assert!(
            !names.contains(&unserved),
            "{unserved} is not served yet, so the manifest must not advertise it: {names:?}"
        );
    }
    assert!(
        !names.contains(&"update"),
        "there is no Update tool (service spec §3.2)"
    );
    assert!(
        manifest.capabilities.as_of,
        "capabilities.as_of is true now that `as_of` is advertised and served (#55)"
    );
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
        "_meta[ontograph/manifest] is populated, not left to the client"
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
    assert_eq!(MANIFEST_KEY, "ontograph/manifest");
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
fn manifest_lists_the_served_tools_with_semantics() {
    let result = discover(&open_store(), &sample_config()).expect("discover succeeds");

    assert_manifest_advertises_served_tools(&result.manifest);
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
        graph_bindings: Vec::new(),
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
            schema: true,
        },
        "a capability is true only while its tool is advertised and served: as_of and trace are \
         served, and transform is unavailable while writes are off"
    );

    let writes_on = DiscoverConfig {
        graph_bindings: Vec::new(),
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
    assert_manifest_advertises_served_tools(&result.manifest);
    assert!(
        !result.instructions.is_empty(),
        "guidance does not depend on graph contents"
    );
    assert_eq!(result.supported_versions, vec!["2026-07-28".to_string()]);
    assert!(result.ttl_ms > 0);
}

// ===========================================================================
// #76: what the manifest advertises is what the server serves.
//
// The settled reconciliation (map comment, 2026-12-13) reads §3.1's "eight-tool list" as the
// *served-tool* list: the eight-tool taxonomy stays the product target, and each slice adds its
// tool once it can answer. These tests are process-level: `ontograph install <store> <pack>` and
// `ontograph <store>` over stdio, as `tests/install.rs` drives them.
// ===========================================================================

const FX: &str = "https://graph-rag.example/t37/pack#";
/// The fixture's actual graph shape after the loader commits its pack binding: 7 distinct
/// rdf:type objects, 15 predicates, 34 nodes, 37 stored quads (the load activity's
/// `urn:tg:headVersion` is one quad of the binding, #56). Pinned here so counts cannot regress to
/// a constant that agrees with itself.
const FIXTURE_COUNTS: [u64; 4] = [7, 15, 34, 37];

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("ontograph-t76-{name}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fixture_pack() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/test-pack")
}

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_ontograph")
}

fn run(args: Vec<OsString>) -> Output {
    Command::new(binary())
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("ontograph runs")
}

fn install(store: &Path, pack: &Path) -> Output {
    let output = run(vec![
        "install".into(),
        store.as_os_str().to_owned(),
        pack.as_os_str().to_owned(),
    ]);
    assert!(
        output.status.success(),
        "ontograph install exited {:?}\nstdout: {}\nstderr: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    output
}

fn spawn_server(store: &Path) -> StdioClient {
    let mut command = Command::new(binary());
    command.arg(store);
    StdioClient::spawn(&mut command).expect("ontograph <store-dir> starts a stdio server")
}

fn discover_manifest(client: &mut StdioClient) -> Value {
    let discovered = client
        .discover()
        .unwrap_or_else(|error| panic!("server/discover over stdio: {error:?}"));
    discovered["_meta"][MANIFEST_KEY].clone()
}

fn installed_manifest(temp: &TempDir, name: &str) -> (Value, PathBuf) {
    let store = temp.path().join(name);
    install(&store, &fixture_pack());
    let mut client = spawn_server(&store);
    (discover_manifest(&mut client), store)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

fn digest_hex(value: &Value) -> String {
    value
        .as_str()
        .unwrap_or_else(|| panic!("digest is not a string: {value}"))
        .trim_start_matches("sha256:")
        .to_owned()
}

fn tool_names(manifest: &Value) -> Vec<String> {
    manifest["tools"]
        .as_array()
        .unwrap_or_else(|| panic!("manifest has no tool list: {manifest}"))
        .iter()
        .map(|tool| {
            tool["name"]
                .as_str()
                .unwrap_or_else(|| panic!("tool entry has no name: {tool}"))
                .to_owned()
        })
        .collect()
}

// ---------------------------------------------------------------------------
// #76.1: every advertised tool answers `tools/call`
// ---------------------------------------------------------------------------

/// A minimal plausible argument per tool. Only `query`/`describe`/`trace`/`explain`/`transform`
/// shapes are pinned by earlier slices; `ask`/`validate` field shapes are not settled,
/// and the criterion tested here is narrower: `-32602` is reserved for an unknown tool name, so
/// an argument fault (`-32603`) or a refusal still proves the tool is served.
fn minimal_arguments(tool: &str) -> Value {
    match tool {
        "query" => json!({
            "sparql": format!("PREFIX fx: <{FX}>\nSELECT ?s WHERE {{ ?s a fx:Story }}")
        }),
        "describe" => json!({"iri": format!("{FX}Story")}),
        "trace" => json!({"from": format!("{FX}story-1")}),
        "explain" => json!({"iri": format!("{FX}story-1")}),
        "transform" => json!({
            "actor": "urn:actor:probe",
            "client_id": "urn:client:probe",
            "policy": "fail",
            "at": "2026-12-13T00:00:00.000Z",
            "valid_from": "2026-12-13T00:00:00.000Z",
            "assert": [],
            "retract": [],
            "reinstate": [],
        }),
        "ask" => json!({"question": "Which requirements does story-1 satisfy?"}),
        "as_of" => json!({"at": "2026-12-13T00:00:00.000Z"}),
        // Supplied-data shape is unpinned: an empty selection is the smallest probe.
        "validate" => json!({"data": []}),
        _other => json!({}),
    }
}

const INVALID_PARAMS: i64 = -32602;

#[test]
fn every_advertised_tool_answers() {
    let temp = TempDir::new("advertised-tools");
    let store = temp.path().join("store");
    install(&store, &fixture_pack());

    let mut client = spawn_server(&store);
    let manifest = discover_manifest(&mut client);
    let names = tool_names(&manifest);
    assert!(
        !names.is_empty(),
        "the manifest must advertise the tools the server serves: {manifest}"
    );

    let mut unserved = Vec::new();
    for name in &names {
        let reply = client
            .request(
                "tools/call",
                json!({"name": name, "arguments": minimal_arguments(name)}),
            )
            .unwrap_or_else(|error| panic!("tools/call {name} over stdio: {error:?}"));
        if let Some(error) = reply.error
            && error.code == INVALID_PARAMS
            && error.message.to_ascii_lowercase().contains("unknown tool")
        {
            unserved.push(name.clone());
        }
    }

    assert!(
        unserved.is_empty(),
        "the manifest advertises tools the server does not serve: {unserved:?}. \
         The manifest must list the served-tool set only (settled 2026-12-13), so either \
         register these tools or stop advertising them: advertised {names:?}"
    );
}

// ---------------------------------------------------------------------------
// #76.2: an installed pack's real identity, not the deployment placeholder
// ---------------------------------------------------------------------------

#[test]
fn a_loaded_pack_reports_its_real_identity() {
    let temp = TempDir::new("pack-identity");
    let manifest_bytes = fs::read(fixture_pack().join("manifest.json")).expect("fixture manifest");
    let fixture: Value = serde_json::from_slice(&manifest_bytes).expect("fixture manifest JSON");
    let expected_id = fixture["pack"].as_str().expect("fixture pack id");
    let expected_version = fixture["packVersion"]
        .as_str()
        .expect("fixture pack version");
    let expected_digest = sha256_hex(&manifest_bytes);

    let (manifest, _store) = installed_manifest(&temp, "store");
    let pack = &manifest["pack"];

    assert_eq!(
        pack["id"].as_str(),
        Some(expected_id),
        "discover reports the installed pack's real id, not a placeholder: {manifest}"
    );
    assert_eq!(
        pack["version"].as_str(),
        Some(expected_version),
        "discover reports the installed pack's real version, not a placeholder: {manifest}"
    );
    assert_eq!(
        digest_hex(&pack["digest"]),
        expected_digest,
        "the digest is sha256 of the pack manifest bytes (#41), not a constant: {manifest}"
    );
    assert_ne!(
        pack["id"], "urn:ontograph:store",
        "no placeholder id: {manifest}"
    );
    assert_ne!(pack["version"], "0", "no placeholder version: {manifest}");
    assert_ne!(
        pack["digest"], "sha256:unconfigured",
        "no placeholder digest: {manifest}"
    );
}

// ---------------------------------------------------------------------------
// #76.3: an empty store says it is unconfigured
// ---------------------------------------------------------------------------

/// Field shape for `unconfigured` is not pinned by #76, so accept any explicit signal:
/// no `pack` object (or `pack: null`), a `configured: false` flag, or an `unconfigured`
/// marker in `pack.status`/`pack.digest`.
fn unconfigured_signal(manifest: &Value) -> bool {
    let pack = &manifest["pack"];
    if pack.is_null() {
        return true;
    }
    let marked = |value: &Value, field: &str| {
        value[field]
            .as_str()
            .is_some_and(|text| text.to_ascii_lowercase().contains("unconfigured"))
    };
    manifest["configured"] == Value::Bool(false)
        || pack["configured"] == Value::Bool(false)
        || marked(manifest, "status")
        || marked(pack, "status")
        || marked(pack, "digest")
}

#[test]
fn an_empty_store_says_it_is_unconfigured() {
    let temp = TempDir::new("empty-store");

    let empty_store = temp.path().join("empty");
    let mut client = spawn_server(&empty_store);
    let empty = discover_manifest(&mut client);
    drop(client);

    let (loaded, _store) = installed_manifest(&temp, "loaded");

    assert!(
        unconfigured_signal(&empty),
        "an empty store must say it is unconfigured explicitly (no pack object, `configured: false`, \
         or an `unconfigured` marker): {empty}"
    );
    assert_ne!(
        empty["pack"], loaded["pack"],
        "an empty store must be distinguishable from a loaded pack: empty {empty} / loaded {loaded}"
    );

    // No fake identity: anything the empty store does send as id/version/digest must itself be
    // null or marked unconfigured. `urn:ontograph:store` / `0` are still identity claims.
    let pack = &empty["pack"];
    for field in ["id", "version", "digest"] {
        let value = &pack[field];
        if value.is_null() {
            continue;
        }
        let text = value
            .as_str()
            .unwrap_or_else(|| panic!("pack.{field} must be a string or null: {value}"));
        assert!(
            text.to_ascii_lowercase().contains("unconfigured") || text.is_empty(),
            "an empty store claims a fake pack {field} {value} instead of saying it is \
             unconfigured: {empty}"
        );
    }
}

// ---------------------------------------------------------------------------
// #76.4 (guard): the rest of the manifest still describes the store
// ---------------------------------------------------------------------------

#[test]
fn manifest_fields_still_match_the_store() {
    let temp = TempDir::new("manifest-fields");
    let (loaded, _store) = installed_manifest(&temp, "loaded");

    let counts = &loaded["counts"];
    let fields = ["classes", "properties", "nodes", "edges"];
    for (field, expected) in fields.iter().zip(FIXTURE_COUNTS) {
        assert_eq!(
            counts[*field].as_u64(),
            Some(expected),
            "`counts.{field}` is the fixture pack's actual count after install, \
             not a constant: {loaded}"
        );
    }

    assert_eq!(
        loaded["limits"]["max_page_bytes"].as_u64(),
        Some(PAGE_CAP_BYTES as u64),
        "the page cap is the service baseline: {loaded}"
    );
    assert_eq!(
        loaded["limits"]["state_handle_ttl_seconds"].as_u64(),
        Some(STATE_HANDLE_TTL_SECONDS),
        "the state-handle TTL is the validated baseline: {loaded}"
    );
    assert_eq!(
        loaded["policies"]["mode"], "strict",
        "the server publishes its strict deployment policy: {loaded}"
    );
    assert_eq!(
        loaded["policies"]["writes"], "disabled",
        "the server publishes read-only-by-default: {loaded}"
    );
    assert_eq!(
        loaded["policies"]["undeclared_terms"], "refused",
        "strict refuses undeclared terms: {loaded}"
    );

    // Capabilities cannot advertise a tool the manifest does not also advertise; transform is
    // the existing exception because it is served but unavailable while writes are disabled.
    let names = tool_names(&loaded);
    let capabilities = &loaded["capabilities"];
    for capability in ["as_of", "trace"] {
        if capabilities[capability] == Value::Bool(true) {
            assert!(
                names.iter().any(|name| name == capability),
                "`capabilities.{capability}` is true but the manifest does not advertise that \
                 tool: {loaded}"
            );
        }
    }
    assert_eq!(
        capabilities["transform"],
        Value::Bool(false),
        "writes are disabled, so transform is not available: {loaded}"
    );

    // The same server on a fresh directory: every count is zero and differs from the pack.
    let mut client = spawn_server(&temp.path().join("empty"));
    let empty = discover_manifest(&mut client);
    for field in fields {
        assert_eq!(
            empty["counts"][field].as_u64(),
            Some(0),
            "an empty store has no `{field}`: {empty}"
        );
        assert_ne!(
            empty["counts"][field], loaded["counts"][field],
            "counts cannot be a constant that contradicts the store: empty {empty} / loaded {loaded}"
        );
    }
}

// ---------------------------------------------------------------------------
// #76 review: the #66 binding is the digest authority, not the install sidecar
// ---------------------------------------------------------------------------
//
// Settled on #76: the sidecar supplies id/version/refusals, but the `urn:graph:pack:<hex>`
// binding is the digest authority. On disagreement, refuse rather than choosing either value.

/// A removed sidecar must not demote a bound, populated store to `sha256:unconfigured`: the
/// digest still comes from the #66 binding. id/version are the sidecar's half of the identity,
/// so they may be unconfigured here, but they may not name a different pack than the one bound.
#[test]
fn a_missing_sidecar_still_reports_the_binding_digest() {
    let temp = TempDir::new("missing-sidecar");
    let store = temp.path().join("store");
    install(&store, &fixture_pack());

    let manifest_bytes = fs::read(fixture_pack().join("manifest.json")).expect("fixture manifest");
    let fixture: Value = serde_json::from_slice(&manifest_bytes).expect("fixture manifest JSON");
    let binding_digest = sha256_hex(&manifest_bytes);
    let expected_id = fixture["pack"].as_str().expect("fixture pack id");
    let expected_version = fixture["packVersion"]
        .as_str()
        .expect("fixture pack version");

    fs::remove_file(store.join("pack.json")).expect("the sidecar is removable");

    let mut client = spawn_server(&store);
    let manifest = discover_manifest(&mut client);
    let pack = &manifest["pack"];

    assert_eq!(
        digest_hex(&pack["digest"]),
        binding_digest,
        "a bound store's digest comes from the #66 binding, not the sidecar: {manifest}"
    );
    assert_ne!(
        pack["digest"], "sha256:unconfigured",
        "a bound, populated store must not claim to be unbound: {manifest}"
    );

    let counts = &manifest["counts"];
    for (field, expected) in ["classes", "properties", "nodes", "edges"]
        .iter()
        .zip(FIXTURE_COUNTS)
    {
        assert_eq!(
            counts[*field].as_u64(),
            Some(expected),
            "the graph is still the installed fixture, so `counts.{field}` is real: {manifest}"
        );
    }

    // id/version may be unconfigured without the sidecar, but must not assert a false pack.
    for (field, expected) in [("id", expected_id), ("version", expected_version)] {
        let value = &pack[field];
        if value.is_null() {
            continue;
        }
        let text = value
            .as_str()
            .unwrap_or_else(|| panic!("pack.{field} must be a string or null: {value}"));
        assert!(
            text.is_empty()
                || text.to_ascii_lowercase().contains("unconfigured")
                || text == expected,
            "a missing sidecar must not invent a `{field}` ({value}) for the bound pack \
             {expected_id} {expected_version}: {manifest}"
        );
    }
}

/// On a sidecar/binding disagreement the server refuses rather than publishing either value as
/// truth. Tolerated shapes: (a) a JSON-RPC error whose message names both digests, because the
/// protocol has no typed discover refusal; (b) a discover result carrying an explicit mismatch
/// marker, because the ticket allows a documented mismatch state. Not tolerated: a normal
/// manifest that silently publishes the tampered sidecar digest as the pack identity.
#[test]
fn a_sidecar_digest_that_disagrees_with_the_binding_is_refused() {
    let temp = TempDir::new("tampered-sidecar");
    let store = temp.path().join("store");
    install(&store, &fixture_pack());

    let manifest_bytes = fs::read(fixture_pack().join("manifest.json")).expect("fixture manifest");
    let binding_digest = sha256_hex(&manifest_bytes);

    let sidecar = store.join("pack.json");
    let mut record: Value =
        serde_json::from_slice(&fs::read(&sidecar).expect("sidecar exists")).expect("sidecar JSON");
    let tampered = "sha256:0000000000000000000000000000000000000000000000000000000000000000";
    record["digest"] = json!(tampered);
    fs::write(
        &sidecar,
        serde_json::to_vec_pretty(&record).expect("sidecar JSON"),
    )
    .expect("rewrite the sidecar");

    let mut client = spawn_server(&store);
    let reply = client
        .request("server/discover", json!({}))
        .expect("server/discover over stdio");

    if let Some(error) = &reply.error {
        // Shape (a): an observable JSON-RPC refusal that names both sides of the disagreement.
        assert!(
            reply.result.is_none(),
            "a refusal must not also publish a manifest: {reply:?}"
        );
        let message = error.message.to_ascii_lowercase();
        assert!(
            message.contains(&binding_digest),
            "the refusal must name the binding digest {binding_digest}: {message}"
        );
        assert!(
            message.contains(tampered.trim_start_matches("sha256:")),
            "the refusal must name the sidecar digest {tampered}: {message}"
        );
        return;
    }

    // Shape (b): an explicit mismatch state, never a normal pack identity.
    let result = reply
        .result
        .expect("a reply carries either an error or a result");
    let manifest = &result["_meta"][MANIFEST_KEY];
    assert!(
        !manifest.is_null(),
        "the manifest key survives a refusal: {result}"
    );
    let pack = &manifest["pack"];
    let marked = |value: &Value, field: &str| {
        value[field]
            .as_str()
            .is_some_and(|text| text.to_ascii_lowercase().contains("mismatch"))
    };
    assert!(
        pack.is_null()
            || pack["configured"] == Value::Bool(false)
            || marked(pack, "status")
            || marked(pack, "digest")
            || marked(manifest, "status"),
        "a sidecar/binding disagreement must be an explicit mismatch state, not a normal \
         manifest: {manifest}"
    );
    let digest = &pack["digest"];
    if !digest.is_null() {
        let text = digest
            .as_str()
            .unwrap_or_else(|| panic!("pack.digest must be a string or null: {digest}"));
        assert!(
            text.to_ascii_lowercase().contains("mismatch")
                || text.to_ascii_lowercase().contains("unconfigured"),
            "the tampered sidecar digest must never be published as the pack identity: {manifest}"
        );
    }
}
