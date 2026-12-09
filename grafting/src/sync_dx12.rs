// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! D3D12 explicit fence synchronizer for cross-API texture handoff.
//!
//! Pairs a wgpu D3D12 consumer with a separate D3D11/D3D12 producer via a
//! `D3D12_FENCE_FLAG_SHARED` fence:
//!
//! 1. The synchronizer creates a shared fence on the wgpu D3D12 device and
//!    exports an NT handle via [`ID3D12Device::CreateSharedHandle`].
//! 2. The producer opens its own reference to the fence
//!    (`ID3D11Device5::OpenSharedFence` for D3D11 producers,
//!    `ID3D12Device::OpenSharedHandle` for D3D12 producers) using
//!    [`Dx12FenceSynchronizer::shared_handle`].
//! 3. Per frame, the producer asks for the next signal value via
//!    [`Dx12FenceSynchronizer::advance`], renders, and signals the fence at
//!    that value on its own command queue / immediate context.
//! 4. The synchronizer's `producer_complete` queues
//!    [`ID3D12CommandQueue::Wait`] on the wgpu D3D12 queue, gating any
//!    subsequent submit on the producer reaching the latest advanced value.
//!
//! D3D12 queue waits are queue-level and persist across submits, so the
//! `producer_complete` injection point is correct even when multiple frames
//! are imported before a single render submit.

use std::{
    os::windows::io::{AsHandle, BorrowedHandle, FromRawHandle, OwnedHandle},
    sync::atomic::{AtomicU64, Ordering},
};

use windows::Win32::{
    Foundation::GENERIC_ALL,
    Graphics::Direct3D12::{
        D3D12_FENCE_FLAG_SHARED, ID3D12CommandQueue, ID3D12Device, ID3D12Fence,
    },
};

use crate::{
    HostWgpuContext, ImportedTexture, InteropBackend, InteropError, InteropSynchronizer,
    NativeFrame, SyncMechanism,
};

/// Synchronizer that uses a shared D3D12 fence to gate consumer submits on
/// producer rendering completion.
///
/// Construct one per [`HostWgpuContext`] (i.e. per wgpu D3D12 device) and
/// reuse it across frames. Pass the shared NT handle to the producer once at
/// startup; call [`advance`](Self::advance) before each frame to obtain the
/// fence value the producer should signal at.
pub struct Dx12FenceSynchronizer {
    fence: ID3D12Fence,
    queue: ID3D12CommandQueue,
    shared_handle: OwnedHandle,
    next_value: AtomicU64,
}

// SAFETY: ID3D12Fence and ID3D12CommandQueue are free-threaded COM objects,
// the handle is only read, and the counter is atomic.
unsafe impl Send for Dx12FenceSynchronizer {}
// SAFETY: ID3D12Fence and ID3D12CommandQueue are free-threaded COM objects,
// the handle is only read, and the counter is atomic.
unsafe impl Sync for Dx12FenceSynchronizer {}

impl Dx12FenceSynchronizer {
    /// Create a new shared fence on the host's wgpu D3D12 device and export
    /// an NT handle for the producer.
    ///
    /// Returns [`InteropError::BackendMismatch`] if `host.backend` is not
    /// [`InteropBackend::Dx12`].
    pub fn new(host: &HostWgpuContext) -> Result<Self, InteropError> {
        if host.backend != InteropBackend::Dx12 {
            return Err(InteropError::BackendMismatch {
                expected: "Dx12",
                actual: "non-Dx12",
            });
        }

        // SAFETY: the HAL device and queue are borrowed only to clone their COM
        // references; the fence and its shared handle created here are owned by
        // the synchronizer.
        let (fence, queue, shared_handle) = unsafe {
            let hal_device = host.device.as_hal::<wgpu::wgc::api::Dx12>().ok_or(
                InteropError::BackendMismatch {
                    expected: "Dx12",
                    actual: "non-Dx12",
                },
            )?;
            let d3d_device: ID3D12Device = hal_device.raw_device().clone();
            drop(hal_device);

            let hal_queue = host.queue.as_hal::<wgpu::wgc::api::Dx12>().ok_or(
                InteropError::BackendMismatch {
                    expected: "Dx12",
                    actual: "non-Dx12",
                },
            )?;
            let queue: ID3D12CommandQueue = hal_queue.as_raw().clone();
            drop(hal_queue);

            let fence: ID3D12Fence = d3d_device
                .CreateFence::<ID3D12Fence>(0, D3D12_FENCE_FLAG_SHARED)
                .map_err(|err| InteropError::Dx12(format!("CreateFence: {}", err)))?;

            let shared_handle = d3d_device
                .CreateSharedHandle(&fence, None, GENERIC_ALL.0, None)
                .map_err(|err| InteropError::Dx12(format!("CreateSharedHandle: {}", err)))?;

            let shared_handle = OwnedHandle::from_raw_handle(shared_handle.0);
            (fence, queue, shared_handle)
        };

        Ok(Self {
            fence,
            queue,
            shared_handle,
            next_value: AtomicU64::new(0),
        })
    }

    /// A borrowed view of the shared NT handle for the producer's `OpenSharedFence` /
    /// `OpenSharedHandle` call.
    ///
    /// The returned view cannot outlive this synchronizer. A producer that
    /// needs to retain the handle beyond this call must duplicate it or open
    /// its COM fence reference first, then release the borrowed handle.
    pub fn shared_handle(&self) -> BorrowedHandle<'_> {
        self.shared_handle.as_handle()
    }

    /// Increment the fence counter and return the new value. The producer
    /// should signal the fence at this value after its render work is
    /// recorded.
    ///
    /// The synchronizer's [`producer_complete`](InteropSynchronizer::producer_complete)
    /// will queue a `Wait` on the wgpu D3D12 queue at the latest advanced
    /// value before any subsequent submit.
    pub fn advance(&self) -> u64 {
        self.next_value.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// The current fence value (highest value returned by
    /// [`advance`](Self::advance), or 0 if `advance` has not been called).
    pub fn current_value(&self) -> u64 {
        self.next_value.load(Ordering::SeqCst)
    }
}

impl InteropSynchronizer for Dx12FenceSynchronizer {
    fn producer_complete(
        &self,
        frame: &NativeFrame,
        mechanism: SyncMechanism,
    ) -> Result<(), InteropError> {
        match mechanism {
            SyncMechanism::ExplicitFence => {
                // Prefer the per-frame fence value carried in
                // `Dx12SharedTexture.fence_value` (the canonical channel for
                // producers that maintain their own fence counter). Fall back
                // to this synchronizer's internal counter for callers that
                // use `Dx12FenceSynchronizer::advance()` directly.
                let value = match frame {
                    NativeFrame::Dx12SharedTexture(dx_frame) if dx_frame.fence_value > 0 => {
                        dx_frame.fence_value
                    }
                    _ => self.next_value.load(Ordering::SeqCst),
                };
                if value == 0 {
                    // No fence value yet (no advance() and no per-frame value);
                    // treat as no-op rather than waiting on something the
                    // producer hasn't signalled.
                    return Ok(());
                }
                // SAFETY: `queue` and `fence` are live COM references held by the synchronizer;
                // Wait only enqueues a GPU-side wait on the producer's value.
                unsafe {
                    self.queue
                        .Wait(&self.fence, value)
                        .map_err(|err| InteropError::Dx12(format!("Wait: {}", err)))?;
                }
                Ok(())
            }
            SyncMechanism::None | SyncMechanism::ImplicitGlFlush => Ok(()),
            other => Err(InteropError::UnsupportedSynchronization(other)),
        }
    }

    fn consumer_ready(
        &self,
        _texture: &ImportedTexture,
        mechanism: SyncMechanism,
    ) -> Result<(), InteropError> {
        match mechanism {
            SyncMechanism::None
            | SyncMechanism::ImplicitGlFlush
            | SyncMechanism::ExplicitFence => Ok(()),
            other => Err(InteropError::UnsupportedSynchronization(other)),
        }
    }
}
