# grafting-servo

Servo-specific offscreen rendering adapter built on [`grafting`](../grafting/).

This crate bridges Servo's rendering context to the host application. It provides two things:

1. **`ServoWgpuRenderingContext`** — an offscreen `RenderingContext` that Servo renders into. Supports CPU readback via `read_full_frame()` (returns an `image::RgbaImage` of the current page).
2. **`ServoWgpuInteropAdapter`** — native GPU import path that imports Servo's GL framebuffer into a host `wgpu::Texture` via the core interop crate.

## Producer

With `servo`, the crate also ships the engine-side producer (`producer`
module): process root lifecycle (`ServoFactory::new`, `pump`, `shutdown`,
`active_views`), one `ServoSurface` per view, and host-neutral input, cursor,
navigation and accessibility vocabularies (`ServoMouseEvent`, `ServoKeyEvent`,
`ServoCursor`, `ServoEvent`, `ServoFrame`). Hosts supply a `ServoProducerConfig`
(profile name and directory, accessibility focus policy, GPU sync diagnostic)
and adapt the types to their own surface contract; inker's `graft-engine` does
this behind its `servo` feature. The crate re-exports `servo` and `grafting`, so
a host never names the Servo revision. Accessibility updates cross the boundary
as AccessKit serde JSON because Servo pins its own AccessKit version.

## Which path to use

- **CPU readback** (`ServoWgpuRenderingContext::read_full_frame()`): Works on all platforms. Simpler to integrate — just display the returned image in your framework's image widget. Adds a GPU→CPU→GPU round-trip per frame.
- **GPU import** (`ServoWgpuInteropAdapter`): Avoids CPU frame readback, but requires compatible native sharing support between Servo's GL producer and the host wgpu backend. Default GL normalization copies the imported surface into a fresh GPU texture with top-left origin. Linux uses Vulkan external memory and Apple uses IOSurface/Metal. On Windows this adapter requires DX12 to match the host's physical GPU and imports ANGLE D3D11 output through a shared NT handle. Graft's lower-level Windows Vulkan importer is a separate route; this adapter constructor refuses a Vulkan host device.

The CPU readback demos ([xilem](../demo-servo-xilem/), [gpui](../demo-servo-gpui/)) use `read_full_frame()`. The [winit demo](../demo-servo-winit/) tries GPU import first and falls back to CPU readback.

## Feature flags

- **`servo`** (optional) — enables the upstream Servo dependency (crates.io `servo` 0.8) and Servo trait implementations. All Servo-embedding demos enable this feature.
- **`no-wgl`** — forwards to `servo/no-wgl` for Windows hosts that use ANGLE EGL.
- **`wgpu-28`**, **`wgpu-29`**, **`wgpu-30`**, **`wgpu-31`**: select the host wgpu type family. Enable exactly one; the default is `wgpu-29`. The 31 feature requires a Graft release newer than 0.6.2; it is a source-checkout feature until then.

Without `servo`, only the surfman-level types are available (useful for testing the adapter layer without pulling in all of Servo).

## Usage

The adapter is unpublished. Use its exact Git revision; the published Graft
core package has a separate distribution status.

The installation below pins the qualified Servo 0.7 supplier source
`7907ff295da2c20c2a791419e6658d1c05350345`. Its eleven Windows typed rows and
DX12/wgpu 30 GPU initial/click/resize gate are recorded in the
[current receipt](../docs/receipts/servo_current_20261007/README.md). This is a
documentation follow-up: runtime source is unchanged, and the native receipt
remains bound to the archived source of that earlier commit.

```toml
[dependencies]
grafting-servo = { git = "https://github.com/merely-made/wgpu-graft", rev = "7907ff295da2c20c2a791419e6658d1c05350345", default-features = false, features = ["wgpu-30", "servo"] }
servo = { git = "https://github.com/servo/servo", rev = "aac43a3f31a259f04a574f5ec4e959c943ad7cc7" }
```

```rust
use servo_wgpu_interop_adapter::ServoWgpuRenderingContext;
use winit::dpi::PhysicalSize;

// Create the rendering context (implements Servo's RenderingContext trait)
let render_ctx = ServoWgpuRenderingContext::new(PhysicalSize::new(1024, 600))?;

// After Servo paints, read the frame as an RGBA image
if let Some(rgba_image) = render_ctx.read_full_frame() {
    // Display in your framework's image widget
}
```

See the demo crates for complete integration examples.

For GPU import, hand `adapter.rendering_context()` to `WebViewBuilder`, then
paint, present through that same importing context, and take its frame:

```rust
webview.paint();
adapter.rendering_context().present();
let imported = adapter.take_imported_texture_result()?;
```

The pinned upstream `WebView::paint()` does not present. The explicit present
call invokes the import hook before swapping GL buffers. A failed import leaves
no frame; a host that requires GPU import must reject that absence. Propagate
a synchronization error and retire the surface before another paint/import.
Existing constructors keep `DiagnosticGpuSync::Existing`; optional completion
controls remain diagnostics. On Windows,
enable upstream Servo's `no-wgl` feature and stage the matching build's ANGLE
DLLs beside the executable. The bounded winit smoke gate exercises this sequence
without accepting its regular CPU fallback.

The current source discards swap-chain preservation after importing the frame.
Pinned Servo clears the entire context and renders with buffer age zero on each
explicit paint. This avoids Surfman's ANGLE preservation blit between default
framebuffer IDs while retaining GL completion. The Windows wgpu 30 donor has
passed GPU initial-pixel, click, and resize checks in the
[current qualification receipt](../docs/receipts/servo_current_20261007/README.md).
Current Turnstone host integration, accessibility, reopened-view reliability,
and full teardown remain separate gates. The
[earlier receipt](../docs/receipts/servo_present_hook_20261006/README.md) preserves
the intermittent default reopened-view failure and synchronization comparisons.

## License

[MPL-2.0](../LICENSE)
