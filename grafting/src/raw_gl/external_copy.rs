// SPDX-License-Identifier: MPL-2.0
//! Shared GL copy and cleanup for external-memory textures.
use crate::{InteropError, gl_bindings as gl};
use ash::vk;
use glow::HasContext;
use std::ffi::c_void;
// Own the Vulkan objects during fallible setup, then move the same guard
// into wgpu's texture release callback.
pub(super) struct ExternalAllocation {
    pub device: ash::Device,
    pub image: vk::Image,
    pub memory: vk::DeviceMemory,
}

impl Drop for ExternalAllocation {
    fn drop(&mut self) {
        // SAFETY: this guard uniquely owns both handles on this device.
        unsafe {
            self.device.destroy_image(self.image, None);
            self.device.free_memory(self.memory, None);
        }
    }
}

pub(super) fn entry_points(
    context: &glow::Context,
    loader: &dyn Fn(&str) -> *const c_void,
) -> Result<gl::Gles2, InteropError> {
    let api = gl::Gles2::load_with(loader);
    #[cfg(target_os = "windows")]
    let (extension, available) = (
        "GL_EXT_memory_object_win32",
        api.ImportMemoryWin32HandleEXT.is_loaded(),
    );
    #[cfg(not(target_os = "windows"))]
    let (extension, available) = ("GL_EXT_memory_object_fd", api.ImportMemoryFdEXT.is_loaded());
    if !context.supported_extensions().contains(extension)
        || !available
        || !api.CreateMemoryObjectsEXT.is_loaded()
        || !api.MemoryObjectParameterivEXT.is_loaded()
        || !api.DeleteMemoryObjectsEXT.is_loaded()
        || !api.TexStorageMem2DEXT.is_loaded()
    {
        return Err(InteropError::OpenGl(format!("{extension} is unavailable")));
    }
    Ok(api)
}

/// A successful import takes the POSIX fd; on Windows the app owns the handle throughout.
pub(super) fn check_memory_import(context: &glow::Context) -> Result<(), InteropError> {
    // SAFETY: import runs on the producer's current GL context.
    let error = unsafe { context.get_error() };
    if error == gl::NO_ERROR {
        Ok(())
    } else {
        Err(InteropError::OpenGl(format!(
            "importing GL memory object: {error:#x}"
        )))
    }
}

pub(super) fn copy(
    gl: &glow::Context,
    gl_with_extensions: &gl::Gles2,
    source_fbo: u32,
    size: dpi::PhysicalSize<u32>,
    dedicated: bool,
    import: impl FnOnce(u32) -> Result<(), InteropError>,
) -> Result<(), InteropError> {
    // SAFETY: entry_points checked the commands on the current context.
    // The caller owns the external storage throughout the blit and cleanup.
    unsafe {
        let previous_error = gl.get_error();
        if previous_error != gl::NO_ERROR {
            return Err(InteropError::OpenGl(format!(
                "previous GL operation failed: {previous_error:#x}"
            )));
        }
        let previous_texture = gl.get_parameter_texture(gl::TEXTURE_BINDING_2D);
        let previous_read = gl.get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING);
        let previous_draw = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
        let scissor = gl.is_enabled(glow::SCISSOR_TEST);
        let mut memory_object = 0;
        let mut texture = None;
        let mut framebuffer = None;
        let copy = (|| {
            gl_with_extensions.CreateMemoryObjectsEXT(1, &mut memory_object);
            if dedicated {
                gl_with_extensions.MemoryObjectParameterivEXT(
                    memory_object,
                    gl::DEDICATED_MEMORY_OBJECT_EXT,
                    &1,
                );
            }
            let error = gl.get_error();
            if error != gl::NO_ERROR {
                return Err(InteropError::OpenGl(format!(
                    "creating GL memory object: {error:#x}"
                )));
            }
            import(memory_object)?;
            texture = Some(gl.create_texture().map_err(InteropError::OpenGl)?);
            gl.bind_texture(gl::TEXTURE_2D, texture);
            gl_with_extensions.TexStorageMem2DEXT(
                gl::TEXTURE_2D,
                1,
                gl::RGBA8,
                size.width as i32,
                size.height as i32,
                memory_object,
                0,
            );
            framebuffer = Some(gl.create_framebuffer().map_err(InteropError::OpenGl)?);
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, framebuffer);
            gl.framebuffer_texture_2d(
                glow::DRAW_FRAMEBUFFER,
                gl::COLOR_ATTACHMENT0,
                gl::TEXTURE_2D,
                texture,
                0,
            );
            gl.bind_framebuffer(
                glow::READ_FRAMEBUFFER,
                std::num::NonZeroU32::new(source_fbo).map(glow::NativeFramebuffer),
            );
            gl.disable(glow::SCISSOR_TEST);
            gl.blit_framebuffer(
                0,
                0,
                size.width as i32,
                size.height as i32,
                0,
                size.height as i32,
                size.width as i32,
                0,
                gl::COLOR_BUFFER_BIT,
                gl::NEAREST,
            );
            let error = gl.get_error();
            if error != gl::NO_ERROR {
                return Err(InteropError::OpenGl(format!(
                    "copying GL framebuffer: {error:#x}"
                )));
            }
            gl.flush();
            Ok(())
        })();
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, previous_read);
        gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, previous_draw);
        gl.bind_texture(gl::TEXTURE_2D, previous_texture);
        if scissor {
            gl.enable(glow::SCISSOR_TEST);
        }
        if let Some(fbo) = framebuffer {
            gl.delete_framebuffer(fbo);
        }
        if let Some(tex) = texture {
            gl.delete_texture(tex);
        }
        if memory_object != 0 {
            gl_with_extensions.DeleteMemoryObjectsEXT(1, &memory_object);
        }
        copy
    }
}
