// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Linux DMABUF to Vulkan/wgpu import.
//!
//! This module owns the low-level Vulkan work shared by browser producers:
//! explicit DRM-modifier image creation, external-memory import, memory-type
//! selection, shared-fd multi-plane handling, and foreign-queue acquisition.
//! Producer-specific modifier and synchronization policy stays in the caller.

use ash::vk;
use std::ffi::CStr;
use std::os::fd::{AsRawFd, IntoRawFd, OwnedFd, RawFd};

use crate::{HostWgpuContext, InteropError, UnsupportedReason, VulkanExternalImage};

pub(crate) fn required_device_extensions() -> [&'static CStr; 4] {
    [
        ash::ext::external_memory_dma_buf::NAME,
        ash::ext::image_drm_format_modifier::NAME,
        ash::ext::queue_family_foreign::NAME,
        ash::khr::external_memory_fd::NAME,
    ]
}

pub(crate) fn base_dmabuf_device_extensions() -> [&'static CStr; 3] {
    [
        ash::ext::external_memory_dma_buf::NAME,
        ash::ext::image_drm_format_modifier::NAME,
        ash::khr::external_memory_fd::NAME,
    ]
}

/// One plane in an owned DMABUF import.
///
/// `buffer_index` selects an owned descriptor in [`VulkanDmaBufImport`]. More
/// than one plane can refer to the same descriptor without double ownership.
#[derive(Clone, Copy, Debug)]
pub struct VulkanDmaBufPlane {
    pub buffer_index: usize,
    pub offset: u64,
    pub stride: u64,
}

/// Queue-family and layout state at the Vulkan import boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VulkanDmaBufQueueOwnership {
    /// The image was produced outside this Vulkan device. Graft acquires it
    /// from `VK_QUEUE_FAMILY_FOREIGN_EXT` and leaves it shader-readable.
    Foreign,
    /// The image is locally created and still in `VK_IMAGE_LAYOUT_UNDEFINED`.
    /// Its imported DMA-BUF holds producer pixels; this describes the Vulkan
    /// image layout, not a request to initialize or clear the backing buffer.
    /// This preserves the historical [`VulkanExternalImage`] contract.
    LocalUninitialized,
}

/// Complete low-level description of a DMABUF-backed image.
///
/// `drm_modifier` must be an explicit modifier. A producer that reports
/// `DRM_FORMAT_MOD_INVALID` must either negotiate one or deliberately apply a
/// format-specific fallback policy before calling this function.
#[derive(Debug)]
pub struct VulkanDmaBufImport {
    size: dpi::PhysicalSize<u32>,
    format: wgpu::TextureFormat,
    /// Linux DRM fourcc. Known 32-bit RGBA/BGRA values override `format` when
    /// selecting the Vulkan format. Set to `0` to map from `format` alone.
    drm_format: u32,
    drm_modifier: u64,
    buffers: Vec<OwnedFd>,
    planes: Vec<VulkanDmaBufPlane>,
    queue_ownership: VulkanDmaBufQueueOwnership,
}

impl VulkanDmaBufImport {
    /// Construct an owned DMABUF import. Every plane buffer index must refer
    /// to one entry in `buffers`.
    pub fn new(
        size: dpi::PhysicalSize<u32>,
        format: wgpu::TextureFormat,
        drm_format: u32,
        drm_modifier: u64,
        buffers: Vec<OwnedFd>,
        planes: Vec<VulkanDmaBufPlane>,
        queue_ownership: VulkanDmaBufQueueOwnership,
    ) -> Result<Self, InteropError> {
        validate_plane_layout(&buffers, &planes)?;
        Ok(Self {
            size,
            format,
            drm_format,
            drm_modifier,
            buffers,
            planes,
            queue_ownership,
        })
    }

    /// Construct an owned DMABUF import from raw descriptors.
    ///
    /// # Safety
    ///
    /// Each descriptor must be valid and uniquely owned by the caller.
    #[deprecated(note = "adopt the descriptors as `OwnedFd`s (`OwnedFd::from_raw_fd`) and use `new`")]
    pub unsafe fn from_raw_owned_parts(
        size: dpi::PhysicalSize<u32>,
        format: wgpu::TextureFormat,
        drm_format: u32,
        drm_modifier: u64,
        buffers: Vec<RawFd>,
        planes: Vec<VulkanDmaBufPlane>,
        queue_ownership: VulkanDmaBufQueueOwnership,
    ) -> Result<Self, InteropError> {
        use std::os::fd::FromRawFd;

        let buffers = buffers
            .into_iter()
            // SAFETY: this function's contract requires each descriptor to be valid and
            // uniquely owned by the caller, so each becomes one `OwnedFd`.
            .map(|fd| unsafe { OwnedFd::from_raw_fd(fd) })
            .collect();
        Self::new(
            size,
            format,
            drm_format,
            drm_modifier,
            buffers,
            planes,
            queue_ownership,
        )
    }
}

struct PlaneFdGuard(Vec<OwnedFd>);

impl PlaneFdGuard {
    fn new(buffers: Vec<OwnedFd>) -> Self {
        Self(buffers)
    }

    fn raw(&self, index: usize) -> RawFd {
        self.0[index].as_raw_fd()
    }

    fn transfer_to_vulkan(&mut self, index: usize) {
        let _ = self.0.swap_remove(index).into_raw_fd();
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct FdIdentity {
    device: libc::dev_t,
    inode: libc::ino_t,
}

fn fd_identity(fd: RawFd) -> Option<FdIdentity> {
    let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
    // SAFETY: fstat only reads metadata for the live descriptor.
    if unsafe { libc::fstat(fd, stat.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: fstat returned 0, so it fully initialized `stat`.
    let stat = unsafe { stat.assume_init() };
    Some(FdIdentity {
        device: stat.st_dev,
        inode: stat.st_ino,
    })
}

fn planes_share_kernel_object(buffers: &[OwnedFd], planes: &[VulkanDmaBufPlane]) -> bool {
    if planes.len() <= 1 {
        return true;
    }
    let Some(first) = fd_identity(buffers[planes[0].buffer_index].as_raw_fd()) else {
        return false;
    };
    planes[1..]
        .iter()
        .all(|plane| fd_identity(buffers[plane.buffer_index].as_raw_fd()) == Some(first))
}

fn validate_plane_layout(
    buffers: &[OwnedFd],
    planes: &[VulkanDmaBufPlane],
) -> Result<(), InteropError> {
    if planes.is_empty() {
        return Err(InteropError::InvalidFrame("DMABUF has no planes"));
    }
    if buffers.is_empty() {
        return Err(InteropError::InvalidFrame(
            "DMABUF has no descriptor buffers",
        ));
    }
    if planes
        .iter()
        .any(|plane| plane.buffer_index >= buffers.len())
    {
        return Err(InteropError::InvalidFrame(
            "DMABUF plane buffer index is out of range",
        ));
    }
    if !planes_share_kernel_object(buffers, planes) {
        return Err(InteropError::Unsupported(
            UnsupportedReason::VulkanDisjointDmabufNotSupported,
        ));
    }
    Ok(())
}

fn map_format(format: wgpu::TextureFormat) -> Result<vk::Format, InteropError> {
    match format {
        wgpu::TextureFormat::Rgba8Unorm => Ok(vk::Format::R8G8B8A8_UNORM),
        wgpu::TextureFormat::Rgba8UnormSrgb => Ok(vk::Format::R8G8B8A8_SRGB),
        wgpu::TextureFormat::Bgra8Unorm => Ok(vk::Format::B8G8R8A8_UNORM),
        wgpu::TextureFormat::Bgra8UnormSrgb => Ok(vk::Format::B8G8R8A8_SRGB),
        other => Err(InteropError::Vulkan(format!(
            "DMABUF import does not support wgpu format {other:?}"
        ))),
    }
}

fn map_drm_format(
    drm_format: u32,
    fallback: wgpu::TextureFormat,
) -> Result<vk::Format, InteropError> {
    // linux/drm_fourcc.h, little-endian byte order.
    const DRM_FORMAT_ARGB8888: u32 = 0x3432_5241; // AR24, BGRA bytes
    const DRM_FORMAT_ABGR8888: u32 = 0x3432_4241; // AB24, RGBA bytes
    const DRM_FORMAT_XRGB8888: u32 = 0x3432_5258; // XR24
    const DRM_FORMAT_XBGR8888: u32 = 0x3432_4258; // XB24

    let srgb = fallback != fallback.remove_srgb_suffix();
    match drm_format {
        DRM_FORMAT_ARGB8888 | DRM_FORMAT_XRGB8888 => Ok(if srgb {
            vk::Format::B8G8R8A8_SRGB
        } else {
            vk::Format::B8G8R8A8_UNORM
        }),
        DRM_FORMAT_ABGR8888 | DRM_FORMAT_XBGR8888 => Ok(if srgb {
            vk::Format::R8G8B8A8_SRGB
        } else {
            vk::Format::R8G8B8A8_UNORM
        }),
        0 => map_format(fallback),
        other => Err(InteropError::Vulkan(format!(
            "DMABUF import does not support DRM fourcc {other:#010x}"
        ))),
    }
}

/// Import an owned DMABUF as a texture on `host`'s Vulkan device.
///
/// Shared-fd multi-plane layouts are supported. Every plane must refer to the
/// same kernel DMABUF; disjoint per-plane allocations require Vulkan disjoint
/// binding and are rejected. Foreign acquisition is recorded through a wgpu-owned
/// command encoder and submitted on its queue, without a CPU completion wait.
pub fn import_dmabuf(
    frame: VulkanDmaBufImport,
    host: &HostWgpuContext,
) -> Result<wgpu::Texture, InteropError> {
    import_inner(
        frame,
        host,
        #[cfg(graft_wgpu_30_plus)]
        None,
    )
}

#[cfg(graft_wgpu_30_plus)]
pub(crate) fn import_tracked(
    frame: VulkanDmaBufImport,
    host: &HostWgpuContext,
    tracking: &mut super::vulkan_surface::ImportTracking,
) -> Result<wgpu::Texture, InteropError> {
    import_inner(frame, host, Some(tracking))
}

fn import_inner(
    frame: VulkanDmaBufImport,
    host: &HostWgpuContext,
    #[cfg(graft_wgpu_30_plus)] tracking: Option<&mut super::vulkan_surface::ImportTracking>,
) -> Result<wgpu::Texture, InteropError> {
    let mut plane_fds = PlaneFdGuard::new(frame.buffers);

    if host.backend != crate::InteropBackend::Vulkan {
        return Err(InteropError::BackendMismatch {
            expected: "Vulkan",
            actual: "non-Vulkan",
        });
    }
    if !host.dmabuf_support {
        return Err(InteropError::Unsupported(
            UnsupportedReason::VulkanDmabufExtensionNotEnabled,
        ));
    }
    if frame.queue_ownership == VulkanDmaBufQueueOwnership::Foreign
        && !host_has_foreign_queue_support(host)
    {
        return Err(InteropError::Unsupported(
            UnsupportedReason::VulkanForeignQueueExtensionNotEnabled,
        ));
    }
    if frame.size.width == 0 || frame.size.height == 0 {
        return Err(InteropError::InvalidFrame("DMABUF dimensions are zero"));
    }
    validate_plane_layout(&plane_fds.0, &frame.planes)?;

    #[cfg(not(graft_wgpu_30_plus))]
    if frame.queue_ownership == VulkanDmaBufQueueOwnership::Foreign {
        return Err(InteropError::Vulkan(
            "foreign-queue DMABUF import requires wgpu 30 so the established \
             RESOURCE state can be registered at the HAL boundary"
                .into(),
        ));
    }

    let vk_format = map_drm_format(frame.drm_format, frame.format)?;
    let width = frame.size.width;
    let height = frame.size.height;

    let mut acquisition = None;
    // SAFETY: the HAL device is used for this import only; the image and memory are
    // bound to the imported fds, then handed to wgpu with a drop callback that
    // destroys them (or the tracked storage) exactly once, and every early
    // return above that hand-off destroys what it created.
    let texture = unsafe {
        let hal_device = host.device.as_hal::<wgpu::wgc::api::Vulkan>().ok_or(
            InteropError::BackendMismatch {
                expected: "Vulkan",
                actual: "non-Vulkan",
            },
        )?;
        let vk_device = hal_device.raw_device().clone();
        let vk_instance = hal_device.shared_instance().raw_instance().clone();
        let physical_device = hal_device.raw_physical_device();

        let plane_layouts: Vec<vk::SubresourceLayout> = frame
            .planes
            .iter()
            .map(|plane| vk::SubresourceLayout {
                offset: plane.offset,
                size: 0,
                row_pitch: plane.stride,
                array_pitch: 0,
                depth_pitch: 0,
            })
            .collect();
        let mut drm_modifier_info = vk::ImageDrmFormatModifierExplicitCreateInfoEXT::default()
            .drm_format_modifier(frame.drm_modifier)
            .plane_layouts(&plane_layouts);
        let mut external_memory_info = vk::ExternalMemoryImageCreateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
        let image_create_info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(vk_format)
            .extent(vk::Extent3D {
                width,
                height,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
            .usage({
                let usage = vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_SRC;
                #[cfg(graft_wgpu_30_plus)]
                {
                    if tracking.is_some() {
                        usage | vk::ImageUsageFlags::TRANSFER_DST
                    } else {
                        usage
                    }
                }
                #[cfg(not(graft_wgpu_30_plus))]
                {
                    usage
                }
            })
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .push_next(&mut external_memory_info)
            .push_next(&mut drm_modifier_info);

        let vulkan_image = vk_device
            .create_image(&image_create_info, None)
            .map_err(|err| InteropError::Vulkan(format!("vkCreateImage (DMABUF): {err}")))?;

        let memory = match allocate_and_bind_dmabuf_memory(
            &vk_device,
            &vk_instance,
            physical_device,
            vulkan_image,
            plane_fds.raw(frame.planes[0].buffer_index),
            frame.planes[0].buffer_index,
            &mut plane_fds,
        ) {
            Ok(memory) => memory,
            Err(err) => {
                vk_device.destroy_image(vulkan_image, None);
                return Err(err);
            },
        };

        let initial_state = match frame.queue_ownership {
            VulkanDmaBufQueueOwnership::Foreign => {
                acquisition = Some((vk_device.clone(), hal_device.queue_family_index()));
                wgpu::TextureUses::RESOURCE
            },
            VulkanDmaBufQueueOwnership::LocalUninitialized => wgpu::TextureUses::UNINITIALIZED,
        };

        let hal_descriptor = wgpu_hal::TextureDescriptor {
            #[cfg(feature = "wgpu-31")]
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
            label: Some("grafting-dmabuf-import"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: frame.format,
            usage: wgpu::TextureUses::RESOURCE | wgpu::TextureUses::COPY_SRC,
            memory_flags: wgpu_hal::MemoryFlags::empty(),
            view_formats: Vec::new(),
        };
        let vk_device_for_drop = vk_device.clone();
        #[cfg(graft_wgpu_30_plus)]
        let drop_callback: wgpu_hal::DropCallback = if let Some(tracking) = tracking {
            let storage =
                super::vulkan_surface::Storage::new(host, vk_device.clone(), vulkan_image, memory);
            let callback_storage = storage.clone();
            let dropped = tracking.dropped.clone();
            tracking.storage = Some(storage);
            Box::new(move || {
                dropped.store(true, std::sync::atomic::Ordering::Release);
                drop(callback_storage);
            })
        } else {
            Box::new(move || {
                vk_device_for_drop.destroy_image(vulkan_image, None);
                vk_device_for_drop.free_memory(memory, None);
            })
        };
        #[cfg(not(graft_wgpu_30_plus))]
        let drop_callback: wgpu_hal::DropCallback = Box::new(move || {
            vk_device_for_drop.destroy_image(vulkan_image, None);
            vk_device_for_drop.free_memory(memory, None);
        });
        let hal_texture = hal_device.texture_from_raw(
            vulkan_image,
            &hal_descriptor,
            Some(drop_callback),
            wgpu_hal::vulkan::TextureMemory::External,
        );

        crate::wgpu_compat::create_texture_from_hal::<wgpu_hal::api::Vulkan>(
            &host.device,
            hal_texture,
            &wgpu::TextureDescriptor {
                #[cfg(feature = "wgpu-31")]
                texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2),
                label: Some("grafting-dmabuf-import"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                format: frame.format,
                dimension: wgpu::TextureDimension::D2,
                mip_level_count: 1,
                sample_count: 1,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            },
            initial_state,
            true,
        )
    };
    if let Some((device, queue_family)) = acquisition {
        let mut encoder = host
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("grafting foreign image acquisition"),
            });
        // SAFETY: the HAL texture is only borrowed to read its raw VkImage, which the wgpu
        // texture keeps alive until the acquisition below is submitted.
        record_foreign_acquire(&device, &mut encoder, queue_family, unsafe {
            texture
                .as_hal::<wgpu::wgc::api::Vulkan>()
                .ok_or(InteropError::InvalidFrame(
                    "imported texture lost its Vulkan backend",
                ))?
                .raw_handle()
        })?;
        // Raw and wgpu encoding cannot be mixed in one encoder. The raw
        // command buffer is tracked/retired by wgpu; retain its image until
        // that submission completes, then allow normal texture retirement.
        let keep_alive = texture.clone();
        crate::wgpu_compat::submit(&host.queue, encoder.finish())
            .ok_or(InteropError::InvalidFrame("Vulkan acquire was not submitted"))?;
        host.queue.on_submitted_work_done(move || drop(keep_alive));
    }
    Ok(texture)
}

fn host_has_foreign_queue_support(host: &HostWgpuContext) -> bool {
    // SAFETY: `as_hal` is only borrowed to read the enabled extension list.
    unsafe {
        host.device
            .as_hal::<wgpu::wgc::api::Vulkan>()
            .is_some_and(|device| {
                device
                    .enabled_device_extensions()
                    .contains(&ash::ext::queue_family_foreign::NAME)
            })
    }
}

unsafe fn allocate_and_bind_dmabuf_memory(
    vk_device: &ash::Device,
    vk_instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
    vulkan_image: vk::Image,
    dmabuf_fd: RawFd,
    dmabuf_buffer_index: usize,
    plane_fds: &mut PlaneFdGuard,
) -> Result<vk::DeviceMemory, InteropError> {
    // SAFETY: `vulkan_image` is a live image created on `vk_device` by the caller.
    let memory_requirements = unsafe { vk_device.get_image_memory_requirements(vulkan_image) };
    let external_memory_fd_api = ash::khr::external_memory_fd::Device::new(vk_instance, vk_device);
    let mut fd_properties = vk::MemoryFdPropertiesKHR::default();
    // SAFETY: `dmabuf_fd` is still owned by `plane_fds` and open for this query, and
    // `fd_properties` is a live local.
    unsafe {
        external_memory_fd_api
            .get_memory_fd_properties(
                vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT,
                dmabuf_fd,
                &mut fd_properties,
            )
            .map_err(|err| InteropError::Vulkan(format!("vkGetMemoryFdPropertiesKHR: {err}")))?;
    }

    let allowed_memory_type_bits =
        memory_requirements.memory_type_bits & fd_properties.memory_type_bits;
    let memory_properties =
        // SAFETY: `physical_device` is the live device the HAL device was opened from.
        unsafe { vk_instance.get_physical_device_memory_properties(physical_device) };
    let memory_type_index = memory_properties.memory_types
        [..memory_properties.memory_type_count as usize]
        .iter()
        .enumerate()
        .position(|(index, _)| allowed_memory_type_bits & (1 << index) != 0)
        .ok_or_else(|| {
            InteropError::Vulkan("image and imported DMABUF have no compatible memory type".into())
        })? as u32;

    let mut import_memory_info = vk::ImportMemoryFdInfoKHR::default()
        .handle_type(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT)
        .fd(dmabuf_fd);
    let mut dedicated_allocate_info =
        vk::MemoryDedicatedAllocateInfo::default().image(vulkan_image);
    // SAFETY: the allocation info chain points at locals that outlive the call, the
    // memory type was filtered to the image and fd's shared bits, and
    // `dmabuf_fd` is open; on success Vulkan takes the fd.
    let memory = unsafe {
        vk_device
            .allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(memory_requirements.size)
                    .memory_type_index(memory_type_index)
                    .push_next(&mut import_memory_info)
                    .push_next(&mut dedicated_allocate_info),
                None,
            )
            .map_err(|err| InteropError::Vulkan(format!("vkAllocateMemory (DMABUF): {err}")))?
    };

    // A successful VkImportMemoryFdKHR allocation transfers ownership of fd.
    plane_fds.transfer_to_vulkan(dmabuf_buffer_index);
    // SAFETY: `memory` was just allocated for this dedicated image and nothing else is
    // bound to it yet.
    if let Err(err) = unsafe { vk_device.bind_image_memory(vulkan_image, memory, 0) } {
        // SAFETY: binding failed, so `memory` is unused and freed exactly once here.
        unsafe { vk_device.free_memory(memory, None) };
        return Err(InteropError::Vulkan(format!(
            "vkBindImageMemory (DMABUF): {err}"
        )));
    }
    Ok(memory)
}

fn record_foreign_acquire(
    device: &ash::Device,
    encoder: &mut wgpu::CommandEncoder,
    queue_family: u32,
    image: vk::Image,
) -> Result<(), InteropError> {
    // SAFETY: wgpu begins/ends/owns the command buffer. We only record this
    // image's foreign acquisition. Its image is retained through completion.
    // The frame is an immutable producer-complete snapshot, still owned here.
    unsafe {
        encoder.as_hal_mut::<wgpu::wgc::api::Vulkan, _, _>(|hal| {
            let hal = hal.ok_or(InteropError::BackendMismatch {
                expected: "Vulkan",
                actual: "non-Vulkan encoder",
            })?;
            // Ownership transfers use matching GENERAL->GENERAL layouts on
            // both Vulkan peers. Register the shader layout in a local barrier.
            let barrier = vk::ImageMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::empty())
                .dst_access_mask(vk::AccessFlags::SHADER_READ | vk::AccessFlags::TRANSFER_READ)
                .old_layout(vk::ImageLayout::GENERAL)
                .new_layout(vk::ImageLayout::GENERAL)
                .src_queue_family_index(vk::QUEUE_FAMILY_FOREIGN_EXT)
                .dst_queue_family_index(queue_family)
                .image(image)
                .subresource_range(vk::ImageSubresourceRange {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    base_mip_level: 0,
                    level_count: 1,
                    base_array_layer: 0,
                    layer_count: 1,
                });
            device.cmd_pipeline_barrier(
                hal.raw_handle(),
                vk::PipelineStageFlags::TOP_OF_PIPE,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[barrier],
            );
            let prepare = vk::ImageMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::empty())
                .dst_access_mask(vk::AccessFlags::SHADER_READ | vk::AccessFlags::TRANSFER_READ)
                .old_layout(vk::ImageLayout::GENERAL)
                .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(image)
                .subresource_range(vk::ImageSubresourceRange {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    base_mip_level: 0,
                    level_count: 1,
                    base_array_layer: 0,
                    layer_count: 1,
                });
            device.cmd_pipeline_barrier(
                hal.raw_handle(),
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[prepare],
            );
            Ok(())
        })
    }
}

pub(crate) fn import_vulkan_external_image(
    frame: VulkanExternalImage,
    host: &HostWgpuContext,
) -> Result<wgpu::Texture, InteropError> {
    let metadata = frame.metadata();
    import_dmabuf(
        VulkanDmaBufImport::new(
            metadata.size,
            metadata.format,
            0,
            frame.drm_modifier,
            vec![frame.dmabuf_fd],
            vec![VulkanDmaBufPlane {
                buffer_index: 0,
                offset: frame.dmabuf_offset,
                stride: frame.dmabuf_stride,
            }],
            VulkanDmaBufQueueOwnership::LocalUninitialized,
        )?,
        host,
    )
}

/// Construct a [`HostWgpuContext`] with the Vulkan extensions required for
/// [`import_dmabuf`].
pub fn create_dmabuf_host_context(
    adapter: &wgpu::Adapter,
    desc: &wgpu::DeviceDescriptor<'_>,
) -> Result<HostWgpuContext, InteropError> {
    use wgpu_hal::vulkan::CreateDeviceCallbackArgs;

    // SAFETY: the HAL adapter is borrowed only to open a device and is dropped before
    // `create_device_from_hal`.
    let hal_adapter = unsafe {
        adapter
            .as_hal::<wgpu::wgc::api::Vulkan>()
            .ok_or(InteropError::BackendMismatch {
                expected: "Vulkan",
                actual: "non-Vulkan",
            })?
    };
    let capabilities = hal_adapter.physical_device_capabilities();
    let missing: Vec<_> = required_device_extensions()
        .into_iter()
        .filter(|extension| !capabilities.supports_extension(extension))
        .map(|extension| extension.to_string_lossy().into_owned())
        .collect();
    if !missing.is_empty() {
        return Err(InteropError::Vulkan(format!(
            "physical device does not advertise required DMABUF extensions: {missing:?}"
        )));
    }

    let callback = Box::new(|args: CreateDeviceCallbackArgs<'_, '_, '_>| {
        for extension in required_device_extensions() {
            if !args.extensions.contains(&extension) {
                args.extensions.push(extension);
            }
        }
    });

    #[cfg(any(feature = "wgpu-29", graft_wgpu_30_plus))]
    // SAFETY: the requested features and limits come from the caller's descriptor; the
    // callback only appends extensions this module needs.
    let open = unsafe {
        hal_adapter
            .open_with_callback(
                desc.required_features,
                &desc.required_limits,
                &desc.memory_hints,
                Some(callback),
            )
            .map_err(|err| InteropError::Vulkan(format!("open_with_callback: {err}")))?
    };
    #[cfg(not(any(feature = "wgpu-29", graft_wgpu_30_plus)))]
    // SAFETY: the requested features come from the caller's descriptor; the callback
    // only appends extensions this module needs.
    let open = unsafe {
        hal_adapter
            .open_with_callback(desc.required_features, &desc.memory_hints, Some(callback))
            .map_err(|err| InteropError::Vulkan(format!("open_with_callback: {err}")))?
    };
    drop(hal_adapter);

    // SAFETY: `open` was just created from this adapter's HAL and is handed to wgpu once.
    let (device, queue) = unsafe {
        adapter
            .create_device_from_hal::<wgpu::wgc::api::Vulkan>(open, desc)
            .map_err(|err| InteropError::Vulkan(format!("create_device_from_hal: {err}")))?
    };
    Ok(HostWgpuContext::new(device, queue))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::{AsRawFd, FromRawFd};

    #[test]
    fn drm_channels_preserve_the_declared_transfer_function() {
        assert_eq!(
            map_drm_format(
                u32::from_le_bytes(*b"AB24"),
                wgpu::TextureFormat::Rgba8UnormSrgb
            )
            .unwrap(),
            vk::Format::R8G8B8A8_SRGB
        );
        assert_eq!(
            map_drm_format(
                u32::from_le_bytes(*b"AR24"),
                wgpu::TextureFormat::Bgra8UnormSrgb
            )
            .unwrap(),
            vk::Format::B8G8R8A8_SRGB
        );
    }

    // File-descriptor numbers are process-wide and may be reused immediately
    // after close. Keep these tests from opening pipes underneath one another
    // while another test is asserting that its old descriptor number is gone.
    static FD_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn lock_fd_table() -> std::sync::MutexGuard<'static, ()> {
        FD_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn plane(buffer_index: usize) -> VulkanDmaBufPlane {
        VulkanDmaBufPlane {
            buffer_index,
            offset: 0,
            stride: 0,
        }
    }

    fn open_pipe_read_fd() -> OwnedFd {
        let mut fds = [0; 2];
        // SAFETY: `fds` is a live two-element array, as pipe(2) requires.
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
        // SAFETY: `fds[1]` is the write end just created and owned only by this function.
        unsafe { libc::close(fds[1]) };
        // SAFETY: `fds[0]` is the read end just created and owned only by this function.
        unsafe { OwnedFd::from_raw_fd(fds[0]) }
    }

    #[test]
    fn duplicated_plane_fds_are_one_kernel_object() {
        let _fd_lock = lock_fd_table();
        let first = open_pipe_read_fd();
        // SAFETY: `first` is a live owned fd; dup returns a new descriptor this test owns.
        let second = unsafe { libc::dup(first.as_raw_fd()) };
        assert!(second >= 0);
        // SAFETY: `second` is the fresh descriptor from dup, checked non-negative.
        let second = unsafe { OwnedFd::from_raw_fd(second) };
        let buffers = vec![first, second];
        assert!(planes_share_kernel_object(&buffers, &[plane(0), plane(1)]));
    }

    #[test]
    fn repeated_descriptor_is_closed_once() {
        let _fd_lock = lock_fd_table();
        let fd = open_pipe_read_fd();
        let raw = fd.as_raw_fd();
        let guard = PlaneFdGuard::new(vec![fd]);
        assert!(planes_share_kernel_object(&guard.0, &[plane(0), plane(0)]));
        drop(guard);
        // SAFETY: F_GETFD only queries the descriptor table entry and touches no memory.
        assert_eq!(unsafe { libc::fcntl(raw, libc::F_GETFD) }, -1);
    }

    #[test]
    fn independent_plane_fds_are_disjoint() {
        let _fd_lock = lock_fd_table();
        let first = open_pipe_read_fd();
        let second = open_pipe_read_fd();
        let buffers = vec![first, second];
        assert!(!planes_share_kernel_object(&buffers, &[plane(0), plane(1)]));
    }

    #[test]
    fn disjoint_plane_layout_has_a_specific_error_and_closes_every_fd() {
        let _fd_lock = lock_fd_table();
        let first = open_pipe_read_fd();
        let second = open_pipe_read_fd();
        let first_raw = first.as_raw_fd();
        let second_raw = second.as_raw_fd();
        let buffers = vec![first, second];
        let planes = vec![plane(0), plane(1)];

        assert!(matches!(
            VulkanDmaBufImport::new(
                dpi::PhysicalSize::new(1, 1),
                wgpu::TextureFormat::Rgba8Unorm,
                0,
                0,
                buffers,
                planes,
                VulkanDmaBufQueueOwnership::LocalUninitialized,
            ),
            Err(InteropError::Unsupported(
                UnsupportedReason::VulkanDisjointDmabufNotSupported
            ))
        ));

        // SAFETY: F_GETFD only queries the descriptor table entry and touches no memory.
        assert_eq!(unsafe { libc::fcntl(first_raw, libc::F_GETFD) }, -1);
        // SAFETY: F_GETFD only queries the descriptor table entry and touches no memory.
        assert_eq!(unsafe { libc::fcntl(second_raw, libc::F_GETFD) }, -1);
    }

    #[test]
    fn invalid_plane_fd_is_conservatively_disjoint() {
        let _fd_lock = lock_fd_table();
        let first = open_pipe_read_fd();
        let buffers = vec![first];
        assert!(matches!(
            validate_plane_layout(&buffers, &[plane(0), plane(1)]),
            Err(InteropError::InvalidFrame(
                "DMABUF plane buffer index is out of range"
            ))
        ));
    }
}
