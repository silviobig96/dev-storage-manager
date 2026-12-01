//! Public adapter boundary re-exports the core's metadata-only cursor contracts.
pub use dev_storage_core::scanner::{ScanDirectory, ScanFilesystem, ScanIoControl, ScanIoError};

#[cfg(not(target_os = "macos"))]
pub(crate) struct UnsupportedFilesystem;

#[cfg(not(target_os = "macos"))]
impl ScanFilesystem for UnsupportedFilesystem {
    fn anchor_root(
        &self,
        _: &dev_storage_core::scanner::ScanRoot,
        _: Option<&mut dev_storage_core::scanner::DiscoveryBudget>,
        control: &dyn ScanIoControl,
    ) -> Result<Box<dyn ScanDirectory>, ScanIoError> {
        control.checkpoint().map_err(ScanIoError::Stopped)?;
        Err(ScanIoError::Diagnostic(
            dev_storage_core::scanner::ScanDiagnosticCode::UnsupportedFilesystem,
        ))
    }
}

#[cfg(not(target_os = "macos"))]
impl dev_storage_core::scanner::ProviderDiscovery for UnsupportedFilesystem {
    fn probe(
        &self,
        _: dev_storage_core::providers::ProviderRootId,
        control: &dev_storage_core::scanner::ScanControl,
        _: &mut dev_storage_core::scanner::DiscoveryBudget,
    ) -> Result<dev_storage_core::scanner::ProviderProbe, dev_storage_core::scanner::StopReason>
    {
        control.checkpoint()?;
        Ok(dev_storage_core::scanner::ProviderProbe::Unavailable(
            dev_storage_core::scanner::ScanDiagnosticCode::UnsupportedFilesystem,
        ))
    }
}

#[cfg(not(target_os = "macos"))]
impl dev_storage_core::scanner::RuntimeDiscovery for UnsupportedFilesystem {
    fn discover(
        &self,
        control: &dev_storage_core::scanner::ScanControl,
        _: &mut dev_storage_core::scanner::DiscoveryBudget,
        diagnostics: &mut dev_storage_core::scanner::ScanDiagnostics,
    ) -> dev_storage_core::scanner::RuntimeDiscoveryReport {
        use dev_storage_core::{providers::*, scanner::*};
        let mut stop_reason = control.checkpoint().err();
        let locations = RuntimeLayout::ALL.map(|layout| {
            let outcome = if stop_reason.is_some() {
                RuntimeLocationOutcome::NotAttempted
            } else {
                stop_reason = diagnostics
                    .record_runtime_layout(
                        layout,
                        ScanDiagnosticCode::UnsupportedFilesystem,
                        DiagnosticSeverity::Warning,
                    )
                    .err();
                RuntimeLocationOutcome::Unavailable
            };
            RuntimeDiscoveryLocation {
                outcome,
                counts: RuntimeLocationCounts::default(),
            }
        });
        RuntimeDiscoveryReport {
            locations,
            proofs: vec![],
            stop_reason,
        }
    }
}
