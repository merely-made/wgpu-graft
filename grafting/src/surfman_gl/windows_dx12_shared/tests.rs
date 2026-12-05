// SPDX-License-Identifier: MPL-2.0
use super::*;
use crate::{
    FrameProducer, FrameTransfer, ImportOptions, TextureImporter, TextureOrigin, TransferPath,
    WgpuTextureImporter,
    raw_gl::texture_normalizer::ImportedTextureNormalizer,
    surfman_gl::{
        SurfmanFrameContext, SurfmanFrameProducer, checked_surface_fbo,
        select_adapter_matching_surfman_luid,
    },
};
use ::windows::Win32::Graphics::Direct3D12::{D3D12_FENCE_FLAG_NONE, ID3D12Fence};
use euclid::default::Size2D;
use glow::HasContext;
use std::time::Duration;

const SMALL: PhysicalSize<u32> = PhysicalSize::new(16, 16);
const BIG: PhysicalSize<u32> = PhysicalSize::new(24, 20);
const COLORS: [[u8; 4]; 6] = [
    [255, 0, 0, 255],
    [0, 255, 0, 255],
    [0, 0, 255, 255],
    [255, 255, 0, 255],
    [255, 0, 255, 255],
    [0, 255, 255, 255],
];

struct QueueGate(ID3D12Fence);

impl Drop for QueueGate {
    fn drop(&mut self) {
        // SAFETY: this test owns this unsignaled fence and only uses value 1.
        // Always unblock teardown, including on assertion failures.
        unsafe { self.0.Signal(1) }.expect("open test queue gate");
    }
}

fn set_surface(context: &SurfmanFrameContext, size: PhysicalSize<u32>) {
    if let Some(mut surface) = context.unbind_surface().unwrap() {
        let device = context.device.borrow();
        device
            .destroy_surface(&mut context.context.borrow_mut(), &mut surface)
            .unwrap();
    }
    let surface = context
        .create_surface(surfman::SurfaceType::Generic {
            size: Size2D::new(size.width as i32, size.height as i32),
        })
        .unwrap();
    context.bind_surface(surface).unwrap();
    context.make_current().unwrap();
}

fn paint(context: &SurfmanFrameContext, size: PhysicalSize<u32>, color: [u8; 4]) {
    context.prepare_for_rendering();
    let gl = &context.glow_gl;
    // SAFETY: set_surface made this test's Surfman GL context current.
    unsafe {
        gl.disable(glow::SCISSOR_TEST);
        gl.clear_color(0.0, 0.0, 0.0, 1.0);
        gl.clear(glow::COLOR_BUFFER_BIT);
        gl.enable(glow::SCISSOR_TEST);
        gl.scissor(0, 0, size.width as i32, (size.height / 2) as i32);
        gl.clear_color(
            f32::from(color[0]) / 255.0,
            f32::from(color[1]) / 255.0,
            f32::from(color[2]) / 255.0,
            1.0,
        );
        gl.clear(glow::COLOR_BUFFER_BIT);
        // Leave scissor enabled: the staged frame must still copy every row.
        assert_eq!(gl.get_error(), glow::NO_ERROR);
    }
}

fn stage(
    producer: &SurfmanFrameProducer,
    context: &SurfmanFrameContext,
    host: &HostWgpuContext,
) -> AngleFrame {
    let device = context.device.borrow();
    let mut gl_context = context.context.borrow_mut();
    let fbo = checked_surface_fbo(&device, &gl_context, producer.size()).unwrap();
    import_current_frame(
        &producer.angle_dx12_shared,
        &device,
        &mut gl_context,
        &context.glow_gl,
        fbo,
        producer.size(),
        host,
        false,
    )
    .unwrap()
    .expect("real ANGLE path")
}

fn read_pixels(host: &HostWgpuContext, texture: &wgpu::Texture) -> Vec<u8> {
    let extent = texture.size();
    let stride = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = host.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ANGLE pixel qualification"),
        size: u64::from(stride * extent.height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = host.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: Some(extent.height),
            },
        },
        extent,
    );
    let submission = crate::wgpu_compat::submit(&host.queue, encoder.finish()).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| tx.send(result).unwrap());
    host.device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(Duration::from_secs(20)),
        })
        .unwrap();
    rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    let mapped = buffer.slice(..).get_mapped_range();
    #[cfg(graft_wgpu_30_plus)]
    let mapped = mapped.unwrap();
    mapped
        .chunks_exact(stride as usize)
        .flat_map(|row| row[..extent.width as usize * 4].iter().copied())
        .collect()
}

fn check_pixels(
    host: &HostWgpuContext,
    texture: &wgpu::Texture,
    size: PhysicalSize<u32>,
    color: [u8; 4],
    flipped: bool,
) {
    assert_eq!(
        (texture.width(), texture.height()),
        (size.width, size.height)
    );
    let expected: Vec<u8> = (0..size.height)
        .flat_map(|row| {
            let pixel = if (row < size.height / 2) == flipped {
                [0, 0, 0, 255]
            } else {
                color
            };
            std::iter::repeat_n(pixel, size.width as usize).flatten()
        })
        .collect();
    assert_eq!(
        read_pixels(host, texture),
        expected,
        "whole-frame ANGLE pixels {color:?}"
    );
}

#[test]
#[ignore = "requires hardware DX12 and ANGLE libEGL/libGLESv2 on the executable DLL search path"]
fn angle_rotation_fences_held_frames_exhaustion_reuse_and_resize() {
    #[cfg(any(feature = "wgpu-29", graft_wgpu_30_plus))]
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    #[cfg(all(feature = "wgpu-28", not(feature = "wgpu-29"), not(graft_wgpu_30_plus)))]
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12,
        ..Default::default()
    });
    let connection = surfman::Connection::new().unwrap();
    let (adapter, host, angle_adapter) =
        pollster::block_on(instance.enumerate_adapters(wgpu::Backends::DX12))
            .into_iter()
            .filter(|adapter| {
                matches!(
                    adapter.get_info().device_type,
                    wgpu::DeviceType::IntegratedGpu | wgpu::DeviceType::DiscreteGpu
                )
            })
            .find_map(|adapter| {
                let (device, queue) =
                    pollster::block_on(adapter.request_device(&Default::default())).ok()?;
                let angle_adapter =
                    select_adapter_matching_surfman_luid(&connection, &device).ok()?;
                Some((adapter, HostWgpuContext::new(device, queue), angle_adapter))
            })
            .expect("same physical DX12/ANGLE GPU");
    let context = Rc::new(SurfmanFrameContext::new(&connection, &angle_adapter).unwrap());
    context.make_current().unwrap();
    // SAFETY: the test's GL context is current and RENDERER is always defined.
    let renderer = unsafe { context.glow_gl.get_parameter_string(glow::RENDERER) };
    assert!(renderer.contains("ANGLE") && renderer.contains("Direct3D11"));
    eprintln!(
        "ANGLE qualification: {:?}; GL renderer {renderer}",
        adapter.get_info()
    );
    set_surface(&context, SMALL);
    let mut producer = SurfmanFrameProducer::new(context.clone(), SMALL);
    let importer = WgpuTextureImporter::new(host.clone());
    let mut options = ImportOptions::default();
    options.transfer = FrameTransfer::GpuOnly;
    let normalizer = ImportedTextureNormalizer::new(&host.device);
    let snapshot = |lease: AngleFrame, size| {
        lease
            .read(|texture| {
                let (out, submission) = normalizer.snapshot_with_submission(
                    &host.device,
                    &host.queue,
                    texture,
                    size,
                    true,
                    true,
                );
                assert!(submission.is_some());
                Ok(out)
            })
            .unwrap()
    };

    let first_three: [_; SLOT_COUNT] = std::array::from_fn(|index| {
        paint(&context, SMALL, COLORS[index]);
        stage(&producer, &context, &host)
    });
    let [first, second, third] = first_three;
    let first_slot = Rc::as_ptr(&first.slot);
    let warm = producer.angle_dx12_shared.stats.get();
    assert_eq!(
        warm,
        TestStats {
            allocations: 3,
            opens: 3,
            producer_cpu_waits: 0
        }
    );

    paint(&context, SMALL, COLORS[3]);
    for transfer in [FrameTransfer::PreferGpu, FrameTransfer::GpuOnly] {
        options.transfer = transfer;
        assert!(matches!(
            importer.import_frame_with_path(producer.acquire_frame().unwrap(), &options),
            Err(InteropError::GpuFramePoolBusy)
        ));
    }
    let (native_queue, gate) = {
        let cache = producer.angle_dx12_shared.pool.borrow();
        let pool = cache.as_ref().unwrap();
        // SAFETY: the pool owns the live native device to create the test gate.
        let gate = unsafe {
            pool.d3d12
                .CreateFence::<ID3D12Fence>(0, D3D12_FENCE_FLAG_NONE)
        }
        .unwrap();
        (pool.native_queue.clone(), QueueGate(gate))
    };
    // Deliberately hold the host queue ahead of the first read. Dropping the
    // lease before this gate opens must not allow D3D11 to overwrite its slot.
    // SAFETY: QueueGate keeps its fence alive and signals even on unwind.
    unsafe { native_queue.Wait(&gate.0, 1) }.unwrap();
    let first_image = snapshot(first, SMALL);
    let while_pending =
        importer.import_frame_with_path(producer.acquire_frame().unwrap(), &options);
    drop(gate);
    assert!(matches!(while_pending, Err(InteropError::GpuFramePoolBusy)));
    check_pixels(&host, &first_image, SMALL, COLORS[0], true);

    let reused = stage(&producer, &context, &host);
    assert_eq!(first_slot, Rc::as_ptr(&reused.slot));
    assert_eq!(producer.angle_dx12_shared.stats.get(), warm);
    let reused_image = snapshot(reused, SMALL);
    check_pixels(&host, &reused_image, SMALL, COLORS[3], true);
    for color in COLORS.into_iter().cycle().take(24) {
        paint(&context, SMALL, color);
        let frame = stage(&producer, &context, &host);
        assert_eq!(first_slot, Rc::as_ptr(&frame.slot));
        check_pixels(&host, &snapshot(frame, SMALL), SMALL, color, true);
    }
    assert_eq!(producer.angle_dx12_shared.stats.get(), warm);
    check_pixels(&host, &first_image, SMALL, COLORS[0], true);

    let failing = stage(&producer, &context, &host);
    let retired = failing.slot.clone();
    assert!(matches!(
        failing.read::<()>(|_| Err(InteropError::InvalidFrame("injected host failure"))),
        Err(InteropError::InvalidFrame("injected host failure"))
    ));
    assert!(retired.retired.get());
    let replacement = stage(&producer, &context, &host);
    assert!(!Rc::ptr_eq(&retired, &replacement.slot));
    check_pixels(&host, &snapshot(replacement, SMALL), SMALL, COLORS[5], true);
    drop(retired);
    let second_image = snapshot(second, SMALL);
    check_pixels(&host, &second_image, SMALL, COLORS[1], true);

    let stale_prefer_gpu = producer.acquire_frame().unwrap();
    let stale_cpu = producer.acquire_frame().unwrap();
    set_surface(&context, BIG);
    let stale_surface_error = |error: &InteropError| {
        matches!(
            error,
            InteropError::InvalidFrame("Surfman surface changed size before import")
        )
    };
    assert!(stale_surface_error(
        &producer.export_dx12_shared_texture().unwrap_err()
    ));
    producer.set_size(BIG);
    paint(&context, BIG, COLORS[4]);
    options.transfer = FrameTransfer::PreferGpu;
    assert!(matches!(
        importer.import_frame(stale_prefer_gpu, &options),
        Err(InteropError::BothTransfersFailed { gpu, cpu })
            if stale_surface_error(&gpu) && stale_surface_error(&cpu)
    ));
    options.transfer = FrameTransfer::CpuOnly;
    assert!(stale_surface_error(
        &importer.import_frame(stale_cpu, &options).unwrap_err()
    ));
    options.transfer = FrameTransfer::GpuOnly;
    let (new_size, path) = importer
        .import_frame_with_path(producer.acquire_frame().unwrap(), &options)
        .unwrap();
    assert_eq!(path, TransferPath::Gpu);
    assert_eq!(new_size.origin, TextureOrigin::TopLeft);
    assert_eq!(new_size.consumer_sync, crate::SyncMechanism::None);
    let third_image = snapshot(third, SMALL);
    check_pixels(&host, &new_size.texture, BIG, COLORS[4], true);
    check_pixels(&host, &third_image, SMALL, COLORS[2], true);

    // Legacy raw-orientation callers also receive a durable GPU snapshot.
    options.normalize_origin = false;
    paint(&context, BIG, COLORS[5]);
    let raw = importer
        .import_frame(producer.acquire_frame().unwrap(), &options)
        .unwrap();
    assert_eq!(raw.origin, TextureOrigin::BottomLeft);

    // The legacy export remains independently readable after consumption of
    // its descriptor, later exports, producer destruction, and host changes.
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let second_host = HostWgpuContext::new(device, queue);
    let first_export = producer.export_dx12_shared_texture().unwrap();
    let first_key = first_export.allocation_key();
    let first_external = crate::import_dx12_shared_texture(first_export, &second_host).unwrap();
    paint(&context, BIG, COLORS[0]);
    let second_export = producer.export_dx12_shared_texture().unwrap();
    assert_ne!(second_export.allocation_key(), first_key);
    let second_external = crate::import_dx12_shared_texture(second_export, &second_host).unwrap();
    let second_importer = WgpuTextureImporter::new(second_host.clone());
    let paths_before_change = producer.angle_dx12_shared.stats.get();
    let other_device = second_importer
        .import_frame(producer.acquire_frame().unwrap(), &options)
        .unwrap();
    let paths_after_change = producer.angle_dx12_shared.stats.get();
    assert_eq!(
        paths_after_change.allocations,
        paths_before_change.allocations + 1
    );
    assert_eq!(paths_after_change.opens, paths_before_change.opens + 1);
    assert_eq!(paths_after_change.producer_cpu_waits, 0);
    drop(producer);
    check_pixels(&host, &raw.texture, BIG, COLORS[5], false);
    check_pixels(&host, &new_size.texture, BIG, COLORS[4], true);
    check_pixels(&second_host, &other_device.texture, BIG, COLORS[0], false);
    check_pixels(&second_host, &first_external, BIG, COLORS[5], false);
    check_pixels(&second_host, &second_external, BIG, COLORS[0], false);
    eprintln!("ANGLE staging warm-up: {warm:?}; 25 same-size reuses opened and allocated nothing");
}
