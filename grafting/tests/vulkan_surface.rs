// SPDX-License-Identifier: MPL-2.0
#![cfg(all(target_os = "linux", graft_wgpu_30_plus))]
use grafting::wgpu;
use grafting::{
    FrameSize,
    vulkan_dmabuf::create_dmabuf_host_context,
    vulkan_surface::{SharedVulkanSurface, import_surface},
};
mod support;
use support::{read, wait};
use std::time::Duration;
#[test]
#[ignore = "requires hardware Vulkan with linear RGBA8 DMA-BUF export/import"]
fn native_storage_round_trip_and_reuse_require_final_reference_release() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        flags: wgpu::InstanceFlags::default(),
        memory_budget_thresholds: Default::default(),
        backend_options: Default::default(),
        display: None,
    });
    let adapter = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::VULKAN))
        .into_iter()
        .find(|a| {
            matches!(
                a.get_info().device_type,
                wgpu::DeviceType::IntegratedGpu | wgpu::DeviceType::DiscreteGpu
            )
        })
        .expect("hardware Vulkan adapter");
    eprintln!("Graft Vulkan surface adapter: {:?}", adapter.get_info());
    let producer = create_dmabuf_host_context(&adapter, &Default::default()).unwrap();
    let consumer = create_dmabuf_host_context(&adapter, &Default::default()).unwrap();
    let source = producer.device.create_texture(&wgpu::TextureDescriptor {
        #[cfg(feature = "wgpu-31")]
        texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
        label: Some("local source"),
        size: wgpu::Extent3d {
            width: 16,
            height: 16,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let mut surface = SharedVulkanSurface::new(&producer, FrameSize::new(16, 16)).unwrap();
    assert!(surface.export_fd().is_err());
    for color in [[128u8, 0, 0, 128], [0, 0, 255, 255]] {
        let bytes: Vec<_> = (0..256).flat_map(|_| color).collect();
        producer.queue.write_texture(
            source.as_image_copy(),
            &bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(64),
                rows_per_image: Some(16),
            },
            source.size(),
        );
        // SAFETY: source was created on this surface's exact producer device.
        unsafe {
            surface.copy_from(&source).unwrap();
            assert!(surface.copy_from(&source).is_err());
        }
        wait(|| surface.poll_ready().unwrap());
        let fd = surface.export_fd().unwrap();
        let (texture, mut release) = import_surface(
            fd,
            surface.size(),
            surface.offset(),
            surface.stride(),
            &consumer,
        )
        .unwrap();
        assert_eq!(read(&consumer, &texture), bytes);
        let view = texture.create_view(&Default::default());
        release.seal().unwrap();
        assert!(release.seal().is_err());
        drop(texture);
        for _ in 0..20 {
            assert!(
                !release.poll_released().unwrap(),
                "view retains backing after GPU completion"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        drop(view);
        wait(|| release.poll_released().unwrap());
        // SAFETY: importer completed FOREIGN release and all aliases are gone.
        unsafe {
            surface.acknowledge_release().unwrap();
            assert!(surface.acknowledge_release().is_err());
        }
    }
}
