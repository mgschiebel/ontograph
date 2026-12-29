// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! ontograph service library.
//!
//! Foundation slice: the module seams later slices fill. No service logic here yet.

/// RDF model types, re-exported so callers do not depend on a backend crate directly.
pub mod model {
    pub use oxrdf::{GraphName, Literal, NamedNode, Quad, Term};

    /// A fixed-width form for comparing RFC3339 UTC instants: whole seconds gain a nanosecond
    /// fraction so `…00Z` and `…00.000Z` are the same instant, and a fraction always sorts inside
    /// its second. Comparing the raw strings is not order-preserving across spellings (#55).
    pub(crate) fn canonical_instant(instant: &str) -> String {
        let Some(body) = instant.strip_suffix('Z') else {
            return instant.to_owned();
        };
        match body.split_once('.') {
            Some((seconds, fraction)) if fraction.len() <= 9 => {
                let mut fraction = fraction.to_owned();
                while fraction.len() < 9 {
                    fraction.push('0');
                }
                format!("{seconds}.{fraction}Z")
            }
            Some(_) => instant.to_owned(),
            None => format!("{body}.000000000Z"),
        }
    }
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
pub mod schema;
pub mod scope;
pub mod store;
pub mod tools;
pub mod trace;
pub mod transform;
pub mod transport;
pub mod validation;
