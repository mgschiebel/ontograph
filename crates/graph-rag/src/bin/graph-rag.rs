//! Deliverable binary (ticket #36/#39/#51/#64): opens the store at the given path and serves
//! newline-delimited JSON-RPC over stdio (service spec §3.1/§3.5), or Streamable HTTP when the
//! operator passes `--http <address>`. `install` builds a fresh store and swaps it into place;
//! `rollback` restores the snapshot kept beside it.

use graph_rag::discover::{
    DiscoverConfig, PackIdentity, PolicyMode, Validation, ViolationPolicy, WritePolicy,
};
use graph_rag::store::{RedbStore, Store};
use graph_rag::{http, install, pack, transport};
use std::net::SocketAddr;
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: graph-rag <store-dir> [--http 127.0.0.1:<port>]\n       \
                     graph-rag install <store-dir> <pack-dir> [--policy fail|warn|quarantine]\n       \
                     graph-rag rollback <store-dir>";

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let Some(first) = args.next() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match first.to_str() {
        Some("install") => {
            let (Some(store), Some(pack)) = (args.next(), args.next()) else {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            };
            let mut policy = ViolationPolicy::Fail;
            match args.next() {
                None => {}
                Some(flag) if flag == "--policy" => {
                    let Some(value) = args.next().and_then(|value| value.to_str().map(str::to_owned))
                    else {
                        eprintln!("{USAGE}");
                        return ExitCode::from(2);
                    };
                    policy = match value.as_str() {
                        "fail" => ViolationPolicy::Fail,
                        "warn" => ViolationPolicy::Warn,
                        "quarantine" => ViolationPolicy::Quarantine,
                        _ => {
                            eprintln!("unknown policy {value:?}: use fail, warn or quarantine");
                            return ExitCode::from(2);
                        }
                    };
                }
                Some(_) => {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                }
            }
            if args.next().is_some() {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
            finish(
                install::install_with_policy(Path::new(&store), Path::new(&pack), policy).and_then(
                    |report| {
                        println!("{}", serde_json::to_string(&install::report_json(&report))?);
                        Ok(())
                    },
                ),
            )
        }
        Some("rollback") => {
            let (Some(store), None) = (args.next(), args.next()) else {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            };
            finish(install::rollback(Path::new(&store)))
        }
        _ => {
            let mut address = None;
            while let Some(argument) = args.next() {
                match argument.to_str() {
                    Some("--http") => {
                        match args.next().and_then(|value| value.into_string().ok()) {
                            Some(value) => address = Some(value),
                            None => {
                                eprintln!("{USAGE}");
                                return ExitCode::from(2);
                            }
                        }
                    }
                    _ => {
                        eprintln!("{USAGE}");
                        return ExitCode::from(2);
                    }
                }
            }
            finish(run_server(Path::new(&first), address.as_deref()))
        }
    }
}

fn finish(result: Result<(), Box<dyn std::error::Error>>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("graph-rag: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run_server(path: &Path, address: Option<&str>) -> Result<(), Box<dyn std::error::Error>> {
    let store = RedbStore::open(path)?;
    let config = config_for(&store, path)?;
    match address {
        Some(address) => {
            // No TLS and no auth yet: bind loopback only so the listener cannot be exposed.
            let parsed: SocketAddr = address
                .parse()
                .map_err(|error| format!("invalid --http address {address}: {error}"))?;
            if !parsed.ip().is_loopback() {
                return Err(format!("--http address {address} is not loopback").into());
            }
            http::serve(&store, &config, address)?;
        }
        None => transport::serve(&store, &config, std::io::stdin().lock(), std::io::stdout())?,
    }
    Ok(())
}

/// The installed pack's identity: the #66 binding is the digest authority, the sidecar supplies
/// `id`/`version`, and a disagreement is an explicit mismatch rather than a published digest
/// (#76). An un-installed store says so instead of claiming a fake pack identity.
fn config_for(
    store: &RedbStore,
    path: &Path,
) -> Result<DiscoverConfig, Box<dyn std::error::Error>> {
    let binding = pack::stored_pack_digest(store)?.map(|hex| format!("sha256:{hex}"));
    let record = install::stored_record(path);
    let record_validation = match (&binding, &record) {
        (Some(binding), Some(record)) if record.digest == *binding => record.validation,
        _ => Validation::Unvalidated,
    };
    let violation_policy = match (&binding, &record) {
        (Some(binding), Some(record)) if record.digest == *binding => record.violation_policy,
        _ => ViolationPolicy::Fail,
    };
    let refusals = record.as_ref().map(|record| record.refusals.clone()).unwrap_or_default();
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
            version: record
                .as_ref()
                .map_or_else(|| "unconfigured".to_owned(), |record| record.version.clone()),
            digest: binding,
        },
        (None, _) => PackIdentity {
            id: "unconfigured".to_owned(),
            version: "unconfigured".to_owned(),
            digest: "sha256:unconfigured".to_owned(),
        },
    };
    Ok(DiscoverConfig {
        pack,
        writes: WritePolicy::Disabled,
        mode: PolicyMode::Strict,
        refusals,
        validation: record_validation,
        violation_policy,
    })
}
