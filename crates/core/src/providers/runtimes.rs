use super::policy::{consistent_metrics, RUNTIME_PROTECTION};
use super::{ArtifactKind, ProviderProtection};
use crate::scanner::{
    CloudFact, Coverage, DecimalQuantity, EntryKind, ObjectIdentity, ReadDecision, ReadFacts,
    ScanMetrics, ScanReadPolicy, StopReason,
};
use serde::Serialize;
use std::cmp::{Ordering, Reverse};
use std::ffi::OsStr;
use std::fmt;

pub const MAX_RUNTIME_VERSIONS: usize = 32;
pub const MAX_RUNTIME_VERSIONS_PER_MANAGER: usize = 24;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeManager {
    Nvm,
    Fnm,
    Volta,
}

impl RuntimeManager {
    pub const ALL: [Self; 3] = [Self::Nvm, Self::Fnm, Self::Volta];
}

/// Catalog and first-owner order. A layout determines exactly one manager.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeLayout {
    NvmDefault,
    FnmXdgDefault,
    FnmLegacyHome,
    FnmAppleData,
    VoltaDefault,
}

impl RuntimeLayout {
    pub const ALL: [Self; 5] = [
        Self::NvmDefault,
        Self::FnmXdgDefault,
        Self::FnmLegacyHome,
        Self::FnmAppleData,
        Self::VoltaDefault,
    ];

    /// Discard raw directory names once they have been parsed into a canonical key.
    pub fn parse_name(self, name: &OsStr) -> Option<RuntimeVersionKey> {
        let triple = name.to_str()?.strip_prefix(self.version_prefix())?;
        let mut parts = triple.split('.');
        let mut component = || {
            let digits = parts.next()?;
            if digits.is_empty()
                || digits.len() > 10
                || (digits.len() > 1 && digits.starts_with('0'))
                || !digits.bytes().all(|byte| byte.is_ascii_digit())
            {
                return None;
            }
            digits.parse::<u32>().ok()
        };
        let version = RuntimeVersion::new(component()?, component()?, component()?);
        parts
            .next()
            .is_none()
            .then_some(RuntimeVersionKey::new(self, version))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RuntimeVersion(u32, u32, u32);

impl RuntimeVersion {
    pub const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self(major, minor, patch)
    }
}

impl fmt::Display for RuntimeVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{}.{}", self.0, self.1, self.2)
    }
}

impl Serialize for RuntimeVersion {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RuntimeVersionKey {
    layout: RuntimeLayout,
    version: RuntimeVersion,
}

impl RuntimeVersionKey {
    pub const fn new(layout: RuntimeLayout, version: RuntimeVersion) -> Self {
        Self { layout, version }
    }

    pub const fn manager(self) -> RuntimeManager {
        self.layout.manager()
    }

    pub const fn layout(self) -> RuntimeLayout {
        self.layout
    }

    pub const fn version(self) -> RuntimeVersion {
        self.version
    }

    pub fn directory_name(self) -> String {
        format!("{}{}", self.layout.version_prefix(), self.version)
    }
}

impl Ord for RuntimeVersionKey {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.layout, Reverse(self.version)).cmp(&(other.layout, Reverse(other.version)))
    }
}

impl PartialOrd for RuntimeVersionKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Serialize for RuntimeVersionKey {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut value = serializer.serialize_struct("RuntimeVersionKey", 3)?;
        value.serialize_field("manager", &self.manager())?;
        value.serialize_field("layout", &self.layout)?;
        value.serialize_field("version", &self.version)?;
        value.end()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeTimestamp {
    pub seconds: i64,
    pub nanoseconds: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeParentFingerprint {
    pub identity: ObjectIdentity,
    pub modified_at: RuntimeTimestamp,
    pub changed_at: RuntimeTimestamp,
}

/// Facts and native spelling from one no-follow observation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeObjectEvidence<'a> {
    pub identity: ObjectIdentity,
    pub facts: ReadFacts,
    pub observed_name: &'a OsStr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeMarkerObservation<'a> {
    pub object: RuntimeObjectEvidence<'a>,
    pub mode: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeProofError {
    Unverified,
    Unavailable,
}

/// Bounded native evidence for the fixed path and executable marker. Only a
/// trusted adapter can obtain the no-follow observations needed for this proof.
///
/// ```compile_fail
/// use dev_storage_core::providers::RuntimeRootProof;
/// let forged = r#"{"layout":"nvm_default","version":"22.0.0","evidence":"executable_node_marker"}"#;
/// let _: RuntimeRootProof = serde_json::from_str(forged).unwrap();
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeRootProof {
    key: RuntimeVersionKey,
    home: ObjectIdentity,
    components: Box<[ObjectIdentity]>,
    parent: RuntimeParentFingerprint,
    marker_identity: ObjectIdentity,
    marker_mode: u32,
}

impl RuntimeRootProof {
    /// Components are the fixed prefix, version, optional suffix, and `bin`.
    pub fn new(
        key: RuntimeVersionKey,
        home: ObjectIdentity,
        components: &[RuntimeObjectEvidence<'_>],
        parent: RuntimeParentFingerprint,
        marker: Option<RuntimeMarkerObservation<'_>>,
    ) -> Result<Self, RuntimeProofError> {
        use RuntimeProofError::{Unavailable, Unverified};

        let layout = key.layout();
        let prefix_len = layout.version_parent().len();
        if components.len() != prefix_len + layout.root_suffix().len() + 2
            || !valid_identity(home)
            || parent.identity != components[prefix_len - 1].identity
            || parent.modified_at.nanoseconds >= 1_000_000_000
            || parent.changed_at.nanoseconds >= 1_000_000_000
        {
            return Err(Unavailable);
        }
        let version = key.directory_name();
        let expected_names = layout
            .version_parent()
            .iter()
            .copied()
            .chain(std::iter::once(version.as_str()))
            .chain(layout.root_suffix().iter().copied())
            .chain(std::iter::once("bin"));
        for (object, name) in components.iter().zip(expected_names) {
            require_object(
                *object,
                home,
                name,
                EntryKind::Directory,
                ReadDecision::EnumerateDirectory,
            )?;
        }
        let marker = marker.ok_or(Unverified)?;
        require_object(
            marker.object,
            home,
            "node",
            EntryKind::RegularFile,
            ReadDecision::MeasureMetadata,
        )?;
        let mode = marker.mode.ok_or(Unavailable)?;
        if mode & 0o111 == 0 {
            return Err(Unverified);
        }
        Ok(Self {
            key,
            home,
            components: components.iter().map(|object| object.identity).collect(),
            parent,
            marker_identity: marker.object.identity,
            marker_mode: mode,
        })
    }

    pub const fn key(&self) -> RuntimeVersionKey {
        self.key
    }

    pub const fn home(&self) -> ObjectIdentity {
        self.home
    }

    pub fn components(&self) -> &[ObjectIdentity] {
        &self.components
    }

    pub fn root_identity(&self) -> ObjectIdentity {
        self.components[self.components.len() - 2]
    }

    pub const fn parent(&self) -> RuntimeParentFingerprint {
        self.parent
    }

    pub const fn marker_identity(&self) -> ObjectIdentity {
        self.marker_identity
    }

    pub const fn marker_mode(&self) -> u32 {
        self.marker_mode
    }
}

fn valid_identity(identity: ObjectIdentity) -> bool {
    identity.volume_uuid != [0; 16]
        && identity.file_id != 0
        && (0..1_000_000_000).contains(&identity.birth_nanoseconds)
}

fn require_object(
    object: RuntimeObjectEvidence<'_>,
    home: ObjectIdentity,
    expected_name: &str,
    kind: EntryKind,
    decision: ReadDecision,
) -> Result<(), RuntimeProofError> {
    if object.observed_name != expected_name || object.facts.kind != kind {
        return Err(RuntimeProofError::Unverified);
    }
    if !valid_identity(object.identity)
        || object.identity.volume_uuid != home.volume_uuid
        || object.facts.cloud != CloudFact::Materialized
        || ScanReadPolicy::evaluate(&object.facts) != decision
    {
        return Err(RuntimeProofError::Unavailable);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeEvidence {
    ExecutableNodeMarker,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeVersionOutcome {
    Measured,
    Unavailable,
    NotAttempted,
}

/// Raw internal measurement facts. A finding always needs a separate typed proof.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeObservation {
    Measured {
        metrics: ScanMetrics,
        coverage: Coverage,
        covered_by: Vec<RuntimeVersionKey>,
    },
    Unavailable,
    NotAttempted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeVersionResult {
    #[serde(flatten)]
    key: RuntimeVersionKey,
    artifact: ArtifactKind,
    evidence: RuntimeEvidence,
    outcome: RuntimeVersionOutcome,
    metrics: Option<ScanMetrics>,
    coverage: Coverage,
    covered_by: Vec<RuntimeVersionKey>,
    validated_protection: ProviderProtection,
}

impl RuntimeVersionResult {
    pub const fn key(&self) -> RuntimeVersionKey {
        self.key
    }

    pub const fn outcome(&self) -> RuntimeVersionOutcome {
        self.outcome
    }

    pub const fn metrics(&self) -> Option<&ScanMetrics> {
        self.metrics.as_ref()
    }

    pub const fn coverage(&self) -> Coverage {
        self.coverage
    }

    pub fn covered_by(&self) -> &[RuntimeVersionKey] {
        &self.covered_by
    }
}

/// The runtime key and evidence derive from the proof; accounting cannot change policy.
pub fn validate_runtime_observation(
    proof: &RuntimeRootProof,
    observation: &RuntimeObservation,
) -> RuntimeVersionResult {
    runtime_row(proof.key(), observation)
}

fn runtime_row(key: RuntimeVersionKey, observation: &RuntimeObservation) -> RuntimeVersionResult {
    let mut row = RuntimeVersionResult {
        key,
        artifact: ArtifactKind::NodeRuntimeDirectory,
        evidence: RuntimeEvidence::ExecutableNodeMarker,
        outcome: if matches!(observation, RuntimeObservation::NotAttempted) {
            RuntimeVersionOutcome::NotAttempted
        } else {
            RuntimeVersionOutcome::Unavailable
        },
        metrics: None,
        coverage: Coverage::Unavailable,
        covered_by: vec![],
        validated_protection: RUNTIME_PROTECTION,
    };
    if let RuntimeObservation::Measured {
        metrics,
        coverage,
        covered_by,
    } = observation
    {
        // The shared engine credits a reference only to an earlier root.
        if covered_by.len() >= MAX_RUNTIME_VERSIONS || covered_by.iter().any(|owner| *owner >= key)
        {
            return row;
        }
        let mut owners = covered_by.clone();
        owners.sort_unstable();
        owners.dedup();
        if consistent_metrics(metrics, *coverage, owners.len() as u64) {
            row.outcome = RuntimeVersionOutcome::Measured;
            row.metrics = Some(metrics.clone());
            row.coverage = *coverage;
            row.covered_by = owners;
        }
    }
    row
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeLocationOutcome {
    Missing,
    Checked,
    Unverified,
    Unavailable,
    Limited,
    NotAttempted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeLocationCounts {
    pub policy_excluded_entries: DecimalQuantity,
    pub unverified_candidates: DecimalQuantity,
    pub unavailable_candidates: DecimalQuantity,
    pub capped_candidates: DecimalQuantity,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeLocationResult {
    layout: RuntimeLayout,
    outcome: RuntimeLocationOutcome,
    #[serde(flatten)]
    counts: RuntimeLocationCounts,
}

impl RuntimeLocationResult {
    pub const fn layout(&self) -> RuntimeLayout {
        self.layout
    }

    pub const fn outcome(&self) -> RuntimeLocationOutcome {
        self.outcome
    }

    pub const fn counts(&self) -> RuntimeLocationCounts {
        self.counts
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeManagerResult {
    manager: RuntimeManager,
    locations: Vec<RuntimeLocationResult>,
    versions: Vec<RuntimeVersionResult>,
    metrics: Option<ScanMetrics>,
    coverage: Coverage,
}

impl RuntimeManagerResult {
    pub const fn manager(&self) -> RuntimeManager {
        self.manager
    }

    pub fn locations(&self) -> &[RuntimeLocationResult] {
        &self.locations
    }

    pub fn has_scope_gap(&self) -> bool {
        self.locations.iter().any(|row| {
            !matches!(
                row.outcome,
                RuntimeLocationOutcome::Missing | RuntimeLocationOutcome::Checked
            )
        }) || self
            .versions
            .iter()
            .any(|row| row.outcome != RuntimeVersionOutcome::Measured)
    }

    pub fn versions(&self) -> &[RuntimeVersionResult] {
        &self.versions
    }

    pub const fn metrics(&self) -> Option<&ScanMetrics> {
        self.metrics.as_ref()
    }

    pub const fn coverage(&self) -> Coverage {
        self.coverage
    }
}

/// Only catalog locations and verified version rows can enter this projection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NodeRuntimesResult {
    managers: [RuntimeManagerResult; 3],
}

impl NodeRuntimesResult {
    pub fn pending() -> Self {
        Self {
            managers: RuntimeManager::ALL.map(|manager| RuntimeManagerResult {
                manager,
                locations: RuntimeLayout::ALL
                    .into_iter()
                    .filter(|layout| layout.manager() == manager)
                    .map(|layout| RuntimeLocationResult {
                        layout,
                        outcome: RuntimeLocationOutcome::NotAttempted,
                        counts: RuntimeLocationCounts::default(),
                    })
                    .collect(),
                versions: vec![],
                metrics: None,
                coverage: Coverage::Unavailable,
            }),
        }
    }

    pub fn set_location(
        &mut self,
        layout: RuntimeLayout,
        outcome: RuntimeLocationOutcome,
        counts: RuntimeLocationCounts,
    ) {
        let row = self.managers[layout.manager() as usize]
            .locations
            .iter_mut()
            .find(|row| row.layout == layout)
            .expect("every catalog location has a producer slot");
        row.outcome = outcome;
        row.counts = counts;
    }

    /// Replace an observation of a selected root or add one within both caps.
    pub fn update(&mut self, row: RuntimeVersionResult) -> bool {
        if row.covered_by.iter().any(|&owner| {
            !self
                .version(owner)
                .is_some_and(|r| r.outcome == RuntimeVersionOutcome::Measured)
        }) {
            return false;
        }
        let total: usize = self
            .managers
            .iter()
            .map(|manager| manager.versions.len())
            .sum();
        let versions = &mut self.managers[row.key.manager() as usize].versions;
        match versions.binary_search_by_key(&row.key, RuntimeVersionResult::key) {
            Ok(index) => versions[index] = row,
            Err(index)
                if total < MAX_RUNTIME_VERSIONS
                    && versions.len() < MAX_RUNTIME_VERSIONS_PER_MANAGER =>
            {
                versions.insert(index, row);
            }
            Err(_) => return false,
        }
        true
    }

    fn version(&self, key: RuntimeVersionKey) -> Option<&RuntimeVersionResult> {
        self.managers[key.manager() as usize]
            .versions
            .iter()
            .find(|row| row.key == key)
    }

    /// Measurement can update only a row admitted earlier with a sealed proof.
    pub fn apply_measurement(
        &mut self,
        key: RuntimeVersionKey,
        observation: &RuntimeObservation,
    ) -> bool {
        if self.version(key).is_none() {
            return false;
        }
        let row = runtime_row(key, observation);
        if matches!(observation, RuntimeObservation::Measured { .. })
            && row.outcome != RuntimeVersionOutcome::Measured
        {
            return false;
        }
        self.update(row)
    }

    /// Sum each manager's exclusive contributions. Publish all three summaries
    /// together only after every counter has been checked for overflow.
    pub fn aggregate_managers(&mut self) -> Result<(), StopReason> {
        let mut totals = [None, None, None];
        for (manager, total) in self.managers.iter().zip(&mut totals) {
            let mut measured = manager
                .versions
                .iter()
                .filter_map(RuntimeVersionResult::metrics);
            let Some(first) = measured.next() else {
                continue;
            };
            let mut aggregate = first.clone();
            for metrics in measured {
                aggregate = aggregate.checked_add_exclusive(metrics)?;
            }
            if manager.has_scope_gap() {
                aggregate.mark_scope_gap();
            }
            *total = Some(aggregate);
        }
        for (manager, metrics) in self.managers.iter_mut().zip(totals) {
            manager.coverage = metrics.as_ref().map_or(Coverage::Unavailable, |m| {
                if m.logical_coverage == Coverage::CompleteWithinPolicy
                    && m.allocated_coverage == Coverage::CompleteWithinPolicy
                {
                    Coverage::CompleteWithinPolicy
                } else {
                    Coverage::Partial
                }
            });
            manager.metrics = metrics;
        }
        Ok(())
    }

    pub fn managers(&self) -> &[RuntimeManagerResult; 3] {
        &self.managers
    }
}

#[cfg(test)]
mod tests;
