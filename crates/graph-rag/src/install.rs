//! Machine-readable install report (service spec §4.4, tickets #64/#50): the disclosure half of
//! an install. It is derived from the same discover pass the server publishes, so the report and
//! `server/discover` cannot disagree.

use crate::discover::{
    self, DiscoverConfig, ManifestCapabilities, ManifestPolicies, PackIdentity, Validation,
};
use crate::store::{Store, StoreError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallReport {
    pub pack: PackIdentity,
    pub validation: Validation,
    pub policies: ManifestPolicies,
    pub capabilities: ManifestCapabilities,
}

/// # Errors
/// Propagates the store error when no snapshot can be read.
pub fn install_report(
    store: &dyn Store,
    config: &DiscoverConfig,
) -> Result<InstallReport, StoreError> {
    let manifest = discover::discover(store, config)?.manifest;
    Ok(InstallReport {
        pack: manifest.pack,
        validation: manifest.validation,
        policies: manifest.policies,
        capabilities: manifest.capabilities,
    })
}
