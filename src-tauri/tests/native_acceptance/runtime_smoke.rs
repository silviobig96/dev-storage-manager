//! Actual scoped IPC, native discovery and shared traversal on prebuilt temporary homes.
use super::*;
use dev_storage_application::{MetadataRuntimeRunner, NodeRuntimesScanRunner};
use dev_storage_core::{providers::*, scanner::*};
use std::{
    collections::{BTreeSet, HashMap},
    fs, io,
    os::unix::fs::{symlink, DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
        mpsc,
    },
    time::Instant,
};

const CASE: &str = "runtime-smoke";
const MODES: &[(&str, &str)] = &[
    ("missing", "quick"),
    ("21", "quick"),
    ("21", "deep"),
    ("32", "quick"),
    ("32", "deep"),
    ("denied", "quick"),
    ("changed", "deep"),
    ("cancel", "deep"),
];
// Independent fixture paths and wire keys. Deliberately avoid the production catalog/parser.
const LAYOUTS: [(&str, &str, &str); 5] = [
    ("nvm", "nvm_default", ".nvm/versions/node"),
    ("fnm", "fnm_xdg_default", ".local/share/fnm/node-versions"),
    ("fnm", "fnm_legacy_home", ".fnm/node-versions"),
    (
        "fnm",
        "fnm_apple_data",
        "Library/Application Support/fnm/node-versions",
    ),
    ("volta", "volta_default", ".volta/tools/image/node"),
];

#[derive(Clone)]
struct Image {
    manager: &'static str,
    layout: &'static str,
    version: String,
    root: PathBuf,
}
impl Image {
    fn key(&self) -> Value {
        json!({"manager":self.manager,"layout":self.layout,"version":self.version})
    }
}

fn write_file(path: &Path, contents: &[u8], mode: u32) -> io::Result<()> {
    use io::Write;
    fs::create_dir_all(path.parent().unwrap())?;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(path)?
        .write_all(contents)
}

fn images(home: &Path, counts: [usize; 5]) -> io::Result<Vec<Image>> {
    let mut images = vec![];
    fs::create_dir_all(home)?;
    for ((manager, layout, parent), count) in LAYOUTS.into_iter().zip(counts) {
        for major in (1..=count).rev() {
            let version = format!("{major}.1.0");
            let mut root = home.join(parent).join(if manager == "volta" {
                version.clone()
            } else {
                format!("v{version}")
            });
            if manager == "fnm" {
                root.push("installation")
            }
            write_file(&root.join("bin/node"), b"fixture", 0o755)?;
            images.push(Image {
                manager,
                layout,
                version,
                root,
            });
        }
    }
    Ok(images)
}

#[derive(Debug, Eq, PartialEq)]
struct Stat {
    dev: u64,
    ino: u64,
    mode: u32,
    nlink: u64,
    size: u64,
    blocks: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}
type Manifest = BTreeMap<PathBuf, Stat>;

fn manifest(home: &Path) -> io::Result<Manifest> {
    let mut result = BTreeMap::new();
    let mut pending = vec![home.to_owned()];
    while let Some(path) = pending.pop() {
        let meta = fs::symlink_metadata(&path)?;
        // The deliberately inaccessible directory is empty and born mode 000.
        if meta.is_dir() && meta.mode() & 0o500 == 0o500 {
            for child in fs::read_dir(&path)? {
                pending.push(child?.path());
            }
        }
        result.insert(
            path,
            Stat {
                dev: meta.dev(),
                ino: meta.ino(),
                mode: meta.mode(),
                nlink: meta.nlink(),
                size: meta.len(),
                blocks: meta.blocks(),
                modified: (meta.mtime(), meta.mtime_nsec()),
                changed: (meta.ctime(), meta.ctime_nsec()),
            },
        );
    }
    Ok(result)
}

#[derive(Default, Clone, Copy, Debug)]
struct Totals {
    files: u64,
    dirs: u64,
    logical: u64,
    allocated: u64,
    links: u64,
    excluded: u64,
}
impl Totals {
    fn add(&mut self, other: Self) {
        self.files += other.files;
        self.dirs += other.dirs;
        self.logical += other.logical;
        self.allocated += other.allocated;
        self.links += other.links;
        self.excluded += other.excluded;
    }
    fn assert_metrics(self, observed: &Value) -> QaResult<()> {
        for (field, number) in [
            ("uniqueFiles", self.files),
            ("uniqueDirectories", self.dirs),
            ("observedLogicalBytes", self.logical),
            ("observedAllocatedBytes", self.allocated),
            ("allocationMeasuredFiles", self.files),
            ("allocationUnknownFiles", 0),
            ("referencesDeduplicated", self.links),
            ("policyExcludedEntries", self.excluded),
            ("unmeasuredEntriesLowerBound", 0),
            ("unmeasuredBytes", 0),
        ] {
            require(
                observed[field].as_str() == Some(&number.to_string()),
                format!("{field}: expected {number}, observed {}", observed[field]),
            )?;
        }
        require(
            observed["logicalCoverage"] == "complete_within_policy"
                && observed["allocatedCoverage"] == "complete_within_policy",
            "expected complete in-policy metrics",
        )
    }
}

// Partition only explicitly created image roots. Path prefix comparison is component-aware.
// Device/inode is independently observed from lstat, with one owner table across all images.
fn assert_complete(done: &Value, images: &[Image], before: &Manifest, names: u64) -> QaResult<()> {
    let managers = done["nodeRuntimes"]["managers"]
        .as_array()
        .expect("manager array");
    let mut owners = HashMap::new();
    let mut session = Totals::default();
    let mut attempts = names;
    let mut row_count = 0;
    for manager in managers {
        let fixtures: Vec<_> = images
            .iter()
            .enumerate()
            .filter(|(_, i)| manager["manager"] == i.manager)
            .collect();
        let rows = manager["versions"].as_array().unwrap();
        require(
            rows.len() == fixtures.len(),
            "unexpected version count for manager",
        )?;
        let mut subtotal = Totals::default();
        for ((index, image), row) in fixtures.into_iter().zip(rows) {
            require(
                row["manager"] == image.manager
                    && row["layout"] == image.layout
                    && row["version"] == image.version
                    && row["outcome"] == "measured"
                    && row["coverage"] == "complete_within_policy"
                    && row["validatedProtection"]["safetyLevel"] == "protected",
                format!("unexpected runtime row: {row}"),
            )?;
            let mut own = Totals::default();
            let mut covered = BTreeSet::new();
            for (path, stat) in before
                .iter()
                .filter(|(path, _)| path.starts_with(&image.root))
            {
                if path != &image.root {
                    attempts += 1;
                } // one name including symlinks and repeated file identities
                match stat.mode & 0o170000 {
                    0o040000 => {
                        own.dirs += 1;
                        attempts += 1;
                    } // one EOF per readable directory
                    0o120000 => own.excluded += 1,
                    0o100000 => match owners.entry((stat.dev, stat.ino)) {
                        std::collections::hash_map::Entry::Vacant(e) => {
                            e.insert(index);
                            own.files += 1;
                            own.logical += stat.size;
                            own.allocated += stat.blocks * 512;
                        }
                        std::collections::hash_map::Entry::Occupied(e) => {
                            own.links += 1;
                            if *e.get() != index {
                                covered.insert(*e.get());
                            }
                        }
                    },
                    other => panic!("unexpected fixture mode {other:o}"),
                }
            }
            let expected: Vec<_> = covered
                .into_iter()
                .map(|owner| images[owner].key())
                .collect();
            require(
                row["coveredBy"] == json!(expected),
                "hard-link ownership mismatch",
            )?;
            own.assert_metrics(&row["metrics"])?;
            subtotal.add(own);
            row_count += 1;
        }
        if rows.is_empty() {
            require(
                manager["metrics"].is_null(),
                "empty manager has no measurement",
            )?;
        } else {
            subtotal.assert_metrics(&manager["metrics"])?;
        }
        session.add(subtotal);
    }
    session.assert_metrics(&done["metrics"])?;
    let observed_attempts = done["entryAttempts"]
        .as_str()
        .and_then(|s| s.parse::<u64>().ok());
    require(
        observed_attempts == Some(attempts)
            && row_count == images.len()
            && done["state"] == "completed"
            && done["coverage"] == "complete_within_policy"
            && done["stopReason"].is_null(),
        format!("expected {attempts} attempts across {row_count} rows, received {done}"),
    )
}

pub(super) struct Smoke {
    base: PathBuf,
    twenty_one: Vec<Image>,
    thirty_two: Vec<Image>,
    runs: AtomicUsize,
    held: Arc<AtomicBool>,
    release: Mutex<Option<mpsc::Sender<()>>>,
    receipt: Mutex<Value>,
}

impl Smoke {
    pub(super) fn build(base: &Path) -> QaResult<Self> {
        let twenty_one = images(&base.join("21"), [21, 0, 0, 0, 0]).map_err(transport)?;
        let large = base.join("32");
        let thirty_two = images(&large, [24, 3, 2, 1, 2]).map_err(transport)?;
        let setup = || -> io::Result<()> {
            for (i, which) in [0, 1, 24, 27, 29, 30, 31, 25, 28, 2]
                .into_iter()
                .enumerate()
            {
                for shard in 0..10 {
                    let dir = thirty_two[which].root.join(format!("include/set-{shard}"));
                    fs::create_dir_all(&dir)?;
                    for file in 0..100 {
                        fs::write(dir.join(format!("data-{file}")), [i as u8; 9])?;
                    }
                }
            }
            let first = &thirty_two[0].root;
            let original = first.join("include/set-0/data-0");
            for index in [0, 1, 24, 30] {
                fs::hard_link(&original, thirty_two[index].root.join("shared-reference"))?;
            }
            let package = first.join("lib/node_modules/fixture-package/index");
            write_file(&package, b"global package subtree within runtime", 0o600)?;
            for path in [
                "sibling-sentinel/never-traverse",
                ".volta/tools/image/packages/package-canary",
                ".nvm/.cache/download-canary",
                ".fnm/aliases/alias-canary",
            ] {
                write_file(&large.join(path), b"outside the runtime artifact", 0o600)?;
            }
            symlink(
                large.join("sibling-sentinel"),
                first.join("lib/node_modules/external-link"),
            )?;
            symlink(first, large.join(".nvm/versions/node/current"))?;
            fs::create_dir(base.join("missing"))?;
            images(&base.join("denied"), [1, 0, 0, 0, 0])?;
            fs::DirBuilder::new()
                .mode(0o000)
                .create(base.join("denied/.fnm"))?;
            write_file(
                &base.join("denied/.volta/tools/image/node/2.1.0/bin/node"),
                b"inert",
                0o600,
            )?;
            images(&base.join("changed"), [2, 0, 0, 0, 1])?;
            Ok(())
        };
        setup().map_err(transport)?;
        Ok(Self {
            base: base.to_owned(),
            twenty_one,
            thirty_two,
            runs: AtomicUsize::default(),
            held: Arc::default(),
            release: Mutex::default(),
            receipt: Mutex::default(),
        })
    }
    fn home(&self, name: &str) -> PathBuf {
        self.base.join(if name == "cancel" { "21" } else { name })
    }
}

#[derive(Default)]
struct Debits {
    discovery: AtomicUsize,
    revalidation: AtomicUsize,
    names: AtomicUsize,
    candidates: AtomicUsize,
}
struct Counted {
    native: Box<dyn RuntimeDiscovery>,
    debits: Arc<Debits>,
    perturb_parent: Mutex<Option<PathBuf>>,
}
impl RuntimeDiscovery for Counted {
    fn discover(
        &self,
        control: &ScanControl,
        budget: &mut DiscoveryBudget,
        diagnostics: &mut ScanDiagnostics,
    ) -> RuntimeDiscoveryReport {
        let result = self.native.discover(control, budget, diagnostics);
        self.debits
            .discovery
            .store(budget.native_calls() as usize, SeqCst);
        self.debits
            .names
            .store(budget.cursor_attempts() as usize, SeqCst);
        self.debits
            .candidates
            .store(budget.runtime_candidate_attempts() as usize, SeqCst);
        result
    }
}
impl ScanFilesystem for Counted {
    fn anchor_root(
        &self,
        root: &ScanRoot,
        mut budget: Option<&mut DiscoveryBudget>,
        control: &dyn ScanIoControl,
    ) -> Result<Box<dyn ScanDirectory>, ScanIoError> {
        // Simulate concurrent arrival under the original, already-listed version parent.
        if let Some(path) = self.perturb_parent.lock().unwrap().take() {
            fs::create_dir(path).unwrap();
        }
        let result = self
            .native
            .anchor_root(root, budget.as_deref_mut(), control);
        self.debits
            .revalidation
            .store(budget.unwrap().native_calls() as usize, SeqCst);
        result
    }
}
impl NodeRuntimesScanRunner for Smoke {
    fn run(
        &self,
        mode: ScanMode,
        control: &ScanControl,
        publish: &mut dyn FnMut(ScanProgress, NodeRuntimesResult),
    ) -> (ScanReport, NodeRuntimesResult) {
        let (name, _) = MODES[self.runs.fetch_add(1, SeqCst)];
        let home = self.home(name);
        let debits = Arc::<Debits>::default();
        let runner = MetadataRuntimeRunner::new(Box::new(Counted {
            native: crate::fixture_macos::fixture_runtime_adapter(home.clone()),
            debits: debits.clone(),
            perturb_parent: Mutex::new(
                (name == "changed")
                    .then(|| home.join(".nvm/versions/node/arrived-after-discovery")),
            ),
        }));
        let hook = (name == "cancel").then(|| {
            let (release, held) = mpsc::channel();
            *self.release.lock().unwrap() = Some(release);
            let started = self.held.clone();
            Box::new(move || {
                started.store(true, SeqCst);
                held.recv_timeout(Duration::from_secs(20)).unwrap();
            }) as Box<dyn FnOnce()>
        });
        let start = Instant::now();
        let (result, native) = crate::fixture_macos::fixture_runtime_scan_receipt(
            hook,
            &[
                b"never-traverse",
                b"sibling-sentinel",
                b"package-canary",
                b"download-canary",
                b"alias-canary",
                b"current",
            ],
            &[b"external-link"],
            || runner.run(mode, control, publish),
        );
        let limits = ScanLimits::for_mode(mode);
        *self.receipt.lock().unwrap() = json!({"scannerMillis":start.elapsed().as_millis(),"discoveryCalls":debits.discovery.load(SeqCst),
            "revalidationCalls":debits.revalidation.load(SeqCst),"discoveryAttempts":debits.names.load(SeqCst),
            "candidateAttempts":debits.candidates.load(SeqCst),"peakDescriptors":native.peak_descriptors,"liveAfterReturn":native.live_after_return,
            "excludedTargetAccesses":native.excluded_target_accesses,"nativeCalls":native.issued_calls,
            "candidateBytesUsed":native.candidate_bytes,"candidateBytesAllocated":native.reserved_candidate_bytes,
            "identitySlots":limits.identity_slots(),"identitySlotBytes":limits.identity_slot_bytes(),
            "identityTableBytes":limits.identity_slots()*limits.identity_slot_bytes()});
        result
    }
}

async fn command(main: &Webview, name: &str, args: Value) -> QaResult<Value> {
    let response = invoke(main, name, args, CASE).await?;
    require(
        response["status"] == "resolved",
        format!("{name}: {response}"),
    )?;
    Ok(response["value"].clone())
}

pub(super) async fn run(fixture: &Fixture) -> QaResult<Value> {
    let main = fixture.main()?;
    ready(&main).await?;
    let smoke = fixture.runtime_smoke.as_ref().unwrap();
    let db = fixture.snapshot()?;
    require(
        db.0["workspaces"] == json!([]),
        "expected zero workspace registrations",
    )?;
    let mut measurements = vec![];
    for (i, &(name, mode)) in MODES.iter().enumerate() {
        let home = smoke.home(name);
        let before = manifest(&home).map_err(transport)?;
        let epoch = command(&main, "get_workspace_scan", json!({})).await?["epoch"].clone();
        let args = |request_id: String, epoch: Value| json!({"request":{"requestId":request_id,"expectedEpoch":epoch,"group":"node_runtimes","mode":mode}});
        let started = Instant::now();
        let accepted = command(
            &main,
            "start_provider_scan",
            args(format!("{i:08x}-2222-2222-2222-222222222222"), epoch),
        )
        .await?;
        require(
            accepted.get("nodeRuntimes").is_some()
                && accepted.get("developerTools").is_none()
                && accepted["workspaces"] == json!([]),
            "initial Node snapshot shape",
        )?;
        let session = &accepted["sessionId"];
        if name == "cancel" {
            tokio::time::timeout(DEADLINE, async {
                while !smoke.held.load(SeqCst) {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .map_err(|_| QaFailure::Timeout("runtime discovery read"))?;
            let cancelled =
                command(&main, "cancel_workspace_scan", json!({"sessionId":session})).await?;
            let epoch = command(&main, "get_workspace_scan", json!({})).await?["epoch"].clone();
            let busy = invoke(
                &main,
                "start_provider_scan",
                args("ffffffff-2222-2222-2222-222222222222".into(), epoch),
                CASE,
            )
            .await?;
            smoke
                .release
                .lock()
                .unwrap()
                .take()
                .unwrap()
                .send(())
                .map_err(transport)?;
            require(
                cancelled["workerActive"] == true
                    && cancelled["state"] == "cancelling"
                    && busy["status"] == "rejected"
                    && busy["error"]["code"] == "scan_busy"
                    && smoke.runs.load(SeqCst) == i + 1,
                format!("cancel must retain original worker: {busy}"),
            )?;
        }
        let done = tokio::time::timeout(Duration::from_secs(125), async {
            loop {
                let snap = command(
                    &main,
                    "get_workspace_scan_session",
                    json!({"sessionId":session}),
                )
                .await?;
                if snap["workerActive"] == false {
                    return Ok(snap);
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .map_err(|_| QaFailure::Timeout("runtime worker terminal"))??;
        let ipc = started.elapsed().as_millis();
        let mut record = smoke.receipt.lock().unwrap().clone();
        let bytes = serde_json::to_vec(&done).map_err(transport)?.len();
        require(
            bytes <= 131_072
                && done["workspaces"] == json!([])
                && done.get("developerTools").is_none()
                && record["peakDescriptors"].as_u64().unwrap() <= 36
                && record["liveAfterReturn"] == 0
                && record["discoveryCalls"].as_u64().unwrap() <= 1536
                && record["revalidationCalls"].as_u64().unwrap() <= 2048
                && record["excludedTargetAccesses"] == 0,
            format!("runtime resource or scope limit: {record}"),
        )?;
        let managers = done["nodeRuntimes"]["managers"].as_array().unwrap();
        match name {
            "missing" => require(
                done["state"] == "completed"
                    && done["coverage"] == "unavailable"
                    && managers.iter().all(|m| {
                        m["metrics"].is_null()
                            && m["versions"] == json!([])
                            && m["locations"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .all(|l| l["outcome"] == "missing")
                    }),
                format!("missing locations: {done}"),
            )?,
            "21" | "32" => {
                let images = if name == "21" {
                    &smoke.twenty_one
                } else {
                    &smoke.thirty_two
                };
                assert_complete(
                    &done,
                    images,
                    &before,
                    record["discoveryAttempts"].as_u64().unwrap(),
                )?;
                if name == "32" {
                    require(
                        managers[0]["locations"][0]["policyExcludedEntries"] == "1",
                        "excluded version alias",
                    )?;
                }
            }
            "denied" => require(
                done["state"] == "partial"
                    && done["coverage"] == "partial"
                    && managers[0]["versions"][0]["coverage"] == "complete_within_policy"
                    && managers[1]["locations"][1]["outcome"] == "unavailable"
                    && managers[1]["metrics"].is_null()
                    && managers[2]["locations"][0]["outcome"] == "unverified"
                    && managers[2]["versions"] == json!([])
                    && done["metrics"]["observedLogicalBytes"] == "7",
                format!("combined denied/unverified scope: {done}"),
            )?,
            "changed" => require(
                done["state"] == "partial"
                    && done["coverage"] == "partial"
                    && managers[0]["locations"][0]["outcome"] == "unavailable"
                    && managers[0]["versions"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .all(|r| r["outcome"] == "unavailable" && r["metrics"].is_null())
                    && managers[2]["versions"][0]["outcome"] == "measured"
                    && done["diagnostics"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|d| d["code"] == "runtime_parent_changed"),
                format!("changed parent observations: {done}"),
            )?,
            "cancel" => require(
                done["state"] == "cancelled"
                    && done["stopReason"] == "cancelled"
                    && record["revalidationCalls"] == 0
                    && done["entryAttempts"] == "1",
                format!("cancelled receipt: {done}"),
            )?,
            _ => unreachable!(),
        }
        let mut after = manifest(&home).map_err(transport)?;
        if name == "changed" {
            let parent = home.join(".nvm/versions/node");
            require(
                after
                    .remove(&parent.join("arrived-after-discovery"))
                    .is_some(),
                "fixture change was not issued",
            )?;
            // The fixture added exactly one direct child. Directory timestamps,
            // link count, size and blocks may change. Its original identity must survive.
            let new = after.get_mut(&parent).unwrap();
            let old = &before[&parent];
            require(
                new.dev == old.dev && new.ino == old.ino && new.mode == old.mode,
                "parent was replaced",
            )?;
            new.modified = old.modified;
            new.changed = old.changed;
            new.nlink = old.nlink;
            new.size = old.size;
            new.blocks = old.blocks;
        }
        require(
            before == after && db == fixture.snapshot()?,
            "fixture metadata or database changed during scan",
        )?;
        record["scenario"] = json!(name);
        record["mode"] = json!(mode);
        record["ipcToTerminalMillis"] = json!(ipc);
        record["snapshotBytes"] = json!(bytes);
        for field in [
            "metrics",
            "state",
            "coverage",
            "stopReason",
            "entryAttempts",
        ] {
            record[field] = done[field].clone();
        }
        measurements.push(record);
    }
    Ok(
        json!({"case":CASE,"runtime":"actual Wry","database":"unchanged","manifest":"independent no-follow metadata matched",
        "measurements":measurements}),
    )
}
