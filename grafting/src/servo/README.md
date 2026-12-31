# grafting::servo

Servo offscreen rendering adapter, built into [`grafting`](../../README.md) behind the
`servo-adapter` and `servo` features. It was the separate `grafting-servo` crate
before grafting 0.6.4; that crate remains in the repository as a re-export.

This module bridges Servo's rendering context to the host application. It provides two things:

1. **`ServoWgpuRenderingContext`** — an offscreen `RenderingContext` that Servo renders into. Supports CPU readback via `read_full_frame()` (returns an `image::RgbaImage` of the current page).
2. **`ServoWgpuInteropAdapter`** — native GPU import path that imports Servo's GL framebuffer into a host `wgpu::Texture` via the core interop crate.

## Producer

With `servo`, the module also ships the engine-side producer (`producer`
module): process root lifecycle (`ServoFactory::new`, `pump`, `shutdown`,
`active_views`), one `ServoSurface` per view, and host-neutral input, cursor,
navigation and accessibility vocabularies (`ServoMouseEvent`, `ServoKeyEvent`,
`ServoCursor`, `ServoEvent`, `ServoFrame`). Hosts supply a `ServoProducerConfig`
(profile name and directory, accessibility focus policy, GPU sync diagnostic)
and adapt the types to their own surface contract; inker's `graft-engine` does
this behind its `servo` feature. The module re-exports `servo`, so a host never
names the Servo revision. Accessibility updates cross the boundary
as AccessKit serde JSON because Servo pins its own AccessKit version.

For a host-admitted, payload-free Click, pass the original document
`TreeId` and `NodeId` to `ServoSurface::send_accessibility_click`. The host
checks the published node and action. The surface checks the document
against the visible view's current graft before using the process-wide
Servo dispatcher. The viewport's wrapper tree is not a document. A
successful send means queued, not proof that a page handled the click.

### Input and visibility

On `main`, call `ServoSurface::set_scale_factor` with the display's pixels
per logical pixel when creating or moving a view. Keep viewport size and
pointer coordinates in physical pixels. Page zoom remains independent.
Use `set_visible(false)` for a hidden view and `set_visible(true)` to
request a repaint on return. Continue pumping Servo for background events.

Pass wheel deltas and the current `ServoModifiers` to
`send_mouse_with_modifiers`. Servo 0.9 turns a vertical Shift-wheel gesture
into horizontal scrolling. It leaves an already horizontal delta alone.
It does not implement Ctrl-wheel zoom in this constructor or accept modifiers
on mouse buttons. `send_mouse` still sends unmodified input.

Send committed OS text once via `ime_commit_text`, without also sending it
as keystrokes. The producer does not expose inline composition or selection.

### Requests

A host can judge every request before it leaves:

```rust,ignore
let filter = RequestFilter::new(|request| {
    // request.url, .method, .kind, .page (the page shown) and .asker
    if on_a_list(request) { RequestDecision::Block } else { RequestDecision::Allow }
});
factory.set_request_filter(Some(filter.clone()))?; // every view, and what no view asks for
surface.set_request_filter(Some(filter)); // this view, instead of the factory's
```

Both can be exchanged at any time. A view's own filter is in time for its first
page when it is set before the next `pump`. A filter is asked about pages,
frames, everything they load, web sockets, and what dedicated and shared workers
fetch. It runs on the UI thread while Servo is pumped, so it must be quick.

- A blocked page leaves the one before it in place and reports no event. The
  first page of a view becomes an empty page instead, because Servo drops every
  later load of a view that never had one. A blocked frame is an empty page too:
  Servo never finishes a page with a frame that was answered with 204.
- `Redirect(address)` works for pages. Servo gets an empty answer with a
  `Refresh` header, and the view's events leave that step out. Any other request
  goes ahead unchanged.
- Servo tells the first address of a request only, so where a server's redirect
  leads is not asked. `AddressChanged` names a page's final address.
- Beacons belong to no view, and neither does a shared worker once the view that
  started it is gone. Their requests reach the factory's filter only. They have
  no `page`; `asker` names theirs.

### Ending the process

`shutdown` never returns while a shared worker lives, with or without a request
filter: Servo 0.9 waits for the worker's script engine, and leaving the page
does not end the worker. `process::exit` on the UI thread gets stuck the same
way on Linux, because it drops the same process root.

### Device replacement

Keep `factory.recovery_handle()` on the UI thread before releasing the
factory. On device loss, retire the views and their cached frames. Call
`handle.rebind(device, queue)` with the replacement pair instead of
calling `shutdown` or constructing Servo twice. This reuses the process
profile, wake callback and requested transfer policy. The new factory has
zero views. Open a page only on explicit reload. Save the new factory's
handle for the next loss: successful rebinding retires all older factories
and tokens. Failed attempts do not consume the handle.

## Choose how frames reach the host

`ServoFactory::new_with_transfer(config, device, queue, wake, policy)` accepts
`grafting::FrameTransfer::{PreferGpu, GpuOnly, CpuOnly}`. The default prefers
GPU sharing and permits a producer-side CPU copy. A strict choice reports an
error instead of switching paths. `ServoSurface::last_transfer_path()` reports
how the last delivered frame crossed into the host. After a CPU copy the host
still gets a texture it can display.

Use `acquire_host_frame()` for a displayable texture on every platform.
The lower-level `acquire_frame()` can instead return a completed Linux DMA-BUF.
With the host-texture entry point, a failed Vulkan import in prefer-GPU mode
reads the same producer snapshot; it does not wait for another page repaint.

For direct embedding use `ServoWgpuInteropAdapter::new_with_options` and set
`ImportOptions::transfer`. The hook captures the framebuffer before Servo
swaps buffers. GPU sharing needs compatible native devices: Windows matches
the ANGLE and DX12 adapters, macOS uses Metal, and Linux can hand a provisioned
Vulkan host a completed DMA-BUF. CPU-only does not require that pairing.
Call `ServoWgpuRenderingContext::read_full_frame()` if you want an image in
CPU memory rather than a host texture.

## Feature flags

- **`servo-adapter`**: this module without Servo (the surfman rendering context and GL import). Implies grafting's `surfman`.
- **`servo`**: adds the upstream Servo dependency (crates.io `servo` 0.9), the Servo trait implementations and the producer. All Servo-embedding demos enable it. Servo pins ICU 2.1.
- **`servo-no-wgl`**: forwards to `servo/no-wgl` for Windows hosts that use ANGLE EGL.
- The host wgpu row is grafting's own `wgpu-28` / `wgpu-29` / `wgpu-30` / `wgpu-31` feature.

Without `servo`, only the surfman-level types are available (useful for testing the adapter layer without pulling in all of Servo).

## Usage

The Servo bridge first shipped in grafting 0.6.4 with Servo 0.8.0; grafting
0.7.0 moves it to Servo 0.9 and adds the input methods above. The [previous Windows run](https://github.com/merely-made/wgpu-graft/blob/4c1631fb397366194e04f56ba86c5575ae71d988/docs/receipts/servo_current_20261007/README.md)
used Servo 0.7 and does not qualify the current source.

```toml
[dependencies]
grafting = { version = "0.7.0", default-features = false, features = ["wgpu-30", "servo"] }
```

```rust,ignore
use grafting::servo::ServoWgpuRenderingContext;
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

```rust,ignore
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
[current qualification receipt](https://github.com/merely-made/wgpu-graft/blob/4c1631fb397366194e04f56ba86c5575ae71d988/docs/receipts/servo_current_20261007/README.md).
Current Turnstone host integration, accessibility, reopened-view reliability,
and full teardown remain separate gates. The
[earlier receipt](https://github.com/merely-made/wgpu-graft/blob/4c1631fb397366194e04f56ba86c5575ae71d988/docs/receipts/servo_present_hook_20261006/README.md) preserves
the intermittent default reopened-view failure and synchronization comparisons.

## License

[MPL-2.0](../../../LICENSE)
