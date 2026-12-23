# wgpu-graft

Experimental workspace for importing external GPU producer textures into
host-owned `wgpu` textures. The framework-agnostic [`grafting`](grafting/)
crate handles low-level native resource registration (GL FBO, Vulkan DMA-BUF,
Metal IOSurface, and DX12 shared textures), an optional Servo 0.9.0 adapter
sits on top (`grafting::servo`), and ten demo binaries exercise the pattern
across Rust GUI toolkits. Originally derived from Slint's Servo embedding
example.

## Status

[`grafting` 0.7.0](https://crates.io/crates/grafting/0.7.0) is published on
crates.io and supports `wgpu` 28, 29, 30 (default), and 31. Active plans and
legacy notes are indexed in [`design_docs/DOC_README.md`](design_docs/DOC_README.md).

- **Transfer modes:** `ImportOptions::transfer` (and
  `ServoFactory::new_with_transfer` under `servo`) selects GPU-preferred with
  CPU fallback, strict GPU-only, or strict CPU-only
  ([`grafting/README.md`](grafting/README.md)).
- **Platform paths:** Windows ANGLE-to-DX12 rotates three fence-protected
  shared textures so returned host frames stay intact across reuse and resize;
  macOS imports IOSurfaces through Metal; Linux foreign-image hosts construct
  devices via `vulkan_dmabuf::create_dmabuf_host_context` (supporting
  shared-allocation multi-plane DMA-BUFs and closing fds on disjoint-plane
  refusal).
- **Consumers and demos:** [`wgpu-scry`](https://github.com/merely-made/wgpu-scry)
  and [`wgpu-weld`](https://github.com/merely-made/wgpu-weld) delegate native
  DX12, Metal, and Vulkan imports to `grafting`. Nine Servo 0.9.0 demos
  (`winit`, `egui`, `iced`, `blitz`, `slint`, `bevy`, `xilem`, `gpui`, `kas`)
  plus `demo-raw-gl` live in the tree (Bevy and Iced are DX12-only; the rest
  target Linux, macOS, and Windows).

## Build and run

Match your host's `wgpu` major version:

```sh
cargo add grafting   # defaults to wgpu-30; wgpu-28, wgpu-29, and wgpu-31 are features
cargo test -p grafting
```

Demos target different `wgpu` majors depending on each GUI framework, so build
them individually rather than with `--workspace`:

```sh
cargo run -p demo-servo-winit -- https://servo.org
# also: demo-servo-{egui,iced,blitz,slint,bevy,xilem,gpui,kas}, demo-raw-gl
```

On Windows (stable toolchain, MSRV 1.97.1), `scripts/check-servo-demos.ps1`
validates MSVC, Windows SDK, CMake, NASM, and desktop LLVM before checking each
demo (`-IncludeIced` includes the Iced workspace; `-Jobs 2` minimum for
WebRender's shader jobserver), and `pwsh -File scripts/smoke-demo.ps1` runs the
headed import/input/resize smoke check. Enable commit hooks with `prek install`
and run `prek run --all-files`.

## License

[MPL-2.0](LICENSE) (see [`NOTICE`](NOTICE)).

---

*This readme is periodically refreshed with an automated workflow. I edit as needed but take it with a grain of salt!*
