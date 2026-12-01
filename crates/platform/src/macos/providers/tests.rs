use super::super::scanner::tests::{count_descriptors, take_events, Event};
use super::*;
use dev_storage_core::providers::ProviderRootId::*;
use std::{fs, os::unix::fs::symlink, sync::atomic::Ordering::SeqCst};
use tempfile::TempDir;

struct Fixture {
    home: TempDir,
    adapter: NativeProviders,
    control: ScanControl,
}
impl Fixture {
    fn new() -> Self {
        let home = tempfile::tempdir_in("/private/tmp").unwrap();
        let adapter = NativeProviders::fixture(home.path().to_owned());
        Self {
            home,
            adapter,
            control: ScanControl::new(ScanMode::Deep),
        }
    }
    fn dir(&self, name: &str) {
        fs::create_dir_all(self.home.path().join(name)).unwrap();
    }
    fn file(&self, name: &str, data: &[u8]) {
        let path = self.home.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }
    fn probe(&self, id: ProviderRootId) -> ProviderProbe {
        self.adapter
            .probe(id, &self.control, &mut DiscoveryBudget::default())
            .unwrap()
    }
    fn proof(&self, id: ProviderRootId) -> ProviderRootProof {
        match self.probe(id) {
            ProviderProbe::Verified(proof) => proof,
            other => panic!("expected verified {id:?}, got {other:?}"),
        }
    }
    fn measured(&self, id: ProviderRootId) -> u64 {
        let report = scan_roots(
            vec![ScanRoot::Provider(self.proof(id))],
            ScanMode::Deep,
            &self.adapter,
            &self.control,
            0,
            &mut |_| {},
        );
        assert_eq!(report.state, ScanState::Completed);
        report.progress.metrics.observed_logical_bytes.0
    }
}

#[test]
fn provider_npm_probe() {
    let f = Fixture::new();
    f.dir("custom/.npm/_cacache/content-v2");
    f.file(".npmrc", b"//registry.invalid/:_authToken=fixture-only");
    assert!(matches!(f.probe(NpmCacache), ProviderProbe::Missing));
    f.dir(".npm/_cacache/content-v2");
    assert!(matches!(f.probe(NpmCacache), ProviderProbe::Unverified(_)));
    f.file(".npm/_cacache/index-v5", b"wrong kind");
    assert!(matches!(f.probe(NpmCacache), ProviderProbe::Unverified(_)));
    fs::rename(
        f.home.path().join(".npm/_cacache/index-v5"),
        f.home.path().join("wrong-index"),
    )
    .unwrap();
    f.dir(".npm/_cacache/index-v5");
    f.file(".npm/_logs/log", b"secret-shaped-log");
    assert_eq!(f.measured(NpmCacache), 0);
    f.file(".npm/_cacache/content-v2/payload", b"abc");
    assert_eq!(f.measured(NpmCacache), 3);
}

#[test]
fn provider_yarn_classic_probe() {
    let f = Fixture::new();
    f.file("Library/Caches/Yarn/v6/.tmp/archive", b"skip me");
    f.dir("Library/Caches/Yarn/v6/npm-incomplete");
    f.file("Library/Caches/Yarn/v6/npm-wrong", b"not a directory");
    assert!(matches!(
        f.probe(YarnClassicV6),
        ProviderProbe::Unverified(_)
    ));
    f.dir("Library/Caches/Yarn/v6/npm-package/node_modules");
    f.file(
        "Library/Caches/Yarn/v6/npm-package/node_modules/payload",
        b"abc",
    );
    assert_eq!(f.measured(YarnClassicV6), 3);
}

#[test]
fn provider_yarn_modern_probe() {
    let f = Fixture::new();
    f.file("project/.yarn/cache/pkg-10.zip", b"exclude mirror");
    assert!(matches!(f.probe(YarnModernGlobal), ProviderProbe::Missing));
    f.dir(".yarn/berry/cache/fake-10.zip");
    f.file(".yarn/berry/cache/notes.zip", b"unrelated");
    assert!(matches!(
        f.probe(YarnModernGlobal),
        ProviderProbe::Unverified(_)
    ));
    f.file(".yarn/berry/cache/pkg-10c0.zip", b"");
    assert_eq!(f.measured(YarnModernGlobal), 0);
    f.file(".yarn/berry/cache/pkg-01234abcde.zip", b"data");
    assert_eq!(f.measured(YarnModernGlobal), 4);
}

#[test]
fn provider_pnpm_probe() {
    let f = Fixture::new();
    f.dir("Library/pnpm/store/v3/files");
    f.dir("project/node_modules/.pnpm");
    for (id, version, sibling) in [
        (PnpmStoreV10, "v10", "index"),
        (PnpmStoreV11, "v11", "index.db"),
    ] {
        let base = format!("Library/pnpm/store/{version}");
        assert!(matches!(f.probe(id), ProviderProbe::Missing));
        f.dir(&format!("{base}/files"));
        assert!(matches!(f.probe(id), ProviderProbe::Unverified(_)));
        let marker = format!("{base}/{sibling}");
        if id == PnpmStoreV10 {
            f.file(&marker, b"");
        } else {
            f.dir(&marker);
        }
        assert!(matches!(f.probe(id), ProviderProbe::Unverified(_)));
        fs::rename(f.home.path().join(&marker), f.home.path().join(version)).unwrap();
        if id == PnpmStoreV10 {
            f.dir(&marker);
        } else {
            f.file(&marker, b"fixture-db-password");
        }
        f.file(&format!("{base}/links/pkg"), b"index and links excluded");
        assert_eq!(f.measured(id), 0);
        f.file(&format!("{base}/files/payload"), b"abc");
        assert_eq!(f.measured(id), 3);
    }
}

#[test]
fn provider_probe_refuses_aliases_replacements_and_scope_escape() {
    for name in [
        ".npm",
        ".npm/_cacache",
        ".npm/_cacache/content-v2",
        ".npm/_cacache/index-v5",
    ] {
        let f = Fixture::new();
        f.dir(".npm/_cacache/content-v2");
        f.dir(".npm/_cacache/index-v5");
        let proof = f.proof(NpmCacache);
        let original = f.home.path().join(name);
        let moved = f.home.path().join("original");
        fs::rename(&original, &moved).unwrap();
        symlink(&moved, &original).unwrap();
        assert!(!matches!(f.probe(NpmCacache), ProviderProbe::Verified(_)));
        assert!(f
            .adapter
            .anchor_root(
                &ScanRoot::Provider(proof),
                Some(&mut DiscoveryBudget::default()),
                &f.control
            )
            .is_err());
    }
    for name in [".npm/_cacache/index-v5", ".npm/_cacache/content-v2", ".npm"] {
        let f = Fixture::new();
        f.dir(".npm/_cacache/content-v2");
        f.dir(".npm/_cacache/index-v5");
        let proof = f.proof(NpmCacache);
        fs::rename(f.home.path().join(name), f.home.path().join("previous")).unwrap();
        f.dir(".npm/_cacache/content-v2");
        f.dir(".npm/_cacache/index-v5");
        assert!(matches!(
            f.adapter.anchor_root(
                &ScanRoot::Provider(proof),
                Some(&mut DiscoveryBudget::default()),
                &f.control
            ),
            Err(ScanIoError::Diagnostic(ScanDiagnosticCode::RootChanged))
        ));
    }
    let f = Fixture::new();
    f.dir(".NpM/_cacache/content-v2");
    f.dir(".NpM/_cacache/index-v5");
    assert!(!matches!(f.probe(NpmCacache), ProviderProbe::Verified(_)));
}

#[test]
fn provider_probe_budget_and_cancel() {
    let f = Fixture::new();
    f.dir(".npm/_cacache/content-v2");
    f.dir(".npm/_cacache/index-v5");
    let proof = f.proof(NpmCacache);
    let mut sampling = DiscoveryBudget::default();
    f.dir(".yarn/berry/cache");
    for i in 0..40 {
        f.file(&format!(".yarn/berry/cache/unrelated-{i}"), b"");
    }
    take_events();
    assert!(matches!(
        f.adapter.probe(YarnModernGlobal, &f.control, &mut sampling),
        Ok(ProviderProbe::Unavailable(
            ScanDiagnosticCode::ProviderSampleLimit
        ))
    ));
    assert_eq!(sampling.cursor_attempts(), 32);
    let reads = take_events()
        .into_iter()
        .filter(|e| matches!(e, Event::Enumerate(_)))
        .count();
    assert_eq!(reads, 34); // Two raw dot entries and 32 direct entries.

    while sampling.native_calls() < 191 {
        sampling.charge_native_call().unwrap();
    }
    take_events();
    assert!(matches!(
        f.adapter.probe(PnpmStoreV10, &f.control, &mut sampling),
        Ok(ProviderProbe::Unavailable(
            ScanDiagnosticCode::ProviderProbeLimit
        ))
    ));
    assert_eq!(sampling.native_calls(), 192);
    assert_eq!(
        take_events()
            .into_iter()
            .filter(|e| matches!(e, Event::Call))
            .count(),
        1
    );

    let mut separate = DiscoveryBudget::default();
    let root = ScanRoot::Provider(proof);
    assert!(f
        .adapter
        .anchor_root(&root, Some(&mut separate), &f.control)
        .is_ok());
    take_events();
    while separate.native_calls() < 191 {
        separate.charge_native_call().unwrap();
    }
    assert!(matches!(
        f.adapter
            .anchor_root(&root, Some(&mut separate), &f.control),
        Err(ScanIoError::Diagnostic(
            ScanDiagnosticCode::ProviderProbeLimit
        ))
    ));
    assert_eq!(separate.native_calls(), 192);
    assert_eq!(
        take_events()
            .into_iter()
            .filter(|e| matches!(e, Event::Call))
            .count(),
        1
    );

    f.control.cancel();
    assert!(matches!(
        f.adapter.probe(NpmCacache, &f.control, &mut sampling),
        Err(StopReason::Cancelled)
    ));
}

#[test]
fn provider_all_five_share_fixed_allowances() {
    let f = Fixture::new();
    f.dir(".npm/_cacache/content-v2");
    f.dir(".npm/_cacache/index-v5");
    f.dir("Library/Caches/Yarn/v6");
    // APFS order need not match creation or lexical order. Select a package
    // name whose real position among the unrelated entries is exactly 27.
    let v6 = f.home.path().join("Library/Caches/Yarn/v6");
    for i in 0..26 {
        f.dir(&format!("Library/Caches/Yarn/v6/ignore-{i:02}"));
    }
    let prepared = (0..1024).any(|i| {
        let name = format!("npm-fixture-{i}");
        let package = v6.join(&name);
        fs::create_dir(&package).unwrap();
        if fs::read_dir(&v6)
            .unwrap()
            .position(|e| e.unwrap().file_name() == name.as_str())
            == Some(26)
        {
            fs::create_dir(package.join("node_modules")).unwrap();
            return true;
        }
        fs::rename(&package, f.home.path().join(name)).unwrap();
        false
    });
    assert!(prepared, "could not construct the late native witness");
    f.dir(".yarn/berry/cache");
    f.file(".yarn/berry/cache/pkg-10.zip", b"");
    for version in ["v10", "v11"] {
        f.dir(&format!("Library/pnpm/store/{version}/files"));
    }
    f.dir("Library/pnpm/store/v10/index");
    f.file("Library/pnpm/store/v11/index.db", b"");
    let mut discovery = DiscoveryBudget::default();
    let mut reserve = DiscoveryBudget::default();
    for spec in dev_storage_core::providers::catalog() {
        let (d, r, a) = (
            discovery.native_calls(),
            reserve.native_calls(),
            discovery.cursor_attempts(),
        );
        take_events();
        let discover_fds = count_descriptors();
        let ProviderProbe::Verified(proof) = f
            .adapter
            .probe(spec.root_id, &f.control, &mut discovery)
            .unwrap()
        else {
            panic!("not verified {:?}", spec.root_id);
        };
        let events = take_events();
        assert_eq!(
            events.iter().filter(|e| matches!(e, Event::Call)).count(),
            usize::from(discovery.native_calls() - d)
        );
        assert!(!events
            .iter()
            .any(|e| matches!(e, Event::MetadataAt { name, .. } if name.starts_with(b"ignore-"))));
        assert_eq!(discover_fds.live.load(SeqCst), 0);
        let reserve_fds = count_descriptors();
        let cursor = f
            .adapter
            .anchor_root(&ScanRoot::Provider(proof), Some(&mut reserve), &f.control)
            .unwrap();
        assert_eq!(reserve_fds.live.load(SeqCst), 1);
        drop(cursor);
        assert_eq!(reserve_fds.live.load(SeqCst), 0);
        let events = take_events();
        assert_eq!(
            events.iter().filter(|e| matches!(e, Event::Call)).count(),
            usize::from(reserve.native_calls() - r)
        );
        assert!(!events.iter().any(|e| matches!(e, Event::Enumerate(_))));
        let peaks = (
            discover_fds.peak.load(SeqCst),
            reserve_fds.peak.load(SeqCst),
        );
        assert!(peaks.0 <= 3 && peaks.1 <= 3);
        let attempts = discovery.cursor_attempts() - a;
        if spec.root_id == YarnClassicV6 {
            assert_eq!(attempts, 27);
        }
        eprintln!(
            "{:?}: discovery {} revalidation {} attempts {attempts} peak {peaks:?}",
            spec.root_id,
            discovery.native_calls() - d,
            reserve.native_calls() - r
        );
    }
    assert_eq!(reserve.cursor_attempts(), 0);
}

// A substituted package must be rejected before probing a child of the new
// package; a new qualifying archive must never stand in for the original one.
#[test]
fn provider_revalidation_uses_original_witness_before_descent() {
    let f = Fixture::new();
    f.dir("Library/Caches/Yarn/v6/npm-first/node_modules");
    let proof = f.proof(YarnClassicV6);
    fs::rename(
        f.home.path().join("Library/Caches/Yarn/v6/npm-first"),
        f.home.path().join("old-package"),
    )
    .unwrap();
    f.dir("Library/Caches/Yarn/v6/npm-first/node_modules");
    take_events();
    let result = f.adapter.anchor_root(
        &ScanRoot::Provider(proof),
        Some(&mut DiscoveryBudget::default()),
        &f.control,
    );
    assert!(matches!(
        result,
        Err(ScanIoError::Diagnostic(ScanDiagnosticCode::RootChanged))
    ));
    let events = take_events();
    assert!(!events
        .iter()
        .any(|e| matches!(e, Event::OpenAt {name, ..} if name == b"npm-first")));
    assert!(!events.iter().any(|e| matches!(e, Event::Enumerate(_))));

    f.file(".yarn/berry/cache/pkg-1.zip", b"original");
    let proof = f.proof(YarnModernGlobal);
    fs::rename(
        f.home.path().join(".yarn/berry/cache/pkg-1.zip"),
        f.home.path().join("old-archive"),
    )
    .unwrap();
    f.file(".yarn/berry/cache/pkg-2.zip", b"alternate");
    take_events();
    assert!(matches!(
        f.adapter.anchor_root(
            &ScanRoot::Provider(proof),
            Some(&mut DiscoveryBudget::default()),
            &f.control
        ),
        Err(ScanIoError::Diagnostic(ScanDiagnosticCode::RootChanged))
    ));
    assert!(!take_events()
        .iter()
        .any(|e| matches!(e, Event::Enumerate(_))));
}

type Patch = (OsString, fn(&mut [u8]));
thread_local! { static PATCH: std::cell::RefCell<Option<Patch>> = const { std::cell::RefCell::new(None) }; }
pub(super) fn patch_observation(name: Option<&OsStr>, bytes: &mut [u8]) {
    PATCH.with(|patch| {
        let mut patch = patch.borrow_mut();
        if patch
            .as_ref()
            .is_some_and(|(wanted, _)| Some(wanted.as_os_str()) == name)
        {
            patch.take().unwrap().1(bytes);
        }
    });
}
fn patch(name: &OsStr, mutate: fn(&mut [u8])) {
    PATCH.with(|p| p.replace(Some((name.into(), mutate))));
}

#[test]
fn provider_sampler_skips_known_sync_root_before_local_witness() {
    let f = Fixture::new();
    let root = "Library/Caches/Yarn/v6";
    for package in ["npm-first", "npm-second"] {
        f.dir(&format!("{root}/{package}/node_modules"));
    }
    let mut entries = fs::read_dir(f.home.path().join(root)).unwrap();
    let excluded = entries.next().unwrap().unwrap().file_name();
    let local = entries.next().unwrap().unwrap().file_name();
    let sync_root =
        |bytes: &mut [u8]| bytes[76..84].copy_from_slice(&EF_IS_SYNC_ROOT.to_ne_bytes());
    patch(&excluded, sync_root);
    take_events();
    let proof = f.proof(YarnClassicV6);
    let events = take_events();
    assert!(events
        .iter()
        .any(|e| matches!(e, Event::MetadataAt {name,..} if name == excluded.as_bytes())));
    assert!(!events
        .iter()
        .any(|e| matches!(e, Event::OpenAt {name,..} if name == excluded.as_bytes())));
    assert!(events
        .iter()
        .any(|e| matches!(e, Event::OpenAt {name,..} if name == local.as_bytes())));

    patch(&local, sync_root);
    assert!(matches!(
        f.adapter.anchor_root(
            &ScanRoot::Provider(proof),
            Some(&mut DiscoveryBudget::default()),
            &f.control
        ),
        Err(ScanIoError::Diagnostic(
            ScanDiagnosticCode::CloudScopeUnsupported
        ))
    ));
    patch(&excluded, |bytes| bytes[20..24].fill(0));
    assert!(matches!(
        f.probe(YarnClassicV6),
        ProviderProbe::Unavailable(ScanDiagnosticCode::UnsupportedFilesystem)
    ));
}

#[test]
fn provider_native_scope_mount_cloud_and_identity() {
    use ScanDiagnosticCode as Code;
    let f = Fixture::new();
    f.dir(".npm/_cacache/content-v2");
    f.dir(".npm/_cacache/index-v5");
    let mount_root = |b: &mut [u8]| b[72..76].copy_from_slice(&1u32.to_ne_bytes());
    let bad_fsid = |b: &mut [u8]| b[32] ^= 1;
    let absent_id = |b: &mut [u8]| b[64..72].fill(0);
    let cloud = |b: &mut [u8]| b[76..84].copy_from_slice(&EF_IS_SYNC_ROOT.to_ne_bytes());
    let dataless = |b: &mut [u8]| b[60..64].copy_from_slice(&SF_DATALESS.to_ne_bytes());
    patch(OsStr::new("tmp"), mount_root);
    assert!(matches!(f.probe(NpmCacache), ProviderProbe::Verified(_)));
    for (target, mutate, code) in [
        (
            f.home.path().file_name().unwrap(),
            mount_root as fn(&mut [u8]),
            Code::MountExcluded,
        ),
        (OsStr::new(".npm"), mount_root, Code::MountExcluded),
        (OsStr::new(".npm"), bad_fsid, Code::MountExcluded),
        (OsStr::new(".npm"), absent_id, Code::UnsupportedFilesystem),
        (
            OsStr::new(".npm"),
            |b| b[4..8].fill(0),
            Code::UnsupportedFilesystem,
        ),
        (
            OsStr::new(".npm"),
            |b| b[24..28].fill(0xff),
            Code::UnsupportedFilesystem,
        ),
        (
            OsStr::new(".npm"),
            |b| b[28..32].fill(0xff),
            Code::UnsupportedFilesystem,
        ),
        (OsStr::new(".npm"), cloud, Code::CloudScopeUnsupported),
        (OsStr::new(".npm"), dataless, Code::CloudNotMaterialized),
        (OsStr::new("index-v5"), cloud, Code::CloudScopeUnsupported),
    ] {
        patch(target, mutate);
        take_events();
        assert!(matches!(f.probe(NpmCacache), ProviderProbe::Unavailable(c) if c==code));
        let events = take_events();
        assert!(!events.iter().any(|e| matches!(e, Event::Enumerate(_))));
        if target != "index-v5" {
            assert!(!events
                .iter()
                .any(|e| matches!(e, Event::OpenAt {name,..} if name == b"_cacache")));
        }
    }
    f.file(".yarn/berry/cache/pkg-10.zip", b"");
    patch(OsStr::new("pkg-10.zip"), dataless);
    assert!(matches!(
        f.probe(YarnModernGlobal),
        ProviderProbe::Unavailable(Code::CloudNotMaterialized)
    ));
}

#[test]
fn provider_home_identity_denial_and_spelling() {
    use std::os::unix::fs::DirBuilderExt;
    use ScanDiagnosticCode as Code;
    for ids in [(0, 0), (0, 501), (501, 0), (501, 502)] {
        assert_eq!(credentials(ids.0, ids.1), Err(diagnostic(Code::RootDenied)));
    }
    let base = tempfile::tempdir_in("/private/tmp").unwrap();
    let home = base.path().join("fixture-home");
    fs::create_dir_all(home.join(".npm/_cacache/content-v2")).unwrap();
    fs::create_dir(home.join(".npm/_cacache/index-v5")).unwrap();
    let control = ScanControl::new(ScanMode::Deep);
    let adapter = NativeProviders::fixture(home.clone());
    let ProviderProbe::Verified(proof) = adapter
        .probe(NpmCacache, &control, &mut DiscoveryBudget::default())
        .unwrap()
    else {
        panic!("missing npm proof");
    };
    fs::rename(&home, base.path().join("moved")).unwrap();
    fs::create_dir(&home).unwrap();
    take_events();
    assert!(matches!(
        adapter.anchor_root(
            &ScanRoot::Provider(proof),
            Some(&mut DiscoveryBudget::default()),
            &control
        ),
        Err(ScanIoError::Diagnostic(Code::RootChanged))
    ));
    assert!(!take_events()
        .iter()
        .any(|e| matches!(e, Event::OpenAt { name, .. } if name == b".npm")));

    for path in [
        base.path().join("moved/./sub"),
        base.path().join("moved/../fixture-home"),
        "/".into(),
        "relative".into(),
    ] {
        let adapter = NativeProviders::fixture(path);
        assert!(matches!(
            adapter.probe(NpmCacache, &control, &mut DiscoveryBudget::default()),
            Ok(ProviderProbe::Unavailable(_))
        ));
    }
    let alias = base.path().join("alias");
    symlink(&home, &alias).unwrap();
    let adapter = NativeProviders::fixture(alias);
    assert!(matches!(
        adapter.probe(NpmCacache, &control, &mut DiscoveryBudget::default()),
        Ok(ProviderProbe::Unavailable(_))
    ));

    let f = Fixture::new();
    fs::DirBuilder::new()
        .mode(0o000)
        .create(f.home.path().join(".npm"))
        .unwrap();
    take_events();
    assert!(matches!(
        f.probe(NpmCacache),
        ProviderProbe::Unavailable(Code::EntryDenied)
    ));
    assert!(!take_events()
        .iter()
        .any(|e| matches!(e, Event::Enumerate(_))));
    let f = Fixture::new();
    f.dir(".npm/_cacache/content-v2");
    f.dir(".npm/_cacache/INDEX-v5");
    assert!(!matches!(f.probe(NpmCacache), ProviderProbe::Verified(_)));
    f.file(".yarn/berry/cache/outside", b"fixture secret");
    symlink(
        "outside",
        f.home.path().join(".yarn/berry/cache/pkg-10.zip"),
    )
    .unwrap();
    assert!(!matches!(
        f.probe(YarnModernGlobal),
        ProviderProbe::Verified(_)
    ));
}

#[test]
fn provider_sampler_eof_error_and_cancellation_drop_live_handles() {
    use std::sync::{Arc, Barrier};
    let f = Fixture::new();
    f.dir(".yarn/berry/cache");
    let counts = count_descriptors();
    let mut budget = DiscoveryBudget::default();
    take_events();
    assert!(matches!(
        f.adapter.probe(YarnModernGlobal, &f.control, &mut budget),
        Ok(ProviderProbe::Unverified(
            ScanDiagnosticCode::ProviderEvidenceMissing
        ))
    ));
    assert_eq!(budget.cursor_attempts(), 1);
    let events = take_events();
    assert_eq!(
        events.iter().filter(|e| matches!(e, Event::Call)).count(),
        usize::from(budget.native_calls())
    );
    assert!(events.iter().any(|e| matches!(e, Event::Enumerate(_))));
    assert_eq!(counts.live.load(SeqCst), 0);
    super::super::scanner::tests::on_read(|| Err(diagnostic(ScanDiagnosticCode::EntryDenied)));
    let mut budget = DiscoveryBudget::default();
    assert!(matches!(
        f.adapter.probe(YarnModernGlobal, &f.control, &mut budget),
        Ok(ProviderProbe::Unavailable(ScanDiagnosticCode::EntryDenied))
    ));
    assert_eq!(budget.cursor_attempts(), 1);
    let events = take_events();
    assert_eq!(
        events.iter().filter(|e| matches!(e, Event::Call)).count(),
        usize::from(budget.native_calls())
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, Event::Enumerate(_)))
            .count(),
        1
    );
    assert_eq!(counts.live.load(SeqCst), 0);

    let gate = Arc::new(Barrier::new(2));
    std::thread::scope(|threads| {
        let gate_in = gate.clone();
        let ctl = &f.control;
        let adapter = &f.adapter;
        let worker = threads.spawn(move || {
            let counts = count_descriptors();
            let active = counts.clone();
            super::super::scanner::tests::on_read(move || {
                assert!(active.live.load(SeqCst) > 0);
                gate_in.wait();
                gate_in.wait();
                Ok(())
            });
            let mut budget = DiscoveryBudget::default();
            let result = adapter.probe(YarnModernGlobal, ctl, &mut budget);
            (result, budget.cursor_attempts(), counts.live.load(SeqCst))
        });
        gate.wait();
        ctl.cancel();
        gate.wait();
        let (result, attempts, live) = worker.join().unwrap();
        assert!(matches!(result, Err(StopReason::Cancelled)));
        assert_eq!((attempts, live), (1, 0));
    });
}

#[test]
fn provider_yarn_continues_after_matching_symlink() {
    for (id, root, names) in [
        (
            YarnClassicV6,
            "Library/Caches/Yarn/v6",
            ["npm-alpha", "npm-beta"],
        ),
        (
            YarnModernGlobal,
            ".yarn/berry/cache",
            ["alpha-1.zip", "beta-1.zip"],
        ),
    ] {
        let f = Fixture::new();
        f.dir(root);
        f.dir("outside/node_modules");
        let path = f.home.path().join(root);
        for name in names {
            symlink(f.home.path().join("outside"), path.join(name)).unwrap();
        }
        assert!(matches!(
            f.probe(id),
            ProviderProbe::Unavailable(ScanDiagnosticCode::SymlinkExcluded)
        ));
        let mut names = fs::read_dir(&path).unwrap().map(|e| e.unwrap().file_name());
        let link = names.next().unwrap();
        let valid = names.next().unwrap();
        fs::rename(path.join(&valid), f.home.path().join("old-link")).unwrap();
        if id == YarnClassicV6 {
            fs::create_dir_all(path.join(&valid).join("node_modules")).unwrap();
        } else {
            fs::write(path.join(&valid), b"fixture").unwrap();
        }
        assert_eq!(
            fs::read_dir(&path)
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .file_name(),
            link
        );
        take_events();
        let proof = f.proof(id);
        assert_eq!(proof.witness()[0].0, valid);
        let events = take_events();
        let lookups: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                Event::MetadataAt { name, flags, .. }
                    if name == link.as_bytes() || name == valid.as_bytes() =>
                {
                    assert_eq!(*flags, libc::FSOPT_NOFOLLOW);
                    Some(name.as_slice())
                }
                _ => None,
            })
            .collect();
        assert_eq!(lookups, [link.as_bytes(), valid.as_bytes()]);
        assert!(!events
            .iter()
            .any(|e| matches!(e, Event::OpenAt {name,..} if name == link.as_bytes())));
        fs::rename(path.join(&valid), f.home.path().join("old-valid")).unwrap();
        symlink(f.home.path().join("outside"), path.join(&valid)).unwrap();
        take_events();
        assert!(f
            .adapter
            .anchor_root(
                &ScanRoot::Provider(proof),
                Some(&mut DiscoveryBudget::default()),
                &f.control
            )
            .is_err());
        assert!(!take_events()
            .iter()
            .any(|e| matches!(e, Event::Enumerate(_))));
    }
}
