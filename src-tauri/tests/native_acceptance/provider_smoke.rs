//! Production discovery and traversal against fixed, preconstructed temporary homes.
use super::*;
use dev_storage_application::{DeveloperToolsScanRunner, MetadataProviderRunner};
use dev_storage_core::{providers::ProviderRootId, scanner::*};
use std::{
    fs, io,
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
        mpsc,
    },
    time::Instant,
};

const CASE: &str = "provider-smoke";
const UNIQUE_FILES: usize = 10_004;
struct Probes {
    inner: Box<dyn ProviderDiscovery>,
    counters: Arc<Debits>,
}
#[derive(Default)]
struct Debits {
    calls: AtomicUsize,
    samples: AtomicUsize,
    revalidation: AtomicUsize,
}
impl ProviderDiscovery for Probes {
    fn probe(
        &self,
        id: ProviderRootId,
        control: &ScanControl,
        budget: &mut DiscoveryBudget,
    ) -> Result<ProviderProbe, StopReason> {
        let probe = self.inner.probe(id, control, budget);
        self.counters
            .calls
            .store(budget.native_calls() as usize, SeqCst);
        self.counters
            .samples
            .store(budget.cursor_attempts() as usize, SeqCst);
        probe
    }
}
struct Filesystem {
    inner: Box<dyn ScanFilesystem>,
    counters: Arc<Debits>,
}
impl ScanFilesystem for Filesystem {
    fn anchor_root(
        &self,
        root: &ScanRoot,
        mut budget: Option<&mut DiscoveryBudget>,
        control: &dyn ScanIoControl,
    ) -> Result<Box<dyn ScanDirectory>, ScanIoError> {
        assert!(matches!(root, ScanRoot::Provider(_)));
        let result = self.inner.anchor_root(root, budget.as_deref_mut(), control);
        self.counters
            .revalidation
            .store(budget.unwrap().native_calls() as usize, SeqCst);
        result
    }
}

pub(super) struct Smoke {
    empty: PathBuf,
    large: PathBuf,
    mixed: PathBuf,
    allocated: u64,
    runs: AtomicUsize,
    blocked: Arc<AtomicBool>,
    release: Mutex<Option<mpsc::Sender<()>>>,
    receipt: Mutex<Value>,
}
fn file(home: &Path, name: &str, bytes: &[u8]) -> io::Result<u64> {
    let path = home.join(name);
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(&path, bytes)?;
    Ok(fs::symlink_metadata(path)?.blocks() * 512)
}
impl Smoke {
    pub(super) fn build(base: &Path) -> QaResult<Self> {
        let empty = base.join("empty");
        let large = base.join("large");
        let mixed = base.join("mixed");
        let build = || -> io::Result<u64> {
            fs::create_dir(&empty)?;
            // The five fixed roots have disjoint unique payloads plus one known hard link.
            let npm = large.join(".npm/_cacache/content-v2");
            fs::create_dir_all(large.join(".npm/_cacache/index-v5"))?;
            let mut allocated = 0;
            for first in 0..10 {
                for second in 0..10 {
                    let dir = npm.join(first.to_string()).join(second.to_string());
                    fs::create_dir_all(&dir)?;
                    for index in 0..100 {
                        let path = dir.join(index.to_string());
                        fs::write(&path, b"data")?;
                        allocated += fs::symlink_metadata(&path)?.blocks() * 512;
                    }
                }
            }
            allocated += file(&large, ".yarn/berry/cache/pkg-10.zip", b"12345")?;
            allocated += file(&large, "Library/pnpm/store/v10/files/payload", b"123456")?;
            fs::create_dir_all(large.join("Library/pnpm/store/v10/index"))?;
            allocated += file(
                &large,
                "Library/Caches/Yarn/v6/npm-example/node_modules/payload",
                b"classic",
            )?;
            allocated += file(&large, "Library/pnpm/store/v11/files/payload", b"v11store")?;
            file(
                &large,
                "Library/pnpm/store/v11/index.db",
                b"excluded database",
            )?;
            fs::hard_link(
                npm.join("0/0/0"),
                large.join("Library/pnpm/store/v10/files/alias"),
            )?;
            for outside in [
                ".npmrc",
                ".npm/_logs/log",
                ".npm/_cacache/index-v5/metadata",
                ".yarn/berry/cache/unrelated.zip",
                "workspace/node_modules/unrelated",
                "project/.yarn/cache/mirror-10.zip",
                "Library/pnpm/store/v10/index/entry",
            ] {
                file(&large, outside, b"excluded content")?;
            }
            fs::create_dir_all(mixed.join(".npm/_cacache/index-v5"))?;
            file(&mixed, ".npm/_cacache/content-v2/one", b"1234")?;
            // Empty denied component is born inaccessible. No permissions change or retry.
            fs::DirBuilder::new()
                .mode(0o000)
                .create(mixed.join(".yarn"))?;
            Ok(allocated)
        };
        let allocated = build().map_err(transport)?;
        Ok(Self {
            empty,
            large,
            mixed,
            allocated,
            runs: AtomicUsize::default(),
            blocked: Arc::default(),
            release: Mutex::default(),
            receipt: Mutex::default(),
        })
    }
}

impl DeveloperToolsScanRunner for Smoke {
    fn run(
        &self,
        mode: ScanMode,
        control: &ScanControl,
        publish: &mut dyn FnMut(ScanProgress, DeveloperToolsResult),
    ) -> (ScanReport, DeveloperToolsResult) {
        let number = self.runs.fetch_add(1, SeqCst);
        let home = match number {
            0 => &self.empty,
            1 | 2 => &self.large,
            3 | 4 => &self.mixed,
            _ => panic!("unexpected fixture start"),
        };
        let (discovery, filesystem) = crate::fixture_macos::fixture_provider_adapters(home.clone());
        let counters = Arc::<Debits>::default();
        let runner = MetadataProviderRunner::new(
            Box::new(Probes {
                inner: discovery,
                counters: counters.clone(),
            }),
            Box::new(Filesystem {
                inner: filesystem,
                counters: counters.clone(),
            }),
        );
        let hook = (number == 4).then(|| {
            let (tx, rx) = mpsc::channel();
            *self.release.lock().unwrap() = Some(tx);
            let blocked = self.blocked.clone();
            Box::new(move || {
                blocked.store(true, SeqCst);
                rx.recv_timeout(Duration::from_secs(10))
                    .expect("release blocked fixture read");
            }) as Box<dyn FnOnce()>
        });
        let start = Instant::now();
        let (result, peak, live) =
            crate::fixture_macos::fixture_scan_receipt(hook, || runner.run(mode, control, publish));
        let elapsed = start.elapsed().as_millis();
        let limits = ScanLimits::for_mode(mode);
        *self.receipt.lock().unwrap() = json!({"scannerMillis":elapsed,"peakDescriptors":peak,"liveAfterReturn":live,
            "discoveryCalls":counters.calls.load(SeqCst),"discoveryAttempts":counters.samples.load(SeqCst),"revalidationCalls":counters.revalidation.load(SeqCst),
            "configuredIdentitySlots":limits.identity_slots(),"slotBytes":limits.identity_slot_bytes(),"configuredIdentityTableBytes":limits.identity_slots()*limits.identity_slot_bytes()});
        result
    }
}

async fn command(main: &Webview, name: &str, args: Value) -> QaResult<Value> {
    let response = invoke(main, name, args, CASE).await?;
    require(
        response["status"] == "resolved",
        format!("{name} did not resolve: {response}"),
    )?;
    Ok(response["value"].clone())
}

pub(super) async fn run(fixture: &Fixture) -> QaResult<Value> {
    let main = fixture.main()?;
    ready(&main).await?;
    let smoke = fixture.smoke.as_ref().unwrap();
    let before = fixture.snapshot()?;
    require(
        before.0["workspaces"] == json!([]),
        "expected zero registered workspaces",
    )?;
    let expected_allocation = smoke.allocated.to_string();
    let expected_files = UNIQUE_FILES.to_string();
    let mut measurements = Vec::new();
    for (index, (name, mode)) in [
        ("absent", "quick"),
        ("large", "quick"),
        ("large", "deep"),
        ("denied", "quick"),
        ("cancel", "deep"),
    ]
    .into_iter()
    .enumerate()
    {
        let epoch = command(&main, "get_workspace_scan", json!({})).await?["epoch"].clone();
        let started = Instant::now();
        let accepted=command(&main,"start_developer_tools_scan",json!({"request":{"requestId":format!("{index:08x}-1111-1111-1111-111111111111"),"expectedEpoch":epoch,"mode":mode}})).await?;
        let id = accepted["sessionId"].clone();
        if name == "cancel" {
            tokio::time::timeout(DEADLINE, async {
                while !smoke.blocked.load(SeqCst) {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .map_err(|_| QaFailure::Timeout("fixture native read"))?;
            let cancel = command(&main, "cancel_workspace_scan", json!({"sessionId":id})).await?;
            smoke
                .release
                .lock()
                .unwrap()
                .take()
                .unwrap()
                .send(())
                .map_err(transport)?;
            require(
                cancel["state"] == "cancelling" && cancel["workerActive"] == true,
                "active reservation while native read blocked",
            )?;
        }
        let done = tokio::time::timeout(Duration::from_secs(125), async {
            loop {
                let status =
                    command(&main, "get_workspace_scan_session", json!({"sessionId":id})).await?;
                if status["workerActive"] == false {
                    return Ok(status);
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .map_err(|_| QaFailure::Timeout("provider worker"))??;
        let ipc_millis = started.elapsed().as_millis();
        let metrics = &done["metrics"];
        let rows = done["developerTools"]["variants"]
            .as_array()
            .expect("sealed rows");
        let mut record = smoke.receipt.lock().unwrap().clone();
        let attempts = done["entryAttempts"]
            .as_str()
            .unwrap()
            .parse::<u64>()
            .map_err(transport)?;
        let encoded = serde_json::to_vec(&done).map_err(transport)?.len();
        require(
            record["peakDescriptors"].as_u64().unwrap() <= 36
                && record["liveAfterReturn"] == 0
                && record["discoveryCalls"].as_u64().unwrap() <= 192
                && record["revalidationCalls"].as_u64().unwrap() <= 192
                && encoded <= 131072
                && done["workspaces"] == json!([])
                && rows.len() == 5
                && rows
                    .iter()
                    .all(|r| r["validatedProtection"]["safetyLevel"] == "protected"),
            "bounded protected tools scope",
        )?;
        let valid = match name {
            "absent" => {
                done["state"] == "completed"
                    && done["coverage"] == "unavailable"
                    && rows
                        .iter()
                        .all(|r| r["outcome"] == "missing" && r["metrics"].is_null())
            }
            "large" => {
                done["state"] == "completed"
                    && done["coverage"] == "complete_within_policy"
                    && metrics["observedLogicalBytes"] == "40026"
                    && metrics["observedAllocatedBytes"] == expected_allocation
                    && metrics["uniqueFiles"] == expected_files
                    && metrics["uniqueDirectories"] == "117"
                    && metrics["referencesDeduplicated"] == "1"
                    && metrics["policyExcludedEntries"] == "1"
                    && attempts == 10_235 + record["discoveryAttempts"].as_u64().unwrap()
                    && rows.iter().all(|row| row["outcome"] == "measured")
                    && rows[0]["metrics"]["observedLogicalBytes"] == "40000"
                    && rows[1]["metrics"]["observedLogicalBytes"] == "7"
                    && rows[4]["metrics"]["observedLogicalBytes"] == "8"
                    && rows[2]["metrics"]["observedLogicalBytes"] == "5"
                    && rows[3]["metrics"]["observedLogicalBytes"] == "6"
                    && rows[3]["coveredByRootIds"] == json!(["npm_cacache"])
            }
            "denied" => {
                done["state"] == "partial"
                    && done["coverage"] == "partial"
                    && metrics["observedLogicalBytes"] == "4"
                    && rows[0]["coverage"] == "complete_within_policy"
                    && rows[2]["outcome"] == "unavailable"
                    && done["diagnostics"].as_array().unwrap().iter().any(|d| {
                        d["providerRootId"] == "yarn_modern_global" && d["code"] == "entry_denied"
                    })
            }
            "cancel" => {
                done["state"] == "cancelled"
                    && done["stopReason"] == "cancelled"
                    && attempts == 1
                    && rows[0]["coverage"] == "partial"
            }
            _ => unreachable!(),
        };
        require(
            valid,
            format!("{name}/{mode} unexpected measurements: {done} receipt={record}"),
        )?;
        require(
            fixture.snapshot()? == before,
            "provider scans modified persisted state",
        )?;
        record["scenario"] = json!(name);
        record["mode"] = json!(mode);
        record["ipcToTerminalMillis"] = json!(ipc_millis);
        record["snapshotBytes"] = json!(encoded);
        record["entryAttempts"] = json!(attempts);
        for key in ["state", "stopReason", "coverage", "metrics"] {
            record[key] = done[key].clone();
        }
        record["outcomes"] = rows.iter().map(|r| r["outcome"].clone()).collect();
        measurements.push(record);
    }
    Ok(
        json!({"case":CASE,"runtime":"actual Wry","homes":"preconstructed temporary fixtures","registeredWorkspaces":0,
        "expectedLargeUniqueFiles":UNIQUE_FILES,"expectedLargeAllocatedBytes":smoke.allocated,"expectedLargeLogicalBytes":40026,
        "scopeExclusions":["npm configuration, logs and index","unrelated archive","workspace dependencies and project mirror","pnpm index"],
        "database":"unchanged","measurements":measurements}),
    )
}
