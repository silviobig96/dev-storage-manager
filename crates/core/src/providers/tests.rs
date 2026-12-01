use super::{
    catalog, validate_provider_observation, ArtifactKind, ProviderCategory, ProviderEvidence,
    ProviderExplanation, ProviderId, ProviderMarker, ProviderObservation, ProviderOutcome,
    ProviderRootId,
};
use crate::scanner::{Coverage, DecimalQuantity, SafetyLevel, ScanMetrics, ScanMode};
use crate::Platform;
use serde_json::json;

#[test]
fn provider_catalog_is_fixed_and_mode_compatible() {
    let catalog = catalog();
    assert_eq!(
        catalog.each_ref().map(|spec| (
            spec.root_id,
            spec.provider_id,
            spec.artifact_kind,
            spec.components
        )),
        [
            (
                ProviderRootId::NpmCacache,
                ProviderId::Npm,
                ArtifactKind::PackageCache,
                &[".npm", "_cacache", "content-v2"][..]
            ),
            (
                ProviderRootId::YarnClassicV6,
                ProviderId::Yarn,
                ArtifactKind::PackageCache,
                &["Library", "Caches", "Yarn", "v6"][..]
            ),
            (
                ProviderRootId::YarnModernGlobal,
                ProviderId::Yarn,
                ArtifactKind::PackageCache,
                &[".yarn", "berry", "cache"][..]
            ),
            (
                ProviderRootId::PnpmStoreV10,
                ProviderId::Pnpm,
                ArtifactKind::PackageStore,
                &["Library", "pnpm", "store", "v10", "files"][..]
            ),
            (
                ProviderRootId::PnpmStoreV11,
                ProviderId::Pnpm,
                ArtifactKind::PackageStore,
                &["Library", "pnpm", "store", "v11", "files"][..]
            ),
        ]
    );
    assert_eq!(
        catalog.each_ref().map(|spec| spec.marker),
        [
            ProviderMarker::SiblingDirectory("index-v5"),
            ProviderMarker::YarnClassicPackage,
            ProviderMarker::YarnModernArchive,
            ProviderMarker::SiblingDirectory("index"),
            ProviderMarker::SiblingMaterializedFile("index.db"),
        ]
    );
    for spec in catalog {
        assert_eq!(spec.category, ProviderCategory::JavaScriptPackageStorage);
        assert_eq!(spec.platform, Platform::MacOs);
        assert_eq!(spec.modes, [ScanMode::Quick, ScanMode::Deep]);
        assert_eq!(spec.root_id.specification(), spec);
        assert_eq!(
            spec.location_label,
            format!("~/{}", spec.components.join("/"))
        );
    }
    assert_eq!(
        serde_json::to_value(catalog.each_ref().map(|spec| spec.root_id)).unwrap(),
        json!([
            "npm_cacache",
            "yarn_classic_v6",
            "yarn_modern_global",
            "pnpm_store_v10",
            "pnpm_store_v11"
        ])
    );
    assert_eq!(
        serde_json::to_value([ProviderId::Npm, ProviderId::Yarn, ProviderId::Pnpm]).unwrap(),
        json!(["npm", "yarn", "pnpm"])
    );
    assert_eq!(
        serde_json::to_value(catalog[0].category).unwrap(),
        json!("javascript.package_storage")
    );
}

fn empty_metrics() -> ScanMetrics {
    ScanMetrics {
        observed_logical_bytes: DecimalQuantity(0),
        observed_allocated_bytes: Some(DecimalQuantity(0)),
        unique_files: DecimalQuantity(0),
        unique_directories: DecimalQuantity(1),
        references_deduplicated: DecimalQuantity(0),
        allocation_measured_files: DecimalQuantity(0),
        allocation_unknown_files: DecimalQuantity(0),
        policy_excluded_entries: DecimalQuantity(0),
        unmeasured_entries_lower_bound: DecimalQuantity(0),
        unmeasured_bytes: Some(DecimalQuantity(0)),
        logical_coverage: Coverage::CompleteWithinPolicy,
        allocated_coverage: Coverage::CompleteWithinPolicy,
    }
}

fn measured(root_id: ProviderRootId, evidence: ProviderEvidence) -> ProviderObservation {
    ProviderObservation {
        root_id,
        outcome: ProviderOutcome::Measured,
        evidence: Some(evidence),
        metrics: Some(empty_metrics()),
        coverage: Coverage::CompleteWithinPolicy,
        proposed_protection: SafetyLevel::Review,
        covered_by_root_ids: Vec::new(),
    }
}

#[test]
fn provider_protection_is_absorbing() {
    let mut observation = measured(ProviderRootId::NpmCacache, ProviderEvidence::NpmIndexV5);
    let expected = json!({
        "safetyLevel": "protected",
        "policyVersion": "javascript-cache-observation-v1",
        "allowedActions": [],
        "reclaimability": "unknown",
    });
    let result = validate_provider_observation(&observation);
    let json = serde_json::to_value(result).unwrap();
    assert_eq!(json["proposedProtection"], "review");
    assert_eq!(json["validatedProtection"], expected);
    assert_eq!(json["outcome"], "measured");
    assert_eq!(json["locationLabel"], "~/.npm/_cacache/content-v2");
    assert_eq!(json["evidence"], json!(["npm_index_v5"]));
    assert_eq!(json["metrics"]["observedLogicalBytes"], "0");
    assert_eq!(json["metrics"]["observedAllocatedBytes"], "0");

    for proposal in [SafetyLevel::Safe, SafetyLevel::Protected] {
        observation.proposed_protection = proposal;
        let pinned = serde_json::to_value(validate_provider_observation(&observation)).unwrap();
        assert_eq!(pinned["proposedProtection"], "protected");
        assert_eq!(pinned["validatedProtection"], expected);
        assert_eq!(pinned["metrics"], json["metrics"]);
    }

    for (outcome, expected_outcome, explanation) in [
        (
            ProviderOutcome::Missing,
            "missing",
            "default_location_missing",
        ),
        (
            ProviderOutcome::Unverified,
            "unverified",
            "unsupported_evidence",
        ),
        (
            ProviderOutcome::Unavailable,
            "unavailable",
            "measurement_unavailable",
        ),
        (
            ProviderOutcome::NotAttempted,
            "not_attempted",
            "not_attempted",
        ),
    ] {
        observation.outcome = outcome;
        observation.evidence = None;
        observation.proposed_protection = SafetyLevel::Review;
        let unavailable =
            serde_json::to_value(validate_provider_observation(&observation)).unwrap();
        assert_eq!(unavailable["outcome"], expected_outcome);
        assert_eq!(unavailable["explanation"], explanation);
        assert_eq!(unavailable["proposedProtection"], "protected");
        assert_eq!(unavailable["validatedProtection"], expected);
        assert!(unavailable["metrics"].is_null());
        assert_eq!(unavailable["coverage"], "unavailable");
    }
}

#[test]
fn provider_rejects_mismatched_evidence_and_inconsistent_measurements() {
    let observation = measured(
        ProviderRootId::NpmCacache,
        ProviderEvidence::PnpmIndexDatabase,
    );
    let rejected = serde_json::to_value(validate_provider_observation(&observation)).unwrap();
    assert_eq!(rejected["outcome"], "unverified");
    assert!(rejected["metrics"].is_null());
    assert_eq!(rejected["evidence"], json!([]));
    assert_eq!(rejected["proposedProtection"], "protected");

    assert!(serde_json::from_value::<ProviderRootId>(json!("/outside/cache")).is_err());

    let mut observation = measured(ProviderRootId::NpmCacache, ProviderEvidence::NpmIndexV5);
    for metrics in [
        None,
        Some(ScanMetrics {
            observed_logical_bytes: DecimalQuantity(17),
            ..empty_metrics()
        }),
        Some(ScanMetrics {
            logical_coverage: Coverage::Unavailable,
            ..empty_metrics()
        }),
        Some(ScanMetrics {
            observed_allocated_bytes: None,
            ..empty_metrics()
        }),
        Some(ScanMetrics {
            unique_files: DecimalQuantity(1),
            ..empty_metrics()
        }),
        Some(ScanMetrics {
            unmeasured_entries_lower_bound: DecimalQuantity(1),
            ..empty_metrics()
        }),
    ] {
        observation.metrics = metrics;
        let rejected = validate_provider_observation(&observation);
        assert_eq!(rejected.outcome(), ProviderOutcome::Unavailable);
        assert_eq!(
            rejected.explanation(),
            ProviderExplanation::InvalidMeasurement
        );
        assert_eq!(rejected.metrics(), None);
        assert_eq!(rejected.coverage(), Coverage::Unavailable);
    }

    observation.metrics = Some(empty_metrics());
    observation.coverage = Coverage::Unavailable;
    let rejected = validate_provider_observation(&observation);
    assert_eq!(rejected.outcome(), ProviderOutcome::Unavailable);
    assert_eq!(rejected.metrics(), None);
}

#[test]
fn provider_preserves_deduplicated_and_partial_observations() {
    let mut observation = measured(
        ProviderRootId::PnpmStoreV10,
        ProviderEvidence::PnpmIndexDirectory,
    );
    observation.covered_by_root_ids = vec![
        ProviderRootId::PnpmStoreV11,
        ProviderRootId::NpmCacache,
        ProviderRootId::PnpmStoreV10,
        ProviderRootId::NpmCacache,
    ];
    observation.metrics = Some(ScanMetrics {
        unique_directories: DecimalQuantity(0),
        references_deduplicated: DecimalQuantity(1),
        ..empty_metrics()
    });
    let deduplicated = serde_json::to_value(validate_provider_observation(&observation)).unwrap();
    assert_eq!(deduplicated["coverage"], "complete_within_policy");
    assert_eq!(deduplicated["coveredByRootIds"], json!(["npm_cacache"]));
    assert_eq!(deduplicated["metrics"]["observedLogicalBytes"], "0");
    assert_eq!(deduplicated["metrics"]["referencesDeduplicated"], "1");

    observation.coverage = Coverage::Partial;
    observation.metrics = Some(ScanMetrics {
        unique_directories: DecimalQuantity(0),
        references_deduplicated: DecimalQuantity(1),
        unmeasured_bytes: None,
        logical_coverage: Coverage::Partial,
        allocated_coverage: Coverage::Unavailable,
        observed_allocated_bytes: None,
        ..empty_metrics()
    });
    let partial = serde_json::to_value(validate_provider_observation(&observation)).unwrap();
    assert_eq!(partial["outcome"], "measured");
    assert_eq!(partial["coverage"], "partial");
    assert_eq!(
        partial["coveredByRootIds"],
        deduplicated["coveredByRootIds"]
    );
    assert_eq!(partial["metrics"]["observedLogicalBytes"], "0");
    assert!(partial["metrics"]["observedAllocatedBytes"].is_null());
}

#[test]
fn provider_rejects_allocation_gaps_without_an_omission() {
    let mut observation = measured(
        ProviderRootId::YarnClassicV6,
        ProviderEvidence::YarnClassicPackage,
    );
    observation.coverage = Coverage::Partial;
    observation.metrics = Some(ScanMetrics {
        unique_files: DecimalQuantity(1),
        allocation_measured_files: DecimalQuantity(1),
        allocated_coverage: Coverage::Partial,
        ..empty_metrics()
    });
    assert_eq!(validate_provider_observation(&observation).metrics(), None);
}

#[test]
fn provider_rejects_unique_bytes_on_fully_deduplicated_root() {
    let mut observation = measured(
        ProviderRootId::YarnClassicV6,
        ProviderEvidence::YarnClassicPackage,
    );
    observation.covered_by_root_ids = vec![ProviderRootId::NpmCacache];
    observation.metrics = Some(ScanMetrics {
        unique_directories: DecimalQuantity(0),
        unique_files: DecimalQuantity(1),
        allocation_measured_files: DecimalQuantity(1),
        references_deduplicated: DecimalQuantity(1),
        observed_logical_bytes: DecimalQuantity(4096),
        ..empty_metrics()
    });
    assert_eq!(validate_provider_observation(&observation).metrics(), None);
}
