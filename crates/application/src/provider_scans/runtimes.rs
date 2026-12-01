use super::*;

/// A Rust-only projection failure. An invalid root indicates a mismatched
/// discovery result. No aggregate can be published from either failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeProjectionError {
    InvalidScope,
    Stopped(StopReason),
}

/// Project scanner slots onto versions already admitted during discovery.
pub fn project_runtime_progress(
    discovered: &NodeRuntimesResult,
    measured: RootScanProgress,
) -> Result<(ScanProgress, NodeRuntimesResult), RuntimeProjectionError> {
    // Engine publications carry one slot for each selected proof in first-owner
    // order. Initialization failures may return no slots and no observations.
    let selected = discovered
        .managers()
        .iter()
        .flat_map(|manager| manager.versions())
        .map(|version| ScanRootKey::Runtime(version.key()));
    if !measured.roots.is_empty() && !measured.roots.iter().map(|root| root.key).eq(selected) {
        return Err(RuntimeProjectionError::InvalidScope);
    }
    let mut result = discovered.clone();
    for root in measured.roots {
        let ScanRootKey::Runtime(key) = root.key else {
            return Err(RuntimeProjectionError::InvalidScope);
        };
        let has_metrics = root.metrics.is_some();
        let state_consistent = match root.state {
            WorkspaceScanState::Pending
            | WorkspaceScanState::Validating
            | WorkspaceScanState::Unavailable => !has_metrics,
            WorkspaceScanState::Completed | WorkspaceScanState::Running => has_metrics,
            WorkspaceScanState::Partial | WorkspaceScanState::Cancelled => true,
        };
        if !state_consistent
            || (!has_metrics
                && (root.coverage != Coverage::Unavailable || !root.covered_by.is_empty()))
        {
            return Err(RuntimeProjectionError::InvalidScope);
        }
        let observation = match root.metrics {
            Some(metrics) => {
                let covered_by = root
                    .covered_by
                    .into_iter()
                    .map(|owner| match owner {
                        ScanRootKey::Runtime(owner) => Ok(owner),
                        _ => Err(RuntimeProjectionError::InvalidScope),
                    })
                    .collect::<Result<_, _>>()?;
                RuntimeObservation::Measured {
                    metrics,
                    coverage: root.coverage,
                    covered_by,
                }
            }
            None if matches!(
                root.state,
                WorkspaceScanState::Pending | WorkspaceScanState::Validating
            ) =>
            {
                RuntimeObservation::NotAttempted
            }
            None => RuntimeObservation::Unavailable,
        };
        if !result.apply_measurement(key, &observation) {
            return Err(RuntimeProjectionError::InvalidScope);
        }
    }
    for group in &measured.diagnostics {
        if group.code == ScanDiagnosticCode::RuntimeParentChanged {
            let layout = match group.scope {
                DiagnosticScope::Root(ScanRootKey::Runtime(key)) => key.layout(),
                DiagnosticScope::RuntimeLayout(layout) => layout,
                _ => continue,
            };
            let location = result.managers()[layout.manager() as usize]
                .locations()
                .iter()
                .find(|l| l.layout() == layout)
                .expect("fixed catalog layout");
            // A discovery cutoff remains visible as the primary location outcome.
            if location.outcome() != RuntimeLocationOutcome::Limited {
                result.set_location(
                    layout,
                    RuntimeLocationOutcome::Unavailable,
                    location.counts(),
                );
            }
        }
    }
    result
        .aggregate_managers()
        .map_err(RuntimeProjectionError::Stopped)?;
    let mut progress = ScanProgress {
        workspaces: vec![],
        metrics: measured.metrics,
        coverage: measured.coverage,
        diagnostics: measured
            .diagnostics
            .into_iter()
            .map(ScanDiagnostic::from)
            .collect(),
        entry_attempts: measured.entry_attempts,
    };
    if result
        .managers()
        .iter()
        .all(|manager| manager.metrics().is_none())
    {
        progress.metrics = crate::scans::empty_metrics();
        progress.coverage = Coverage::Unavailable;
    } else if result
        .managers()
        .iter()
        .any(RuntimeManagerResult::has_scope_gap)
    {
        progress.metrics.mark_scope_gap();
        progress.coverage = Coverage::Partial;
    }
    Ok((progress, result))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod fixture_tests;

pub struct MetadataRuntimeRunner {
    discovery: Box<dyn RuntimeDiscovery>,
}
impl MetadataRuntimeRunner {
    pub fn new(discovery: Box<dyn RuntimeDiscovery>) -> Self {
        Self { discovery }
    }
}
fn failed_runtime_scan(
    progress: ScanProgress,
    rows: NodeRuntimesResult,
    failure: ScanFailure,
) -> (ScanReport, NodeRuntimesResult) {
    (
        ScanReport {
            progress,
            state: ScanState::Error,
            stop_reason: None,
            failure: Some(failure),
        },
        rows,
    )
}

impl NodeRuntimesScanRunner for MetadataRuntimeRunner {
    fn run(
        &self,
        mode: ScanMode,
        control: &ScanControl,
        publish: &mut dyn FnMut(ScanProgress, NodeRuntimesResult),
    ) -> (ScanReport, NodeRuntimesResult) {
        let limits = ScanLimits::for_mode(mode);
        let mut rows = NodeRuntimesResult::pending();
        let mut diagnostics = match ScanDiagnostics::new(limits) {
            Ok(diagnostics) => diagnostics,
            Err(failure) => {
                return failed_runtime_scan(discovery_progress(0, vec![]), rows, failure)
            }
        };
        let mut budget = DiscoveryBudget::runtime_discovery();
        let found = self
            .discovery
            .discover(control, &mut budget, &mut diagnostics);
        let mut limited = false;
        for (layout, location) in RuntimeLayout::ALL.into_iter().zip(found.locations) {
            limited |= location.outcome == RuntimeLocationOutcome::Limited;
            rows.set_location(layout, location.outcome, location.counts);
        }
        let attempts = budget.cursor_attempts();
        let invalid = ScanFailure {
            code: ScanErrorCode::InvalidRequest,
        };
        for proof in &found.proofs {
            if !rows.update(validate_runtime_observation(
                proof,
                &RuntimeObservation::NotAttempted,
            )) {
                return failed_runtime_scan(
                    discovery_progress(attempts, diagnostics.snapshot()),
                    rows,
                    invalid,
                );
            }
        }
        if let Some(reason) = found.stop_reason {
            control.request_stop(reason);
        }
        if found.proofs.is_empty() || control.checkpoint().is_err() {
            let stop_reason = control
                .checkpoint()
                .err()
                .map(|r| diagnostics.record_stop(r));
            let state = match stop_reason {
                Some(StopReason::Cancelled) => ScanState::Cancelled,
                Some(_) => ScanState::Partial,
                None if limited => ScanState::Partial,
                None if rows
                    .managers()
                    .iter()
                    .any(RuntimeManagerResult::has_scope_gap) =>
                {
                    ScanState::Error
                }
                None => ScanState::Completed,
            };
            let progress = discovery_progress(attempts, diagnostics.snapshot());
            return (
                ScanReport {
                    progress,
                    state,
                    stop_reason,
                    failure: None,
                },
                rows,
            );
        }

        let mut last = (
            discovery_progress(attempts, diagnostics.snapshot()),
            rows.clone(),
        );
        publish(last.0.clone(), last.1.clone());
        let roots = found.proofs.into_iter().map(ScanRoot::Runtime).collect();
        let report = scan_roots_with_diagnostics(
            roots,
            limits,
            self.discovery.as_ref(),
            control,
            attempts,
            diagnostics,
            &mut |update| match project_runtime_progress(&rows, update) {
                Ok(value) => {
                    last = value;
                    publish(last.0.clone(), last.1.clone());
                }
                Err(RuntimeProjectionError::Stopped(reason)) => {
                    control.request_stop(reason);
                }
                Err(RuntimeProjectionError::InvalidScope) => {}
            },
        );
        let issued = report.progress.entry_attempts;
        let (progress, rows) = match project_runtime_progress(&rows, report.progress) {
            Ok(value) => value,
            Err(error) => {
                // Never publish the metrics of a rejected projection. Keep the
                // last validated rows and include every already issued attempt.
                last.0.entry_attempts = issued;
                if last.0.coverage != Coverage::Unavailable {
                    last.0.coverage = Coverage::Partial;
                    last.0.metrics.mark_scope_gap();
                }
                return match error {
                    RuntimeProjectionError::InvalidScope => {
                        failed_runtime_scan(last.0, last.1, invalid)
                    }
                    RuntimeProjectionError::Stopped(reason) => (
                        ScanReport {
                            progress: last.0,
                            state: ScanState::Partial,
                            stop_reason: Some(control.request_stop(reason)),
                            failure: None,
                        },
                        last.1,
                    ),
                };
            }
        };
        let state = match report.state {
            ScanState::Completed if progress.coverage == Coverage::Partial => ScanState::Partial,
            ScanState::Error if limited && report.failure.is_none() => ScanState::Partial,
            other => other,
        };
        (
            ScanReport {
                progress,
                state,
                stop_reason: report.stop_reason,
                failure: report.failure,
            },
            rows,
        )
    }
}
