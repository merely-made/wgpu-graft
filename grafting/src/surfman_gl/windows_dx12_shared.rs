mod blit;
mod fence;
#[cfg(test)]
mod tests;

use std::{
    cell::{Cell, RefCell},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    rc::Rc,
};

use dpi::PhysicalSize;
use windows::Win32::Foundation::{GENERIC_ALL, HANDLE};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_RESOURCE_MISC_SHARED,
    D3D11_RESOURCE_MISC_SHARED_NTHANDLE, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, ID3D11Device,
    ID3D11Texture2D,
};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_DIMENSION_TEXTURE2D, D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE,
    ID3D12CommandQueue, ID3D12Device, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_R8G8B8A8_TYPELESS, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGIResource1};
use windows::core::{Interface, PCWSTR};

use crate::{HostWgpuContext, InteropError};
use blit::blit_source_into_d3d11_texture;
use fence::SlotFence;

const SLOT_COUNT: usize = 3;

struct Slot {
    d3d11_texture: ID3D11Texture2D,
    texture: wgpu::Texture,
    fence: SlotFence,
    retired: Cell<bool>,
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.fence.retire(&self.d3d11_texture, &self.texture);
    }
}

struct Pool {
    device: wgpu::Device,
    queue: wgpu::Queue,
    d3d11: ID3D11Device,
    d3d12: ID3D12Device,
    native_queue: ID3D12CommandQueue,
    size: PhysicalSize<u32>,
    slots: [Option<Rc<Slot>>; SLOT_COUNT],
    next: usize,
}

#[derive(Default)]
pub(super) struct AngleDx12SharedCache {
    pool: RefCell<Option<Pool>>,
    #[cfg(test)]
    stats: Cell<TestStats>,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct TestStats {
    allocations: usize,
    opens: usize,
    producer_cpu_waits: usize,
}

impl AngleDx12SharedCache {
    fn slot(
        &self,
        device: &surfman::Device,
        size: PhysicalSize<u32>,
        host: &HostWgpuContext,
    ) -> Result<Option<Rc<Slot>>, InteropError> {
        let Some(d3d11) = angle_d3d11_device(device) else {
            return Ok(None);
        };
        let mut cache = self.pool.borrow_mut();
        if !cache.as_ref().is_some_and(|pool| {
            pool.size == size
                && pool.d3d11.as_raw() == d3d11.as_raw()
                && pool.device == host.device
                && pool.queue == host.queue
        }) {
            *cache = Some(Pool::new(d3d11, size, host)?);
        }
        let pool = cache.as_mut().expect("pool initialized above");
        for offset in 0..SLOT_COUNT {
            let index = (pool.next + offset) % SLOT_COUNT;
            if let Some(slot) = &pool.slots[index]
                && !slot.retired.get()
            {
                if Rc::strong_count(slot) != 1 || !slot.fence.available()? {
                    continue;
                }
            } else {
                pool.slots[index] = Some(Rc::new(create_slot(pool, self)?));
            }
            pool.next = (index + 1) % SLOT_COUNT;
            return Ok(pool.slots[index].as_ref().cloned());
        }
        Err(InteropError::GpuFramePoolBusy)
    }
}

impl Pool {
    fn new(
        d3d11: ID3D11Device,
        size: PhysicalSize<u32>,
        host: &HostWgpuContext,
    ) -> Result<Self, InteropError> {
        let limit = host.device.limits().max_texture_dimension_2d;
        if size.width == 0 || size.height == 0 || size.width > limit || size.height > limit {
            return Err(InteropError::InvalidFrame(
                "ANGLE frame extent exceeds DX12 device limits",
            ));
        }
        let (d3d12, native_queue) = unsafe {
            let device = host.device.as_hal::<wgpu_hal::api::Dx12>().ok_or(
                InteropError::BackendMismatch {
                    expected: "Dx12",
                    actual: "non-Dx12 device",
                },
            )?;
            let queue = host.queue.as_hal::<wgpu_hal::api::Dx12>().ok_or(
                InteropError::BackendMismatch {
                    expected: "Dx12",
                    actual: "non-Dx12 queue",
                },
            )?;
            (device.raw_device().clone(), queue.as_raw().clone())
        };
        let mut queue_device: Option<ID3D12Device> = None;
        unsafe { native_queue.GetDevice(&mut queue_device) }
            .map_err(|err| InteropError::Dx12(format!("query host DX12 queue device: {err}")))?;
        if queue_device.as_ref() != Some(&d3d12) {
            return Err(InteropError::InvalidFrame(
                "host DX12 queue belongs to a different device",
            ));
        }
        let angle_adapter = unsafe {
            d3d11
                .cast::<IDXGIDevice>()
                .and_then(|device| device.GetAdapter())
                .and_then(|adapter| adapter.GetDesc())
        }
        .map_err(|err| InteropError::Dx12(format!("query ANGLE adapter LUID: {err}")))?;
        let angle_luid = angle_adapter.AdapterLuid;
        let host_luid = unsafe { d3d12.GetAdapterLuid() };
        if angle_luid.HighPart != host_luid.HighPart || angle_luid.LowPart != host_luid.LowPart {
            return Err(InteropError::Dx12(format!(
                "ANGLE adapter LUID {:x}:{:x} differs from host DX12 {:x}:{:x}",
                angle_luid.HighPart, angle_luid.LowPart, host_luid.HighPart, host_luid.LowPart,
            )));
        }
        Ok(Self {
            device: host.device.clone(),
            queue: host.queue.clone(),
            d3d11,
            d3d12,
            native_queue,
            size,
            slots: Default::default(),
            next: 0,
        })
    }
}

pub(super) struct AngleFrame {
    slot: Rc<Slot>,
    produced: u64,
    consumed: u64,
    armed: bool,
}

impl AngleFrame {
    pub(super) fn read<T>(
        mut self,
        read: impl FnOnce(&wgpu::Texture) -> Result<T, InteropError>,
    ) -> Result<T, InteropError> {
        if let Err(error) = self.slot.fence.wait_consumer(self.produced) {
            self.slot.retired.set(true);
            return Err(error);
        }
        self.armed = true;
        let result = read(&self.slot.texture)?;
        self.slot.fence.signal_consumer(self.consumed)?;
        self.armed = false;
        Ok(result)
    }
}

impl Drop for AngleFrame {
    fn drop(&mut self) {
        if self.armed {
            self.slot.retired.set(true);
            let _ = self.slot.fence.signal_consumer(self.consumed);
        }
    }
}

pub(super) fn import_current_frame(
    cache: &AngleDx12SharedCache,
    surfman_device: &surfman::Device,
    surfman_context: &mut surfman::Context,
    glow_gl: &glow::Context,
    source_fbo: u32,
    size: PhysicalSize<u32>,
    host: &HostWgpuContext,
    finish_before_read: bool,
) -> Result<Option<AngleFrame>, InteropError> {
    let Some(slot) = cache.slot(surfman_device, size, host)? else {
        return Ok(None);
    };
    slot.retired.set(true);
    let (produced, consumed) = slot.fence.begin_producer()?;
    #[cfg(test)]
    if finish_before_read {
        cache.stats.set(TestStats {
            producer_cpu_waits: cache.stats.get().producer_cpu_waits + 1,
            ..cache.stats.get()
        });
    }
    let blit = blit_source_into_d3d11_texture(
        surfman_device,
        surfman_context,
        glow_gl,
        &slot.d3d11_texture,
        source_fbo,
        size,
        finish_before_read,
    );
    let signal = slot.fence.signal_producer(produced);
    blit?;
    signal?;
    slot.retired.set(false);
    Ok(Some(AngleFrame {
        slot,
        produced,
        consumed,
        armed: false,
    }))
}

pub(super) fn export_current_frame(
    surfman_device: &surfman::Device,
    surfman_context: &mut surfman::Context,
    glow_gl: &glow::Context,
    source_fbo: u32,
    size: PhysicalSize<u32>,
    generation: u64,
) -> Result<crate::Dx12SharedTexture, InteropError> {
    let device = angle_d3d11_device(surfman_device).ok_or(InteropError::Angle(
        "no ANGLE D3D11 device for legacy shared export".into(),
    ))?;
    let texture = create_d3d11_shared_texture(&device, size)?;
    let shared_resource = crate::Dx12SharedResource::from_owned_handle(export_nt_handle(&texture)?);
    blit_source_into_d3d11_texture(
        surfman_device,
        surfman_context,
        glow_gl,
        &texture,
        source_fbo,
        size,
        true,
    )?;
    Ok(shared_resource.frame(
        crate::FrameMetadata {
            size,
            format: wgpu::TextureFormat::Rgba8Unorm,
            generation,
            producer_sync: crate::SyncMechanism::None,
        },
        0,
    ))
}

fn angle_d3d11_device(surfman_device: &surfman::Device) -> Option<ID3D11Device> {
    let native_device = surfman_device.native_device();
    if native_device.d3d11_device.is_null() {
        return None;
    }
    Some(unsafe { ID3D11Device::from_raw(native_device.d3d11_device.cast()) })
}

fn create_d3d11_shared_texture(
    d3d11_device: &ID3D11Device,
    size: PhysicalSize<u32>,
) -> Result<ID3D11Texture2D, InteropError> {
    unsafe {
        let mut d3d11_shared: Option<ID3D11Texture2D> = None;
        d3d11_device
            .CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: size.width,
                    Height: size.height,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: (D3D11_RESOURCE_MISC_SHARED.0
                        | D3D11_RESOURCE_MISC_SHARED_NTHANDLE.0)
                        as u32,
                },
                None,
                Some(&mut d3d11_shared),
            )
            .map_err(|e| InteropError::Dx12(format!("D3D11 CreateTexture2D failed: {e}")))?;
        d3d11_shared
            .ok_or_else(|| InteropError::Dx12("CreateTexture2D returned null texture".into()))
    }
}

fn export_nt_handle(texture: &ID3D11Texture2D) -> Result<OwnedHandle, InteropError> {
    unsafe {
        let dxgi_resource = texture
            .cast::<IDXGIResource1>()
            .map_err(|e| InteropError::Dx12(format!("Cast to IDXGIResource1 failed: {e}")))?;
        let handle = dxgi_resource
            .CreateSharedHandle(None, GENERIC_ALL.0, PCWSTR::null())
            .map_err(|e| InteropError::Dx12(format!("DXGI CreateSharedHandle failed: {e}")))?;
        Ok(OwnedHandle::from_raw_handle(handle.0))
    }
}

fn create_slot(pool: &Pool, _cache: &AngleDx12SharedCache) -> Result<Slot, InteropError> {
    let size = pool.size;
    let d3d11_texture = create_d3d11_shared_texture(&pool.d3d11, size)?;
    #[cfg(test)]
    _cache.stats.set(TestStats {
        allocations: _cache.stats.get().allocations + 1,
        .._cache.stats.get()
    });
    let handle = export_nt_handle(&d3d11_texture)?;
    let mut resource: Option<ID3D12Resource> = None;
    unsafe {
        pool.d3d12
            .OpenSharedHandle(HANDLE(handle.as_raw_handle()), &mut resource)
    }
    .map_err(|e| InteropError::Dx12(format!("ANGLE D3D12 OpenSharedHandle failed: {e}")))?;
    #[cfg(test)]
    _cache.stats.set(TestStats {
        opens: _cache.stats.get().opens + 1,
        .._cache.stats.get()
    });
    let resource = resource.ok_or(InteropError::InvalidFrame(
        "ANGLE returned no DX12 shared texture",
    ))?;
    let desc = unsafe { resource.GetDesc() };
    if desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
        || desc.Width != u64::from(size.width)
        || desc.Height != size.height
        || desc.DepthOrArraySize != 1
        || desc.MipLevels != 1
        || desc.SampleDesc.Count != 1
        || desc.SampleDesc.Quality != 0
        || !matches!(
            desc.Format,
            DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_R8G8B8A8_TYPELESS
        )
        || desc
            .Flags
            .contains(D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE)
    {
        return Err(InteropError::Dx12(format!(
            "unsupported opened ANGLE texture descriptor: {desc:?}"
        )));
    }
    let fence = SlotFence::new(&pool.d3d11, &pool.d3d12, &pool.native_queue)?;
    let extent = wgpu::Extent3d {
        width: size.width,
        height: size.height,
        depth_or_array_layers: 1,
    };
    let texture = unsafe {
        let hal_texture = wgpu_hal::dx12::Device::texture_from_raw(
            resource,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureDimension::D2,
            extent,
            1,
            1,
            #[cfg(feature = "wgpu-31")]
            None,
        );
        crate::wgpu_compat::create_texture_from_hal::<wgpu_hal::api::Dx12>(
            &pool.device,
            hal_texture,
            &wgpu::TextureDescriptor {
                #[cfg(feature = "wgpu-31")]
                texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
                label: Some("angle-d3d11-shared-dx12-import"),
                size: extent,
                format: wgpu::TextureFormat::Rgba8Unorm,
                dimension: wgpu::TextureDimension::D2,
                mip_level_count: 1,
                sample_count: 1,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            },
            wgpu::TextureUses::PRESENT,
            true,
        )
    };
    Ok(Slot {
        d3d11_texture,
        texture,
        fence,
        retired: Cell::new(false),
    })
}
