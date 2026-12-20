pub(crate) fn submit(
    queue: &wgpu::Queue,
    buffer: wgpu::CommandBuffer,
) -> Option<wgpu::SubmissionIndex> {
    let submission = queue.submit([buffer]);
    #[cfg(not(feature = "wgpu-31"))]
    let submission = Some(submission);
    submission
}

pub(crate) unsafe fn create_texture_from_hal<A: wgpu_hal::Api>(
    device: &wgpu::Device,
    hal_texture: A::Texture,
    desc: &wgpu::TextureDescriptor<'_>,
    initial_state: wgpu::TextureUses,
    contents_defined: bool,
) -> wgpu::Texture {
    #[cfg(not(feature = "wgpu-31"))]
    let _ = contents_defined;
    #[cfg(feature = "wgpu-31")]
    unsafe {
        device.create_texture_from_hal::<A>(hal_texture, desc, initial_state, contents_defined)
    }
    #[cfg(all(feature = "wgpu-30", not(feature = "wgpu-31")))]
    unsafe {
        device.create_texture_from_hal::<A>(hal_texture, desc, initial_state)
    }
    #[cfg(not(graft_wgpu_30_plus))]
    let _ = initial_state;
    #[cfg(not(graft_wgpu_30_plus))]
    unsafe {
        device.create_texture_from_hal::<A>(hal_texture, desc)
    }
}
