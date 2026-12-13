// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

#![doc = include_str!("README.md")]

use std::{cell::RefCell, rc::Rc};

use crate::{
    FrameProducer, HostWgpuContext, ImportOptions, ImportedTexture, InteropError, TextureImporter,
    WgpuTextureImporter,
    surfman_gl::{SurfmanFrameContext, SurfmanFrameProducer, select_adapter_matching_surfman_luid},
};
use dpi::PhysicalSize;
use euclid::default::Size2D;
use surfman::{Connection, Device, SurfaceType, chains::SwapChain};

pub use crate::DiagnosticGpuSync;

#[cfg(all(target_os = "linux", feature = "servo"))]
mod native_dmabuf;
#[cfg(all(target_os = "linux", feature = "servo"))]
pub use native_dmabuf::ServoDmaBufAdapter;

#[cfg(feature = "servo")]
pub mod producer;
#[cfg(feature = "servo")]
pub use producer::*;
/// The Servo this crate is built against, so hosts never name its revision.
#[cfg(feature = "servo")]
pub use servo;

// Opt-in observation only: no readback, completion wait or synchronization change.
fn resize_trace_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("GRAFT_SERVO_RESIZE_TRACE").as_deref() == Ok("1"))
}

#[cfg(feature = "servo")]
pub use image;
#[cfg(feature = "servo")]
use servo::{DeviceIntRect, RenderingContext};
#[cfg(feature = "servo")]
use surfman::{Surface, SurfaceTexture, chains::PreserveBuffer};

pub struct ServoWgpuRenderingContext {
    frame_producer: RefCell<SurfmanFrameProducer>,
    swap_chain: SwapChain<Device>,
}

impl Drop for ServoWgpuRenderingContext {
    fn drop(&mut self) {
        let surfman_rendering_info = self.frame_producer.borrow().context();
        let device = &mut surfman_rendering_info.device.borrow_mut();
        let context = &mut surfman_rendering_info.context.borrow_mut();
        let _ = self.swap_chain.destroy(device, context);
    }
}

impl ServoWgpuRenderingContext {
    /// Swap the pre-present snapshot's source without waiting for GL completion.
    /// The native DMA-BUF hook owns its snapshot and polls a separate GL fence.
    #[cfg(all(target_os = "linux", feature = "servo"))]
    fn present_without_wait(&self) {
        let info = self.frame_producer.borrow().context();
        let mut device = info.device.borrow_mut();
        let mut context = info.context.borrow_mut();
        let _ = self
            .swap_chain
            .swap_buffers(&mut *device, &mut *context, PreserveBuffer::No);
    }
    /// Create a rendering context on surfman's default GPU. Use this for the
    /// CPU readback path, which routes frames through the CPU and does not need
    /// the surfman GPU to match any host wgpu device.
    pub fn new(size: PhysicalSize<u32>) -> Result<Self, surfman::Error> {
        let connection = Connection::new()?;
        let adapter = connection.create_adapter()?;
        Self::from_connection_adapter(connection, adapter, size)
    }

    /// Create a rendering context whose surfman/ANGLE GPU matches `wgpu_device`'s
    /// GPU (by LUID). **Required for the zero-copy GPU import path on multi-GPU
    /// hosts:** the shared D3D11 handle only works when surfman/ANGLE and the
    /// host wgpu device live on the same physical GPU — otherwise the cross-GPU
    /// read garbles (flicker). The host wgpu device must be DX12 (the LUID match
    /// uses the DX12 adapter LUID).
    pub fn new_for_device(
        size: PhysicalSize<u32>,
        wgpu_device: &wgpu::Device,
    ) -> Result<Self, InteropError> {
        let connection = Connection::new()
            .map_err(|err| InteropError::Surfman(format!("Connection::new failed: {err:?}")))?;
        let adapter = select_adapter_matching_surfman_luid(&connection, wgpu_device)?;
        Self::from_connection_adapter(connection, adapter, size)
            .map_err(|err| InteropError::Surfman(format!("{err:?}")))
    }

    /// Create a rendering context whose surfman/ANGLE GPU is the one with this
    /// DXGI adapter LUID. For hosts that render with their own Direct3D 11
    /// device rather than wgpu and open
    /// [`current_dx12_shared_texture`](Self::current_dx12_shared_texture) on
    /// it: the shared handle only works when both sides are on one GPU.
    #[cfg(target_os = "windows")]
    pub fn new_for_adapter_luid(
        size: PhysicalSize<u32>,
        luid_low: u32,
        luid_high: i32,
    ) -> Result<Self, InteropError> {
        let connection = Connection::new()
            .map_err(|err| InteropError::Surfman(format!("Connection::new failed: {err:?}")))?;
        let adapter =
            crate::surfman_gl::select_adapter_matching_luid(&connection, luid_low, luid_high)?;
        Self::from_connection_adapter(connection, adapter, size)
            .map_err(|err| InteropError::Surfman(format!("{err:?}")))
    }

    fn from_connection_adapter(
        connection: Connection,
        adapter: surfman::Adapter,
        size: PhysicalSize<u32>,
    ) -> Result<Self, surfman::Error> {
        let surfman_rendering_info = Rc::new(SurfmanFrameContext::new(&connection, &adapter)?);

        let surfman_size = Size2D::new(size.width as i32, size.height as i32);
        let surface =
            surfman_rendering_info.create_surface(SurfaceType::Generic { size: surfman_size })?;

        surfman_rendering_info.bind_surface(surface)?;
        surfman_rendering_info.make_current()?;

        let swap_chain = surfman_rendering_info.create_attached_swap_chain()?;

        Ok(Self {
            frame_producer: RefCell::new(SurfmanFrameProducer::new(surfman_rendering_info, size)),
            swap_chain,
        })
    }

    pub fn acquire_native_frame(&self) -> Result<crate::NativeFrame, InteropError> {
        let frame = self.frame_producer.borrow_mut().acquire_frame()?;
        if resize_trace_enabled() {
            self.trace_surface("acquire-native");
            if let crate::NativeFrame::GlFramebufferSource(source) = &frame {
                eprintln!(
                    "[servo-resize-trace] acquisition_generation={} declared={:?}",
                    source.generation(),
                    source.size()
                );
            }
        }
        Ok(frame)
    }

    fn trace_surface(&self, phase: &str) {
        if !resize_trace_enabled() {
            return;
        }
        let info = self.frame_producer.borrow().context();
        let device = info.device.borrow();
        let context = info.context.borrow();
        let actual = device.context_surface_info(&context).map(|surface| {
            surface.map(|surface| (surface.id, surface.size, surface.framebuffer_object))
        });
        eprintln!(
            "[servo-resize-trace] phase={phase} context={:p} logical={:?} actual={actual:?}",
            Rc::as_ptr(&info),
            self.size()
        );
    }

    /// Export the current frame as a cross-device D3D12 shared texture
    /// (Windows + ANGLE-D3D11 only).
    ///
    /// For consumers that own their own wgpu DX12 device and only expose it on
    /// the render thread, so they cannot run the in-process GL import (e.g. the
    /// iced `shader` widget, whose primitive must be `Send`). Paint the webview
    /// first, then call this; open the returned handle on the consumer device
    /// with [`crate::import_dx12_shared_texture`]. The content is
    /// **bottom-left** origin `Rgba8Unorm` (flip on the consumer).
    #[cfg(target_os = "windows")]
    pub fn current_dx12_shared_texture(&self) -> Result<crate::Dx12SharedTexture, InteropError> {
        self.frame_producer.borrow().export_dx12_shared_texture()
    }

    pub fn size(&self) -> PhysicalSize<u32> {
        self.frame_producer.borrow().size()
    }

    /// Resize the surfman rendering context directly.
    ///
    /// Embedders driving a `servo::WebView` should resize through
    /// [`servo::WebView::resize`] instead, which resizes this context *and*
    /// updates the webview rect + document view. Calling this first makes
    /// Servo's `resize_rendering_context` early-return before it updates the
    /// rect, pinning the page to its previous size. Use this only for the CPU
    /// readback path or other non-WebView consumers.
    pub fn resize_viewport(&self, size: PhysicalSize<u32>) {
        let surfman_rendering_info = self.frame_producer.borrow().context();
        if self.frame_producer.borrow().size() == size {
            return;
        }
        self.frame_producer.borrow().set_size(size);
        let mut device = surfman_rendering_info.device.borrow_mut();
        let mut context = surfman_rendering_info.context.borrow_mut();
        let size = euclid::default::Size2D::new(size.width as i32, size.height as i32);
        let result = self.swap_chain.resize(&mut *device, &mut *context, size);
        if resize_trace_enabled() {
            let actual = device
                .context_surface_info(&context)
                .map(|surface| surface.map(|surface| (surface.id, surface.size)));
            eprintln!(
                "[servo-resize-trace] resize-viewport requested={size:?} result={result:?} actual={actual:?}"
            );
        }
    }

    /// Read the full current frame as a CPU-side RGBA image.
    ///
    /// Returns `None` if the frame is not available (e.g. no surface bound yet).
    pub fn read_full_frame(&self) -> Option<image::RgbaImage> {
        let size = self.size();
        self.frame_producer.borrow().context().read_to_image_region(
            0,
            0,
            size.width as i32,
            size.height as i32,
        )
    }
}

#[cfg(feature = "servo")]
impl RenderingContext for ServoWgpuRenderingContext {
    fn prepare_for_rendering(&self) {
        self.trace_surface("prepare-for-rendering");
        self.frame_producer
            .borrow()
            .context()
            .prepare_for_rendering();
    }

    fn read_to_image(&self, source_rectangle: DeviceIntRect) -> Option<image::RgbaImage> {
        self.frame_producer.borrow().context().read_to_image_region(
            source_rectangle.min.x,
            source_rectangle.min.y,
            source_rectangle.width(),
            source_rectangle.height(),
        )
    }

    fn size(&self) -> PhysicalSize<u32> {
        self.frame_producer.borrow().size()
    }

    fn resize(&self, size: PhysicalSize<u32>) {
        let surfman_rendering_info = self.frame_producer.borrow().context();
        if self.frame_producer.borrow().size() == size {
            return;
        }

        self.trace_surface("before-resize");
        self.frame_producer.borrow().set_size(size);

        let mut device = surfman_rendering_info.device.borrow_mut();
        let mut context = surfman_rendering_info.context.borrow_mut();
        let size = Size2D::new(size.width as i32, size.height as i32);
        let result = self.swap_chain.resize(&mut *device, &mut *context, size);
        if resize_trace_enabled() {
            let actual = device
                .context_surface_info(&context)
                .map(|surface| surface.map(|surface| (surface.id, surface.size)));
            eprintln!(
                "[servo-resize-trace] resize requested={size:?} result={result:?} actual={actual:?}"
            );
        }
    }

    fn present(&self) {
        // Capturing/importing contexts obtain the current rendered frame
        // before this swap. Pinned Servo clears the entire rendering context
        // and renders with buffer_age=0 on every paint, so the next back buffer
        // does not need previous pixels preserved. Surfman's ANGLE backend
        // identifies both pbuffers by the default FBO, making its preservation
        // blit invalid on this backend. Keep GL completion after the swap so
        // producer work completes before returning the captured/imported frame.
        let info = self.frame_producer.borrow().context();
        {
            let mut device = info.device.borrow_mut();
            let mut context = info.context.borrow_mut();
            let result =
                self.swap_chain
                    .swap_buffers(&mut *device, &mut *context, PreserveBuffer::No);
            if resize_trace_enabled() {
                let actual = device
                    .context_surface_info(&context)
                    .map(|surface| surface.map(|surface| (surface.id, surface.size)));
                eprintln!("[servo-resize-trace] swap result={result:?} actual={actual:?}");
            }
        }
        info.gleam_gl.finish();
    }

    fn make_current(&self) -> Result<(), surfman::Error> {
        self.frame_producer.borrow().context().make_current()
    }

    fn gleam_gl_api(&self) -> Rc<dyn gleam::gl::Gl> {
        self.frame_producer.borrow().context().gleam_gl.clone()
    }

    fn glow_gl_api(&self) -> std::sync::Arc<glow::Context> {
        self.frame_producer.borrow().context().glow_gl.clone()
    }

    fn create_texture(&self, surface: Surface) -> Option<(SurfaceTexture, u32, Size2D<i32>)> {
        self.frame_producer
            .borrow()
            .context()
            .create_texture(surface)
    }

    fn destroy_texture(&self, surface_texture: SurfaceTexture) -> Option<Surface> {
        self.frame_producer
            .borrow()
            .context()
            .destroy_texture(surface_texture)
    }

    fn connection(&self) -> Option<Connection> {
        self.frame_producer.borrow().context().connection()
    }

    fn adapter(&self) -> Option<surfman::Adapter> {
        // Servo 0.9 uses this exact pair for WebGL external images. The
        // default (None) disables WebGL even when GL import is working.
        let context = self.frame_producer.borrow().context();
        Some(context.device.borrow().adapter())
    }
}

/// A [`RenderingContext`] wrapper that captures a CPU copy of each frame
/// immediately before the swap-chain `present()` flip — the only point where
/// the rendered back-buffer is still bound to the GL context.
///
/// Call [`CapturingRenderingContext::take_frame`] after [`servo::WebView::paint`]
/// to obtain the most-recently rendered frame as an [`image::RgbaImage`].
#[cfg(feature = "servo")]
pub struct CapturingRenderingContext {
    inner: Rc<ServoWgpuRenderingContext>,
    last_frame: RefCell<Option<image::RgbaImage>>,
}

#[cfg(feature = "servo")]
impl CapturingRenderingContext {
    pub fn new(inner: Rc<ServoWgpuRenderingContext>) -> Self {
        Self {
            inner,
            last_frame: RefCell::new(None),
        }
    }

    /// Returns the last frame captured during `present()`, replacing the stored
    /// value with `None` so repeated calls without a new paint return `None`.
    pub fn take_frame(&self) -> Option<image::RgbaImage> {
        self.last_frame.borrow_mut().take()
    }

    pub fn size(&self) -> PhysicalSize<u32> {
        self.inner.size()
    }

    pub fn resize(&self, size: PhysicalSize<u32>) {
        self.inner.resize(size);
    }
}

#[cfg(feature = "servo")]
impl RenderingContext for CapturingRenderingContext {
    fn prepare_for_rendering(&self) {
        self.inner.prepare_for_rendering();
    }

    fn read_to_image(&self, source_rectangle: DeviceIntRect) -> Option<image::RgbaImage> {
        self.inner.read_to_image(source_rectangle)
    }

    fn size(&self) -> PhysicalSize<u32> {
        self.inner.size()
    }

    fn resize(&self, size: PhysicalSize<u32>) {
        self.inner.resize(size);
    }

    /// Captures the rendered back-buffer **before** handing off to the swap chain.
    fn present(&self) {
        // Drain GL errors left by Servo's rendering — read_framebuffer_to_image
        // checks get_error() and returns None on *any* pending error, even ones
        // from the producer, not just from read_pixels.
        let gl = self.inner.gleam_gl_api();
        while gl.get_error() != gleam::gl::NO_ERROR {}

        // Read while the rendered frame is still bound to the context.
        let frame = self.inner.read_full_frame();
        *self.last_frame.borrow_mut() = frame;
        self.inner.present();
    }

    fn make_current(&self) -> Result<(), surfman::Error> {
        self.inner.make_current()
    }

    fn gleam_gl_api(&self) -> Rc<dyn gleam::gl::Gl> {
        self.inner.gleam_gl_api()
    }

    fn glow_gl_api(&self) -> std::sync::Arc<glow::Context> {
        self.inner.glow_gl_api()
    }

    fn create_texture(&self, surface: Surface) -> Option<(SurfaceTexture, u32, Size2D<i32>)> {
        self.inner.create_texture(surface)
    }

    fn destroy_texture(&self, surface_texture: SurfaceTexture) -> Option<Surface> {
        self.inner.destroy_texture(surface_texture)
    }

    fn connection(&self) -> Option<Connection> {
        self.inner.connection()
    }

    fn adapter(&self) -> Option<surfman::Adapter> {
        self.inner.adapter()
    }
}

/// A [`RenderingContext`] that imports each rendered frame into a host
/// `wgpu::Texture` **inside `present()`, before the swap-chain flip** — the
/// only moment the freshly-rendered back-buffer is still the current surface.
///
/// Importing *after* `present()` (post-swap) reads the wrong buffer of the
/// double-buffered attached swap chain, which alternates blank/stale content
/// and causes flicker. This mirrors how [`CapturingRenderingContext`] reads for
/// the CPU path. GPU transfer avoids CPU readback; the default may instead
/// read the producer framebuffer if GPU sharing fails.
///
/// Call [`ImportingRenderingContext::take_imported`] after
/// [`servo::WebView::paint`] and an explicit call to this context's
/// [`RenderingContext::present`] to obtain the most-recently imported frame.
#[cfg(feature = "servo")]
pub struct ImportingRenderingContext {
    inner: Rc<ServoWgpuRenderingContext>,
    importer: WgpuTextureImporter,
    options: ImportOptions,
    last_texture: RefCell<Option<ImportedTexture>>,
    transfer_path: std::cell::Cell<Option<crate::TransferPath>>,
    last_error: RefCell<Option<InteropError>>,
    diagnostic_failed: std::cell::Cell<bool>,
}

#[cfg(feature = "servo")]
impl ImportingRenderingContext {
    pub fn new(inner: Rc<ServoWgpuRenderingContext>, importer: WgpuTextureImporter) -> Self {
        Self::with_options(inner, importer, ImportOptions::default())
    }

    /// Create an importing hook with explicit import and diagnostic options.
    pub fn with_options(
        inner: Rc<ServoWgpuRenderingContext>,
        importer: WgpuTextureImporter,
        options: ImportOptions,
    ) -> Self {
        Self {
            inner,
            importer,
            options,
            last_texture: RefCell::new(None),
            transfer_path: std::cell::Cell::new(None),
            last_error: RefCell::new(None),
            diagnostic_failed: std::cell::Cell::new(false),
        }
    }

    /// Returns the frame imported during the last `present()`, clearing it so
    /// repeated calls without a new paint return `None`.
    pub fn take_imported(&self) -> Option<ImportedTexture> {
        let imported = self.last_texture.borrow_mut().take();
        if resize_trace_enabled() {
            if let Some(frame) = &imported {
                eprintln!(
                    "[servo-resize-trace] handoff generation={} declared={:?} texture={:?}",
                    frame.generation,
                    frame.size,
                    frame.texture.size()
                );
            }
        }
        imported
    }

    /// Retrieve a hook result, including a failed completion wait. A failed
    /// diagnostic blocks subsequent import/swap attempts. The caller must
    /// retire this context on error; a later WebView paint can precede the hook.
    pub fn take_imported_result(&self) -> Result<Option<ImportedTexture>, InteropError> {
        if let Some(error) = self.last_error.borrow_mut().take() {
            return Err(error);
        }
        Ok(self.take_imported())
    }
}

#[cfg(feature = "servo")]
impl RenderingContext for ImportingRenderingContext {
    fn prepare_for_rendering(&self) {
        self.inner.prepare_for_rendering();
    }

    fn read_to_image(&self, source_rectangle: DeviceIntRect) -> Option<image::RgbaImage> {
        self.inner.read_to_image(source_rectangle)
    }

    fn size(&self) -> PhysicalSize<u32> {
        self.inner.size()
    }

    fn resize(&self, size: PhysicalSize<u32>) {
        self.inner.resize(size);
    }

    /// Import the rendered back-buffer into a wgpu texture **before** the swap.
    fn present(&self) {
        // A failed paint must not leave a previous, unconsumed frame available
        // as though it belonged to this paint.
        self.last_texture.borrow_mut().take();
        self.transfer_path.set(None);
        self.last_error.borrow_mut().take();
        if self.diagnostic_failed.get() {
            *self.last_error.borrow_mut() = Some(InteropError::InvalidFrame(
                "a previous GPU synchronization diagnostic failed; replace this context",
            ));
            return;
        }
        // Drain GL errors left by Servo's rendering so the import's own error
        // checks aren't tripped by pending producer errors.
        let gl = self.inner.gleam_gl_api();
        while gl.get_error() != gleam::gl::NO_ERROR {}

        if resize_trace_enabled() {
            self.inner.trace_surface("pre-import");
            let mut viewport = [0; 4];
            let mut scissor = [0; 4];
            // SAFETY: these GL queries each write four integers into four-element arrays.
            unsafe {
                gl.get_integer_v(gleam::gl::VIEWPORT, &mut viewport);
                gl.get_integer_v(gleam::gl::SCISSOR_BOX, &mut scissor);
            }
            let enabled = gl.is_enabled(gleam::gl::SCISSOR_TEST);
            eprintln!(
                "[servo-resize-trace] pre-import viewport={viewport:?} scissor={scissor:?} scissor-enabled={enabled:?}"
            );
        }

        let result = self
            .inner
            .acquire_native_frame()
            .and_then(|frame| self.importer.import_frame_with_path(frame, &self.options));
        match result {
            Ok((imported, path)) => {
                self.transfer_path.set(Some(path));
                if resize_trace_enabled() {
                    eprintln!(
                        "[servo-resize-trace] hook-import generation={} declared={:?} texture={:?}",
                        imported.generation,
                        imported.size,
                        imported.texture.size()
                    );
                }
                *self.last_texture.borrow_mut() = Some(imported);
            },
            Err(error) => {
                eprintln!("[adapter] present-hook import failed: {error:?}");
                *self.last_error.borrow_mut() = Some(error);
                if self.options.diagnostic_gpu_sync != DiagnosticGpuSync::Existing {
                    // A timed-out copy may still read the shared allocation.
                    // Do not swap or allow a later import to reuse it.
                    self.diagnostic_failed.set(true);
                    return;
                }
            },
        }
        self.inner.present();
    }

    fn make_current(&self) -> Result<(), surfman::Error> {
        self.inner.make_current()
    }

    fn gleam_gl_api(&self) -> Rc<dyn gleam::gl::Gl> {
        self.inner.gleam_gl_api()
    }

    fn glow_gl_api(&self) -> std::sync::Arc<glow::Context> {
        self.inner.glow_gl_api()
    }

    fn create_texture(&self, surface: Surface) -> Option<(SurfaceTexture, u32, Size2D<i32>)> {
        self.inner.create_texture(surface)
    }

    fn destroy_texture(&self, surface_texture: SurfaceTexture) -> Option<Surface> {
        self.inner.destroy_texture(surface_texture)
    }

    fn connection(&self) -> Option<Connection> {
        self.inner.connection()
    }

    fn adapter(&self) -> Option<surfman::Adapter> {
        self.inner.adapter()
    }
}

pub struct ServoWgpuInteropAdapter {
    importer: WgpuTextureImporter,
    options: ImportOptions,
    rendering_context: Rc<ServoWgpuRenderingContext>,
    #[cfg(feature = "servo")]
    importing_context: Rc<ImportingRenderingContext>,
}

impl ServoWgpuInteropAdapter {
    pub fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        size: PhysicalSize<u32>,
    ) -> Result<Self, InteropError> {
        Self::new_with_diagnostic_sync(device, queue, size, DiagnosticGpuSync::Existing)
    }

    /// Opt into native Windows ANGLE/DX12 completion diagnostics. Existing
    /// constructors retain their behavior. Use `take_imported_texture_result`
    /// to propagate failures, and discard the context after a diagnostic error.
    pub fn new_with_diagnostic_sync(
        device: wgpu::Device,
        queue: wgpu::Queue,
        size: PhysicalSize<u32>,
        diagnostic_gpu_sync: DiagnosticGpuSync,
    ) -> Result<Self, InteropError> {
        let mut options = ImportOptions::default();
        options.diagnostic_gpu_sync = diagnostic_gpu_sync;
        Self::new_with_options(device, queue, size, options)
    }

    /// Apply the host's transfer choice before Servo swaps its GL framebuffer.
    pub fn new_with_options(
        device: wgpu::Device,
        queue: wgpu::Queue,
        size: PhysicalSize<u32>,
        mut options: ImportOptions,
    ) -> Result<Self, InteropError> {
        let diagnostic = options.diagnostic_gpu_sync != DiagnosticGpuSync::Existing;
        if diagnostic && options.transfer == crate::FrameTransfer::CpuOnly {
            return Err(InteropError::InvalidFrame(
                "GPU diagnostics require a GPU transfer",
            ));
        }
        if !cfg!(feature = "servo") && diagnostic {
            return Err(InteropError::InvalidFrame(
                "Servo GPU synchronization diagnostic requires the Servo present hook",
            ));
        }
        // LUID-match surfman/ANGLE to the host wgpu GPU so the zero-copy shared
        // handle stays on a single GPU (cross-GPU sharing garbles → flicker).
        let cpu_context = || {
            ServoWgpuRenderingContext::new(size)
                .map_err(|err| InteropError::Surfman(format!("{err:?}")))
        };
        let context = match options.transfer {
            crate::FrameTransfer::CpuOnly => cpu_context()?,
            _ => match ServoWgpuRenderingContext::new_for_device(size, &device) {
                Ok(context) => context,
                Err(gpu) if options.transfer == crate::FrameTransfer::PreferGpu && !diagnostic => {
                    // This context need not live on the host GPU. Never try to
                    // share its buffers across unmatched physical adapters.
                    options.transfer = crate::FrameTransfer::CpuOnly;
                    cpu_context().map_err(|cpu| InteropError::BothTransfersFailed {
                        gpu: Box::new(gpu),
                        cpu: Box::new(cpu),
                    })?
                },
                Err(error) => return Err(error),
            },
        };
        let rendering_context = Rc::new(context);
        let importer =
            WgpuTextureImporter::new(HostWgpuContext::new(device.clone(), queue.clone()));

        #[cfg(feature = "servo")]
        let importing_context = Rc::new(ImportingRenderingContext::with_options(
            rendering_context.clone(),
            WgpuTextureImporter::new(HostWgpuContext::new(device, queue)),
            options,
        ));

        Ok(Self {
            importer,
            options,
            rendering_context,
            #[cfg(feature = "servo")]
            importing_context,
        })
    }

    /// The rendering context to hand to `WebViewBuilder`. It imports each frame
    /// into a wgpu texture inside `present()` (before the swap-chain flip);
    /// retrieve it with [`take_imported_texture`](Self::take_imported_texture).
    #[cfg(feature = "servo")]
    pub fn rendering_context(&self) -> Rc<dyn RenderingContext> {
        self.importing_context.clone()
    }

    /// The frame imported during the last explicit `present()`, after
    /// [`servo::WebView::paint`]. Captured before the swap flip, with the
    /// importer's normalization policy applied.
    #[cfg(feature = "servo")]
    pub fn take_imported_texture(&self) -> Option<ImportedTexture> {
        self.importing_context.take_imported()
    }

    /// Retrieve the pre-present import or its exact synchronization failure.
    #[cfg(feature = "servo")]
    pub fn take_imported_texture_result(&self) -> Result<Option<ImportedTexture>, InteropError> {
        self.importing_context.take_imported_result()
    }

    /// How the most recent successful pre-present import crossed into the host.
    #[cfg(feature = "servo")]
    pub fn last_transfer_path(&self) -> Option<crate::TransferPath> {
        self.importing_context.transfer_path.get()
    }

    pub fn rendering_context_handle(&self) -> Rc<ServoWgpuRenderingContext> {
        self.rendering_context.clone()
    }

    /// Direct (post-swap) import. Prefer the `present()`-hook path
    /// ([`rendering_context`](Self::rendering_context) +
    /// [`take_imported_texture`](Self::take_imported_texture)) with Servo;
    /// importing post-swap reads the wrong swap-chain buffer (flicker).
    pub fn import_current_frame(
        &self,
        options: &ImportOptions,
    ) -> Result<ImportedTexture, InteropError> {
        use crate::{FrameTransfer, UnsupportedReason};
        let mut options = *options;
        // A CPU context can use a different physical adapter. An explicit
        // frame request may narrow the constructor's policy, never widen it.
        options.transfer = match (self.options.transfer, options.transfer) {
            (FrameTransfer::CpuOnly, FrameTransfer::GpuOnly) => {
                return Err(InteropError::Unsupported(
                    UnsupportedReason::GpuTransferUnavailable,
                ));
            },
            (FrameTransfer::GpuOnly, FrameTransfer::CpuOnly) => {
                return Err(InteropError::Unsupported(
                    UnsupportedReason::CpuTransferUnavailable,
                ));
            },
            (FrameTransfer::PreferGpu, requested) => requested,
            (required, _) => required,
        };
        let frame = self.rendering_context.acquire_native_frame()?;
        self.importer.import_frame(frame, &options)
    }

    pub fn import_current_frame_default(&self) -> Result<ImportedTexture, InteropError> {
        self.import_current_frame(&self.options)
    }

    pub fn importer(&self) -> &WgpuTextureImporter {
        &self.importer
    }
}
