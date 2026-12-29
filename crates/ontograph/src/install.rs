// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! First-run install, rollback and the machine-readable install report (service spec §2.2, §3.5,
//! §6.2; tickets #64/#50; ADR-0002, ADR-0005).
//!
//! The install runs the #41 loader against a **fresh** store, so a failed or refused load never
//! touches the live graph: build-validate-swap, previous snapshot kept beside the store, never in
//! place. The report is derived from the same discover pass the server publishes, so it cannot
//! disagree with `server/discover`.

use crate::discover::{
    self, DiscoverConfig, GraphBinding, ManifestCapabilities, ManifestPolicies, PackCounts,
    PackIdentity, PolicyMode, Validation, ViolationPolicy, WritePolicy,
};
use crate::pack::{
    ManifestMetadata, load_pack_with_policy, load_pack_with_policy_into, stored_pack_digest,
    stored_pack_digests,
};
use crate::store::{RedbStore, Store, StoreError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Sidecar in the store directory: the pack identity the #66 binding does not carry.
const RECORD_FILE: &str = "pack.json";
const DEFAULT_GRAPH: &str = "urn:graph:default";

pub use crate::discover::Refusal;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackRecord {
    pub id: String,
    pub version: String,
    pub digest: String,
    #[serde(default)]
    pub entries: Vec<String>,
    #[serde(default)]
    pub refusals: Vec<Refusal>,
    /// #44: the validation result of the batch this install loaded. Old sidecars lack it and
    /// mean `unvalidated`.
    #[serde(default)]
    pub validation: Validation,
    /// #54: the installation's violation policy. Old sidecars mean `fail`.
    #[serde(default)]
    pub violation_policy: ViolationPolicy,
    /// #101 W1: whether this installation serves writes. Old sidecars mean disabled.
    #[serde(default)]
    pub writes: WritePolicy,
    /// #101 W8: records for named graphs installed with `--graph`. The flat fields above are the
    /// default graph's record (a store with only named graphs mirrors its first graph there for
    /// legacy readers). Old sidecars have no `graphs` and are default-graph-only.
    #[serde(default)]
    pub graphs: Vec<GraphRecord>,
}

/// One named graph's installed-pack record (#101 W8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphRecord {
    pub graph: String,
    pub id: String,
    pub version: String,
    pub digest: String,
    #[serde(default)]
    pub entries: Vec<String>,
    #[serde(default)]
    pub refusals: Vec<Refusal>,
    #[serde(default)]
    pub validation: Validation,
    #[serde(default)]
    pub violation_policy: ViolationPolicy,
    #[serde(default)]
    pub writes: WritePolicy,
}

impl GraphRecord {
    fn from_flat(graph: &str, record: &PackRecord) -> Self {
        Self {
            graph: graph.to_owned(),
            id: record.id.clone(),
            version: record.version.clone(),
            digest: record.digest.clone(),
            entries: record.entries.clone(),
            refusals: record.refusals.clone(),
            validation: record.validation,
            violation_policy: record.violation_policy,
            writes: record.writes,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallReport {
    pub pack: PackIdentity,
    pub counts: PackCounts,
    pub validation: Validation,
    pub policies: ManifestPolicies,
    pub capabilities: ManifestCapabilities,
    pub refusals: Vec<Refusal>,
    /// The #83 manifest check. `None` on a report derived from the store alone, which sees the
    /// pack binding but not the manifest bytes; an `install` run always fills it.
    pub manifest: Option<ManifestMetadata>,
}

/// The disclosure half of an install: derived from the same pass `server/discover` publishes.
///
/// # Errors
/// Propagates the store error when no snapshot can be read.
pub fn install_report(
    store: &dyn Store,
    config: &DiscoverConfig,
) -> Result<InstallReport, StoreError> {
    let manifest = discover::discover(store, config)?.manifest;
    Ok(InstallReport {
        pack: manifest.pack,
        counts: manifest.counts,
        validation: manifest.validation,
        policies: manifest.policies,
        capabilities: manifest.capabilities,
        refusals: Vec::new(),
        manifest: None,
    })
}

/// One machine-readable report object: pack identity, counts, validation state and refusals.
pub fn report_json(report: &InstallReport) -> Value {
    json!({
        "pack": {
            "id": report.pack.id,
            "version": report.pack.version,
            "digest": report.pack.digest,
        },
        "counts": {
            "classes": report.counts.classes,
            "properties": report.counts.properties,
            "nodes": report.counts.nodes,
            "edges": report.counts.edges,
        },
        "validation": match report.validation {
            Validation::Unvalidated => "unvalidated",
            Validation::Validated => "validated",
            Validation::Violations => "violations",
        },
        "manifest": report.manifest,
        "refusals": report.refusals,
    })
}

/// The installed pack identity, if this store was created by `install`.
pub fn stored_record(store_dir: &Path) -> Option<PackRecord> {
    let bytes = fs::read(store_dir.join(RECORD_FILE)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Install `pack_dir` into `store_dir` from a fresh staging store, keeping the previous snapshot.
/// The default violation policy is `fail`.
///
/// # Errors
/// Any pack verification refusal, store failure, or a different digest for the same graph.
pub fn install(
    store_dir: &Path,
    pack_dir: &Path,
) -> Result<InstallReport, Box<dyn std::error::Error>> {
    install_with_policy(store_dir, pack_dir, ViolationPolicy::Fail)
}

/// Install with an explicit violation policy (#54): `fail` and `quarantine` refuse a violating
/// pack without swapping a store; `warn` installs it and records the violations.
///
/// # Errors
/// Any pack verification refusal, store failure, or a different digest for the same graph.
pub fn install_with_policy(
    store_dir: &Path,
    pack_dir: &Path,
    policy: ViolationPolicy,
) -> Result<InstallReport, Box<dyn std::error::Error>> {
    install_with_options(
        store_dir,
        pack_dir,
        policy,
        WritePolicy::Disabled,
        DEFAULT_GRAPH,
    )
}

/// Install with an explicit violation policy and write policy (#101 W1). Enabling writes is a
/// deployment choice recorded in the sidecar; it does not relax the write-time gate.
///
/// # Errors
/// Any pack verification refusal, store failure, or a different digest for the same graph.
pub fn install_with_options(
    store_dir: &Path,
    pack_dir: &Path,
    policy: ViolationPolicy,
    writes: WritePolicy,
    graph: &str,
) -> Result<InstallReport, Box<dyn std::error::Error>> {
    let store_dir = &normalize_store(store_dir);
    refuse_symlinked_store(store_dir)?;
    crate::pack::check_target_graph(graph)?;
    // Serialise installs on the store's start lock for the whole operation: the existing record is
    // read and acted on under the lock, so a second install sees the first's result instead of
    // interleaving renames and clobbering `.previous`. A shim that wants to start a coordinator
    // waits on the same lock while an install runs (a running one is unaffected).
    let _start_lock = crate::coordinator::lock_start(store_dir)?;
    let (mut record, manifest_digest) = read_manifest(pack_dir)?;
    record.violation_policy = policy;
    record.writes = writes;

    let existing_record = if store_dir.exists() {
        stored_record(store_dir)
    } else {
        None
    };

    // Adding a graph to an existing store: additive, under the start lock, one commit, never a
    // whole-store rebuild (#101 W8).
    if graph != DEFAULT_GRAPH
        && let Some(existing) = existing_record.clone()
        && store_dir.join("store.redb").exists()
    {
        return install_named_graph(
            store_dir,
            pack_dir,
            &manifest_digest,
            &record,
            existing,
            graph,
        );
    }

    let config = config_for(&record, graph);
    let mut existing = existing_record;

    if let Some(existing) = &mut existing {
        if existing.digest == record.digest {
            if existing.violation_policy != record.violation_policy {
                return Err(format!(
                    "refused policy change from {} to {} on an existing install: a policy change \
                     needs a fresh install, not an idempotent reinstall",
                    existing.violation_policy.as_str(),
                    record.violation_policy.as_str()
                )
                .into());
            }
            // Idempotent: the loader still verifies every pin, then sees the same binding and
            // commits nothing. It still validates, so a sidecar from before #44 learns the state.
            // The live coordinator holds a redb handle and the old sidecar; stop it only now,
            // after the manifest proved this is a real, matching reinstall. The start lock is
            // already held for the whole install, so no shim starts an owner during this rewrite.
            crate::coordinator::stop(store_dir)?;
            let store = RedbStore::open(store_dir)?;
            let loaded = load_pack_with_policy(pack_dir, &store, record.violation_policy)?;
            existing.validation = loaded.validation;
            // A write-policy change is a deployment decision, not a loosening of validation, so it
            // is applied on a matching reinstall.
            existing.writes = record.writes;
            fs::write(
                store_dir.join(RECORD_FILE),
                serde_json::to_vec_pretty(&existing)?,
            )?;
            let mut report = install_report(&store, &config)?;
            report.refusals = existing.refusals.clone();
            report.manifest = Some(loaded.manifest);
            report.validation = loaded.validation;
            return Ok(report);
        }
        if existing.entries == record.entries {
            return Err(format!(
                "refused rebind of <{DEFAULT_GRAPH}>: installed pack {} {} ({}) would be replaced \
                 by {} {} ({}); a different digest for the same graph requires migration, not install",
                existing.id,
                existing.version,
                existing.digest,
                record.id,
                record.version,
                record.digest,
            )
            .into());
        }
        // A replacement on the default graph swaps the whole store; refuse when named graphs are
        // installed alongside it, since the swap would drop them. Use `--graph` to add instead.
        if !existing.graphs.is_empty() {
            return Err(format!(
                "refused replacing the whole store: named graphs are installed; use \
                 install --graph <iri> to add a graph instead of replacing every graph"
            )
            .into());
        }
    }

    let staging = sibling(store_dir, &format!(".installing-{}", std::process::id()))?;
    let _ = fs::remove_dir_all(&staging);
    let outcome = stage_and_swap(
        store_dir,
        &staging,
        pack_dir,
        &manifest_digest,
        &record,
        &config,
        graph,
    );
    if outcome.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    outcome
}

/// Add a pack into a named graph of an existing store (#101 W8): same digest is an idempotent
/// no-op, a different digest for that graph is refused, and the commit adds the graph's quads
/// plus its binding in one transform. The live coordinator is stopped under the start lock; the
/// previous store snapshot is copied to `.previous` before the commit so `rollback` still undoes
/// the last install.
fn install_named_graph(
    store_dir: &Path,
    pack_dir: &Path,
    manifest_digest: &str,
    record: &PackRecord,
    mut existing: PackRecord,
    graph: &str,
) -> Result<InstallReport, Box<dyn std::error::Error>> {
    crate::coordinator::stop(store_dir)?;
    let store = RedbStore::open(store_dir)?;
    let bindings = stored_pack_digests(&store)?;
    let bound = bindings.get(graph).cloned();

    if let Some(bound_hex) = bound {
        let expected = format!("sha256:{bound_hex}");
        let graph_record = existing
            .graphs
            .iter()
            .find(|candidate| candidate.graph == graph)
            .cloned();
        if let Some(graph_record) = graph_record
            && graph_record.digest == expected
        {
            if graph_record.violation_policy != record.violation_policy {
                return Err(format!(
                    "refused policy change from {} to {} on an existing install: a policy change \
                     needs a fresh install, not an idempotent reinstall",
                    graph_record.violation_policy.as_str(),
                    record.violation_policy.as_str()
                )
                .into());
            }
            let loaded =
                load_pack_with_policy_into(pack_dir, &store, record.violation_policy, graph)?;
            let mut updated = graph_record.clone();
            updated.validation = loaded.validation;
            updated.writes = record.writes;
            upsert_graph_record(&mut existing, updated.clone());
            fs::write(
                store_dir.join(RECORD_FILE),
                serde_json::to_vec_pretty(&existing)?,
            )?;
            let config = config_for_graph(&existing, &updated, &bindings);
            let mut report = install_report(&store, &config)?;
            report.refusals = existing
                .graphs
                .iter()
                .find(|candidate| candidate.graph == graph)
                .map(|candidate| candidate.refusals.clone())
                .unwrap_or_default();
            report.manifest = Some(loaded.manifest);
            report.validation = loaded.validation;
            return Ok(report);
        }
        return Err(format!(
            "refused rebind of <{graph}>: graph holds {expected}{}; loading sha256:{manifest_digest} \
             would replace it; a different digest for the same graph requires migration, not install",
            existing
                .graphs
                .iter()
                .find(|candidate| candidate.graph == graph)
                .map(|candidate| format!(" ({} {})", candidate.id, candidate.version))
                .unwrap_or_default()
        )
        .into());
    }

    // Additive: snapshot the store so rollback can undo this install, then one atomic commit.
    snapshot_store(store_dir)?;
    let loaded = match load_pack_with_policy_into(pack_dir, &store, record.violation_policy, graph)
    {
        Ok(loaded) => loaded,
        Err(error) => {
            if let Ok(previous) = sibling(store_dir, ".previous") {
                let _ = fs::remove_dir_all(previous);
            }
            return Err(error.into());
        }
    };
    if loaded.pack_digest != manifest_digest {
        return Err(format!(
            "pack digest mismatch: manifest bytes hash to {manifest_digest}, loader loaded {}",
            loaded.pack_digest
        )
        .into());
    }
    let graph_record = GraphRecord {
        graph: graph.to_owned(),
        id: record.id.clone(),
        version: record.version.clone(),
        digest: format!("sha256:{manifest_digest}"),
        entries: record.entries.clone(),
        refusals: record.refusals.clone(),
        validation: loaded.validation,
        violation_policy: record.violation_policy,
        writes: record.writes,
    };
    upsert_graph_record(&mut existing, graph_record.clone());
    fs::write(
        store_dir.join(RECORD_FILE),
        serde_json::to_vec_pretty(&existing)?,
    )?;
    let bindings = stored_pack_digests(&store)?;
    let config = config_for_graph(&existing, &graph_record, &bindings);
    let mut report = install_report(&store, &config)?;
    report.refusals = record.refusals.clone();
    report.manifest = Some(loaded.manifest);
    report.validation = loaded.validation;
    Ok(report)
}

/// Copy the store directory to its `.previous` sibling (excluding the transient coordinator
/// pointer) so a later `rollback` restores the state before an additive install.
fn snapshot_store(store_dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let previous = sibling(store_dir, ".previous")?;
    if previous.exists() {
        fs::remove_dir_all(&previous)?;
    }
    let staging = sibling(store_dir, &format!(".previous-{}", std::process::id()))?;
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir(&staging)?;
    fs::set_permissions(&staging, fs::Permissions::from_mode(0o700))?;
    for entry in fs::read_dir(store_dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == "coordinator.runtime" {
            continue;
        }
        let target = staging.join(&name);
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    fs::rename(&staging, &previous)?;
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

fn upsert_graph_record(record: &mut PackRecord, graph_record: GraphRecord) {
    if let Some(slot) = record
        .graphs
        .iter_mut()
        .find(|candidate| candidate.graph == graph_record.graph)
    {
        *slot = graph_record;
    } else {
        record.graphs.push(graph_record);
    }
    record
        .graphs
        .sort_by(|left, right| left.graph.cmp(&right.graph));
}

/// Restore the snapshot kept beside the store by the most recent install.
///
/// # Errors
/// No previous snapshot, or the swap failed.
pub fn rollback(store_dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let store_dir = &normalize_store(store_dir);
    refuse_symlinked_store(store_dir)?;
    // Same path-keyed lock as install, held from the snapshot check through the renames: a start
    // or an install that races a rollback waits for it.
    let _start_lock = crate::coordinator::lock_start(store_dir)?;
    let previous = sibling(store_dir, ".previous")?;
    if !previous.exists() {
        return Err(format!("no previous snapshot at {}", previous.display()).into());
    }
    // A `.previous` that is a symlink would be renamed *into* the store path, recreating the state
    // install now refuses (#85 review).
    refuse_symlinked_store(&previous)?;
    crate::coordinator::stop(store_dir)?;
    let discarded = sibling(store_dir, &format!(".rollback-{}", std::process::id()))?;
    let _ = fs::remove_dir_all(&discarded);
    if store_dir.exists() {
        fs::rename(store_dir, &discarded)?;
    }
    if let Err(error) = fs::rename(&previous, store_dir) {
        if !store_dir.exists() && discarded.exists() {
            let _ = fs::rename(&discarded, store_dir);
        }
        return Err(error.into());
    }
    let _ = fs::remove_dir_all(&discarded);
    Ok(())
}

fn stage_and_swap(
    store_dir: &Path,
    staging: &Path,
    pack_dir: &Path,
    manifest_digest: &str,
    record: &PackRecord,
    config: &DiscoverConfig,
    graph: &str,
) -> Result<InstallReport, Box<dyn std::error::Error>> {
    let report = {
        let store = RedbStore::open(staging)?;
        // The #41 loader verifies every payload pin, resolves imports/refusals and writes the
        // #66 binding in the same commit as the data.
        let loaded = load_pack_with_policy_into(pack_dir, &store, record.violation_policy, graph)?;
        if loaded.pack_digest != manifest_digest {
            return Err(format!(
                "pack digest mismatch: manifest bytes hash to {manifest_digest}, loader loaded {}",
                loaded.pack_digest
            )
            .into());
        }
        let mut report = install_report(&store, config)?;
        report.refusals = record.refusals.clone();
        report.manifest = Some(loaded.manifest);
        report.validation = loaded.validation;
        report
    };

    let mut record = record.clone();
    record.validation = report.validation;
    if graph != DEFAULT_GRAPH {
        // A fresh store installed into a named graph: the flat fields mirror the record for
        // legacy readers; the graph list carries the record itself.
        record.graphs.push(GraphRecord {
            graph: graph.to_owned(),
            id: record.id.clone(),
            version: record.version.clone(),
            digest: record.digest.clone(),
            entries: record.entries.clone(),
            refusals: record.refusals.clone(),
            validation: record.validation,
            violation_policy: record.violation_policy,
            writes: record.writes,
        });
    }
    fs::write(
        staging.join(RECORD_FILE),
        serde_json::to_vec_pretty(&record)?,
    )?;

    // §10.2: the store directory is 0700; filesystem permissions are the access boundary.
    fs::set_permissions(staging, fs::Permissions::from_mode(0o700))?;

    // The start lock is held by the caller for the whole install (it is keyed by the store
    // *path*, not the directory inode), so a starting shim waits and then starts on the new
    // snapshot, never on the directory renamed to `.previous`.
    crate::coordinator::stop(store_dir)?;

    let previous = sibling(store_dir, ".previous")?;
    if store_dir.exists() {
        if previous.exists() {
            fs::remove_dir_all(&previous)?;
        }
        fs::rename(store_dir, &previous)?;
    }
    if let Err(error) = fs::rename(staging, store_dir) {
        if !store_dir.exists() && previous.exists() {
            let _ = fs::rename(&previous, store_dir);
        }
        return Err(error.into());
    }
    Ok(report)
}

fn config_for(record: &PackRecord, graph: &str) -> DiscoverConfig {
    if graph == DEFAULT_GRAPH {
        let mut bindings = vec![GraphBinding {
            graph: DEFAULT_GRAPH.to_owned(),
            pack: PackIdentity {
                id: record.id.clone(),
                version: record.version.clone(),
                digest: record.digest.clone(),
            },
        }];
        for graph_record in &record.graphs {
            bindings.push(GraphBinding {
                graph: graph_record.graph.clone(),
                pack: PackIdentity {
                    id: graph_record.id.clone(),
                    version: graph_record.version.clone(),
                    digest: graph_record.digest.clone(),
                },
            });
        }
        return DiscoverConfig {
            pack: bindings[0].pack.clone(),
            writes: record.writes,
            mode: PolicyMode::Strict,
            refusals: record.refusals.clone(),
            validation: record.validation,
            violation_policy: record.violation_policy,
            graph_bindings: bindings,
        };
    }
    let graph_record = record
        .graphs
        .iter()
        .find(|candidate| candidate.graph == graph)
        .cloned()
        .unwrap_or_else(|| GraphRecord::from_flat(graph, record));
    let mut bindings = Vec::new();
    for candidate in &record.graphs {
        bindings.push(GraphBinding {
            graph: candidate.graph.clone(),
            pack: PackIdentity {
                id: candidate.id.clone(),
                version: candidate.version.clone(),
                digest: candidate.digest.clone(),
            },
        });
    }
    if !bindings.iter().any(|binding| binding.graph == graph) {
        bindings.push(GraphBinding {
            graph: graph.to_owned(),
            pack: PackIdentity {
                id: graph_record.id.clone(),
                version: graph_record.version.clone(),
                digest: graph_record.digest.clone(),
            },
        });
    }
    DiscoverConfig {
        pack: PackIdentity {
            id: graph_record.id.clone(),
            version: graph_record.version.clone(),
            digest: graph_record.digest.clone(),
        },
        writes: record.writes,
        mode: PolicyMode::Strict,
        refusals: graph_record.refusals.clone(),
        validation: graph_record.validation,
        violation_policy: graph_record.violation_policy,
        graph_bindings: bindings,
    }
}

/// The discover config for an install report of one graph record, with every binding the store
/// holds so the manifest's `graphs.installed` is complete.
fn config_for_graph(
    _record: &PackRecord,
    graph_record: &GraphRecord,
    bindings: &std::collections::BTreeMap<String, String>,
) -> DiscoverConfig {
    let graph_bindings: Vec<GraphBinding> = bindings
        .iter()
        .map(|(graph, hex)| {
            let pack = if graph == &graph_record.graph {
                PackIdentity {
                    id: graph_record.id.clone(),
                    version: graph_record.version.clone(),
                    digest: format!("sha256:{hex}"),
                }
            } else {
                PackIdentity {
                    id: "installed".to_owned(),
                    version: "installed".to_owned(),
                    digest: format!("sha256:{hex}"),
                }
            };
            GraphBinding {
                graph: graph.clone(),
                pack,
            }
        })
        .collect();
    DiscoverConfig {
        pack: PackIdentity {
            id: graph_record.id.clone(),
            version: graph_record.version.clone(),
            digest: graph_record.digest.clone(),
        },
        writes: graph_record.writes,
        mode: PolicyMode::Strict,
        refusals: graph_record.refusals.clone(),
        validation: graph_record.validation,
        violation_policy: graph_record.violation_policy,
        graph_bindings,
    }
}

fn read_manifest(dir: &Path) -> Result<(PackRecord, String), Box<dyn std::error::Error>> {
    let bytes = fs::read(dir.join("manifest.json"))?;
    let manifest_digest = sha256_hex(&bytes);
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|error| format!("malformed pack manifest: {error}"))?;
    let string = |key: &str| -> Result<String, Box<dyn std::error::Error>> {
        value
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| format!("pack manifest is missing string field {key}").into())
    };
    let entries = value
        .get("entries")
        .and_then(Value::as_array)
        .ok_or("pack manifest is missing entries")?
        .iter()
        .filter_map(|entry| entry.get("iri").and_then(Value::as_str).map(str::to_owned))
        .collect();
    let refusals = value
        .get("refusals")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|refusal| {
            Some(Refusal {
                iri: refusal.get("iri")?.as_str()?.to_owned(),
                reason: refusal
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            })
        })
        .collect();
    Ok((
        PackRecord {
            id: string("pack")?,
            version: string("packVersion")?,
            digest: format!("sha256:{manifest_digest}"),
            entries,
            refusals,
            validation: Validation::default(),
            violation_policy: ViolationPolicy::Fail,
            writes: WritePolicy::default(),
            graphs: Vec::new(),
        },
        manifest_digest,
    ))
}

/// A store path without a trailing separator. A trailing `/` makes path resolution follow a final
/// symlink, so the symlink guard and the swap would disagree with the lock (#85 review).
fn normalize_store(store_dir: &Path) -> PathBuf {
    match store_dir.file_name() {
        Some(name) => store_dir.parent().unwrap_or(Path::new("")).join(name),
        None => store_dir.to_path_buf(),
    }
}

/// A store that install or rollback renames must be a real directory. The start lock is keyed by
/// the canonical path while `rename` acts on the literal one, so a symlinked store would leave the
/// two identities split across the swap window and defeat the lock (#85 review).
fn refuse_symlinked_store(store_dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    if fs::symlink_metadata(store_dir).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        return Err(format!(
            "store path {} is a symlink; install and rollback rename the store directory and need \
             a real directory",
            store_dir.display()
        )
        .into());
    }
    Ok(())
}

/// `<store-dir><suffix>` beside the store: staging/discard suffixes carry a pid, `.previous` is
/// stable so a later `rollback` process finds it.
fn sibling(store_dir: &Path, suffix: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let name = store_dir
        .file_name()
        .ok_or_else(|| format!("store path {} has no file name", store_dir.display()))?;
    let mut sibling = name.to_os_string();
    sibling.push(suffix);
    Ok(store_dir.with_file_name(sibling))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

/// The runtime discover config for a store: the #66 binding is the digest authority, the sidecar
/// supplies id/version, policy and validation, and a mismatch publishes reserved sentinels.
///
/// # Errors
/// A store read failure or an unreadable pack binding.
pub fn runtime_config(store: &dyn Store, store_dir: &Path) -> Result<DiscoverConfig, StoreError> {
    let all_bindings =
        stored_pack_digests(store).map_err(|error| StoreError::Backend(error.to_string()))?;
    let binding = stored_pack_digest(store)
        .map_err(|error| StoreError::Backend(error.to_string()))?
        .map(|hex| format!("sha256:{hex}"));
    let record = stored_record(store_dir);
    let graph_bindings: Vec<GraphBinding> = all_bindings
        .iter()
        .map(|(graph, hex)| {
            let digest = format!("sha256:{hex}");
            let pack = if graph == DEFAULT_GRAPH {
                match &record {
                    Some(record) if record.digest == digest => PackIdentity {
                        id: record.id.clone(),
                        version: record.version.clone(),
                        digest,
                    },
                    Some(_) => PackIdentity {
                        id: "mismatch".to_owned(),
                        version: "mismatch".to_owned(),
                        digest: "sha256:mismatch".to_owned(),
                    },
                    None => PackIdentity {
                        id: "unconfigured".to_owned(),
                        version: "unconfigured".to_owned(),
                        digest,
                    },
                }
            } else {
                match record
                    .as_ref()
                    .and_then(|record| record.graphs.iter().find(|entry| &entry.graph == graph))
                {
                    Some(entry) if entry.digest == digest => PackIdentity {
                        id: entry.id.clone(),
                        version: entry.version.clone(),
                        digest,
                    },
                    Some(_) => PackIdentity {
                        id: "mismatch".to_owned(),
                        version: "mismatch".to_owned(),
                        digest: "sha256:mismatch".to_owned(),
                    },
                    None => PackIdentity {
                        id: "unconfigured".to_owned(),
                        version: "unconfigured".to_owned(),
                        digest,
                    },
                }
            };
            GraphBinding {
                graph: graph.clone(),
                pack,
            }
        })
        .collect();
    let matched =
        matches!((&binding, &record), (Some(binding), Some(record)) if record.digest == *binding);
    // Top-level policy and pack: the default graph's record when the default graph is bound;
    // otherwise the first installed graph record whose digest matches (a named-only store).
    let named_primary: Option<GraphRecord> = if binding.is_none() {
        record.as_ref().and_then(|record| {
            record
                .graphs
                .iter()
                .find(|entry| {
                    all_bindings
                        .get(&entry.graph)
                        .is_some_and(|hex| format!("sha256:{hex}") == entry.digest)
                })
                .cloned()
        })
    } else {
        None
    };
    let validation = if matched {
        record
            .as_ref()
            .map_or(Validation::Unvalidated, |record| record.validation)
    } else if let Some(entry) = &named_primary {
        entry.validation
    } else {
        Validation::Unvalidated
    };
    let violation_policy = if matched {
        record
            .as_ref()
            .map_or(ViolationPolicy::Fail, |record| record.violation_policy)
    } else if let Some(entry) = &named_primary {
        entry.violation_policy
    } else {
        ViolationPolicy::Fail
    };
    let refusals = if let Some(entry) = &named_primary {
        entry.refusals.clone()
    } else {
        record
            .as_ref()
            .map(|record| record.refusals.clone())
            .unwrap_or_default()
    };
    // A sidecar whose digest does not match the binding cannot speak for the graph; writes stay
    // disabled until it agrees.
    let writes = if matched {
        record
            .as_ref()
            .map_or(WritePolicy::Disabled, |record| record.writes)
    } else if let Some(entry) = &named_primary {
        entry.writes
    } else {
        WritePolicy::Disabled
    };
    let pack = match (binding, record) {
        (Some(binding), Some(record)) if record.digest != binding => PackIdentity {
            id: "mismatch".to_owned(),
            version: "mismatch".to_owned(),
            digest: "sha256:mismatch".to_owned(),
        },
        (Some(binding), record) => PackIdentity {
            id: record
                .as_ref()
                .map_or_else(|| "unconfigured".to_owned(), |record| record.id.clone()),
            version: record.as_ref().map_or_else(
                || "unconfigured".to_owned(),
                |record| record.version.clone(),
            ),
            digest: binding,
        },
        (None, _) => match named_primary {
            Some(ref entry) => PackIdentity {
                id: entry.id.clone(),
                version: entry.version.clone(),
                digest: entry.digest.clone(),
            },
            None => PackIdentity {
                id: "unconfigured".to_owned(),
                version: "unconfigured".to_owned(),
                digest: "sha256:unconfigured".to_owned(),
            },
        },
    };
    Ok(DiscoverConfig {
        pack,
        writes,
        mode: PolicyMode::Strict,
        refusals,
        validation,
        violation_policy,
        graph_bindings,
    })
}
