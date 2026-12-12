//! Deliverable binary (ticket #36): opens the store at the given path and reports its version and
//! head commit. No MCP or service logic yet.

use graph_rag::store::{RedbStore, Store};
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
    println!(
        "graph-rag {} store={} head={}",
        env!("CARGO_PKG_VERSION"),
        path.display(),
        store.commit_version()?
    );
    Ok(())
}
