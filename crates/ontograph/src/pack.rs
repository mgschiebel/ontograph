// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Validated offline pack loader (#41, service spec §2.2/§4.4).
//!
//! Pipeline: manifest -> path safety (lexical and canonicalised) -> media-type taxonomy ->
//! size/SHA-256 verify of every payload before any parse -> parse verified bytes -> map
//! `owl:imports` to entries or refusals -> topological order with cycle detection -> one
//! commit with the #66 digest binding -> post-store import check.
//!
//! There is no network path in this module: import IRIs are only ever resolved against the
//! manifest. A non-Turtle entry is `UnsupportedMediaType`; `RemoteReference` is reserved for
//! an entry or `owl:imports` IRI naming a remote/unpinned resource. The loader never observes
//! `SERVICE`, which is #46's parse-level refusal.
//!
//! Reloading a pack whose digest already binds the default graph is a no-op; a different
//! digest for that graph is refused before anything is committed.

use crate::discover::{Validation, ViolationPolicy};
use crate::model::{GraphName, Literal, NamedNode, Quad, Term};
use crate::query::now_rfc3339;
use crate::store::{Commit, Store, StoreError, TransformRequest};
use oxrdf::Triple;
use oxttl::TurtleParser;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Component, Path};

const OWL_IMPORTS: &str = "http://www.w3.org/2002/07/owl#imports";
const TURTLE: &str = "text/turtle";

// #66: the per-graph pack digest is RDF metadata in the provenance graph.
const PROVENANCE_GRAPH: &str = "urn:graph:provenance";
const DEFAULT_GRAPH: &str = "urn:graph:default";
/// #44/#54: the pack's shapes graph. Entries with manifest `role: shapes` commit here, and the
/// install/transform validators read only this graph; service reads never expose it.
pub const SHAPES_GRAPH: &str = "urn:graph:shapes";
const PROV_DERIVED_FROM: &str = "http://www.w3.org/ns/prov#wasDerivedFrom";
const PROV_VALUE: &str = "http://www.w3.org/ns/prov#value";
const PACK_IRI_PREFIX: &str = "urn:graph:pack:";

// ADR-0005: bulk pack data has no assertion nodes, so its trust rides on the graph binding.
const TG_EXTRACTION_TRUST: &str = "urn:tg:extractionTrust";

// #69: the graph-level citation's provenance, also in the provenance graph.
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const PROV_ACTIVITY: &str = "http://www.w3.org/ns/prov#Activity";
const PROV_ATTRIBUTED_TO: &str = "http://www.w3.org/ns/prov#wasAttributedTo";
const PROV_GENERATED_BY: &str = "http://www.w3.org/ns/prov#wasGeneratedBy";
const PROV_STARTED_AT_TIME: &str = "http://www.w3.org/ns/prov#startedAtTime";
const XSD_DATETIME: &str = "http://www.w3.org/2001/XMLSchema#dateTime";
const XSD_INTEGER: &str = "http://www.w3.org/2001/XMLSchema#integer";
const TG_HEAD_VERSION: &str = "urn:tg:headVersion";
const ACTIVITY_IRI_PREFIX: &str = "urn:activity:pack:";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackErrorKind {
    /// The manifest is missing, malformed or self-inconsistent.
    Manifest,
    /// An entry path could escape the pack directory.
    UnsafePath,
    /// A payload is missing, tampered with, or cannot be verified/parsed.
    Verify,
    /// An entry declares a media type other than `text/turtle`.
    UnsupportedMediaType,
    /// An entry or import IRI names a remote/unpinned resource that would need the network.
    RemoteReference,
    /// The import graph is cyclic and cannot be topologically ordered.
    ImportCycle,
    /// A shapes payload is malformed or uses an unsupported SHACL construct.
    Shapes,
    /// The batch violates the pack's shapes under the fail policy.
    Violations,
    /// The store refused the single commit.
    Store,
}

#[derive(Debug)]
pub struct PackError {
    kind: PackErrorKind,
    message: String,
}

impl PackError {
    fn new(kind: PackErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub fn kind(&self) -> PackErrorKind {
        self.kind
    }
}

impl std::fmt::Display for PackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for PackError {}

impl From<StoreError> for PackError {
    fn from(error: StoreError) -> Self {
        Self::new(PackErrorKind::Store, error.to_string())
    }
}

/// One ingested graph: the manifest entry IRI and the pack identity it was loaded under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngestedGraph {
    pub entry_iri: String,
    pub pack_digest: String,
}

/// A successful load: digest of the manifest bytes, the single commit, and its graphs.
#[derive(Debug, Clone)]
pub struct LoadedPack {
    pub pack_digest: String,
    pub commit: Commit,
    pub graphs: Vec<IngestedGraph>,
    /// The manifest metadata the loader could check (#83).
    pub manifest: ManifestMetadata,
    /// The #44 validation result: `unvalidated` with no shapes, `validated` when they pass.
    /// shortcut: the state is install-time; transform batches are not revalidated until #54.
    pub validation: Validation,
}

/// Which manifest metadata the loader checked, split so a report can tell a verified
/// manifest from an accepted one (#83). Only the informational entry fields appear here;
/// `iri`, `path`, `sha256`, `size` and `mediaType` are verified whenever the load succeeds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ManifestMetadata {
    /// Fields every entry supplied in a checkable form.
    pub verified: Vec<String>,
    /// Fields accepted without verification, with the reason.
    pub accepted_unverified: Vec<UnverifiedField>,
}

/// One accepted-but-unverified metadata field of one entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnverifiedField {
    pub entry: String,
    pub field: String,
    pub reason: String,
}

struct Entry {
    iri: String,
    path: String,
    sha256: String,
    size: u64,
    media_type: String,
    origin: Option<String>,
    license_id: Option<String>,
    publisher_version: Option<String>,
    role: Option<String>,
}

struct Manifest {
    entries: Vec<Entry>,
    refusals: HashSet<String>,
    metadata: ManifestMetadata,
}

struct Verified {
    entry: Entry,
    bytes: Vec<u8>,
}

/// Load one pack directory into `store`'s default graph, committing at most once.
pub fn load_pack<S: Store>(dir: &Path, store: &S) -> Result<LoadedPack, PackError> {
    load_pack_with_policy(dir, store, ViolationPolicy::Fail)
}

/// Load one pack under an explicit violation policy (#54): `fail` refuses violating packs,
/// `warn` commits them with violation records, and `quarantine` refuses the install (the rejected
/// batch is not swapped into a live store).
pub fn load_pack_with_policy<S: Store>(
    dir: &Path,
    store: &S,
    policy: ViolationPolicy,
) -> Result<LoadedPack, PackError> {
    load_pack_with_policy_into(dir, store, policy, DEFAULT_GRAPH)
}

/// Load one pack into a named target graph (#101 W8): the graph binding is per graph, so a store
/// holds several packs side by side. Shapes entries still commit to the store-scoped shapes graph.
pub fn load_pack_into<S: Store>(
    dir: &Path,
    store: &S,
    graph: &str,
) -> Result<LoadedPack, PackError> {
    load_pack_with_policy_into(dir, store, ViolationPolicy::Fail, graph)
}

/// [`load_pack_with_policy`] into an explicit target graph.
pub fn load_pack_with_policy_into<S: Store>(
    dir: &Path,
    store: &S,
    policy: ViolationPolicy,
    graph: &str,
) -> Result<LoadedPack, PackError> {
    let target = target_graph(graph)?;
    let manifest_bytes = fs::read(dir.join("manifest.json")).map_err(|error| {
        PackError::new(
            PackErrorKind::Manifest,
            format!(
                "cannot read {}: {error}",
                dir.join("manifest.json").display()
            ),
        )
    })?;
    let pack_digest = sha256_hex(&manifest_bytes);
    let manifest = parse_manifest(&manifest_bytes)?;

    // Path safety: canonicalise every payload and require it under the pack root, so a
    // symlink cannot smuggle in a file from outside. Lexical escapes are refused even when
    // the target is missing (a canonicalise failure falls through to the verify refusal).
    let root = fs::canonicalize(dir).map_err(|error| {
        PackError::new(
            PackErrorKind::Manifest,
            format!("cannot resolve pack directory {}: {error}", dir.display()),
        )
    })?;
    for entry in &manifest.entries {
        if !is_safe_path(&entry.path) {
            return Err(PackError::new(
                PackErrorKind::UnsafePath,
                format!(
                    "entry path {} for <{}> escapes the pack directory",
                    entry.path, entry.iri
                ),
            ));
        }
        if let Ok(resolved) = fs::canonicalize(dir.join(&entry.path))
            && !resolved.starts_with(&root)
        {
            return Err(PackError::new(
                PackErrorKind::UnsafePath,
                format!(
                    "entry path {} for <{}> resolves outside the pack directory to {}",
                    entry.path,
                    entry.iri,
                    resolved.display()
                ),
            ));
        }
    }

    // Media taxonomy: only Turtle/SHACL documents are ingested. A non-Turtle media type is a
    // format refusal, not a remote reference; the loader never sees the document's contents.
    for entry in &manifest.entries {
        if entry.media_type != TURTLE {
            return Err(PackError::new(
                PackErrorKind::UnsupportedMediaType,
                format!(
                    "refused entry <{}>: media type {} is not {TURTLE}",
                    entry.iri, entry.media_type
                ),
            ));
        }
    }

    // Verify every payload before parsing any of them.
    let mut verified = Vec::with_capacity(manifest.entries.len());
    for entry in manifest.entries {
        let path = dir.join(&entry.path);
        let bytes = fs::read(&path).map_err(|error| {
            PackError::new(
                PackErrorKind::Verify,
                format!(
                    "missing pinned reference <{}> ({}): {error}",
                    entry.iri, entry.path
                ),
            )
        })?;
        let actual = sha256_hex(&bytes);
        if bytes.len() as u64 != entry.size {
            return Err(PackError::new(
                PackErrorKind::Verify,
                format!(
                    "size mismatch for {} (pinned reference <{}>): expected {} bytes, actual {} bytes",
                    entry.path,
                    entry.iri,
                    entry.size,
                    bytes.len()
                ),
            ));
        }
        if actual != entry.sha256 {
            return Err(PackError::new(
                PackErrorKind::Verify,
                format!(
                    "digest mismatch for {} (pinned reference <{}>): expected sha256:{}, actual sha256:{}",
                    entry.path, entry.iri, entry.sha256, actual
                ),
            ));
        }
        verified.push(Verified { entry, bytes });
    }

    // Parse only the bytes that were verified.
    let mut parsed = Vec::with_capacity(verified.len());
    let mut imports: Vec<Vec<String>> = vec![Vec::new(); verified.len()];
    let index_of: Vec<&str> = verified.iter().map(|p| p.entry.iri.as_str()).collect();
    for (from, payload) in verified.iter().enumerate() {
        let quads = parse_turtle(&payload.bytes).map_err(|message| {
            PackError::new(
                PackErrorKind::Verify,
                format!(
                    "cannot parse {} (pinned reference <{}>): {message}",
                    payload.entry.path, payload.entry.iri
                ),
            )
        })?;
        for triple in &quads {
            if triple.predicate.as_str() != OWL_IMPORTS {
                continue;
            }
            let Term::NamedNode(target) = &triple.object else {
                return Err(PackError::new(
                    PackErrorKind::RemoteReference,
                    format!(
                        "refused non-IRI owl:imports object in <{}>",
                        payload.entry.iri
                    ),
                ));
            };
            imports[from].push(target.as_str().to_owned());
        }
        parsed.push(quads);
    }

    // #44: shapes ride in entries whose manifest role is `shapes`. They commit to
    // `urn:graph:shapes`, which is configuration, not data: validate the data entries against
    // the shapes graph before anything is committed.
    let shapes: Vec<Quad> = verified
        .iter()
        .zip(&parsed)
        .filter(|(payload, _)| payload.entry.role.as_deref() == Some("shapes"))
        .flat_map(|(_, quads)| quads.iter().cloned())
        .collect();
    // #82: blank nodes in *data* are internal labels, not identifiers; skolemise them from the
    // entry's pinned digest and their first occurrence in the parser's quad stream for those
    // bytes. Shapes entries stay raw: the validator recognises unsupported constructs by node
    // kind (a blank `sh:path` must refuse the install), and the shapes graph is service structure
    // that no tool can attach, so its blanks are never agent-visible.
    let mut prepared: Vec<Vec<Quad>> = Vec::with_capacity(parsed.len());
    for (payload, quads) in verified.iter().zip(&parsed) {
        if payload.entry.role.as_deref() == Some("shapes") {
            prepared.push(quads.clone());
            continue;
        }
        let mut labels: HashMap<String, String> = HashMap::new();
        prepared.push(
            quads
                .iter()
                .cloned()
                .map(|quad| skolemise(quad, &payload.entry.sha256, &mut labels))
                .collect::<Result<Vec<_>, _>>()?,
        );
    }
    let data: Vec<Quad> = verified
        .iter()
        .zip(&prepared)
        .filter(|(payload, _)| payload.entry.role.as_deref() != Some("shapes"))
        .flat_map(|(_, quads)| quads.iter().cloned())
        .collect();
    let mut violations = Vec::new();
    let validation = match crate::validation::validate(&shapes, &data) {
        Ok(crate::validation::Report::Unvalidated) => Validation::Unvalidated,
        Ok(crate::validation::Report::Validated) => Validation::Validated,
        Ok(crate::validation::Report::Violations(found)) => {
            let named: Vec<String> = found
                .iter()
                .map(|violation| {
                    format!(
                        "shape <{}>, path <{}>, focus <{}>, value <{}>, component <{}>",
                        violation.shape,
                        violation.path.as_deref().unwrap_or(""),
                        violation.focus,
                        violation.value.as_deref().unwrap_or(""),
                        violation.component
                    )
                })
                .collect();
            if policy == ViolationPolicy::Warn {
                // #54: commit the batch and record each violation on the pack activity.
                violations = found
                    .iter()
                    .map(|violation| crate::policy::Violation {
                        shape: violation.shape.clone(),
                        detail: format!(
                            "path <{}>, focus <{}>, value <{}>, component <{}>: {}",
                            violation.path.as_deref().unwrap_or(""),
                            violation.focus,
                            violation.value.as_deref().unwrap_or(""),
                            violation.component,
                            violation.message
                        ),
                    })
                    .collect();
                Validation::Violations
            } else {
                return Err(PackError::new(
                    PackErrorKind::Violations,
                    format!(
                        "refused pack under the {} policy: {} validation violation(s); {}",
                        policy.as_str(),
                        found.len(),
                        named.join("; ")
                    ),
                ));
            }
        }
        Err(error) => {
            return Err(PackError::new(
                PackErrorKind::Shapes,
                format!("refused shapes: {error}"),
            ));
        }
    };

    // Resolve every import to a manifest entry or a recorded refusal; refuse the rest by IRI.
    let mut edges: Vec<Vec<usize>> = vec![Vec::new(); verified.len()];
    let mut mapped: Vec<(usize, usize)> = Vec::new();
    let mut used_refusals: HashSet<String> = HashSet::new();
    for from in 0..verified.len() {
        for target in std::mem::take(&mut imports[from]) {
            if target.starts_with("file:") {
                return Err(PackError::new(
                    PackErrorKind::RemoteReference,
                    format!(
                        "refused file URI import <{}> in <{}>: the loader never reads arbitrary disk paths",
                        target, verified[from].entry.iri
                    ),
                ));
            }
            if let Some(to) = index_of.iter().position(|iri| *iri == target) {
                edges[from].push(to);
                mapped.push((from, to));
            } else if manifest.refusals.contains(&target) {
                used_refusals.insert(target);
                continue;
            } else {
                return Err(PackError::new(
                    PackErrorKind::RemoteReference,
                    format!(
                        "refused unpinned import IRI <{}> in <{}>: live resolution is off; no fetch attempted",
                        target, verified[from].entry.iri
                    ),
                ));
            }
        }
    }

    if let Some(unused) = manifest
        .refusals
        .iter()
        .find(|iri| !used_refusals.contains(*iri))
    {
        return Err(PackError::new(
            PackErrorKind::Manifest,
            format!(
                "unused refusal <{unused}>: no payload imports it; remove the stale manifest entry"
            ),
        ));
    }

    let order = topological_order(&verified, &edges)?;

    // Reload: the provenance binding is the source of truth for what is already ingested. The
    // binding is per graph: the same digest for the target graph is an idempotent no-op, a
    // different digest for that graph is refused; other graphs are untouched.
    let existing_bindings = stored_pack_digests(store)?;
    if let Some(existing) = existing_bindings.get(graph) {
        if existing != &pack_digest {
            return Err(PackError::new(
                PackErrorKind::Verify,
                format!(
                    "refused rebind of <{graph}>: graph holds {PACK_IRI_PREFIX}{existing}, loading {PACK_IRI_PREFIX}{pack_digest}"
                ),
            ));
        }
        return Ok(LoadedPack {
            pack_digest: pack_digest.clone(),
            commit: Commit {
                version: store.commit_version()?,
            },
            graphs: ingested_graphs(&order, &verified, &pack_digest),
            manifest: manifest.metadata,
            validation,
        });
    }

    // Shapes are store-scoped, not per-graph: a second pack may only install shapes when the
    // shapes graph is empty or the same pack (same digest) already seeded it. Re-adding the same
    // shapes is skipped.
    let has_shapes = verified
        .iter()
        .any(|payload| payload.entry.role.as_deref() == Some("shapes"));
    let shapes_present = store
        .snapshot()?
        .quads()?
        .iter()
        .any(|quad| quad.graph_name == GraphName::NamedNode(named(SHAPES_GRAPH)));
    if has_shapes
        && shapes_present
        && !existing_bindings
            .values()
            .any(|digest| digest == &pack_digest)
    {
        return Err(PackError::new(
            PackErrorKind::Verify,
            format!(
                "refused shapes: <{SHAPES_GRAPH}> is store-scoped and already holds shapes from another pack"
            ),
        ));
    }
    let skip_shapes = has_shapes && shapes_present;

    // One commit, in dependency order, with the #66 digest binding in the same transform.
    let mut quads = Vec::new();
    for from in &order {
        let entry = &verified[*from].entry;
        if skip_shapes && entry.role.as_deref() == Some("shapes") {
            continue;
        }
        let graph = entry_graph(entry, &target);
        quads.extend(prepared[*from].iter().cloned().map(|mut quad| {
            quad.graph_name = graph.clone();
            quad
        }));
    }
    // #56: the load activity records the version of the commit it is part of, so the install is a
    // pinnable commit (commit N = expected_head + 1) like any transform.
    let expected_head = store.commit_version()?;
    let activity = activity_iri(&pack_digest, graph);
    quads.extend(binding_quads(
        &pack_digest,
        expected_head + 1,
        &target,
        &activity,
    ));
    if !violations.is_empty() {
        quads.extend(pack_violation_quads(&activity, &violations));
    }
    let transform_id = if graph == DEFAULT_GRAPH {
        format!("pack:{pack_digest}")
    } else {
        format!("pack:{pack_digest}@{graph}")
    };
    let commit = store.commit_transform(&TransformRequest {
        add: &quads,
        retract: &[],
        expected_head: Some(expected_head),
        transform_id: &transform_id,
    })?;

    // Post-store import check: mapped edges and imported content are actually present.
    // shortcut: this runs after the commit and the store contract has no rollback, so a
    // failed check leaves the commit in place; upgrade when the store can abort a commit.
    let snapshot = store.snapshot()?;
    for (from, to) in &mapped {
        let import_quad = Quad::new(
            NamedNode::new(verified[*from].entry.iri.clone())
                .map_err(|error| PackError::new(PackErrorKind::Manifest, error.to_string()))?,
            NamedNode::new(OWL_IMPORTS)
                .map_err(|error| PackError::new(PackErrorKind::Manifest, error.to_string()))?,
            NamedNode::new(verified[*to].entry.iri.clone())
                .map_err(|error| PackError::new(PackErrorKind::Manifest, error.to_string()))?,
            entry_graph(&verified[*from].entry, &target),
        );
        if !snapshot.contains(&import_quad)? {
            return Err(PackError::new(
                PackErrorKind::Verify,
                format!(
                    "post-store check failed: import {} -> {} is not in the store",
                    verified[*from].entry.iri, verified[*to].entry.iri
                ),
            ));
        }
        if let Some(first) = parsed[*to].first().cloned()
            && !snapshot.contains(&first_with_graph(first, &verified[*to].entry, &target))?
        {
            return Err(PackError::new(
                PackErrorKind::Verify,
                format!(
                    "post-store check failed: first quad of <{}> is not in the store",
                    verified[*to].entry.iri
                ),
            ));
        }
    }

    let graphs = ingested_graphs(&order, &verified, &pack_digest);
    Ok(LoadedPack {
        pack_digest,
        commit,
        graphs,
        manifest: manifest.metadata,
        validation,
    })
}

/// The graphs this load ingested, each carrying the pack digest it was loaded under.
fn ingested_graphs(order: &[usize], verified: &[Verified], digest: &str) -> Vec<IngestedGraph> {
    order
        .iter()
        .map(|from| IngestedGraph {
            entry_iri: verified[*from].entry.iri.clone(),
            pack_digest: digest.to_owned(),
        })
        .collect()
}

/// #82: replace a quad's blank nodes (subject, object, graph) with deterministic Skolem IRIs
/// under `urn:skolem:<entry-sha256>:<n>`. `n` is the node's first occurrence in the parser's quad
/// stream for that pinned bytes: two loads of one pack agree, and two packs collide only when
/// they share an entry digest (the same bytes are the same identity).
fn skolemise(
    quad: Quad,
    sha256: &str,
    labels: &mut HashMap<String, String>,
) -> Result<Quad, PackError> {
    let subject = match quad.subject {
        oxrdf::NamedOrBlankNode::BlankNode(node) => {
            oxrdf::NamedOrBlankNode::NamedNode(skolem_iri(sha256, node.as_str(), labels)?)
        }
        named => named,
    };
    let object = match quad.object {
        Term::BlankNode(node) => Term::NamedNode(skolem_iri(sha256, node.as_str(), labels)?),
        term => term,
    };
    let graph_name = match quad.graph_name {
        GraphName::BlankNode(node) => {
            GraphName::NamedNode(skolem_iri(sha256, node.as_str(), labels)?)
        }
        graph => graph,
    };
    Ok(Quad::new(subject, quad.predicate, object, graph_name))
}

fn skolem_iri(
    sha256: &str,
    label: &str,
    labels: &mut HashMap<String, String>,
) -> Result<NamedNode, PackError> {
    if !labels.contains_key(label) {
        let iri = format!("urn:skolem:{sha256}:{}", labels.len());
        labels.insert(label.to_owned(), iri);
    }
    let iri = labels.get(label).expect("just inserted");
    NamedNode::new(iri.clone()).map_err(|error| {
        PackError::new(
            PackErrorKind::Verify,
            format!("cannot mint a Skolem IRI for blank node {label}: {error}"),
        )
    })
}

fn named(iri: &str) -> NamedNode {
    NamedNode::new(iri).expect("static IRI constant is absolute")
}

/// The #66 binding plus the four #69 citation quads: the default graph is derived from and
/// attributed to the content-addressed pack, generated by one deterministic load activity whose
/// `prov:startedAtTime` is the load time. One commit, so data and provenance share a version.
fn binding_quads(
    digest: &str,
    version: u64,
    graph: &GraphName,
    activity_iri: &NamedNode,
) -> [Quad; 8] {
    let provenance = named(PROVENANCE_GRAPH);
    let pack = named(&format!("{PACK_IRI_PREFIX}{digest}"));
    let activity = activity_iri.clone();
    let graph_subject = graph_subject(graph);
    [
        Quad::new(
            graph_subject.clone(),
            named(PROV_DERIVED_FROM),
            pack.clone(),
            provenance.clone(),
        ),
        Quad::new(
            pack.clone(),
            named(PROV_VALUE),
            Literal::new_simple_literal(format!("sha256:{digest}")),
            provenance.clone(),
        ),
        Quad::new(
            graph_subject.clone(),
            named(PROV_ATTRIBUTED_TO),
            pack,
            provenance.clone(),
        ),
        Quad::new(
            graph_subject.clone(),
            named(PROV_GENERATED_BY),
            Term::NamedNode(activity.clone()),
            provenance.clone(),
        ),
        Quad::new(
            activity.clone(),
            named(RDF_TYPE),
            Term::NamedNode(named(PROV_ACTIVITY)),
            provenance.clone(),
        ),
        Quad::new(
            activity.clone(),
            named(PROV_STARTED_AT_TIME),
            Term::Literal(Literal::new_typed_literal(
                now_rfc3339(),
                named(XSD_DATETIME),
            )),
            provenance.clone(),
        ),
        // #56: the commit this load activity belongs to, so `as_of` can pin the install.
        Quad::new(
            activity,
            named(TG_HEAD_VERSION),
            Term::Literal(Literal::new_typed_literal(
                version.to_string(),
                named(XSD_INTEGER),
            )),
            provenance.clone(),
        ),
        Quad::new(
            graph_subject,
            named(TG_EXTRACTION_TRUST),
            Term::Literal(Literal::new_simple_literal("curated")),
            provenance,
        ),
    ]
}

/// The subject a binding is written about: `urn:graph:default` for the unnamed graph, else the
/// graph IRI itself.
fn graph_subject(graph: &GraphName) -> NamedNode {
    match graph {
        GraphName::DefaultGraph => named(DEFAULT_GRAPH),
        GraphName::NamedNode(node) => node.clone(),
        GraphName::BlankNode(_) => named(DEFAULT_GRAPH),
    }
}

/// The load activity IRI: the pack's own for the default graph (existing stores), a per-graph one
/// for a named graph so two graphs sharing a pack digest do not collide on one activity.
fn activity_iri(digest: &str, graph: &str) -> NamedNode {
    if graph == DEFAULT_GRAPH {
        named(&format!("{ACTIVITY_IRI_PREFIX}{digest}"))
    } else {
        named(&format!(
            "{ACTIVITY_IRI_PREFIX}{digest}:{}",
            sha256_hex(graph.as_bytes())
        ))
    }
}

/// Refuse a target graph that is not an absolute IRI or that names service structure (#101 W8).
pub fn check_target_graph(graph: &str) -> Result<(), PackError> {
    target_graph(graph).map(|_| ())
}

fn target_graph(graph: &str) -> Result<GraphName, PackError> {
    if matches!(
        graph,
        PROVENANCE_GRAPH | SHAPES_GRAPH | "urn:graph:quarantine"
    ) {
        return Err(PackError::new(
            PackErrorKind::Verify,
            format!("graph <{graph}> is service structure and cannot be an install target"),
        ));
    }
    if graph == DEFAULT_GRAPH {
        return Ok(GraphName::DefaultGraph);
    }
    NamedNode::new(graph)
        .map(GraphName::NamedNode)
        .map_err(|error| {
            PackError::new(
                PackErrorKind::Verify,
                format!("install target {graph:?} is not an absolute IRI: {error}"),
            )
        })
}

/// Where an entry's quads live: shapes entries form the shapes graph, everything else is data in
/// the target graph.
fn entry_graph(entry: &Entry, target: &GraphName) -> GraphName {
    if entry.role.as_deref() == Some("shapes") {
        GraphName::NamedNode(named(SHAPES_GRAPH))
    } else {
        target.clone()
    }
}

fn first_with_graph(mut quad: Quad, entry: &Entry, target: &GraphName) -> Quad {
    quad.graph_name = entry_graph(entry, target);
    quad
}

/// #54: warn-policy violation records on the pack activity, in `urn:graph:provenance`.
fn pack_violation_quads(
    activity: &NamedNode,
    violations: &[crate::policy::Violation],
) -> Vec<Quad> {
    let activity = activity.clone();
    let provenance = GraphName::NamedNode(named(PROVENANCE_GRAPH));
    let mut quads = Vec::new();
    for violation in violations {
        let record = oxrdf::BlankNode::default();
        let subject = oxrdf::NamedOrBlankNode::BlankNode(record.clone());
        quads.push(Quad::new(
            activity.clone(),
            named("urn:tg:violation"),
            Term::BlankNode(record),
            provenance.clone(),
        ));
        quads.push(Quad::new(
            subject.clone(),
            named(RDF_TYPE),
            Term::NamedNode(named("urn:tg:Violation")),
            provenance.clone(),
        ));
        quads.push(Quad::new(
            subject.clone(),
            named("urn:tg:shape"),
            Term::Literal(Literal::new_simple_literal(&violation.shape)),
            provenance.clone(),
        ));
        quads.push(Quad::new(
            subject,
            named("urn:tg:detail"),
            Term::Literal(Literal::new_simple_literal(&violation.detail)),
            provenance.clone(),
        ));
    }
    quads
}
/// Every graph binding in the provenance graph: graph name (with `urn:graph:default` for the
/// unnamed graph) to the pack digest loaded into it.
pub fn stored_pack_digests(store: &dyn Store) -> Result<BTreeMap<String, String>, PackError> {
    let provenance = GraphName::NamedNode(named(PROVENANCE_GRAPH));
    let mut digests: BTreeMap<String, String> = BTreeMap::new();
    for quad in store.snapshot()?.quads()? {
        if quad.predicate.as_str() != PROV_DERIVED_FROM || quad.graph_name != provenance {
            continue;
        }
        let oxrdf::NamedOrBlankNode::NamedNode(subject) = &quad.subject else {
            continue;
        };
        let Term::NamedNode(target) = &quad.object else {
            continue;
        };
        let Some(hex) = target.as_str().strip_prefix(PACK_IRI_PREFIX) else {
            continue;
        };
        if let Some(previous) = digests.get(subject.as_str())
            && previous != hex
        {
            return Err(PackError::new(
                PackErrorKind::Verify,
                format!(
                    "store holds conflicting pack bindings for <{}>: {previous} and {hex}",
                    subject.as_str()
                ),
            ));
        }
        digests.insert(subject.as_str().to_owned(), hex.to_owned());
    }
    Ok(digests)
}

pub fn stored_pack_digest(store: &dyn Store) -> Result<Option<String>, PackError> {
    Ok(stored_pack_digests(store)?.remove(DEFAULT_GRAPH))
}

fn parse_manifest(bytes: &[u8]) -> Result<Manifest, PackError> {
    let malformed = |detail: &str| {
        PackError::new(
            PackErrorKind::Manifest,
            format!("malformed pack manifest: {detail}"),
        )
    };
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|error| malformed(&error.to_string()))?;
    let entries = value
        .get("entries")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| malformed("missing entries array"))?;
    let mut parsed = Vec::with_capacity(entries.len());
    let mut seen = HashSet::new();
    for entry in entries {
        let string = |key: &str| {
            entry
                .get(key)
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| malformed(&format!("entry is missing string field {key}")))
        };
        let iri = string("iri")?;
        if !seen.insert(iri.clone()) {
            return Err(malformed(&format!("duplicate entry IRI <{iri}>")));
        }
        let optional = |key: &str| -> Result<Option<String>, PackError> {
            match entry.get(key) {
                None | Some(serde_json::Value::Null) => Ok(None),
                Some(serde_json::Value::String(value)) => Ok(Some(value.clone())),
                Some(_) => Err(malformed(&format!(
                    "entry <{iri}> field {key} must be a string"
                ))),
            }
        };
        let license_id = match entry.get("license") {
            None | Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::Object(license)) => {
                let id = license
                    .get("id")
                    .and_then(serde_json::Value::as_str)
                    .filter(|id| !id.is_empty())
                    .ok_or_else(|| {
                        malformed(&format!(
                            "entry <{iri}> license is missing a non-empty string field id"
                        ))
                    })?;
                if let Some(url) = license.get("url")
                    && !url.as_str().is_some_and(|url| NamedNode::new(url).is_ok())
                {
                    return Err(malformed(&format!(
                        "entry <{iri}> license url must be an absolute IRI"
                    )));
                }
                Some(id.to_owned())
            }
            Some(_) => {
                return Err(malformed(&format!(
                    "entry <{iri}> field license must be an object"
                )));
            }
        };
        let origin = optional("origin")?;
        let publisher_version = optional("publisherVersion")?;
        let role = optional("role")?;
        parsed.push(Entry {
            iri,
            path: string("path")?,
            sha256: string("sha256")?,
            size: entry
                .get("size")
                .and_then(serde_json::Value::as_u64)
                .ok_or_else(|| malformed("entry is missing numeric field size"))?,
            media_type: string("mediaType")?,
            origin,
            license_id,
            publisher_version,
            role,
        });
    }
    let mut refusals = HashSet::new();
    if let Some(list) = value.get("refusals").and_then(serde_json::Value::as_array) {
        for refusal in list {
            if let Some(iri) = refusal.get("iri").and_then(serde_json::Value::as_str) {
                if seen.contains(iri) {
                    return Err(malformed(&format!(
                        "refusal <{iri}> names an entry this manifest already pins"
                    )));
                }
                refusals.insert(iri.to_owned());
            }
        }
    }
    let metadata = manifest_metadata(&parsed);
    Ok(Manifest {
        entries: parsed,
        refusals,
        metadata,
    })
}

/// Metadata fields the loader recognises. Everything else the loader type-checks only.
const DOCUMENTED_ROLES: [&str; 4] = ["ontology", "facts", "shapes", "schema"];

/// The known-open licence ids (#83): the ones spec §2.2 names for verbatim redistribution.
/// Ids in SPDX form (`CC0-1.0`, `CC-BY-4.0`) qualify by prefix; any other id is a caveat,
/// because the loader cannot tell which external ids are open without a maintained list.
fn is_known_open_license(id: &str) -> bool {
    id.starts_with("CC0") || id.starts_with("CC-BY") || id == "Apache-2.0" || id == "MIT"
}

fn manifest_metadata(entries: &[Entry]) -> ManifestMetadata {
    let unverified = |entry: &Entry, field: &str, reason: String| UnverifiedField {
        entry: entry.iri.clone(),
        field: field.to_owned(),
        reason,
    };
    let mut accepted_unverified = Vec::new();
    for entry in entries {
        if entry.origin.is_none() {
            accepted_unverified.push(unverified(entry, "origin", "field is absent".to_owned()));
        }
        match &entry.license_id {
            None => {
                accepted_unverified.push(unverified(entry, "license", "field is absent".to_owned()))
            }
            Some(id) if !is_known_open_license(id) => accepted_unverified.push(unverified(
                entry,
                "license",
                format!("licence id {id} is not a known open licence"),
            )),
            Some(_) => {}
        }
        if entry.publisher_version.is_none() {
            accepted_unverified.push(unverified(
                entry,
                "publisherVersion",
                "field is absent".to_owned(),
            ));
        }
        match &entry.role {
            None => {
                accepted_unverified.push(unverified(entry, "role", "field is absent".to_owned()))
            }
            Some(role) if !DOCUMENTED_ROLES.contains(&role.as_str()) => {
                accepted_unverified.push(unverified(
                    entry,
                    "role",
                    format!("role {role} is not in the documented vocabulary"),
                ))
            }
            Some(_) => {}
        }
    }
    let verified = ["origin", "license", "publisherVersion", "role"]
        .into_iter()
        .filter(|field| {
            !entries.is_empty() && !accepted_unverified.iter().any(|item| item.field == *field)
        })
        .map(str::to_owned)
        .collect();
    ManifestMetadata {
        verified,
        accepted_unverified,
    }
}

fn is_safe_path(path: &str) -> bool {
    let path = Path::new(path);
    !path.is_absolute()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_) | Component::CurDir))
}

fn parse_turtle(bytes: &[u8]) -> Result<Vec<Quad>, String> {
    let mut quads = Vec::new();
    for triple in TurtleParser::new().for_slice(bytes) {
        let Triple {
            subject,
            predicate,
            object,
        } = triple.map_err(|error| error.to_string())?;
        quads.push(Quad::new(
            subject,
            predicate,
            object,
            GraphName::DefaultGraph,
        ));
    }
    Ok(quads)
}

/// Dependencies first; a back edge is reported naming every document on the cycle.
fn topological_order(entries: &[Verified], edges: &[Vec<usize>]) -> Result<Vec<usize>, PackError> {
    fn visit(
        node: usize,
        entries: &[Verified],
        edges: &[Vec<usize>],
        state: &mut [u8],
        stack: &mut Vec<usize>,
        order: &mut Vec<usize>,
    ) -> Result<(), PackError> {
        match state[node] {
            2 => return Ok(()),
            1 => {
                let start = stack
                    .iter()
                    .position(|&item| item == node)
                    .unwrap_or_default();
                let mut cycle: Vec<&str> = stack[start..]
                    .iter()
                    .map(|index| entries[*index].entry.iri.as_str())
                    .collect();
                cycle.push(entries[node].entry.iri.as_str());
                return Err(PackError::new(
                    PackErrorKind::ImportCycle,
                    format!("import cycle: {}", cycle.join(" -> ")),
                ));
            }
            _ => {}
        }
        state[node] = 1;
        stack.push(node);
        for &dependency in &edges[node] {
            visit(dependency, entries, edges, state, stack, order)?;
        }
        stack.pop();
        state[node] = 2;
        order.push(node);
        Ok(())
    }

    let mut state = vec![0u8; entries.len()];
    let mut stack = Vec::new();
    let mut order = Vec::with_capacity(entries.len());
    for node in 0..entries.len() {
        visit(node, entries, edges, &mut state, &mut stack, &mut order)?;
    }
    Ok(order)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}
