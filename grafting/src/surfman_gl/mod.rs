// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

mod adapter;
mod surfman_frame_context;

#[cfg(any(target_os = "linux", target_os = "android"))]
mod linux;

#[cfg(target_vendor = "apple")]
mod metal;

#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "windows")]
mod windows_dx12_shared;

pub use adapter::select_adapter_matching_surfman_luid;
#[cfg(target_os = "windows")]
pub use adapter::select_adapter_matching_luid;

use std::cell::Cell;
use std::rc::Rc;

use dpi::PhysicalSize;

use crate::{
    FrameProducer, GlFramebufferSource, GlFramebufferSourceImpl, HostWgpuContext, ImportOptions,
    ImportedTexture, InteropBackend, InteropError, NativeFrame, NativeFrameKind,
    ProducerCapabilities, SyncMechanism, UnsupportedReason,
};

pub use surfman_frame_context::SurfmanFrameContext;
#[cfg(target_os = "linux")]
mod dmabuf_export;
#[cfg(target_os = "linux")]
pub use dmabuf_export::PendingDmaBufFrame;

pub struct SurfmanFrameProducer {
    context: Rc<SurfmanFrameContext>,
    size: Rc<Cell<PhysicalSize<u32>>>,
    generation: Cell<u64>,
    #[cfg(target_os = "windows")]
    angle_dx12_shared: Rc<windows_dx12_shared::AngleDx12SharedCache>,
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
struct SurfmanGlFrameSource {
    context: Rc<SurfmanFrameContext>,
    size: PhysicalSize<u32>,
    generation: u64,
    #[cfg(target_os = "windows")]
    angle_dx12_shared: Rc<windows_dx12_shared::AngleDx12SharedCache>,
}

impl SurfmanFrameProducer {
    /// Begin an immutable, top-left DMA-BUF snapshot of the current GL frame.
    /// The returned job polls completion without a CPU wait, and only hands
    /// over descriptors after producer rendering and the snapshot copy finish.
    #[cfg(target_os = "linux")]
    pub fn export_dmabuf_frame(&self) -> Result<PendingDmaBufFrame, InteropError> {
        let generation = self.generation.get().checked_add(1)
            .ok_or(InteropError::InvalidFrame("GL frame generation exhausted"))?;
        self.generation.set(generation);
        dmabuf_export::export(self.context.clone(), self.size.get(), generation)
    }
    pub fn new(context: Rc<SurfmanFrameContext>, initial_size: PhysicalSize<u32>) -> Self {
        Self {
            context,
            size: Rc::new(Cell::new(initial_size)),
            generation: Cell::new(0),
            #[cfg(target_os = "windows")]
            angle_dx12_shared: Rc::default(),
        }
    }

    pub fn context(&self) -> Rc<SurfmanFrameContext> {
        self.context.clone()
    }

    pub fn size(&self) -> PhysicalSize<u32> {
        self.size.get()
    }

    pub fn set_size(&self, size: PhysicalSize<u32>) {
        self.size.set(size);
    }

    /// Export the current frame as a cross-device D3D12 shared texture
    /// (Windows + ANGLE-D3D11 only). This slow compatibility path completes
    /// the GL blit synchronously and exports a new immutable allocation.
    ///
    /// For consumers that own their own wgpu DX12 device and only expose it on
    /// the render thread (so they cannot run the same-device GL import). Paint
    /// the webview first, then call this; open the returned handle on the
    /// consumer device with [`crate::import_dx12_shared_texture`]. The content is
    /// **bottom-left** origin `Rgba8Unorm` (flip on the consumer).
    #[cfg(target_os = "windows")]
    pub fn export_dx12_shared_texture(&self) -> Result<crate::Dx12SharedTexture, InteropError> {
        let device = self.context.device.borrow();
        let mut context = self.context.context.borrow_mut();
        device
            .make_context_current(&mut context)
            .map_err(|err| InteropError::Surfman(format!("{err:?}")))?;
        let size = self.size.get();
        let bound_fbo = checked_surface_fbo(&device, &context, size)?;
        windows_dx12_shared::export_current_frame(
            &device,
            &mut context,
            &self.context.glow_gl,
            bound_fbo,
            size,
            self.generation.get(),
        )
    }
}

impl FrameProducer for SurfmanFrameProducer {
    fn capabilities(&self) -> ProducerCapabilities {
        ProducerCapabilities {
            supported_frames: vec![NativeFrameKind::GlFramebufferSource],
        }
    }

    fn acquire_frame(&mut self) -> Result<NativeFrame, InteropError> {
        let next_generation = self.generation.get() + 1;
        self.generation.set(next_generation);

        Ok(NativeFrame::GlFramebufferSource(GlFramebufferSource::new(
            self.size.get(),
            next_generation,
            SyncMechanism::None,
            Rc::new(SurfmanGlFrameSource {
                context: self.context.clone(),
                size: self.size.get(),
                generation: next_generation,
                #[cfg(target_os = "windows")]
                angle_dx12_shared: self.angle_dx12_shared.clone(),
            }),
        )))
    }
}

fn checked_surface_fbo(
    device: &surfman::Device,
    context: &surfman::Context,
    size: PhysicalSize<u32>,
) -> Result<u32, InteropError> {
    let surface = device
        .context_surface_info(context)
        .map_err(|error| InteropError::Surfman(format!("query bound Surfman surface: {error:?}")))?
        .ok_or(InteropError::InvalidFrame("no bound Surfman surface to import"))?;
    if u32::try_from(surface.size.width).ok() != Some(size.width)
        || u32::try_from(surface.size.height).ok() != Some(size.height)
    {
        return Err(InteropError::InvalidFrame(
            "Surfman surface changed size before import",
        ));
    }
    Ok(surface.framebuffer_object.map_or(0, |fbo| fbo.0.get()))
}

impl GlFramebufferSourceImpl for SurfmanGlFrameSource {
    fn read_cpu(&self, _frame: &GlFramebufferSource) -> Result<crate::CpuRgbaFrame, InteropError> {
        self.context
            .make_current()
            .map_err(|e| InteropError::Surfman(format!("{e:?}")))?;
        let fbo = checked_surface_fbo(
            &self.context.device.borrow(),
            &self.context.context.borrow(),
            self.size,
        )?;
        crate::CpuRgbaFrame::read_gl(&self.context.glow_gl, fbo, self.size, self.generation)
    }

    fn import_into(
        &self,
        _frame: &GlFramebufferSource,
        host: &HostWgpuContext,
        _options: &ImportOptions,
    ) -> Result<ImportedTexture, InteropError> {
        match host.backend {
            #[cfg(any(target_os = "linux", target_os = "android"))]
            InteropBackend::Vulkan => linux::import_current_frame(self, _frame, host, _options),

            #[cfg(target_os = "windows")]
            InteropBackend::Vulkan => windows::import_current_frame(self, _frame, host, _options),

            #[cfg(target_vendor = "apple")]
            InteropBackend::Metal => metal::import_current_frame(self, _frame, host, _options),

            #[cfg(target_os = "windows")]
            InteropBackend::Dx12 => {
                windows::import_current_frame_dx12(self, _frame, host)
            }

            #[cfg(not(target_os = "windows"))]
            InteropBackend::Dx12 => Err(InteropError::Unsupported(
                UnsupportedReason::PlatformNotImplemented,
            )),
            InteropBackend::Unknown => Err(InteropError::Unsupported(
                UnsupportedReason::HostBackendUnavailable,
            )),
            _ => Err(InteropError::Unsupported(
                UnsupportedReason::HostBackendMismatch,
            )),
        }
    }

    #[cfg(target_os = "windows")]
    fn import_with_host_read(
        &self,
        frame: &GlFramebufferSource,
        host: &HostWgpuContext,
        options: &ImportOptions,
        read: &mut dyn FnMut(ImportedTexture, bool) -> Result<ImportedTexture, InteropError>,
    ) -> Result<ImportedTexture, InteropError> {
        if host.backend == InteropBackend::Dx12 {
            windows::import_dx12_with_host_read(self, frame, host, options, read)
        } else {
            read(self.import_into(frame, host, options)?, false)
        }
    }
}
