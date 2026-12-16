//! graph-rag service library.
//!
//! Foundation slice: the module seams later slices fill. No service logic here yet.

/// RDF model types, re-exported so callers do not depend on a backend crate directly.
pub mod model {
    pub use oxrdf::{GraphName, Literal, NamedNode, Quad, Term};
}

pub mod asof;
pub mod coordinator;
pub mod describe;
pub mod discover;
pub mod explain;
pub mod http;
pub mod install;
pub mod oauth;
pub mod pack;
pub mod page;
pub mod policy;
pub mod query;
pub(crate) mod ranking;
pub mod response;
pub mod scope;
pub mod store;
pub mod tools;
pub mod trace;
pub mod transform;
pub mod transport;
pub mod validation;
