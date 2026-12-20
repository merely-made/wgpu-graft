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
#[cfg(feature = "servo")]
pub use servo;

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
    #[cfg(all(target_os = "linux", feature = "servo"))]
    fn present_without_wait(&self) {
        let info = self.frame_producer.borrow().context();
        let mut device = info.device.borrow_mut();
        let mut context = info.context.borrow_mut();
        let _ = self
            .swap_chain
            .swap_buffers(&mut *device, &mut *context, PreserveBuffer::No);
    }
    pub fn new(size: PhysicalSize<u32>) -> Result<Self, surfman::Error> {
        let connection = Connection::new()?;
        let adapter = connection.create_adapter()?;
        Self::from_connection_adapter(connection, adapter, size)
    }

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

    #[cfg(target_os = "windows")]
    pub fn current_dx12_shared_texture(&self) -> Result<crate::Dx12SharedTexture, InteropError> {
        self.frame_producer.borrow().export_dx12_shared_texture()
    }

    pub fn size(&self) -> PhysicalSize<u32> {
        self.frame_producer.borrow().size()
    }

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
        let context = self.frame_producer.borrow().context();
        Some(context.device.borrow().adapter())
    }
}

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

    fn present(&self) {
        let gl = self.inner.gleam_gl_api();
        while gl.get_error() != gleam::gl::NO_ERROR {}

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

    fn present(&self) {
        self.last_texture.borrow_mut().take();
        self.transfer_path.set(None);
        self.last_error.borrow_mut().take();
        if self.diagnostic_failed.get() {
            *self.last_error.borrow_mut() = Some(InteropError::InvalidFrame(
                "a previous GPU synchronization diagnostic failed; replace this context",
            ));
            return;
        }
        let gl = self.inner.gleam_gl_api();
        while gl.get_error() != gleam::gl::NO_ERROR {}

        if resize_trace_enabled() {
            self.inner.trace_surface("pre-import");
            let mut viewport = [0; 4];
            let mut scissor = [0; 4];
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
        let cpu_context = || {
            ServoWgpuRenderingContext::new(size)
                .map_err(|err| InteropError::Surfman(format!("{err:?}")))
        };
        let context = match options.transfer {
            crate::FrameTransfer::CpuOnly => cpu_context()?,
            _ => match ServoWgpuRenderingContext::new_for_device(size, &device) {
                Ok(context) => context,
                Err(gpu) if options.transfer == crate::FrameTransfer::PreferGpu && !diagnostic => {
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

    #[cfg(feature = "servo")]
    pub fn rendering_context(&self) -> Rc<dyn RenderingContext> {
        self.importing_context.clone()
    }

    #[cfg(feature = "servo")]
    pub fn take_imported_texture(&self) -> Option<ImportedTexture> {
        self.importing_context.take_imported()
    }

    #[cfg(feature = "servo")]
    pub fn take_imported_texture_result(&self) -> Result<Option<ImportedTexture>, InteropError> {
        self.importing_context.take_imported_result()
    }

    #[cfg(feature = "servo")]
    pub fn last_transfer_path(&self) -> Option<crate::TransferPath> {
        self.importing_context.transfer_path.get()
    }

    pub fn rendering_context_handle(&self) -> Rc<ServoWgpuRenderingContext> {
        self.rendering_context.clone()
    }

    pub fn import_current_frame(
        &self,
        options: &ImportOptions,
    ) -> Result<ImportedTexture, InteropError> {
        use crate::{FrameTransfer, UnsupportedReason};
        let mut options = *options;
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
