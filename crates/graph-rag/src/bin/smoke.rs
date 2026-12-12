//! Smoke binary (ticket #36, acceptance criterion 5).
//!
//! Contract: `smoke <dir>` opens (or creates) a redb store in `<dir>`, commits one quad, reopens
//! the store and reads the quad back. Exit code 0 only when the read-back succeeds; nonzero
//! otherwise. The vendored fork + redb are wired by the builder.

fn main() {
    unimplemented!("smoke: vendored Oxigraph fork + redb store is not wired yet (ADR-0001)")
}
