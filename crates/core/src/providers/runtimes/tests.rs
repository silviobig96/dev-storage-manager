use super::*;
use crate::providers::{
    validate_provider_observation, ProviderObservation, ProviderOutcome, ProviderRootId,
    ProviderScanGroup,
};
use crate::scanner::{
    measurement_protection, CloudFact, DeveloperToolsResult, MountFact, ProviderScanRequest,
    Reclaimability, SafetyLevel, ScanEpoch, ScanMode, ScanRequestId, ScanSessionId, ScanSnapshot,
    ScanSnapshotScope, ScanState, StopReason, WorkspaceScanResult, WorkspaceScanState,
};
use crate::workspaces::WorkspaceId;
use serde_json::{json, Value};
use std::ffi::OsStr;

#[test]
fn runtime_catalog_derives_spelling_and_orders_numeric_versions() {
    use RuntimeLayout::*;
    use RuntimeManager::*;
    for (layout, manager, wire, parent, suffix, spelling) in [
        (
            NvmDefault,
            Nvm,
            "nvm_default",
            &[".nvm", "versions", "node"][..],
            &[][..],
            "v22.10.0",
        ),
        (
            FnmXdgDefault,
            Fnm,
            "fnm_xdg_default",
            &[".local", "share", "fnm", "node-versions"][..],
            &["installation"][..],
            "v22.10.0",
        ),
        (
            FnmLegacyHome,
            Fnm,
            "fnm_legacy_home",
            &[".fnm", "node-versions"][..],
            &["installation"][..],
            "v22.10.0",
        ),
        (
            FnmAppleData,
            Fnm,
            "fnm_apple_data",
            &["Library", "Application Support", "fnm", "node-versions"][..],
            &["installation"][..],
            "v22.10.0",
        ),
        (
            VoltaDefault,
            Volta,
            "volta_default",
            &[".volta", "tools", "image", "node"][..],
            &[][..],
            "22.10.0",
        ),
    ] {
        assert_eq!(layout.manager(), manager);
        assert_eq!(serde_json::to_value(layout).unwrap(), wire);
        assert_eq!(layout.version_parent(), parent);
        assert_eq!(layout.root_suffix(), suffix);
        let key = layout.parse_name(OsStr::new(spelling)).unwrap();
        assert_eq!(
            key,
            RuntimeVersionKey::new(layout, RuntimeVersion::new(22, 10, 0))
        );
        assert_eq!(key.directory_name(), spelling);
        assert_eq!(
            serde_json::to_value(key).unwrap(),
            json!({"manager": manager, "layout": wire, "version": "22.10.0"})
        );
    }
    assert_eq!(
        RuntimeLayout::ALL,
        [
            NvmDefault,
            FnmXdgDefault,
            FnmLegacyHome,
            FnmAppleData,
            VoltaDefault
        ]
    );
    assert!(RuntimeVersion::new(22, 10, 0) > RuntimeVersion::new(22, 9, 0));
    let mut keys = [
        RuntimeVersionKey::new(FnmAppleData, RuntimeVersion::new(33, 0, 0)),
        RuntimeVersionKey::new(NvmDefault, RuntimeVersion::new(22, 9, 0)),
        RuntimeVersionKey::new(NvmDefault, RuntimeVersion::new(22, 10, 0)),
        RuntimeVersionKey::new(FnmXdgDefault, RuntimeVersion::new(1, 0, 0)),
    ];
    keys.sort();
    assert_eq!(
        keys.map(RuntimeVersionKey::directory_name),
        ["v22.10.0", "v22.9.0", "v1.0.0", "v33.0.0"]
    );
}

#[test]
fn runtime_names_reject_noncanonical_or_wrong_layout_spelling() {
    for layout in RuntimeLayout::ALL {
        let prefix = if layout == RuntimeLayout::VoltaDefault {
            ""
        } else {
            "v"
        };
        for (digits, version) in [
            ("0.0.0", RuntimeVersion::new(0, 0, 0)),
            (
                "4294967295.4294967295.4294967295",
                RuntimeVersion::new(u32::MAX, u32::MAX, u32::MAX),
            ),
        ] {
            let spelling = format!("{prefix}{digits}");
            assert_eq!(
                layout.parse_name(OsStr::new(&spelling)).unwrap().version(),
                version
            );
        }
        for name in [
            "4294967296.0.0",
            "0.4294967296.0",
            "0.0.4294967296",
            "00.1.0",
            "1.01.0",
            "1.0.00",
            "1.2.3.4",
            "1.2",
            "1..3",
            "1.2.3/",
            "1.2.3\\",
            "２.0.0",
            "1.2.3-rc.1",
            "1.2.3-arm64",
            "1.2.3+x64",
            "lts",
            "default",
            "latest",
            " 1.2.3",
            "1.2.3 ",
            "+1.2.3",
            "-1.2.3",
            "1.2.3\0",
            "",
        ] {
            let name = format!("{prefix}{name}");
            assert!(
                layout.parse_name(OsStr::new(&name)).is_none(),
                "{layout:?} admitted {name:?}"
            );
        }
        let wrong_prefix = if prefix.is_empty() { "v1.2.3" } else { "1.2.3" };
        assert!(layout.parse_name(OsStr::new(wrong_prefix)).is_none());
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            assert!(layout.parse_name(OsStr::from_bytes(b"v1.2.\xff")).is_none());
        }
    }
}

fn identity(file_id: u64) -> ObjectIdentity {
    ObjectIdentity {
        volume_uuid: [7; 16],
        file_id: file_id + 1,
        birth_seconds: -1,
        birth_nanoseconds: 77,
    }
}

fn ordinary(file_id: u64, kind: EntryKind, name: &str) -> RuntimeObjectEvidence<'_> {
    RuntimeObjectEvidence {
        identity: identity(file_id),
        facts: ReadFacts {
            kind,
            in_read_scope: true,
            filesystem_supported: true,
            mount: MountFact::Same,
            cloud: CloudFact::Materialized,
            root_too_broad: false,
        },
        observed_name: OsStr::new(name),
    }
}

fn proof_parts(
    layout: RuntimeLayout,
    version: &str,
) -> (
    Vec<RuntimeObjectEvidence<'_>>,
    RuntimeParentFingerprint,
    RuntimeMarkerObservation<'_>,
) {
    let components: Vec<_> = layout
        .version_parent()
        .iter()
        .copied()
        .chain(std::iter::once(version))
        .chain(layout.root_suffix().iter().copied())
        .chain(std::iter::once("bin"))
        .enumerate()
        .map(|(index, name)| ordinary(index as u64 + 1, EntryKind::Directory, name))
        .collect();
    let parent = RuntimeParentFingerprint {
        identity: components[layout.version_parent().len() - 1].identity,
        modified_at: RuntimeTimestamp {
            seconds: -1,
            nanoseconds: 123_456_789,
        },
        changed_at: RuntimeTimestamp {
            seconds: 2,
            nanoseconds: 987_654_321,
        },
    };
    let marker = RuntimeMarkerObservation {
        object: ordinary(110, EntryKind::RegularFile, "node"),
        mode: Some(0o100_501),
    };
    (components, parent, marker)
}

fn proof(layout: RuntimeLayout, version: u32) -> RuntimeRootProof {
    let key = RuntimeVersionKey::new(layout, RuntimeVersion::new(version, 0, 0));
    let name = key.directory_name();
    let (components, parent, marker) = proof_parts(layout, &name);
    RuntimeRootProof::new(key, identity(0), &components, parent, Some(marker)).unwrap()
}

#[test]
fn runtime_proof_binds_observed_spelling_to_the_numeric_key_and_layout() {
    let layout = RuntimeLayout::FnmXdgDefault;
    let version = RuntimeVersion::new(22, 10, 0);
    let (components, parent, marker) = proof_parts(layout, "v22.10.0");
    let other_version = RuntimeVersionKey::new(layout, RuntimeVersion::new(22, 9, 0));
    let other_layout = RuntimeVersionKey::new(RuntimeLayout::FnmAppleData, version);
    assert_eq!(
        [other_version, other_layout].map(|key| {
            RuntimeRootProof::new(key, identity(0), &components, parent, Some(marker)).map(|_| ())
        }),
        [Err(RuntimeProofError::Unverified); 2]
    );
}

#[test]
fn runtime_incomplete_or_unsupported_evidence_cannot_promote_a_candidate() {
    let layout = RuntimeLayout::FnmXdgDefault;
    let key = RuntimeVersionKey::new(layout, RuntimeVersion::new(22, 10, 0));
    let (components, parent, marker) = proof_parts(layout, "v22.10.0");
    let admit = |chain: &[RuntimeObjectEvidence], fingerprint, marker| {
        RuntimeRootProof::new(key, identity(0), chain, fingerprint, marker)
    };
    let verified = admit(&components, parent, Some(marker)).unwrap();
    assert_eq!(
        verified.root_identity(),
        components[components.len() - 2].identity
    );
    assert_eq!(verified.parent(), parent);
    assert_eq!(verified.marker_mode(), 0o100_501);
    assert_eq!(
        admit(&components[..components.len() - 1], parent, Some(marker)),
        Err(RuntimeProofError::Unavailable)
    );
    assert_eq!(
        admit(
            &components,
            RuntimeParentFingerprint {
                identity: identity(117),
                ..parent
            },
            Some(marker)
        ),
        Err(RuntimeProofError::Unavailable)
    );
    assert_eq!(
        admit(
            &components,
            RuntimeParentFingerprint {
                changed_at: RuntimeTimestamp {
                    seconds: 0,
                    nanoseconds: 1_000_000_000
                },
                ..parent
            },
            Some(marker)
        ),
        Err(RuntimeProofError::Unavailable)
    );
    assert_eq!(
        admit(&components, parent, None),
        Err(RuntimeProofError::Unverified)
    );
    assert_eq!(
        admit(
            &components,
            parent,
            Some(RuntimeMarkerObservation {
                mode: Some(0o100_644),
                ..marker
            })
        ),
        Err(RuntimeProofError::Unverified)
    );
    assert_eq!(
        admit(
            &components,
            parent,
            Some(RuntimeMarkerObservation {
                mode: None,
                ..marker
            })
        ),
        Err(RuntimeProofError::Unavailable)
    );
    for (object, expected) in [
        (
            ordinary(110, EntryKind::Directory, "node"),
            RuntimeProofError::Unverified,
        ),
        (
            ordinary(110, EntryKind::Symlink, "node"),
            RuntimeProofError::Unverified,
        ),
        (
            RuntimeObjectEvidence {
                observed_name: OsStr::new("Node"),
                ..marker.object
            },
            RuntimeProofError::Unverified,
        ),
        (
            RuntimeObjectEvidence {
                facts: ReadFacts {
                    mount: MountFact::Unknown,
                    ..marker.object.facts
                },
                ..marker.object
            },
            RuntimeProofError::Unavailable,
        ),
        (
            RuntimeObjectEvidence {
                facts: ReadFacts {
                    cloud: CloudFact::Unknown,
                    ..marker.object.facts
                },
                ..marker.object
            },
            RuntimeProofError::Unavailable,
        ),
        (
            RuntimeObjectEvidence {
                facts: ReadFacts {
                    cloud: CloudFact::Dataless,
                    ..marker.object.facts
                },
                ..marker.object
            },
            RuntimeProofError::Unavailable,
        ),
        (
            RuntimeObjectEvidence {
                identity: ObjectIdentity {
                    volume_uuid: [3; 16],
                    ..marker.object.identity
                },
                ..marker.object
            },
            RuntimeProofError::Unavailable,
        ),
    ] {
        assert_eq!(
            admit(
                &components,
                parent,
                Some(RuntimeMarkerObservation { object, ..marker })
            ),
            Err(expected)
        );
    }
    let mut wrong_bin = components.clone();
    *wrong_bin.last_mut().unwrap() = ordinary(110, EntryKind::Symlink, "bin");
    assert_eq!(
        admit(&wrong_bin, parent, Some(marker)),
        Err(RuntimeProofError::Unverified)
    );
    let mut result = NodeRuntimesResult::pending();
    result.set_location(
        layout,
        RuntimeLocationOutcome::Unverified,
        RuntimeLocationCounts {
            unverified_candidates: DecimalQuantity(2),
            ..Default::default()
        },
    );
    let wire = serde_json::to_value(result).unwrap();
    assert_eq!(
        wire["managers"][1]["locations"][0]["unverifiedCandidates"],
        "2"
    );
    assert_eq!(wire["managers"][1]["locations"][0]["outcome"], "unverified");
    assert_eq!(wire["managers"][1]["metrics"], Value::Null);
    assert_eq!(wire["managers"][1]["versions"], json!([]));
}

#[test]
fn runtime_verified_projection_has_bounded_rows_and_sealed_policy() {
    let mut result = NodeRuntimesResult::pending();
    let nvm = RuntimeLayout::NvmDefault;
    let fnm = RuntimeLayout::FnmLegacyHome;
    for version in 1..=24 {
        assert!(result.update(validate_runtime_observation(
            &proof(nvm, version),
            &RuntimeObservation::NotAttempted
        )));
    }
    assert!(!result.update(validate_runtime_observation(
        &proof(nvm, 25),
        &RuntimeObservation::NotAttempted
    )));
    for version in 1..=8 {
        assert!(result.update(validate_runtime_observation(
            &proof(fnm, version),
            &RuntimeObservation::NotAttempted
        )));
    }
    assert!(!result.update(validate_runtime_observation(
        &proof(fnm, 9),
        &RuntimeObservation::NotAttempted
    )));
    let pending = validate_runtime_observation(&proof(fnm, 1), &RuntimeObservation::Unavailable);
    assert_eq!(pending.metrics(), None);
    assert!(result.update(pending));
    let key_proof = proof(fnm, 2);
    let zero = metrics(Coverage::CompleteWithinPolicy);
    let observation = RuntimeObservation::Measured {
        metrics: zero.clone(),
        coverage: Coverage::CompleteWithinPolicy,
        covered_by: vec![],
    };
    let measured = validate_runtime_observation(&key_proof, &observation);
    assert_eq!(measured.metrics(), Some(&zero));
    let overlong = validate_runtime_observation(
        &key_proof,
        &RuntimeObservation::Measured {
            metrics: zero.clone(),
            coverage: Coverage::CompleteWithinPolicy,
            covered_by: vec![proof(nvm, 1).key(); 32],
        },
    );
    assert_eq!(overlong.outcome(), RuntimeVersionOutcome::Unavailable);
    assert!(overlong.metrics().is_none());
    assert!(result.update(measured));
    let wire = serde_json::to_value(result).unwrap();
    let managers = wire["managers"].as_array().unwrap();
    assert_eq!(
        managers
            .iter()
            .map(|row| row["manager"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["nvm", "fnm", "volta"]
    );
    assert_eq!(
        managers
            .iter()
            .map(|row| row["versions"].as_array().unwrap().len())
            .sum::<usize>(),
        32
    );
    assert_eq!(managers[1]["versions"][0]["version"], "8.0.0");
    let version = &managers[1]["versions"][6];
    assert_eq!(
        version,
        &json!({
            "manager": "fnm", "layout": "fnm_legacy_home", "version": "2.0.0",
            "artifact": "node_runtime_directory", "evidence": "executable_node_marker", "outcome": "measured",
            "metrics": serde_json::to_value(zero).unwrap(), "coverage": "complete_within_policy", "coveredBy": [],
            "validatedProtection": {"safetyLevel":"protected", "policyVersion":"node-runtime-observation-v1", "allowedActions": [], "reclaimability":"unknown"}
        })
    );
    for row in managers
        .iter()
        .flat_map(|manager| manager["versions"].as_array().unwrap())
    {
        assert_eq!(
            row["validatedProtection"]["safetyLevel"],
            json!(SafetyLevel::Protected)
        );
        assert_eq!(
            row["validatedProtection"]["reclaimability"],
            json!(Reclaimability::Unknown)
        );
        assert_eq!(row["validatedProtection"]["allowedActions"], json!([]));
        if row["outcome"] == "not_attempted" || row["outcome"] == "unavailable" {
            assert_eq!(row["metrics"], Value::Null);
            assert_eq!(row["coverage"], "unavailable");
        }
    }
}

#[test]
fn runtime_provider_request_requires_a_closed_group_and_strict_object() {
    let request = json!({"requestId": "01234567-89ab-cdef-0123-456789abcdef", "expectedEpoch": "p42-t1-g0", "mode": "quick", "group": "node_runtimes"});
    let parse = |raw| serde_json::from_value::<ProviderScanRequest>(raw);
    assert_eq!(
        parse(request.clone()).unwrap().group,
        ProviderScanGroup::NodeRuntimes
    );
    assert_eq!(
        serde_json::to_value(parse(request.clone()).unwrap()).unwrap(),
        request
    );
    let mut cache = request.clone();
    cache["group"] = json!("javascript_caches");
    assert_eq!(
        parse(cache).unwrap().group,
        ProviderScanGroup::JavaScriptCaches
    );
    let mut omitted = request.clone();
    omitted.as_object_mut().unwrap().remove("group");
    let mut invalid = vec![
        Value::Null,
        omitted,
        json!([
            request["requestId"],
            request["expectedEpoch"],
            request["mode"],
            request["group"]
        ]),
    ];
    for (field, value) in [
        ("group", json!("workspace")),
        ("group", Value::Null),
        ("group", json!(0)),
        ("group", json!({"node_runtimes": null})),
        ("mode", json!("fast")),
        ("mode", json!({"quick": null})),
        ("requestId", json!("x")),
        ("expectedEpoch", json!("x")),
        ("path", json!("/")),
        ("limits", Value::Null),
        ("providers", json!([])),
    ] {
        let mut bad = request.clone();
        bad[field] = value;
        invalid.push(bad);
    }
    for bad in invalid {
        assert!(parse(bad.clone()).is_err(), "admitted {bad}");
    }
    let repeat = r#"{"requestId":"01234567-89ab-cdef-0123-456789abcdef","expectedEpoch":"p42-t1-g0","mode":"quick","group":"node_runtimes","group":"javascript_caches"}"#;
    assert!(serde_json::from_str::<ProviderScanRequest>(repeat).is_err());
}

fn metrics(coverage: Coverage) -> ScanMetrics {
    let covered = coverage == Coverage::CompleteWithinPolicy;
    ScanMetrics {
        observed_logical_bytes: DecimalQuantity(0),
        observed_allocated_bytes: covered.then_some(DecimalQuantity(0)),
        unique_files: DecimalQuantity(0),
        unique_directories: DecimalQuantity(u64::from(coverage != Coverage::Unavailable)),
        references_deduplicated: DecimalQuantity(0),
        allocation_measured_files: DecimalQuantity(0),
        allocation_unknown_files: DecimalQuantity(0),
        policy_excluded_entries: DecimalQuantity(0),
        unmeasured_entries_lower_bound: DecimalQuantity(u64::from(coverage == Coverage::Partial)),
        unmeasured_bytes: covered.then_some(DecimalQuantity(0)),
        logical_coverage: coverage,
        allocated_coverage: if covered {
            coverage
        } else {
            Coverage::Unavailable
        },
    }
}

fn snapshot(state: ScanState, scope: ScanSnapshotScope) -> ScanSnapshot {
    let epoch = ScanEpoch::new(42, 1, 0);
    let (terminal, coverage, attempts, stop_reason) = match state {
        ScanState::Validating => (false, Coverage::Unavailable, 0, None),
        ScanState::Partial => (true, Coverage::Partial, 25000, Some(StopReason::EntryLimit)),
        ScanState::Completed => (true, Coverage::CompleteWithinPolicy, 1, None),
        _ => unreachable!(),
    };
    ScanSnapshot {
        session_id: ScanSessionId::new(&epoch, 1).unwrap(),
        request_id: ScanRequestId::try_from("01234567-89ab-cdef-0123-456789abcdef".to_owned())
            .unwrap(),
        epoch,
        mode: ScanMode::Quick,
        state,
        revision: DecimalQuantity(if terminal { 2 } else { 1 }),
        started_at: DecimalQuantity(100),
        finished_at: terminal.then_some(DecimalQuantity(200)),
        worker_active: !terminal,
        stop_reason,
        failure: None,
        entry_attempts: DecimalQuantity(attempts),
        scope,
        metrics: metrics(coverage),
        coverage,
        protection: measurement_protection(),
        diagnostics: vec![],
    }
}

fn workspace_row(state: ScanState) -> WorkspaceScanResult {
    let (state, coverage) = match state {
        ScanState::Validating => (WorkspaceScanState::Pending, Coverage::Unavailable),
        ScanState::Partial => (WorkspaceScanState::Partial, Coverage::Partial),
        ScanState::Completed => (
            WorkspaceScanState::Completed,
            Coverage::CompleteWithinPolicy,
        ),
        _ => unreachable!(),
    };
    WorkspaceScanResult {
        workspace_id: WorkspaceId::try_from(1).unwrap(),
        display_name: "fixture".into(),
        selected_path: "/fixture".into(),
        state,
        metrics: (coverage != Coverage::Unavailable).then(|| metrics(coverage)),
        coverage,
        covered_by_workspace_ids: vec![],
    }
}

fn expected_metrics(state: &str) -> Value {
    let (dirs, allocated, unmeasured, allocation_coverage, unmeasured_bytes) = match state {
        "unavailable" => ("0", Value::Null, "0", "unavailable", Value::Null),
        "partial" => ("1", Value::Null, "1", "unavailable", Value::Null),
        "complete_within_policy" => ("1", json!("0"), "0", "complete_within_policy", json!("0")),
        _ => unreachable!(),
    };
    json!({"observedLogicalBytes": "0", "observedAllocatedBytes": allocated, "uniqueFiles": "0",
        "uniqueDirectories": dirs, "referencesDeduplicated": "0", "allocationMeasuredFiles": "0", "allocationUnknownFiles": "0",
        "policyExcludedEntries": "0", "unmeasuredEntriesLowerBound": unmeasured, "unmeasuredBytes": unmeasured_bytes,
        "logicalCoverage": state, "allocatedCoverage": allocation_coverage})
}

#[test]
fn runtime_workspace_and_cache_snapshots_keep_exact_legacy_wire_forms() {
    for (state, state_name, row_state, coverage, finished, revision, attempts, stop_reason) in [
        (
            ScanState::Validating,
            "validating",
            "pending",
            "unavailable",
            Value::Null,
            "1",
            "0",
            Value::Null,
        ),
        (
            ScanState::Partial,
            "partial",
            "partial",
            "partial",
            json!("200"),
            "2",
            "25000",
            json!("entry_limit"),
        ),
        (
            ScanState::Completed,
            "completed",
            "completed",
            "complete_within_policy",
            json!("200"),
            "2",
            "1",
            Value::Null,
        ),
    ] {
        let initial = state == ScanState::Validating;
        let expected_metric = expected_metrics(coverage);
        let mut expected = json!({"sessionId": "s:p42-t1-g0:1", "requestId": "01234567-89ab-cdef-0123-456789abcdef",
            "epoch": "p42-t1-g0", "mode": "quick", "state": state_name, "revision": revision, "startedAt": "100", "finishedAt": finished,
            "workerActive": initial, "stopReason": stop_reason, "failure": null, "entryAttempts": attempts,
            "workspaces": [{"workspaceId": "1", "displayName": "fixture", "selectedPath": "/fixture", "state": row_state,
                "metrics": if initial { Value::Null } else { expected_metric.clone() }, "coverage": coverage, "coveredByWorkspaceIds": []}],
            "metrics": expected_metric, "coverage": coverage, "protection": {"safetyLevel":"protected", "policyVersion":"scanner-measurement-v1", "allowedActions": [], "reclaimability":"unknown"}, "diagnostics": []});
        assert_eq!(
            serde_json::to_value(snapshot(
                state,
                ScanSnapshotScope::Workspaces(vec![workspace_row(state)]),
            ))
            .unwrap(),
            expected
        );
        let mut tools = DeveloperToolsResult::pending();
        if !initial {
            let root_id = ProviderRootId::NpmCacache;
            let cl = if state == ScanState::Partial {
                Coverage::Partial
            } else {
                Coverage::CompleteWithinPolicy
            };
            tools.update(validate_provider_observation(&ProviderObservation {
                root_id,
                outcome: ProviderOutcome::Measured,
                evidence: Some(root_id.specification().evidence),
                metrics: Some(metrics(cl)),
                coverage: cl,
                proposed_protection: SafetyLevel::Review,
                covered_by_root_ids: vec![],
            }));
        }
        let variants: Vec<_> = [
            ("npm_cacache", "npm", "package_cache", "~/.npm/_cacache/content-v2"),
            ("yarn_classic_v6", "yarn", "package_cache", "~/Library/Caches/Yarn/v6"),
            ("yarn_modern_global", "yarn", "package_cache", "~/.yarn/berry/cache"),
            ("pnpm_store_v10", "pnpm", "package_store", "~/Library/pnpm/store/v10/files"),
            ("pnpm_store_v11", "pnpm", "package_store", "~/Library/pnpm/store/v11/files"),
        ].into_iter().enumerate().map(|(i, (root, provider, artifact, location))| {
            let measured = i == 0 && !initial;
            json!({"rootId": root, "providerId": provider, "artifactKind": artifact, "category": "javascript.package_storage", "locationLabel": location,
                "outcome": if measured { "measured" } else { "not_attempted" }, "evidence": if measured { json!(["npm_index_v5"]) } else { json!([]) },
                "metrics": if measured { expected_metric.clone() } else { Value::Null }, "coverage": if measured { coverage } else { "unavailable" },
                "proposedProtection": if measured { "review" } else { "protected" }, "validatedProtection": {"safetyLevel":"protected", "policyVersion":"javascript-cache-observation-v1", "allowedActions": [], "reclaimability":"unknown"},
                "explanation": if measured { "recognized_protected_cache" } else { "not_attempted" }, "coveredByRootIds": []})
        }).collect();
        expected["developerTools"] = json!({"variants": variants});
        expected["workspaces"] = json!([]);
        assert_eq!(
            serde_json::to_value(snapshot(
                state,
                ScanSnapshotScope::JavaScriptCaches(Box::new(tools)),
            ))
            .unwrap(),
            expected
        );
    }
}

#[test]
fn runtime_snapshot_serializes_only_the_node_scope_from_first_publication() {
    let state = ScanState::Validating;
    let node = ScanSnapshotScope::NodeRuntimes(Box::new(NodeRuntimesResult::pending()));
    let snapshot = snapshot(state, node);
    assert!(snapshot.workspaces().is_empty());
    let wire = serde_json::to_value(snapshot).unwrap();
    assert!(wire.get("developerTools").is_none());
    assert!(wire.get("scope").is_none());
    assert_eq!(wire["workspaces"], json!([]));
    let managers = wire["nodeRuntimes"]["managers"].as_array().unwrap();
    assert_eq!(managers.len(), 3);
    let locations: Vec<_> = managers
        .iter()
        .flat_map(|manager| manager["locations"].as_array().unwrap())
        .collect();
    assert_eq!(
        locations
            .iter()
            .map(|row| row["layout"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "nvm_default",
            "fnm_xdg_default",
            "fnm_legacy_home",
            "fnm_apple_data",
            "volta_default"
        ]
    );
    assert!(locations
        .iter()
        .all(|row| row["outcome"] == "not_attempted"));
    assert!(managers
        .iter()
        .all(|row| row["metrics"] == Value::Null && row["versions"] == json!([])));
}
