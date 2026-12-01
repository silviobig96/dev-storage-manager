use super::MeasurementProtection;
use super::SafetyLevel;
use crate::providers::{
    catalog, validate_provider_observation, NodeRuntimesResult, ProviderMarker,
    ProviderObservation, ProviderOutcome, ProviderResult, ProviderRootId, ProviderScanGroup,
    RuntimeLayout, RuntimeManager, RuntimeRootProof, RuntimeVersion, RuntimeVersionKey,
};
use crate::workspaces::{StoredWorkspace, WorkspaceId};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::ffi::{OsStr, OsString};

/// Fixed native identity, never a path or transport token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ObjectIdentity {
    pub volume_uuid: [u8; 16],
    pub file_id: u64,
    pub birth_seconds: i64,
    pub birth_nanoseconds: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ScanRootKey {
    Workspace(WorkspaceId),
    Provider(ProviderRootId),
    Runtime(RuntimeVersionKey),
}

#[derive(Debug, Clone)]
pub enum ScanRoot {
    Workspace(StoredWorkspace),
    Provider(ProviderRootProof),
    Runtime(RuntimeRootProof),
}

impl ScanRoot {
    pub fn key(&self) -> ScanRootKey {
        match self {
            Self::Workspace(root) => ScanRootKey::Workspace(root.id),
            Self::Provider(proof) => ScanRootKey::Provider(proof.id),
            Self::Runtime(proof) => ScanRootKey::Runtime(proof.key()),
        }
    }
}

/// Native-only metadata. The recipe fixes both the path depth and witness shape.
#[derive(Debug, Clone)]
pub struct ProviderRootProof {
    id: ProviderRootId,
    pub home: ObjectIdentity,
    components: Box<[ObjectIdentity]>,
    witness: Box<[(OsString, ObjectIdentity)]>,
}

impl ProviderRootProof {
    pub fn new(
        id: ProviderRootId,
        home: ObjectIdentity,
        components: Vec<ObjectIdentity>,
        witness: Vec<(OsString, ObjectIdentity)>,
    ) -> Option<Self> {
        let spec = id.specification();
        if components.len() != spec.components.len()
            || witness.iter().any(|(name, _)| {
                let bytes = name.as_encoded_bytes();
                bytes.is_empty() || bytes.len() > 255 || bytes.contains(&b'/') || bytes.contains(&0)
            })
        {
            return None;
        }
        match (spec.marker, witness.as_slice()) {
            (
                ProviderMarker::SiblingDirectory(name)
                | ProviderMarker::SiblingMaterializedFile(name),
                [(actual, _)],
            ) if actual == name => {}
            (ProviderMarker::YarnClassicPackage, [(package, _), (modules, _)])
                if yarn_classic_name(package) && modules == "node_modules" => {}
            (ProviderMarker::YarnModernArchive, [(archive, _)]) if yarn_modern_name(archive) => {}
            _ => return None,
        }
        Some(Self {
            id,
            home,
            components: components.into(),
            witness: witness.into(),
        })
    }
    pub fn id(&self) -> ProviderRootId {
        self.id
    }
    pub fn components(&self) -> &[ObjectIdentity] {
        &self.components
    }
    pub fn root_identity(&self) -> ObjectIdentity {
        *self.components.last().expect("nonempty catalog recipe")
    }
    pub fn witness(&self) -> &[(OsString, ObjectIdentity)] {
        &self.witness
    }
}

fn yarn_classic_name(name: &OsStr) -> bool {
    name.as_encoded_bytes()
        .strip_prefix(b"npm-")
        .is_some_and(|suffix| !suffix.is_empty())
}

fn yarn_modern_name(name: &OsStr) -> bool {
    let Some(stem) = name.as_encoded_bytes().strip_suffix(b".zip") else {
        return false;
    };
    let Some(dash) = stem.iter().rposition(|byte| *byte == b'-') else {
        return false;
    };
    if dash == 0 {
        return false;
    }
    let suffix = &stem[dash + 1..];
    if suffix.len() == 10 && suffix.iter().all(u8::is_ascii_hexdigit) {
        return true;
    }
    let digits = |value: &[u8]| !value.is_empty() && value.iter().all(u8::is_ascii_digit);
    match suffix.iter().position(|byte| *byte == b'c') {
        Some(c) => digits(&suffix[..c]) && digits(&suffix[c + 1..]),
        None => digits(suffix),
    }
}

/// Raw names can be rejected before acquiring candidate metadata.
pub fn provider_candidate_name(id: ProviderRootId, name: &OsStr) -> bool {
    match id {
        ProviderRootId::YarnClassicV6 => yarn_classic_name(name),
        ProviderRootId::YarnModernGlobal => yarn_modern_name(name),
        _ => true,
    }
}

/// First-level admission is shared by sampled discovery and traversal.
pub fn provider_entry_decision(
    id: ProviderRootId,
    name: &OsStr,
    facts: &super::ReadFacts,
) -> Option<super::ReadDecision> {
    use super::{CloudFact, EntryKind, ReadDecision, ReadSkipReason, ScanReadPolicy};
    match id {
        ProviderRootId::YarnClassicV6
            if !provider_candidate_name(id, name) || facts.kind != EntryKind::Directory =>
        {
            return None
        }
        ProviderRootId::YarnModernGlobal
            if !provider_candidate_name(id, name) || facts.kind != EntryKind::RegularFile =>
        {
            return None
        }
        _ => {}
    }
    let decision = ScanReadPolicy::evaluate(facts);
    if id == ProviderRootId::YarnModernGlobal
        && decision == ReadDecision::MeasureMetadata
        && facts.cloud == CloudFact::Dataless
    {
        Some(ReadDecision::Skip(ReadSkipReason::CloudNotMaterialized))
    } else {
        Some(decision)
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum BudgetProfile {
    #[default]
    Cache,
    RuntimeDiscovery,
    RuntimeRevalidation,
}

/// A phase shares one fixed profile across all selected locations and roots.
#[derive(Debug, Default)]
pub struct DiscoveryBudget {
    profile: BudgetProfile,
    native_calls: u16,
    candidate_attempts: u8,
    cursor_attempts: [u8; 5],
}
impl DiscoveryBudget {
    pub fn runtime_discovery() -> Self {
        Self {
            profile: BudgetProfile::RuntimeDiscovery,
            ..Self::default()
        }
    }
    pub fn runtime_revalidation() -> Self {
        Self {
            profile: BudgetProfile::RuntimeRevalidation,
            ..Self::default()
        }
    }
    pub fn native_calls_exhausted(&self) -> bool {
        self.native_calls
            >= match self.profile {
                BudgetProfile::Cache => 192,
                BudgetProfile::RuntimeDiscovery => 1_536,
                BudgetProfile::RuntimeRevalidation => 2_048,
            }
    }
    pub fn charge_native_call(&mut self) -> Result<(), ScanDiagnosticCode> {
        if self.native_calls_exhausted() {
            return Err(ScanDiagnosticCode::ProviderProbeLimit);
        }
        self.native_calls += 1;
        Ok(())
    }
    pub fn charge_cursor_attempt(
        &mut self,
        root: ProviderRootId,
    ) -> Result<(), ScanDiagnosticCode> {
        let used = &mut self.cursor_attempts[root as usize];
        if self.profile != BudgetProfile::Cache || *used >= 32 {
            return Err(ScanDiagnosticCode::ProviderSampleLimit);
        }
        *used += 1;
        Ok(())
    }
    /// Charge both counters atomically before the first raw read of a sample attempt.
    pub fn charge_sample_call(&mut self, root: ProviderRootId) -> Result<(), ScanDiagnosticCode> {
        if self.native_calls_exhausted() {
            return Err(ScanDiagnosticCode::ProviderProbeLimit);
        }
        self.charge_cursor_attempt(root)?;
        self.charge_native_call()
    }
    /// Charge one logical name attempt and its first native read together. Further
    /// raw reads for dot entries use only the native call counter.
    pub fn charge_runtime_name_call(
        &mut self,
        layout: RuntimeLayout,
    ) -> Result<(), ScanDiagnosticCode> {
        if self.native_calls_exhausted() {
            return Err(ScanDiagnosticCode::ProviderProbeLimit);
        }
        let used = &mut self.cursor_attempts[layout as usize];
        if self.profile != BudgetProfile::RuntimeDiscovery || *used >= 64 {
            return Err(ScanDiagnosticCode::RuntimeNameLimit);
        }
        *used += 1;
        self.native_calls += 1;
        Ok(())
    }
    pub fn charge_runtime_candidate(&mut self) -> Result<(), ScanDiagnosticCode> {
        if self.native_calls_exhausted() {
            return Err(ScanDiagnosticCode::ProviderProbeLimit);
        }
        if self.profile != BudgetProfile::RuntimeDiscovery || self.candidate_attempts >= 64 {
            return Err(ScanDiagnosticCode::RuntimeCandidateLimit);
        }
        self.candidate_attempts += 1;
        Ok(())
    }
    pub fn runtime_candidate_attempts(&self) -> u8 {
        self.candidate_attempts
    }
    pub fn cursor_attempts(&self) -> u64 {
        self.cursor_attempts
            .iter()
            .map(|&count| u64::from(count))
            .sum()
    }
    pub fn native_calls(&self) -> u16 {
        self.native_calls
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanEntry {
    pub name: std::ffi::OsString,
    pub identity: Option<ObjectIdentity>,
    pub facts: super::ReadFacts,
    pub logical_bytes: Option<u64>,
    pub allocated_bytes: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanIoError {
    Diagnostic(ScanDiagnosticCode),
    Stopped(StopReason),
}

#[derive(Debug)]
pub enum ProviderProbe {
    Missing,
    Unverified(ScanDiagnosticCode),
    Unavailable(ScanDiagnosticCode),
    Verified(ProviderRootProof),
}

pub trait ProviderDiscovery: Send + Sync {
    fn probe(
        &self,
        root: ProviderRootId,
        control: &super::ScanControl,
        budget: &mut DiscoveryBudget,
    ) -> Result<ProviderProbe, StopReason>;
}

pub trait ScanIoControl: Send + Sync {
    /// Last checkpoint before a native acquisition, including a failed call.
    fn before_native_call(&self) -> Result<(), ScanIoError> {
        self.checkpoint().map_err(ScanIoError::Stopped)
    }
    fn checkpoint(&self) -> Result<(), StopReason>;
}

/// Discovery and anchor validation for one fixed runtime catalog.
pub trait RuntimeDiscovery: ScanFilesystem {
    fn discover(
        &self,
        control: &super::ScanControl,
        budget: &mut DiscoveryBudget,
        diagnostics: &mut super::ScanDiagnostics,
    ) -> RuntimeDiscoveryReport;
}

pub struct RuntimeDiscoveryLocation {
    pub outcome: crate::providers::RuntimeLocationOutcome,
    pub counts: crate::providers::RuntimeLocationCounts,
}

pub struct RuntimeDiscoveryReport {
    pub locations: [RuntimeDiscoveryLocation; 5],
    pub proofs: Vec<RuntimeRootProof>,
    pub stop_reason: Option<StopReason>,
}

/// Metadata-only platform boundary; names never leave Rust. Root acquisition
/// uses at most three simultaneous descriptors and returns one supported,
/// authorized directory cursor. The engine closes prior roots before anchoring.
pub trait ScanFilesystem: Send + Sync {
    fn anchor_root(
        &self,
        root: &ScanRoot,
        revalidation: Option<&mut DiscoveryBudget>,
        control: &dyn ScanIoControl,
    ) -> Result<Box<dyn ScanDirectory>, ScanIoError>;
}

/// One owned directory descriptor per frame. The caller retains the parent and
/// verifies its link before continuing a child; cursors never duplicate parents.
pub trait ScanDirectory: Send {
    fn identity(&self) -> ObjectIdentity;
    fn next_entry(&mut self, control: &dyn ScanIoControl)
        -> Result<Option<ScanEntry>, ScanIoError>;
    fn open_child(
        &mut self,
        entry: &ScanEntry,
        control: &dyn ScanIoControl,
    ) -> Result<Box<dyn ScanDirectory>, ScanIoError>;
    fn verify_link(
        &self,
        entry: &ScanEntry,
        child: &ObjectIdentity,
        control: &dyn ScanIoControl,
    ) -> Result<(), ScanIoError>;
    fn finish(&mut self, control: &dyn ScanIoControl) -> Result<(), ScanIoError>;
}

fn canonical_decimal(value: &str) -> bool {
    !value.is_empty()
        && (value.len() == 1 || !value.starts_with('0'))
        && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn valid_epoch(value: &str) -> bool {
    let Some((pid, rest)) = value.strip_prefix('p').and_then(|v| v.split_once("-t")) else {
        return false;
    };
    let Some((time, generation)) = rest.split_once("-g") else {
        return false;
    };
    canonical_decimal(pid)
        && pid.parse::<u32>().is_ok()
        && canonical_decimal(time)
        && time.parse::<u128>().is_ok()
        && canonical_decimal(generation)
        && generation.parse::<u64>().is_ok()
}

fn valid_session_id(value: &str) -> bool {
    let Some((epoch, counter)) = value.strip_prefix("s:").and_then(|v| v.split_once(':')) else {
        return false;
    };
    valid_epoch(epoch) && canonical_decimal(counter) && counter.parse::<u64>().is_ok_and(|v| v > 0)
}

fn valid_request_id(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)
            }
        })
}

macro_rules! opaque_token {
    ($name:ident, $validate:ident) => {
        #[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = &'static str;
            fn try_from(value: String) -> Result<Self, Self::Error> {
                if $validate(&value) {
                    Ok(Self(value))
                } else {
                    Err(concat!("Invalid ", stringify!($name), "."))
                }
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                Self::try_from(String::deserialize(deserializer)?).map_err(serde::de::Error::custom)
            }
        }
    };
}

opaque_token!(ScanEpoch, valid_epoch);
opaque_token!(ScanSessionId, valid_session_id);
opaque_token!(ScanRequestId, valid_request_id);

impl ScanEpoch {
    /// UTC startup nanoseconds come from the application clock, never a fallback.
    pub fn new(process_id: u32, startup_nanos: u128, generation: u64) -> Self {
        Self(format!("p{process_id}-t{startup_nanos}-g{generation}"))
    }
}

impl ScanSessionId {
    pub fn new(epoch: &ScanEpoch, counter: u64) -> Result<Self, &'static str> {
        if counter == 0 {
            return Err("Scan session counters must be positive.");
        }
        Ok(Self(format!("s:{}:{counter}", epoch.as_str())))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScanRequest {
    pub request_id: ScanRequestId,
    pub expected_epoch: ScanEpoch,
    pub workspace_ids: Vec<WorkspaceId>,
    pub mode: ScanMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeveloperToolsScanRequest {
    pub request_id: ScanRequestId,
    pub expected_epoch: ScanEpoch,
    pub mode: ScanMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderScanRequest {
    pub request_id: ScanRequestId,
    pub expected_epoch: ScanEpoch,
    pub mode: ScanMode,
    pub group: ProviderScanGroup,
}

impl<'de> Deserialize<'de> for ProviderScanRequest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::{
            value::{MapAccessDeserializer, StringDeserializer},
            MapAccess, Visitor,
        };
        use std::fmt;

        fn mode_string<'de, D: Deserializer<'de>>(deserializer: D) -> Result<ScanMode, D::Error> {
            let mode = String::deserialize(deserializer)?;
            ScanMode::deserialize(StringDeserializer::new(mode))
        }

        #[derive(Deserialize)]
        #[serde(
            remote = "ProviderScanRequest",
            rename_all = "camelCase",
            deny_unknown_fields
        )]
        struct RequestFields {
            request_id: ScanRequestId,
            expected_epoch: ScanEpoch,
            #[serde(deserialize_with = "mode_string")]
            mode: ScanMode,
            group: ProviderScanGroup,
        }

        struct RequestObject;
        impl<'de> Visitor<'de> for RequestObject {
            type Value = ProviderScanRequest;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a provider scan request object")
            }

            fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
                RequestFields::deserialize(MapAccessDeserializer::new(map))
            }
        }

        // Derived struct deserialization also accepts positional sequences.
        deserializer.deserialize_map(RequestObject)
    }
}

/// Each slot belongs to its catalog variant, even before any probes finish.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeveloperToolsResult {
    variants: [ProviderResult; 5],
}

impl DeveloperToolsResult {
    pub fn pending() -> Self {
        Self {
            variants: std::array::from_fn(|index| {
                validate_provider_observation(&ProviderObservation {
                    root_id: catalog()[index].root_id,
                    outcome: ProviderOutcome::NotAttempted,
                    evidence: None,
                    metrics: None,
                    coverage: Coverage::Unavailable,
                    proposed_protection: SafetyLevel::Protected,
                    covered_by_root_ids: vec![],
                })
            }),
        }
    }

    pub fn update(&mut self, row: ProviderResult) {
        let index = row.root_id() as usize;
        self.variants[index] = row;
    }

    pub fn variants(&self) -> &[ProviderResult; 5] {
        &self.variants
    }

    /// A stopped measurement retains observed facts with incomplete coverage.
    pub fn mark_incomplete(&mut self) {
        for row in &mut self.variants {
            let Some(mut metrics) = row.metrics().cloned() else {
                continue;
            };
            metrics.logical_coverage = Coverage::Partial;
            metrics.unmeasured_bytes = None;
            if metrics.allocation_measured_files.0 == 0 {
                metrics.allocated_coverage = Coverage::Unavailable;
                metrics.observed_allocated_bytes = None;
            } else {
                metrics.allocated_coverage = Coverage::Partial;
            }
            *row = validate_provider_observation(&ProviderObservation {
                root_id: row.root_id(),
                outcome: row.outcome(),
                evidence: row.evidence().first().copied(),
                metrics: Some(metrics),
                coverage: Coverage::Partial,
                proposed_protection: row.proposed_protection(),
                covered_by_root_ids: row.covered_by_root_ids().to_vec(),
            });
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanStatus {
    pub epoch: ScanEpoch,
    pub session: Option<ScanSnapshot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Coverage {
    CompleteWithinPolicy,
    Partial,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanMetrics {
    pub observed_logical_bytes: DecimalQuantity,
    pub observed_allocated_bytes: Option<DecimalQuantity>,
    pub unique_files: DecimalQuantity,
    pub unique_directories: DecimalQuantity,
    pub references_deduplicated: DecimalQuantity,
    pub allocation_measured_files: DecimalQuantity,
    pub allocation_unknown_files: DecimalQuantity,
    pub policy_excluded_entries: DecimalQuantity,
    pub unmeasured_entries_lower_bound: DecimalQuantity,
    pub unmeasured_bytes: Option<DecimalQuantity>,
    pub logical_coverage: Coverage,
    pub allocated_coverage: Coverage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceScanState {
    Pending,
    Validating,
    Running,
    Completed,
    Partial,
    Unavailable,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceScanResult {
    pub workspace_id: WorkspaceId,
    pub display_name: String,
    pub selected_path: String,
    pub state: WorkspaceScanState,
    pub metrics: Option<ScanMetrics>,
    pub coverage: Coverage,
    pub covered_by_workspace_ids: Vec<WorkspaceId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanSnapshotScope {
    Workspaces(Vec<WorkspaceScanResult>),
    JavaScriptCaches(Box<DeveloperToolsResult>),
    NodeRuntimes(Box<NodeRuntimesResult>),
}

/// A retained snapshot owns its rows in a single scope.
///
/// ```compile_fail
/// use dev_storage_core::scanner::{ScanSnapshot, WorkspaceScanResult};
/// fn attach_workspace_rows(snapshot: ScanSnapshot, workspaces: Vec<WorkspaceScanResult>) -> ScanSnapshot {
///     ScanSnapshot { workspaces, ..snapshot }
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanSnapshot {
    pub session_id: ScanSessionId,
    pub request_id: ScanRequestId,
    pub epoch: ScanEpoch,
    pub mode: ScanMode,
    pub state: ScanState,
    pub revision: DecimalQuantity,
    /// UTC Unix milliseconds.
    pub started_at: DecimalQuantity,
    /// UTC Unix milliseconds; absent until the native worker has stopped.
    pub finished_at: Option<DecimalQuantity>,
    pub worker_active: bool,
    pub stop_reason: Option<StopReason>,
    pub failure: Option<ScanFailure>,
    /// Issued cursor next_entry calls, including EOF/failure; not measured objects.
    pub entry_attempts: DecimalQuantity,
    pub scope: ScanSnapshotScope,
    pub metrics: ScanMetrics,
    pub coverage: Coverage,
    pub protection: MeasurementProtection,
    pub diagnostics: Vec<ScanDiagnostic>,
}

impl ScanSnapshot {
    pub fn workspaces(&self) -> &[WorkspaceScanResult] {
        match &self.scope {
            ScanSnapshotScope::Workspaces(rows) => rows,
            _ => &[],
        }
    }

    pub fn developer_tools(&self) -> Option<&DeveloperToolsResult> {
        match &self.scope {
            ScanSnapshotScope::JavaScriptCaches(result) => Some(result),
            _ => None,
        }
    }

    pub fn node_runtimes(&self) -> Option<&NodeRuntimesResult> {
        match &self.scope {
            ScanSnapshotScope::NodeRuntimes(result) => Some(result),
            _ => None,
        }
    }
}

impl Serialize for ScanSnapshot {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let provider_scope = !matches!(self.scope, ScanSnapshotScope::Workspaces(_));
        let mut value =
            serializer.serialize_struct("ScanSnapshot", 17 + usize::from(provider_scope))?;
        value.serialize_field("sessionId", &self.session_id)?;
        value.serialize_field("requestId", &self.request_id)?;
        value.serialize_field("epoch", &self.epoch)?;
        value.serialize_field("mode", &self.mode)?;
        value.serialize_field("state", &self.state)?;
        value.serialize_field("revision", &self.revision)?;
        value.serialize_field("startedAt", &self.started_at)?;
        value.serialize_field("finishedAt", &self.finished_at)?;
        value.serialize_field("workerActive", &self.worker_active)?;
        value.serialize_field("stopReason", &self.stop_reason)?;
        value.serialize_field("failure", &self.failure)?;
        value.serialize_field("entryAttempts", &self.entry_attempts)?;
        value.serialize_field("workspaces", self.workspaces())?;
        match &self.scope {
            ScanSnapshotScope::Workspaces(_) => {}
            ScanSnapshotScope::JavaScriptCaches(result) => {
                value.serialize_field("developerTools", result)?
            }
            ScanSnapshotScope::NodeRuntimes(result) => {
                value.serialize_field("nodeRuntimes", result)?
            }
        }
        value.serialize_field("metrics", &self.metrics)?;
        value.serialize_field("coverage", &self.coverage)?;
        value.serialize_field("protection", &self.protection)?;
        value.serialize_field("diagnostics", &self.diagnostics)?;
        value.end()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticSeverity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanDiagnosticCode {
    RuntimeNameLimit,
    RuntimeCandidateLimit,
    RuntimeParentChanged,
    ProviderEvidenceMissing,
    ProviderEntryExcluded,
    ProviderProbeLimit,
    ProviderSampleLimit,
    RootMissing,
    RootDenied,
    RootChanged,
    RootTooBroad,
    UnsupportedFilesystem,
    ChangedDuringScan,
    EntryMissing,
    EntryDenied,
    SymlinkExcluded,
    MountExcluded,
    SpecialExcluded,
    CloudNotMaterialized,
    CloudScopeUnsupported,
    OutsideReadScope,
    UnrepresentableName,
    AllocationUnknown,
    DepthLimit,
    EntryLimit,
    IdentityLimit,
    DescriptorLimit,
    TimeBudget,
    DiagnosticLimit,
    ResultLimit,
    QuantityOverflow,
    Cancelled,
}

impl ScanDiagnosticCode {
    pub const fn message(self) -> &'static str {
        match self {
            Self::RuntimeNameLimit => "The runtime location name limit was reached.",
            Self::RuntimeCandidateLimit => {
                "A Node runtime discovery limit left some candidates unchecked."
            }
            Self::RuntimeParentChanged => {
                "The runtime version location changed after it was listed."
            }
            Self::ProviderEvidenceMissing => "The required cache layout evidence was absent.",
            Self::ProviderEntryExcluded => "An entry is outside this cache layout.",
            Self::ProviderProbeLimit => "The provider metadata call limit was reached.",
            Self::ProviderSampleLimit => "The provider marker sample limit was reached.",
            Self::RootMissing => "The workspace folder could not be found.",
            Self::RootDenied => "Access to the workspace folder was denied.",
            Self::RootChanged => "The workspace folder changed since it was selected.",
            Self::RootTooBroad => "Choose a narrower workspace folder to scan.",
            Self::UnsupportedFilesystem => {
                "This filesystem's metadata capabilities are unsupported."
            }
            Self::ChangedDuringScan => "An entry changed during the scan.",
            Self::EntryMissing => "An entry disappeared during the scan.",
            Self::EntryDenied => "Access to an entry was denied.",
            Self::SymlinkExcluded => "Symbolic links are excluded by scan policy.",
            Self::MountExcluded => "Mount crossings are excluded by scan policy.",
            Self::SpecialExcluded => "Special filesystem entries are excluded by scan policy.",
            Self::CloudNotMaterialized => "A cloud folder is not materialized locally.",
            Self::CloudScopeUnsupported => "Cloud metadata scope is unsupported.",
            Self::OutsideReadScope => "An entry is outside the authorized read scope.",
            Self::UnrepresentableName => "An entry name cannot be represented in the interface.",
            Self::AllocationUnknown => "Allocated space is unavailable for an observed file.",
            Self::DepthLimit => "The scan depth limit was reached.",
            Self::EntryLimit => "The scan entry limit was reached.",
            Self::IdentityLimit => "The scan identity limit was reached.",
            Self::DescriptorLimit => "The scan descriptor limit was reached.",
            Self::TimeBudget => "The scan time budget was reached.",
            Self::DiagnosticLimit => "The scan diagnostic limit was reached.",
            Self::ResultLimit => "The scan result size limit was reached.",
            Self::QuantityOverflow => "An observation exceeded the supported quantity range.",
            Self::Cancelled => "The scan was cancelled.",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    TimeBudget,
    EntryLimit,
    IdentityLimit,
    DescriptorLimit,
    DiagnosticLimit,
    ResultLimit,
    QuantityOverflow,
    Cancelled,
}

impl From<StopReason> for ScanDiagnosticCode {
    fn from(reason: StopReason) -> Self {
        match reason {
            StopReason::TimeBudget => Self::TimeBudget,
            StopReason::EntryLimit => Self::EntryLimit,
            StopReason::IdentityLimit => Self::IdentityLimit,
            StopReason::DescriptorLimit => Self::DescriptorLimit,
            StopReason::DiagnosticLimit => Self::DiagnosticLimit,
            StopReason::ResultLimit => Self::ResultLimit,
            StopReason::QuantityOverflow => Self::QuantityOverflow,
            StopReason::Cancelled => Self::Cancelled,
        }
    }
}

/// A discovery location or an admitted version. The manager always derives from the layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeDiagnosticScope {
    Layout(RuntimeLayout),
    Version(RuntimeVersionKey),
}

impl Serialize for RuntimeDiagnosticScope {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Version(key) => key.serialize(serializer),
            Self::Layout(layout) => {
                let mut row = serializer.serialize_struct("RuntimeDiagnosticScope", 2)?;
                row.serialize_field("manager", &layout.manager())?;
                row.serialize_field("layout", layout)?;
                row.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for RuntimeDiagnosticScope {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            manager: RuntimeManager,
            layout: RuntimeLayout,
            version: Option<String>,
        }
        let raw = Wire::deserialize(deserializer)?;
        if raw.manager != raw.layout.manager() {
            return Err(serde::de::Error::custom(
                "runtime manager conflicts with layout",
            ));
        }
        match raw.version {
            Some(version) => {
                let triple: RuntimeVersion = RuntimeLayout::VoltaDefault
                    .parse_name(OsStr::new(&version))
                    .ok_or_else(|| serde::de::Error::custom("invalid runtime version"))?
                    .version();
                Ok(Self::Version(RuntimeVersionKey::new(raw.layout, triple)))
            }
            None => Ok(Self::Layout(raw.layout)),
        }
    }
}

/// Grouped root-level diagnostics cannot contain arbitrary text or child paths.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanDiagnostic {
    pub runtime: Option<RuntimeDiagnosticScope>,
    pub provider_root_id: Option<ProviderRootId>,
    pub workspace_id: Option<WorkspaceId>,
    pub code: ScanDiagnosticCode,
    pub severity: DiagnosticSeverity,
    pub count: DecimalQuantity,
}

impl Serialize for ScanDiagnostic {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut value = serializer.serialize_struct(
            "ScanDiagnostic",
            5 + usize::from(self.provider_root_id.is_some()) + usize::from(self.runtime.is_some()),
        )?;
        value.serialize_field("workspaceId", &self.workspace_id)?;
        value.serialize_field("code", &self.code)?;
        value.serialize_field("severity", &self.severity)?;
        value.serialize_field("count", &self.count)?;
        let message = match (self.runtime, self.provider_root_id, self.code) {
            (Some(_), _, ScanDiagnosticCode::ProviderEvidenceMissing) => {
                "The required Node runtime layout evidence was absent."
            }
            (Some(_), _, ScanDiagnosticCode::RootMissing) => {
                "The runtime folder could not be found."
            }
            (Some(_), _, ScanDiagnosticCode::RootDenied) => {
                "Access to the runtime folder was denied."
            }
            (Some(_), _, ScanDiagnosticCode::RootChanged) => {
                "The runtime folder changed after discovery."
            }
            (Some(_), _, ScanDiagnosticCode::RootTooBroad) => {
                "The runtime folder is outside the allowed scope."
            }
            (_, Some(_), ScanDiagnosticCode::RootMissing) => "The cache folder could not be found.",
            (_, Some(_), ScanDiagnosticCode::RootDenied) => {
                "Access to the cache folder was denied."
            }
            (_, Some(_), ScanDiagnosticCode::RootChanged) => {
                "The cache folder changed after discovery."
            }
            (_, Some(_), ScanDiagnosticCode::RootTooBroad) => {
                "The cache folder is outside the allowed scope."
            }
            _ => self.code.message(),
        };
        value.serialize_field("message", message)?;
        if let Some(scope) = self.runtime {
            value.serialize_field("runtime", &scope)?;
        }
        if let Some(id) = self.provider_root_id {
            value.serialize_field("providerRootId", &id)?;
        }
        value.end()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanState {
    Validating,
    Running,
    Stopping,
    Cancelling,
    Completed,
    Partial,
    Cancelled,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanErrorCode {
    InvalidRequest,
    ScopeEmpty,
    ScopeTooLarge,
    WorkspaceNotFound,
    WorkspaceDisabled,
    ScanBusy,
    WorkspaceOperationInProgress,
    StaleEpoch,
    RequestConflict,
    SessionNotFound,
    PersistenceUnavailable,
    ResourceUnavailable,
    ApplicationUnavailable,
}

impl ScanErrorCode {
    pub const fn message(self) -> &'static str {
        match self {
            Self::InvalidRequest => "The scan request is invalid.",
            Self::ScopeEmpty => "Select at least one enabled workspace to scan.",
            Self::ScopeTooLarge => "The requested scan scope exceeds supported limits.",
            Self::WorkspaceNotFound => "A requested workspace is no longer configured.",
            Self::WorkspaceDisabled => "A requested workspace is disabled.",
            Self::ScanBusy => "A scan is already in progress.",
            Self::WorkspaceOperationInProgress => "A workspace operation is in progress.",
            Self::StaleEpoch => "The scan state changed. Refresh and try again.",
            Self::RequestConflict => {
                "This request ID was already used for a different scan request."
            }
            Self::SessionNotFound => "This scan session is no longer available.",
            Self::PersistenceUnavailable => "Workspace configuration is unavailable. Try again.",
            Self::ResourceUnavailable => "Scan resources are unavailable. Try again.",
            Self::ApplicationUnavailable => "Scan services are unavailable. Try again.",
        }
    }
}

/// Error text is derived from a closed code, never an OS/SQL error string.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ScanFailure {
    pub code: ScanErrorCode,
}

impl Serialize for ScanFailure {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut value = serializer.serialize_struct("ScanFailure", 2)?;
        value.serialize_field("code", &self.code)?;
        value.serialize_field("message", self.code.message())?;
        value.end()
    }
}

/// Exact nonnegative IPC quantity; JSON numbers are deliberately not accepted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct DecimalQuantity(pub u64);

impl Serialize for DecimalQuantity {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0.to_string())
    }
}

impl<'de> Deserialize<'de> for DecimalQuantity {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        if !canonical_decimal(&value) {
            return Err(serde::de::Error::custom(
                "Expected a canonical nonnegative decimal quantity.",
            ));
        }
        value
            .parse::<u64>()
            .map(Self)
            .map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanMode {
    Quick,
    Deep,
}

/// Mode-derived budgets. No caller-supplied construction or mutation is exposed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanLimits {
    max_requested_roots: usize,
    max_root_descriptor_bytes: usize,
    max_entry_attempts: u64,
    max_child_depth: usize,
    max_elapsed_millis: u64,
    max_traversal_threads: usize,
    max_queued_sessions: usize,
    max_descriptors: usize,
    max_identity_records: u64,
    identity_slots: usize,
    identity_slot_bytes: usize,
    max_diagnostic_groups: usize,
    max_child_path_samples: usize,
    max_snapshot_bytes: usize,
    query_interval_millis: u64,
}

impl ScanLimits {
    #[cfg(test)]
    pub(super) fn for_test(
        depth: usize,
        attempts: u64,
        identities: u64,
        descriptors: usize,
    ) -> Self {
        Self {
            max_child_depth: depth,
            max_entry_attempts: attempts,
            max_identity_records: identities,
            max_descriptors: descriptors,
            ..Self::for_mode(ScanMode::Quick)
        }
    }
    pub const fn for_mode(mode: ScanMode) -> Self {
        let (entries, depth, elapsed, slots) = match mode {
            ScanMode::Quick => (25_000, 8, 5_000, 65_536),
            ScanMode::Deep => (250_000, 32, 120_000, 524_288),
        };
        Self {
            max_requested_roots: 32,
            max_root_descriptor_bytes: 32_768,
            max_entry_attempts: entries,
            max_child_depth: depth,
            max_elapsed_millis: elapsed,
            max_traversal_threads: 1,
            max_queued_sessions: 0,
            max_descriptors: 36,
            max_identity_records: entries,
            identity_slots: slots,
            identity_slot_bytes: 64,
            max_diagnostic_groups: 128,
            max_child_path_samples: 0,
            max_snapshot_bytes: 131_072,
            query_interval_millis: 250,
        }
    }

    pub const fn max_requested_roots(self) -> usize {
        self.max_requested_roots
    }
    pub const fn max_root_descriptor_bytes(self) -> usize {
        self.max_root_descriptor_bytes
    }
    pub const fn max_entry_attempts(self) -> u64 {
        self.max_entry_attempts
    }
    pub const fn max_child_depth(self) -> usize {
        self.max_child_depth
    }
    pub const fn max_elapsed_millis(self) -> u64 {
        self.max_elapsed_millis
    }
    pub const fn max_traversal_threads(self) -> usize {
        self.max_traversal_threads
    }
    pub const fn max_queued_sessions(self) -> usize {
        self.max_queued_sessions
    }
    pub const fn max_descriptors(self) -> usize {
        self.max_descriptors
    }
    pub const fn max_identity_records(self) -> u64 {
        self.max_identity_records
    }
    pub const fn identity_slots(self) -> usize {
        self.identity_slots
    }
    pub const fn identity_slot_bytes(self) -> usize {
        self.identity_slot_bytes
    }
    pub const fn max_diagnostic_groups(self) -> usize {
        self.max_diagnostic_groups
    }
    pub const fn max_child_path_samples(self) -> usize {
        self.max_child_path_samples
    }
    pub const fn max_snapshot_bytes(self) -> usize {
        self.max_snapshot_bytes
    }
    pub const fn query_interval_millis(self) -> u64 {
        self.query_interval_millis
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_provider_accounting_initialization_failure_preserves_discovery_diagnostics() {
        use crate::scanner::tests::{identity, Filesystem};
        use crate::scanner::{scan_roots_with_diagnostics, ScanControl, ScanDiagnostics};
        let mode = ScanMode::Quick;
        // This cannot represent a Vec allocation in bytes. try_reserve_exact
        // reports capacity overflow before asking the system allocator for memory.
        let limits = ScanLimits {
            identity_slots: usize::MAX,
            ..ScanLimits::for_mode(mode)
        };
        let mut diagnostics = ScanDiagnostics::new(limits).unwrap();
        let denied = Some(ScanRootKey::Provider(ProviderRootId::YarnModernGlobal));
        diagnostics
            .record(
                denied,
                ScanDiagnosticCode::EntryDenied,
                DiagnosticSeverity::Warning,
            )
            .unwrap();
        let expected = diagnostics.snapshot();
        let id = ProviderRootId::NpmCacache;
        let fixed = identity(1);
        let npm = ProviderRootProof::new(
            id,
            fixed,
            vec![fixed; id.specification().components.len()],
            vec![("index-v5".into(), fixed)],
        )
        .unwrap();
        let fs = Filesystem::default();
        let report = scan_roots_with_diagnostics(
            vec![ScanRoot::Provider(npm)],
            limits,
            &fs,
            &ScanControl::new(mode),
            3,
            diagnostics,
            &mut |_| panic!("traversal started"),
        );
        assert_eq!(report.state, ScanState::Error);
        assert_eq!(
            report.failure.unwrap().code,
            ScanErrorCode::ResourceUnavailable
        );
        assert_eq!(report.progress.entry_attempts.0, 3);
        assert_eq!(report.progress.diagnostics, expected);
        assert!(fs.counters.lock().unwrap().events.is_empty());
    }

    // Catches rounding, numeric IPC, noncanonical forms and overflow acceptance.
    #[test]
    fn scan_contract_quantities_are_lossless_canonical_strings() {
        for (quantity, json) in [
            (0, "\"0\""),
            (9_007_199_254_740_993, "\"9007199254740993\""),
            (u64::MAX, "\"18446744073709551615\""),
        ] {
            assert_eq!(
                serde_json::to_string(&DecimalQuantity(quantity)).unwrap(),
                json
            );
            assert_eq!(
                serde_json::from_str::<DecimalQuantity>(json).unwrap(),
                DecimalQuantity(quantity)
            );
        }
        for json in [
            "0",
            "9007199254740993",
            "-1",
            "\"-1\"",
            "\"01\"",
            "\"00\"",
            "\"+1\"",
            "\" 1\"",
            "\"1.0\"",
            "\"\"",
            "\"18446744073709551616\"",
            "null",
        ] {
            assert!(
                serde_json::from_str::<DecimalQuantity>(json).is_err(),
                "accepted {json}"
            );
        }
    }

    // Catches widened work/resource limits and accidental caller-controlled budgets.
    #[test]
    fn scan_contract_mode_limits_match_bounded_read_scope() {
        for (mode, entries, depth, elapsed, slots) in [
            (ScanMode::Quick, 25_000, 8, 5_000, 65_536),
            (ScanMode::Deep, 250_000, 32, 120_000, 524_288),
        ] {
            let limits = ScanLimits::for_mode(mode);
            assert_eq!(limits.max_requested_roots(), 32);
            assert_eq!(limits.max_root_descriptor_bytes(), 32_768);
            assert_eq!(limits.max_entry_attempts(), entries);
            assert_eq!(limits.max_child_depth(), depth);
            assert_eq!(limits.max_elapsed_millis(), elapsed);
            assert_eq!(limits.max_traversal_threads(), 1);
            assert_eq!(limits.max_queued_sessions(), 0);
            assert_eq!(limits.max_descriptors(), 36);
            assert_eq!(limits.max_identity_records(), entries);
            assert_eq!(limits.identity_slots(), slots);
            assert_eq!(limits.identity_slot_bytes(), 64);
            assert_eq!(limits.max_diagnostic_groups(), 128);
            assert_eq!(limits.max_child_path_samples(), 0);
            assert_eq!(limits.max_snapshot_bytes(), 131_072);
            assert_eq!(limits.query_interval_millis(), 250);
        }
    }

    // Catches wire casing changes and loss of stable typed terminal/failure reasons.
    #[test]
    fn scan_contract_modes_states_and_failures_round_trip() {
        for (mode, json) in [(ScanMode::Quick, "\"quick\""), (ScanMode::Deep, "\"deep\"")] {
            assert_eq!(serde_json::to_string(&mode).unwrap(), json);
            assert_eq!(serde_json::from_str::<ScanMode>(json).unwrap(), mode);
        }
        for (state, json) in [
            (ScanState::Validating, "\"validating\""),
            (ScanState::Running, "\"running\""),
            (ScanState::Stopping, "\"stopping\""),
            (ScanState::Cancelling, "\"cancelling\""),
            (ScanState::Completed, "\"completed\""),
            (ScanState::Partial, "\"partial\""),
            (ScanState::Cancelled, "\"cancelled\""),
            (ScanState::Error, "\"error\""),
        ] {
            assert_eq!(serde_json::to_string(&state).unwrap(), json);
            assert_eq!(serde_json::from_str::<ScanState>(json).unwrap(), state);
        }
        let failure = ScanFailure {
            code: ScanErrorCode::ResourceUnavailable,
        };
        assert_eq!(
            serde_json::to_value(&failure).unwrap(),
            serde_json::json!({
                "code": "resource_unavailable", "message": "Scan resources are unavailable. Try again."
            })
        );
        assert_eq!(
            serde_json::from_value::<ScanFailure>(serde_json::json!({
                "code": "resource_unavailable", "message": "untrusted raw OS error"
            }))
            .unwrap(),
            failure
        );
        assert_eq!(
            serde_json::to_value(ScanFailure {
                code: ScanErrorCode::ScopeEmpty
            })
            .unwrap(),
            serde_json::json!({
                "code": "scope_empty", "message": "Select at least one enabled workspace to scan."
            })
        );
        for (code, json) in [
            (ScanErrorCode::InvalidRequest, "\"invalid_request\""),
            (ScanErrorCode::ScopeEmpty, "\"scope_empty\""),
            (ScanErrorCode::ScopeTooLarge, "\"scope_too_large\""),
            (ScanErrorCode::WorkspaceNotFound, "\"workspace_not_found\""),
            (ScanErrorCode::WorkspaceDisabled, "\"workspace_disabled\""),
            (ScanErrorCode::ScanBusy, "\"scan_busy\""),
            (
                ScanErrorCode::WorkspaceOperationInProgress,
                "\"workspace_operation_in_progress\"",
            ),
            (ScanErrorCode::StaleEpoch, "\"stale_epoch\""),
            (ScanErrorCode::RequestConflict, "\"request_conflict\""),
            (ScanErrorCode::SessionNotFound, "\"session_not_found\""),
            (
                ScanErrorCode::PersistenceUnavailable,
                "\"persistence_unavailable\"",
            ),
            (
                ScanErrorCode::ResourceUnavailable,
                "\"resource_unavailable\"",
            ),
            (
                ScanErrorCode::ApplicationUnavailable,
                "\"application_unavailable\"",
            ),
        ] {
            assert_eq!(serde_json::to_string(&code).unwrap(), json);
            assert_eq!(serde_json::from_str::<ScanErrorCode>(json).unwrap(), code);
        }
    }

    #[test]
    fn scan_provider_discovery_diagnostic_serialization_contains_only_fixed_copy() {
        let diagnostic = ScanDiagnostic {
            runtime: None,
            provider_root_id: None,
            workspace_id: None,
            code: ScanDiagnosticCode::ProviderEvidenceMissing,
            severity: DiagnosticSeverity::Warning,
            count: DecimalQuantity(1),
        };
        assert_eq!(
            serde_json::to_value(diagnostic).unwrap(),
            serde_json::json!({
                "workspaceId": null, "code": "provider_evidence_missing", "severity": "warning",
                "count": "1", "message": "The required cache layout evidence was absent."
            })
        );
    }

    #[test]
    fn scan_runtime_evidence_message_uses_the_diagnostic_scope() {
        let mut diagnostic = ScanDiagnostic {
            runtime: Some(RuntimeDiagnosticScope::Layout(RuntimeLayout::NvmDefault)),
            provider_root_id: None,
            workspace_id: None,
            code: ScanDiagnosticCode::ProviderEvidenceMissing,
            severity: DiagnosticSeverity::Warning,
            count: DecimalQuantity(1),
        };
        let runtime = serde_json::to_value(&diagnostic).unwrap();
        assert_eq!(
            runtime["message"],
            "The required Node runtime layout evidence was absent."
        );
        assert_eq!(runtime["code"], "provider_evidence_missing");
        diagnostic.runtime = None;
        diagnostic.provider_root_id = Some(ProviderRootId::NpmCacache);
        let cache = serde_json::to_value(&diagnostic).unwrap();
        assert_eq!(
            cache["message"],
            "The required cache layout evidence was absent."
        );
        assert_eq!(cache["code"], runtime["code"]);
    }

    // Catches malformed/reused token representations and numeric token coercion.
    #[test]
    fn scan_contract_opaque_tokens_validate_canonical_components() {
        let epoch = ScanEpoch::new(42, 1_234_567_890_123_456_789, 9);
        assert_eq!(
            serde_json::to_string(&epoch).unwrap(),
            "\"p42-t1234567890123456789-g9\""
        );
        let session = ScanSessionId::new(&epoch, 1).unwrap();
        assert_eq!(
            serde_json::to_string(&session).unwrap(),
            "\"s:p42-t1234567890123456789-g9:1\""
        );
        assert!(ScanSessionId::new(&epoch, 0).is_err());
        for invalid in [
            "\"p042-t1-g1\"",
            "\"p42-t01-g1\"",
            "\"p42-t1-g01\"",
            "\"p4294967296-t1-g1\"",
            "\"p1-t340282366920938463463374607431768211456-g1\"",
            "\"p1-t1-g18446744073709551616\"",
            "42",
        ] {
            assert!(
                serde_json::from_str::<ScanEpoch>(invalid).is_err(),
                "accepted {invalid}"
            );
        }
        for invalid in [
            "\"s:p42-t1-g1:0\"",
            "\"s:p42-t1-g1:01\"",
            "\"s:p42-t1-g1:18446744073709551616\"",
            "\"s:p42-t1-g1:1:2\"",
        ] {
            assert!(
                serde_json::from_str::<ScanSessionId>(invalid).is_err(),
                "accepted {invalid}"
            );
        }
        let request = "01234567-89ab-cdef-0123-456789abcdef";
        assert_eq!(
            ScanRequestId::try_from(request.to_owned())
                .unwrap()
                .as_str(),
            request
        );
        for invalid in [
            "01234567-89AB-cdef-0123-456789abcdef",
            "0123456789abcdef0123456789abcdef",
            "01234567-89ab-cdef-0123-456789abcdeg",
            "",
            "/private/root",
        ] {
            assert!(
                ScanRequestId::try_from(invalid.to_owned()).is_err(),
                "accepted {invalid}"
            );
        }
        assert_eq!(
            serde_json::from_str::<ScanEpoch>("\"p0-t0-g0\"")
                .unwrap()
                .as_str(),
            "p0-t0-g0"
        );
        assert_eq!(
            serde_json::from_str::<ScanSessionId>(&serde_json::to_string(&session).unwrap())
                .unwrap(),
            session
        );
    }

    // Catches null-to-zero coercion, wrong field casing and leakage of internal traversal data.
    #[test]
    fn scan_contract_snapshot_distinguishes_unavailable_observations_and_zero() {
        let json = serde_json::json!({
            "sessionId": "s:p42-t1234567890123456789-g1:1",
            "requestId": "01234567-89ab-cdef-0123-456789abcdef",
            "epoch": "p42-t1234567890123456789-g1",
            "mode": "quick", "state": "validating", "revision": "9007199254740993",
            "startedAt": "1792108800000", "finishedAt": null, "workerActive": true,
            "stopReason": null, "failure": null, "entryAttempts": "9007199254740993",
            "workspaces": [{
                "workspaceId": "1", "displayName": "fixture", "selectedPath": "/fixture",
                "state": "pending", "metrics": null, "coverage": "unavailable", "coveredByWorkspaceIds": []
            }],
            "metrics": {
                "observedLogicalBytes": "0", "observedAllocatedBytes": null,
                "uniqueFiles": "0", "uniqueDirectories": "0", "referencesDeduplicated": "0",
                "allocationMeasuredFiles": "0", "allocationUnknownFiles": "0", "policyExcludedEntries": "0",
                "unmeasuredEntriesLowerBound": "0", "unmeasuredBytes": null,
                "logicalCoverage": "unavailable", "allocatedCoverage": "unavailable"
            },
            "coverage": "unavailable",
            "protection": {"safetyLevel": "protected", "policyVersion": "scanner-measurement-v1", "allowedActions": [], "reclaimability": "unknown"},
            "diagnostics": [{"workspaceId": "1", "code": "root_too_broad", "severity": "warning", "count": "1", "message": "Choose a narrower workspace folder to scan."}]
        });
        let mut snapshot = ScanSnapshot {
            session_id: serde_json::from_value(json["sessionId"].clone()).unwrap(),
            request_id: serde_json::from_value(json["requestId"].clone()).unwrap(),
            epoch: serde_json::from_value(json["epoch"].clone()).unwrap(),
            mode: serde_json::from_value(json["mode"].clone()).unwrap(),
            state: serde_json::from_value(json["state"].clone()).unwrap(),
            revision: serde_json::from_value(json["revision"].clone()).unwrap(),
            started_at: serde_json::from_value(json["startedAt"].clone()).unwrap(),
            finished_at: serde_json::from_value(json["finishedAt"].clone()).unwrap(),
            worker_active: serde_json::from_value(json["workerActive"].clone()).unwrap(),
            stop_reason: serde_json::from_value(json["stopReason"].clone()).unwrap(),
            failure: serde_json::from_value(json["failure"].clone()).unwrap(),
            entry_attempts: serde_json::from_value(json["entryAttempts"].clone()).unwrap(),
            scope: ScanSnapshotScope::Workspaces(
                serde_json::from_value(json["workspaces"].clone()).unwrap(),
            ),
            metrics: serde_json::from_value(json["metrics"].clone()).unwrap(),
            coverage: serde_json::from_value(json["coverage"].clone()).unwrap(),
            diagnostics: serde_json::from_value(json["diagnostics"].clone()).unwrap(),
            protection: super::super::measurement_protection(),
        };
        assert_eq!(serde_json::to_value(&snapshot).unwrap(), json);
        snapshot.metrics.observed_allocated_bytes = Some(DecimalQuantity(0));
        snapshot.metrics.unmeasured_bytes = Some(DecimalQuantity(0));
        snapshot.metrics.logical_coverage = Coverage::CompleteWithinPolicy;
        snapshot.metrics.allocated_coverage = Coverage::CompleteWithinPolicy;
        snapshot.finished_at = Some(DecimalQuantity(u64::MAX));
        let measured = serde_json::to_value(snapshot).unwrap();
        assert_eq!(measured["metrics"]["observedAllocatedBytes"], "0");
        assert_eq!(measured["metrics"]["unmeasuredBytes"], "0");
        assert_eq!(measured["finishedAt"], "18446744073709551615");
        assert_eq!(
            measured["metrics"]["logicalCoverage"],
            "complete_within_policy"
        );
        assert_eq!(
            measured["workspaces"][0]["metrics"],
            serde_json::Value::Null
        );
        // No identity or child path fields exist in this closed serialized DTO.
        let request: ScanRequest = serde_json::from_value(serde_json::json!({
            "requestId": "01234567-89ab-cdef-0123-456789abcdef", "expectedEpoch": "p42-t1-g0",
            "workspaceIds": ["1", "2"], "mode": "deep"
        }))
        .unwrap();
        assert_eq!(
            serde_json::to_value(request).unwrap()["workspaceIds"],
            serde_json::json!(["1", "2"])
        );
        assert!(serde_json::from_value::<ScanRequest>(serde_json::json!({
            "requestId": "01234567-89ab-cdef-0123-456789abcdef", "expectedEpoch": "p42-t1-g0",
            "workspaceIds": ["1"], "mode": "deep", "path": "/unrequested"
        }))
        .is_err());
    }

    // Catches collapsing per-metric coverage and allowing branch skips as session-stop causes.
    #[test]
    fn scan_contract_partial_allocation_and_stop_reasons_are_distinct() {
        let metrics: ScanMetrics = serde_json::from_value(serde_json::json!({
            "observedLogicalBytes": "9007199254740993", "observedAllocatedBytes": "512",
            "uniqueFiles": "2", "uniqueDirectories": "1", "referencesDeduplicated": "0",
            "allocationMeasuredFiles": "1", "allocationUnknownFiles": "1", "policyExcludedEntries": "0",
            "unmeasuredEntriesLowerBound": "0", "unmeasuredBytes": null,
            "logicalCoverage": "complete_within_policy", "allocatedCoverage": "partial"
        })).unwrap();
        assert_eq!(metrics.logical_coverage, Coverage::CompleteWithinPolicy);
        assert_eq!(metrics.allocated_coverage, Coverage::Partial);
        assert_eq!(metrics.observed_allocated_bytes, Some(DecimalQuantity(512)));
        for (reason, json, code) in [
            (
                StopReason::TimeBudget,
                "\"time_budget\"",
                ScanDiagnosticCode::TimeBudget,
            ),
            (
                StopReason::EntryLimit,
                "\"entry_limit\"",
                ScanDiagnosticCode::EntryLimit,
            ),
            (
                StopReason::IdentityLimit,
                "\"identity_limit\"",
                ScanDiagnosticCode::IdentityLimit,
            ),
            (
                StopReason::DescriptorLimit,
                "\"descriptor_limit\"",
                ScanDiagnosticCode::DescriptorLimit,
            ),
            (
                StopReason::DiagnosticLimit,
                "\"diagnostic_limit\"",
                ScanDiagnosticCode::DiagnosticLimit,
            ),
            (
                StopReason::ResultLimit,
                "\"result_limit\"",
                ScanDiagnosticCode::ResultLimit,
            ),
            (
                StopReason::QuantityOverflow,
                "\"quantity_overflow\"",
                ScanDiagnosticCode::QuantityOverflow,
            ),
            (
                StopReason::Cancelled,
                "\"cancelled\"",
                ScanDiagnosticCode::Cancelled,
            ),
        ] {
            assert_eq!(serde_json::to_string(&reason).unwrap(), json);
            assert_eq!(serde_json::from_str::<StopReason>(json).unwrap(), reason);
            assert_eq!(ScanDiagnosticCode::from(reason), code);
        }
        for json in [
            "\"depth_limit\"",
            "\"allocation_unknown\"",
            "\"root_missing\"",
        ] {
            assert!(serde_json::from_str::<StopReason>(json).is_err());
        }
    }
}
