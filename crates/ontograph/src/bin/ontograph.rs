// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Deliverable binary (ticket #36/#39/#51/#64): opens the store at the given path and serves
//! newline-delimited JSON-RPC over stdio (service spec §3.1/§3.5), or Streamable HTTP when the
//! operator passes `--http <address>`. `install` builds a fresh store and swaps it into place;
//! `rollback` restores the snapshot kept beside it.

use ontograph::coordinator;
use ontograph::discover::{ViolationPolicy, WritePolicy};
use ontograph::store::{RedbStore, Store};
use ontograph::{http, install};
use std::net::SocketAddr;
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: ontograph <store-dir> [--http 127.0.0.1:<port>]\n       \
                     ontograph install <store-dir> <pack-dir> [--policy fail|warn|quarantine] [--writes enabled] [--graph <iri>]\n       \
                     ontograph rollback <store-dir>\n       \
                     ontograph --version | --help";
const VERSION: &str = concat!("ontograph ", env!("CARGO_PKG_VERSION"));

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let Some(first) = args.next() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    if first == "--version" || first == "-V" {
        println!("{VERSION}");
        return ExitCode::SUCCESS;
    }
    if first == "--help" || first == "-h" {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match first.to_str() {
        Some("install") => {
            let (Some(store), Some(pack)) = (args.next(), args.next()) else {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            };
            let mut policy = ViolationPolicy::Fail;
            let mut writes = WritePolicy::Disabled;
            let mut graph = "urn:graph:default".to_owned();
            while let Some(flag) = args.next() {
                let Some(value) = args
                    .next()
                    .and_then(|value| value.to_str().map(str::to_owned))
                else {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                };
                match flag.to_str() {
                    Some("--policy") => {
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
                    Some("--writes") => {
                        writes = match value.as_str() {
                            "enabled" => WritePolicy::Enabled,
                            "disabled" => WritePolicy::Disabled,
                            _ => {
                                eprintln!("unknown writes {value:?}: use enabled or disabled");
                                return ExitCode::from(2);
                            }
                        };
                    }
                    Some("--graph") => graph = value,
                    _ => {
                        eprintln!("{USAGE}");
                        return ExitCode::from(2);
                    }
                }
            }
            finish(
                install::install_with_options(
                    Path::new(&store),
                    Path::new(&pack),
                    policy,
                    writes,
                    &graph,
                )
                .and_then(|report| {
                    println!("{}", serde_json::to_string(&install::report_json(&report))?);
                    Ok(())
                }),
            )
        }
        Some("__coordinator") => {
            let (Some(store), None) = (args.next(), args.next()) else {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            };
            finish(coordinator::daemon(Path::new(&store)))
        }
        Some("rollback") => {
            let (Some(store), None) = (args.next(), args.next()) else {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            };
            finish(install::rollback(Path::new(&store)))
        }
        _ => {
            if first.to_string_lossy().starts_with('-') {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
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
            eprintln!("ontograph: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run_server(path: &Path, address: Option<&str>) -> Result<(), Box<dyn std::error::Error>> {
    match address {
        Some(address) => {
            let store = RedbStore::open(path)?;
            let config = install::runtime_config(&store, path)?;
            // No TLS and no auth yet: bind loopback only so the listener cannot be exposed.
            let parsed: SocketAddr = address
                .parse()
                .map_err(|error| format!("invalid --http address {address}: {error}"))?;
            if !parsed.ip().is_loopback() {
                return Err(format!("--http address {address} is not loopback").into());
            }
            http::serve(&store, &config, address)?;
            Ok(())
        }
        // stdio goes through the per-store coordinator; the shim is stateless.
        None => coordinator::shim(path),
    }
}
