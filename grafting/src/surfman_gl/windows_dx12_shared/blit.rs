// SPDX-License-Identifier: MPL-2.0

//! Copy a current ANGLE framebuffer into a D3D11 shared texture.

use dpi::PhysicalSize;
use euclid::default::Size2D;
use glow::HasContext;
use windows::{Win32::Graphics::Direct3D11::ID3D11Texture2D, core::Interface};

use crate::InteropError;

fn resize_trace_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("GRAFT_SERVO_RESIZE_TRACE").as_deref() == Ok("1"))
}

/// Wrap `d3d11_texture` as a transient ANGLE EGL pbuffer, blit `source_fbo` into
/// it, and destroy the transient. The D3D11 texture (and any wgpu/D3D12 resource
/// aliasing it) keeps the rendered content.
///
/// `finish` is used only for diagnostics and the slow, unfenced legacy export.
pub(super) fn blit_source_into_d3d11_texture(
    surfman_device: &surfman::Device,
    surfman_context: &mut surfman::Context,
    glow_gl: &glow::Context,
    d3d11_texture: &ID3D11Texture2D,
    source_fbo: u32,
    size: PhysicalSize<u32>,
    finish: bool,
) -> Result<(), InteropError> {
    if resize_trace_enabled() {
        let actual = surfman_device
            .context_surface_info(surfman_context)
            .map(|surface| {
                surface.map(|surface| (surface.id, surface.size, surface.framebuffer_object))
            });
        eprintln!(
            "[servo-resize-trace] dx12-source requested={size:?} source-fbo={source_fbo} actual={actual:?}"
        );
    }
    // SAFETY: this is a matching texture on the current context's ANGLE
    // device. Adopt exactly the cloned COM reference in surfman's ABI type.
    let surface_texture = unsafe {
        let texture_size = Size2D::new(size.width as i32, size.height as i32);
        let raw = d3d11_texture.clone().into_raw();
        let texture_comptr = wio::com::ComPtr::from_raw(raw as *mut _);

        surfman_device
            .create_surface_texture_from_texture(surfman_context, &texture_size, texture_comptr)
            .map_err(|err| {
                InteropError::Surfman(format!(
                    "create_surface_texture_from_texture failed: {err:?}"
                ))
            })?
    };

    let blit = surfman_device
        .surface_texture_object(&surface_texture)
        .ok_or_else(|| InteropError::OpenGl("ANGLE returned no GL texture for pbuffer".into()))
        .and_then(|texture| blit_fbo_to_gl_texture(glow_gl, source_fbo, texture, size));
    if finish {
        // SAFETY: the producer's Surfman GL context is still current.
        unsafe { glow_gl.finish() };
    }

    // Tear down the transient pbuffer. The underlying D3D11 texture stays alive
    // via the caller's COM reference.
    let mut inner_surface = surfman_device
        .destroy_surface_texture(surfman_context, surface_texture)
        .map_err(|(err, _)| {
            InteropError::Surfman(format!("destroy_surface_texture failed: {err:?}"))
        })?;
    surfman_device
        .destroy_surface(surfman_context, &mut inner_surface)
        .map_err(|err| InteropError::Surfman(format!("destroy_surface failed: {err:?}")))?;

    blit?;
    // SAFETY: the producer's GL context remains current after transient cleanup.
    let error = unsafe { glow_gl.get_error() };
    if error != glow::NO_ERROR {
        return Err(InteropError::OpenGl(format!(
            "ANGLE shared-texture blit reported GL error {error:#x}"
        )));
    }
    Ok(())
}

/// Blit `source_fbo` into the GL texture backing the ANGLE EGL pbuffer.
///
/// No Y-flip here: the path reports `TextureOrigin::BottomLeft` and the single
/// canonical flip-to-top-left is done by the importer's normalizer. Flipping
/// here too would double-flip (upside down).
fn blit_fbo_to_gl_texture(
    gl: &glow::Context,
    source_fbo: u32,
    gl_texture: glow::Texture,
    size: PhysicalSize<u32>,
) -> Result<(), InteropError> {
    // SAFETY: the producer context is current and owns both GL objects.
    unsafe {
        let draw_framebuffer = gl.create_framebuffer().map_err(InteropError::OpenGl)?;
        let previous_read =
            std::num::NonZeroU32::new(gl.get_parameter_i32(glow::READ_FRAMEBUFFER_BINDING) as u32)
                .map(glow::NativeFramebuffer);
        let previous_draw =
            std::num::NonZeroU32::new(gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING) as u32)
                .map(glow::NativeFramebuffer);
        gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(draw_framebuffer));
        gl.framebuffer_texture_2d(
            glow::DRAW_FRAMEBUFFER,
            glow::COLOR_ATTACHMENT0,
            glow::TEXTURE_2D,
            Some(gl_texture),
            0,
        );

        let read_framebuffer = std::num::NonZeroU32::new(source_fbo).map(glow::NativeFramebuffer);
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, read_framebuffer);

        let (w, h) = (size.width as i32, size.height as i32);
        if resize_trace_enabled() {
            let mut viewport = [0; 4];
            let mut scissor = [0; 4];
            gl.get_parameter_i32_slice(glow::VIEWPORT, &mut viewport);
            gl.get_parameter_i32_slice(glow::SCISSOR_BOX, &mut scissor);
            let enabled = gl.is_enabled(glow::SCISSOR_TEST);
            let read = gl.get_parameter_i32(glow::READ_FRAMEBUFFER_BINDING);
            let draw = gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING);
            eprintln!(
                "[servo-resize-trace] dx12-blit extent={size:?} viewport={viewport:?} scissor={scissor:?} scissor-enabled={enabled} read-fbo={read} draw-fbo={draw}"
            );
        }
        let scissor = gl.is_enabled(glow::SCISSOR_TEST);
        if scissor {
            gl.disable(glow::SCISSOR_TEST);
        }
        gl.blit_framebuffer(
            0,
            0,
            w,
            h,
            0,
            0,
            w,
            h,
            glow::COLOR_BUFFER_BIT,
            glow::NEAREST,
        );
        if scissor {
            gl.enable(glow::SCISSOR_TEST);
        }
        gl.flush();

        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, previous_read);
        gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, previous_draw);
        gl.delete_framebuffer(draw_framebuffer);
    }
    Ok(())
}
