#[cfg(any(target_os = "linux", target_os = "android"))]
pub mod linux;

#[cfg(any(target_os = "linux", target_os = "android", target_os = "windows"))]
mod external_copy;

#[cfg(target_vendor = "apple")]
pub mod metal;

#[cfg(target_os = "windows")]
pub mod windows;

#[cfg(target_os = "windows")]
pub mod dx12;

#[cfg(target_os = "windows")]
pub mod angle_d3d11;

pub mod texture_normalizer;

pub mod producer;
