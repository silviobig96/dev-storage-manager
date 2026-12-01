use crate::scanner::{Coverage, SafetyLevel, ScanMetrics};
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderScanGroup {
    #[serde(rename = "javascript_caches")]
    JavaScriptCaches,
    NodeRuntimes,
}

impl<'de> Deserialize<'de> for ProviderScanGroup {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match String::deserialize(deserializer)?.as_str() {
            "javascript_caches" => Ok(Self::JavaScriptCaches),
            "node_runtimes" => Ok(Self::NodeRuntimes),
            value => Err(serde::de::Error::unknown_variant(
                value,
                &["javascript_caches", "node_runtimes"],
            )),
        }
    }
}

/// Discriminants follow the fixed probing and first-owner accounting order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderRootId {
    NpmCacache,
    YarnClassicV6,
    YarnModernGlobal,
    PnpmStoreV10,
    PnpmStoreV11,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderId {
    Npm,
    Yarn,
    Pnpm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactKind {
    PackageCache,
    PackageStore,
    NodeRuntimeDirectory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ProviderCategory {
    #[serde(rename = "javascript.package_storage")]
    JavaScriptPackageStorage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderOutcome {
    Missing,
    Unverified,
    Unavailable,
    Measured,
    NotAttempted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderEvidence {
    NpmIndexV5,
    YarnClassicPackage,
    YarnModernArchive,
    PnpmIndexDirectory,
    PnpmIndexDatabase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderExplanation {
    DefaultLocationMissing,
    UnsupportedEvidence,
    MeasurementUnavailable,
    RecognizedProtectedCache,
    NotAttempted,
    InvalidMeasurement,
}

/// Internal observations carry finite codes and shared-engine measurement facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderObservation {
    pub root_id: ProviderRootId,
    pub outcome: ProviderOutcome,
    pub evidence: Option<ProviderEvidence>,
    pub metrics: Option<ScanMetrics>,
    pub coverage: Coverage,
    pub proposed_protection: SafetyLevel,
    pub covered_by_root_ids: Vec<ProviderRootId>,
}
