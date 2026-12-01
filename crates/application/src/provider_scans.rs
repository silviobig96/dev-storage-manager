use dev_storage_core::{providers::*, scanner::*};

/// Rust-only worker seam. The coordinator owns the timer, reservation and publication limits.
pub trait DeveloperToolsScanRunner: Send + Sync {
    fn run(
        &self,
        mode: ScanMode,
        control: &ScanControl,
        publish: &mut dyn FnMut(ScanProgress, DeveloperToolsResult),
    ) -> (ScanReport, DeveloperToolsResult);
}

/// A runtime worker publishes only the sealed Node projection.
pub trait NodeRuntimesScanRunner: Send + Sync {
    fn run(
        &self,
        mode: ScanMode,
        control: &ScanControl,
        publish: &mut dyn FnMut(ScanProgress, NodeRuntimesResult),
    ) -> (ScanReport, NodeRuntimesResult);
}

pub struct MetadataProviderRunner {
    discovery: Box<dyn ProviderDiscovery>,
    filesystem: Box<dyn ScanFilesystem>,
}
impl MetadataProviderRunner {
    pub fn new(discovery: Box<dyn ProviderDiscovery>, filesystem: Box<dyn ScanFilesystem>) -> Self {
        Self {
            discovery,
            filesystem,
        }
    }
}

fn observation(id: ProviderRootId, outcome: ProviderOutcome) -> ProviderObservation {
    ProviderObservation {
        root_id: id,
        outcome,
        evidence: None,
        metrics: None,
        coverage: Coverage::Unavailable,
        proposed_protection: SafetyLevel::Protected,
        covered_by_root_ids: vec![],
    }
}

fn discovery_progress(attempts: u64, groups: Vec<RootDiagnostic>) -> ScanProgress {
    ScanProgress {
        workspaces: vec![],
        metrics: crate::scans::empty_metrics(),
        coverage: Coverage::Unavailable,
        diagnostics: groups.into_iter().map(ScanDiagnostic::from).collect(),
        entry_attempts: DecimalQuantity(attempts),
    }
}

fn project(
    discovered: &DeveloperToolsResult,
    measured: RootScanProgress,
) -> (ScanProgress, DeveloperToolsResult) {
    let mut rows = discovered.clone();
    for root in measured.roots {
        let ScanRootKey::Provider(id) = root.key else {
            unreachable!("provider-only scan")
        };
        let mut value = observation(id, ProviderOutcome::NotAttempted);
        if root.metrics.is_some() {
            value.outcome = ProviderOutcome::Measured;
            value.evidence = Some(id.specification().evidence);
            value.proposed_protection = SafetyLevel::Review;
            value.coverage = root.coverage;
            value.metrics = root.metrics;
            value.covered_by_root_ids = root
                .covered_by
                .into_iter()
                .map(|key| match key {
                    ScanRootKey::Provider(id) => id,
                    ScanRootKey::Workspace(_) | ScanRootKey::Runtime(_) => {
                        unreachable!("cache-only scan")
                    }
                })
                .collect();
        } else if root.state == WorkspaceScanState::Unavailable {
            value.outcome = ProviderOutcome::Unavailable;
            value.evidence = Some(id.specification().evidence);
        }
        rows.update(validate_provider_observation(&value));
    }
    let mut progress = ScanProgress {
        workspaces: vec![],
        coverage: measured.coverage,
        metrics: measured.metrics,
        diagnostics: measured
            .diagnostics
            .into_iter()
            .map(ScanDiagnostic::from)
            .collect(),
        entry_attempts: measured.entry_attempts,
    };
    // Missing fixed defaults are normal. Every other unmeasured row leaves a scope gap.
    if progress.coverage != Coverage::Unavailable
        && rows.variants().iter().any(|r| {
            !matches!(
                r.outcome(),
                ProviderOutcome::Measured | ProviderOutcome::Missing
            )
        })
    {
        progress.coverage = Coverage::Partial;
        progress.metrics.logical_coverage = Coverage::Partial;
        progress.metrics.unmeasured_bytes = None;
        if progress.metrics.allocation_measured_files.0 == 0 {
            progress.metrics.allocated_coverage = Coverage::Unavailable;
            progress.metrics.observed_allocated_bytes = None;
        } else {
            progress.metrics.allocated_coverage = Coverage::Partial;
        }
    }
    (progress, rows)
}

impl DeveloperToolsScanRunner for MetadataProviderRunner {
    fn run(
        &self,
        mode: ScanMode,
        control: &ScanControl,
        publish: &mut dyn FnMut(ScanProgress, DeveloperToolsResult),
    ) -> (ScanReport, DeveloperToolsResult) {
        let limits = ScanLimits::for_mode(mode);
        let mut rows = DeveloperToolsResult::pending();
        let mut diagnostics = match ScanDiagnostics::new(limits) {
            Ok(groups) => groups,
            Err(failure) => {
                return (
                    ScanReport {
                        progress: discovery_progress(0, vec![]),
                        state: ScanState::Error,
                        stop_reason: None,
                        failure: Some(failure),
                    },
                    rows,
                )
            }
        };
        let mut roots = Vec::with_capacity(catalog().len());
        let mut budget = DiscoveryBudget::default();
        let mut cutoff = false;
        for spec in catalog() {
            let id = spec.root_id;
            if let Err(reason) = control.checkpoint() {
                control.request_stop(reason);
                break;
            }
            if budget.native_calls_exhausted() {
                cutoff = true;
                if let Err(reason) = diagnostics.record(
                    Some(ScanRootKey::Provider(id)),
                    ScanDiagnosticCode::ProviderProbeLimit,
                    DiagnosticSeverity::Warning,
                ) {
                    control.request_stop(reason);
                }
                break;
            }
            let result = self
                .discovery
                .probe(id, control, &mut budget)
                .and_then(|probe| control.checkpoint().map(|()| probe));
            let probe = match result {
                Ok(probe) => probe,
                Err(reason) => {
                    control.request_stop(reason);
                    break;
                }
            };
            let (outcome, code) = match probe {
                ProviderProbe::Missing => (ProviderOutcome::Missing, None),
                ProviderProbe::Unverified(code) => (ProviderOutcome::Unverified, Some(code)),
                ProviderProbe::Unavailable(code) => (ProviderOutcome::Unavailable, Some(code)),
                ProviderProbe::Verified(proof) if proof.id() == id => {
                    roots.push(ScanRoot::Provider(proof));
                    (ProviderOutcome::NotAttempted, None)
                }
                ProviderProbe::Verified(_) => (
                    ProviderOutcome::Unavailable,
                    Some(ScanDiagnosticCode::RootChanged),
                ),
            };
            rows.update(validate_provider_observation(&observation(id, outcome)));
            if let Some(code) = code {
                if let Err(reason) = diagnostics.record(
                    Some(ScanRootKey::Provider(id)),
                    code,
                    DiagnosticSeverity::Warning,
                ) {
                    control.request_stop(reason);
                    break;
                }
                cutoff |= matches!(
                    code,
                    ScanDiagnosticCode::ProviderProbeLimit
                        | ScanDiagnosticCode::ProviderSampleLimit
                );
            }
            publish(
                discovery_progress(budget.cursor_attempts(), diagnostics.snapshot()),
                rows.clone(),
            );
            if code == Some(ScanDiagnosticCode::ProviderProbeLimit) {
                break;
            }
        }

        if roots.is_empty() || control.checkpoint().is_err() {
            let stop_reason = control
                .checkpoint()
                .err()
                .map(|reason| diagnostics.record_stop(reason));
            let state = if stop_reason == Some(StopReason::Cancelled) {
                ScanState::Cancelled
            } else if stop_reason.is_some() || cutoff {
                ScanState::Partial
            } else if rows
                .variants()
                .iter()
                .all(|r| r.outcome() == ProviderOutcome::Missing)
            {
                ScanState::Completed
            } else {
                ScanState::Error
            };
            let progress = discovery_progress(budget.cursor_attempts(), diagnostics.snapshot());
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
        let report = scan_roots_with_diagnostics(
            roots,
            limits,
            self.filesystem.as_ref(),
            control,
            budget.cursor_attempts(),
            diagnostics,
            &mut |measured| {
                let (progress, values) = project(&rows, measured);
                publish(progress, values);
            },
        );
        let (progress, rows) = project(&rows, report.progress);
        let state = match report.state {
            ScanState::Completed if progress.coverage == Coverage::Partial => ScanState::Partial,
            ScanState::Error if cutoff && report.failure.is_none() => ScanState::Partial,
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

#[cfg(test)]
mod tests;

mod runtimes;
pub use runtimes::{project_runtime_progress, MetadataRuntimeRunner, RuntimeProjectionError};
