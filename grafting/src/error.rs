// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use thiserror::Error;

use crate::sync::SyncMechanism;

/// Why a particular interop path is not available.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum UnsupportedReason {
    /// This producer supplied only a GPU handle and no CPU reader.
    CpuTransferUnavailable,
    /// This producer supplied bytes rather than a shareable GPU frame.
    GpuTransferUnavailable,
    /// The platform code path exists but has not been implemented yet.
    PlatformNotImplemented,
    /// No wgpu backend could be detected on the host device.
    HostBackendUnavailable,
    /// The frame type requires a different wgpu backend than the host is using
    /// (e.g. `VulkanExternalImage` on a Metal device).
    HostBackendMismatch,
    /// A native frame variant (e.g. `VulkanExternalImage`) is defined in the
    /// API but the corresponding import logic is not yet implemented.
    NativeImportNotYetImplemented,
    /// The DMABUF planes refer to independent kernel allocations. Graft
    /// currently supports shared-fd multi-plane layouts; disjoint allocations
    /// require Vulkan disjoint image binding and are rejected explicitly.
    VulkanDisjointDmabufNotSupported,
    /// The wgpu Vulkan device was not constructed with the base DMABUF
    /// extension set enabled, including `VK_EXT_image_drm_format_modifier`,
    /// so external image creation would fail.
    /// On Linux, use `vulkan_dmabuf::create_dmabuf_host_context` to obtain a
    /// device with the required extensions.
    VulkanDmabufExtensionNotEnabled,
    /// The imported image belongs to a non-Vulkan producer, but the host
    /// device lacks `VK_EXT_queue_family_foreign`. On Linux, construct the
    /// unified wgpu device with `vulkan_dmabuf::create_dmabuf_host_context`.
    VulkanForeignQueueExtensionNotEnabled,
}

/// Errors that can occur during frame import or synchronization.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum InteropError {
    #[error("GPU transfer failed ({gpu}); CPU fallback failed ({cpu})")]
    BothTransfersFailed {
        gpu: Box<InteropError>,
        cpu: Box<InteropError>,
    },
    /// The requested interop path is not supported for the given reason.
    #[error("unsupported interop path: {0:?}")]
    Unsupported(UnsupportedReason),

    /// The wgpu backend on the host device does not match what the frame
    /// source requires.
    #[error("backend mismatch: expected {expected}, found {actual}")]
    BackendMismatch {
        expected: &'static str,
        actual: &'static str,
    },

    /// The frame data is invalid (e.g. a zero-valued FBO id).
    #[error("invalid frame: {0}")]
    InvalidFrame(&'static str),

    /// A bounded GPU frame pool is still in use; retry on a later frame.
    #[error("GPU frame pool is busy")]
    GpuFramePoolBusy,

    /// The synchronizer received a [`SyncMechanism`] it does not handle.
    #[error("unsupported synchronization mechanism: {0:?}")]
    UnsupportedSynchronization(SyncMechanism),

    /// A diagnostic GPU completion wait failed or timed out.
    #[error("normalization submission did not complete: {0}")]
    NormalizationCompletion(#[source] crate::wgpu::PollError),

    /// A surfman-level error occurred while preparing the frame.
    #[error("surfman interop failed: {0}")]
    Surfman(String),

    /// A Vulkan API call failed during import.
    #[error("vulkan interop failed: {0}")]
    Vulkan(String),

    /// A Metal API call failed during import.
    #[error("metal interop failed: {0}")]
    Metal(String),

    /// A GL API call failed during import.
    #[error("OpenGL interop failed: {0}")]
    OpenGl(String),

    /// A D3D12 or DXGI API call failed during import.
    #[error("D3D12 interop failed: {0}")]
    Dx12(String),

    /// An ANGLE EGL API call failed during D3D11 share-handle import.
    #[error("ANGLE EGL interop failed: {0}")]
    Angle(String),
}
