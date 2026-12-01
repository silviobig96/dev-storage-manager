use super::{
    ArtifactKind, ProviderCategory, ProviderEvidence, ProviderId, ProviderRootId, RuntimeLayout,
    RuntimeManager,
};
use crate::{scanner::ScanMode, Platform};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderMarker {
    SiblingDirectory(&'static str),
    SiblingMaterializedFile(&'static str),
    YarnClassicPackage,
    YarnModernArchive,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderSpec {
    pub root_id: ProviderRootId,
    pub provider_id: ProviderId,
    pub artifact_kind: ArtifactKind,
    pub category: ProviderCategory,
    pub platform: Platform,
    pub modes: [ScanMode; 2],
    pub components: &'static [&'static str],
    pub location_label: &'static str,
    pub marker: ProviderMarker,
    pub evidence: ProviderEvidence,
}

const NPM_CACACHE: ProviderSpec = ProviderSpec {
    root_id: ProviderRootId::NpmCacache,
    provider_id: ProviderId::Npm,
    artifact_kind: ArtifactKind::PackageCache,
    category: ProviderCategory::JavaScriptPackageStorage,
    platform: Platform::MacOs,
    modes: [ScanMode::Quick, ScanMode::Deep],
    components: &[".npm", "_cacache", "content-v2"],
    location_label: "~/.npm/_cacache/content-v2",
    marker: ProviderMarker::SiblingDirectory("index-v5"),
    evidence: ProviderEvidence::NpmIndexV5,
};

static CATALOG: [ProviderSpec; 5] = [
    NPM_CACACHE,
    ProviderSpec {
        root_id: ProviderRootId::YarnClassicV6,
        provider_id: ProviderId::Yarn,
        components: &["Library", "Caches", "Yarn", "v6"],
        location_label: "~/Library/Caches/Yarn/v6",
        marker: ProviderMarker::YarnClassicPackage,
        evidence: ProviderEvidence::YarnClassicPackage,
        ..NPM_CACACHE
    },
    ProviderSpec {
        root_id: ProviderRootId::YarnModernGlobal,
        provider_id: ProviderId::Yarn,
        components: &[".yarn", "berry", "cache"],
        location_label: "~/.yarn/berry/cache",
        marker: ProviderMarker::YarnModernArchive,
        evidence: ProviderEvidence::YarnModernArchive,
        ..NPM_CACACHE
    },
    ProviderSpec {
        root_id: ProviderRootId::PnpmStoreV10,
        provider_id: ProviderId::Pnpm,
        artifact_kind: ArtifactKind::PackageStore,
        components: &["Library", "pnpm", "store", "v10", "files"],
        location_label: "~/Library/pnpm/store/v10/files",
        marker: ProviderMarker::SiblingDirectory("index"),
        evidence: ProviderEvidence::PnpmIndexDirectory,
        ..NPM_CACACHE
    },
    ProviderSpec {
        root_id: ProviderRootId::PnpmStoreV11,
        provider_id: ProviderId::Pnpm,
        artifact_kind: ArtifactKind::PackageStore,
        components: &["Library", "pnpm", "store", "v11", "files"],
        location_label: "~/Library/pnpm/store/v11/files",
        marker: ProviderMarker::SiblingMaterializedFile("index.db"),
        evidence: ProviderEvidence::PnpmIndexDatabase,
        ..NPM_CACACHE
    },
];

pub const fn catalog() -> &'static [ProviderSpec; 5] {
    &CATALOG
}

impl ProviderRootId {
    pub const fn specification(self) -> &'static ProviderSpec {
        &CATALOG[self as usize]
    }
}

impl RuntimeLayout {
    pub const fn manager(self) -> RuntimeManager {
        match self {
            Self::NvmDefault => RuntimeManager::Nvm,
            Self::FnmXdgDefault | Self::FnmLegacyHome | Self::FnmAppleData => RuntimeManager::Fnm,
            Self::VoltaDefault => RuntimeManager::Volta,
        }
    }

    /// Fixed discovery-only directory, relative to the resolved account home.
    pub const fn version_parent(self) -> &'static [&'static str] {
        match self {
            Self::NvmDefault => &[".nvm", "versions", "node"],
            Self::FnmXdgDefault => &[".local", "share", "fnm", "node-versions"],
            Self::FnmLegacyHome => &[".fnm", "node-versions"],
            Self::FnmAppleData => &["Library", "Application Support", "fnm", "node-versions"],
            Self::VoltaDefault => &[".volta", "tools", "image", "node"],
        }
    }

    /// Fixed components after a version name and before the measurement root.
    pub const fn root_suffix(self) -> &'static [&'static str] {
        match self.manager() {
            RuntimeManager::Fnm => &["installation"],
            _ => &[],
        }
    }

    pub(super) const fn version_prefix(self) -> &'static str {
        match self {
            Self::VoltaDefault => "",
            _ => "v",
        }
    }
}
