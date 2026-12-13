//! Deliverable binary (ticket #36/#39/#51): opens the store at the given path and serves
//! newline-delimited JSON-RPC over stdio (service spec §3.1/§3.5), or Streamable HTTP when the
//! operator passes `--http <address>`.

use graph_rag::discover::{DiscoverConfig, PackIdentity, PolicyMode, WritePolicy};
use graph_rag::store::{RedbStore, Store};
use graph_rag::{http, transport};
use std::net::SocketAddr;
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: graph-rag <store-dir> [--http 127.0.0.1:<port>]";

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(path) = args.next() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let mut address = None;
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--http" => match args.next() {
                Some(value) => address = Some(value),
                None => {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                }
            },
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    match run(Path::new(&path), address.as_deref()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("graph-rag: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(path: &Path, address: Option<&str>) -> Result<(), Box<dyn std::error::Error>> {
    let store = RedbStore::open(path)?;
    // Deployment inputs; the pack loader (#41) supplies the real identity.
    let config = DiscoverConfig {
        pack: PackIdentity {
            id: "urn:graph-rag:store".to_owned(),
            version: "0".to_owned(),
            digest: "sha256:unconfigured".to_owned(),
        },
        writes: WritePolicy::Disabled,
        mode: PolicyMode::Strict,
    };
    match address {
        Some(address) => {
            // No TLS and no auth yet: bind loopback only so the listener cannot be exposed.
            let parsed: SocketAddr = address
                .parse()
                .map_err(|error| format!("invalid --http address {address}: {error}"))?;
            if !parsed.ip().is_loopback() {
                return Err(format!("--http address {address} is not loopback").into());
            }
            http::serve(&store, &config, &address)?;
        }
        None => transport::serve(&store, &config, std::io::stdin().lock(), std::io::stdout())?,
    }
    Ok(())
}
