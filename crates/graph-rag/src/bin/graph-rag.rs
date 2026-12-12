//! Deliverable binary (ticket #36/#39): opens the store at the given path and serves
//! newline-delimited JSON-RPC over stdio (service spec §3.1/§3.5).

use graph_rag::discover::{DiscoverConfig, PackIdentity, PolicyMode, WritePolicy};
use graph_rag::store::{RedbStore, Store};
use graph_rag::transport;
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: graph-rag <store-dir>");
        return ExitCode::from(2);
    };
    match run(Path::new(&path)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("graph-rag: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(path: &Path) -> Result<(), Box<dyn std::error::Error>> {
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
    transport::serve(&store, &config, std::io::stdin().lock(), std::io::stdout())?;
    Ok(())
}
