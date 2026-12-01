use super::super::scanner::tests::{count_descriptors, on_read, take_events, Event};
use super::{NativeRuntimeProviders, RuntimeDiscoveryReport};
use dev_storage_core::{
    providers::{RuntimeLayout::*, RuntimeLocationOutcome::*, *},
    scanner::*,
};
use std::{
    collections::BTreeSet,
    ffi::CString,
    fs,
    os::unix::{ffi::OsStrExt, fs::symlink, fs::PermissionsExt},
    path::{Path, PathBuf},
    sync::{atomic::Ordering::SeqCst, Mutex},
};
use tempfile::TempDir;

// Construct literal documented layouts independently of the production catalog.
fn parent(layout: RuntimeLayout) -> &'static str {
    match layout {
        NvmDefault => ".nvm/versions/node",
        FnmXdgDefault => ".local/share/fnm/node-versions",
        FnmLegacyHome => ".fnm/node-versions",
        FnmAppleData => "Library/Application Support/fnm/node-versions",
        VoltaDefault => ".volta/tools/image/node",
    }
}

struct Fixture {
    _temporary: TempDir,
    home: PathBuf,
    native: NativeRuntimeProviders,
}

impl Fixture {
    fn new() -> Self {
        let temporary = tempfile::tempdir_in("/private/tmp").unwrap();
        let home = temporary.path().join("one/two/three/four/five");
        fs::create_dir_all(&home).unwrap();
        let home = home.canonicalize().unwrap();
        assert_eq!(home.components().count() - 1, 8);
        Self {
            native: NativeRuntimeProviders::fixture(home.clone()),
            home,
            _temporary: temporary,
        }
    }

    fn root(&self, layout: RuntimeLayout, major: u32) -> PathBuf {
        let prefix = if layout == VoltaDefault { "" } else { "v" };
        let path = self
            .home
            .join(parent(layout))
            .join(format!("{prefix}{major}.0.0"));
        match layout {
            FnmXdgDefault | FnmLegacyHome | FnmAppleData => path.join("installation"),
            _ => path,
        }
    }

    fn version(&self, layout: RuntimeLayout, major: u32, executable: bool) {
        let bin = self.root(layout, major).join("bin");
        fs::create_dir_all(&bin).unwrap();
        let marker = bin.join("node");
        fs::write(&marker, b"x").unwrap();
        permissions(&marker, if executable { 0o711 } else { 0o644 });
    }

    fn discover(&self) -> RuntimeDiscoveryReport {
        self.native.discover(
            &ScanControl::new(ScanMode::Deep),
            &mut DiscoveryBudget::runtime_discovery(),
        )
    }
}

fn permissions(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn issued(events: &[Event]) -> usize {
    events
        .iter()
        .filter(|event| matches!(event, Event::Call))
        .count()
}

fn reads(events: &[Event]) -> usize {
    events
        .iter()
        .filter(|event| matches!(event, Event::Enumerate(_)))
        .count()
}

fn only_directory_opens(events: &[Event]) {
    for event in events {
        if let Event::Open { flags, .. } | Event::OpenAt { flags, .. } = event {
            assert_ne!(flags & libc::O_DIRECTORY, 0, "{event:?}");
            assert_ne!(flags & libc::O_NOFOLLOW, 0, "{event:?}");
        }
    }
}

fn key(layout: RuntimeLayout, major: u32) -> RuntimeVersionKey {
    RuntimeVersionKey::new(layout, RuntimeVersion::new(major, 0, 0))
}

#[test]
fn runtime_missing_and_individual_layouts_use_only_their_direct_name_stream() {
    for active in [
        None,
        Some(NvmDefault),
        Some(FnmXdgDefault),
        Some(FnmLegacyHome),
        Some(FnmAppleData),
        Some(VoltaDefault),
    ] {
        let f = Fixture::new();
        if let Some(layout) = active {
            f.version(layout, 22, true);
        }
        take_events();
        let fds = count_descriptors();
        let mut budget = DiscoveryBudget::runtime_discovery();
        let report = f
            .native
            .discover(&ScanControl::new(ScanMode::Deep), &mut budget);
        let events = take_events();
        assert_eq!(report.stop_reason, None);
        assert_eq!(fds.live.load(SeqCst), 0);
        assert_eq!(report.proofs.len(), usize::from(active.is_some()));
        assert_eq!(usize::from(budget.native_calls()), issued(&events));
        assert_eq!(
            budget.cursor_attempts(),
            if active.is_some() { 2 } else { 0 }
        );
        assert_eq!(reads(&events), if active.is_some() { 4 } else { 0 });
        only_directory_opens(&events);
        for layout in RuntimeLayout::ALL {
            assert_eq!(
                report.locations[layout as usize].outcome,
                if active == Some(layout) {
                    Checked
                } else {
                    Missing
                }
            );
        }
    }
}

// Observe the actual engine entry point. The trace is split at anchor boundaries
// so revalidation calls are counted independently of recursive walk operations.
struct CountAnchors<'a> {
    native: &'a NativeRuntimeProviders,
    calls: Mutex<Vec<(RuntimeVersionKey, usize, usize, usize)>>,
}

impl ScanFilesystem for CountAnchors<'_> {
    fn anchor_root(
        &self,
        root: &ScanRoot,
        budget: Option<&mut DiscoveryBudget>,
        control: &dyn ScanIoControl,
    ) -> Result<Box<dyn ScanDirectory>, ScanIoError> {
        let ScanRoot::Runtime(proof) = root else {
            panic!("mixed fixture")
        };
        only_directory_opens(&take_events());
        let budget = budget.unwrap();
        let before = budget.native_calls();
        let result = self.native.anchor_root(root, Some(budget), control);
        let events = take_events();
        only_directory_opens(&events);
        assert_eq!(reads(&events), 0);
        assert_eq!(issued(&events), usize::from(budget.native_calls() - before));
        self.calls.lock().unwrap().push((
            proof.key(),
            issued(&events),
            events
                .iter()
                .filter(|e| matches!(e, Event::IdentityAttributes))
                .count(),
            events
                .iter()
                .filter(|e| matches!(e, Event::FailedCall))
                .count(),
        ));
        result
    }
}

#[derive(Copy, Clone)]
pub(super) enum Stage {
    Home,
    List(RuntimeLayout),
    Probe(RuntimeLayout),
    Sweep(RuntimeLayout),
}
#[derive(Default, Debug)]
struct Breakdown {
    home: usize,
    lists: [usize; 5],
    probes: [usize; 5],
    sweeps: [usize; 5],
    candidate_count: usize,
    candidate_bytes: usize,
    reserved_candidate_bytes: usize,
}
thread_local! {
    static BREAKDOWN: std::cell::RefCell<Breakdown> = std::cell::RefCell::new(Breakdown::default());
}
pub(super) struct Phase {
    stage: Stage,
    start: usize,
}
pub(super) fn phase(stage: Stage) -> Phase {
    Phase {
        stage,
        start: super::super::scanner::tests::issued_call_count(),
    }
}
impl Drop for Phase {
    fn drop(&mut self) {
        let issued = super::super::scanner::tests::issued_call_count() - self.start;
        BREAKDOWN.with_borrow_mut(|counts| {
            let slot = match self.stage {
                Stage::Home => &mut counts.home,
                Stage::List(l) => &mut counts.lists[l as usize],
                Stage::Probe(l) => &mut counts.probes[l as usize],
                Stage::Sweep(l) => &mut counts.sweeps[l as usize],
            };
            *slot += issued;
        });
    }
}
pub(super) fn candidate_storage(states: &[super::LayoutState; 5]) {
    BREAKDOWN.with_borrow_mut(|b| {
        b.candidate_count = states.iter().map(|s| s.candidates.len()).sum();
        b.candidate_bytes = b.candidate_count * size_of::<RuntimeVersionKey>();
        b.reserved_candidate_bytes = states
            .iter()
            .map(|s| s.candidates.capacity() * size_of::<RuntimeVersionKey>())
            .sum();
    });
}

pub(in super::super) fn candidate_storage_bytes() -> (usize, usize) {
    BREAKDOWN.with_borrow(|b| (b.candidate_bytes, b.reserved_candidate_bytes))
}

fn print_receipt(
    label: &str,
    mode: ScanMode,
    budget: &DiscoveryBudget,
    result: &RuntimeDiscoveryReport,
    trace: (&[Event], usize),
    fixture: &Fixture,
    control: &ScanControl,
) -> (Option<RootScanReport>, u64) {
    let (trace, peak_discovery) = trace;
    let issued_calls = issued(trace);
    assert_eq!(issued_calls, usize::from(budget.native_calls()));
    let breakdown = BREAKDOWN.with(|slot| slot.take());
    assert_eq!(
        breakdown.home
            + breakdown
                .lists
                .iter()
                .chain(&breakdown.probes)
                .chain(&breakdown.sweeps)
                .sum::<usize>(),
        issued_calls
    );
    assert!(breakdown.reserved_candidate_bytes <= 320 * size_of::<RuntimeVersionKey>());
    let selection_bytes: usize = result
        .proofs
        .iter()
        .map(|p| size_of::<RuntimeRootProof>() + size_of_val(p.components()))
        .sum();
    let reserved_proof_bytes = selection_bytes
        + (result.proofs.capacity() - result.proofs.len()) * size_of::<RuntimeRootProof>();
    assert!(reserved_proof_bytes <= 32 * 1024);
    let anchors = CountAnchors {
        native: &fixture.native,
        calls: Mutex::default(),
    };
    let traversal_fds = count_descriptors();
    let report = (!result.proofs.is_empty()).then(|| {
        scan_roots(
            result
                .proofs
                .iter()
                .cloned()
                .map(ScanRoot::Runtime)
                .collect(),
            mode,
            &anchors,
            control,
            budget.cursor_attempts(),
            &mut |_| {},
        )
    });
    only_directory_opens(&take_events());
    assert_eq!(traversal_fds.live.load(SeqCst), 0);
    let anchors = anchors.calls.into_inner().unwrap();
    let revalidation = anchors.iter().map(|(_, calls, _, _)| calls).sum::<usize>();
    assert!(revalidation <= 2048);
    let mut per_layout = [0; 5];
    for (key, count, _, _) in &anchors {
        per_layout[key.layout() as usize] += count;
    }
    let attempts = report.as_ref().map_or(0, |r| {
        r.progress.entry_attempts.0 - budget.cursor_attempts()
    });
    let revalidation_identity: usize = anchors.iter().map(|(_, _, identity, _)| identity).sum();
    let revalidation_failures: usize = anchors.iter().map(|(_, _, _, failures)| failures).sum();
    let dots = trace.iter().filter(|e| matches!(e, Event::Dot)).count();
    let eof = trace.iter().filter(|e| matches!(e, Event::Eof)).count();
    let peak_walk = traversal_fds.peak.load(SeqCst);
    let outcomes = result.locations.each_ref().map(|row| row.outcome);
    let failures = trace
        .iter()
        .filter(|e| matches!(e, Event::FailedCall))
        .count();
    let identity = trace
        .iter()
        .filter(|e| matches!(e, Event::IdentityAttributes))
        .count();
    eprintln!("{label} {mode:?}: names {} raw {} dots {dots} EOF {eof} candidate attempts {} selected {} discovery {issued_calls} including failures {failures} identity_attrs {identity}; revalidation {revalidation} identity_attrs {revalidation_identity} failures {revalidation_failures} by layout {per_layout:?}; walker {attempts}; peak FDs {peak_discovery}/{peak_walk}; proof bytes used/reserved {selection_bytes}/{reserved_proof_bytes}; discovery {breakdown:?}; locations {outcomes:?}; engine {:?}",
        budget.cursor_attempts(), reads(trace), budget.runtime_candidate_attempts(), result.proofs.len(), report.as_ref().map(|r| r.state));
    (report, attempts)
}

fn boundary_receipt(
    f: &Fixture,
    label: &str,
    mode: ScanMode,
) -> (RuntimeDiscoveryReport, DiscoveryBudget) {
    let control = ScanControl::new(mode);
    let fds = count_descriptors();
    let mut budget = DiscoveryBudget::runtime_discovery();
    take_events();
    BREAKDOWN.with(|slot| slot.take());
    let result = f.native.discover(&control, &mut budget);
    let trace = take_events();
    assert_eq!(fds.live.load(SeqCst), 0);
    only_directory_opens(&trace);
    print_receipt(
        label,
        mode,
        &budget,
        &result,
        (&trace, fds.peak.load(SeqCst)),
        f,
        &control,
    );
    (result, budget)
}

#[test]
fn runtime_native_eight_component_home_21_and_32_roots_fit_both_phase_budgets() {
    for (label, counts, logical_reads, raw_reads, expected_roots) in [
        ("nvm-21", [21, 0, 0, 0, 0], 22, 24, 21),
        ("group-32", [24, 3, 2, 1, 2], 37, 47, 32),
    ] {
        let f = Fixture::new();
        for (layout, count) in RuntimeLayout::ALL.into_iter().zip(counts) {
            for major in 1..=count {
                f.version(layout, major, true);
            }
        }
        for mode in [ScanMode::Quick, ScanMode::Deep] {
            let control = ScanControl::new(mode);
            let mut budget = DiscoveryBudget::runtime_discovery();
            let discovery_fds = count_descriptors();
            take_events();
            BREAKDOWN.with(|slot| slot.take());
            let result = f.native.discover(&control, &mut budget);
            let trace = take_events();
            assert_eq!(result.stop_reason, None);
            assert_eq!(discovery_fds.live.load(SeqCst), 0);
            assert_eq!(budget.cursor_attempts(), logical_reads);
            assert_eq!(reads(&trace), raw_reads);
            assert_eq!(issued(&trace), usize::from(budget.native_calls()));
            assert!(issued(&trace) <= 1536);
            assert_eq!(
                usize::from(budget.runtime_candidate_attempts()),
                expected_roots
            );
            assert_eq!(result.proofs.len(), expected_roots);
            let actual: BTreeSet<_> = result.proofs.iter().map(RuntimeRootProof::key).collect();
            for (layout, count) in RuntimeLayout::ALL.into_iter().zip(counts) {
                assert_eq!(
                    result.locations[layout as usize].outcome,
                    if count > 0 { Checked } else { Missing }
                );
                for major in 1..=count {
                    assert!(actual.contains(&key(layout, major)));
                }
            }
            only_directory_opens(&trace);
            let (report, walk) = print_receipt(
                label,
                mode,
                &budget,
                &result,
                (&trace, discovery_fds.peak.load(SeqCst)),
                &f,
                &control,
            );
            let report = report.unwrap();
            assert_eq!(report.state, ScanState::Completed);
            assert_eq!(
                report.progress.metrics.unique_files.0,
                expected_roots as u64
            );
            assert_eq!(
                report.progress.metrics.observed_logical_bytes.0,
                expected_roots as u64
            );
            assert_eq!(walk, 4 * expected_roots as u64);
        }
    }
}

#[test]
fn runtime_manager_and_group_caps_keep_numeric_rank_and_round_robin() {
    let f = Fixture::new();
    for major in 1..=25 {
        f.version(NvmDefault, major, true);
    }
    let (result, _) = boundary_receipt(&f, "manager-25", ScanMode::Deep);
    assert_eq!(result.proofs.len(), 24);
    assert_eq!(result.locations[0].outcome, Limited);
    assert_eq!(result.locations[0].counts.capped_candidates.0, 1);
    let selected: BTreeSet<_> = result.proofs.iter().map(RuntimeRootProof::key).collect();
    assert!(!selected.contains(&key(NvmDefault, 1)));
    assert!(selected.contains(&key(NvmDefault, 25)));

    let f = Fixture::new();
    for layout in [NvmDefault, FnmLegacyHome, VoltaDefault] {
        for major in 1..=11 {
            f.version(layout, major, true);
        }
    }
    let (result, _) = boundary_receipt(&f, "group-33", ScanMode::Deep);
    assert_eq!(result.proofs.len(), 32);
    let selected: BTreeSet<_> = result.proofs.iter().map(RuntimeRootProof::key).collect();
    assert!(selected.contains(&key(NvmDefault, 1)));
    assert!(selected.contains(&key(FnmLegacyHome, 1)));
    assert!(!selected.contains(&key(VoltaDefault, 1)));
    assert_eq!(result.locations[4].outcome, Limited);
    assert_eq!(result.locations[4].counts.capped_candidates.0, 1);
}

#[test]
fn runtime_64th_name_can_be_eof_and_65th_is_never_issued_or_guessed() {
    for (names, outcome, expected_raw) in [(63, Checked, 66), (64, Limited, 66), (65, Limited, 66)]
    {
        let f = Fixture::new();
        let path = f.home.join(parent(NvmDefault));
        fs::create_dir_all(&path).unwrap();
        for i in 0..names {
            fs::create_dir(path.join(format!("alias-{i:02}"))).unwrap();
        }
        take_events();
        let control = ScanControl::new(ScanMode::Quick);
        let fds = count_descriptors();
        BREAKDOWN.with(|slot| slot.take());
        let mut budget = DiscoveryBudget::runtime_discovery();
        let result = f.native.discover(&control, &mut budget);
        let events = take_events();
        print_receipt(
            &format!("names-{names}"),
            ScanMode::Quick,
            &budget,
            &result,
            (&events, fds.peak.load(SeqCst)),
            &f,
            &control,
        );
        assert_eq!(budget.cursor_attempts(), 64);
        assert_eq!(reads(&events), expected_raw);
        assert_eq!(budget.runtime_candidate_attempts(), 0);
        assert_eq!(result.locations[0].outcome, outcome);
        assert_eq!(
            result.locations[0].counts.policy_excluded_entries.0,
            names.min(64)
        );
        assert_eq!(result.locations[0].counts.capped_candidates.0, 0);
        assert!(result.proofs.is_empty());
        assert!(!events
            .iter()
            .any(|event| matches!(event, Event::OpenAt { name, .. } |
            Event::MetadataAt { name, .. } if name.starts_with(b"alias-"))));
    }
}

#[test]
fn runtime_64th_candidate_can_verify_after_rejections_and_the_65th_is_unchecked() {
    for count in [64u32, 65] {
        let f = Fixture::new();
        // Separate layouts avoid reaching the per-layout name cap. Numeric
        // sorting across all fnm layouts positions the good marker at probe 64.
        for major in 1..=count {
            let layout = if major % 2 == 0 {
                FnmAppleData
            } else {
                FnmXdgDefault
            };
            f.version(layout, major, major == count - 63);
        }
        let (result, budget) = boundary_receipt(&f, &format!("probes-{count}"), ScanMode::Deep);
        assert_eq!(budget.cursor_attempts(), u64::from(count) + 2);
        assert_eq!(budget.runtime_candidate_attempts(), 64);
        assert_eq!(result.proofs.len(), 1);
        assert_eq!(
            result.proofs[0].key().version(),
            RuntimeVersion::new(count - 63, 0, 0)
        );
        let locations = &result.locations;
        assert_eq!(
            locations
                .iter()
                .map(|row| row.counts.unverified_candidates.0)
                .sum::<u64>(),
            63
        );
        assert_eq!(
            locations
                .iter()
                .map(|row| row.counts.capped_candidates.0)
                .sum::<u64>(),
            u64::from(count - 64)
        );
        assert_eq!(
            locations[FnmXdgDefault as usize].outcome,
            if count == 65 { Limited } else { Unverified }
        );
    }
}

// A test-only prefix of genuine, issued metadata calls on the controlled
// fixture. Keep it separate in receipts from the actual adapter operation.
fn charge_fixture_metadata(
    fd: &fs::File,
    control: &ScanControl,
    budget: &mut DiscoveryBudget,
    calls: usize,
) {
    use std::os::fd::AsRawFd;
    let io = super::Meter {
        control,
        budget: &Mutex::new(budget),
        first_read: None,
    };
    for _ in 0..calls {
        super::super::scanner::stat(fd.as_raw_fd(), None, &io).unwrap();
    }
}

#[test]
fn runtime_native_call_ceilings_charge_the_last_issued_call_and_refuse_the_next() {
    let f = Fixture::new();
    let control = ScanControl::new(ScanMode::Deep);
    f.version(NvmDefault, 22, true);
    let proof = f.discover().proofs.pop().unwrap();
    let root = ScanRoot::Runtime(proof);
    for phase in ["discovery", "revalidation"] {
        let (mut budget, limit) = if phase == "discovery" {
            (DiscoveryBudget::runtime_discovery(), 1536)
        } else {
            (DiscoveryBudget::runtime_revalidation(), 2048)
        };
        let seed_fd = fs::File::open(&f.home).unwrap();
        take_events();
        charge_fixture_metadata(&seed_fd, &control, &mut budget, limit - 1);
        let prefix = take_events();
        assert_eq!(issued(&prefix), limit - 1);
        for expected_issued in [1, 0] {
            take_events();
            if phase == "discovery" {
                let result = f.native.discover(&control, &mut budget);
                assert!(result.proofs.is_empty());
                assert!(result
                    .locations
                    .iter()
                    .all(|layout| matches!(layout.outcome, Limited | NotAttempted)));
            } else {
                assert!(matches!(
                    f.native.anchor_root(&root, Some(&mut budget), &control),
                    Err(ScanIoError::Diagnostic(
                        ScanDiagnosticCode::ProviderProbeLimit
                    ))
                ));
            }
            assert_eq!(issued(&take_events()), expected_issued);
            assert_eq!(usize::from(budget.native_calls()), limit);
            eprintln!("forced {phase} ceiling {limit}, fixture-prefix fstats {}, adapter calls {expected_issued}, names {}, candidates {}", limit - 1, budget.cursor_attempts(), budget.runtime_candidate_attempts());
        }
    }
}

#[test]
fn runtime_fnm_equal_numeric_keys_keep_distinct_layouts_and_tie_break_at_manager_cap() {
    let f = Fixture::new();
    for major in 2..=23 {
        f.version(FnmAppleData, major, true);
    }
    for layout in [FnmXdgDefault, FnmLegacyHome, FnmAppleData] {
        f.version(layout, 1, true);
    }
    let result = f.discover();
    let keys: BTreeSet<_> = result.proofs.iter().map(RuntimeRootProof::key).collect();
    assert_eq!(keys.len(), 24);
    assert!(keys.contains(&key(FnmXdgDefault, 1)));
    assert!(keys.contains(&key(FnmLegacyHome, 1)));
    assert!(!keys.contains(&key(FnmAppleData, 1)));
    assert_eq!(
        result.locations[FnmAppleData as usize]
            .counts
            .capped_candidates
            .0,
        1
    );
}

#[test]
fn runtime_failed_parent_read_is_one_attempt_and_cancellation_releases_the_stream() {
    for cancel in [false, true] {
        let f = Fixture::new();
        f.version(NvmDefault, 22, true);
        let control = std::sync::Arc::new(ScanControl::new(ScanMode::Deep));
        let stopped = control.clone();
        on_read(move || {
            if cancel {
                stopped.cancel();
                Ok(())
            } else {
                Err(ScanIoError::Diagnostic(ScanDiagnosticCode::EntryDenied))
            }
        });
        take_events();
        let fds = count_descriptors();
        let mut budget = DiscoveryBudget::runtime_discovery();
        let result = f.native.discover(&control, &mut budget);
        let events = take_events();
        assert_eq!(budget.cursor_attempts(), 1);
        assert_eq!(reads(&events), 1);
        assert_eq!(issued(&events), usize::from(budget.native_calls()));
        assert_eq!(fds.live.load(SeqCst), 0);
        assert!(result.proofs.is_empty());
        assert_eq!(result.stop_reason, cancel.then_some(StopReason::Cancelled));
        if !cancel {
            assert_eq!(result.locations[0].outcome, Unavailable);
        }
    }
}

#[test]
fn runtime_symlinked_or_denied_parent_is_never_enumerated() {
    for denied in [false, true] {
        let f = Fixture::new();
        f.version(NvmDefault, 22, true);
        let path = f.home.join(parent(NvmDefault));
        if denied {
            permissions(&path, 0);
        } else {
            let moved = f.home.join("unrelated");
            fs::rename(&path, &moved).unwrap();
            symlink(&moved, &path).unwrap();
        }
        take_events();
        let result = f.discover();
        let events = take_events();
        if denied {
            permissions(&path, 0o755);
        }
        assert!(result.proofs.is_empty());
        assert_eq!(result.locations[0].outcome, Unavailable);
        assert_eq!(reads(&events), 0);
        only_directory_opens(&events);
    }
}

#[test]
fn runtime_no_symlink_special_file_case_alias_or_nonexecutable_can_prove_a_version() {
    for bad in ["version", "bin", "marker", "fifo", "spelling", "executable"] {
        let f = Fixture::new();
        f.version(NvmDefault, 22, bad != "executable");
        let root = f.root(NvmDefault, 22);
        let node = root.join("bin/node");
        match bad {
            "version" | "bin" | "marker" => {
                let path = match bad {
                    "version" => root,
                    "bin" => root.join("bin"),
                    _ => node,
                };
                let moved = f.home.join("target");
                fs::rename(&path, &moved).unwrap();
                symlink(&moved, path).unwrap();
            }
            "fifo" => {
                fs::rename(&node, f.home.join("unused-marker")).unwrap();
                let name = CString::new(node.as_os_str().as_bytes()).unwrap();
                // SAFETY: fixture-only absolute path in a live NUL-terminated CString.
                assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o711) }, 0);
            }
            "spelling" => {
                fs::rename(&node, root.join("bin/Node")).unwrap();
            }
            "executable" => {}
            _ => unreachable!(),
        }
        // An out-of-policy alias name is never probed even if it points at a
        // complete image. The valid lower version is still considered.
        f.version(NvmDefault, 21, true);
        symlink(
            f.root(NvmDefault, 21),
            f.home.join(parent(NvmDefault)).join("current"),
        )
        .unwrap();
        take_events();
        let result = f.discover();
        let events = take_events();
        assert_eq!(
            result
                .proofs
                .iter()
                .map(RuntimeRootProof::key)
                .collect::<Vec<_>>(),
            [key(NvmDefault, 21)],
            "{bad}"
        );
        assert_eq!(result.locations[0].counts.policy_excluded_entries.0, 1);
        assert!(!events
            .iter()
            .any(|event| matches!(event, Event::OpenAt { name, .. } |
            Event::MetadataAt { name, .. } if name == b"current")));
        only_directory_opens(&events);
    }
}

#[test]
fn runtime_revalidation_refuses_changed_parent_component_marker_identity_or_mode() {
    for replaced in [
        "home",
        "prefix",
        "version",
        "installation",
        "bin",
        "marker",
        "mode",
        "parent-times",
    ] {
        let f = Fixture::new();
        f.version(FnmXdgDefault, 22, true);
        let proof = f.discover().proofs.pop().unwrap();
        let layout_parent = f.home.join(parent(FnmXdgDefault));
        let root = f.root(FnmXdgDefault, 22);
        match replaced {
            "parent-times" => {
                fs::create_dir(layout_parent.join("foreign")).unwrap();
            }
            "mode" => permissions(&root.join("bin/node"), 0o700),
            other => {
                let path = match other {
                    "home" => f.home.clone(),
                    "prefix" => f.home.join(".local/share"),
                    "version" => layout_parent.join("v22.0.0"),
                    "installation" => root.clone(),
                    "bin" => root.join("bin"),
                    "marker" => root.join("bin/node"),
                    _ => unreachable!(),
                };
                fs::rename(path, f._temporary.path().join("previous")).unwrap();
                f.version(FnmXdgDefault, 22, true);
            }
        }
        take_events();
        let result = f.native.anchor_root(
            &ScanRoot::Runtime(proof),
            Some(&mut DiscoveryBudget::runtime_revalidation()),
            &ScanControl::new(ScanMode::Deep),
        );
        let trace = take_events();
        assert!(result.is_err(), "{replaced}");
        assert!(
            !trace
                .iter()
                .any(|event| matches!(event, Event::OpenAt { flags, .. }
            if flags & libc::O_EVTONLY == 0)),
            "readable descriptor opened after {replaced} changed"
        );
        assert_eq!(reads(&trace), 0);
        if replaced == "parent-times" {
            assert!(matches!(
                result,
                Err(ScanIoError::Diagnostic(
                    ScanDiagnosticCode::RuntimeParentChanged
                ))
            ));
        }
    }
}

// One-shot fixture interventions at deterministic observation boundaries. The
// adapter remains responsible for all native reads and decisions.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Milestone {
    Listed(RuntimeLayout),
    Verified(RuntimeVersionKey),
}
type Intervention = (Milestone, Box<dyn FnOnce()>);
thread_local! {
    static INTERVENTION: std::cell::RefCell<Option<Intervention>> = const { std::cell::RefCell::new(None) };
}
pub(super) fn at_milestone(now: Milestone) {
    INTERVENTION.with(|slot| {
        if slot.borrow().as_ref().is_some_and(|(when, _)| *when == now) {
            slot.take().unwrap().1();
        }
    });
}

#[test]
fn runtime_same_identity_parent_drift_discards_layout_proofs_even_after_last_proof() {
    for when in [
        Milestone::Listed(NvmDefault),
        Milestone::Verified(key(NvmDefault, 22)),
        Milestone::Verified(key(NvmDefault, 21)),
    ] {
        let f = Fixture::new();
        f.version(NvmDefault, 21, true);
        f.version(NvmDefault, 22, true);
        f.version(FnmLegacyHome, 21, true);
        let changed = f.home.join(parent(NvmDefault)).join("foreign");
        INTERVENTION.with(|slot| {
            slot.replace(Some((
                when,
                Box::new(move || fs::create_dir(&changed).unwrap()),
            )))
        });
        let result = f.discover();
        assert!(INTERVENTION.with(|slot| slot.borrow().is_none()));
        assert_eq!(result.locations[0].outcome, Unavailable);
        assert_eq!(
            result
                .proofs
                .iter()
                .map(RuntimeRootProof::key)
                .collect::<Vec<_>>(),
            [key(FnmLegacyHome, 21)]
        );
    }
}

// Patch copies of Darwin responses only for this Rust test thread. Locate
// FLAGS relative to the requested ACCESSMASK and FILEID in packed field order.
type MarkerPatch = fn(&mut [u8]);
thread_local! {
    static MARKER_PATCH: std::cell::Cell<Option<MarkerPatch>> = const { std::cell::Cell::new(None) };
}
pub(in super::super) fn patch_marker(bytes: &mut [u8]) {
    MARKER_PATCH.with(|patch| {
        if let Some(change) = patch.take() {
            change(bytes);
        }
    });
}

#[test]
fn runtime_marker_rejects_missing_permissions_cloud_flags_or_mismatched_physical_mount() {
    let mutations: [MarkerPatch; 4] = [
        |bytes| {
            let returned = u32::from_ne_bytes(bytes[4..8].try_into().unwrap());
            assert_ne!(returned & libc::ATTR_CMN_ACCESSMASK, 0);
            bytes[4..8].copy_from_slice(&(returned & !libc::ATTR_CMN_ACCESSMASK).to_ne_bytes());
        },
        |bytes| {
            bytes[64..68].copy_from_slice(&0x4000_0000u32.to_ne_bytes());
        },
        |bytes| {
            bytes[76..84].copy_from_slice(&4u64.to_ne_bytes());
        },
        |bytes| {
            bytes[32..40].copy_from_slice(&[9u8; 8]);
        },
    ];
    let codes = [
        ScanDiagnosticCode::UnsupportedFilesystem,
        ScanDiagnosticCode::CloudNotMaterialized,
        ScanDiagnosticCode::CloudScopeUnsupported,
        ScanDiagnosticCode::MountExcluded,
    ];
    for (change, code) in mutations.into_iter().zip(codes) {
        let f = Fixture::new();
        f.version(FnmXdgDefault, 22, true);
        MARKER_PATCH.with(|slot| slot.set(Some(change)));
        let mut diagnostics = ScanDiagnostics::new(ScanLimits::for_mode(ScanMode::Deep)).unwrap();
        let result = f.native.discover_with_diagnostics(
            &ScanControl::new(ScanMode::Deep),
            &mut DiscoveryBudget::runtime_discovery(),
            &mut diagnostics,
        );
        assert!(diagnostics
            .snapshot()
            .iter()
            .any(|d| d.code == code && d.scope == DiagnosticScope::RuntimeLayout(FnmXdgDefault)));
        assert!(MARKER_PATCH.with(|slot| slot.get().is_none()));
        assert!(result.proofs.is_empty());
        assert_eq!(result.locations[1].outcome, Unavailable);
    }
}

#[test]
fn runtime_ninth_or_nonliteral_home_component_is_rejected_before_enumeration() {
    let f = Fixture::new();
    for invalid in [
        f.home.join("ninth"),
        f.home.join("../five"),
        f.home.join("./"),
    ] {
        fs::create_dir_all(&invalid).unwrap();
        let native = NativeRuntimeProviders::fixture(invalid);
        take_events();
        let result = native.discover(
            &ScanControl::new(ScanMode::Deep),
            &mut DiscoveryBudget::runtime_discovery(),
        );
        assert!(result.proofs.is_empty());
        assert!(result
            .locations
            .iter()
            .all(|row| row.outcome == Unavailable));
        assert_eq!(reads(&take_events()), 0);
    }
}

#[test]
fn runtime_full_320_candidate_collection_uses_bounded_key_storage_and_64_probes() {
    let f = Fixture::new();
    for layout in RuntimeLayout::ALL {
        for major in 1..=64 {
            f.version(layout, major, false);
        }
    }
    let (result, budget) = boundary_receipt(&f, "all-320", ScanMode::Deep);
    assert_eq!(budget.cursor_attempts(), 320);
    assert_eq!(budget.runtime_candidate_attempts(), 64);
    assert!(result.proofs.is_empty());
    assert!(result.locations.iter().all(|row| row.outcome == Limited));
    assert_eq!(
        result
            .locations
            .iter()
            .map(|r| r.counts.capped_candidates.0)
            .sum::<u64>(),
        256
    );
    assert_eq!(
        result
            .locations
            .iter()
            .map(|r| r.counts.unverified_candidates.0)
            .sum::<u64>(),
        64
    );
}

#[test]
fn runtime_missing_during_read_is_a_changed_location_not_an_absent_parent() {
    let f = Fixture::new();
    f.version(NvmDefault, 22, true);
    on_read(|| Err(ScanIoError::Diagnostic(ScanDiagnosticCode::EntryMissing)));
    let result = f.discover();
    assert_eq!(result.locations[0].outcome, Unavailable);
    assert!(result.proofs.is_empty());
}

#[test]
fn runtime_cancel_between_candidates_preserves_proof_and_exposes_unchecked_location() {
    let f = Fixture::new();
    f.version(NvmDefault, 21, true);
    f.version(NvmDefault, 22, true);
    f.version(VoltaDefault, 22, true);
    let control = std::sync::Arc::new(ScanControl::new(ScanMode::Deep));
    let stop = control.clone();
    INTERVENTION.with(|slot| {
        slot.replace(Some((
            Milestone::Verified(key(NvmDefault, 22)),
            Box::new(move || {
                stop.cancel();
            }),
        )))
    });
    let mut budget = DiscoveryBudget::runtime_discovery();
    let result = f.native.discover(&control, &mut budget);
    assert_eq!(result.stop_reason, Some(StopReason::Cancelled));
    assert_eq!(result.proofs.len(), 1);
    assert_eq!(budget.runtime_candidate_attempts(), 1);
    assert_ne!(result.locations[0].outcome, Checked);
    assert_ne!(result.locations[4].outcome, Checked);
}

#[test]
fn runtime_last_allowed_native_call_can_finish_final_fingerprint_or_checked_cursor() {
    let f = Fixture::new();
    f.version(NvmDefault, 22, true);
    for mode in [ScanMode::Quick, ScanMode::Deep] {
        let control = ScanControl::new(mode);
        let mut baseline = DiscoveryBudget::runtime_discovery();
        let proof = f
            .native
            .discover(&control, &mut baseline)
            .proofs
            .pop()
            .unwrap();
        let root = ScanRoot::Runtime(proof);
        let mut baseline_anchor = DiscoveryBudget::runtime_revalidation();
        drop(
            f.native
                .anchor_root(&root, Some(&mut baseline_anchor), &control)
                .unwrap(),
        );
        let seed = fs::File::open(&f.home).unwrap();
        for (phase, mut budget, limit, cost) in [
            (
                "discovery",
                DiscoveryBudget::runtime_discovery(),
                1536,
                baseline.native_calls(),
            ),
            (
                "revalidation",
                DiscoveryBudget::runtime_revalidation(),
                2048,
                baseline_anchor.native_calls(),
            ),
        ] {
            take_events();
            charge_fixture_metadata(&seed, &control, &mut budget, usize::from(limit - cost));
            assert_eq!(issued(&take_events()), usize::from(limit - cost));
            let fds = count_descriptors();
            if phase == "discovery" {
                let result = f.native.discover(&control, &mut budget);
                assert_eq!(result.proofs.len(), 1);
                assert_eq!(result.locations[0].outcome, Checked);
                assert_eq!(result.stop_reason, None);
            } else {
                drop(
                    f.native
                        .anchor_root(&root, Some(&mut budget), &control)
                        .unwrap(),
                );
            }
            let trace = take_events();
            assert_eq!(budget.native_calls(), limit);
            assert_eq!(issued(&trace), usize::from(cost));
            assert_eq!(fds.live.load(SeqCst), 0);
            assert_eq!(
                budget.charge_native_call(),
                Err(ScanDiagnosticCode::ProviderProbeLimit)
            );
            eprintln!("exact {phase} {mode:?} ceiling {limit}, fixture-prefix fstats {}, adapter {cost}, names {}, raw reads {}, candidates {}, peak native FDs {}, result verified", limit-cost, budget.cursor_attempts(), reads(&trace), budget.runtime_candidate_attempts(), fds.peak.load(SeqCst));
        }
    }
}

#[test]
fn runtime_invalidated_proof_frees_manager_and_group_slots_for_other_listed_candidates() {
    for nvm_versions in [0, 8] {
        let f = Fixture::new();
        for major in 1..=nvm_versions {
            f.version(NvmDefault, major, true);
        }
        for major in [49, 50] {
            f.version(FnmXdgDefault, major, true);
        }
        for major in 1..=24 {
            f.version(FnmLegacyHome, major, true);
        }
        let parent_change = f.home.join(parent(FnmXdgDefault)).join("foreign");
        INTERVENTION.with(|slot| {
            slot.replace(Some((
                Milestone::Verified(key(FnmXdgDefault, 50)),
                Box::new(move || fs::create_dir(parent_change).unwrap()),
            )))
        });
        let mut budget = DiscoveryBudget::runtime_discovery();
        let result = f
            .native
            .discover(&ScanControl::new(ScanMode::Deep), &mut budget);
        let retained: BTreeSet<_> = result.proofs.iter().map(RuntimeRootProof::key).collect();
        assert_eq!(retained.len(), 24 + nvm_versions as usize);
        assert_eq!(budget.runtime_candidate_attempts(), 26 + nvm_versions as u8);
        for major in 1..=24 {
            assert!(retained.contains(&key(FnmLegacyHome, major)));
        }
        assert_eq!(
            result.locations[FnmXdgDefault as usize].outcome,
            Unavailable
        );
        assert_eq!(result.locations[FnmLegacyHome as usize].outcome, Checked);
        assert_eq!(
            result.locations[FnmLegacyHome as usize]
                .counts
                .capped_candidates
                .0,
            0
        );
    }
}
