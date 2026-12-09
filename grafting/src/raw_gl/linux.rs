// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! GL framebuffer import via Vulkan external memory (Linux/Android).
//!
//! Imports a GL framebuffer into a `wgpu::Texture` by:
//! 1. Creating a Vulkan image with external memory (opaque FD)
//! 2. Importing the FD into GL via `GL_EXT_memory_object_fd`
//! 3. Blitting from the source FBO to the shared GL texture
//! 4. Wrapping the Vulkan image as a `wgpu::Texture`

use ash::vk;
use dpi::PhysicalSize;
use std::ffi::c_void;
use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd};

use crate::{HostWgpuContext, InteropError, gl_bindings as gl};

/// Import a GL framebuffer into a `wgpu::Texture` via Vulkan external memory.
///
/// # Arguments
///
/// * `gl` - A glow GL context for texture and framebuffer operations
/// * `gl_extension_loader` - Function to load GL extension entry points (e.g.
///   `GL_EXT_memory_object_fd`). Typically wraps `eglGetProcAddress` or equivalent.
/// * `source_fbo` - The GL framebuffer object to read from. Pass 0 for the default framebuffer.
/// * `size` - Dimensions of the framebuffer content to import.
/// * `host` - The host wgpu context (device + queue) that will own the resulting texture.
///
/// The returned texture is `Rgba8Unorm` with top-left origin (Y-flipped during blit).
///
/// # Safety
///
/// `gl` must be current on the calling thread, and `gl_extension_loader` must
/// return valid entry points for that context (or null for missing ones).
pub unsafe fn import_gl_framebuffer_vulkan(
    gl: &glow::Context,
    gl_extension_loader: &dyn Fn(&str) -> *const c_void,
    source_fbo: u32,
    size: PhysicalSize<u32>,
    host: &HostWgpuContext,
) -> Result<wgpu::Texture, InteropError> {
    use super::external_copy::ExternalAllocation;

    // SAFETY: this function's contract keeps `gl` current with a valid loader.
    // Vulkan objects are created on the HAL device and owned by the returned texture.
    unsafe {
        let hal_device = host.device.as_hal::<wgpu::wgc::api::Vulkan>().ok_or(
            InteropError::BackendMismatch {
                expected: "Vulkan",
                actual: "non-Vulkan",
            },
        )?;
        if !hal_device
            .enabled_device_extensions()
            .contains(&ash::khr::external_memory_fd::NAME)
        {
            return Err(InteropError::Vulkan(
                "host device did not enable VK_KHR_external_memory_fd".into(),
            ));
        }
        let api = super::external_copy::entry_points(gl, gl_extension_loader)?;
        let vulkan_device = hal_device.raw_device().clone();
        let vulkan_instance = hal_device.shared_instance().raw_instance();
        let physical_device = hal_device.raw_physical_device();

        let mut external_memory_image_info = vk::ExternalMemoryImageCreateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD);

        let vulkan_image = vulkan_device
            .create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(vk::Format::R8G8B8A8_UNORM)
                    .extent(vk::Extent3D {
                        width: size.width,
                        height: size.height,
                        depth: 1,
                    })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(
                        vk::ImageUsageFlags::SAMPLED
                            | vk::ImageUsageFlags::COLOR_ATTACHMENT
                            | vk::ImageUsageFlags::TRANSFER_SRC,
                    )
                    .sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .initial_layout(vk::ImageLayout::UNDEFINED)
                    .push_next(&mut external_memory_image_info),
                None,
            )
            .map_err(|err| InteropError::Vulkan(err.to_string()))?;

        let mut allocation = ExternalAllocation {
            device: vulkan_device.clone(),
            image: vulkan_image,
            memory: vk::DeviceMemory::null(),
        };
        let memory_requirements = vulkan_device.get_image_memory_requirements(vulkan_image);
        let memory_properties =
            vulkan_instance.get_physical_device_memory_properties(physical_device);
        let memory_type_index = memory_properties.memory_types
            [..memory_properties.memory_type_count as usize]
            .iter()
            .enumerate()
            .position(|(i, mem_type)| {
                (memory_requirements.memory_type_bits & (1 << i)) != 0
                    && mem_type
                        .property_flags
                        .contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
            })
            .ok_or_else(|| {
                InteropError::Vulkan("no DEVICE_LOCAL memory type compatible with image".into())
            })? as u32;

        let mut dedicated_allocate_info =
            vk::MemoryDedicatedAllocateInfo::default().image(vulkan_image);
        let mut export_info = vk::ExportMemoryAllocateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD);

        let memory = vulkan_device
            .allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(memory_requirements.size)
                    .memory_type_index(memory_type_index)
                    .push_next(&mut dedicated_allocate_info)
                    .push_next(&mut export_info),
                None,
            )
            .map_err(|err| InteropError::Vulkan(err.to_string()))?;

        allocation.memory = memory;
        vulkan_device
            .bind_image_memory(vulkan_image, memory, 0)
            .map_err(|err| InteropError::Vulkan(err.to_string()))?;

        let external_memory_fd_api =
            ash::khr::external_memory_fd::Device::new(&vulkan_instance, &vulkan_device);
        let memory_handle = external_memory_fd_api
            .get_memory_fd(
                &vk::MemoryGetFdInfoKHR::default()
                    .memory(memory)
                    .handle_type(vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD),
            )
            .map_err(|err| InteropError::Vulkan(err.to_string()))?;

        // EXT_memory_object_fd transfers the descriptor only on success.
        let fd = OwnedFd::from_raw_fd(memory_handle);
        super::external_copy::copy(gl, &api, source_fbo, size, true, |object| {
            api.ImportMemoryFdEXT(
                object,
                memory_requirements.size,
                gl::HANDLE_TYPE_OPAQUE_FD_EXT,
                fd.as_raw_fd(),
            );
            super::external_copy::check_memory_import(gl)?;
            let _consumed_by_gl = fd.into_raw_fd();
            Ok(())
        })?;

        let imported = crate::wgpu_compat::create_texture_from_hal::<wgpu_hal::api::Vulkan>(
            &host.device,
            hal_device.texture_from_raw(
                vulkan_image,
                &wgpu_hal::TextureDescriptor {
                    #[cfg(feature = "wgpu-31")]
                    texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
                    label: None,
                    size: wgpu::Extent3d {
                        width: size.width,
                        height: size.height,
                        depth_or_array_layers: 1,
                    },
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    dimension: wgpu::TextureDimension::D2,
                    mip_level_count: 1,
                    sample_count: 1,
                    usage: wgpu::TextureUses::RESOURCE
                        | wgpu::TextureUses::COLOR_TARGET
                        | wgpu::TextureUses::COPY_SRC,
                    view_formats: Vec::new(),
                    memory_flags: wgpu_hal::MemoryFlags::empty(),
                },
                Some(Box::new(move || drop(allocation))),
                wgpu_hal::vulkan::TextureMemory::External,
            ),
            &wgpu::TextureDescriptor {
                #[cfg(feature = "wgpu-31")]
                texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
                label: Some("gl-frame-vulkan-import"),
                size: wgpu::Extent3d {
                    width: size.width,
                    height: size.height,
                    depth_or_array_layers: 1,
                },
                format: wgpu::TextureFormat::Rgba8Unorm,
                dimension: wgpu::TextureDimension::D2,
                mip_level_count: 1,
                sample_count: 1,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            },
            // The imported Vulkan image was created in UNDEFINED layout.
            wgpu::TextureUses::UNINITIALIZED,
            true,
        );

        Ok(imported)
    }
}
