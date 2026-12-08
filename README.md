# wgpu-graft

Put another renderer's GPU frames into your `wgpu` textures. The
[`grafting`](grafting/) crate imports a frame that some other producer drew
(an OpenGL framebuffer, a Vulkan image, a Metal texture or IOSurface, a DX12
shared texture) into a texture on the host's own `wgpu` device, sharing GPU
memory where the platform allows it and copying CPU pixels where it does not.
`grafting::servo` builds a Servo browser view on top of it, and ten demos show
the same embedding in different Rust GUI toolkits.

| Platform | GPU import | CPU fallback |
| --- | --- | --- |
| Windows | DX12 shared texture; ANGLE GL into DX12 | GL pixel readback |
| macOS | Metal texture or IOSurface | GL pixel readback |
| Linux | Vulkan DMA-BUF (single allocation, any plane count) | GL pixel readback |

`grafting` supports `wgpu` 28, 29 (default), 30 and 31; pick the feature that
matches your host. `grafting-frame` holds the `wgpu`-free frame and sync types,
for producers that should not depend on `wgpu`.

```toml
[dependencies]
grafting = "0.6"   # wgpu 29; or default-features = false, features = ["wgpu-30"]
```

```rust,ignore
use grafting::{
    FrameProducer, HostWgpuContext, ImportOptions, TextureImporter, WgpuTextureImporter,
};

let importer = WgpuTextureImporter::new(HostWgpuContext::new(device.clone(), queue.clone()));

// Each frame, from any FrameProducer (the Servo adapter, raw GL, your own):
let frame = producer.acquire_frame()?;
let imported = importer.import_frame(frame, &ImportOptions::default())?;
// imported.texture is a wgpu::Texture on your device, ready to bind.
```

`ImportOptions::transfer` chooses `PreferGpu` (default, falls back to CPU
pixels), `GpuOnly` or `CpuOnly`; the strict modes return an error rather than
switching. [`grafting/README.md`](grafting/README.md) covers each input type.

## Known limits

- GL pixel readback is a slow CPU path, and a GL export that calls `glFinish`
  stalls on the GPU even though it shares GPU storage.
- Linux DMA-BUF frames whose planes live in separate allocations are refused
  with a typed error.
- The Bevy and Iced demos are DX12-only; the other seven Servo demos run on
  Windows, macOS and Linux.
- Hardware checks run on a private fleet (Windows/NVIDIA, Fedora/AMD RADV,
  Apple Silicon and Intel Macs); there is no public CI.

The release-by-release record (receipts, Servo versions, retired lines) is
under [Status and history](#status-and-history).

## Related crates

[`wgpu-scry`](https://github.com/merely-made/wgpu-scry) embeds the system
webview and [`wgpu-weld`](https://github.com/merely-made/wgpu-weld) embeds
CEF; both hand their native frames to `grafting`.
[`wgpu-cue`](https://github.com/merely-made/wgpu-cue) gives all of them one
host-side control and presentation interface.

## Status and history

Rust workspace for grafting an external GPU producer's texture onto
host-owned `wgpu` textures. The framework-agnostic
[`grafting`](grafting/) crate provides the low-level interop (GL FBO /
Vulkan image / Metal IOSurface / DX12 shared texture into wgpu), a Servo
adapter sits on top, and ten demos show the embedding pattern across Rust
GUI frameworks. Derived from the
[Slint Servo embedding example](https://github.com/slint-ui/slint/tree/master/examples/servo).

## Status (2026-12-06)

- [`grafting` 0.6.4](https://crates.io/crates/grafting/0.6.4) supports wgpu
  28, 29 (default), 30 and 31. Select the same major as your host.
- Use `ImportOptions::transfer` to prefer GPU with CPU fallback, require GPU,
  or require CPU. The strict modes return an error if unavailable.
  [Frame transfer](grafting/README.md#choose-how-pixels-reach-the-host) explains which inputs
  can supply CPU pixels; the [Servo adapter](grafting/src/servo/README.md)
  (`grafting::servo`, the `servo` feature, from 0.6.4) uses
  `ServoFactory::new_with_transfer` to make the choice before the page swaps
  its framebuffer.
- GL pixel readback is a slow CPU fallback. A GL export that calls `glFinish`
  waits for the GPU and is also a slow path, even though it transfers GPU storage.
- On Windows, the [ANGLE-to-DX12 path](grafting/README.md#windows-angle-to-dx12)
  rotates three shared textures. A GPU fence protects each slot; the texture
  returned to the host keeps its pixels when that slot is reused or resized.
- Servo demos and the adapter use the crates.io `servo` 0.8.0 release (2026-11-07),
  with Surfman 0.14, gleam 0.15 and glow 0.17 read from its manifests. The
  runtime receipts below predate the bump and describe Servo 0.7.0
  (`aac43a3f31a259f04a574f5ec4e959c943ad7cc7`).
  Current migration checks and runtime acceptance are recorded in the
  [triplet release plan](design_docs/2026-11-01_triplet_release_plan.md).
- Ten demos: nine Servo embeddings (winit, egui, iced, Blitz, Slint,
  Bevy, Xilem, GPUI, Kas) plus a Servo-free GL demo. All nine Servo GUI paths
  use GPU import: GPUI on the bite-gpui fork, Kas through its public custom
  pipe, and Xilem on its git main with a vendored `masonry_winit` that
  realizes Masonry's external layers. Bevy and Iced are DX12-specific; the
  other seven Servo demos run on Linux, macOS, and Windows. All nine were
  checked on screen on Windows on 2026-11-10/11; see `docs/testing.md` for
  the Linux and macOS coverage.
- Consumed by siblings: wgpu-weld and wgpu-scry delegate their native
  Metal/Vulkan import boundaries to `grafting`; producer policy stays local.
- Linux foreign-image consumers construct the unified host device through
  `vulkan_dmabuf::create_dmabuf_host_context`, which enables the complete
  external-memory, DRM-modifier, and foreign-queue extension set.
- The private fleet tested the 0.6.3 archive on Windows (NVIDIA DX12),
  Fedora (AMD RADV), and Metal on Apple Silicon and an Intel Mac. GitHub
  Actions remains off. The former workflows tested the reference Servo
  demo's imported pixels, input and resize; that is separate from the
  Graft native tests for this release.
  RADV also executed RGBA and BGRA DMA-BUF pixel round trips.
  Shared-allocation multi-plane layouts are supported; disjoint plane
  allocations return a specific typed error and close every transferred fd.
- `main` is the one supported repository line. The weekly workflow that
  kept its Servo pin on the newest tagged release line went with the CI
  workflows; Servo now comes from crates.io. The unused `latest-release`
  and `experimental` lines were retired on 2026-08-30; their last reachable
  tips contained no history absent from `main`.

Release plans and active design policy live in `design_docs/`. Older project
context and testing notes still live in `docs/` until a doc-hygiene pass moves
or archives them.

## Use

`grafting` is for anyone importing a native GPU texture into a wgpu host:

```sh
cargo add grafting              # wgpu-29 by default; 28, 30 and 31 are optional
```

The demos are copy-and-adapt references for embedding Servo web content in
a Rust GUI app; start from the one closest to your stack. Demos pin
different wgpu majors, so build them individually, not with `--workspace`:

```sh
cargo test -p grafting
cargo run -p demo-servo-winit -- https://servo.org
# also: -egui, -iced, -blitz, -slint, -bevy, -xilem, -gpui, -kas, demo-raw-gl
```

Windows notes: `scripts/check-servo-demos.ps1` selects desktop LLVM for
bindgen, avoiding ESP-IDF `LIBCLANG_PATH` contamination, and validates MSVC,
the Windows SDK, CMake, NASM, and Git long-path support before compilation. It
checks each root demo in its own Cargo graph; pass `-IncludeIced` for the
adjacent Iced workspace, or `-CargoCommand build` to compile and link the
binaries. The minimum parallelism is `-Jobs 2` because WebRender's shader
optimizer needs a jobserver worker. The former CI also set
`AWS_LC_SYS_NO_ASM=1`, but kept NASM installed for the remaining aws-lc paths.
The demos build the ANGLE DLLs from crates.io and copy them next to the
executable. [Use the same DLLs in your own Windows app](grafting/README.md#ship-angle-with-a-downstream-windows-executable).
Rust is pinned at 1.97.1.
Bounded smoke run: `pwsh -File scripts/smoke-demo.ps1`. It requires a GPU
imported pixel receipt, a page-observed click, and a resized imported frame.

## License

[MPL-2.0](LICENSE). See also [NOTICE](NOTICE).

---

*This README was generated by AI and will be edited by the author upon
release.*

## Local checks

Enable the commit checks with `prek install --allow-missing-config`; run
`prek run --all-files` alongside the existing local gates. Check definitions
live in `.pre-commit-config.yaml`, with source-size exclusions and exceptions
in `line-ceiling.toml`. Shared house style and rollout: `mere/design_docs/mere_docs/implementation_strategy/2026-10-30_house_style_plan.md`.
