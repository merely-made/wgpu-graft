// SPDX-License-Identifier: MPL-2.0
use crate::{HostWgpuContext, ImportedTexture, InteropError, SyncMechanism, TextureOrigin, wgpu};
use dpi::PhysicalSize;

/// How a producer may hand pixels to the host. Displaying CPU pixels still
/// involves an upload to the host device.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FrameTransfer {
    /// Try GPU sharing, then a producer-side CPU copy when available.
    #[default]
    PreferGpu,
    /// Require GPU sharing, even when CPU pixels are available.
    GpuOnly,
    /// Require producer-side CPU pixels; never substitute a GPU handle.
    CpuOnly,
}

/// The path actually taken, not merely the host's preference.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransferPath {
    Gpu,
    Cpu,
}

/// Packed RGBA8 pixels owned by the receiver, with no live producer handle.
pub struct CpuRgbaFrame {
    pub size: PhysicalSize<u32>,
    pub pixels: Vec<u8>,
    pub origin: TextureOrigin,
    pub generation: u64,
}

impl CpuRgbaFrame {
    fn byte_len(size: PhysicalSize<u32>) -> Result<usize, InteropError> {
        let row = size
            .width
            .checked_mul(4)
            .filter(|&v| v > 0)
            .ok_or(InteropError::InvalidFrame("invalid CPU frame width"))?;
        (row as usize)
            .checked_mul(size.height as usize)
            .filter(|&v| v > 0 && v <= isize::MAX as usize)
            .ok_or(InteropError::InvalidFrame("invalid CPU frame height"))
    }

    pub(crate) fn upload(
        mut self,
        host: &HostWgpuContext,
        normalize: bool,
    ) -> Result<ImportedTexture, InteropError> {
        if Self::byte_len(self.size)? != self.pixels.len() {
            return Err(InteropError::InvalidFrame(
                "packed CPU frame length does not match its size",
            ));
        }
        let max = host.device.limits().max_texture_dimension_2d;
        if self.size.width.max(self.size.height) > max {
            return Err(InteropError::InvalidFrame(
                "CPU frame exceeds host texture limits",
            ));
        }
        if normalize && self.origin == TextureOrigin::BottomLeft {
            let stride = self.size.width as usize * 4;
            for y in 0..self.size.height as usize / 2 {
                let (top, bottom) = self
                    .pixels
                    .split_at_mut((self.size.height as usize - 1 - y) * stride);
                top[y * stride..(y + 1) * stride].swap_with_slice(&mut bottom[..stride]);
            }
            self.origin = TextureOrigin::TopLeft;
        }
        let size = wgpu::Extent3d {
            width: self.size.width,
            height: self.size.height,
            depth_or_array_layers: 1,
        };
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let texture = host.device.create_texture(&wgpu::TextureDescriptor {
            #[cfg(feature = "wgpu-31")]
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
            label: Some("graft CPU frame"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        host.queue.write_texture(
            texture.as_image_copy(),
            &self.pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(self.size.width * 4),
                rows_per_image: None,
            },
            size,
        );
        Ok(ImportedTexture {
            texture,
            format,
            size: self.size,
            origin: self.origin,
            generation: self.generation,
            consumer_sync: SyncMechanism::None,
        })
    }

    #[cfg(feature = "gl")]
    pub(crate) fn read_gl(
        gl: &glow::Context,
        fbo: u32,
        size: PhysicalSize<u32>,
        generation: u64,
    ) -> Result<Self, InteropError> {
        use glow::HasContext;
        let bytes = Self::byte_len(size)?;
        let height = i32::try_from(size.height)
            .map_err(|_| InteropError::InvalidFrame("GL frame height too large"))?;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(bytes)
            .map_err(|_| InteropError::InvalidFrame("could not allocate CPU frame"))?;
        pixels.resize(bytes, 0);
        // Read on the producer context, before the host import boundary.
        // Do not leave caller-owned framebuffers, PBOs or pixel-pack settings bound.
        // SAFETY: callers in this crate run this on the producer's context, current on
        // this thread; the framebuffer, PBO and pack state it changes are saved
        // first and restored before returning.
        unsafe {
            let version = gl.version();
            let extensions = gl.supported_extensions();
            let modern = version.major >= 3;
            let has_framebuffers =
                modern || version.is_embedded || extensions.contains("GL_ARB_framebuffer_object");
            if !has_framebuffers && fbo != 0 {
                return Err(InteropError::Unsupported(
                    crate::UnsupportedReason::CpuTransferUnavailable,
                ));
            }
            let (target, binding) = if modern {
                (glow::READ_FRAMEBUFFER, glow::READ_FRAMEBUFFER_BINDING)
            } else {
                (glow::FRAMEBUFFER, glow::FRAMEBUFFER_BINDING)
            };
            let old_fbo = has_framebuffers.then(|| gl.get_parameter_framebuffer(binding));
            if has_framebuffers {
                gl.bind_framebuffer(
                    target,
                    std::num::NonZeroU32::new(fbo).map(glow::NativeFramebuffer),
                );
            }
            let has_pbo = modern
                || (!version.is_embedded && (version.major, version.minor) >= (2, 1))
                || extensions.contains("GL_ARB_pixel_buffer_object")
                || extensions.contains("GL_EXT_pixel_buffer_object")
                || extensions.contains("GL_NV_pixel_buffer_object");
            let old_pack =
                has_pbo.then(|| gl.get_parameter_buffer(glow::PIXEL_PACK_BUFFER_BINDING));
            if has_pbo {
                gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
            }
            let has_layout =
                modern || !version.is_embedded || extensions.contains("GL_NV_pack_subimage");
            // Reversed pack rows are optional vendor state, notably on ANGLE.
            let settings = [
                (glow::PACK_ALIGNMENT, 1, true),
                (glow::PACK_ROW_LENGTH, 0, has_layout),
                (glow::PACK_SKIP_ROWS, 0, has_layout),
                (glow::PACK_SKIP_PIXELS, 0, has_layout),
                (
                    0x93A4,
                    0,
                    extensions.contains("GL_ANGLE_pack_reverse_row_order"),
                ),
                (0x8758, 0, extensions.contains("GL_MESA_pack_invert")),
            ];
            let saved = settings.map(|(key, value, enabled)| {
                enabled.then(|| {
                    let old = gl.get_parameter_i32(key);
                    gl.pixel_store_i32(key, value);
                    (key, old)
                })
            });
            gl.read_pixels(
                0,
                0,
                size.width as i32,
                height,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(Some(&mut pixels)),
            );
            let error = gl.get_error();
            for (key, value) in saved.into_iter().flatten() {
                gl.pixel_store_i32(key, value);
            }
            if let Some(buffer) = old_pack {
                gl.bind_buffer(glow::PIXEL_PACK_BUFFER, buffer);
            }
            if let Some(framebuffer) = old_fbo {
                gl.bind_framebuffer(target, framebuffer);
            }
            if error != glow::NO_ERROR {
                return Err(InteropError::OpenGl(format!(
                    "CPU framebuffer read failed: {error:#x}"
                )));
            }
        }
        Ok(Self {
            size,
            pixels,
            origin: TextureOrigin::BottomLeft,
            generation,
        })
    }
}
