//! Deterministic discovery/measurement integration using the real engine and mode limits.
use super::*;
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering::SeqCst},
        Arc,
    },
    time::Duration,
};

#[derive(Default)]
struct Counters {
    reads: AtomicUsize,
    live: AtomicUsize,
    peak: AtomicUsize,
    anchors: AtomicUsize,
}

#[derive(Clone, Copy, Default)]
struct Tree {
    files: u64,
    depth: usize,
    fail_anchor: Option<ScanIoError>,
}

struct Adapter {
    locations: [RuntimeLocationOutcome; 5],
    roots: Vec<(RuntimeRootProof, Tree)>,
    discovery_attempts: u8,
    max_diagnostics: bool,
    counts: Arc<Counters>,
}

impl Default for Adapter {
    fn default() -> Self {
        Self {
            locations: [RuntimeLocationOutcome::Missing; 5],
            roots: vec![],
            discovery_attempts: 0,
            max_diagnostics: false,
            counts: Arc::default(),
        }
    }
}

impl Adapter {
    fn insert(&mut self, layout: RuntimeLayout, major: u32, tree: Tree) {
        self.locations[layout as usize] = RuntimeLocationOutcome::Checked;
        self.roots
            .push((crate::runtime_test_fixture::proof(layout, major), tree));
    }
}

impl RuntimeDiscovery for Adapter {
    fn discover(
        &self,
        _: &ScanControl,
        budget: &mut DiscoveryBudget,
        diagnostics: &mut ScanDiagnostics,
    ) -> RuntimeDiscoveryReport {
        use ScanDiagnosticCode::*;
        for _ in 0..self.discovery_attempts {
            budget
                .charge_runtime_name_call(RuntimeLayout::NvmDefault)
                .unwrap();
        }
        if self.max_diagnostics {
            // Leave exactly the terminal slot. A distinct traversal failure tests
            // that discovery and measurement really use one group collection.
            for (i, (proof, _)) in self.roots.iter().enumerate() {
                let codes = [
                    EntryDenied,
                    MountExcluded,
                    SymlinkExcluded,
                    UnrepresentableName,
                ];
                for code in &codes[..if i == 31 { 3 } else { 4 }] {
                    diagnostics
                        .record(
                            Some(ScanRootKey::Runtime(proof.key())),
                            *code,
                            DiagnosticSeverity::Warning,
                        )
                        .unwrap();
                }
            }
        }
        RuntimeDiscoveryReport {
            locations: self.locations.map(|outcome| RuntimeDiscoveryLocation {
                outcome,
                counts: RuntimeLocationCounts::default(),
            }),
            proofs: self.roots.iter().map(|(p, _)| p.clone()).collect(),
            stop_reason: None,
        }
    }
}

impl ScanFilesystem for Adapter {
    fn anchor_root(
        &self,
        root: &ScanRoot,
        budget: Option<&mut DiscoveryBudget>,
        _: &dyn ScanIoControl,
    ) -> Result<Box<dyn ScanDirectory>, ScanIoError> {
        self.counts.anchors.fetch_add(1, SeqCst);
        budget
            .unwrap()
            .charge_native_call()
            .map_err(ScanIoError::Diagnostic)?;
        let ScanRoot::Runtime(proof) = root else {
            panic!("non-runtime root")
        };
        let (index, (_, tree)) = self
            .roots
            .iter()
            .enumerate()
            .find(|(_, (p, _))| p.key() == proof.key())
            .unwrap();
        if let Some(error) = tree.fail_anchor {
            return Err(error);
        }
        Ok(Cursor::new(
            *tree,
            (index as u64 + 1) * 1_000_000,
            0,
            self.counts.clone(),
        ))
    }
}

struct Cursor {
    tree: Tree,
    base: u64,
    depth: usize,
    emitted: u64,
    counts: Arc<Counters>,
}

impl Cursor {
    fn new(tree: Tree, base: u64, depth: usize, counts: Arc<Counters>) -> Box<Self> {
        counts
            .peak
            .fetch_max(counts.live.fetch_add(1, SeqCst) + 1, SeqCst);
        Box::new(Self {
            tree,
            base,
            depth,
            emitted: 0,
            counts,
        })
    }
}

impl Drop for Cursor {
    fn drop(&mut self) {
        self.counts.live.fetch_sub(1, SeqCst);
    }
}

impl ScanDirectory for Cursor {
    fn identity(&self) -> ObjectIdentity {
        ObjectIdentity {
            volume_uuid: [7; 16],
            file_id: self.base + self.depth as u64,
            birth_seconds: 1,
            birth_nanoseconds: 0,
        }
    }
    fn next_entry(&mut self, _: &dyn ScanIoControl) -> Result<Option<ScanEntry>, ScanIoError> {
        self.counts.reads.fetch_add(1, SeqCst);
        let child = self.depth < self.tree.depth;
        if self.emitted == if child { 1 } else { self.tree.files } {
            return Ok(None);
        }
        self.emitted += 1;
        let mut identity = self.identity();
        identity.file_id += if child { 1 } else { 100 + self.emitted };
        Ok(Some(ScanEntry {
            name: self.emitted.to_string().into(),
            identity: Some(identity),
            facts: ReadFacts {
                kind: if child {
                    EntryKind::Directory
                } else {
                    EntryKind::RegularFile
                },
                in_read_scope: true,
                filesystem_supported: true,
                mount: MountFact::Same,
                cloud: CloudFact::Materialized,
                root_too_broad: false,
            },
            logical_bytes: Some(7),
            allocated_bytes: Some(512),
        }))
    }
    fn open_child(
        &mut self,
        _: &ScanEntry,
        _: &dyn ScanIoControl,
    ) -> Result<Box<dyn ScanDirectory>, ScanIoError> {
        Ok(Self::new(
            self.tree,
            self.base,
            self.depth + 1,
            self.counts.clone(),
        ))
    }
    fn verify_link(
        &self,
        _: &ScanEntry,
        _: &ObjectIdentity,
        _: &dyn ScanIoControl,
    ) -> Result<(), ScanIoError> {
        Ok(())
    }
    fn finish(&mut self, _: &dyn ScanIoControl) -> Result<(), ScanIoError> {
        Ok(())
    }
}

struct Frozen;
impl MonotonicClock for Frozen {
    fn now(&self) -> Duration {
        Duration::ZERO
    }
}

fn run(adapter: Adapter, mode: ScanMode) -> (ScanReport, NodeRuntimesResult, Arc<Counters>) {
    let counts = adapter.counts.clone();
    let names = u64::from(adapter.discovery_attempts);
    let (report, rows) = MetadataRuntimeRunner::new(Box::new(adapter)).run(
        mode,
        &ScanControl::with_clock(mode, Arc::new(Frozen)),
        &mut |_, _| {},
    );
    assert_eq!(
        report.progress.entry_attempts.0,
        names + counts.reads.load(SeqCst) as u64
    );
    assert_eq!(counts.live.load(SeqCst), 0);
    assert!(counts.peak.load(SeqCst) <= ScanLimits::for_mode(mode).max_descriptors());
    (report, rows, counts)
}

#[test]
fn scan_runtime_fixture_empty_missing_unverified_unavailable_and_limited() {
    use RuntimeLocationOutcome::*;
    for (outcome, state) in [
        (Checked, ScanState::Completed),
        (Missing, ScanState::Completed),
        (Unverified, ScanState::Error),
        (Unavailable, ScanState::Error),
        (Limited, ScanState::Partial),
    ] {
        let adapter = Adapter {
            locations: [outcome; 5],
            ..Default::default()
        };
        let (report, rows, counts) = run(adapter, ScanMode::Quick);
        assert_eq!(report.state, state);
        assert_eq!(report.progress.coverage, Coverage::Unavailable);
        assert_eq!(report.progress.metrics.observed_allocated_bytes, None);
        assert_eq!(counts.anchors.load(SeqCst), 0);
        assert!(rows.managers().iter().all(|m| m.metrics().is_none()
            && m.versions().is_empty()
            && m.locations().iter().all(|l| l.outcome() == outcome)));
    }
}

#[test]
fn scan_runtime_fixture_failed_locations_and_changed_roots_are_not_zero_bytes() {
    for invalid in [false, true] {
        let mut adapter = Adapter::default();
        adapter.locations[RuntimeLayout::FnmLegacyHome as usize] =
            RuntimeLocationOutcome::Unavailable;
        adapter.insert(
            RuntimeLayout::NvmDefault,
            20,
            Tree {
                files: 1,
                fail_anchor: invalid
                    .then_some(ScanIoError::Diagnostic(ScanDiagnosticCode::RootChanged)),
                ..Default::default()
            },
        );
        let (report, rows, _) = run(adapter, ScanMode::Quick);
        assert_eq!(
            report.state,
            if invalid {
                ScanState::Error
            } else {
                ScanState::Partial
            }
        );
        assert_eq!(
            report.progress.coverage,
            if invalid {
                Coverage::Unavailable
            } else {
                Coverage::Partial
            }
        );
        let row = &rows.managers()[0].versions()[0];
        assert_eq!(
            row.metrics().map(|m| m.observed_logical_bytes.0),
            (!invalid).then_some(7)
        );
        assert_eq!(
            row.outcome(),
            if invalid {
                RuntimeVersionOutcome::Unavailable
            } else {
                RuntimeVersionOutcome::Measured
            }
        );
    }
}

#[test]
fn scan_runtime_fixture_shared_entry_boundaries_and_starved_later_managers() {
    for (mode, limit) in [(ScanMode::Quick, 25_000), (ScanMode::Deep, 250_000)] {
        for total in [limit - 1, limit + 1] {
            // Seven discovery attempts, one EOF per root, all files in NVM.
            let mut adapter = Adapter {
                discovery_attempts: 7,
                ..Default::default()
            };
            adapter.insert(
                RuntimeLayout::NvmDefault,
                22,
                Tree {
                    files: total - 9,
                    ..Default::default()
                },
            );
            adapter.insert(RuntimeLayout::VoltaDefault, 24, Tree::default());
            let (report, rows, counts) = run(adapter, mode);
            assert_eq!(report.progress.entry_attempts.0, total.min(limit));
            assert_eq!(
                report.stop_reason,
                (total > limit).then_some(StopReason::EntryLimit)
            );
            assert_eq!(
                counts.anchors.load(SeqCst),
                if total > limit { 1 } else { 2 }
            );
            assert_eq!(report.progress.metrics.unique_files.0, total - 9);
            let volta = &rows.managers()[2].versions()[0];
            if total > limit {
                assert_eq!(report.state, ScanState::Partial);
                assert_eq!(report.progress.coverage, Coverage::Partial);
                assert_eq!(volta.outcome(), RuntimeVersionOutcome::NotAttempted);
                assert!(volta.metrics().is_none());
            } else {
                assert_eq!(report.state, ScanState::Completed);
                assert_eq!(volta.outcome(), RuntimeVersionOutcome::Measured);
                assert_eq!(volta.metrics().unwrap().unique_files.0, 0);
            }
        }
    }
}

#[test]
fn scan_runtime_fixture_identity_depth_and_descriptor_limits() {
    for mode in [ScanMode::Quick, ScanMode::Deep] {
        let limits = ScanLimits::for_mode(mode);
        // With no name-stream debits the identity bound is hit by the root plus ordinary files.
        let mut adapter = Adapter::default();
        adapter.insert(
            RuntimeLayout::NvmDefault,
            22,
            Tree {
                files: limits.max_identity_records(),
                ..Default::default()
            },
        );
        let (report, _, _) = run(adapter, mode);
        assert_eq!(report.stop_reason, Some(StopReason::IdentityLimit));
        assert_eq!(
            report.progress.metrics.unique_files.0,
            limits.max_identity_records() - 1
        );
        for depth in [limits.max_child_depth(), limits.max_child_depth() + 1] {
            let mut adapter = Adapter::default();
            adapter.insert(
                RuntimeLayout::VoltaDefault,
                22,
                Tree {
                    depth,
                    files: 1,
                    ..Default::default()
                },
            );
            let (report, _, counts) = run(adapter, mode);
            assert_eq!(counts.peak.load(SeqCst), 1 + limits.max_child_depth());
            assert_eq!(
                report
                    .progress
                    .diagnostics
                    .iter()
                    .any(|d| d.code == ScanDiagnosticCode::DepthLimit),
                depth > limits.max_child_depth()
            );
        }
    }
}

#[test]
fn scan_runtime_fixture_interrupted_anchor_distinguishes_attempted_and_untouched_roots() {
    for (reason, state) in [
        (StopReason::DescriptorLimit, ScanState::Partial),
        (StopReason::Cancelled, ScanState::Cancelled),
    ] {
        let mut adapter = Adapter::default();
        adapter.insert(
            RuntimeLayout::NvmDefault,
            22,
            Tree {
                files: 1,
                ..Default::default()
            },
        );
        adapter.insert(
            RuntimeLayout::FnmLegacyHome,
            22,
            Tree {
                fail_anchor: Some(ScanIoError::Stopped(reason)),
                ..Default::default()
            },
        );
        adapter.insert(RuntimeLayout::VoltaDefault, 22, Tree::default());
        let (report, rows, counts) = run(adapter, ScanMode::Quick);
        assert_eq!(counts.anchors.load(SeqCst), 2);
        assert_eq!(report.stop_reason, Some(reason));
        assert_eq!(report.state, state);
        let [nvm, fnm, volta] = rows.managers();
        assert_eq!(nvm.versions()[0].outcome(), RuntimeVersionOutcome::Measured);
        assert_eq!(
            nvm.versions()[0]
                .metrics()
                .unwrap()
                .observed_logical_bytes
                .0,
            7
        );
        assert_eq!(
            fnm.versions()[0].outcome(),
            RuntimeVersionOutcome::Unavailable
        );
        assert_eq!(
            volta.versions()[0].outcome(),
            RuntimeVersionOutcome::NotAttempted
        );
        for manager in [fnm, volta] {
            assert_eq!(manager.versions()[0].coverage(), Coverage::Unavailable);
            assert!(manager.versions()[0].metrics().is_none());
            assert!(manager.metrics().is_none());
        }
    }
}

#[test]
fn scan_runtime_fixture_32_rows_127_groups_and_real_serialized_terminal_reserve() {
    let mode = ScanMode::Deep;
    let mut adapter = Adapter {
        max_diagnostics: true,
        ..Default::default()
    };
    for (layout, count) in [
        (RuntimeLayout::NvmDefault, 24),
        (RuntimeLayout::FnmAppleData, 7),
        (RuntimeLayout::VoltaDefault, 1),
    ] {
        for major in (1..=count).rev() {
            adapter.insert(
                layout,
                major,
                Tree {
                    files: 1,
                    fail_anchor: (layout == RuntimeLayout::VoltaDefault)
                        .then_some(ScanIoError::Diagnostic(ScanDiagnosticCode::RootChanged)),
                    ..Default::default()
                },
            );
        }
    }
    let (report, rows, _) = run(adapter, mode);
    assert_eq!(report.stop_reason, Some(StopReason::DiagnosticLimit));
    assert_eq!(report.progress.diagnostics.len(), 128);
    assert_eq!(
        report.progress.diagnostics.last().unwrap().code,
        ScanDiagnosticCode::DiagnosticLimit
    );
    assert_eq!(
        rows.managers()
            .iter()
            .map(|m| m.versions().len())
            .sum::<usize>(),
        32
    );
    let epoch = ScanEpoch::new(u32::MAX, u128::MAX, u64::MAX);
    let mut snapshot = ScanSnapshot {
        session_id: ScanSessionId::new(&epoch, u64::MAX).unwrap(),
        request_id: ScanRequestId::try_from("11111111-1111-1111-1111-111111111111".to_owned())
            .unwrap(),
        epoch,
        mode,
        state: report.state,
        revision: DecimalQuantity(u64::MAX),
        started_at: DecimalQuantity(u64::MAX),
        finished_at: Some(DecimalQuantity(u64::MAX)),
        worker_active: false,
        stop_reason: report.stop_reason,
        failure: report.failure,
        entry_attempts: report.progress.entry_attempts,
        scope: ScanSnapshotScope::NodeRuntimes(Box::new(rows)),
        metrics: report.progress.metrics,
        coverage: report.progress.coverage,
        protection: measurement_protection(),
        diagnostics: report.progress.diagnostics,
    };
    let guard = SnapshotSizeGuard::new(ScanLimits::for_mode(mode));
    let terminal = serde_json::to_vec(&snapshot).unwrap().len();
    assert!(guard.check_terminal(terminal).is_ok());
    snapshot.diagnostics.pop();
    snapshot.worker_active = true;
    snapshot.finished_at = None;
    snapshot.stop_reason = None;
    snapshot.state = ScanState::Running;
    let live = serde_json::to_vec(&snapshot).unwrap().len();
    assert!(guard.check_snapshot(live).is_ok());
    eprintln!(
        "32 runtime rows with 127/128 diagnostic groups: live {live}, terminal {terminal} bytes"
    );
}
