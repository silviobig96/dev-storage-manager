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

#[cfg(target_os = "macos")]
#[path = "macos/runtime_providers.rs"]
mod runtime_providers;

impl MacOsAdapter {
    pub fn runtime_discovery(&self) -> Box<dyn dev_storage_core::scanner::RuntimeDiscovery> {
        #[cfg(target_os = "macos")]
        {
            Box::new(runtime_providers::NativeRuntimeProviders::default())
        }
        #[cfg(not(target_os = "macos"))]
        {
            Box::new(crate::scanner::UnsupportedFilesystem)
        }
    }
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

#[cfg(all(test, target_os = "macos"))]
pub fn fixture_runtime_adapter(
    home: std::path::PathBuf,
) -> Box<dyn dev_storage_core::scanner::RuntimeDiscovery> {
    Box::new(runtime_providers::NativeRuntimeProviders::fixture(home))
}

#[cfg(all(test, target_os = "macos"))]
pub struct RuntimeFixtureReceipt {
    pub peak_descriptors: usize,
    pub live_after_return: usize,
    pub excluded_target_accesses: usize,
    pub issued_calls: usize,
    pub candidate_bytes: usize,
    pub reserved_candidate_bytes: usize,
}

/// Summarize native events on the single fixture worker without retaining paths or a trace.
#[cfg(all(test, target_os = "macos"))]
pub fn fixture_runtime_scan_receipt<T>(
    hook: Option<Box<dyn FnOnce()>>,
    excluded_names: &'static [&'static [u8]],
    excluded_opens: &'static [&'static [u8]],
    run: impl FnOnce() -> T,
) -> (T, RuntimeFixtureReceipt) {
    use scanner::tests::Event;
    use std::{cell::Cell, rc::Rc};
    let calls = Rc::new(Cell::new(0));
    let excluded = Rc::new(Cell::new(0));
    let (issued, forbidden) = (calls.clone(), excluded.clone());
    scanner::tests::observe_events(move |event| {
        let violated = match event {
            Event::Call => {
                issued.set(issued.get() + 1);
                false
            }
            Event::OpenAt { name, .. } => {
                excluded_names.contains(&name.as_slice())
                    || excluded_opens.contains(&name.as_slice())
            }
            Event::MetadataAt { name, .. } => excluded_names.contains(&name.as_slice()),
            _ => false,
        };
        if violated {
            forbidden.set(forbidden.get() + 1);
        }
    });
    let (result, peak_descriptors, live_after_return) = fixture_scan_receipt(hook, run);
    let (candidate_bytes, reserved_candidate_bytes) =
        runtime_providers::tests::candidate_storage_bytes();
    (
        result,
        RuntimeFixtureReceipt {
            peak_descriptors,
            live_after_return,
            excluded_target_accesses: excluded.get(),
            issued_calls: calls.get(),
            candidate_bytes,
            reserved_candidate_bytes,
        },
    )
}
