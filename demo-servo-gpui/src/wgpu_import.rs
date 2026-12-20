use std::rc::Rc;
use std::sync::Arc;

use gpui::{GpuCanvasContext, ImportedTextureHandle};
use gpui_linux::ImportedTextureExt as _;
use servo::RenderingContext;
use grafting::servo::ServoWgpuInteropAdapter;
use winit::dpi::PhysicalSize;

pub type Host = (Arc<wgpu::Device>, Arc<wgpu::Queue>);

pub fn host(canvas: &mut GpuCanvasContext) -> Option<Host> {
    canvas.try_device::<gpui_wgpu::WgpuRenderer>()
}

struct Target {
    texture: wgpu::Texture,
    handle: ImportedTextureHandle,
}

pub struct GpuImport {
    interop: ServoWgpuInteropAdapter,
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,
    target: Option<Target>,
}

impl GpuImport {
    pub fn new(size: PhysicalSize<u32>, (device, queue): Host) -> Result<Self, String> {
        let interop =
            ServoWgpuInteropAdapter::new(device.as_ref().clone(), queue.as_ref().clone(), size)
                .map_err(|err| format!("{err:?}"))?;
        Ok(Self {
            interop,
            device,
            queue,
            target: None,
        })
    }

    pub fn rendering_context(&self) -> Rc<dyn RenderingContext> {
        self.interop.rendering_context()
    }

    pub fn present(&mut self) -> Result<Option<(u32, u32)>, String> {
        self.interop.rendering_context().present();
        let imported = match self.interop.take_imported_texture_result() {
            Ok(Some(imported)) => imported,
            Ok(None) => return Ok(None),
            Err(err) => return Err(format!("{err:?}")),
        };
        let extent = imported.texture.size();
        let target = self.target(extent)?;

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("demo-servo-gpui srgb copy"),
            });
        encoder.copy_texture_to_texture(
            imported.texture.as_image_copy(),
            target.as_image_copy(),
            extent,
        );
        self.queue.submit([encoder.finish()]);
        Ok(Some((extent.width, extent.height)))
    }

    fn target(&mut self, extent: wgpu::Extent3d) -> Result<wgpu::Texture, String> {
        if let Some(target) = &self.target
            && target.texture.size() == extent
        {
            return Ok(target.texture.clone());
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("demo-servo-gpui frame"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let handle = texture
            .create_view(&wgpu::TextureViewDescriptor::default())
            .to_imported_handle()
            .map_err(|err| format!("{err:#}"))?;
        self.target = Some(Target {
            texture: texture.clone(),
            handle,
        });
        Ok(texture)
    }

    pub fn latest(&self) -> Option<ImportedTextureHandle> {
        self.target.as_ref().map(|target| target.handle.clone())
    }
}
