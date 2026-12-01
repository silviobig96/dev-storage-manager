use super::*;
use crate::providers::{
    RuntimeLayout, RuntimeMarkerObservation, RuntimeObjectEvidence, RuntimeParentFingerprint,
    RuntimeRootProof, RuntimeTimestamp, RuntimeVersion, RuntimeVersionKey,
};
use RuntimeLayout::*;

fn runtime(layout: RuntimeLayout, major: u32, directory: u64) -> ScanRoot {
    let key = RuntimeVersionKey::new(layout, RuntimeVersion::new(major, 0, 0));
    let name = key.directory_name();
    let names = layout
        .version_parent()
        .iter()
        .copied()
        .chain([name.as_str()])
        .chain(layout.root_suffix().iter().copied())
        .chain(["bin"]);
    let object = |id, kind, observed_name| RuntimeObjectEvidence {
        identity: identity(id),
        facts: entry(id, kind, 0).facts,
        observed_name,
    };
    let mut chain: Vec<_> = names
        .enumerate()
        .map(|(i, name)| {
            object(
                1_000 + i as u64,
                EntryKind::Directory,
                std::ffi::OsStr::new(name),
            )
        })
        .collect();
    let last = chain.len() - 2;
    chain[last].identity = identity(directory);
    let timestamp = RuntimeTimestamp {
        seconds: 1,
        nanoseconds: 42,
    };
    let parent = RuntimeParentFingerprint {
        identity: chain[layout.version_parent().len() - 1].identity,
        modified_at: timestamp,
        changed_at: timestamp,
    };
    ScanRoot::Runtime(
        RuntimeRootProof::new(
            key,
            identity(999),
            &chain,
            parent,
            Some(RuntimeMarkerObservation {
                object: object(2_000, EntryKind::RegularFile, std::ffi::OsStr::new("node")),
                mode: Some(0o100755),
            }),
        )
        .unwrap(),
    )
}

#[test]
fn scan_runtime_shared_identity_owner_and_coverage_are_input_order_independent() {
    for reverse in [false, true] {
        for partial in [false, true] {
            let mut fs = Filesystem::default();
            let shared_file = entry(99, EntryKind::RegularFile, 27);
            fs.directory(1, vec![entry(2, EntryKind::Directory, 0)]);
            fs.directory(2, vec![shared_file.clone()]);
            fs.directory(3, vec![shared_file]);
            if partial {
                fs.directories.get_mut(&2).unwrap().finish_error =
                    Some(ScanIoError::Diagnostic(ScanDiagnosticCode::EntryDenied));
            }
            let mut roots = vec![
                runtime(NvmDefault, 20, 1),
                runtime(FnmXdgDefault, 24, 2),
                runtime(FnmLegacyHome, 24, 3),
                runtime(VoltaDefault, 24, 2),
            ];
            let owner = roots[0].key();
            if reverse {
                roots.reverse();
            }
            let report = provider_scan(&fs, roots, 100, 5);
            let rows = &report.progress.roots;
            assert_eq!(rows.len(), 4);
            assert_eq!(rows[0].key, owner);
            assert_eq!(
                rows[0].metrics.as_ref().unwrap().observed_logical_bytes.0,
                27
            );
            for (index, row) in rows[1..].iter().enumerate() {
                assert_eq!(row.covered_by, vec![owner]);
                let metrics = row.metrics.as_ref().unwrap();
                assert_eq!(metrics.observed_logical_bytes.0, 0);
                if partial && index != 1 {
                    assert_eq!(metrics.logical_coverage, Coverage::Partial);
                    assert_eq!(metrics.observed_allocated_bytes, None);
                } else {
                    assert_eq!(metrics.logical_coverage, Coverage::CompleteWithinPolicy);
                    assert_eq!(metrics.observed_allocated_bytes, Some(DecimalQuantity(0)));
                }
            }
            assert_eq!(report.progress.metrics.observed_logical_bytes.0, 27);
            assert_eq!(report.progress.metrics.unique_files.0, 1);
            assert_eq!(report.progress.metrics.references_deduplicated.0, 3);
            assert_eq!(report.progress.entry_attempts.0, 11);
            assert_eq!(fs.counters.lock().unwrap().live, 0);
        }
    }
}

#[test]
fn scan_runtime_rejects_mixed_batches_and_a_33rd_slot_before_anchoring() {
    let mut fs = Filesystem::default();
    let mut all = Vec::new();
    for major in 1..=33u32 {
        fs.directory(u64::from(major), vec![]);
        all.push(runtime(
            if major <= 20 {
                NvmDefault
            } else {
                VoltaDefault
            },
            major,
            u64::from(major),
        ));
    }
    for (roots, code) in [
        (all.clone(), ScanErrorCode::ScopeTooLarge),
        (
            vec![all[0].clone(), provider(NpmCacache, 1)],
            ScanErrorCode::InvalidRequest,
        ),
        (
            vec![all[0].clone(), ScanRoot::Workspace(root(1, 1))],
            ScanErrorCode::InvalidRequest,
        ),
        (
            vec![provider(NpmCacache, 1), ScanRoot::Workspace(root(1, 1))],
            ScanErrorCode::InvalidRequest,
        ),
    ] {
        let report = provider_scan(&fs, roots, 200, 0);
        assert_eq!(report.failure.unwrap().code, code);
        assert!(fs.counters.lock().unwrap().events.is_empty());
    }
    all.pop();
    let report = provider_scan(&fs, all, 200, 0);
    assert_eq!(report.state, ScanState::Completed);
    assert_eq!(report.progress.metrics.unique_directories.0, 32);
}

#[test]
fn runtime_candidate_limit_diagnostic_describes_incomplete_discovery() {
    let message = ScanDiagnosticCode::RuntimeCandidateLimit.message();
    assert!(
        message.contains("discovery limit") && message.contains("unchecked"),
        "the message must cover both the candidate check and selected root limits: {message}"
    );
}

#[test]
fn scan_runtime_budgets_charge_only_issued_names_calls_and_candidate_attempts() {
    let mut budget = DiscoveryBudget::runtime_discovery();
    for _ in 0..64 {
        budget.charge_runtime_name_call(NvmDefault).unwrap();
    }
    assert_eq!(
        budget.charge_runtime_name_call(NvmDefault),
        Err(ScanDiagnosticCode::RuntimeNameLimit)
    );
    assert_eq!(budget.native_calls(), 64);
    budget.charge_runtime_name_call(FnmAppleData).unwrap();
    budget.charge_native_call().unwrap(); // another raw read after a dot in this logical call
    assert_eq!(budget.cursor_attempts(), 65);
    for _ in 0..64 {
        budget.charge_runtime_candidate().unwrap();
    }
    assert_eq!(
        budget.charge_runtime_candidate(),
        Err(ScanDiagnosticCode::RuntimeCandidateLimit)
    );
    assert_eq!(budget.runtime_candidate_attempts(), 64);
    for _ in 66..1536 {
        budget.charge_native_call().unwrap();
    }
    assert_eq!(
        budget.charge_runtime_name_call(VoltaDefault),
        Err(ScanDiagnosticCode::ProviderProbeLimit)
    );
    assert_eq!(
        (budget.native_calls(), budget.cursor_attempts()),
        (1536, 65)
    );
    for (mut phase, limit) in [
        (DiscoveryBudget::default(), 192),
        (DiscoveryBudget::runtime_revalidation(), 2048),
    ] {
        for _ in 0..limit {
            phase.charge_native_call().unwrap();
        }
        assert_eq!(
            phase.charge_native_call(),
            Err(ScanDiagnosticCode::ProviderProbeLimit)
        );
        assert_eq!(phase.native_calls(), limit);
    }
}

#[test]
fn scan_runtime_changed_parent_skips_remaining_layout_and_retains_prior_measurement() {
    struct Changed(Filesystem);
    impl ScanFilesystem for Changed {
        fn anchor_root(
            &self,
            root: &ScanRoot,
            budget: Option<&mut DiscoveryBudget>,
            control: &dyn ScanIoControl,
        ) -> Result<Box<dyn ScanDirectory>, ScanIoError> {
            let ScanRoot::Runtime(proof) = root else {
                panic!("unexpected fixture root")
            };
            let budget = budget.unwrap();
            match proof.root_identity().file_id {
                1 => {
                    for _ in 0..200 {
                        budget
                            .charge_native_call()
                            .map_err(ScanIoError::Diagnostic)?;
                    }
                }
                2 => {
                    return Err(ScanIoError::Diagnostic(
                        ScanDiagnosticCode::RuntimeParentChanged,
                    ))
                }
                3 => panic!("reopened the changed layout"),
                4 => assert_eq!(budget.native_calls(), 201),
                _ => unreachable!(),
            }
            self.0.anchor_root(root, Some(budget), control)
        }
    }
    let mut fs = Filesystem::default();
    fs.directory(1, vec![entry(99, EntryKind::RegularFile, 8)]);
    fs.directory(4, vec![]);
    let report = scan_roots(
        vec![
            runtime(NvmDefault, 3, 1),
            runtime(NvmDefault, 2, 2),
            runtime(NvmDefault, 1, 3),
            runtime(FnmLegacyHome, 4, 4),
        ],
        ScanMode::Quick,
        &Changed(fs),
        &ScanControl::new(ScanMode::Quick),
        0,
        &mut |_| {},
    );
    assert_eq!(report.state, ScanState::Partial);
    assert_eq!(report.progress.metrics.observed_logical_bytes.0, 8);
    let roots = &report.progress.roots;
    assert_eq!(
        roots.iter().map(|row| row.state).collect::<Vec<_>>(),
        vec![
            WorkspaceScanState::Completed,
            WorkspaceScanState::Unavailable,
            WorkspaceScanState::Unavailable,
            WorkspaceScanState::Completed,
        ]
    );
    assert!(roots[1].metrics.is_none() && roots[2].metrics.is_none());
    assert_eq!(
        roots[3].metrics.as_ref().unwrap().observed_allocated_bytes,
        Some(DecimalQuantity(0))
    );
}

#[test]
fn scan_runtime_diagnostics_group_layout_and_version_without_inventing_a_root() {
    let mut diagnostics = ScanDiagnostics::new(ScanLimits::for_mode(ScanMode::Quick)).unwrap();
    let code = ScanDiagnosticCode::RuntimeParentChanged;
    let level = DiagnosticSeverity::Warning;
    diagnostics
        .record_runtime_layout(NvmDefault, code, level)
        .unwrap();
    diagnostics
        .record_runtime_layout(NvmDefault, code, level)
        .unwrap();
    diagnostics
        .record(Some(runtime(NvmDefault, 21, 5).key()), code, level)
        .unwrap();
    diagnostics.record(None, code, level).unwrap();
    let groups: Vec<_> = diagnostics
        .snapshot()
        .into_iter()
        .map(ScanDiagnostic::from)
        .map(|d| serde_json::to_value(d).unwrap())
        .collect();
    assert_eq!(groups.len(), 3);
    assert_eq!(
        groups[0]["runtime"],
        serde_json::json!({"manager":"nvm","layout":"nvm_default"})
    );
    assert_eq!(groups[0]["count"], "2");
    assert_eq!(
        groups[1]["runtime"],
        serde_json::json!({"manager":"nvm","layout":"nvm_default","version":"21.0.0"})
    );
    assert!(groups[2].get("runtime").is_none());
}

#[test]
fn scan_runtime_walker_overflow_preserves_the_last_counted_file() {
    let mut fs = Filesystem::default();
    fs.directory(1, vec![entry(10, EntryKind::RegularFile, u64::MAX)]);
    fs.directory(2, vec![entry(20, EntryKind::RegularFile, 1)]);
    let report = provider_scan(
        &fs,
        vec![runtime(NvmDefault, 2, 1), runtime(NvmDefault, 1, 2)],
        20,
        0,
    );
    assert_eq!(report.stop_reason, Some(StopReason::QuantityOverflow));
    assert_eq!(report.state, ScanState::Partial);
    assert_eq!(report.progress.metrics.observed_logical_bytes.0, u64::MAX);
    assert_eq!(report.progress.metrics.unique_files.0, 1);
    assert_eq!(report.progress.roots[1].coverage, Coverage::Partial);
}

#[test]
fn scan_runtime_exact_eof_budget_leaves_other_versions_unanchored() {
    for second_dir in [1, 2] {
        let mut fs = Filesystem::default();
        fs.directory(1, vec![entry(90, EntryKind::RegularFile, 13)]);
        fs.directory(2, vec![]);
        let report = provider_scan(
            &fs,
            vec![
                runtime(NvmDefault, 2, 1),
                runtime(NvmDefault, 1, second_dir),
            ],
            7,
            5,
        );
        assert_eq!(report.stop_reason, Some(StopReason::EntryLimit));
        assert_eq!(report.state, ScanState::Partial);
        assert_eq!(report.progress.entry_attempts.0, 7);
        assert_eq!(report.progress.metrics.observed_logical_bytes.0, 13);
        assert_eq!(
            report.progress.roots[0].state,
            WorkspaceScanState::Completed
        );
        assert_eq!(
            report.progress.roots[0].coverage,
            Coverage::CompleteWithinPolicy
        );
        assert_eq!(report.progress.roots[1].state, WorkspaceScanState::Pending);
        assert!(report.progress.roots[1].metrics.is_none());
        let counters = fs.counters.lock().unwrap();
        assert_eq!(
            counters
                .events
                .iter()
                .filter(|e| e.starts_with("anchor:"))
                .count(),
            1
        );
    }
}
