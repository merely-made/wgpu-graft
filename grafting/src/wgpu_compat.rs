// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! The one seam where the carried wgpu majors disagree on a call signature.
//!
//! wgpu 30 made the texture tracker's initial state an explicit parameter of
//! `Device::create_texture_from_hal`; wgpu 28/29 hardcoded
//! `TextureUses::UNINITIALIZED` internally. wgpu 30 makes the imported
//! resource's state explicit, so each import path supplies the state it has
//! established at the HAL boundary. Routing the version split through here
//! keeps 28/29 behavior intact. On 31, the caller must separately identify
//! whether the image already contains defined pixels; external frames do,
//! newly allocated producer surfaces do not.

/// Native paths must not announce a completed handoff if submission failed.
pub(crate) fn submit(
    queue: &wgpu::Queue,
    buffer: wgpu::CommandBuffer,
) -> Option<wgpu::SubmissionIndex> {
    let submission = queue.submit([buffer]);
    #[cfg(not(feature = "wgpu-31"))]
    let submission = Some(submission);
    submission
}

/// Wrap an already-created HAL texture in a `wgpu::Texture`, identically
/// across the carried wgpu majors.
///
/// # Safety
///
/// Same contract as `wgpu::Device::create_texture_from_hal`: `hal_texture`
/// must come from this device, match `desc`, and have defined pixels if
/// `contents_defined` is true. On wgpu 30+,
/// `initial_state` must match the resource's actual backend state.
pub(crate) unsafe fn create_texture_from_hal<A: wgpu_hal::Api>(
    device: &wgpu::Device,
    hal_texture: A::Texture,
    desc: &wgpu::TextureDescriptor<'_>,
    initial_state: wgpu::TextureUses,
    contents_defined: bool,
) -> wgpu::Texture {
    #[cfg(not(feature = "wgpu-31"))]
    let _ = contents_defined;
    // The tracker layout and first-read initialization are independent.
    #[cfg(feature = "wgpu-31")]
    // SAFETY: this function's contract passes `create_texture_from_hal`'s requirements
    // through to the caller unchanged.
    unsafe {
        device.create_texture_from_hal::<A>(hal_texture, desc, initial_state, contents_defined)
    }
    #[cfg(all(feature = "wgpu-30", not(feature = "wgpu-31")))]
    // SAFETY: this function's contract passes `create_texture_from_hal`'s requirements
    // through to the caller unchanged.
    unsafe {
        device.create_texture_from_hal::<A>(hal_texture, desc, initial_state)
    }
    #[cfg(not(graft_wgpu_30_plus))]
    let _ = initial_state;
    #[cfg(not(graft_wgpu_30_plus))]
    // SAFETY: this function's contract passes `create_texture_from_hal`'s requirements
    // through to the caller unchanged.
    unsafe {
        device.create_texture_from_hal::<A>(hal_texture, desc)
    }
}
