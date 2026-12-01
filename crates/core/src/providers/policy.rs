use super::{
    catalog, ArtifactKind, ProviderCategory, ProviderEvidence, ProviderExplanation, ProviderId,
    ProviderObservation, ProviderOutcome, ProviderRootId,
};
use crate::scanner::{Coverage, Reclaimability, SafetyLevel, ScanMetrics};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderProtection {
    safety_level: SafetyLevel,
    policy_version: &'static str,
    allowed_actions: &'static [&'static str],
    reclaimability: Reclaimability,
}

impl ProviderProtection {
    pub const fn safety_level(self) -> SafetyLevel {
        self.safety_level
    }

    pub const fn policy_version(self) -> &'static str {
        self.policy_version
    }

    pub const fn allowed_actions(self) -> &'static [&'static str] {
        self.allowed_actions
    }

    pub const fn reclaimability(self) -> Reclaimability {
        self.reclaimability
    }
}

const PROTECTED: ProviderProtection = ProviderProtection {
    safety_level: SafetyLevel::Protected,
    policy_version: "javascript-cache-observation-v1",
    allowed_actions: &[],
    reclaimability: Reclaimability::Unknown,
};

pub(super) const RUNTIME_PROTECTION: ProviderProtection = ProviderProtection {
    policy_version: "node-runtime-observation-v1",
    ..PROTECTED
};

/// Transport values can only be constructed by the core observation policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderResult {
    root_id: ProviderRootId,
    provider_id: ProviderId,
    artifact_kind: ArtifactKind,
    category: ProviderCategory,
    location_label: &'static str,
    outcome: ProviderOutcome,
    evidence: Vec<ProviderEvidence>,
    metrics: Option<ScanMetrics>,
    coverage: Coverage,
    proposed_protection: SafetyLevel,
    validated_protection: ProviderProtection,
    explanation: ProviderExplanation,
    covered_by_root_ids: Vec<ProviderRootId>,
}

impl ProviderResult {
    pub const fn root_id(&self) -> ProviderRootId {
        self.root_id
    }

    pub const fn outcome(&self) -> ProviderOutcome {
        self.outcome
    }

    pub const fn evidence(&self) -> &[ProviderEvidence] {
        self.evidence.as_slice()
    }

    pub const fn metrics(&self) -> Option<&ScanMetrics> {
        self.metrics.as_ref()
    }

    pub const fn coverage(&self) -> Coverage {
        self.coverage
    }

    pub const fn proposed_protection(&self) -> SafetyLevel {
        self.proposed_protection
    }

    pub const fn validated_protection(&self) -> ProviderProtection {
        self.validated_protection
    }

    pub const fn explanation(&self) -> ProviderExplanation {
        self.explanation
    }

    pub const fn covered_by_root_ids(&self) -> &[ProviderRootId] {
        self.covered_by_root_ids.as_slice()
    }
}

/// Publish only measurements with the catalog's evidence and consistent scanner
/// accounting. Protection is independent of evidence, coverage, and the proposal.
pub fn validate_provider_observation(observation: &ProviderObservation) -> ProviderResult {
    use ProviderOutcome::*;

    let spec = observation.root_id.specification();
    let recognized = observation.evidence == Some(spec.evidence);
    let mut result = ProviderResult {
        root_id: spec.root_id,
        provider_id: spec.provider_id,
        artifact_kind: spec.artifact_kind,
        category: spec.category,
        location_label: spec.location_label,
        outcome: observation.outcome,
        evidence: Vec::new(),
        metrics: None,
        coverage: Coverage::Unavailable,
        proposed_protection: SafetyLevel::Protected,
        validated_protection: PROTECTED,
        explanation: match observation.outcome {
            Missing => ProviderExplanation::DefaultLocationMissing,
            Unverified => ProviderExplanation::UnsupportedEvidence,
            Unavailable => ProviderExplanation::MeasurementUnavailable,
            Measured => ProviderExplanation::RecognizedProtectedCache,
            NotAttempted => ProviderExplanation::NotAttempted,
        },
        covered_by_root_ids: Vec::new(),
    };

    if recognized && matches!(observation.outcome, Measured | Unavailable) {
        result.evidence.push(spec.evidence);
    }
    if observation.outcome != Measured {
        return result;
    }
    if !recognized {
        result.outcome = Unverified;
        result.explanation = ProviderExplanation::UnsupportedEvidence;
        return result;
    }

    // First ownership only flows from earlier roots. Iterating over the catalog
    // gives a unique ordered list bounded by the number of known variants.
    let covered_by_root_ids: Vec<_> = catalog()
        .iter()
        .take(spec.root_id as usize)
        .map(|spec| spec.root_id)
        .filter(|root_id| observation.covered_by_root_ids.contains(root_id))
        .collect();
    let valid_metrics = observation.metrics.as_ref().filter(|metrics| {
        consistent_metrics(
            metrics,
            observation.coverage,
            covered_by_root_ids.len() as u64,
        )
    });
    if let Some(metrics) = valid_metrics {
        result.metrics = Some(metrics.clone());
        result.coverage = observation.coverage;
        result.covered_by_root_ids = covered_by_root_ids;
        if observation.proposed_protection == SafetyLevel::Review {
            result.proposed_protection = SafetyLevel::Review;
        }
    } else {
        result.outcome = Unavailable;
        result.explanation = ProviderExplanation::InvalidMeasurement;
    }
    result
}

pub(super) fn consistent_metrics(
    metrics: &ScanMetrics,
    coverage: Coverage,
    covering_roots: u64,
) -> bool {
    use Coverage::*;

    let files = metrics.unique_files.0;
    let measured = metrics.allocation_measured_files.0;
    let unknown = metrics.allocation_unknown_files.0;
    let references = metrics.references_deduplicated.0;

    // If the root directory is already owned, the engine does not walk it.
    let alias_without_descent = covering_roots == 1
        && references == 1
        && files == 0
        && metrics.policy_excluded_entries.0 == 0
        && metrics.unmeasured_entries_lower_bound.0 == 0;
    if measured.checked_add(unknown) != Some(files)
        || (files == 0 && metrics.observed_logical_bytes.0 != 0)
        || (metrics.unique_directories.0 == 0 && !alias_without_descent)
        || covering_roots > references
    {
        return false;
    }

    let logical_consistent = match metrics.logical_coverage {
        CompleteWithinPolicy => {
            metrics.unmeasured_entries_lower_bound.0 == 0
                && metrics.unmeasured_bytes.is_some_and(|bytes| bytes.0 == 0)
        }
        Partial => metrics.unmeasured_bytes.is_none(),
        Unavailable => return false,
    };
    if !logical_consistent {
        return false;
    }

    let may_omit_allocation =
        unknown > 0 || covering_roots > 0 || metrics.logical_coverage == Partial;
    let allocation_consistent = match (metrics.allocated_coverage, metrics.observed_allocated_bytes)
    {
        (CompleteWithinPolicy, Some(bytes)) => {
            metrics.logical_coverage == CompleteWithinPolicy
                && unknown == 0
                && (measured > 0 || bytes.0 == 0)
        }
        (Partial, Some(_)) => measured > 0 && may_omit_allocation,
        (Unavailable, None) => measured == 0 && may_omit_allocation,
        _ => false,
    };
    let expected_coverage = if metrics.allocated_coverage == CompleteWithinPolicy {
        CompleteWithinPolicy
    } else {
        Partial
    };
    allocation_consistent && coverage == expected_coverage
}
