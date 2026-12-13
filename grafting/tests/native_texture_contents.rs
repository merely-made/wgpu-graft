// SPDX-License-Identifier: MPL-2.0
#![cfg(all(any(target_os = "macos", target_os = "windows"), graft_wgpu_30_plus))]

use grafting::{FrameSize, HostWgpuContext, wgpu};
mod support;

#[cfg(all(target_os = "windows", feature = "servo-no-wgl"))]
#[test]
#[ignore = "requires DX12, ANGLE DLLs, and a disposable GRAFT_SERVO_TEST_PROFILE"]
fn servo_rebind_retires_the_old_device_and_accepts_an_explicit_reload() {
    use grafting::servo::{
        ServoEvent, ServoFactory, ServoProducerConfig, ServoProducerError, ServoViewRequest,
        active_views, shutdown,
    };
    use std::sync::Arc;

    let profile = std::env::var_os("GRAFT_SERVO_TEST_PROFILE").expect("isolated test profile");
    let (first, next) = hosts(wgpu::Backends::DX12);
    let old = ServoFactory::new(
        ServoProducerConfig::new("rebind", profile),
        first.device,
        first.queue,
        Arc::new(|| {}),
    )
    .unwrap();
    let recovery = old.recovery_handle();
    let request = ServoViewRequest {
        url: concat!(
            "data:text/html,<input id='edit' oninput='document.title=this.value'>",
            "<script>const field=document.getElementById('edit');field.focus();",
            "if(document.activeElement===field)document.title='focused';</script>",
        )
        .into(),
        width: 320,
        height: 180,
    };
    let view = old.build(&request).unwrap();
    assert!(matches!(
        recovery.rebind(next.device.clone(), next.queue.clone()),
        Err(ServoProducerError::Busy(_))
    ));
    drop(view);
    let new = recovery
        .rebind(next.device.clone(), next.queue.clone())
        .unwrap();
    assert_eq!(active_views(), 0);
    assert_eq!(old.config(), new.config());
    assert!(old.build(&request).is_err());
    assert!(
        recovery
            .rebind(next.device.clone(), next.queue.clone())
            .is_err()
    );
    drop(old);

    let mut view = new.build(&request).unwrap();
    view.set_scale_factor(1.5).unwrap();
    view.set_visible(false);
    assert!(view.acquire_host_frame().unwrap().is_none());
    view.set_visible(true);
    view.set_focused(true);
    let mut focused = false;
    let mut painted = false;
    support::wait(|| {
        if let Some(frame) = view.acquire_host_frame().unwrap() {
            assert_eq!(frame.device, next.device);
            assert_eq!(frame.queue, next.queue);
            painted = true;
        }
        while let Some(event) = view.poll_event() {
            focused |= matches!(event, ServoEvent::TitleChanged { title } if title == "focused");
        }
        focused && painted
    });
    let text = "東京🌱";
    view.ime_commit_text(text.into());
    support::wait(|| {
        view.acquire_host_frame().unwrap();
        while let Some(event) = view.poll_event() {
            if matches!(event, ServoEvent::TitleChanged { title } if title == text) {
                return true;
            }
        }
        false
    });
    drop(view);
    shutdown().unwrap();
    assert!(
        new.recovery_handle()
            .rebind(next.device, next.queue)
            .is_err()
    );
}

#[test]
#[ignore = "requires a native host GPU for the final CPU-frame upload"]
fn transfer_policy_keeps_cpu_uploads_distinct_from_gpu_sharing() {
    use grafting::{
        CpuRgbaFrame, FrameTransfer, ImportOptions, InteropError, NativeFrame, TextureOrigin,
        TransferPath, UnsupportedReason, WgpuTextureImporter,
    };
    let backend = if cfg!(target_os = "windows") {
        wgpu::Backends::DX12
    } else {
        wgpu::Backends::METAL
    };
    let (host, _) = hosts(backend);
    let importer = WgpuTextureImporter::new(host.clone());
    let pixels = || {
        NativeFrame::CpuRgba(CpuRgbaFrame {
            size: dpi::PhysicalSize::new(16, 16),
            pixels: (0..256)
                .flat_map(|i| {
                    if i < 128 {
                        [255, 0, 0, 255]
                    } else {
                        [0, 0, 255, 255]
                    }
                })
                .collect(),
            origin: TextureOrigin::BottomLeft,
            generation: 3,
        })
    };
    let mut options = ImportOptions::default();
    options.transfer = FrameTransfer::GpuOnly;
    assert!(matches!(
        importer.import_frame_with_path(pixels(), &options),
        Err(InteropError::Unsupported(
            UnsupportedReason::GpuTransferUnavailable
        ))
    ));
    for transfer in [FrameTransfer::PreferGpu, FrameTransfer::CpuOnly] {
        options.transfer = transfer;
        let (image, path) = importer.import_frame_with_path(pixels(), &options).unwrap();
        assert_eq!(path, TransferPath::Cpu);
        let actual = support::read(&host, &image.texture);
        let expected: Vec<u8> = (0..256)
            .flat_map(|i| {
                if i < 128 {
                    [0, 0, 255, 255]
                } else {
                    [255, 0, 0, 255]
                }
            })
            .collect();
        assert_eq!(actual, expected);
    }
    let mut cache = grafting::EpochCachedImporter::from_importer(importer);
    let fresh = || grafting::EpochFrame::NewResource {
        resource_epoch: 4,
        frame: pixels(),
    };
    cache.update(fresh(), &options).unwrap();
    assert!(
        cache
            .update(
                grafting::EpochFrame::ReusedResource { resource_epoch: 4 },
                &options
            )
            .is_err()
    );
    options.transfer = FrameTransfer::GpuOnly;
    assert!(matches!(
        cache.update(fresh(), &options),
        Err(InteropError::Unsupported(
            UnsupportedReason::GpuTransferUnavailable
        ))
    ));
}

fn hosts(backend: wgpu::Backends) -> (HostWgpuContext, HostWgpuContext) {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: backend,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.enumerate_adapters(backend))
        .into_iter()
        .find(|a| {
            matches!(
                a.get_info().device_type,
                wgpu::DeviceType::IntegratedGpu | wgpu::DeviceType::DiscreteGpu
            )
        })
        .expect("native hardware adapter");
    eprintln!("Graft import test: {:?}", adapter.get_info());
    let host = || {
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        HostWgpuContext::new(device, queue)
    };
    (host(), host())
}

fn write(host: &HostWgpuContext, texture: &wgpu::Texture, color: [u8; 4]) -> Vec<u8> {
    let bytes = color.repeat(16 * 16);
    host.queue.write_texture(
        texture.as_image_copy(),
        &bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(64),
            rows_per_image: Some(16),
        },
        texture.size(),
    );
    host.queue.submit([]);
    bytes
}

#[cfg(target_os = "windows")]
#[test]
#[ignore = "requires a native DX12 adapter with shared resources and fences"]
fn dx12_external_pixels_survive_first_read_and_reuse() {
    use grafting::dx12_surface::{SharedDx12Surface, import_surface};
    use std::os::windows::io::AsHandle;
    let (producer, consumer) = hosts(wgpu::Backends::DX12);
    let size = FrameSize::new(16, 16);
    let source = producer.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("external image contents test"),
        size: wgpu::Extent3d {
            width: 16,
            height: 16,
            depth_or_array_layers: 1,
        },
        format: wgpu::TextureFormat::Rgba8Unorm,
        dimension: wgpu::TextureDimension::D2,
        mip_level_count: 1,
        sample_count: 1,
        usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        #[cfg(feature = "wgpu-31")]
        texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
    });
    let mut surface = SharedDx12Surface::new(&producer, size).unwrap();
    for color in [[25, 70, 13, 180], [220, 40, 200, 255]] {
        let expected = write(&producer, &source, color);
        // SAFETY: this test owns the producer device and has submitted the only writer.
        unsafe { surface.copy_from(&source) }.unwrap();
        let (resource, fence, value) = surface.export().unwrap();
        let (texture, mut release) = import_surface(
            resource.as_handle(),
            fence.as_handle(),
            value,
            size,
            &consumer,
        )
        .unwrap();
        assert_eq!(support::read(&consumer, &texture), expected);
        release.seal(&texture).unwrap();
        drop(texture);
        support::wait(|| release.poll_released().unwrap());
        // SAFETY: the only import's exact release witness has completed.
        unsafe { surface.acknowledge_release() }.unwrap();
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires a native Metal adapter with IOSurface"]
fn metal_external_pixels_survive_first_read_and_reuse() {
    use grafting::{
        PixelFormat,
        metal_surface::{SharedMetalSurface, import_surface, lookup_surface},
    };
    let (producer, consumer) = hosts(wgpu::Backends::METAL);
    let size = FrameSize::new(16, 16);
    let pixel = PixelFormat::Rgba8Unorm;
    let surface = SharedMetalSurface::new(&producer, size, pixel).unwrap();
    assert_eq!(
        support::read(&producer, surface.texture()),
        vec![0; 16 * 16 * 4]
    );
    for color in [[25, 70, 13, 180], [220, 40, 200, 255]] {
        let expected = write(&producer, surface.texture(), color);
        producer
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(20)),
            })
            .unwrap();
        let right = surface.export_right().unwrap();
        let (texture, mut release) =
            import_surface(lookup_surface(&right).unwrap(), size, pixel, &consumer).unwrap();
        assert_eq!(support::read(&consumer, &texture), expected);
        release.seal().unwrap();
        drop(texture);
        support::wait(|| release.poll_released().unwrap());
    }
}
