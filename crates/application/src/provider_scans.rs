use dev_storage_core::scanner::{
    DeveloperToolsResult, ScanControl, ScanMode, ScanProgress, ScanReport,
};

/// Rust-only worker seam. The coordinator owns the timer, reservation and publication limits.
pub trait DeveloperToolsScanRunner: Send + Sync {
    fn run(
        &self,
        mode: ScanMode,
        control: &ScanControl,
        publish: &mut dyn FnMut(ScanProgress, DeveloperToolsResult),
    ) -> (ScanReport, DeveloperToolsResult);
}
