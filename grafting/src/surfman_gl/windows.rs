// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use crate::{
    GlFramebufferSource, HostWgpuContext, ImportOptions, ImportedTexture, InteropError,
    SyncMechanism, TextureOrigin,
};

use super::SurfmanGlFrameSource;

pub(super) fn import_current_frame(
    source: &SurfmanGlFrameSource,
    frame: &GlFramebufferSource,
    host: &HostWgpuContext,
    _options: &ImportOptions,
) -> Result<ImportedTexture, InteropError> {
    let device = &source.context.device.borrow();
    let mut context = source.context.context.borrow_mut();

    // Make the context current WITH the surface still bound so that
    // eglGetCurrentSurface(EGL_DRAW) returns the ANGLE pbuffer.
    // Servo may have released the context after rendering; this restores it.
    device
        .make_context_current(&mut context)
        .map_err(|err| InteropError::Surfman(format!("{err:?}")))?;

    // ── Fast path: ANGLE D3D11 share handle (zero-copy, no GL extension needed) ──
    // The context is now current with the pbuffer as the draw surface, so
    // eglQuerySurfacePointerANGLE can retrieve the backing D3D11 handle.
    match crate::raw_gl::angle_d3d11::import_angle_d3d11_frame(source.size, host) {
        Ok(texture) => {
            return Ok(ImportedTexture {
                texture,
                format: wgpu::TextureFormat::Bgra8Unorm,
                size: frame.size(),
                origin: TextureOrigin::BottomLeft,
                generation: source.generation,
                consumer_sync: SyncMechanism::ImplicitGlFlush,
            });
        },
        Err(_) => {
            // Not an ANGLE context, or Vulkan backend unavailable; try GL extension path.
        },
    }

    // ── Slow path: GL_EXT_memory_object_win32 (non-ANGLE Vulkan GL) ──────────────
    let surface = device
        .unbind_surface_from_context(&mut context)
        .map_err(|err| InteropError::Surfman(format!("{err:?}")))?
        .ok_or(InteropError::InvalidFrame("no surfman surface available"))?;

    device
        .make_context_current(&mut context)
        .map_err(|err| InteropError::Surfman(format!("{err:?}")))?;

    let surface_info = device.surface_info(&surface);
    let source_fbo = surface_info
        .framebuffer_object
        .map(|fb| fb.0.get())
        .unwrap_or(0);

    // SAFETY: the surfman context was made current just above, and the loader
    // resolves entry points through that same context.
    let result = unsafe { crate::raw_gl::windows::import_gl_framebuffer_vulkan_win32(
        &source.context.glow_gl,
        &|name| device.get_proc_address(&context, name),
        source_fbo,
        source.size,
        host,
    ) };

    let rebind = device
        .bind_surface_to_context(&mut context, surface)
        .map_err(|(err, mut surface)| {
            let _ = device.destroy_surface(&mut context, &mut surface);
            InteropError::Surfman(format!("rebind after import failed: {err:?}"))
        });

    let texture = result?;
    rebind?;

    Ok(ImportedTexture {
        texture,
        format: wgpu::TextureFormat::Rgba8Unorm,
        size: frame.size(),
        origin: TextureOrigin::BottomLeft,
        generation: source.generation,
        consumer_sync: SyncMechanism::ImplicitGlFlush,
    })
}

/// Snapshot an ANGLE allocation with a GPU wait/read/signal handoff.
/// The raw DX12 extension fallback below is only for non-ANGLE contexts.
pub(super) fn import_dx12_with_host_read(
    source: &SurfmanGlFrameSource,
    frame: &GlFramebufferSource,
    host: &HostWgpuContext,
    options: &ImportOptions,
    read: &mut dyn FnMut(ImportedTexture, bool) -> Result<ImportedTexture, InteropError>,
) -> Result<ImportedTexture, InteropError> {
    let angle = {
        let device = source.context.device.borrow();
        let mut context = source.context.context.borrow_mut();
        device
            .make_context_current(&mut context)
            .map_err(|err| InteropError::Surfman(format!("{err:?}")))?;
        let bound_fbo = super::checked_surface_fbo(&device, &context, source.size)?;
        super::windows_dx12_shared::import_current_frame(
            &source.angle_dx12_shared,
            &device,
            &mut context,
            &source.context.glow_gl,
            bound_fbo,
            source.size,
            host,
            options.diagnostic_gpu_sync.wait_for_producer(),
        )?
    };
    if let Some(angle) = angle {
        return angle.read(|texture| {
            read(
                ImportedTexture {
                    texture: texture.clone(),
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    size: frame.size(),
                    origin: TextureOrigin::BottomLeft,
                    generation: source.generation,
                    // The two-way fence is internal to this snapshot.
                    consumer_sync: SyncMechanism::None,
                },
                true,
            )
        });
    }
    if options.diagnostic_gpu_sync != crate::DiagnosticGpuSync::Existing {
        return Err(InteropError::InvalidFrame(
            "GPU sync diagnostic requires ANGLE D3D11",
        ));
    }
    read(import_current_frame_dx12(source, frame, host)?, false)
}

/// Slow GL_EXT_memory_object_win32 compatibility path for non-ANGLE GL.
pub(super) fn import_current_frame_dx12(
    source: &SurfmanGlFrameSource,
    frame: &GlFramebufferSource,
    host: &HostWgpuContext,
) -> Result<ImportedTexture, InteropError> {
    let device = source.context.device.borrow();
    let mut context = source.context.context.borrow_mut();

    let surface = device
        .unbind_surface_from_context(&mut context)
        .map_err(|err| InteropError::Surfman(format!("{err:?}")))?
        .ok_or(InteropError::InvalidFrame("no surfman surface available"))?;

    device
        .make_context_current(&mut context)
        .map_err(|err| InteropError::Surfman(format!("{err:?}")))?;

    let surface_info = device.surface_info(&surface);
    let source_fbo = surface_info
        .framebuffer_object
        .map(|fb| fb.0.get())
        .unwrap_or(0);

    // SAFETY: the surfman context was made current just above, and the loader
    // resolves entry points through that same context.
    let result = unsafe { crate::raw_gl::dx12::import_gl_framebuffer_dx12(
        &source.context.glow_gl,
        &|name| device.get_proc_address(&context, name),
        source_fbo,
        source.size,
        host,
    ) };

    let rebind = device
        .bind_surface_to_context(&mut context, surface)
        .map_err(|(err, mut surface)| {
            let _ = device.destroy_surface(&mut context, &mut surface);
            InteropError::Surfman(format!("rebind after import failed: {err:?}"))
        });

    let texture = result?;
    rebind?;

    Ok(ImportedTexture {
        texture,
        format: wgpu::TextureFormat::Rgba8Unorm,
        size: frame.size(),
        origin: TextureOrigin::BottomLeft,
        generation: source.generation,
        consumer_sync: SyncMechanism::ImplicitGlFlush,
    })
}
