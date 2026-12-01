use dev_storage_core::workspaces::{AvailabilityObservation, ValidatedWorkspace, WorkspaceFailure};
use dev_storage_core::Platform;
use std::path::Path;

use crate::PlatformAdapter;

#[cfg(target_os = "macos")]
#[path = "macos/workspaces.rs"]
mod workspaces;

#[cfg(target_os = "macos")]
#[path = "macos/scanner.rs"]
mod scanner;

#[cfg(target_os = "macos")]
#[path = "macos/identity.rs"]
mod identity;

pub struct MacOsAdapter;

impl PlatformAdapter for MacOsAdapter {
    fn scan_filesystem(&self) -> Box<dyn crate::scanner::ScanFilesystem> {
        #[cfg(target_os = "macos")]
        {
            Box::new(scanner::NativeFilesystem::default())
        }
        #[cfg(not(target_os = "macos"))]
        {
            Box::new(crate::scanner::UnsupportedFilesystem)
        }
    }
    fn platform(&self) -> Platform {
        Platform::MacOs
    }

    fn validate_workspace_root(
        &self,
        selected: &Path,
    ) -> Result<ValidatedWorkspace, WorkspaceFailure> {
        #[cfg(target_os = "macos")]
        {
            workspaces::validate(selected)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = selected;
            Err(WorkspaceFailure {
                code: dev_storage_core::workspaces::WorkspaceErrorCode::IdentityUnavailable,
                existing_id: None,
            })
        }
    }

    fn check_workspace_root(&self, root: &ValidatedWorkspace, now: i64) -> AvailabilityObservation {
        #[cfg(target_os = "macos")]
        {
            workspaces::check(root, now)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = root;
            AvailabilityObservation {
                state: dev_storage_core::workspaces::AvailabilityState::Unknown,
                reason: Some(dev_storage_core::workspaces::AvailabilityReason::UnsupportedIdentity),
                checked_at: Some(now),
            }
        }
    }
}

#[cfg(target_os = "macos")]
#[path = "macos/providers.rs"]
mod providers;

// Isolated until the scoped IPC authority checkpoint permits production wiring.
#[cfg(target_os = "macos")]
#[allow(
    dead_code,
    reason = "isolated native adapter pending scoped IPC authority verification"
)]
#[path = "macos/runtime_providers.rs"]
mod runtime_providers;

impl MacOsAdapter {
    pub fn provider_discovery(&self) -> Box<dyn dev_storage_core::scanner::ProviderDiscovery> {
        #[cfg(target_os = "macos")]
        {
            Box::new(providers::NativeProviders::default())
        }
        #[cfg(not(target_os = "macos"))]
        {
            Box::new(crate::scanner::UnsupportedFilesystem)
        }
    }
}

/// Available only to Rust tests compiling this module, including the native acceptance target.
#[cfg(all(test, target_os = "macos"))]
pub fn fixture_provider_adapters(
    home: std::path::PathBuf,
) -> (
    Box<dyn dev_storage_core::scanner::ProviderDiscovery>,
    Box<dyn dev_storage_core::scanner::ScanFilesystem>,
) {
    let adapter = providers::NativeProviders::fixture(home);
    (Box::new(adapter.clone()), Box::new(adapter))
}

/// Run on a fresh fixture worker thread. Count actual owned handles without
/// retaining a trace of every syscall. A one-shot barrier can hold a real read.
#[cfg(all(test, target_os = "macos"))]
pub fn fixture_scan_receipt<T>(
    on_read: Option<Box<dyn FnOnce() + 'static>>,
    run: impl FnOnce() -> T,
) -> (T, usize, usize) {
    use std::sync::atomic::Ordering::SeqCst;
    scanner::tests::disable_event_trace();
    let fds = scanner::tests::count_descriptors();
    if let Some(hook) = on_read {
        scanner::tests::on_read(move || {
            hook();
            Ok(())
        });
    }
    let result = run();
    (result, fds.peak.load(SeqCst), fds.live.load(SeqCst))
}
