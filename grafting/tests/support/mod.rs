// SPDX-License-Identifier: MPL-2.0
use grafting::{HostWgpuContext, wgpu};
use std::time::{Duration, Instant};
pub fn wait(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !ready() {
        assert!(Instant::now() < deadline, "native surface deadline");
        std::thread::sleep(Duration::from_millis(1));
    }
}
pub fn read(host: &HostWgpuContext, texture: &wgpu::Texture) -> Vec<u8> {
    let stride = 256;
    let buffer = host.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("native qualification readback"),
        size: stride * 16,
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
                bytes_per_row: Some(stride as u32),
                rows_per_image: Some(16),
            },
        },
        texture.size(),
    );
    host.queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    wait(|| {
        host.device.poll(wgpu::PollType::Poll).unwrap();
        match rx.try_recv() {
            Ok(r) => {
                r.unwrap();
                true
            },
            Err(std::sync::mpsc::TryRecvError::Empty) => false,
            Err(e) => panic!("{e}"),
        }
    });
    let mapped = buffer.slice(..).get_mapped_range().unwrap();
    let bytes = mapped
        .chunks(stride as usize)
        .flat_map(|row| row[..64].to_vec())
        .collect();
    drop(mapped);
    buffer.unmap();
    bytes
}
