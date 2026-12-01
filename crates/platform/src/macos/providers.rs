//! Exact account-relative recipes. Descriptors allow one checked component at
//! a time; only a verified Yarn payload directory has a discovery name stream.
use super::{
    identity::{array, ROOT_ATTRIBUTES},
    scanner::{
        account_home_path, attributes_sized, call, component, mount_info, open, open_directory_at,
        unsupported, volume, Cursor, DirectoryHandle, MountIdentity, NativeFd, ScanResult,
        EF_IS_SYNC_ROOT, SF_DATALESS,
    },
};
use dev_storage_core::{
    providers::{ProviderMarker, ProviderRootId},
    scanner::*,
};
use std::{
    ffi::{CStr, OsStr, OsString},
    os::{
        fd::{AsRawFd, RawFd},
        unix::ffi::OsStrExt,
    },
    path::{Path, PathBuf},
    sync::Mutex,
};

fn diagnostic(code: ScanDiagnosticCode) -> ScanIoError {
    ScanIoError::Diagnostic(code)
}
fn changed() -> ScanIoError {
    diagnostic(ScanDiagnosticCode::RootChanged)
}
fn no_evidence() -> ScanIoError {
    diagnostic(ScanDiagnosticCode::ProviderEvidenceMissing)
}

/// Each scanner helper calls before_native_call immediately before a syscall.
/// The first readdir of each logical attempt debits both allowances; raw dot
/// entries behind that same attempt consume additional native calls.
struct ProbeIo<'a, 'b> {
    control: &'a dyn ScanIoControl,
    budget: &'a Mutex<&'b mut DiscoveryBudget>,
    sample: Option<ProviderRootId>,
}
impl ScanIoControl for ProbeIo<'_, '_> {
    fn checkpoint(&self) -> Result<(), StopReason> {
        self.control.checkpoint()
    }
    fn before_native_call(&self) -> ScanResult<()> {
        self.checkpoint().map_err(ScanIoError::Stopped)?;
        let mut budget = self.budget.lock().unwrap_or_else(|e| e.into_inner());
        match self.sample {
            Some(id) => budget.charge_sample_call(id),
            None => budget.charge_native_call(),
        }
        .map_err(diagnostic)
    }
}

#[derive(Clone, Default)]
pub(super) struct NativeProviders {
    #[cfg(test)]
    home: Option<PathBuf>,
}

const COMMON: u32 =
    ROOT_ATTRIBUTES | libc::ATTR_CMN_NAME | libc::ATTR_CMN_FSID | libc::ATTR_CMN_FLAGS;
const EXTENDED: u32 = libc::ATTR_CMNEXT_EXT_FLAGS;
const ATTRIBUTE_CAPACITY: usize = 128 + libc::MAXPATHLEN as usize;

pub(super) struct Object {
    kind: EntryKind,
    mount: MountIdentity,
    mount_root: bool,
    cloud: CloudFact,
    file_id: u64,
    seconds: i64,
    nanos: i64,
    name: OsString,
    mode: Option<u32>,
}
impl Object {
    pub(super) fn identity(&self, volume_uuid: [u8; 16]) -> ObjectIdentity {
        ObjectIdentity {
            volume_uuid,
            file_id: self.file_id,
            birth_seconds: self.seconds,
            birth_nanoseconds: self.nanos,
        }
    }
    fn facts(&self, parent: MountIdentity, allow_mount: bool) -> ReadFacts {
        let boundary = self.mount_root || self.mount != parent;
        ReadFacts {
            kind: self.kind,
            in_read_scope: true,
            filesystem_supported: true,
            root_too_broad: false,
            mount: if boundary && !allow_mount {
                MountFact::Boundary
            } else {
                MountFact::Same
            },
            cloud: self.cloud,
        }
    }
    pub(super) fn evidence(
        &self,
        directory: &Directory,
    ) -> dev_storage_core::providers::RuntimeMarkerObservation<'_> {
        dev_storage_core::providers::RuntimeMarkerObservation {
            object: dev_storage_core::providers::RuntimeObjectEvidence {
                identity: self.identity(directory.id.volume_uuid),
                facts: self.facts(directory.mount, false),
                observed_name: &self.name,
            },
            mode: self.mode,
        }
    }
    fn require(&self, kind: EntryKind, parent: MountIdentity, allow_mount: bool) -> ScanResult<()> {
        let facts = self.facts(parent, allow_mount);
        if let ReadDecision::Skip(why) = ScanReadPolicy::evaluate(&facts) {
            return Err(diagnostic(why.into()));
        }
        if self.cloud != CloudFact::Materialized {
            return Err(diagnostic(ScanDiagnosticCode::CloudNotMaterialized));
        }
        if self.kind != kind {
            return Err(no_evidence());
        }
        Ok(())
    }
}

// Darwin packs fixed fields at 4-byte alignment. NAME is an attrreference
// relative to its own offset. Only accept a complete returned mask, bounded
// name and valid persistent identity. Directory attributes are absent on files.
// Fixed offsets after the length and returned masks: NAME 24, FSID 32, type
// 40, birth timespec 44, flags 60, file ID 64, optional directory status 72,
// then the extended flags. The runtime marker adds a 4-byte ACCESSMASK at
// offset 60 before flags. Variable name bytes follow all fixed attributes.
fn observe(
    fd: RawFd,
    at: Option<&CStr>,
    expected: Option<&OsStr>,
    permissions: bool,
    io: &dyn ScanIoControl,
) -> ScanResult<Object> {
    let common = if permissions {
        COMMON | libc::ATTR_CMN_ACCESSMASK
    } else {
        COMMON
    };
    let shift = if permissions { 4 } else { 0 };
    let bytes: [u8; ATTRIBUTE_CAPACITY] =
        attributes_sized(fd, at, common, 0, libc::ATTR_DIR_MOUNTSTATUS, EXTENDED, io)?;
    #[cfg(test)]
    let bytes = {
        let mut bytes = bytes;
        tests::patch_observation(expected, &mut bytes);
        if permissions {
            super::runtime_providers::tests::patch_marker(&mut bytes);
        }
        bytes
    };
    let u32at = |off| {
        array(&bytes, off)
            .map(u32::from_ne_bytes)
            .map_err(|_| unsupported())
    };
    let i64at = |off| {
        array(&bytes, off)
            .map(i64::from_ne_bytes)
            .map_err(|_| unsupported())
    };
    let length = u32at(0)? as usize;
    let kind = match u32at(40)? {
        1 => EntryKind::RegularFile,
        2 => EntryKind::Directory,
        5 => EntryKind::Symlink,
        _ => EntryKind::Special,
    };
    let dir = kind == EntryKind::Directory;
    let ext_offset = if dir { 76 } else { 72 } + shift;
    let fixed = ext_offset + 8;
    if length < fixed
        || length > bytes.len()
        || u32at(4)? != common
        || u32at(8)? != 0
        || u32at(12)? != if dir { libc::ATTR_DIR_MOUNTSTATUS } else { 0 }
        || u32at(16)? != 0
        || u32at(20)? != EXTENDED
    {
        return Err(unsupported());
    }
    let offset = 24usize
        .checked_add(u32at(24)? as usize)
        .ok_or_else(unsupported)?;
    let end = offset
        .checked_add(u32at(28)? as usize)
        .ok_or_else(unsupported)?;
    if offset < fixed || end > length {
        return Err(unsupported());
    }
    let actual = CStr::from_bytes_with_nul(&bytes[offset..end]).map_err(|_| unsupported())?;
    if expected.is_some_and(|n| n.as_bytes() != actual.to_bytes()) {
        return Err(changed());
    }
    let mount = MountIdentity([u32at(32)? as i32, u32at(36)? as i32]);
    let file_id = i64at(64 + shift)? as u64;
    let nanos = i64at(52)?;
    if mount.0 == [0; 2] || file_id == 0 || !(0..1_000_000_000).contains(&nanos) {
        return Err(unsupported());
    }
    let cloud = if i64at(ext_offset)? as u64 & EF_IS_SYNC_ROOT != 0 {
        CloudFact::SyncRoot
    } else if u32at(60 + shift)? & SF_DATALESS != 0 {
        CloudFact::Dataless
    } else {
        CloudFact::Materialized
    };
    Ok(Object {
        kind,
        mount,
        mount_root: dir && u32at(72 + shift)? != 0,
        cloud,
        file_id,
        seconds: i64at(44)?,
        nanos,
        name: OsStr::from_bytes(actual.to_bytes()).to_owned(),
        mode: if permissions { Some(u32at(60)?) } else { None },
    })
}

pub(super) struct Directory {
    pub(super) fd: NativeFd,
    pub(super) mount: MountIdentity,
    pub(super) id: ObjectIdentity,
    pub(super) name: OsString,
    pub(super) facts: ReadFacts,
}
impl Directory {
    fn from_fd(
        fd: NativeFd,
        name: Option<&OsStr>,
        parent: Option<&Directory>,
        allow_mount: bool,
        io: &dyn ScanIoControl,
    ) -> ScanResult<Self> {
        let obj = observe(fd.as_raw_fd(), None, name, false, io)?;
        obj.require(
            EntryKind::Directory,
            parent.map_or(obj.mount, |p| p.mount),
            allow_mount,
        )?;
        let uuid = match parent {
            Some(p) if p.mount == obj.mount && !obj.mount_root => p.id.volume_uuid,
            _ => {
                // A newly encountered filesystem must be local and advertise a
                // persistent volume identity before looking up its first child.
                if mount_info(fd.as_raw_fd(), io)? != obj.mount {
                    return Err(unsupported());
                }
                volume(fd.as_raw_fd(), io)?
            }
        };
        Ok(Self {
            fd,
            mount: obj.mount,
            id: obj.identity(uuid),
            facts: obj.facts(parent.map_or(obj.mount, |p| p.mount), allow_mount),
            name: obj.name,
        })
    }
    pub(super) fn child(
        &self,
        name: &OsStr,
        allow_mount: bool,
        io: &dyn ScanIoControl,
    ) -> ScanResult<Self> {
        let fd = open_directory_at(self.fd.as_raw_fd(), &component(name)?, libc::O_EVTONLY, io)?;
        Self::from_fd(fd, Some(name), Some(self), allow_mount, io)
    }
    fn marker(&self, name: &OsStr, kind: EntryKind, io: &ProbeIo) -> ScanResult<ObjectIdentity> {
        let obj = observe(
            self.fd.as_raw_fd(),
            Some(&component(name)?),
            Some(name),
            false,
            io,
        )?;
        obj.require(kind, self.mount, false)?;
        Ok(obj.identity(self.id.volume_uuid))
    }
    pub(super) fn checked_readable(
        fd: NativeFd,
        prior: &Directory,
        io: &dyn ScanIoControl,
    ) -> ScanResult<NativeFd> {
        let dir = Self::from_fd(fd, Some(&prior.name), Some(prior), false, io)?;
        if dir.id != prior.id {
            return Err(diagnostic(ScanDiagnosticCode::RuntimeParentChanged));
        }
        Ok(dir.fd)
    }
    pub(super) fn runtime_marker(&self, io: &dyn ScanIoControl) -> ScanResult<Object> {
        let marker = observe(
            self.fd.as_raw_fd(),
            Some(c"node"),
            Some(OsStr::new("node")),
            true,
            io,
        )?;
        marker.require(EntryKind::RegularFile, self.mount, false)?;
        Ok(marker)
    }
    pub(super) fn readable(&self, io: &dyn ScanIoControl) -> ScanResult<NativeFd> {
        open_directory_at(self.fd.as_raw_fd(), c".", libc::O_RDONLY, io)
    }
}

type Witness = Vec<(OsString, ObjectIdentity)>;

fn yarn_witness(
    root: &Directory,
    id: ProviderRootId,
    name: &OsStr,
    expected: Option<ObjectIdentity>,
    io: &ProbeIo,
) -> ScanResult<Witness> {
    let classic = id == ProviderRootId::YarnClassicV6;
    let kind = if classic {
        EntryKind::Directory
    } else {
        EntryKind::RegularFile
    };
    let first = root.marker(name, kind, io)?;
    if expected.is_some_and(|prior| prior != first) {
        return Err(changed());
    }
    let mut witness = vec![(name.to_owned(), first)];
    if classic {
        let package = root.child(name, false, io)?;
        if package.id != first {
            return Err(changed());
        }
        let modules = OsStr::new("node_modules");
        witness.push((
            modules.to_owned(),
            package.marker(modules, EntryKind::Directory, io)?,
        ));
    }
    Ok(witness)
}

fn missing_evidence(error: &ScanIoError) -> bool {
    matches!(
        error,
        ScanIoError::Diagnostic(
            ScanDiagnosticCode::EntryMissing | ScanDiagnosticCode::ProviderEvidenceMissing
        )
    )
}

fn sample(root: &Directory, id: ProviderRootId, io: &ProbeIo) -> ScanResult<Witness> {
    let fd = root.readable(io)?;
    let mut stream = DirectoryHandle::new(fd, io)?;
    let sampled = ProbeIo {
        control: io.control,
        budget: io.budget,
        sample: Some(id),
    };
    let mut first_exclusion = None;
    while let Some(name) = stream.next_name(&sampled, io)? {
        if !provider_candidate_name(id, &name) {
            continue;
        }
        match yarn_witness(root, id, &name, None, io) {
            Err(e) if missing_evidence(&e) => continue,
            Err(ScanIoError::Diagnostic(
                code @ (ScanDiagnosticCode::SymlinkExcluded
                | ScanDiagnosticCode::SpecialExcluded
                | ScanDiagnosticCode::MountExcluded
                // observe rejects incomplete attributes before deriving SyncRoot.
                | ScanDiagnosticCode::CloudScopeUnsupported
                | ScanDiagnosticCode::CloudNotMaterialized),
            )) => {
                // A known policy exclusion disqualifies this candidate only.
                first_exclusion.get_or_insert(code);
            }
            result => return result,
        }
    }
    Err(first_exclusion.map_or_else(no_evidence, diagnostic))
}

fn credentials(real: libc::uid_t, effective: libc::uid_t) -> ScanResult<()> {
    if real == 0 || real != effective {
        return Err(diagnostic(ScanDiagnosticCode::RootDenied));
    }
    Ok(())
}
impl NativeProviders {
    #[cfg(test)]
    pub(super) fn fixture(path: PathBuf) -> Self {
        Self { home: Some(path) }
    }
    fn home_path(
        &self,
        _meter_fixture_account: bool,
        io: &dyn ScanIoControl,
    ) -> ScanResult<PathBuf> {
        // SAFETY: credential accessors have no pointer arguments.
        let real = call(io, || Ok(unsafe { libc::getuid() }))?;
        let effective = call(io, || Ok(unsafe { libc::geteuid() }))?;
        credentials(real, effective)?;
        #[cfg(test)]
        if let Some(path) = &self.home {
            if _meter_fixture_account {
                // Exercise the actual account syscall; only the fixture path is opened.
                let _ = account_home_path(real, io)?;
            }
            return Ok(path.clone());
        }
        account_home_path(real, io)
    }
    pub(super) fn home(
        &self,
        max_components: Option<usize>,
        io: &dyn ScanIoControl,
    ) -> ScanResult<Directory> {
        let path = self.home_path(max_components.is_some(), io)?;
        let bytes = path
            .as_os_str()
            .as_bytes()
            .strip_prefix(b"/")
            .ok_or_else(unsupported)?;
        if bytes.is_empty() {
            return Err(diagnostic(ScanDiagnosticCode::RootTooBroad));
        }
        // Do not let Path::components silently normalize "." or repeated "/".
        if max_components.is_some_and(|limit| bytes.split(|b| *b == b'/').count() > limit) {
            return Err(unsupported());
        }
        let mut names = bytes.split(|b| *b == b'/').peekable();
        let fd = open(
            Path::new("/"),
            libc::O_EVTONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW,
            io,
        )?;
        let mut dir = Directory::from_fd(fd, None, None, true, io)?;
        while let Some(raw) = names.next() {
            dir = dir.child(OsStr::from_bytes(raw), names.peek().is_some(), io)?;
        }
        Ok(dir)
    }

    fn recipe(
        &self,
        id: ProviderRootId,
        prior: Option<&ProviderRootProof>,
        io: &ProbeIo,
    ) -> ScanResult<(Directory, ProviderRootProof)> {
        let mut parent = self.home(None, io).map_err(|e| match e {
            ScanIoError::Diagnostic(
                ScanDiagnosticCode::EntryMissing | ScanDiagnosticCode::RootMissing,
            ) => changed(),
            other => other,
        })?;
        let home = parent.id;
        if prior.is_some_and(|p| p.home != home) {
            return Err(changed());
        }
        let spec = id.specification();
        let mut components = Vec::with_capacity(spec.components.len());
        for (index, name) in spec.components.iter().enumerate() {
            let dir = parent.child(OsStr::new(name), false, io)?;
            components.push(dir.id);
            if prior.is_some_and(|p| p.components()[index] != dir.id) {
                return Err(changed());
            }
            if index + 1 < spec.components.len() {
                parent = dir;
                continue;
            }
            let witness = match spec.marker {
                ProviderMarker::SiblingDirectory(name)
                | ProviderMarker::SiblingMaterializedFile(name) => {
                    let kind = if matches!(spec.marker, ProviderMarker::SiblingDirectory(_)) {
                        EntryKind::Directory
                    } else {
                        EntryKind::RegularFile
                    };
                    let identity = parent.marker(OsStr::new(name), kind, io).map_err(|e| {
                        if missing_evidence(&e) {
                            no_evidence()
                        } else {
                            e
                        }
                    })?;
                    vec![(name.into(), identity)]
                }
                ProviderMarker::YarnClassicPackage | ProviderMarker::YarnModernArchive => {
                    drop(parent);
                    match prior {
                        Some(p) => {
                            yarn_witness(&dir, id, &p.witness()[0].0, Some(p.witness()[0].1), io)?
                        }
                        None => sample(&dir, id, io)?,
                    }
                }
            };
            if prior.is_some_and(|p| p.witness() != witness) {
                return Err(changed());
            }
            let proof =
                ProviderRootProof::new(id, home, components, witness).ok_or_else(unsupported)?;
            return Ok((dir, proof));
        }
        Err(unsupported())
    }
}

impl ProviderDiscovery for NativeProviders {
    fn probe(
        &self,
        root: ProviderRootId,
        control: &ScanControl,
        budget: &mut DiscoveryBudget,
    ) -> Result<ProviderProbe, StopReason> {
        let io = ProbeIo {
            control,
            budget: &Mutex::new(budget),
            sample: None,
        };
        use ScanDiagnosticCode as C;
        Ok(match self.recipe(root, None, &io) {
            Ok((_, proof)) => ProviderProbe::Verified(proof),
            Err(ScanIoError::Diagnostic(C::EntryMissing)) => ProviderProbe::Missing,
            Err(ScanIoError::Diagnostic(code @ C::ProviderEvidenceMissing)) => {
                ProviderProbe::Unverified(code)
            }
            Err(ScanIoError::Diagnostic(code)) => ProviderProbe::Unavailable(code),
            Err(ScanIoError::Stopped(StopReason::DescriptorLimit)) => {
                ProviderProbe::Unavailable(C::DescriptorLimit)
            }
            Err(ScanIoError::Stopped(reason)) => return Err(reason),
        })
    }
}

impl ScanFilesystem for NativeProviders {
    fn anchor_root(
        &self,
        root: &ScanRoot,
        budget: Option<&mut DiscoveryBudget>,
        control: &dyn ScanIoControl,
    ) -> ScanResult<Box<dyn ScanDirectory>> {
        let ScanRoot::Provider(proof) = root else {
            return Err(unsupported());
        };
        let io = ProbeIo {
            control,
            budget: &Mutex::new(budget.ok_or_else(unsupported)?),
            sample: None,
        };
        let anchor = || {
            let (dir, _) = self.recipe(proof.id(), Some(proof), &io).map_err(|e| {
                if missing_evidence(&e) {
                    changed()
                } else {
                    e
                }
            })?;
            let cursor = Cursor::new(dir.readable(&io)?, dir.id, dir.mount, &io)?;
            Ok(Box::new(cursor) as Box<dyn ScanDirectory>)
        };
        anchor().map_err(|e| match e {
            ScanIoError::Stopped(StopReason::DescriptorLimit) => {
                diagnostic(ScanDiagnosticCode::DescriptorLimit)
            }
            other => other,
        })
    }
}

#[cfg(test)]
#[path = "providers/tests.rs"]
mod tests;
