use dev_storage_core::{providers::*, scanner::*};

pub(crate) fn proof(layout: RuntimeLayout, major: u32) -> RuntimeRootProof {
    let key = RuntimeVersionKey::new(layout, RuntimeVersion::new(major, 0, 0));
    let name = key.directory_name();
    let names = layout
        .version_parent()
        .iter()
        .copied()
        .chain([name.as_str()])
        .chain(layout.root_suffix().iter().copied())
        .chain(["bin"]);
    let object = |file_id, kind, observed_name| RuntimeObjectEvidence {
        identity: ObjectIdentity {
            volume_uuid: [1; 16],
            file_id,
            birth_seconds: 0,
            birth_nanoseconds: 0,
        },
        facts: ReadFacts {
            kind,
            in_read_scope: true,
            filesystem_supported: true,
            mount: MountFact::Same,
            cloud: CloudFact::Materialized,
            root_too_broad: false,
        },
        observed_name,
    };
    let chain: Vec<_> = names
        .enumerate()
        .map(|(i, name)| {
            object(
                3 + i as u64,
                EntryKind::Directory,
                std::ffi::OsStr::new(name),
            )
        })
        .collect();
    let timestamp = RuntimeTimestamp {
        seconds: 0,
        nanoseconds: 5,
    };
    let parent = RuntimeParentFingerprint {
        identity: chain[layout.version_parent().len() - 1].identity,
        modified_at: timestamp,
        changed_at: timestamp,
    };
    RuntimeRootProof::new(
        RuntimeVersionKey::new(layout, RuntimeVersion::new(major, 0, 0)),
        object(1, EntryKind::Directory, std::ffi::OsStr::new("home")).identity,
        &chain,
        parent,
        Some(RuntimeMarkerObservation {
            object: object(30, EntryKind::RegularFile, std::ffi::OsStr::new("node")),
            mode: Some(0o755),
        }),
    )
    .unwrap()
}
