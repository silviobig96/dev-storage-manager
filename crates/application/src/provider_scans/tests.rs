use super::*;
use std::sync::{
    atomic::{AtomicUsize, Ordering::SeqCst},
    Arc,
};
use std::time::Duration;

#[derive(Clone, Copy, Default)]
enum Probe {
    #[default]
    Missing,
    Verified,
    Denied,
    Changed,
    Ambiguous,
    Cutoff,
    LastDiscoveryCall,
    LastRevalidationCall,
    SampleLimit,
}

#[derive(Clone, Copy, Default)]
struct Tree {
    files: u64,
    shared: bool,
    depth: usize,
    samples: u8,
}

#[derive(Default)]
struct Counts {
    probes: AtomicUsize,
    samples: AtomicUsize,
    reads: AtomicUsize,
    anchors: AtomicUsize,
    live: AtomicUsize,
    peak: AtomicUsize,
}
struct Fixture {
    probes: [Probe; 5],
    trees: [Tree; 5],
    counts: Arc<Counts>,
}

fn identity(file_id: u64) -> ObjectIdentity {
    ObjectIdentity {
        volume_uuid: [1; 16],
        file_id,
        birth_seconds: 1,
        birth_nanoseconds: 0,
    }
}
fn proof(id: ProviderRootId) -> ProviderRootProof {
    let spec = id.specification();
    let ident = identity(10 + id as u64);
    let names = match spec.marker {
        ProviderMarker::YarnClassicPackage => vec!["npm-example", "node_modules"],
        ProviderMarker::YarnModernArchive => vec!["sample-123.zip"],
        ProviderMarker::SiblingDirectory(name) | ProviderMarker::SiblingMaterializedFile(name) => {
            vec![name]
        }
    };
    ProviderRootProof::new(
        id,
        ident,
        vec![ident; spec.components.len()],
        names.into_iter().map(|s| (s.into(), ident)).collect(),
    )
    .unwrap()
}
impl ProviderDiscovery for Fixture {
    fn probe(
        &self,
        id: ProviderRootId,
        _: &ScanControl,
        budget: &mut DiscoveryBudget,
    ) -> Result<ProviderProbe, StopReason> {
        // Only issued calls debit the same discovery allowance.
        self.counts.probes.fetch_add(1, SeqCst);
        if let Err(code) = budget.charge_native_call() {
            return Ok(ProviderProbe::Unavailable(code));
        }
        for _ in 0..self.trees[id as usize].samples {
            budget.charge_sample_call(id).unwrap();
            self.counts.samples.fetch_add(1, SeqCst);
        }
        Ok(match self.probes[id as usize] {
            Probe::Missing => ProviderProbe::Missing,
            Probe::LastDiscoveryCall => {
                for _ in 1..192 {
                    budget.charge_native_call().unwrap();
                }
                ProviderProbe::Verified(proof(id))
            }
            Probe::Verified | Probe::Changed | Probe::LastRevalidationCall => {
                ProviderProbe::Verified(proof(id))
            }
            Probe::Denied => ProviderProbe::Unavailable(ScanDiagnosticCode::RootDenied),
            Probe::Ambiguous => {
                ProviderProbe::Unverified(ScanDiagnosticCode::ProviderEvidenceMissing)
            }
            Probe::Cutoff => {
                while budget.charge_native_call().is_ok() {}
                ProviderProbe::Unavailable(ScanDiagnosticCode::ProviderProbeLimit)
            }
            Probe::SampleLimit => {
                ProviderProbe::Unavailable(ScanDiagnosticCode::ProviderSampleLimit)
            }
        })
    }
}
impl ScanFilesystem for Fixture {
    fn anchor_root(
        &self,
        root: &ScanRoot,
        budget: Option<&mut DiscoveryBudget>,
        _: &dyn ScanIoControl,
    ) -> Result<Box<dyn ScanDirectory>, ScanIoError> {
        let ScanRoot::Provider(proof) = root else {
            panic!("unexpected workspace")
        };
        let id = proof.id();
        self.counts.anchors.fetch_add(1, SeqCst);
        let budget = budget.unwrap();
        budget
            .charge_native_call()
            .map_err(ScanIoError::Diagnostic)?;
        if matches!(self.probes[id as usize], Probe::LastRevalidationCall) {
            for _ in 1..192 {
                budget.charge_native_call().unwrap();
            }
        }
        if matches!(self.probes[id as usize], Probe::Changed) {
            return Err(ScanIoError::Diagnostic(ScanDiagnosticCode::RootChanged));
        }
        Ok(Cursor::open(
            self.trees[id as usize],
            id,
            proof.root_identity(),
            0,
            self.counts.clone(),
        ))
    }
}

struct Cursor {
    tree: Tree,
    root: ProviderRootId,
    identity: ObjectIdentity,
    depth: usize,
    emitted: u64,
    counts: Arc<Counts>,
}
impl Cursor {
    fn open(
        tree: Tree,
        root: ProviderRootId,
        identity: ObjectIdentity,
        depth: usize,
        counts: Arc<Counts>,
    ) -> Box<Self> {
        counts
            .peak
            .fetch_max(counts.live.fetch_add(1, SeqCst) + 1, SeqCst);
        Box::new(Self {
            tree,
            root,
            identity,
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
        self.identity
    }
    fn next_entry(&mut self, _: &dyn ScanIoControl) -> Result<Option<ScanEntry>, ScanIoError> {
        self.counts.reads.fetch_add(1, SeqCst);
        let dir = self.depth < self.tree.depth;
        if self.emitted >= if dir { 1 } else { self.tree.files } {
            return Ok(None);
        }
        self.emitted += 1;
        let size = match self.root {
            _ if self.tree.shared => 4,
            ProviderRootId::NpmCacache => 4,
            ProviderRootId::YarnModernGlobal => 5,
            _ => 6,
        };
        let id = if dir {
            100 + self.depth as u64
        } else if self.tree.shared {
            999
        } else {
            1_000_000 * (1 + self.root as u64) + self.emitted
        };
        Ok(Some(ScanEntry {
            name: format!("fixture-{}-123.zip", self.emitted).into(),
            identity: Some(identity(id)),
            facts: ReadFacts {
                kind: if dir {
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
            logical_bytes: Some(size),
            allocated_bytes: Some(512),
        }))
    }
    fn open_child(
        &mut self,
        entry: &ScanEntry,
        _: &dyn ScanIoControl,
    ) -> Result<Box<dyn ScanDirectory>, ScanIoError> {
        Ok(Self::open(
            self.tree,
            self.root,
            entry.identity.unwrap(),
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
fn run(
    probes: [Probe; 5],
    trees: [Tree; 5],
    mode: ScanMode,
) -> (ScanReport, DeveloperToolsResult, Arc<Counts>) {
    let counts = Arc::new(Counts::default());
    let fixture = || Fixture {
        probes,
        trees,
        counts: counts.clone(),
    };
    let runner = MetadataProviderRunner::new(Box::new(fixture()), Box::new(fixture()));
    let (report, rows) = runner.run(
        mode,
        &ScanControl::with_clock(mode, Arc::new(Frozen)),
        &mut |_, _| {},
    );
    assert_eq!(
        report.progress.entry_attempts.0 as usize,
        counts.samples.load(SeqCst) + counts.reads.load(SeqCst)
    );
    assert_eq!(counts.live.load(SeqCst), 0);
    (report, rows, counts)
}
#[test]
fn scan_provider_exact_candidate_boundary_discovery() {
    check_exact_boundary(Probe::LastDiscoveryCall, 1);
}
#[test]
fn scan_provider_exact_candidate_boundary_revalidation() {
    check_exact_boundary(Probe::LastRevalidationCall, 5);
}
fn check_exact_boundary(first: Probe, probes_expected: usize) {
    let mut probes = [Probe::Verified; 5];
    probes[0] = first;
    let mut trees = [Tree::default(); 5];
    trees[0].files = 1;
    let (report, rows, counts) = run(probes, trees, ScanMode::Quick);
    assert_eq!(report.state, ScanState::Partial);
    assert_eq!(report.progress.coverage, Coverage::Partial);
    assert_eq!(report.progress.metrics.observed_logical_bytes.0, 4);
    assert_eq!(rows.variants()[0].outcome(), ProviderOutcome::Measured);
    assert!(rows.variants()[1..]
        .iter()
        .all(|row| row.outcome() == ProviderOutcome::NotAttempted));
    assert_eq!(counts.probes.load(SeqCst), probes_expected);
    assert_eq!(counts.anchors.load(SeqCst), 1);
    assert_eq!(report.progress.diagnostics.len(), 1);
    assert_eq!(
        report.progress.diagnostics[0].code,
        ScanDiagnosticCode::ProviderProbeLimit
    );
}

#[test]
fn scan_provider_integration_classifies_empty_failed_and_cutoff_discovery() {
    use ProviderOutcome::*;
    for (probe, outcome, state, untouched) in [
        (Probe::Missing, Missing, ScanState::Completed, false),
        (Probe::Denied, Unavailable, ScanState::Error, false),
        (Probe::Ambiguous, Unverified, ScanState::Error, false),
        (Probe::SampleLimit, Unavailable, ScanState::Partial, false),
        (Probe::Cutoff, Unavailable, ScanState::Partial, true),
        (Probe::Changed, Unavailable, ScanState::Error, false),
    ] {
        let mut probes = [Probe::Missing; 5];
        probes[0] = probe;
        let (report, rows, counts) = run(probes, [Tree::default(); 5], ScanMode::Quick);
        assert_eq!(report.state, state);
        assert_eq!(report.progress.coverage, Coverage::Unavailable);
        assert_eq!(report.progress.metrics.observed_allocated_bytes, None);
        assert_eq!(rows.variants()[0].outcome(), outcome);
        assert!(rows.variants().iter().all(|r| r.metrics().is_none()));
        assert!(rows.variants()[1..]
            .iter()
            .all(|r| r.outcome() == if untouched { NotAttempted } else { Missing }));
        assert_eq!(counts.probes.load(SeqCst), if untouched { 1 } else { 5 });
        if outcome != Missing {
            let diag = serde_json::to_value(&report.progress.diagnostics[0]).unwrap();
            assert_eq!(diag["providerRootId"], "npm_cacache");
            assert!(!diag["message"].as_str().unwrap().contains("workspace"));
        }
    }
}
#[test]
fn scan_provider_integration_keeps_exclusive_bytes_and_successful_siblings() {
    let probes = [
        Probe::Verified,
        Probe::Missing,
        Probe::Verified,
        Probe::Verified,
        Probe::Missing,
    ];
    let mut trees = [Tree {
        files: 1,
        ..Tree::default()
    }; 5];
    trees[2].samples = 1;
    let (report, rows, _) = run(probes, trees, ScanMode::Quick);
    assert_eq!(report.state, ScanState::Completed);
    assert_eq!(report.progress.metrics.observed_logical_bytes.0, 15);
    for (i, size) in [(0, 4), (2, 5), (3, 6)] {
        assert_eq!(
            rows.variants()[i]
                .metrics()
                .unwrap()
                .observed_logical_bytes
                .0,
            size
        );
    }
    for i in [0, 3] {
        trees[i].shared = true;
    }
    let (report, rows, _) = run(probes, trees, ScanMode::Quick);
    assert_eq!(report.progress.metrics.observed_logical_bytes.0, 9);
    assert_eq!(
        rows.variants()[3]
            .metrics()
            .unwrap()
            .observed_logical_bytes
            .0,
        0
    );
    assert_eq!(
        rows.variants()[3].covered_by_root_ids(),
        &[ProviderRootId::NpmCacache]
    );
    for omission in [
        Probe::Denied,
        Probe::Changed,
        Probe::Ambiguous,
        Probe::Cutoff,
    ] {
        let mut probes = probes;
        probes[4] = omission;
        let (report, rows, _) = run(probes, trees, ScanMode::Quick);
        assert_eq!(report.state, ScanState::Partial);
        assert_eq!(report.progress.coverage, Coverage::Partial);
        assert_eq!(report.progress.metrics.unmeasured_bytes, None);
        assert_eq!(
            rows.variants()[0].coverage(),
            Coverage::CompleteWithinPolicy
        );
    }
}

// Serialize the actual transport type. Fixed synthetic session fields make the
// byte observations reproducible independently of machine PIDs and wall clocks.
fn receipt(
    label: &str,
    mode: ScanMode,
    elapsed: Duration,
    counts: &Counts,
    report: &ScanReport,
    rows: &DeveloperToolsResult,
) {
    let epoch = ScanEpoch::new(1, 1, 1);
    let snapshot = ScanSnapshot {
        session_id: ScanSessionId::new(&epoch, 1).unwrap(),
        request_id: ScanRequestId::try_from("00000001-1111-1111-1111-111111111111".to_owned())
            .unwrap(),
        epoch,
        mode,
        state: report.state,
        revision: DecimalQuantity(2),
        started_at: DecimalQuantity(0),
        finished_at: Some(DecimalQuantity(1)),
        worker_active: false,
        stop_reason: report.stop_reason,
        failure: report.failure.clone(),
        entry_attempts: report.progress.entry_attempts,
        workspaces: vec![],
        scope: ScanSnapshotScope::JavaScriptCaches(Box::new(rows.clone())),
        metrics: report.progress.metrics.clone(),
        coverage: report.progress.coverage,
        protection: measurement_protection(),
        diagnostics: report.progress.diagnostics.clone(),
    };
    let bytes = serde_json::to_vec(&snapshot).unwrap().len();
    let limits = ScanLimits::for_mode(mode);
    assert!(bytes <= limits.max_snapshot_bytes());
    eprintln!("{mode:?} {label} attempts={} samples={} peak={} slots={} slotBytes={} tableBytes={} snapshotBytes={bytes} elapsedMicros={} state={:?} reason={:?}",
        snapshot.entry_attempts.0,counts.samples.load(SeqCst),counts.peak.load(SeqCst),limits.identity_slots(),
        limits.identity_slot_bytes(),limits.identity_slots()*limits.identity_slot_bytes(),elapsed.as_micros(),report.state,report.stop_reason);
}
fn boundary(
    label: &str,
    probes: [Probe; 5],
    trees: [Tree; 5],
    mode: ScanMode,
) -> (ScanReport, DeveloperToolsResult, Arc<Counts>) {
    let start = std::time::Instant::now();
    let (report, rows, counts) = run(probes, trees, mode);
    receipt(label, mode, start.elapsed(), &counts, &report, &rows);
    (report, rows, counts)
}

#[test]
fn scan_provider_fixture_budget_exact_attempt_depth_and_identity_thresholds() {
    let probes = [
        Probe::Verified,
        Probe::Missing,
        Probe::Missing,
        Probe::Missing,
        Probe::Missing,
    ];
    for mode in [ScanMode::Quick, ScanMode::Deep] {
        let limits = ScanLimits::for_mode(mode);
        let cap = limits.max_entry_attempts();
        assert_eq!(limits.identity_slot_bytes(), 64);
        for requested in [cap - 1, cap + 1] {
            let mut trees = [Tree::default(); 5];
            let mut sampled = [Probe::Missing; 5];
            sampled[2] = Probe::Verified;
            trees[2] = Tree {
                files: requested - 2,
                shared: true,
                ..Tree::default()
            };
            trees[2].samples = 1;
            let (report, _, counts) = boundary(&format!("entry={requested}"), sampled, trees, mode);
            assert_eq!(report.progress.entry_attempts.0, requested.min(cap));
            assert_eq!(
                report.stop_reason,
                (requested > cap).then_some(StopReason::EntryLimit)
            );
            assert_eq!(report.progress.metrics.unique_files.0, 1);
            assert_eq!(counts.samples.load(SeqCst), 1);
            assert_eq!(counts.peak.load(SeqCst), 1);
        }
        for target in [
            limits.max_identity_records() - 1,
            limits.max_identity_records() + 1,
        ] {
            let mut trees = [Tree::default(); 5];
            trees[0].files = target - 1;
            let (report, _, _) = boundary(&format!("identity={target}"), probes, trees, mode);
            assert_eq!(
                report.stop_reason,
                (target > limits.max_identity_records()).then_some(StopReason::IdentityLimit)
            );
            assert_eq!(
                report.progress.metrics.unique_files.0,
                target.min(limits.max_identity_records()) - 1
            );
            assert_eq!(report.progress.entry_attempts.0, target.min(cap));
        }
        for target in [limits.max_child_depth() - 1, limits.max_child_depth() + 1] {
            let mut trees = [Tree::default(); 5];
            trees[0].depth = target;
            trees[0].files = 1;
            let (report, _, counts) = boundary(&format!("depth={target}"), probes, trees, mode);
            assert_eq!(
                report
                    .progress
                    .diagnostics
                    .iter()
                    .any(|d| d.code == ScanDiagnosticCode::DepthLimit),
                target > limits.max_child_depth()
            );
            let peak = counts.peak.load(SeqCst);
            assert_eq!(peak, 1 + target.min(limits.max_child_depth()));
            assert!(peak <= limits.max_descriptors());
            assert_eq!(
                report.progress.entry_attempts.0,
                if target > limits.max_child_depth() {
                    2 * peak as u64
                } else {
                    2 * target as u64 + 2
                }
            );
        }
    }
}

#[test]
fn scan_provider_fixture_budget_discovery_and_traversal_share_diagnostic_slots() {
    use DiagnosticSeverity::{Error, Info, Warning};
    use ScanDiagnosticCode::*;
    let id = ProviderRootId::NpmCacache;
    for mode in [ScanMode::Quick, ScanMode::Deep] {
        let limits = ScanLimits::for_mode(mode);
        let mut groups = ScanDiagnostics::new(limits).unwrap();
        let mut inserted = 0;
        'seed: for spec in catalog() {
            for code in [
                ProviderEvidenceMissing,
                ProviderEntryExcluded,
                ProviderProbeLimit,
                ProviderSampleLimit,
                EntryDenied,
                RootMissing,
                RootDenied,
                SymlinkExcluded,
                MountExcluded,
            ] {
                for severity in [Info, Warning, Error] {
                    groups
                        .record(Some(ScanRootKey::Provider(spec.root_id)), code, severity)
                        .unwrap();
                    inserted += 1;
                    if inserted == 127 {
                        break 'seed;
                    }
                }
            }
        }
        let fixture = Fixture {
            probes: [Probe::Changed; 5],
            trees: [Tree::default(); 5],
            counts: Arc::default(),
        };
        let start = std::time::Instant::now();
        let report = scan_roots_with_diagnostics(
            vec![ScanRoot::Provider(proof(id))],
            limits,
            &fixture,
            &ScanControl::with_clock(mode, Arc::new(Frozen)),
            0,
            groups,
            &mut |_| {},
        );
        assert_eq!(report.stop_reason, Some(StopReason::DiagnosticLimit));
        assert_eq!(report.progress.diagnostics.len(), 128);
        assert_eq!(
            report.progress.diagnostics.last().unwrap().code,
            DiagnosticLimit
        );
        assert_eq!(report.progress.entry_attempts.0, 0);
        let elapsed = start.elapsed();
        let (progress, rows) = project(&DeveloperToolsResult::pending(), report.progress);
        let report = ScanReport {
            progress,
            state: report.state,
            stop_reason: report.stop_reason,
            failure: report.failure,
        };
        receipt("groups=128", mode, elapsed, &fixture.counts, &report, &rows);
    }
}

struct BlockedProbe {
    issued: std::sync::mpsc::Sender<()>,
    release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}
impl ProviderDiscovery for BlockedProbe {
    fn probe(
        &self,
        id: ProviderRootId,
        control: &ScanControl,
        budget: &mut DiscoveryBudget,
    ) -> Result<ProviderProbe, StopReason> {
        if id == ProviderRootId::NpmCacache {
            return Ok(ProviderProbe::Missing);
        }
        assert_eq!(id, ProviderRootId::YarnClassicV6);
        budget.charge_sample_call(id).unwrap();
        self.issued.send(()).unwrap();
        self.release
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        control.checkpoint()?;
        Ok(ProviderProbe::Unverified(
            ScanDiagnosticCode::ProviderEvidenceMissing,
        ))
    }
}
#[test]
fn scan_provider_fixture_budget_cancel_blocked_discovery_keeps_debits_and_pending_rows() {
    for mode in [ScanMode::Quick, ScanMode::Deep] {
        let (issued, observed) = std::sync::mpsc::channel();
        let (release, held) = std::sync::mpsc::channel();
        let counts = Arc::<Counts>::default();
        let runner = MetadataProviderRunner::new(
            Box::new(BlockedProbe {
                issued,
                release: held.into(),
            }),
            Box::new(Fixture {
                probes: [Probe::Missing; 5],
                trees: [Tree::default(); 5],
                counts: counts.clone(),
            }),
        );
        let control = Arc::new(ScanControl::with_clock(mode, Arc::new(Frozen)));
        let thread_control = control.clone();
        let worker = std::thread::spawn(move || runner.run(mode, &thread_control, &mut |_, _| {}));
        observed.recv_timeout(Duration::from_secs(5)).unwrap();
        control.cancel();
        assert!(!worker.is_finished());
        release.send(()).unwrap();
        let (report, rows) = worker.join().unwrap();
        assert_eq!(report.stop_reason, Some(StopReason::Cancelled));
        assert_eq!(report.state, ScanState::Cancelled);
        assert_eq!(report.progress.coverage, Coverage::Unavailable);
        assert_eq!(report.progress.entry_attempts.0, 1);
        assert_eq!(counts.anchors.load(SeqCst), 0);
        assert_eq!(rows.variants()[0].outcome(), ProviderOutcome::Missing);
        assert!(rows.variants()[1..]
            .iter()
            .all(|r| r.outcome() == ProviderOutcome::NotAttempted));
    }
}

#[test]
fn scan_provider_integration_workspace_overlap_is_independent() {
    use dev_storage_core::workspaces::*;
    let tree = Tree {
        files: 1,
        shared: true,
        ..Tree::default()
    };
    let (tools, _, _) = run(
        [
            Probe::Verified,
            Probe::Missing,
            Probe::Missing,
            Probe::Missing,
            Probe::Missing,
        ],
        [tree; 5],
        ScanMode::Quick,
    );
    struct Overlap(Tree);
    impl ScanFilesystem for Overlap {
        fn anchor_root(
            &self,
            root: &ScanRoot,
            budget: Option<&mut DiscoveryBudget>,
            _: &dyn ScanIoControl,
        ) -> Result<Box<dyn ScanDirectory>, ScanIoError> {
            assert!(matches!(root, ScanRoot::Workspace(_)) && budget.is_none());
            Ok(Cursor::open(
                self.0,
                ProviderRootId::NpmCacache,
                proof(ProviderRootId::NpmCacache).root_identity(),
                0,
                Arc::default(),
            ))
        }
    }
    let root = StoredWorkspace {
        id: WorkspaceId::try_from(1).unwrap(),
        root: ValidatedWorkspace {
            selected_path: "/fixture/cache".into(),
            canonical_path: "/fixture/cache".into(),
            identity: DirectoryIdentity::new("fixture"),
        },
        enabled: true,
        created_at: 1,
        updated_at: 1,
    };
    let workspace = scan(
        vec![root],
        ScanMode::Quick,
        &Overlap(tree),
        &ScanControl::new(ScanMode::Quick),
        &mut |_| {},
    );
    assert_eq!(workspace.progress.workspaces.len(), 1);
    assert!(tools.progress.workspaces.is_empty());
    assert_eq!(tools.progress.metrics.observed_logical_bytes.0, 4);
    assert_eq!(workspace.progress.metrics.observed_logical_bytes.0, 4);
    assert_eq!(workspace.progress.metrics.references_deduplicated.0, 0);
}
