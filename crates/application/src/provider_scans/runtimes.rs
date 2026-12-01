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
            None if root.state == WorkspaceScanState::Unavailable => {
                RuntimeObservation::Unavailable
            }
            None => RuntimeObservation::NotAttempted,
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
