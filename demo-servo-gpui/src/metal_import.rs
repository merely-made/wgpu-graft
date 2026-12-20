use std::collections::VecDeque;
use std::rc::Rc;

use foreign_types::ForeignTypeRef as _;
use gpui::ImportedTextureHandle;
use gpui_macos::MetalTextureExt as _;
use metal::MTLPixelFormat;
use servo::RenderingContext;
use grafting::servo::ServoWgpuInteropAdapter;
use winit::dpi::PhysicalSize;

const FRAMES_KEPT: usize = 2;

fn wgpu_device() -> Result<(wgpu::Device, wgpu::Queue), String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        flags: wgpu::InstanceFlags::default(),
        backend_options: wgpu::BackendOptions::default(),
        memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
        display: None,
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        ..Default::default()
    }))
    .map_err(|err| format!("no Metal adapter: {err}"))?;
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("demo-servo-gpui"),
        ..Default::default()
    }))
    .map_err(|err| format!("no wgpu device: {err}"))
}

struct Frame {
    _view: metal::Texture,
    _texture: wgpu::Texture,
    handle: ImportedTextureHandle,
}

#[derive(Default)]
struct MetalFrames {
    frames: VecDeque<Frame>,
}

impl MetalFrames {
    pub fn push(&mut self, device: &wgpu::Device, texture: wgpu::Texture) -> Result<(), String> {
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|err| format!("waiting for the import: {err}"))?;

        let view = unsafe {
            let hal = texture
                .as_hal::<wgpu::hal::api::Metal>()
                .ok_or("the imported texture has no Metal handle")?;
            let raw = metal::TextureRef::from_ptr(hal.raw_handle() as *const _ as *mut _);
            raw.new_texture_view(MTLPixelFormat::RGBA8Unorm_sRGB)
        };
        let handle = view
            .to_imported_handle()
            .map_err(|err| format!("{err:#}"))?;

        self.frames.push_back(Frame {
            _view: view,
            _texture: texture,
            handle,
        });
        while self.frames.len() > FRAMES_KEPT {
            self.frames.pop_front();
        }
        Ok(())
    }

    pub fn latest(&self) -> Option<ImportedTextureHandle> {
        self.frames.back().map(|frame| frame.handle.clone())
    }
}

pub type Host = ();

pub fn host(_canvas: &mut gpui::GpuCanvasContext) -> Option<Host> {
    Some(())
}

pub struct GpuImport {
    interop: ServoWgpuInteropAdapter,
    device: wgpu::Device,
    frames: MetalFrames,
}

impl GpuImport {
    pub fn new(size: PhysicalSize<u32>, (): Host) -> Result<Self, String> {
        let (device, queue) = wgpu_device()?;
        let interop = ServoWgpuInteropAdapter::new(device.clone(), queue, size)
            .map_err(|err| format!("{err:?}"))?;
        Ok(Self {
            interop,
            device,
            frames: MetalFrames::default(),
        })
    }

    pub fn rendering_context(&self) -> Rc<dyn RenderingContext> {
        self.interop.rendering_context()
    }

    pub fn present(&mut self) -> Result<Option<(u32, u32)>, String> {
        self.interop.rendering_context().present();
        let Some(imported) = self.interop.take_imported_texture() else {
            return Ok(None);
        };
        let size = (imported.size.width, imported.size.height);
        self.frames.push(&self.device, imported.texture)?;
        Ok(Some(size))
    }

    pub fn latest(&self) -> Option<ImportedTextureHandle> {
        self.frames.latest()
    }
}
