// SPDX-License-Identifier: MPL-2.0
use super::*;

pub(super) fn verify_completed_snapshot() {
    use glow::HasContext;
    use grafting::surfman_gl::{SurfmanFrameContext, SurfmanFrameProducer};
    use grafting::{OwnedNativeImage, PixelFormat};
    use std::{
        rc::Rc,
        time::{Duration, Instant},
    };
    let host = setup_vulkan_host();
    let connection = surfman::Connection::new().expect("native EGL connection");
    let adapter = connection.create_adapter().expect("GL adapter");
    let context = Rc::new(SurfmanFrameContext::new(&connection, &adapter).expect("GL context"));
    let surface = context
        .create_surface(surfman::SurfaceType::Generic {
            size: euclid::default::Size2D::new(WIDTH as i32, HEIGHT as i32),
        })
        .expect("GL surface");
    context.bind_surface(surface).expect("bind source");
    context.make_current().expect("make current");
    context.prepare_for_rendering();
    let mut producer = SurfmanFrameProducer::new(context.clone(), PhysicalSize::new(WIDTH, HEIGHT));
    let gl = &context.glow_gl;
    // SAFETY: the context was made current on this thread above, so these GL calls
    // target its bound surface.
    unsafe {
        eprintln!(
            "native GL renderer: {}",
            gl.get_parameter_string(glow::RENDERER)
        );
        gl.disable(glow::SCISSOR_TEST);
        gl.clear_color(0., 0., 1., 1.);
        gl.clear(glow::COLOR_BUFFER_BIT);
        gl.enable(glow::SCISSOR_TEST);
        gl.scissor(0, 0, WIDTH as i32 / 2, HEIGHT as i32 / 2);
        gl.clear_color(0., 1., 0., 1.);
        gl.clear(glow::COLOR_BUFFER_BIT);
        gl.scissor(
            WIDTH as i32 / 2,
            HEIGHT as i32 / 2,
            WIDTH as i32 / 2,
            HEIGHT as i32 / 2,
        );
        gl.clear_color(0.5, 0., 0., 0.5);
        gl.clear(glow::COLOR_BUFFER_BIT);
    }
    // A CPU-only host must receive this very framebuffer, even on a machine
    // where the GPU path also works. Reading after host import wouldn't test that.
    let invert_pack_rows = gl.supported_extensions().contains("GL_MESA_pack_invert");
    // SAFETY: the context is current on this thread; these pack parameters are valid
    // enums (0x8758 only when GL_MESA_pack_invert is present).
    unsafe {
        gl.pixel_store_i32(glow::PACK_ROW_LENGTH, WIDTH as i32 + 4);
        if invert_pack_rows {
            gl.pixel_store_i32(0x8758, 1);
        }
    }
    let mut options = ImportOptions::default();
    options.transfer = grafting::FrameTransfer::CpuOnly;
    let source = grafting::FrameProducer::acquire_frame(&mut producer).expect("new GL frame");
    let (cpu, path) = WgpuTextureImporter::new(host.clone())
        .import_frame_with_path(source, &options)
        .unwrap();
    assert_eq!(path, grafting::TransferPath::Cpu);
    let cpu_pixels = readback_rgba(&host.device, &host.queue, &cpu.texture, WIDTH, HEIGHT);
    // SAFETY: the context is current on this thread; the pack state set above is
    // checked and reset here.
    unsafe {
        assert_eq!(
            gl.get_parameter_i32(glow::PACK_ROW_LENGTH),
            WIDTH as i32 + 4
        );
        gl.pixel_store_i32(glow::PACK_ROW_LENGTH, 0);
        if invert_pack_rows {
            assert_eq!(gl.get_parameter_i32(0x8758), 1);
            gl.pixel_store_i32(0x8758, 0);
        }
    }

    // Disable just the available native route while keeping a real producer
    // and a real device for the upload. The strict policy must never read CPU.
    // SAFETY: the context is current on this thread and the query only reads state.
    let source_fbo = unsafe { gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING) };
    // SAFETY: the context stays current on this thread; a null loader is allowed.
    let mut raw = unsafe {
        grafting::raw_gl::producer::RawGlFrameProducer::new(
            gl.clone(),
            |_| std::ptr::null(),
            source_fbo.map_or(0, |fbo| fbo.0.get()),
            PhysicalSize::new(WIDTH, HEIGHT),
        )
    };
    let raw_importer = WgpuTextureImporter::new(host.clone());
    options.transfer = grafting::FrameTransfer::GpuOnly;
    let source = grafting::FrameProducer::acquire_frame(&mut raw).unwrap();
    assert!(
        raw_importer
            .import_frame_with_path(source, &options)
            .is_err()
    );
    options.transfer = grafting::FrameTransfer::PreferGpu;
    let source = grafting::FrameProducer::acquire_frame(&mut raw).unwrap();
    let (snapshot, path) = raw_importer
        .import_frame_with_path(source, &options)
        .unwrap();
    assert_eq!(path, grafting::TransferPath::Cpu);
    assert_eq!(
        readback_rgba(&host.device, &host.queue, &snapshot.texture, WIDTH, HEIGHT),
        cpu_pixels
    );
    let mut incompatible = host.clone();
    incompatible.backend = grafting::InteropBackend::Unknown;
    let importer = WgpuTextureImporter::new(incompatible);
    options.transfer = grafting::FrameTransfer::GpuOnly;
    let source = grafting::FrameProducer::acquire_frame(&mut producer).unwrap();
    assert!(matches!(
        importer.import_frame_with_path(source, &options),
        Err(grafting::InteropError::Unsupported(
            grafting::UnsupportedReason::HostBackendUnavailable
        ))
    ));
    options.transfer = grafting::FrameTransfer::PreferGpu;
    let source = grafting::FrameProducer::acquire_frame(&mut producer).unwrap();
    let (fallback, path) = importer.import_frame_with_path(source, &options).unwrap();
    assert_eq!(path, grafting::TransferPath::Cpu);
    assert_eq!(
        readback_rgba(&host.device, &host.queue, &fallback.texture, WIDTH, HEIGHT),
        cpu_pixels
    );
    let mut pending = producer
        .export_dmabuf_frame()
        .expect("begin owned snapshot");
    let mut host_snapshots = [
        (
            producer.export_dmabuf_frame().unwrap(),
            &host,
            grafting::FrameTransfer::GpuOnly,
        ),
        (
            producer.export_dmabuf_frame().unwrap(),
            &host,
            grafting::FrameTransfer::PreferGpu,
        ),
        (
            producer.export_dmabuf_frame().unwrap(),
            importer.host(),
            grafting::FrameTransfer::PreferGpu,
        ),
        (
            producer.export_dmabuf_frame().unwrap(),
            importer.host(),
            grafting::FrameTransfer::GpuOnly,
        ),
    ];
    // A snapshot must not alias a mutable Servo back buffer. Overwrite the
    // source before polling; the exported frame must retain the earlier paint.
    // SAFETY: the context is current on this thread, so these GL calls target its
    // bound surface.
    unsafe {
        gl.disable(glow::SCISSOR_TEST);
        gl.clear_color(1., 1., 0., 1.);
        gl.clear(glow::COLOR_BUFFER_BIT);
        gl.flush();
    }
    let start = Instant::now();
    let native_foreign_import = cfg!(graft_wgpu_30_plus);
    let mut preferred_texture = None;
    for (snapshot, destination, policy) in &mut host_snapshots {
        let result = loop {
            match snapshot.try_import_frame(destination, *policy) {
                Ok(None) => assert!(
                    start.elapsed() < Duration::from_secs(5),
                    "host snapshot completion bound"
                ),
                result => break result,
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        let compatible = destination.backend == host.backend;
        if *policy == grafting::FrameTransfer::GpuOnly && !compatible {
            assert!(result.is_err(), "strict GPU accepted an unusable host");
        } else if *policy == grafting::FrameTransfer::GpuOnly && !native_foreign_import {
            assert_foreign_queue_refusal(result.map(|_| ()));
        } else {
            let (texture, path) = result.unwrap().unwrap();
            let expected = if compatible && native_foreign_import {
                grafting::TransferPath::Gpu
            } else {
                grafting::TransferPath::Cpu
            };
            assert_eq!(path, expected);
            assert_eq!(
                readback_rgba(&host.device, &host.queue, &texture.texture, WIDTH, HEIGHT),
                cpu_pixels
            );
            if compatible && *policy == grafting::FrameTransfer::PreferGpu {
                preferred_texture = Some(texture.texture);
            }
        }
    }
    drop(host_snapshots);
    let frame = loop {
        if let Some(frame) = pending.try_take_frame().expect("nonblocking poll") {
            break frame;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "GL snapshot completion bound"
        );
        std::thread::sleep(Duration::from_millis(1));
    };
    assert!(
        pending.try_take_frame().unwrap().is_none(),
        "one take per snapshot"
    );
    assert_eq!(frame.metadata().format, PixelFormat::Rgba8Unorm);
    let (_, image, sync) = frame.into_parts();
    assert!(matches!(sync, grafting::FrameSync::None));
    let OwnedNativeImage::DmaBufImage(image) = image else {
        panic!("owned DMA-BUF")
    };
    let (buffers, planes, fourcc, modifier) = image.into_parts();
    eprintln!("snapshot fourcc={fourcc:#x} modifier={modifier:#x} planes={planes:?}");
    let descriptor = grafting::vulkan_dmabuf::VulkanDmaBufImport::new(
        PhysicalSize::new(WIDTH, HEIGHT),
        wgpu::TextureFormat::Rgba8Unorm,
        fourcc,
        modifier,
        buffers,
        planes
            .into_iter()
            .map(|p| grafting::vulkan_dmabuf::VulkanDmaBufPlane {
                buffer_index: p.buffer_index as usize,
                offset: p.offset,
                stride: p.stride,
            })
            .collect(),
        grafting::vulkan_dmabuf::VulkanDmaBufQueueOwnership::Foreign,
    )
    .unwrap();
    let direct_import = grafting::vulkan_dmabuf::import_dmabuf(descriptor, &host);
    let texture = if native_foreign_import {
        direct_import.expect("native Vulkan import")
    } else {
        assert_foreign_queue_refusal(direct_import.map(|_| ()));
        preferred_texture.expect("PreferGpu retained the CPU upload")
    };
    drop(pending);
    drop(producer);
    let mut surface = context.unbind_surface().unwrap().unwrap();
    context
        .device
        .borrow()
        .destroy_surface(&mut context.context.borrow_mut(), &mut surface)
        .unwrap();
    drop(context);
    // The producer, GL snapshot, EGLImage and exported descriptor custody are
    // now gone. Read only the consumer allocation on the hardware Vulkan queue.
    let pixels = readback_rgba(&host.device, &host.queue, &texture, WIDTH, HEIGHT);
    assert_eq!(
        pixels, cpu_pixels,
        "completed snapshot changed after release"
    );
    for (x, y, expected) in [
        (8, 8, [0, 0, 255, 255]),
        (WIDTH - 8, 8, [128, 0, 0, 128]),
        (8, HEIGHT - 8, [0, 255, 0, 255]),
        (WIDTH - 8, HEIGHT - 8, [0, 0, 255, 255]),
    ] {
        let offset = ((y * WIDTH + x) * 4) as usize;
        assert_eq!(
            &pixels[offset..offset + 4],
            &expected,
            "top-left pixel ({x},{y})"
        );
    }
    host.device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("test cleanup");
}

fn assert_foreign_queue_refusal(result: Result<(), grafting::InteropError>) {
    let Err(grafting::InteropError::Vulkan(reason)) = result else {
        panic!("expected the foreign-queue version refusal, got {result:?}");
    };
    assert_eq!(
        reason,
        "foreign-queue DMABUF import requires wgpu 30 so the established \
         RESOURCE state can be registered at the HAL boundary"
    );
    eprintln!("foreign-queue DMA-BUF refused: {reason}");
}
