//! Optional native CPU position/tint indexed draw. Root owns source admission.
//! No original frame/appearance or GPU skinning is inferred by this component.
#[path = "character/gpu.rs"]
mod gpu;
#[path = "character/plan.rs"]
mod plan;
// Optional typed API for the separately owned root consumer; remove when wired.
pub(crate) use gpu::CharacterStats;
pub(super) use gpu::{AllocationContext, CandidateReport, CharacterGpu};
#[cfg(test)]
pub(super) use gpu::{CharacterInstallFault, CharacterSnapshot};
pub(super) use plan::validate_camera;
pub(crate) use plan::validate_player_camera;
#[allow(unused_imports)]
pub(crate) use plan::{
    CharacterError, CharacterFrame, CharacterHandle, CharacterMeshInput, CharacterMeshPlan,
    CharacterPlan, CharacterPlanBytes,
};

/// Unknown idle errors give no completion evidence; freeing then would be unsafe.
pub(super) fn idle_classification(
    result: std::result::Result<(), ash::vk::Result>,
) -> std::result::Result<bool, ash::vk::Result> {
    match result {
        Ok(()) => Ok(false),
        Err(ash::vk::Result::ERROR_DEVICE_LOST) => Ok(true),
        Err(error) => Err(error),
    }
}
pub(super) fn idle_before_cleanup(result: std::result::Result<(), ash::vk::Result>) {
    use std::io::Write;
    match idle_classification(result) {
        Ok(false) => {}
        Ok(true) => {
            CLEANUP_DEVICE_LOSSES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let _ = writeln!(
                std::io::stderr(),
                "Renderer cleanup DEVICE_LOST: calibration failed; Vulkan destruction is permitted"
            );
        }
        Err(error) => {
            let _ = writeln!(
                std::io::stderr(),
                "Renderer cleanup completion unknown: {error:?}; abort before freeing pending resources"
            );
            std::process::abort();
        }
    }
}

// Drop cannot return an error. Preserve device loss first observed during teardown.
static CLEANUP_DEVICE_LOSSES: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
pub(super) fn cleanup_device_losses() -> usize {
    CLEANUP_DEVICE_LOSSES.load(std::sync::atomic::Ordering::Relaxed)
}
