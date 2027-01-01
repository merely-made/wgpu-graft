# Triplet release plan: the next Graft, Scry and Weld train

**Status (2026-12-15):** Graft 0.7.0 is published on its own: Servo 0.9, wgpu 30 as
the default row and `unsafe` `raw_gl` entry points. Scry, Weld and cue
require 0.7 on `main`; their releases stay open in P2.

**History (2026-12-05):** Graft 0.6.3 published after the four-host private
fleet gate, including the Windows ANGLE fence. Scry and Weld have not been
published as part of this cut. See [Progress](#progress) for the tested scope.

**History:** 2026-11-01: cut from `2026-09-03_wgpu_triplet_release_plan.md`,
archived whole in `archive_docs/2026-11-01/` with its receipts and run
narratives. Landed there: the September release (`grafting` 0.6.0, `scrying`
0.7.0/0.7.1, `welding` 0.14.0/0.14.1) with its crates.io-only four-host proof
(runs `33861094065`, `33916390001`); `grafting-frame` 0.1.0 (2026-09-04); Weld's
sandboxed CEF modes, the host-wide hardware lock and the ScreenCaptureKit
diagnostics; `scrying` 0.7.2 and `welding` 0.15.0 (2026-10-07, 2026-10-17); the
Servo v0.7.0 migration qualified on the Windows supplier; the opt-in
`DiagnosticGpuSync` checkpoint; `grafting-frame` 0.1.1 (2026-10-23) and
`grafting` 0.6.1 (2026-10-24, through the Linux native Cue plan). P1 (0.6.1's
disposition and changelog) landed 2026-11-01 (D1). Open at that cut: the Graft 0.7 / Scry 0.8
/ Weld 0.15.1 train (P2), a gate mechanism and four-host proof after CI removal
(P3), the Servo GPU ordering fence (P4), the Servo consumer gates (P5), hygiene
(P6) and the combined host demo (P7).

**For:** publishing the next coherent triplet from exact, tagged source, with a
fresh registry-only consumer proof on every claimed host, while keeping the
public claim no wider than its receipts.

Not here:
- Linux native frames through Cue, and its bounded ThinkPad receiving:
  `2026-10-23_linux_native_cue_plan.md`;
- GPUI zero-copy and the demo cleanup: `docs/2026-06-02_bevy_gpui_zero_copy_plan.md`;
- Weld's producer parity and CEF 151 to 154 refresh:
  `wgpu-weld/design_docs/2026-11-01_producer_gates_plan.md`;
- Turnstone's consumer repins and host gates (U9 and the Knot → Redshank →
  Turnstone landing): `turnstone/design_docs/2026-11-02_user_agent_taxonomy_plan.md`
  and `turnstone/design_docs/2026-11-02_browser_surface_implementation_plan.md`;
- the neutral browser-surface contract:
  `mere/design_docs/inker_docs/research/2026-09-03_web_surface_contract_assessment.md`.

Receipts from this plan's runs go to
`archive_docs/receipts/2026-11-01_triplet_release_plan_receipts.md`, never into
this plan (DOC_POLICY §8). Evidence that matters is a test in the repository or a
line in Findings.

## Constraints

Carried from the archived plan's confirmed decisions (2026-09-03):

- Graft's safe API is an owned front door with an unsafe raw escape hatch.
  Descriptors that transfer OS or driver ownership are move-only; copy metadata
  stays copyable. Vulkan descriptor ownership transfers only after a successful
  driver import. DX12 shared handles stay borrowed only in the unsafe raw
  boundary; the safe path uses shared RAII custody. Metal distinguishes borrowed
  pointers from retained ownership.
- Weld spells its CEF sandbox choice explicitly; `CefSandboxMode` stays
  `#[non_exhaustive]`.
- After publishing, a fresh consumer built only from crates.io releases must run
  on DX12, Metal and Vulkan. That is the packaging proof.
- The public claim is limited to the completed receipts. It does not claim API
  equivalence, uniform security models, WPE runtime resizing, or Electron/Tauri
  replacement.
- **Release stop conditions:** a double-close, leak or reusable stale descriptor;
  a platform producer claiming `Send` with unchanged UI-thread affinity; a
  capability report saying `Supported` for a path the build cannot construct; a
  frame poll blocking past its non-blocking contract; a fresh package consumer
  resolving a path or Git Graft; a registry-only hardware consumer failing a
  claimed backend or transport.
- Crates.io versions are immutable. If a published crate proves defective, stop
  the train, yank only the affected version when necessary and issue a new
  release. A failure in Scry or Weld is not a reason to yank a healthy Graft.
- A public API change after publication receives a new crate version.

## Phases

### P1. `grafting` 0.6.1 and the changelog

*Landed 2026-11-01 (D1): `CHANGELOG.md` now has 0.6.0 and 0.6.1 headings, and
0.6.1 is recorded as breaking.*

`grafting` 0.6.1 moved the optional, default-on `surfman` feature from Surfman
0.13 to 0.14, and `surfman_gl::SurfmanFrameContext` exposes Surfman's `Device`,
`Context`, `Surface` and `Error`. The archived plan's 2026-10-22 cue judged that
move breaking and "the honest version is 0.7.0". A registry consumer of
`grafting = "0.6"` with default features now resolves the new Surfman types.
`CHANGELOG.md` still holds the 0.6.0 notes under `[Unreleased]`, with no 0.6.0
or 0.6.1 heading.

Done when the disposition of 0.6.1 is decided and recorded here (see Open
questions), and `CHANGELOG.md` has accurate 0.6.0 and 0.6.1 headings describing
what each published version contains, including the Surfman move.

### P2. The Graft 0.7 / Scry 0.8 / Weld 0.15.1 train

From the 2026-10-22 cues: `grafting` 0.7.0 carries the Surfman move and the
additive `grafting-frame` re-exports, DX12 custody, `DiagnosticGpuSync` and
`InteropError::NormalizationCompletion`. `scrying` re-exports
`grafting::Dx12SharedResource` (`scrying/src/native_frame/mod.rs:155`), so
moving its dependency is `scrying` 0.8.0. Weld's Grafting use is private, so
moving it is a compatible `welding` 0.15.1. Mere's `scrying-engine` requires
`scrying` "0.7.1", so Scry 0.8 needs a Mere change and the family repin. Shipping
Graft 0.7 alone gives registry consumers two Graftings. The Servo adapter
(`grafting-servo`) becomes publishable only by naming registry `servo` 0.7.0
instead of a Git revision, and only a Windows build of Turnstone's DX12 `no-wgl`
route qualifies it.

Done when, for one chosen exact public source per crate: declared-floor,
OS/wgpu, ownership/failure and platform-demo gates rerun; fresh headed receipts
exist on every claimed host; each crate is packaged and tagged from that source;
and the registry-only four-host proof (P3) passes with the new versions. Mere and
Turnstone repin in one coordinated set.

### P3. Gate mechanism and the four-host proof

The CI workflows, including `registry-only-triplet.yml`, were removed on
2026-10-28 (`0743b3b`: gates live in local scripts and dated receipts). The last
complete registry-only proof (`33916390001`) covers 0.6.0 / 0.7.1 / 0.14.1, not
the current heads; there is none for Weld 0.15.0 or Scry 0.7.2 on all four hosts.
Intel Metal cadence failed with an inactive page (`visibilityState = hidden`,
zero animation callbacks) and the NVIDIA runner had no listener; both were open
when CI was removed.

Done when a local script reproduces the registry-only staging and verification
(exact versions, one registry source per triplet crate, retained lock, metadata
and tree) and a dated receipt records green NVIDIA/DX12, M4/Metal, Intel/Metal
and RADV/Vulkan runs for the release under test, or the plan records which hosts
the claim drops.

### P4. Servo two-way GPU ordering fence

**Windows ANGLE done-check (2026-12-05).** The former single allocation has
been replaced with three staging slots, each opened once on the same DX12
adapter. D3D11 signals after the GL blit and flush. The host queue waits,
copies or flips the source into an independent texture, returns the source to
COMMON and signals its fence. Reuse requires both release of the exact slot
and completion of its last GPU use. `DiagnosticGpuSync::Existing` uses this
path; explicit completion waits remain diagnostics. Raw-handle export remains
a slow, one-shot allocation because that API has no receiver release signal.

The [Windows native test](../grafting/src/surfman_gl/windows_dx12_shared/tests.rs)
on O-PC's RTX 4060 Laptop GPU painted three distinct 16×16 ANGLE frames on
wgpu 28, 29, 30 and 31.
Both GPU transfer modes reported backpressure at exhaustion. Holding the DX12
queue blocked reuse after release; opening the gate made only the released
slot available. Across 25 reuses the shared allocation, DX12 texture-open and
producer CPU-wait counts stayed at 3, 3 and 0. The test checked
whole-frame pixels, including a retained 16×16 frame after a 24×20 resize,
and checked both top-left and unflipped bottom-left host output. An injected
failed read retired its slot instead of recycling it. Two one-shot raw exports
kept their distinct pixels on a second host device after producer drop. This qualifies
the Graft import path, not the separate Servo demo gates below.

**Downstream DLL check (2026-12-05).** A separate Windows app built against
crates.io `grafting` 0.6.2 and `mozangle` 0.7.1. Using the
[consumer recipe](../grafting/README.md#ship-angle-with-a-downstream-windows-executable),
it loaded both ANGLE DLLs from beside its executable with only Windows system
directories on `PATH`. All 64 imported pixels matched. This verifies runtime
acquisition with the published crate, independently of the new fence code.

### P5. Servo consumer gates

Each lands with its own receipt; record it here.

- Servo 0.9 source migration (2026-12-12). Done when the producer and nine
  demos target the same Servo release, the Windows wgpu 30 producer compiles
  with ANGLE, and tests cover plain and Shift wheel input, committed IME
  text, and rejection of invalid scale. The host must pass actual modifiers,
  visibility and display scale. Page behavior, including keyboard focus
  across panes, is a separate Turnstone gate.
- Device replacement (Turnstone, 2026-12-12): "Recover the shell, retire
  affected pages and offer explicit reload." Done when a UI-thread token
  can bind a replacement host device to the existing profile without
  constructing a second process root, refuses live views and stale tokens,
  and leaves the replacement factory empty.
- Foreign accessibility: an original AccessKit subtree per foreign surface with
  lifetime, bounds/focus mapping and action ownership by `(TreeId, NodeId)`.
  **2026-12-30: supplier Click path implemented.** The host admits a node
  on the published tree. Graft forwards the original address only for the
  visible document. Turnstone O7 checks actual delivery with VoiceOver
  independently of pointer activation.
  **2026-12-31: navigation focus landed.** Document-root projection
  follows the WebView graft after attachment and across viewport
  changes. Upstream mode preserves the original updates.
- Default reopened-view reliability (one of two `Existing` pixel reviews reopened
  view A white).
- Full process shutdown: the native donor still exits through `process::exit`.
  One cause is known (2026-12-24, seen on T-PC): while a shared worker lives,
  dropping Servo 0.9 waits for ever in `JSEngineSetup::drop`, and closing the
  page does not end the worker. `process::exit` waits there too, since it drops
  the thread's process root. The same page without the shared worker ends, and
  so does one whose worker calls `close()`.
- Fresh Linux and macOS Servo runtime qualification on v0.7.0.
- The Windows `scry,weld,servo` combined build: `quinn-proto`'s rustc reported a
  2 MiB allocation failure (`0xc0000409`); the serialized one-job retry has its
  own gate.
- Linux crash recovery (Weld's crash test is skipped on RADV).

### P6. Hygiene

- The archived Phase 1 condition "a forced Windows demo import error proves
  cleanup is not skipped by an early `?`" was not located in source. Add it or
  record why the owned API made it moot.
- Read-only formatting fails on 138 existing root paths and the Iced demo.
- Scry and Weld each still define their own `NativeFrame` beside
  `grafting-frame`; Weld's adoption is a breaking 0.16.
- Disjoint-fd multi-plane and YUV/ycbcr DMA-BUF import remain unsupported:
  Graft refuses them with `VulkanDisjointDmabufNotSupported`. Carried from Scry's
  archived 4a.x multi-plane plan (Mark, 2026-11-01: "Graft triplet plan"),
  since Graft now owns shared-fd multi-plane handling
  (`grafting/src/vulkan_dmabuf.rs`). Weld's producer gates plan lists the same
  refusal as a Linux import gap.

Done when each item lands or is recorded as dropped with its reason.

### P7. Combined host demo and the neutral contract

A polished host-owned wgpu browser-surface demo comparing Servo, system WebViews
and CEF under one host UI, without implying one process model or security
guarantee. Whether to extract `surface-engine-api` waits on Inker's correlated
asynchronous event model and capability truth.

## Open questions

- Whether to yank 0.6.1 once 0.7.0 is out. D1 does not decide it. `wgpu-cue`
  0.1.3 requires `grafting =0.6.1`, and Mere (`Cargo.toml:190`) and Turnstone
  (`Cargo.toml:317`) pin `wgpu-cue =0.1.3`, so a yank would follow a `wgpu-cue`
  release on 0.7.0 and those repins; existing locks keep working either way.
- Should Scry 0.8 adopt `grafting-frame`'s vocabulary? The cue calls the breaking
  release the cheapest moment; later adoption costs another breaking release.

## Decisions

- **D3, host-selected frame transfer (2026-12-05), refines P2/P7:** Graft,
  Scry, Weld and cue let the host prefer GPU with CPU fallback, require GPU,
  or require CPU. This concerns how pixels cross from producer to host, not
  how the page paints or how the host displays it. A strict choice returns a
  specific error when unavailable and never silently switches paths. CPU
  pixels may be uploaded for display. Test both strict choices and force the
  preferred path to fail on native hardware.

- **D2, host wgpu compatibility (2026-12-04), refines P2/P3:** retain
  working older host majors and add 31 without switching the default. Each
  combined host build uses exactly one wgpu major. The CI host set is private
  Windows, macOS and Linux; GitHub Actions stays disabled. Demonstrate each
  supported row separately. For 31 also round-trip nonzero producer pixels
  on the native import paths: successful compilation does not test whether
  wgpu cleared the imported image on first read.
  Netrender and cue stay on 30 until the Vello suppliers support 31.

- **D1, 0.6.1 stays published and is recorded as breaking (2026-11-01), settles
  P1:** Mark: "could we note 0.61 as having a breaking change? And since it's out
  right now, hold it until the next publish, and then publish grafting?"
  `CHANGELOG.md` records 0.6.1's Surfman move as breaking, and nothing was
  yanked. The next publish was meant to be 0.7.0; 0.6.2 to 0.6.5 went out first
  as compatible releases, and 0.7.0 follows alone on 2026-12-15 (D5).

  Links: area release · plans triplet_release · summary 0.6.1 stays published with its break recorded; 0.6.2 to 0.6.5 preceded 0.7.0.

- **D5, Graft 0.7.0 with wgpu 30 as the default (2026-12-15), refines D2 and
  P2:** on "grafting's default feature is still wgpu-29, against the family's
  wgpu 30 baseline", Mark: "Fix this." On releasing Servo 0.9 as 0.7.0, Mark:
  "Publish". D2's "without switching the default" ends here; 28, 29 and 31 stay
  as opt-in rows. The version is 0.7.0 because the re-exported Servo types
  change and `cue-servo` bounds `grafting` below 0.7.0, so a 0.6.6 would have
  put Servo 0.9 under it.

  Links: area release · amends D2 · plans triplet_release · summary Graft 0.7.0 ships alone on Servo 0.9, default wgpu 30.

- **D4, 2026-12-05 (refines P4 and the Windows Weld gate):** use rotating
  textures and a fence for Graft's ANGLE path. In Weld, keep the CEF source
  wait inside the Windows paint callback. Eliminate steady-state destination
  texture allocation, reopening the destination handle, and host-thread waits.
  See `wgpu-weld/design_docs/2026-12-04_cef156_delivery_plan.md`.

## Findings

- 2026-12-31: A WebView root is a viewport, not a document. Resetting
  every update to its tree root undid Servo's handoff to the graft.
  `producer/delegate.rs` uses the existing document identity to distinguish
  a bounds refresh from a new attachment, before later queued updates
  can replace that identity. The host result is in Turnstone O7.

- 2026-12-30: Servo 0.9 dispatches actions process-wide. Its WebView
  publishes the current document in the viewport tree, then may send
  focus alone. `producer/delegate.rs` retains just the document ID across
  those focus changes and retires it on replacement or deactivation.

- 2026-12-12: In `servo-embedder-traits` 0.9, `WheelEvent::new` rotates a
  purely vertical Shift delta. Its result stores the delta and point, not
  modifiers. Button and motion events still have no modifier field.
  `servo-script/dom/document/editing.rs` treats composition updates as
  insertions in editable content. Only a commit is safe to send without
  supplier selection and replacement support.
- 2026-12-12: Servo 0.9 adds a default `RenderingContext::adapter` that
  returns `None`. Its `servo-paint/paint.rs` disables WebGL for such
  contexts. Return the active Surfman device's adapter alongside its
  connection from the base context and all three forwarding contexts.

### 2026-12-05: boundaries for the Graft lane

- **Registry:** the published `webcue 0.2.0` manifest has three uncapped
  lower bounds. Published `wgpu-cue 0.1.4` requires exactly wgpu 30.0.1;
  Graft's 30 row starts at 30.0.2. Test the packaged consumer, not just the
  workspace. Published `welding 0.15.0` already bounds CEF; the next Weld
  range is `>=154.5.0, <157.0.0`. Neither 157 nor 158 is qualified.
- **Weld owns the CEF callback.** macOS and Linux must copy from CEF-owned
  storage before returning from paint; keeping the native handle is not a
  snapshot. Full-frame tearing controls now exercise that fix. Panic
  containment belongs at every callback boundary with a safe return value,
  not at browser startup.
- **Unsafe and CI:** the supplied audit counted SAFETY comments for 4/53
  welding, 133/588 scrying and 37/159 grafting unsafe blocks. Those are
  historical counts, not a recount of current main. Review each block for
  handle ownership, lifetime, thread affinity and synchronization; record
  why its caller satisfies the preconditions. The private fleet now watches
  Weld, Scry and cue, not Graft. Graft's manual native results do not
  constitute continuous CI; keep GitHub Actions off.
- **Linux and performance:** WPE is Scry's primary Linux backend for native
  GPU frames; WebKitGTK 6 is an alternative with JavaScript-synthesized,
  untrusted input. This is a backend recommendation, not a change to feature
  defaults. Scry already defaults to overlay on macOS. Attribute the reported
  Genet-path 60 Hz miss to that engine path; the separate Scry/Weld timing
  runs do not measure Genet or establish cue's own throughput ceiling.


- 2026-12-04: crates.io has 0.6.2, including shared DX12 storage. The
  November 13 source cut `db9d6be` set `grafting` 0.6.3 and
  `grafting-servo` 0.1.0; neither version was on crates.io at this check.
  The older train numbers above are historical, not evidence of publication.
- 2026-12-04: wgpu 31's native import distinguishes the resource state from
  whether its pixels are defined. Its HAL imports have no implicit clear
  implementation. Reading a fresh, uncleared IOSurface failed validation on
  Apple M4. Initializing the allocation once fixed first-read and reuse;
  imported producer frames must instead preserve the supplied pixels.
  `grafting/tests/native_texture_contents.rs` exercises both Metal and DX12.

- 2026-10-22: Scry 0.7.2 and Weld 0.15.0 require `grafting ^0.6.0`; Welding
  builds it with default features off. Turnstone pins `grafting` and
  `grafting-servo` by Git revision `9f410f19` and patches crates.io `grafting` to
  it, so one Grafting is shared; publishing `grafting` alone removes neither pin.
- 2026-10-22: Servo v0.7.0 (`aac43a3`, crates.io `servo` 0.7.0) pins glow 0.17,
  gleam 0.15 and Surfman 0.14; taking glow 0.18 or gleam 0.16 would split GL types
  across the adapter boundary.
- 2026-10-07: the measured Turnstone shared resource carries flags `0x21`
  (simultaneous access plus render target), supporting documented COMMON decay
  for that resource without qualifying other GPUs.
- 2026-10-06: Genet `679d8314` resolves the fontsan `woff2` versus `libz-sys,wuff`
  decoder collision in the combined `scry,weld,servo` graph.
- 2026-11-01: history was rewritten; commit hashes cited in the archived plan may
  not be ancestors of `main`. The `grafting-v0.6.0` tag peels to `10963f8`,
  `grafting-v0.6.1` to `50d5f29`, `grafting-frame-v0.1.1` to `3b9b5f6`.
- 2026-11-01: `surfman` is a default feature of `grafting`
  (`grafting/Cargo.toml:12`).

## Progress

- 2026-12-05: [`grafting` 0.6.3](https://crates.io/crates/grafting/0.6.3)
  was published from tag `grafting-v0.6.3` (`ab4336d`). The downloaded
  archive matched the four-host fleet candidate byte for byte (SHA-256
  `c1218ec74f0ab558ba98556db1f1c4afdb46c0bcbe63a9450797998aa70357f1`).
  Windows RTX 4060 and Linux RADV Renoir exercised native pixels on wgpu
  28–31. Apple M4 and Intel Mac/Radeon Pro Vega 56 built all four majors
  and passed the native Metal first-read/reuse tests on 30 and 31.
- After publication, the Weld and Scry consumer builds used the crates.io
  package with that checksum. CEF 156 delivered checked pixels on Windows
  DX12, macOS Metal and Linux Vulkan. Scry passed WebView2 and WKWebView
  capture/resize, WPE DMA-BUF pixel import, and CPU transfer controls on
  both GTK backends. The Windows and Mac producer demos exercised wgpu 30;
  Linux exercised the opt-in 31 consumer patches natively. Neither producer
  was published or had its opt-in patch merged by this verification.
- 2026-12-05: qualify `grafting` 0.6.3 on its own before publishing; this
  does not release the Servo bridge, Weld or Scry. For this cut, test the
  archive on Windows DX12, Fedora RADV and both Apple Silicon and Intel
  Metal. After upload, verify Weld and Scry against the registry checksum
  rather than patching their dependency to a local Graft checkout.
- The first 0.6.3 archive exposed two Linux test errors: the wgpu 28 test
  used a newer instance API, and the GL snapshot test expected foreign-queue
  GPU import on wgpu 29. The older APIs can import a host-owned Vulkan image;
  they cannot register the state acquired from a foreign queue. Keep the
  native pixel tests on all four majors, checking strict refusal and the
  completed CPU fallback on 28/29 and GPU acquisition on 30/31.
- 2026-11-01: cut from the September triplet release plan after a closure audit.
  Its phases 1-6 are marked landed in the archived copy.
- 2026-11-01: P1 landed (D1): `CHANGELOG.md` gains 0.6.0 and 0.6.1 headings with
  0.6.1's Surfman move recorded as breaking.
- 2026-11-09: Servo producer parity landed ("Move into wgpu-graft"). The Servo
  lane now matches Scry and Weld: `grafting-servo` owns the producer (`3eaa4f6`,
  `6af6735` re-export), inker's `graft-engine` adapts it behind its `servo`
  feature (inker `0a882b2`, `7740e8b`, `dda8dc5`, `db14215`), and Turnstone
  keeps only host glue (`93beb8b`). The `servo` feature is not forwarded from
  `graft-engine`: Cargo locks optional member features, which would pull the
  Servo git tree into inker's lock, and Servo's exact mozjs ICU pins do not
  resolve against inker's lock. Hosts enable `grafting-servo/servo` themselves.
  Nine producer tests moved with the code (Turnstone keeps three servo tests, two
  profile tests and one cross-AccessKit conversion test); the Turnstone offscreen
  `cue_surfaces` receipt passes on Metal. Linux and Windows could not be
  type-checked from this Mac (C build scripts of `libz-sys` and `aws-lc-sys`).
- 2026-11-09: Servo 0.8.0 from crates.io (`319236f`; Turnstone `0ed0474`, which
  also re-vendors mozjs ICU 153.6.0). Surfman 0.14, gleam 0.15 and glow 0.17 are
  unchanged in 0.8's manifests; absorbed API change: `LoadStatus::Stopped`.
  Cargo no longer scans Servo's git checkout, so the `invalid type: boolean
  true` warning is gone. The Windows and Linux receipts above still describe 0.7.0.
- 2026-12-12: Servo 0.9.0 on the producer and nine demos. The seven wheel
  consumers pass toolkit modifiers. The producer exposes committed text,
  display scale, visibility and replacement of the host device on the live
  process root. Surfman 0.14, gleam 0.15, glow 0.17 and AccessKit 0.24
  remain compatible. The separate Turnstone ICU patch follows Mozilla
  153.8.0. This source change does not qualify a published package.
- 2026-12-12: `grafting/tests/native_texture_contents.rs` checks two DX12
  devices, the busy and stale refusals, an explicit reload, a frame from the
  rebound host and the committed text as observed by the page. This is
  offscreen replacement, not driver loss, OS composition or headed acceptance.
- 2026-12-15: [`grafting` 0.7.0](https://crates.io/crates/grafting/0.7.0)
  published from tag `grafting-v0.7.0` (`c5b98d2`). Before upload the packaged
  candidate passed its unit and hardware tests on T-PC (RADV) and Q-PC (Intel
  Mac, Metal) on wgpu 28 to 31 and compiled there with `servo`. On O-PC the
  source passed the unit tests on all four, plus the DX12, ANGLE fence and Servo
  rebind tests on wgpu 30. The M4 was unreachable and did not run it.
  `grafting-frame` stays at 0.1.2: its only change since is a deprecation.
- 2026-12-16: Scry (`6a3f044`), Weld (`cf05a82`) and cue (`4b72973`) require
  `grafting` 0.7 on `main`; none is published that way yet. Inker and Turnstone
  resolve to one Graft, 0.7.0. Library tests passed on O-PC, T-PC and Q-PC;
  the M4 was unreachable. `cue-weld` still brings 0.6.5 through published
  `welding` 0.15.1 until the next Weld release. Inker bounds `scrying` below
  0.9, so a Scry 0.9 needs that bound moved.
- 2026-12-24: a request filter for the process and one per view put each request
  of the Servo views to the host (`grafting/src/servo/producer/requests.rs`). Turnstone's
  filter lists need it (`turnstone/design_docs/2026-11-02_user_agent_taxonomy_plan.md`,
  O14); Scry and Weld gained the same types the same day. The test runs Servo
  against a small site of its own and passed on T-PC without a display. Windows
  and macOS have not run it.
- 2026-12-30: P5 adds `ServoSurface::send_accessibility_click` and
  document ownership and lifetime tests. Other actions are not offered.
- 2026-12-31: P5 carries focus through attachment, refresh and replacement
  in FIFO order, with regression coverage for both focus policies.
