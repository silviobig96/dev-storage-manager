//! Fixed developer tool observations and their read-only reporting policies.

mod catalog;
mod model;
mod policy;
mod runtimes;

pub use catalog::{catalog, ProviderMarker, ProviderSpec};
pub use model::{
    ArtifactKind, ProviderCategory, ProviderEvidence, ProviderExplanation, ProviderId,
    ProviderObservation, ProviderOutcome, ProviderRootId, ProviderScanGroup,
};
pub use policy::{validate_provider_observation, ProviderProtection, ProviderResult};
pub use runtimes::*;

#[cfg(test)]
mod tests;
