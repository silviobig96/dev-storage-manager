//! Fixed-layout discovery; only version parents have a name stream. Every
//! candidate and anchor reopens and compares the original no-follow ancestry.
use super::{
    providers::{Directory, NativeProviders},
    scanner::{object_id, stat, unsupported, Cursor, DirectoryHandle, ScanResult},
};
use dev_storage_core::{providers::*, scanner::*};
use std::{
    cmp::Reverse,
    ffi::{OsStr, OsString},
    os::fd::{AsRawFd, RawFd},
    sync::Mutex,
};
use RuntimeDiscoveryLocation as Location;
use RuntimeLocationOutcome as Outcome;
use ScanDiagnosticCode as Code;

#[derive(Default)]
pub(super) struct NativeRuntimeProviders(NativeProviders);

struct Meter<'a, 'b> {
    control: &'a dyn ScanIoControl,
    budget: &'a Mutex<&'b mut DiscoveryBudget>,
    first_read: Option<RuntimeLayout>,
}
impl<'b> Meter<'_, 'b> {
    fn budget(&self) -> std::sync::MutexGuard<'_, &'b mut DiscoveryBudget> {
        self.budget.lock().unwrap_or_else(|e| e.into_inner())
    }
}
impl ScanIoControl for Meter<'_, '_> {
    fn checkpoint(&self) -> Result<(), StopReason> {
        self.control.checkpoint()
    }
    fn before_native_call(&self) -> ScanResult<()> {
        self.checkpoint().map_err(ScanIoError::Stopped)?;
        let mut budget = self.budget();
        match self.first_read {
            Some(layout) => budget.charge_runtime_name_call(layout),
            None => budget.charge_native_call(),
        }
        .map_err(ScanIoError::Diagnostic)
    }
}

struct Observed {
    identity: ObjectIdentity,
    facts: ReadFacts,
    name: OsString,
}
impl Observed {
    fn from(dir: &Directory) -> Self {
        Self {
            identity: dir.id,
            facts: dir.facts,
            name: dir.name.clone(),
        }
    }
    fn evidence(&self) -> RuntimeObjectEvidence<'_> {
        RuntimeObjectEvidence {
            identity: self.identity,
            facts: self.facts,
            observed_name: &self.name,
        }
    }
}

fn changed_parent() -> ScanIoError {
    ScanIoError::Diagnostic(Code::RuntimeParentChanged)
}
fn changed_root() -> ScanIoError {
    ScanIoError::Diagnostic(Code::RootChanged)
}
fn compare_id(
    expected: ObjectIdentity,
    actual: ObjectIdentity,
    changed: ScanIoError,
) -> ScanResult<()> {
    if expected != actual {
        return Err(changed);
    }
    Ok(())
}

fn fingerprint(
    fd: RawFd,
    expected: ObjectIdentity,
    io: &Meter,
) -> ScanResult<RuntimeParentFingerprint> {
    let current = stat(fd, None, io)?;
    let id = object_id(&current, expected.volume_uuid)?;
    compare_id(expected, id, changed_parent())?;
    let timestamp = |seconds, nanos: i64| {
        let nanoseconds = u32::try_from(nanos)
            .ok()
            .filter(|&n| n < 1_000_000_000)
            .ok_or_else(unsupported)?;
        Ok(RuntimeTimestamp {
            seconds,
            nanoseconds,
        })
    };
    Ok(RuntimeParentFingerprint {
        identity: id,
        modified_at: timestamp(current.st_mtime, current.st_mtime_nsec)?,
        changed_at: timestamp(current.st_ctime, current.st_ctime_nsec)?,
    })
}

struct ParentWitness {
    chain: Vec<ObjectIdentity>,
    fingerprint: RuntimeParentFingerprint,
}
#[derive(Default)]
struct LayoutState {
    witness: Option<ParentWitness>,
    // Ascending: popping the last key selects descending version order.
    candidates: Vec<RuntimeVersionKey>,
}
struct Prefix {
    dir: Directory,
    observed: Vec<Observed>,
    fingerprint: RuntimeParentFingerprint,
}
impl Prefix {
    fn open(
        home: &Directory,
        layout: RuntimeLayout,
        prior: Option<(&[ObjectIdentity], RuntimeParentFingerprint)>,
        io: &Meter,
    ) -> ScanResult<Self> {
        let mut dir = None;
        let mut observed = Vec::with_capacity(layout.version_parent().len() + 3);
        for (index, name) in layout.version_parent().iter().enumerate() {
            let next = dir
                .as_ref()
                .unwrap_or(home)
                .child(OsStr::new(name), false, io)
                .map_err(|e| match e {
                    ScanIoError::Diagnostic(
                        Code::EntryMissing | Code::ChangedDuringScan | Code::RootChanged,
                    ) if prior.is_some() => changed_parent(),
                    other => other,
                })?;
            if let Some((chain, _)) = prior {
                compare_id(chain[index], next.id, changed_parent())?;
            }
            observed.push(Observed::from(&next));
            dir = Some(next);
        }
        let dir = dir.ok_or_else(unsupported)?;
        let fingerprint = fingerprint(dir.fd.as_raw_fd(), dir.id, io)?;
        if prior.is_some_and(|(_, before)| before != fingerprint) {
            return Err(changed_parent());
        }
        Ok(Self {
            dir,
            observed,
            fingerprint,
        })
    }
    fn reopen(
        home: &Directory,
        layout: RuntimeLayout,
        witness: &ParentWitness,
        io: &Meter,
    ) -> ScanResult<Self> {
        Self::open(
            home,
            layout,
            Some((&witness.chain, witness.fingerprint)),
            io,
        )
    }
}

fn verify_candidate(
    home: ObjectIdentity,
    prefix: Prefix,
    key: RuntimeVersionKey,
    prior: Option<&RuntimeRootProof>,
    io: &Meter,
) -> ScanResult<(Directory, RuntimeRootProof)> {
    let Prefix {
        mut dir,
        mut observed,
        fingerprint,
    } = prefix;
    let mut descend = |parent: &Directory, name: &OsStr| {
        let child = parent.child(name, false, io)?;
        if let Some(expected) = prior {
            compare_id(
                expected.components()[observed.len()],
                child.id,
                changed_root(),
            )?;
        }
        observed.push(Observed::from(&child));
        Ok(child)
    };
    dir = descend(&dir, OsStr::new(&key.directory_name()))?;
    for name in key.layout().root_suffix() {
        dir = descend(&dir, OsStr::new(name))?;
    }
    let bin = descend(&dir, OsStr::new("bin"))?;
    let marker = bin.runtime_marker(io)?;
    let evidence: Vec<_> = observed.iter().map(Observed::evidence).collect();
    let proof = RuntimeRootProof::new(
        key,
        home,
        &evidence,
        fingerprint,
        Some(marker.evidence(&bin)),
    )
    .map_err(|error| match error {
        RuntimeProofError::Unavailable => unsupported(),
        RuntimeProofError::Unverified => ScanIoError::Diagnostic(Code::ProviderEvidenceMissing),
    })?;
    if prior.is_some_and(|p| p != &proof) {
        return Err(changed_root());
    }
    Ok((dir, proof))
}

fn list(
    home: &Directory,
    layout: RuntimeLayout,
    state: &mut LayoutState,
    row: &mut Location,
    io: &Meter,
) -> ScanResult<()> {
    let prefix = match Prefix::open(home, layout, None, io) {
        Ok(prefix) => prefix,
        Err(ScanIoError::Diagnostic(Code::EntryMissing)) => {
            row.outcome = Outcome::Missing;
            return Ok(());
        }
        Err(error) => return Err(error),
    };
    let fd = prefix.dir.readable(io)?;
    // Check the exact opened readable directory before fdopendir/readdir.
    let readable = Directory::checked_readable(fd, &prefix.dir, io)?;
    let before = fingerprint(readable.as_raw_fd(), prefix.dir.id, io)?;
    if before != prefix.fingerprint {
        return Err(changed_parent());
    }
    let mut stream = DirectoryHandle::new(readable, io)?;
    let first = Meter {
        first_read: Some(layout),
        ..*io
    };
    let outcome = loop {
        match stream.next_name(&first, io) {
            Ok(Some(name)) => match layout.parse_name(&name) {
                Some(key) => {
                    if state.candidates.contains(&key) {
                        return Err(changed_parent());
                    }
                    state.candidates.push(key);
                }
                None => row.counts.policy_excluded_entries.0 += 1,
            },
            Ok(None) => break Outcome::Checked,
            Err(ScanIoError::Diagnostic(Code::RuntimeNameLimit)) => break Outcome::Limited,
            Err(e) => return Err(e),
        }
    };
    if fingerprint(stream.fd, prefix.dir.id, io)? != before {
        return Err(changed_parent());
    }
    state.witness = Some(ParentWitness {
        chain: prefix
            .observed
            .iter()
            .map(|object| object.identity)
            .collect(),
        fingerprint: before,
    });
    state.candidates.sort_unstable_by_key(|key| key.version());
    row.outcome = outcome;
    #[cfg(test)]
    tests::at_milestone(tests::Milestone::Listed(layout));
    Ok(())
}

fn diagnostic(
    diagnostics: &mut ScanDiagnostics,
    layout: RuntimeLayout,
    code: Code,
) -> ScanResult<()> {
    diagnostics
        .record_runtime_layout(layout, code, DiagnosticSeverity::Warning)
        .map_err(ScanIoError::Stopped)
}

fn invalidate(
    state: &mut LayoutState,
    report: &mut RuntimeDiscoveryReport,
    layout: RuntimeLayout,
    code: Code,
) {
    let row = &mut report.locations[layout as usize];
    let retained = report.proofs.len();
    report.proofs.retain(|p| p.key().layout() != layout);
    let affected = (retained - report.proofs.len() + state.candidates.len()) as u64;
    if code == Code::ProviderProbeLimit {
        row.counts.capped_candidates.0 += affected;
        row.outcome = Outcome::Limited;
    } else {
        row.counts.unavailable_candidates.0 += affected;
        if row.outcome != Outcome::Limited {
            row.outcome = Outcome::Unavailable;
        }
    }
    state.witness = None;
    state.candidates.clear();
}

fn candidate_failure(row: &mut Location, code: Code) {
    if matches!(
        code,
        Code::EntryMissing
            | Code::ProviderEvidenceMissing
            | Code::SymlinkExcluded
            | Code::SpecialExcluded
            | Code::ChangedDuringScan
            | Code::RootChanged
    ) {
        row.counts.unverified_candidates.0 += 1;
        if row.outcome == Outcome::Checked {
            row.outcome = Outcome::Unverified;
        }
    } else if code == Code::ProviderProbeLimit {
        row.counts.capped_candidates.0 += 1;
        row.outcome = Outcome::Limited;
    } else {
        row.counts.unavailable_candidates.0 += 1;
        if row.outcome != Outcome::Limited {
            row.outcome = Outcome::Unavailable;
        }
    }
}

impl NativeRuntimeProviders {
    #[cfg(test)]
    pub(super) fn fixture(path: std::path::PathBuf) -> Self {
        Self(NativeProviders::fixture(path))
    }
    #[cfg(test)]
    fn discover(
        &self,
        control: &ScanControl,
        budget: &mut DiscoveryBudget,
    ) -> RuntimeDiscoveryReport {
        let mut diagnostics = ScanDiagnostics::new(ScanLimits::for_mode(ScanMode::Deep)).unwrap();
        self.discover_with_diagnostics(control, budget, &mut diagnostics)
    }
    pub(super) fn discover_with_diagnostics(
        &self,
        control: &ScanControl,
        budget: &mut DiscoveryBudget,
        diagnostics: &mut ScanDiagnostics,
    ) -> RuntimeDiscoveryReport {
        let io = Meter {
            control,
            budget: &Mutex::new(budget),
            first_read: None,
        };
        let mut report = RuntimeDiscoveryReport {
            locations: std::array::from_fn(|_| Location {
                outcome: Outcome::NotAttempted,
                counts: RuntimeLocationCounts::default(),
            }),
            proofs: Vec::with_capacity(MAX_RUNTIME_VERSIONS),
            stop_reason: None,
        };
        let mut states: [LayoutState; 5] = std::array::from_fn(|_| LayoutState::default());
        if let Err(error) = self.collect(&io, &mut states, &mut report, diagnostics) {
            match error {
                ScanIoError::Stopped(reason) => {
                    report.stop_reason = Some(reason);
                    for (state, row) in states.iter().zip(&mut report.locations) {
                        if state.candidates.is_empty() {
                            continue;
                        }
                        if reason == StopReason::Cancelled {
                            if row.outcome == Outcome::Checked {
                                row.outcome = Outcome::NotAttempted;
                            }
                        } else {
                            row.outcome = Outcome::Limited;
                            row.counts.capped_candidates.0 += state.candidates.len() as u64;
                        }
                    }
                }
                ScanIoError::Diagnostic(code) => {
                    // The one home anchor fails before a layout can be checked.
                    for layout in RuntimeLayout::ALL {
                        report.locations[layout as usize].outcome =
                            if code == Code::ProviderProbeLimit {
                                Outcome::Limited
                            } else {
                                Outcome::Unavailable
                            };
                        if let Err(ScanIoError::Stopped(reason)) =
                            diagnostic(diagnostics, layout, code)
                        {
                            report.stop_reason = Some(reason);
                            break;
                        }
                    }
                }
            }
        }
        report
    }
    fn collect(
        &self,
        io: &Meter,
        states: &mut [LayoutState; 5],
        report: &mut RuntimeDiscoveryReport,
        diagnostics: &mut ScanDiagnostics,
    ) -> ScanResult<()> {
        #[cfg(test)]
        let home_phase = tests::phase(tests::Stage::Home);
        let home = self.0.home(Some(8), io)?;
        #[cfg(test)]
        drop(home_phase);
        list_layouts(&home, states, report, diagnostics, io)?;
        probe_candidates(&home, states, report, diagnostics, io)?;
        finish_layouts(&home, states, report, diagnostics, io)
    }
}

fn list_layouts(
    home: &Directory,
    states: &mut [LayoutState; 5],
    report: &mut RuntimeDiscoveryReport,
    diagnostics: &mut ScanDiagnostics,
    io: &Meter,
) -> ScanResult<()> {
    for layout in RuntimeLayout::ALL {
        let index = layout as usize;
        let state = &mut states[index];
        let row = &mut report.locations[index];
        #[cfg(test)]
        let _listing = tests::phase(tests::Stage::List(layout));
        match list(home, layout, state, row, io) {
            Ok(()) => {
                if row.outcome == Outcome::Limited {
                    diagnostic(diagnostics, layout, Code::RuntimeNameLimit)?;
                }
            }
            Err(ScanIoError::Diagnostic(code)) => {
                let code = if code == Code::EntryMissing {
                    Code::RuntimeParentChanged
                } else {
                    code
                };
                invalidate(state, report, layout, code);
                diagnostic(diagnostics, layout, code)?;
                if code == Code::ProviderProbeLimit {
                    break;
                }
            }
            Err(e) => return Err(e),
        }
    }
    #[cfg(test)]
    tests::candidate_storage(states);
    Ok(())
}

fn probe_candidates(
    home: &Directory,
    states: &mut [LayoutState; 5],
    report: &mut RuntimeDiscoveryReport,
    diagnostics: &mut ScanDiagnostics,
    io: &Meter,
) -> ScanResult<()> {
    loop {
        let mut advanced = false;
        for manager in RuntimeManager::ALL {
            if report.proofs.len() == MAX_RUNTIME_VERSIONS
                || report
                    .proofs
                    .iter()
                    .filter(|p| p.key().manager() == manager)
                    .count()
                    == MAX_RUNTIME_VERSIONS_PER_MANAGER
            {
                continue;
            }
            let Some(key) = states
                .iter()
                .filter_map(|s| s.candidates.last().copied())
                .filter(|k| k.manager() == manager)
                .max_by_key(|k| (k.version(), Reverse(k.layout())))
            else {
                continue;
            };
            io.checkpoint().map_err(ScanIoError::Stopped)?;
            if io.budget().charge_runtime_candidate().is_err() {
                break;
            }
            advanced = true;
            let layout = key.layout();
            #[cfg(test)]
            let _proof = tests::phase(tests::Stage::Probe(layout));
            let state = &mut states[layout as usize];
            let witness = state
                .witness
                .as_ref()
                .expect("only listed candidates are retained");
            let prefix = match Prefix::reopen(home, layout, witness, io) {
                Ok(prefix) => prefix,
                Err(ScanIoError::Diagnostic(code)) => {
                    invalidate(state, report, layout, code);
                    diagnostic(diagnostics, layout, code)?;
                    continue;
                }
                Err(e) => return Err(e),
            };
            match verify_candidate(home.id, prefix, key, None, io) {
                Ok((_, proof)) => {
                    report.proofs.push(proof);
                    #[cfg(test)]
                    tests::at_milestone(tests::Milestone::Verified(key));
                }
                Err(ScanIoError::Diagnostic(code)) => {
                    candidate_failure(&mut report.locations[layout as usize], code);
                    diagnostic(diagnostics, layout, code)?;
                }
                Err(e) => return Err(e),
            }
            state.candidates.pop();
        }
        if !advanced {
            break;
        }
    }
    Ok(())
}

// Reopen each listed layout once after selection. A late parent substitution
// invalidates its earlier proofs even when no further candidate needs a probe.
fn finish_layouts(
    home: &Directory,
    states: &mut [LayoutState; 5],
    report: &mut RuntimeDiscoveryReport,
    diagnostics: &mut ScanDiagnostics,
    io: &Meter,
) -> ScanResult<()> {
    for layout in RuntimeLayout::ALL {
        let state = &mut states[layout as usize];
        let row = &mut report.locations[layout as usize];
        if !state.candidates.is_empty() {
            row.counts.capped_candidates.0 += state.candidates.len() as u64;
            row.outcome = Outcome::Limited;
            state.candidates.clear();
            diagnostic(
                diagnostics,
                layout,
                if io.budget().native_calls_exhausted() {
                    Code::ProviderProbeLimit
                } else {
                    Code::RuntimeCandidateLimit
                },
            )?;
        }
        if let Some(witness) = &state.witness {
            #[cfg(test)]
            let _sweep = tests::phase(tests::Stage::Sweep(layout));
            match Prefix::reopen(home, layout, witness, io) {
                Ok(_) => {}
                Err(ScanIoError::Diagnostic(code)) => {
                    invalidate(state, report, layout, code);
                    diagnostic(diagnostics, layout, code)?;
                }
                Err(e) => return Err(e),
            }
        }
    }
    Ok(())
}

impl RuntimeDiscovery for NativeRuntimeProviders {
    fn discover(
        &self,
        control: &ScanControl,
        budget: &mut DiscoveryBudget,
        diagnostics: &mut ScanDiagnostics,
    ) -> RuntimeDiscoveryReport {
        self.discover_with_diagnostics(control, budget, diagnostics)
    }
}

impl ScanFilesystem for NativeRuntimeProviders {
    fn anchor_root(
        &self,
        root: &ScanRoot,
        budget: Option<&mut DiscoveryBudget>,
        control: &dyn ScanIoControl,
    ) -> ScanResult<Box<dyn ScanDirectory>> {
        let ScanRoot::Runtime(proof) = root else {
            return Err(unsupported());
        };
        let io = Meter {
            control,
            budget: &Mutex::new(budget.ok_or_else(unsupported)?),
            first_read: None,
        };
        let home = self.0.home(Some(8), &io)?;
        compare_id(proof.home(), home.id, changed_root())?;
        let prefix = Prefix::open(
            &home,
            proof.key().layout(),
            Some((proof.components(), proof.parent())),
            &io,
        )?;
        let id = home.id;
        drop(home);
        let (root, _) =
            verify_candidate(id, prefix, proof.key(), Some(proof), &io).map_err(|e| match e {
                ScanIoError::Diagnostic(Code::EntryMissing | Code::ProviderEvidenceMissing) => {
                    changed_root()
                }
                other => other,
            })?;
        Ok(Box::new(Cursor::new(
            root.readable(&io)?,
            root.id,
            root.mount,
            &io,
        )?))
    }
}

#[cfg(test)]
#[path = "runtime_providers/tests.rs"]
pub(super) mod tests;
