//! Bounded metadata-only DFS; the service owns session finalization and DTO publication.
use super::*;
use crate::workspaces::{StoredWorkspace, WorkspaceId, WorkspaceRecord};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Values must never go backwards. Share this clock with the coordinator.
pub trait MonotonicClock: Send + Sync {
    fn now(&self) -> Duration;
}
struct SystemClock(Instant);
impl MonotonicClock for SystemClock {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }
}

/// Create at session acceptance, before validation, with the same mode as scan.
/// A stop request never means native work or descriptor cleanup has finished.
pub struct ScanControl {
    clock: Arc<dyn MonotonicClock>,
    deadline: Duration,
    stop: Mutex<Option<StopReason>>,
}
impl ScanControl {
    pub fn new(mode: ScanMode) -> Self {
        Self::with_clock(mode, Arc::new(SystemClock(Instant::now())))
    }
    pub fn with_clock(mode: ScanMode, clock: Arc<dyn MonotonicClock>) -> Self {
        let deadline = clock.now().saturating_add(Duration::from_millis(
            ScanLimits::for_mode(mode).max_elapsed_millis(),
        ));
        Self {
            clock,
            deadline,
            stop: Mutex::new(None),
        }
    }
    /// First requested/observed stop wins. Terminal races belong to the service mutex.
    pub fn request_stop(&self, reason: StopReason) -> StopReason {
        let mut stop = self
            .stop
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        *stop.get_or_insert(reason)
    }
    pub fn cancel(&self) -> StopReason {
        self.request_stop(StopReason::Cancelled)
    }
    pub fn checkpoint(&self) -> Result<(), StopReason> {
        if let Some(reason) = *self
            .stop
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
        {
            return Err(reason);
        }
        if self.clock.now() >= self.deadline {
            return Err(self.request_stop(StopReason::TimeBudget));
        }
        Ok(())
    }
}
impl ScanIoControl for ScanControl {
    fn checkpoint(&self) -> Result<(), StopReason> {
        self.checkpoint()
    }
}

/// Replace retained state; never queue each callback. No descendant paths are exported.
/// The service must bound encoded root descriptors before scanning, and serialize the
/// ENTIRE ScanSnapshot with SnapshotSizeGuard before accepting any publication.
#[derive(Debug, Clone)]
pub struct ScanProgress {
    pub workspaces: Vec<WorkspaceScanResult>,
    pub metrics: ScanMetrics,
    pub coverage: Coverage,
    pub diagnostics: Vec<ScanDiagnostic>,
    /// Issued next_entry calls, including EOF/failure; not objects or native syscalls.
    pub entry_attempts: DecimalQuantity,
}
/// Returned after all cursors drop. The service supplies revision/time/workerActive
/// and decides terminal session state under its finalization mutex.
#[derive(Debug, Clone)]
pub struct ScanReport {
    pub progress: ScanProgress,
    pub state: ScanState,
    pub stop_reason: Option<StopReason>,
    pub failure: Option<ScanFailure>,
}
/// Rust-only engine publication. Transport adapters project the requested scope.
#[derive(Debug, Clone)]
pub struct RootScanResult {
    pub key: ScanRootKey,
    pub state: WorkspaceScanState,
    pub metrics: Option<ScanMetrics>,
    pub coverage: Coverage,
    pub covered_by: Vec<ScanRootKey>,
}

#[derive(Debug, Clone)]
pub struct RootScanProgress {
    pub roots: Vec<RootScanResult>,
    pub metrics: ScanMetrics,
    pub coverage: Coverage,
    pub diagnostics: Vec<RootDiagnostic>,
    pub entry_attempts: DecimalQuantity,
}

impl RootScanProgress {
    fn into_workspace(
        self,
        metadata: &std::collections::BTreeMap<WorkspaceId, WorkspaceRecord>,
    ) -> ScanProgress {
        let workspaces = self
            .roots
            .into_iter()
            .map(|row| {
                let workspace_id = workspace_key(row.key);
                let record = &metadata[&workspace_id];
                WorkspaceScanResult {
                    workspace_id,
                    display_name: record.display_name.clone(),
                    selected_path: record.selected_path.clone(),
                    state: row.state,
                    metrics: row.metrics,
                    coverage: row.coverage,
                    covered_by_workspace_ids: row
                        .covered_by
                        .into_iter()
                        .map(workspace_key)
                        .collect(),
                }
            })
            .collect();
        ScanProgress {
            workspaces,
            metrics: self.metrics,
            coverage: self.coverage,
            diagnostics: self
                .diagnostics
                .into_iter()
                .map(ScanDiagnostic::from)
                .collect(),
            entry_attempts: self.entry_attempts,
        }
    }
}

fn workspace_key(key: ScanRootKey) -> WorkspaceId {
    match key {
        ScanRootKey::Workspace(id) => id,
        ScanRootKey::Provider(_) | ScanRootKey::Runtime(_) => {
            unreachable!("workspace-only projection")
        }
    }
}

#[derive(Debug, Clone)]
pub struct RootScanReport {
    pub progress: RootScanProgress,
    pub state: ScanState,
    pub stop_reason: Option<StopReason>,
    pub failure: Option<ScanFailure>,
}

pub fn scan(
    roots: Vec<StoredWorkspace>,
    mode: ScanMode,
    fs: &dyn ScanFilesystem,
    control: &ScanControl,
    publish: &mut dyn FnMut(ScanProgress),
) -> ScanReport {
    scan_with_limits(roots, ScanLimits::for_mode(mode), fs, control, publish)
}
// Private entry point. Only module tests can construct smaller limits.
pub(super) fn scan_with_limits(
    roots: Vec<StoredWorkspace>,
    limits: ScanLimits,
    fs: &dyn ScanFilesystem,
    control: &ScanControl,
    publish: &mut dyn FnMut(ScanProgress),
) -> ScanReport {
    let mut metadata = std::collections::BTreeMap::new();
    let report = if roots.len() > limits.max_requested_roots() {
        failed_report(
            ScanFailure {
                code: ScanErrorCode::ScopeTooLarge,
            },
            0,
            Vec::new(),
        )
    } else {
        let roots = roots
            .into_iter()
            .map(|root| {
                metadata.insert(root.id, WorkspaceRecord::from(&root));
                ScanRoot::Workspace(root)
            })
            .collect();
        scan_roots_with_limits(roots, limits, fs, control, 0, &mut |progress| {
            publish(progress.into_workspace(&metadata))
        })
    };
    ScanReport {
        progress: report.progress.into_workspace(&metadata),
        state: report.state,
        stop_reason: report.stop_reason,
        failure: report.failure,
    }
}

/// Native runner entry. Discovery and traversal share the caller's original clock.
pub fn scan_roots(
    roots: Vec<ScanRoot>,
    mode: ScanMode,
    fs: &dyn ScanFilesystem,
    control: &ScanControl,
    discovery_attempts: u64,
    publish: &mut dyn FnMut(RootScanProgress),
) -> RootScanReport {
    scan_roots_with_limits(
        roots,
        ScanLimits::for_mode(mode),
        fs,
        control,
        discovery_attempts,
        publish,
    )
}

pub(super) fn scan_roots_with_limits(
    roots: Vec<ScanRoot>,
    limits: ScanLimits,
    fs: &dyn ScanFilesystem,
    control: &ScanControl,
    discovery_attempts: u64,
    publish: &mut dyn FnMut(RootScanProgress),
) -> RootScanReport {
    let diagnostics = match ScanDiagnostics::new(limits) {
        Ok(groups) => groups,
        Err(failure) => return failed_report(failure, discovery_attempts, Vec::new()),
    };
    scan_roots_with_diagnostics(
        roots,
        limits,
        fs,
        control,
        discovery_attempts,
        diagnostics,
        publish,
    )
}

/// Continue the existing DFS with the same bounded group accumulator used during discovery.
pub fn scan_roots_with_diagnostics(
    mut roots: Vec<ScanRoot>,
    limits: ScanLimits,
    fs: &dyn ScanFilesystem,
    control: &ScanControl,
    discovery_attempts: u64,
    diagnostics: ScanDiagnostics,
    publish: &mut dyn FnMut(RootScanProgress),
) -> RootScanReport {
    if roots.len() > limits.max_requested_roots() {
        return failed_report(
            ScanFailure {
                code: ScanErrorCode::ScopeTooLarge,
            },
            discovery_attempts,
            diagnostics.into_groups(),
        );
    }
    roots.sort_by_key(ScanRoot::key);
    let invalid = if roots.is_empty() {
        Some(ScanErrorCode::ScopeEmpty)
    } else if roots.windows(2).any(|pair| {
        std::mem::discriminant(&pair[0]) != std::mem::discriminant(&pair[1])
            || pair[0].key() == pair[1].key()
    }) {
        Some(ScanErrorCode::InvalidRequest)
    } else if roots
        .iter()
        .any(|root| matches!(root, ScanRoot::Workspace(w) if !w.enabled))
    {
        Some(ScanErrorCode::WorkspaceDisabled)
    } else {
        None
    };
    if let Some(code) = invalid {
        return failed_report(
            ScanFailure { code },
            discovery_attempts,
            diagnostics.into_groups(),
        );
    }
    let accounting = match ScanAccounting::new(limits) {
        Ok(accounting) => accounting,
        Err(failure) => {
            return failed_report(failure, discovery_attempts, diagnostics.into_groups())
        }
    };
    let mut engine = Engine::new(roots, limits, discovery_attempts, diagnostics, accounting);
    let outcome = catch_unwind(AssertUnwindSafe(|| engine.run(fs, control, publish)));
    let failure = match outcome {
        Ok(Ok(())) => None,
        Ok(Err(reason)) => {
            engine.stop(reason, control);
            None
        }
        Err(_) => Some(ScanFailure {
            code: ScanErrorCode::ApplicationUnavailable,
        }),
    };
    // run() has dropped all cursors, also on unwind. Pending identities remain
    // partial after panic, without a follow-up filesystem call.
    if engine.stop_reason.is_some() || failure.is_some() {
        for index in 0..engine.roots.len() {
            // A runtime that never started has no observed identity or metrics.
            // Keeping it pending also preserves its gap in the shared coverage.
            if matches!(engine.roots[index], ScanRoot::Runtime(_))
                && engine.states[index] == WorkspaceScanState::Pending
            {
                continue;
            }
            if matches!(
                engine.states[index],
                WorkspaceScanState::Pending
                    | WorkspaceScanState::Validating
                    | WorkspaceScanState::Running
            ) || (index == engine.current_root && engine.measured[index])
            {
                let _ = engine.accounting.mark_incomplete(RootSlot::new(index), 0);
                engine.states[index] = if engine.stop_reason == Some(StopReason::Cancelled) {
                    WorkspaceScanState::Cancelled
                } else {
                    WorkspaceScanState::Partial
                };
            }
        }
    }
    let progress = engine.progress();
    let state = if failure.is_some() {
        ScanState::Error
    } else if engine.stop_reason == Some(StopReason::Cancelled) {
        ScanState::Cancelled
    } else if engine.stop_reason.is_some() || engine.revalidation_cutoff {
        ScanState::Partial
    } else if !engine.measured.iter().any(|value| *value) {
        ScanState::Error
    } else if progress.coverage == Coverage::CompleteWithinPolicy {
        ScanState::Completed
    } else {
        ScanState::Partial
    };
    RootScanReport {
        progress,
        state,
        stop_reason: engine.stop_reason,
        failure,
    }
}
fn failed_report(
    failure: ScanFailure,
    attempts: u64,
    diagnostics: Vec<RootDiagnostic>,
) -> RootScanReport {
    let metrics = ScanMetrics {
        observed_logical_bytes: DecimalQuantity(0),
        observed_allocated_bytes: None,
        unique_files: DecimalQuantity(0),
        unique_directories: DecimalQuantity(0),
        references_deduplicated: DecimalQuantity(0),
        allocation_measured_files: DecimalQuantity(0),
        allocation_unknown_files: DecimalQuantity(0),
        policy_excluded_entries: DecimalQuantity(0),
        unmeasured_entries_lower_bound: DecimalQuantity(0),
        unmeasured_bytes: None,
        logical_coverage: Coverage::Unavailable,
        allocated_coverage: Coverage::Unavailable,
    };
    RootScanReport {
        progress: RootScanProgress {
            roots: Vec::new(),
            metrics,
            coverage: Coverage::Unavailable,
            diagnostics,
            entry_attempts: DecimalQuantity(attempts),
        },
        state: ScanState::Error,
        stop_reason: None,
        failure: Some(failure),
    }
}

struct Frame {
    cursor: Box<dyn ScanDirectory>,
    identity: ObjectIdentity,
    link: Option<ScanEntry>,
    partial: bool,
    allocation_incomplete: bool,
}
struct Engine {
    roots: Vec<ScanRoot>,
    states: Vec<WorkspaceScanState>,
    measured: Vec<bool>,
    accounting: ScanAccounting,
    diagnostics: ScanDiagnostics,
    limits: ScanLimits,
    attempts: u64,
    stop_reason: Option<StopReason>,
    revalidation_cutoff: bool,
    last_publish: Duration,
    current_root: usize,
}
impl Engine {
    fn new(
        roots: Vec<ScanRoot>,
        limits: ScanLimits,
        attempts: u64,
        diagnostics: ScanDiagnostics,
        accounting: ScanAccounting,
    ) -> Self {
        Self {
            states: vec![WorkspaceScanState::Pending; roots.len()],
            measured: vec![false; roots.len()],
            roots,
            accounting,
            diagnostics,
            limits,
            attempts,
            stop_reason: None,
            revalidation_cutoff: false,
            last_publish: Duration::ZERO,
            current_root: 0,
        }
    }
    fn progress(&self) -> RootScanProgress {
        let aggregate = self.accounting.snapshot();
        let mut metrics = aggregate.metrics;
        let coverage = if !self.measured.iter().any(|value| *value) {
            metrics.logical_coverage = Coverage::Unavailable;
            metrics.allocated_coverage = Coverage::Unavailable;
            metrics.observed_allocated_bytes = None;
            metrics.unmeasured_bytes = None;
            Coverage::Unavailable
        } else if self.states.iter().any(|state| {
            matches!(
                state,
                WorkspaceScanState::Pending
                    | WorkspaceScanState::Validating
                    | WorkspaceScanState::Unavailable
            )
        }) {
            metrics.logical_coverage = Coverage::Partial;
            metrics.unmeasured_bytes = None;
            if metrics.allocated_coverage == Coverage::CompleteWithinPolicy {
                metrics.allocated_coverage = Coverage::Partial;
            }
            Coverage::Partial
        } else {
            aggregate.coverage
        };
        let roots = self
            .roots
            .iter()
            .enumerate()
            .map(|(index, root)| {
                let observed = self.measured[index]
                    .then(|| self.accounting.root_snapshot(RootSlot::new(index)))
                    .flatten();
                RootScanResult {
                    key: root.key(),
                    state: self.states[index],
                    metrics: observed.as_ref().map(|value| value.metrics.clone()),
                    coverage: observed
                        .as_ref()
                        .map_or(Coverage::Unavailable, |value| value.coverage),
                    covered_by: observed.map_or_else(Vec::new, |value| {
                        value
                            .covered_by
                            .into_iter()
                            .map(|slot| self.roots[slot.index()].key())
                            .collect()
                    }),
                }
            })
            .collect();
        RootScanProgress {
            roots,
            metrics,
            coverage,
            diagnostics: self.diagnostics.snapshot(),
            entry_attempts: DecimalQuantity(self.attempts),
        }
    }
    fn publish(
        &mut self,
        control: &ScanControl,
        publish: &mut dyn FnMut(RootScanProgress),
        force: bool,
    ) {
        let now = control.clock.now();
        if force
            || now.saturating_sub(self.last_publish)
                >= Duration::from_millis(self.limits.query_interval_millis())
        {
            self.last_publish = now;
            publish(self.progress());
        }
    }
    fn stop(&mut self, reason: StopReason, control: &ScanControl) {
        self.stop_reason = Some(self.diagnostics.record_stop(control.request_stop(reason)));
    }
    fn diagnostic(&mut self, owner: RootSlot, code: ScanDiagnosticCode) -> Result<(), StopReason> {
        self.diagnostics.record(
            Some(self.roots[owner.index()].key()),
            code,
            DiagnosticSeverity::Warning,
        )
    }
    fn omission(
        &mut self,
        owner: RootSlot,
        stack: &mut [Frame],
        count: u64,
    ) -> Result<(), StopReason> {
        for frame in stack {
            frame.partial = true;
        }
        self.accounting.mark_incomplete(owner, count)
    }
    fn run(
        &mut self,
        fs: &dyn ScanFilesystem,
        control: &ScanControl,
        publish: &mut dyn FnMut(RootScanProgress),
    ) -> Result<(), StopReason> {
        // The batch was validated as homogeneous before allocating the identity table.
        let mut revalidation = match &self.roots[0] {
            ScanRoot::Workspace(_) => None,
            ScanRoot::Provider(_) => Some(DiscoveryBudget::default()),
            ScanRoot::Runtime(_) => Some(DiscoveryBudget::runtime_revalidation()),
        };
        let mut changed_layout = None;
        for index in 0..self.roots.len() {
            self.current_root = index;
            control.checkpoint()?;
            if matches!(self.roots[index], ScanRoot::Runtime(_))
                && self.attempts >= self.limits.max_entry_attempts()
            {
                return Err(StopReason::EntryLimit);
            }
            let owner = RootSlot::new(index);
            let layout_changed = matches!(self.roots[index].key(), ScanRootKey::Runtime(k) if Some(k.layout()) == changed_layout);
            if !layout_changed
                && revalidation
                    .as_ref()
                    .is_some_and(DiscoveryBudget::native_calls_exhausted)
            {
                self.revalidation_cutoff = true;
                self.diagnostic(owner, ScanDiagnosticCode::ProviderProbeLimit)?;
                break;
            }
            self.accounting.register_root(owner);
            self.states[index] = WorkspaceScanState::Validating;
            self.publish(control, publish, true);
            // Native acquisition needs at most 3 simultaneous descriptors: selected,
            // canonical, temporary home. No previous root cursor remains live.
            if self.limits.max_descriptors() < 3 {
                return Err(StopReason::DescriptorLimit);
            }
            control.checkpoint()?;
            let root = &self.roots[index];
            // Sorted runtime roots from a layout are contiguous. Never reopen a
            // parent that changed, even if a later lookup could appear to match.
            let result = if layout_changed {
                Err(ScanIoError::Diagnostic(
                    ScanDiagnosticCode::RuntimeParentChanged,
                ))
            } else {
                fs.anchor_root(root, revalidation.as_mut(), control)
            };
            control.checkpoint()?;
            let cursor = match result {
                Ok(cursor) => cursor,
                Err(ScanIoError::Stopped(reason)) => return Err(reason),
                Err(ScanIoError::Diagnostic(code)) => {
                    if let (ScanDiagnosticCode::RuntimeParentChanged, ScanRoot::Runtime(proof)) =
                        (code, root)
                    {
                        changed_layout = Some(proof.key().layout());
                    }
                    self.states[index] = WorkspaceScanState::Unavailable;
                    self.accounting.mark_incomplete(owner, 0)?;
                    self.diagnostic(owner, code)?;
                    self.publish(control, publish, true);
                    if code == ScanDiagnosticCode::ProviderProbeLimit {
                        self.revalidation_cutoff = true;
                        break;
                    }
                    continue;
                }
            };
            let identity = cursor.identity();
            // An anchored cursor promises a supported, authorized directory object.
            let metadata = ScanEntry {
                name: Default::default(),
                identity: Some(identity),
                facts: ReadFacts {
                    kind: EntryKind::Directory,
                    in_read_scope: true,
                    filesystem_supported: true,
                    mount: MountFact::Same,
                    cloud: CloudFact::Materialized,
                    root_too_broad: false,
                },
                logical_bytes: None,
                allocated_bytes: None,
            };
            control.checkpoint()?;
            let observation = self.accounting.observe(owner, &metadata)?;
            self.measured[index] = true;
            self.states[index] = WorkspaceScanState::Running;
            if observation == ObservationOutcome::Directory {
                self.walk(owner, cursor, control, publish)?;
            } else {
                drop(cursor);
            }
            let coverage = self
                .accounting
                .root_snapshot(owner)
                .expect("registered root")
                .coverage;
            self.states[index] = if coverage == Coverage::CompleteWithinPolicy {
                WorkspaceScanState::Completed
            } else {
                WorkspaceScanState::Partial
            };
            self.publish(control, publish, true);
        }
        control.checkpoint()
    }
    fn walk(
        &mut self,
        owner: RootSlot,
        cursor: Box<dyn ScanDirectory>,
        control: &ScanControl,
        publish: &mut dyn FnMut(RootScanProgress),
    ) -> Result<(), StopReason> {
        let mut stack = Vec::with_capacity(self.limits.max_child_depth() + 1);
        stack.push(Frame {
            identity: cursor.identity(),
            cursor,
            link: None,
            partial: false,
            allocation_incomplete: false,
        });
        let outcome = self.walk_stack(owner, &mut stack, control, publish);
        if outcome.is_err() {
            self.omission(owner, &mut stack, 0)?;
            for frame in &stack {
                self.accounting.finish_directory(
                    frame.identity,
                    Coverage::Partial,
                    frame.allocation_incomplete,
                );
            }
        }
        // Unconditional RAII close; no finish syscalls after a stop.
        drop(stack);
        outcome
    }
    fn walk_stack(
        &mut self,
        owner: RootSlot,
        stack: &mut Vec<Frame>,
        control: &ScanControl,
        publish: &mut dyn FnMut(RootScanProgress),
    ) -> Result<(), StopReason> {
        'walk: while !stack.is_empty() {
            control.checkpoint()?;
            let top = stack.len() - 1;
            // Retaining an immediate parent does not prove that parent still
            // belongs to its own ancestor. Revalidate the bounded active chain.
            for child in 1..stack.len() {
                let result = stack[child - 1].cursor.verify_link(
                    stack[child].link.as_ref().expect("child link"),
                    &stack[child].identity,
                    control,
                );
                control.checkpoint()?;
                match result {
                    Ok(()) => {}
                    Err(ScanIoError::Stopped(reason)) => return Err(reason),
                    Err(ScanIoError::Diagnostic(code)) => {
                        self.omission(owner, stack, 0)?;
                        self.diagnostic(owner, code)?;
                        while stack.len() > child {
                            self.close_frame(stack);
                        }
                        continue 'walk;
                    }
                }
            }
            if self.attempts >= self.limits.max_entry_attempts() {
                return Err(StopReason::EntryLimit);
            }
            self.attempts = self
                .attempts
                .checked_add(1)
                .ok_or(StopReason::QuantityOverflow)?;
            let result = stack[top].cursor.next_entry(control);
            control.checkpoint()?;
            let entry = match result {
                Err(ScanIoError::Stopped(reason)) => return Err(reason),
                Err(ScanIoError::Diagnostic(code)) => {
                    self.omission(owner, stack, 0)?;
                    self.diagnostic(owner, code)?;
                    self.close_frame(stack);
                    continue;
                }
                Ok(None) => {
                    control.checkpoint()?;
                    let result = stack[top].cursor.finish(control);
                    control.checkpoint()?;
                    match result {
                        Ok(()) => {}
                        Err(ScanIoError::Stopped(reason)) => return Err(reason),
                        Err(ScanIoError::Diagnostic(code)) => {
                            self.omission(owner, stack, 0)?;
                            self.diagnostic(owner, code)?;
                        }
                    }
                    self.close_frame(stack);
                    continue;
                }
                Ok(Some(entry)) => entry,
            };
            control.checkpoint()?;
            let decision = match (&self.roots[owner.index()], top) {
                (ScanRoot::Provider(proof), 0) => {
                    let Some(decision) =
                        provider_entry_decision(proof.id(), &entry.name, &entry.facts)
                    else {
                        self.accounting.record_provider_exclusion(
                            owner,
                            stack[top].identity,
                            &entry,
                        )?;
                        self.diagnostic(owner, ScanDiagnosticCode::ProviderEntryExcluded)?;
                        self.publish(control, publish, false);
                        continue;
                    };
                    decision
                }
                _ => ScanReadPolicy::evaluate(&entry.facts),
            };
            let observation = match self
                .accounting
                .observe_with_decision(owner, &entry, decision)
            {
                Ok(observation) => observation,
                Err(reason) => {
                    self.omission(owner, stack, 1)?;
                    return Err(reason);
                }
            };
            if entry.name.to_str().is_none() {
                self.diagnostic(owner, ScanDiagnosticCode::UnrepresentableName)?;
            }
            match observation {
                ObservationOutcome::Directory => {
                    let identity = entry.identity.expect("accounted identity");
                    if stack.len() > self.limits.max_child_depth() {
                        self.accounting
                            .finish_directory(identity, Coverage::Partial, false);
                        self.omission(owner, stack, 1)?;
                        self.diagnostic(owner, ScanDiagnosticCode::DepthLimit)?;
                    } else {
                        if stack.len() >= self.limits.max_descriptors() {
                            self.accounting
                                .finish_directory(identity, Coverage::Partial, false);
                            self.omission(owner, stack, 1)?;
                            return Err(StopReason::DescriptorLimit);
                        }
                        control.checkpoint()?;
                        let result = stack[top].cursor.open_child(&entry, control);
                        control.checkpoint()?;
                        match result {
                            Ok(cursor) => {
                                if cursor.identity() != identity {
                                    self.accounting.finish_directory(
                                        identity,
                                        Coverage::Partial,
                                        false,
                                    );
                                    self.omission(owner, stack, 1)?;
                                    self.diagnostic(owner, ScanDiagnosticCode::ChangedDuringScan)?;
                                } else {
                                    stack.push(Frame {
                                        cursor,
                                        identity,
                                        link: Some(entry),
                                        partial: false,
                                        allocation_incomplete: false,
                                    });
                                }
                            }
                            Err(ScanIoError::Stopped(reason)) => return Err(reason),
                            Err(ScanIoError::Diagnostic(code)) => {
                                self.accounting.finish_directory(
                                    identity,
                                    Coverage::Partial,
                                    false,
                                );
                                self.omission(owner, stack, 1)?;
                                self.diagnostic(owner, code)?;
                            }
                        }
                    }
                }
                ObservationOutcome::Unmeasured => {
                    if !decision.is_fixed_exclusion() {
                        for frame in stack.iter_mut() {
                            frame.partial = true;
                        }
                    }
                    let code = match decision {
                        ReadDecision::Skip(reason) => reason.into(),
                        _ => ScanDiagnosticCode::UnsupportedFilesystem,
                    };
                    self.diagnostic(owner, code)?;
                }
                ObservationOutcome::Duplicate {
                    directory_logical_coverage,
                    allocation_incomplete,
                    ..
                } => {
                    for frame in stack.iter_mut() {
                        frame.partial |= directory_logical_coverage
                            .is_some_and(|coverage| coverage != Coverage::CompleteWithinPolicy);
                        frame.allocation_incomplete |= allocation_incomplete;
                    }
                }
                ObservationOutcome::File if entry.allocated_bytes.is_none() => {
                    for frame in stack.iter_mut() {
                        frame.allocation_incomplete = true;
                    }
                    self.diagnostic(owner, ScanDiagnosticCode::AllocationUnknown)?;
                }
                _ => {}
            }
            self.publish(control, publish, false);
        }
        Ok(())
    }
    fn close_frame(&mut self, stack: &mut Vec<Frame>) {
        let frame = stack.pop().expect("active frame");
        self.accounting.finish_directory(
            frame.identity,
            if frame.partial {
                Coverage::Partial
            } else {
                Coverage::CompleteWithinPolicy
            },
            frame.allocation_incomplete,
        );
        for ancestor in stack {
            ancestor.partial |= frame.partial;
            ancestor.allocation_incomplete |= frame.allocation_incomplete;
        }
    }
}
