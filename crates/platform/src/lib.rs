mod macos;
pub mod scanner;

use dev_storage_core::workspaces::{AvailabilityObservation, ValidatedWorkspace, WorkspaceFailure};
use dev_storage_core::Platform;
pub use macos::MacOsAdapter;
#[cfg(all(test, target_os = "macos"))]
pub use macos::{
    fixture_provider_adapters, fixture_runtime_adapter, fixture_runtime_scan_receipt,
    fixture_scan_receipt, RuntimeFixtureReceipt,
};
use std::path::Path;

pub trait PlatformAdapter: Send + Sync {
    fn scan_filesystem(&self) -> Box<dyn scanner::ScanFilesystem>;
    fn platform(&self) -> Platform;
    fn validate_workspace_root(
        &self,
        selected: &Path,
    ) -> Result<ValidatedWorkspace, WorkspaceFailure>;
    fn check_workspace_root(&self, root: &ValidatedWorkspace, now: i64) -> AvailabilityObservation;
}

#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    #[error("platform capability is unavailable: {0}")]
    CapabilityUnavailable(&'static str),
}

#[cfg(test)]
mod tests {
    use super::{MacOsAdapter, PlatformAdapter};
    use dev_storage_core::Platform;

    #[test]
    fn macos_adapter_reports_only_its_platform_identity() {
        assert_eq!(MacOsAdapter.platform(), Platform::MacOs);
    }
}
