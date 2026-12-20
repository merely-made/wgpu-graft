use thiserror::Error;

use crate::sync::SyncMechanism;

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum UnsupportedReason {
    CpuTransferUnavailable,
    GpuTransferUnavailable,
    PlatformNotImplemented,
    HostBackendUnavailable,
    HostBackendMismatch,
    NativeImportNotYetImplemented,
    VulkanDisjointDmabufNotSupported,
    VulkanDmabufExtensionNotEnabled,
    VulkanForeignQueueExtensionNotEnabled,
}

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum InteropError {
    #[error("GPU transfer failed ({gpu}); CPU fallback failed ({cpu})")]
    BothTransfersFailed {
        gpu: Box<InteropError>,
        cpu: Box<InteropError>,
    },
    #[error("unsupported interop path: {0:?}")]
    Unsupported(UnsupportedReason),

    #[error("backend mismatch: expected {expected}, found {actual}")]
    BackendMismatch {
        expected: &'static str,
        actual: &'static str,
    },

    #[error("invalid frame: {0}")]
    InvalidFrame(&'static str),

    #[error("GPU frame pool is busy")]
    GpuFramePoolBusy,

    #[error("unsupported synchronization mechanism: {0:?}")]
    UnsupportedSynchronization(SyncMechanism),

    #[error("normalization submission did not complete: {0}")]
    NormalizationCompletion(#[source] crate::wgpu::PollError),

    #[error("surfman interop failed: {0}")]
    Surfman(String),

    #[error("vulkan interop failed: {0}")]
    Vulkan(String),

    #[error("metal interop failed: {0}")]
    Metal(String),

    #[error("OpenGL interop failed: {0}")]
    OpenGl(String),

    #[error("D3D12 interop failed: {0}")]
    Dx12(String),

    #[error("ANGLE EGL interop failed: {0}")]
    Angle(String),
}
