use super::*;
use RuntimeLayout::*;

use crate::runtime_test_fixture::proof;

fn discovered(proofs: &[RuntimeRootProof]) -> NodeRuntimesResult {
    let mut result = NodeRuntimesResult::pending();
    for layout in RuntimeLayout::ALL {
        result.set_location(layout, RuntimeLocationOutcome::Checked, Default::default());
    }
    for proof in proofs {
        assert!(result.update(validate_runtime_observation(
            proof,
            &RuntimeObservation::NotAttempted
        )));
    }
    result
}

fn empty_root() -> ScanMetrics {
    ScanMetrics {
        observed_logical_bytes: DecimalQuantity(0),
        observed_allocated_bytes: Some(DecimalQuantity(0)),
        allocation_measured_files: DecimalQuantity(0),
        allocation_unknown_files: DecimalQuantity(0),
        unique_files: DecimalQuantity(0),
        unique_directories: DecimalQuantity(1),
        policy_excluded_entries: DecimalQuantity(0),
        references_deduplicated: DecimalQuantity(0),
        unmeasured_entries_lower_bound: DecimalQuantity(0),
        unmeasured_bytes: Some(DecimalQuantity(0)),
        logical_coverage: Coverage::CompleteWithinPolicy,
        allocated_coverage: Coverage::CompleteWithinPolicy,
    }
}

fn file(bytes: u64, allocation: Option<u64>) -> ScanMetrics {
    ScanMetrics {
        unique_files: DecimalQuantity(1),
        observed_logical_bytes: DecimalQuantity(bytes),
        observed_allocated_bytes: allocation.map(DecimalQuantity),
        allocation_measured_files: DecimalQuantity(u64::from(allocation.is_some())),
        allocation_unknown_files: DecimalQuantity(u64::from(allocation.is_none())),
        allocated_coverage: if allocation.is_some() {
            Coverage::CompleteWithinPolicy
        } else {
            Coverage::Unavailable
        },
        ..empty_root()
    }
}

fn row(
    proof: &RuntimeRootProof,
    metrics: Option<ScanMetrics>,
    covered_by: &[RuntimeVersionKey],
) -> RootScanResult {
    let coverage = match &metrics {
        None => Coverage::Unavailable,
        Some(m)
            if m.allocated_coverage == Coverage::CompleteWithinPolicy
                && m.logical_coverage == Coverage::CompleteWithinPolicy =>
        {
            Coverage::CompleteWithinPolicy
        }
        Some(_) => Coverage::Partial,
    };
    RootScanResult {
        key: ScanRootKey::Runtime(proof.key()),
        coverage,
        metrics,
        state: match coverage {
            Coverage::Unavailable => WorkspaceScanState::Pending,
            Coverage::Partial => WorkspaceScanState::Partial,
            Coverage::CompleteWithinPolicy => WorkspaceScanState::Completed,
        },
        covered_by: covered_by
            .iter()
            .copied()
            .map(ScanRootKey::Runtime)
            .collect(),
    }
}

fn progress(roots: Vec<RootScanResult>, metrics: ScanMetrics) -> RootScanProgress {
    RootScanProgress {
        roots,
        metrics,
        coverage: Coverage::Partial,
        diagnostics: vec![],
        entry_attempts: DecimalQuantity(73),
    }
}

#[test]
fn scan_runtime_totals_distinguish_shared_empty_partial_and_unmeasured_rows() {
    let proofs = [
        proof(NvmDefault, 22),
        proof(FnmXdgDefault, 22),
        proof(FnmLegacyHome, 22),
        proof(FnmAppleData, 18),
        proof(VoltaDefault, 22),
    ];
    let owner = proofs[0].key();
    let shared = ScanMetrics {
        unique_directories: DecimalQuantity(0),
        references_deduplicated: DecimalQuantity(1),
        ..empty_root()
    };
    let roots = vec![
        row(&proofs[0], Some(file(11, Some(256))), &[]),
        row(&proofs[1], Some(shared), &[owner]),
        row(&proofs[2], Some(empty_root()), &[]),
        row(&proofs[3], Some(file(7, None)), &[]),
        row(&proofs[4], None, &[]),
    ];
    let totals = ScanMetrics {
        observed_logical_bytes: DecimalQuantity(18),
        observed_allocated_bytes: Some(DecimalQuantity(256)),
        unique_files: DecimalQuantity(2),
        unique_directories: DecimalQuantity(3),
        allocation_measured_files: DecimalQuantity(1),
        allocation_unknown_files: DecimalQuantity(1),
        references_deduplicated: DecimalQuantity(1),
        allocated_coverage: Coverage::Partial,
        logical_coverage: Coverage::Partial,
        unmeasured_bytes: None,
        ..empty_root()
    };
    let (progress, result) =
        project_runtime_progress(&discovered(&proofs), progress(roots, totals.clone())).unwrap();
    assert_eq!(progress.metrics, totals);
    assert_eq!(progress.entry_attempts.0, 73);
    let [nvm, fnm, volta] = result.managers();
    assert_eq!(nvm.metrics().unwrap(), &file(11, Some(256)));
    let version = &fnm.versions()[0];
    assert_eq!(version.covered_by(), &[owner]);
    assert_eq!(
        version.metrics().unwrap().observed_allocated_bytes,
        Some(DecimalQuantity(0))
    );
    assert_eq!(fnm.versions()[1].metrics().unwrap(), &empty_root());
    assert!(fnm.versions()[1].covered_by().is_empty());
    let aggregate = fnm.metrics().unwrap();
    assert_eq!(aggregate.observed_logical_bytes.0, 7);
    assert_eq!(aggregate.references_deduplicated.0, 1);
    assert_eq!(aggregate.observed_allocated_bytes, Some(DecimalQuantity(0)));
    assert_eq!(aggregate.logical_coverage, Coverage::CompleteWithinPolicy);
    assert_eq!(aggregate.allocated_coverage, Coverage::Partial);
    assert_eq!(
        volta.versions()[0].outcome(),
        RuntimeVersionOutcome::NotAttempted
    );
    assert!(volta.versions()[0].metrics().is_none() && volta.metrics().is_none());
}

#[test]
fn scan_runtime_manager_preserves_allocation_unknown_and_discovery_gaps() {
    let proofs = [proof(FnmXdgDefault, 20)];
    let mut discovery = discovered(&proofs);
    let scan = || {
        progress(
            vec![row(&proofs[0], Some(file(13, None)), &[])],
            file(13, None),
        )
    };
    let (_, result) = project_runtime_progress(&discovery, scan()).unwrap();
    let metrics = result.managers()[1].metrics().unwrap();
    assert_eq!(metrics.logical_coverage, Coverage::CompleteWithinPolicy);
    assert_eq!(metrics.allocated_coverage, Coverage::Unavailable);
    assert_eq!(metrics.observed_allocated_bytes, None);
    discovery.set_location(
        FnmAppleData,
        RuntimeLocationOutcome::Limited,
        RuntimeLocationCounts {
            capped_candidates: DecimalQuantity(1),
            ..Default::default()
        },
    );
    let (progress, result) = project_runtime_progress(&discovery, scan()).unwrap();
    let metrics = result.managers()[1].metrics().unwrap();
    assert_eq!(metrics.logical_coverage, Coverage::Partial);
    assert_eq!(metrics.unmeasured_bytes, None);
    assert_eq!(progress.metrics.logical_coverage, Coverage::Partial);
    assert_eq!(progress.metrics.observed_allocated_bytes, None);
}

#[test]
fn scan_runtime_manager_overflow_never_publishes_a_complete_aggregate() {
    let proofs = [proof(NvmDefault, 2), proof(NvmDefault, 1)];
    let roots = vec![
        row(&proofs[0], Some(file(u64::MAX, Some(0))), &[]),
        row(&proofs[1], Some(file(1, Some(0))), &[]),
    ];
    let result = project_runtime_progress(&discovered(&proofs), progress(roots, empty_root()));
    assert!(matches!(
        result,
        Err(RuntimeProjectionError::Stopped(
            StopReason::QuantityOverflow
        ))
    ));
}

#[test]
fn scan_runtime_invalid_measured_rows_cannot_publish_unattributed_bytes() {
    let proofs = [
        proof(NvmDefault, 5),
        proof(FnmLegacyHome, 3),
        proof(VoltaDefault, 2),
    ];
    let absent = proof(NvmDefault, 99).key();
    for (owner, inconsistent) in [
        (absent, false),
        (proofs[1].key(), false),
        (proofs[0].key(), true),
    ] {
        let mut metrics = file(60, Some(32));
        metrics.references_deduplicated = DecimalQuantity(1);
        if inconsistent {
            metrics.unique_files = DecimalQuantity(0);
        }
        let roots = vec![
            row(&proofs[0], Some(file(40, Some(16))), &[]),
            row(&proofs[1], None, &[]),
            row(&proofs[2], Some(metrics), &[owner]),
        ];
        let projected =
            project_runtime_progress(&discovered(&proofs), progress(roots, file(100, Some(48))));
        assert!(matches!(
            projected,
            Err(RuntimeProjectionError::InvalidScope)
        ));
    }
}

#[test]
fn scan_runtime_parent_change_qualifies_the_location_and_retains_earlier_versions() {
    let proofs = [proof(NvmDefault, 3), proof(NvmDefault, 2)];
    let mut gaps = ScanDiagnostics::new(ScanLimits::for_mode(ScanMode::Quick)).unwrap();
    gaps.record(
        Some(ScanRootKey::Runtime(proofs[1].key())),
        ScanDiagnosticCode::RuntimeParentChanged,
        DiagnosticSeverity::Warning,
    )
    .unwrap();
    let mut rejected = row(&proofs[1], None, &[]);
    rejected.state = WorkspaceScanState::Unavailable;
    let mut update = progress(
        vec![row(&proofs[0], Some(empty_root()), &[]), rejected],
        empty_root(),
    );
    update.diagnostics = gaps.snapshot();
    let (progress, result) = project_runtime_progress(&discovered(&proofs), update).unwrap();
    let manager = &result.managers()[0];
    assert_eq!(
        manager.locations()[0].outcome(),
        RuntimeLocationOutcome::Unavailable
    );
    assert_eq!(
        manager.versions()[0].outcome(),
        RuntimeVersionOutcome::Measured
    );
    assert_eq!(
        manager.versions()[1].outcome(),
        RuntimeVersionOutcome::Unavailable
    );
    assert_eq!(
        manager.metrics().unwrap().logical_coverage,
        Coverage::Partial
    );
    assert_eq!(progress.coverage, Coverage::Partial);
}

#[test]
fn scan_runtime_duplicate_or_contradictory_slots_cannot_overwrite_ownership() {
    let proofs = [proof(NvmDefault, 3), proof(VoltaDefault, 2)];
    let owner = row(&proofs[0], Some(file(40, Some(16))), &[]);
    let mut alias_metrics = file(60, Some(32));
    alias_metrics.references_deduplicated = DecimalQuantity(1);
    let alias = row(&proofs[1], Some(alias_metrics), &[proofs[0].key()]);
    let mut unavailable = alias.clone();
    unavailable.state = WorkspaceScanState::Unavailable;
    for roots in [
        vec![owner.clone(), alias.clone(), row(&proofs[0], None, &[])],
        vec![owner.clone(), unavailable],
        vec![owner, row(&proofs[1], None, &[proofs[0].key()])],
    ] {
        let projected =
            project_runtime_progress(&discovered(&proofs), progress(roots, file(100, Some(48))));
        assert!(matches!(
            projected,
            Err(RuntimeProjectionError::InvalidScope)
        ));
    }
}
