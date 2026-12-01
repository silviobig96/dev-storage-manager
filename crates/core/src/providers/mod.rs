//! Fixed JavaScript cache observations and their read-only reporting policy.

mod catalog;
mod model;
mod policy;

pub use catalog::{catalog, ProviderMarker, ProviderSpec};
pub use model::{
    ArtifactKind, ProviderCategory, ProviderEvidence, ProviderExplanation, ProviderId,
    ProviderObservation, ProviderOutcome, ProviderRootId,
};
pub use policy::{validate_provider_observation, ProviderProtection, ProviderResult};

#[cfg(test)]
mod tests;
