// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Servo's pre-present GL snapshot enters the shared native frame boundary.
use super::*;
use crate::{NeutralNativeFrame, surfman_gl::PendingDmaBufFrame};

pub(super) enum ReadyFrame {
    Native(NeutralNativeFrame),
    Texture(ImportedTexture, crate::TransferPath),
}

/// Linux producer that exports completed DMA-BUF snapshots without importing
/// on a host device or reading pixels through the CPU. Each acquisition polls
/// once; incomplete GPU work remains private to this producer.
pub struct ServoDmaBufAdapter {
    context: Rc<NativeRenderingContext>,
}
impl ServoDmaBufAdapter {
    pub fn new(device: &wgpu::Device, size: PhysicalSize<u32>) -> Result<Self, InteropError> {
        Self::with_fallback(device, size, None)
    }
    pub(super) fn with_fallback(
        device: &wgpu::Device,
        size: PhysicalSize<u32>,
        fallback: Option<HostWgpuContext>,
    ) -> Result<Self, InteropError> {
        let inner = Rc::new(ServoWgpuRenderingContext::new_for_device(size, device)?);
        Ok(Self {
            context: Rc::new(NativeRenderingContext {
                inner,
                cpu_importer: fallback.map(WgpuTextureImporter::new),
                cpu_frame: RefCell::new(None),
                pending: RefCell::new(None),
                error: RefCell::new(None),
            }),
        })
    }
    pub fn rendering_context(&self) -> Rc<dyn RenderingContext> {
        self.context.clone()
    }
    pub(super) fn take_cpu_frame(&self) -> Option<ImportedTexture> {
        self.context.cpu_frame.borrow_mut().take()
    }
    pub fn has_pending_frame(&self) -> bool {
        self.context.pending.borrow().is_some()
    }
    pub(super) fn discard_pending_frame(&self) {
        self.context.pending.borrow_mut().take();
        self.context.cpu_frame.borrow_mut().take();
    }
    pub fn try_acquire_frame(&self) -> Result<Option<NeutralNativeFrame>, InteropError> {
        self.poll_pending(PendingDmaBufFrame::try_take_frame)
    }
    pub(super) fn poll_ready(
        &self,
        host: Option<&HostWgpuContext>,
    ) -> Result<Option<ReadyFrame>, InteropError> {
        if let Some(cpu) = self.take_cpu_frame() {
            return Ok(Some(ReadyFrame::Texture(cpu, crate::TransferPath::Cpu)));
        }
        if let Some(host) = host {
            let policy = if self.context.cpu_importer.is_some() {
                crate::FrameTransfer::PreferGpu
            } else {
                crate::FrameTransfer::GpuOnly
            };
            self.poll_pending(|frame| frame.try_import_frame(host, policy))
                .map(|ready| ready.map(|(texture, path)| ReadyFrame::Texture(texture, path)))
        } else {
            self.try_acquire_frame()
                .map(|ready| ready.map(ReadyFrame::Native))
        }
    }
    fn poll_pending<T>(
        &self,
        take: impl FnOnce(&mut PendingDmaBufFrame) -> Result<Option<T>, InteropError>,
    ) -> Result<Option<T>, InteropError> {
        if let Some(error) = self.context.error.borrow_mut().take() {
            return Err(error);
        }
        let mut pending = self.context.pending.borrow_mut();
        let Some(frame) = pending.as_mut() else {
            return Ok(None);
        };
        let result = take(frame);
        if !matches!(result, Ok(None)) {
            // A fence error retires this snapshot; never publish it as complete.
            pending.take();
        }
        result
    }
}
struct NativeRenderingContext {
    inner: Rc<ServoWgpuRenderingContext>,
    cpu_importer: Option<WgpuTextureImporter>,
    cpu_frame: RefCell<Option<ImportedTexture>>,
    pending: RefCell<Option<PendingDmaBufFrame>>,
    error: RefCell<Option<InteropError>>,
}
impl RenderingContext for NativeRenderingContext {
    fn prepare_for_rendering(&self) {
        self.inner.prepare_for_rendering();
    }
    fn read_to_image(&self, region: DeviceIntRect) -> Option<image::RgbaImage> {
        self.inner.read_to_image(region)
    }
    fn size(&self) -> PhysicalSize<u32> {
        self.inner.size()
    }
    fn resize(&self, size: PhysicalSize<u32>) {
        self.pending.borrow_mut().take();
        self.cpu_frame.borrow_mut().take();
        self.inner.resize(size);
    }
    fn present(&self) {
        self.pending.borrow_mut().take();
        self.error.borrow_mut().take();
        self.cpu_frame.borrow_mut().take();
        let exported = self.inner.frame_producer.borrow().export_dmabuf_frame();
        match exported {
            Ok(frame) => *self.pending.borrow_mut() = Some(frame),
            Err(gpu) => {
                let Some(importer) = &self.cpu_importer else {
                    *self.error.borrow_mut() = Some(gpu);
                    self.inner.present_without_wait();
                    return;
                };
                let mut options = ImportOptions::default();
                options.transfer = crate::FrameTransfer::CpuOnly;
                match self
                    .inner
                    .acquire_native_frame()
                    .and_then(|frame| importer.import_frame(frame, &options))
                {
                    Ok(texture) => *self.cpu_frame.borrow_mut() = Some(texture),
                    Err(cpu) => {
                        *self.error.borrow_mut() = Some(InteropError::BothTransfersFailed {
                            gpu: Box::new(gpu),
                            cpu: Box::new(cpu),
                        })
                    },
                }
            },
        }
        self.inner.present_without_wait();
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
    fn destroy_texture(&self, texture: SurfaceTexture) -> Option<Surface> {
        self.inner.destroy_texture(texture)
    }
    fn connection(&self) -> Option<Connection> {
        self.inner.connection()
    }
    fn adapter(&self) -> Option<surfman::Adapter> {
        self.inner.adapter()
    }
}
