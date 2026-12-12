# Wgpu Triplet Release Plan

**Superseded (2026-11-01):** cut into `2026-11-01_triplet_release_plan.md`,
which carries every open, deferred and follow-on item; this plan is archived
whole. Commit hashes cited below predate the history rewrite and may not be
ancestors of current `main` (the `grafting-v0.6.0` tag now peels to
`10963f8`, cited here as `816f3e7`).

**Status (2026-10-07):** the September registry release is complete;
the bounded Windows Turnstone Scry/direct Weld slice has native receipts.
Scry 0.7.2 is now published, with a passing fresh Windows registry consumer;
the updated four-host registry triplet proof remains open.
Post-release contracts, Servo and wider application gates remain in progress.
The completed baseline is `grafting` 0.6.0, `scrying` 0.7.1,
and `welding` 0.14.1; all are published, and the crates.io-only four-host proof is
green. Weld 0.14.1 supersedes 0.14.0 after the first consumer proof exposed an
unsafe DevTools-window capability claim. Host-wide hardware serialization, the
first ScreenCaptureKit reliability pass, and sandboxed CEF embedding are also
complete. Scry 0.7.1 supersedes 0.7.0 with native ordered asynchronous
script-result and cookie-read completions. Post-release contract hardening is
active. A polished combined host demo remains open.

**2026-09-04 follow-up:** `grafting-frame` 0.1.0 establishes the wgpu-free
ownership seam selected below. It owns neutral pixel metadata, DX12 shared
resource and fence handles, Linux DMABUF descriptor tables and semaphore
descriptors, retained Metal textures and IOSurfaces, and retained Metal shared
events. `grafting` consumes and re-exports the new vocabulary under explicit
compatibility names while its released 0.6 API remains intact. Scry and Weld
adoption, importer conversion, and the breaking `grafting` 0.7 cleanup remain
open. Commits `7f7e089080d4ef21327ac35ff4f21d8735ddd0c2` and
`9e25904166185da4b55b157d54b03af5e5d1839d` landed the package and made the
existing DX12 resource wrapper use its custody token internally. CI run
`33939904620` passed the Linux, macOS, Windows core, Windows Iced, and Windows
Servo-demo jobs. The package dry-run and upload each verified six files at
23.2 KiB unpacked / 6.7 KiB compressed, and `grafting-frame` 0.1.0 is published
on crates.io.

**2026-10-22:** published heads are `grafting` 0.6.0, `grafting-frame` 0.1.0,
`scrying` 0.7.2 and `welding` 0.15.0 (since then `grafting-frame` 0.1.1 on
2026-10-23 and `grafting` 0.6.1 on 2026-10-24). Graft's main has unreleased breaking
changes, and Turnstone still pins Graft and its Servo adapter by Git revision.
The [coordinated-release cues](#2026-10-22-coordinated-graft-07--scry-08--weld-0151-cues)
record what a `grafting` 0.7 / `scrying` 0.8 / `welding` 0.15.1 / adapter train
involves. Nothing in it is tagged or published.

This plan is the cross-repo release gate for:

- `wgpu-graft` / `grafting`
- `wgpu-scry` / `scrying`
- `wgpu-weld` / `welding`
- Mere/Inker adapter crates as non-gating architectural consumers, not release
  artifacts or substitutes for the registry-only receipt

The public claim is limited to the completed receipts for Servo/Graft, Scry
WebView2 on DX12, Scry WKWebView on Metal, Scry WPE headless DMABUF on
RADV/Vulkan at its fixed backend size, and Weld CEF accelerated OSR on the
recorded platforms. It does not claim API equivalence, uniform security models,
WPE runtime resizing, or Electron/Tauri replacement. Weld exposes the security
choice explicitly; the completed receipts prove its sandboxed CEF mode on
Windows, Linux, and macOS while retaining the named trusted-content mode.

### 2026-10-22 Webcue prerequisite patch

`grafting-frame` 0.1.1 carries the wasm empty-native-image discriminator fix
from PR #1. Native frame ownership and importer behavior are unchanged. The
PR also removes a deprecated `std::usize` import from the vendored GPUI demo,
which caused the old Linux/macOS/Windows demo CI failures under Rust 1.99.1.
The exact frame package is checked independently; this patch does not release
the breaking Grafting 0.7 / Scry 0.8 train. Publication and registry consumer
receipts live in `wgpu-cue/docs/2026-10-22-proof.md`.

## Confirmed decisions

1. Graft's public safe API becomes an owned front door with an unsafe raw escape
   hatch. Descriptors that transfer OS or driver ownership are move-only. Copy
   metadata stays copyable.
2. Vulkan descriptor ownership transfers only after a successful driver import.
   The owned wrapper must close on failure or return ownership in the error.
3. DX12 shared handles may remain borrowed only in the unsafe raw boundary
   because `OpenSharedHandle` does not consume them. The safe frame path uses
   shared RAII custody (`Arc<OwnedHandle>`) to match the export cache's reuse.
4. Metal must distinguish borrowed texture pointers from retained ownership.
   Retained wrappers belong in the safe front door; borrowed raw pointers remain
   unsafe.
5. Weld gets an explicit CEF sandbox config. Use
   `CefSandboxMode::UnsandboxedTrustedContent` now, mark the enum
   `#[non_exhaustive]`, and add the real sandboxed variants when they are
   implemented. Construction and demos must spell this choice rather than
   receiving the unsandboxed mode invisibly.
6. The neutral web-surface contract assessment runs separately and does not
   gate publishing.
7. After publishing all three crates, a fresh consumer built only from crates.io
   releases must run on DX12, Metal, and Vulkan. This is the packaging proof.

## Findings

### 2026-10-22 coordinated Graft 0.7 / Scry 0.8 / Weld 0.15.1 cues

Source read at Graft `574ebc4`, Scry `2b3d6dd`, Weld `776ed44`, Mere
`7136592c` and Turnstone `cfb2904`. These are cues: what is wrong and what
fixing it would improve. None of it is tagged or published.

**Graft's main is a breaking release.** Since `grafting-v0.6.0` the `surfman`
feature moved Surfman 0.13 to 0.14 for Servo v0.7.0, and
`surfman_gl::SurfmanFrameContext` exposes Surfman's `Device`, `Context`,
`Surface` and `Error`. 0.5.0 treated the same move as breaking. The other
changes are additive: `grafting-frame` re-exports, DX12 custody backed by
`OwnedDx12SharedResource`, `DiagnosticGpuSync` on the non-exhaustive
`ImportOptions`, `InteropError::NormalizationCompletion` on a non-exhaustive
enum, and MSRV 1.92 to 1.97.1. The honest version is 0.7.0.
`cargo package -p grafting --features wgpu-30` verifies on macOS against
registry `grafting-frame` 0.1.0, whose source has changed only in MSRV
metadata since publication. `CHANGELOG.md` still holds the 0.6.0 notes under
`[Unreleased]` with no 0.6.0 heading and omits everything after it, so a
release cut from it would misdescribe both versions.

**Upstream currency.** Servo `aac43a3` is v0.7.0, the newest tag, and is the
same source as crates.io `servo` 0.7.0 (published 2026-10-05). Servo main and
v0.7.0 both pin glow 0.17, gleam 0.15 and Surfman 0.14; glow 0.18 and gleam
0.16 exist, but taking them would split the GL types across the adapter
boundary. wgpu 30.0.1 is current and the 29 row resolves up to 29.0.4.
`cargo update --dry-run` finds no compatible updates. The one lagging direct
dependency is dev-only `pollster` 0.4 (1.0.1 exists).

**Why Turnstone still carries Git pins.** Turnstone pins `grafting` and
`servo-wgpu-interop-adapter` to `bb48281` and patches crates.io `grafting` to
the same revision, because the Git-only adapter carries its sibling path
`grafting` and Scry and Weld must share it to keep one Grafting. Publishing
`grafting` alone removes neither pin. The adapter names Servo by Git revision,
which crates.io rejects; naming registry `servo` 0.7.0 instead would make it
publishable at the same source. Turnstone's Servo route is Windows/DX12 with
`no-wgl`, so only a Windows build of that route qualifies a registry-Servo
adapter; Graft's macOS and Linux checks do not reach it.

**What grafting 0.7 does to its siblings.**

- `scrying` 0.7.2 requires `grafting` ^0.6.0 and re-exports
  `grafting::Dx12SharedResource` (`scrying/src/native_frame/mod.rs:155`), so
  moving the dependency changes a public type: `scrying` 0.8.0. Scry still
  defines its own `NativeFrame` beside `grafting-frame`. A breaking Scry
  release is the cheapest moment to adopt the wgpu-free custody vocabulary; a
  later adoption costs another breaking release.
- `welding` 0.15.0 requires `grafting` ^0.6.0 with default features off, and
  its Grafting use is private (Metal and DMABUF import internals;
  `build_dmabuf_capable_device` returns plain wgpu types). Moving it is a
  compatible `welding` 0.15.1. Weld's own `NativeFrame` stays duplicated
  unless it adopts `grafting-frame`, which would be a breaking 0.16.
- Shipping grafting 0.7 without its siblings gives a registry consumer two
  Grafting copies. Turnstone passes no Grafting type between them today (Scry
  and Weld import through their own importers; Turnstone's direct call is the
  borrowed DX12 escape hatch on a raw handle), so it would build, but it loses
  the one-Grafting property the patch exists for and compiles the wgpu-hal
  glue twice.
- Mere's `scrying-engine` requires `scrying` "0.7.1" and the workspace pins
  `welding-0-15` at "0.15.0". Scry 0.8 needs a Mere change, and every Mere
  change forces the family repin (Knot, Redshank, Turnstone). Welding 0.15.1
  resolves under the existing requirement.

**Registry proof.** `registry-only-triplet.yml` (removed with the CI workflows on 2026-10-28, `0743b3b`; recoverable from history before that commit) stages exact versions. Its
last complete green run, `33916390001`, proved 0.6.0 / 0.7.1 / 0.14.1, not
the current heads; this plan records no four-host registry run for Weld 0.15.0. The NVIDIA
runner listener and Intel Metal cadence gates recorded below are still open,
so a new train inherits no four-host proof. A published adapter could also
move from the verifier's separately recorded local copy to a checked registry
package.

### 2026-10-07 Scry 0.7.2 publication and fresh consumers

[`scrying` 0.7.2](https://github.com/merely-made/wgpu-scry/releases/tag/scrying-v0.7.2)
is published from `4d8d1d3f8dd450b712960c90b74263a45b46e35b`. Its downloaded
registry archive exactly matches the Rust 1.92 verified package: 338,664 bytes,
SHA-256 `74486b58a87ac1ea36ba33e24ffaf513570845bcd1d1c099cc872923dc83d740`.
The fresh twelve-job MSRV matrix and regular compile/test CI pass.

The pre-publication native qualification passed the earlier Mac cadence gate: M4 passes the
original ten-mode battery and separate two-mode activity diagnostic; Intel's
rerun also passes both after the user reported its desktop unlocked. Earlier
hidden-page failures remain retained, without a proven causal explanation.
ThinkPad RADV passes native WPE construction, pixels and input. Local RTX 4060
DX12 passes Core 23/23 and Capture 3/3, including first-generation imported
pixels with four exact background corners and an exact contrasting center.
See Scry's `docs/receipts/scry_release_readiness_20261007/` continuation.

The WebView2 fix separates navigation completion from a caller-explicit,
timeout-configurable animation-callback wait. The old Promise evaluation
did not confirm those callbacks finished. An actual DPR-2 DOM diagnostic also
shows the normal form-control fixture covers its bottom pixel sample points;
its negative oracle remains retained. The new pixel fixture keeps the capture
size, acquisition count and corner tolerance, and additionally checks its
opaque center. Callback completion is not a compositor-paint guarantee.

The first fresh registry-only attempt is retained in
[run 37631036166](https://github.com/merely-made/wgpu-graft/actions/runs/37631036166),
using corrected wrapper `dcab3700cb8bbf208d1c4206433275c2c97cd715`, immutable
Graft 0.6 fixture `816f3e7857afee863200e1c25b300c43b1532aae`, published Scry
source `4d8d1d3`, and Weld 0.14.1 fixture
`c7b7b4c52138643e22580a918542e8e036a0b24a`. The wrapper preserves WPE's
process-main-thread test harnesses, requires positive native markers and
rejects SKIP. Actual libraries are exact registry dependencies. M4, Intel
and RADV all failed before native execution: fresh resolution selected
`pkcs1` 0.8.0-rc.5, whose API does not compile with `rsa` 0.10.0-rc.18 in
the historical Servo fixture. The fixture's own lock uses rc.4. The failed
run was cancelled after those three jobs completed because NVIDIA remained
unassigned; all three failure logs are retained.

Wrapper `e8ffee2d6b680154cae645d54a340116f08acb5d` adds the exact registry
rc.4 constraint only to the copied Graft/Servo fixture. The prior successful
registry run's actual lock and native log confirm that RSA/PKCS1 pairing.
Eleven pure staging and provenance checks pass, including all eight previous
guards. No supplier package or native assertion changes. This fixes the
observed dependency edge without freezing unrelated transitive versions;
fresh compilation and native execution remain required. See the
[fixture correction receipt](https://github.com/merely-made/wgpu-graft/blob/4c1631fb397366194e04f56ba86c5575ae71d988/docs/receipts/registry_rsa_reconciliation_20261007/README.md).
The corrected four-host run is
[37633624184](https://github.com/merely-made/wgpu-graft/actions/runs/37633624184),
dispatched with the same three release versions and immutable source fixtures.
Its M4 and RADV Graft and Scry/WPE steps pass. Intel passes Graft but the
original Scry battery fails 9/10: only three base capture frames arrive in
30 seconds against the unchanged five-frame minimum. Resize passes with
twelve acquired frames; thirteen Complete callbacks are a separate count.
The host is reported visible and unminimized but unfocused, with 1,741 Idle
callbacks. This reopens Intel's fresh registry cadence acceptance. Page
activity and a causal explanation require a separate diagnostic; the user
reporting the desktop unlocked does not prove page visibility or animation.
M4's complete corrected registry job passes: Graft imports 82 frames with
changed pixels and resize, Scry passes 10/10 with five base and 427 resize
frames across four sizes, and Weld passes 17 cases with zero skips/failures.
RADV's complete job also passes: Graft imports fifteen frames with changed
pixels and resize; both WPE native gates pass without skips; Weld passes
sixteen cases with the existing explicit crash-test skip. Linux crash recovery
is not established. The run was cancelled after all assigned jobs completed
because NVIDIA remained unassigned. Intel cadence and the NVIDIA runner
remain open gates, so this is not a green four-host workflow.
Dedicated Scry-only Intel diagnostic
[37637005234](https://github.com/merely-made/wgpu-graft/actions/runs/37637005234)
uses wrapper `d6c119f2b41cf5e81c99157166885c7f3800ab67`, the same exact
published source and helper, stable authorized app/target, unchanged ordinary
ten-mode battery and a separate two-mode activity probe. The ordinary failure
remains a job failure even if its diagnostic passes. This diagnostic does not
change foreground state or establish four-host triplet acceptance.
Its completed baseline fails 9/10 and activity diagnosis fails 1/2. The
probe reports `document.visibilityState = hidden`, zero animation-frame
callbacks and zero CSS animation current time despite a running animation;
timers and resize events still advance. These observations establish an
inactive page in that test context, rather than proving a capture-custody
defect or the cause of inactivity. A bounded control requests activation only
for the exact owned demo bundle and repeats the unchanged ordinary battery
and separate activity probe, retaining both previous failures. It changes
the test launch precondition, not the published library.
That optional foreground control completes in
[37639574080](https://github.com/merely-made/wgpu-graft/actions/runs/37639574080)
on wrapper `0e491151d6943d04959fe0ad31477602806ed9df`. Baseline tests run
first; separately named script controls attempt one activation only after
observing the exact still-running owned bundle PID. Eleven scope, syntax and
rewrite checks pass, including reconstructing the unchanged original script.
All four native phases fail: ordinary 9/10, activity 1/2, foreground ordinary
9/10 and foreground activity 1/2. The 12 owned-process activation requests
exit zero, but host focus remains false and the activity page stays hidden
with zero animation callbacks and zero CSS animation time. Base capture
still receives three frames; resize passes throughout. Request acceptance
does not prove effective activation or identify the session cause. A separate
optional passive observer records session and exact owned-window facts without
changing the native batteries. Its results remain diagnostic evidence.
The completed passive-observer run
[37659346531](https://github.com/merely-made/wgpu-graft/actions/runs/37659346531)
uses wrapper `d38c14eff9c0928f8a1e79f6ab6e0a5467ff6099`. Its four phases
fail 8/10, 0/2, 8/10 and 1/2. Base capture receives two or three frames
against five required; resize misses the original three-frame minimum at one
size in three phases. All 108 observer samples have matching runner/console
UIDs and a present WindowServer, but null session/window-list API results and
empty exact-owned-app queries. Lock state remains unknown. These facts establish
the observer's visibility failure, not its cause or a Scry library defect.
The next controlled check is the hardware runner's GUI-session admission before
another unchanged ordinary qualification run. The prior packet's resize
threshold metadata mistakenly said five; its native source and assertions
always required three. The new packet records the erratum without rewriting
earlier evidence.

The local NVIDIA organization runner has an existing saved configuration
(`wgpu-windows-nvidia`, pool `wgpu-hardware`) but no running listener. Automatic
approval review rejects starting it with "blocked by policy"; the user has been
asked to start that existing configuration. No registration or credential
change was attempted, and the four-host workflow gate remains open.
Normal pushes and the public Scry release-note update recovered at 17:28 UTC
on 2026-10-07. Both pending commits reached origin, and the release body was
read back against the prepared notes. No source tag was moved. Starting the
NVIDIA runner and retained-output cleanup were not retried after their automatic
approval rejections.

The separate local Windows registry-only Scry consumer passes Core 23/23,
Capture 3/3 and the direct first-frame pixel control. Its three exact library
dependencies come from crates.io, with one wgpu 30.0.1 and no Git or path
overrides. Executable SHA-256 is
`09727985de18cf1d73a270cbdff66596647ad31ed0581117890063bac1b2ad87`.
Neither that local row nor publication alone establishes a green four-host
workflow.
Servo ordering/pixel, foreign accessibility and wider application gates
remain separate.

### 2026-10-07 opt-in Servo resize/import observation

The current Turnstone viewport control reports a resized native DOM (509px)
but captures the previous 252px page layout inside the enlarged imported
target. Source alone does not establish a stale swap-chain, repaint or copy
cause. `GRAFT_SERVO_RESIZE_TRACE=1` now records actual Surfman surface
identity/extent, resize and swap results, acquisition/import/handoff metadata,
and GL viewport/scissor/framebuffer state immediately before the DX12 blit.
The acquisition counter is not a WebRender content epoch. The trace leaves
default synchronization, swap preservation and Servo AAC selection intact.

One cached Windows wgpu-30/Servo donor typed row passes at BelowNormal `-j1`,
covering both changed supplier packages with forty frozen inputs unchanged.
See the [dated supplier receipt](https://github.com/merely-made/wgpu-graft/blob/4c1631fb397366194e04f56ba86c5575ae71d988/docs/receipts/servo_current_20261007/README.md#opt-in-resize-and-import-observation-2026-10-07).
The source shows that the GL blit retains incoming scissor and changes
framebuffer bindings, while normalization is a distinct wgpu render pass.
Native tracing must identify the faulty boundary before changing those states
or claiming a fix. Native pixels, accessibility and consumer release gates
remain open; this is an observation checkpoint without a registry release.

The descriptor-only follow-up adds opt-in `ID3D12Resource::GetDesc` tracing
after opening the shared texture. Its cached Windows wgpu-30/Servo typed row
passes with forty unchanged inputs. Before a two-way GPU fence implementation,
the actual shared resource must qualify
[`ALLOW_SIMULTANEOUS_ACCESS` and COMMON decay](https://learn.microsoft.com/en-us/windows/win32/direct3d12/using-resource-barriers-to-synchronize-resource-states-in-direct3d-12).
The canonical normalizer only reads the private shared alias and writes a fresh
output. Its initial wgpu transition is explicit, so absent that flag a tracked
COMMON handback requires a separate design. Existing Windows COM features
already cover D3D11 immediate-context shared fences and the host D3D12 queue.
See the [descriptor receipt](https://github.com/merely-made/wgpu-graft/blob/4c1631fb397366194e04f56ba86c5575ae71d988/docs/receipts/servo_current_20261007/README.md#shared-resource-descriptor-observation-2026-10-07).
The subsequent Turnstone probe on supplier `bb48281bd4a88a726a009e0518706881b74b7604`
and executable SHA-256
`61a81cb0864635a337e4db7ca7ded22f77d8076059fe72378b17f230f713c39a`
measures flags `0x21` (simultaneous access plus render target) at both 252x570
and 509x570, RGBA8, one mip/sample. This supports documented COMMON decay for
that actual resource, without measuring transitions or qualifying other GPUs.
The [dated receipt](https://github.com/merely-made/wgpu-graft/blob/4c1631fb397366194e04f56ba86c5575ae71d988/docs/receipts/servo_current_20261007/README.md#measured-resource-state-and-remaining-ordering-gate-2026-10-07)
names the host source/build/loaded-DLL evidence and exact stderr hash.

Same `36b8cd6e` executable controls have five handoffs each: Normalization only
fails Intl pixels (44.56% green) and viewport pixels (47.63%, old 252/r0), while
Both passes Intl (93.96%) and viewport (97.83%, 509/r1). Scenario assertions
and exit zero alone missed both negatives. Existing/Producer positive controls
have different handoff counts, so Producer sufficiency and causality remain
unqualified. Actual 509-wide resize/imports and disabled scissor eliminate
those explanations for the traced stale-layout control.

The remaining supplier release gate is two-way producer/read/reuse ordering:
D3D11 waits before shared-source overwrite, then signals after GL blit/flush;
the host D3D12 queue waits before normalization and signals after its exact
submission. Add a default-compatible source callback at that submission, bound
to the exact allocation rather than the latest cache slot. The state argument
is limited to a private read-only shared alias normalized into a fresh output.
Validate actual descriptor support, checked fence values, precise errors and
partial-handoff retirement; retain all in-flight texture/fence ownership
through resize and shutdown. Queue waits have no CPU timeout, and callback
delivery requires polling. Qualify repeated pixel controls plus lifecycle and
failure behavior before adopting the GPU fence path.

Runtime implementation is deferred beyond this S0 repin. `Existing` remains
the default; Both is a completion diagnostic, not the proposed GPU fence path.
GL state custody, accessibility and hardware/registry release gates retain
their separate scope. This documentation adds neither a pixel fix nor a
release acceptance claim.

### 2026-10-06 supplier hardware follow-up

The active-session preflight changes are pushed: Weld `b5cf043` and Scry
`9c41e2d`. Eight mocked session cases pass in each repository. Weld hardware
[run 37530088110](https://github.com/merely-made/wgpu-weld/actions/runs/37530088110)
passes RADV, M4 and Intel; its NVIDIA job is queued. The earlier four-host
`65d057d` parity receipt remains scoped to that source.

The first Scry RADV rerun exposed a real WPE main-thread assertion: libtest
constructed WebKit on a worker. Scry `d23ba45` changes the native integration
binaries to run on the process main thread. `97b7579` additionally refuses
worker-thread construction before native initialization, with a typed error
and an actual-constructor regression. At that exact source,
[run 37533331164](https://github.com/merely-made/wgpu-scry/actions/runs/37533331164)
passes the worker-refusal regression, RADV imported-pixel gate and page-input
gate. The NVIDIA battery is queued.

Both Macs pass the capture-size/DPI expectation unit test now wired into the
hardware workflow. This is the size test, correcting the earlier reference to
a capture-counter test. Native cadence remains failed: Intel observes four
base portrait frames against five required; M4 observes three against five,
and two final portrait resize frames against three. Source diagnostics are
retained with unchanged acceptance thresholds in Turnstone's
`docs/receipts/browser_scry_windows_20261006/`. These failures do not establish
an importer defect or qualify the next release. Fresh passing Mac capture and
queued Windows execution remain required, followed by exact-source package,
tag and registry-only consumer qualification. No publication occurred.

### 2026-10-06 direct consumer input finding

The first direct Turnstone Weld find/zoom run passes after fixing the product
command target: Workbench A owns controls while graph selection remains B.
A real geolocation fixture then exposes a shared-adapter input seam: the pinned
and current `weld-engine/src/welding_0_15.rs::map_pointer` reject mouse pointers,
while Turnstone's winit path supplies richer PointerEvent to preserve modifiers
and held buttons. Its keyboard mapping sends raw key events without CEF's
separate CHAR event. Converting to legacy MouseEvent would lose those fields.
Turnstone qualifies a narrow native mouse/character bridge around the same
producer; the adapter retains owned-frame and ordered-event translation.
Actual lowercase typing exposed a second distinction: CEF CHAR requires the
character code rather than the virtual key used for raw down/up. Corrected
two-page alpha/bravo input, native find, requested zoom (Partial), real permission
denial/callback navigation and zero-producer teardown pass in the Windows
consumer receipt. Scry's two-page input/current-pixel, cookie, resize,
reconstruction and separate-process restart runs also pass at browser commit
`a383cdd`; the receipt remains frozen under
`Code/testing/turnstone/receipts/browser_scry_windows_20261006/`.

The subsequent current-main merge preserves the stable Burn dependency graph
and qualifies the browser again at Turnstone `7176581`. Its
[integration receipt](https://github.com/merely-made/turnstone/blob/7176581a86d77a516717db5862cb65e1240b357c/docs/receipts/browser_main_integration_20261006/README.md)
records a locked combined build, 83 passing focused browser tests and all four
passing native scenarios on one fingerprinted executable. Mere's new
`3d1cdacc` pin has identical Inker/surface-api trees to the earlier pin; only
Cargo.toml/Cargo.lock differ from the prior application qualification inputs.
The older broad-suite network sync-round failure, which passed in isolation,
remains recorded at its original source. This is not a clean full-suite claim.
The follow-up belongs to Mere's shared adapter and requires both mouse/text
contracts and the actual consumer fixture before removing that bridge. This
finding does not change the producer hardware or registry release claims.

The next Servo consumer is a real process-owned browser composite: select an
immutable upstream Servo source, retain one event loop with per-view ordered
delegates, state profile support explicitly, import on the host device with
GL frame-origin handling, and prove input/resize/teardown. The existing Graft
importer and a split navigation/message merge do not supply that composite.
Turnstone's broader Mere integration remains held at its reviewed boundary.

### 2026-10-06 bounded supplier repairs

Mere's shared Weld mouse/CHAR repair is committed as `7b6618c2` and reachable
from main. The direct adapter passes eleven feature-enabled tests, including
five dispatch regressions, and three feature-disabled tests. It preserves raw
key codes and emits text separately using actual character codes. Mouse
PointerEvent retains changed buttons, held buttons and modifiers. These unit
receipts do not remove Turnstone's qualified bridge until the exact consumer
graph and native scenarios pass. Cargo rejects a different revision of the
same Git repository as a patch source; an adapter-only repin would otherwise
introduce a second Inker type family. The consumer follow-up must preserve one
family without silently advancing Genet, Knot or the held graph-semantics lane.

Mere `69cb3921` adds an overrideable ordered `GraftSurface::poll_web_event` and
forwards it unchanged. Its four tests pass, including mixed-kind callback order
with legacy polling forbidden in that fixture. A real Servo host supplies the
FIFO. Mark selected one explicitly named, configurable Servo profile shared
by its views in the process, matching upstream's process-global options.

Scry `f952abc47d3d12b15530a958277df76f2e8eac2b` fixes status-only
ScreenCaptureKit callbacks evicting the pending image. Its two ownership tests
pass and restoring the old overwrite rule fails the custody control. Exact
hardware [run 37553214645](https://github.com/merely-made/wgpu-scry/actions/runs/37553214645)
passes RADV and compiles the Mac callback; both Macs pass the helper and size
tests. Mac native acceptance still fails: Intel base delivers/consumes three
Complete frames and startup resize two; M4 base passes five, startup resize
delivers/consumes two against three required. Complete frames are no longer
lost to status-only callbacks. Remaining scarcity needs fixture activity and
native capture-delivery evidence; changed thresholds or importer blame are
unsupported. See `wgpu-scry/docs/receipts/mac_sample_retention_20261006/` for
the exact source, local tests and earlier failed controls. No release is
qualified by this repair alone.

Opt-in page telemetry at `550b9fb` then shows both Mac fixtures hidden, with
animation-frame counts and CSS animation clocks stopped while timers advance.
The host window reports visible and unminimized. Headed focus (`36c8888`) and
Metal/browser layer-order (`6143ed7`) trials preserve the original thresholds
and both fail the ordinary Mac battery. The latter
[run 37555489592](https://github.com/merely-made/wgpu-scry/actions/runs/37555489592)
passes RADV; M4 base passes five and resize delivers eleven with two startup
frames, while Intel base delivers two and resize twelve with two startup
frames. The page remains hidden in their separate diagnostic followups.
Scry `2c3ebd2` restores the demo source exactly to `550b9fb`, retaining custody,
opt-in telemetry and build guards while removing the unproved runtime probes.
Fresh visible advancing Mac capture and NVIDIA execution remain release gates.
The restored source's macOS tests (`37555841449`), wgpu matrix
(`37555842648`) and Linux tests (`37555841596`) now pass. The Mac source blob
is exactly `301ef4608d47b06f0c735a278f25da34658e28a8` at both `550b9fb` and
`2c3ebd2`; successful CI does not supersede the native Mac failures. NVIDIA
job `112580634919` remains queued in the failed-probe hardware run.

Weld `b5cf043` hardware remains green on RADV/M4/Intel, with NVIDIA job
`112496930340` queued. Its earlier matrix run `37530088138` failed formatting
job `112496970310` on Rust 1.97.1. Dedicated formatting commit `8ac21cc1`
adds only 148 trailing commas across 18 Rust files; blame metadata `caaf07f6`
and the qualification receipt are pushed at `2d9695b0`. Fresh exact-head
[matrix run 37565195678](https://github.com/merely-made/wgpu-weld/actions/runs/37565195678)
passes formatting, all nine OS/wgpu rows and all three platform demos on
Rust 1.97.1. Dependencies and runtime behavior are unchanged. Package,
Rust 1.92 MSRV, claimed-host hardware and registry-consumer qualification
remain separate gates; the earlier hardware receipt is scoped to `b5cf043`.

Graft `01f3c9f` supplies the importing rendering context to upstream Servo and
clears unconsumed prior paints before each pre-present import. Both exact-source
adapter checks pass against Servo `1d44e5dd6a8b64c02f9dbf7fcbdf4ebdd0740019`
with `wgpu-30,servo`, supplier Rust 1.97.1 and the stable Graft target. This is
typed proof. Graft `95bab7e` additionally lets the winit donor select wgpu 30
and builds Servo's ANGLE DLLs through Windows `no-wgl`; its adapter source is
byte-identical to the consumer pin. Actual native import and matching DLL
construction/staging, consumer input/orientation/resize/close-reopen and full
process shutdown remain open. See
`wgpu-graft/docs/receipts/servo_present_hook_20261006/`.

### 2026-10-06 current-stack coordination and accessibility

Turnstone's U9 holds its final repin until WS4 is pushed and one tested set
moves Knot, Redshank, then Turnstone. Fresh published Mere `5919dc64` contains
R0–R5, but local R6 `1d87808a` is not yet an ancestor. Identity's Knot candidate
`f68af0dc` pins Mere `ea74604b`, likewise without R6; its dirty seed lane is
owned separately. Older compatibility revisions remain scoped qualification
inputs. No independent Turnstone pin landing supersedes this coordination.
The current Genet decoder owner repair is independently published as
`965b64e206a47d1c8808472de9aa461233638768`, directly atop `90c5ef50`, after
three meaningful codec tests and six-file preservation guards. Current Mere's
immutable Genet pin `d851a9db` does not acquire that repair automatically.
The later remote refresh finds Mere `fde06dc0` and Knot still `6cb57f10`;
Mere R6 remains absent. Mere's published composition brief now records
AC1–AC5 and U15's shared-helper/E1 assignment to the unusual-protocols lane,
and its smolweb plan records U16's Smolweb/Micron projection assignment there.
Published Turnstone `032463a` has not yet received these records. This supplier
lane provides browser-specific exports/actions for that helper; AC6's future
cross-process paint-list and accessibility channel remains research.

U2 prioritizes browser accessibility on Windows, macOS and Linux. Each foreign
surface needs an original AccessKit subtree, lifetime and bounds/focus mapping,
and action ownership by `(TreeId, NodeId)`. Current Turnstone action routing
ignores `target_tree`. Pinned Servo `1d44e5dd` exports AccessKit trees but lacks
a public action-forwarding method; Servo 0.7 provides
[`Servo::forward_accessibility_action`](https://github.com/servo/servo/blob/aac43a3f31a259f04a574f5ec4e959c943ad7cc7/components/servo/servo.rs#L1120-L1131),
whose exact downstream DOM handler currently executes only Click; Focus,
text/value, selection and scrolling fall through, with no typed result. Its
producer chain also forwards nodes with empty action masks, without Click or
child-action advertisement. Native invocability therefore needs a distinct
supplier gate even for the action its public bridge can execute. Its
coherent Surfman/ANGLE migration now has an accessibility reason without
closing the complete action gate. Scry/Weld semantic
export and control are separate supplier work. Scoped pixel/native receipts
cannot establish UIA, NSAccessibility or AT-SPI assistive acceptance.

### 2026-10-06 compatible consumer qualification

Turnstone now removes the local Weld input bridge using compatible Mere
`db4ee312`, Woodshed `b613fc55` and Knot `91cb44a2`, retaining Genet
`69a2383b`, one Inker family and wgpu 30.0.1. The locked Scry/Weld production
build, 83 distinct focused tests and all four fresh Windows native scenarios
pass on executable SHA-256
`b7bfd160ceab9710810b1993ac1a98eef04984fed670ffa9c9203ad91da861bb`.
This closes the earlier shared-input consumer gate. Raw source/scenario/runner
bytes and completed evidence are archived in Turnstone's
`docs/receipts/browser_supplier_integration_20261006/`; later Servo changes
cannot retroactively qualify this phase or alter its inputs.

The three compatibility revisions are reachable from published main through
Mere `392630bb`, Woodshed `06c2b13c` and Knot `6cb57f10`. Their owned collision
worktrees and temporary branches are removed. Current primary source trees
and concurrent unpublished work are preserved; these commits do not promote
the held graph-semantics lane.

The actual Turnstone Servo source now retains the named process profile,
ordered native delegates and imported texture custody. The full
`scry,weld,servo` build and native gates are in progress. The exact ANGLE DLL
pair, actual owned root/CEF child module observations and fresh Scry/Weld
reruns on that binary are required before claiming runtime coexistence. Servo
effective zoom, HiDPI scale projection, physical keyboard/IME and richer
browser operations retain their individual gates. Package/MSRV/feature-row,
claimed-host hardware and registry-only release qualification stay separate.

### 2026-10-06 upstream currency and combined-graph blocker

Live upstream [Servo 0.7.0](https://github.com/servo/servo/releases/tag/v0.7.0)
was released October 5; [0.6 LTS](https://github.com/servo/servo/releases/tag/v0.6.0)
was released September 29. The current integration source `1d44e5dd` is an
August 15 commit on the 0.5 release branch, with two release-branch commits
outside the later release ancestry. The 0.7 migration changes Surfman
0.13 to 0.14, mozangle 0.6 to 0.7 and ipc-channel 0.22 to 0.23. Graft's
rendering-context boundary exposes Surfman types, so a simple Servo repin
introduces a concrete type mismatch. This is an adapter/native migration;
Turnstone's Rust 1.98.1 already exceeds upstream's 1.97.1 toolchain.

The shared wgpu 30.0.1 row is current. CEF 151 is three Chromium majors
behind the current [CEF 154 binding release](https://github.com/tauri-apps/cef-rs/releases/tag/cef-v154.4.0%2B154.0.33).
The WebView2 Rust binding 0.39.1 is current independently of Microsoft's
installed runtime and SDK versions. Refreshing CEF requires the matching SDK,
subprocess/sandbox packaging, imported pixels and native operation gates;
refreshing Servo requires a coherent Surfman/ANGLE graph and its own hardware
and real-consumer receipts. Neither refresh inherits an older receipt.

The first Turnstone three-engine build exposed an existing dependency
collision rather than a missing top-level Servo feature. Genet `69a2383b`
enables fontsan 0.7's default `woff2`; upstream Servo explicitly enables
`libz-sys,wuff`. Cargo unifies both decoders and fontsan's exactly-one guard
rejects the graph. Servo 0.7 has the same edge, so upgrading does not resolve
it. Turnstone retains the failed build and exact inverse feature tree. A
bounded Genet compatibility change `679d8314` passes valid WOFF2 decoding
with its NKo glyph retained, malformed-input rejection and SFNT-identity
checks. The sanitizer function stays unchanged. Published maintenance pins
Mere `edf175f9`, Redshank/Woodshed `24f196f4` and Knot `211ff57a` carry this
same source family without changing browser adapter bodies. Independent
parsed-lock comparisons preserve existing registry versions/checksums and
identify only the intended decoder-provider and Git source changes. The real
locked Turnstone `scry,weld,servo` Windows metadata now resolves with one
fontsan `libz-sys,wuff` provider, one Mere/Inker/Genet family and one wgpu 30
device family. Bevy reflection separately retains `wgpu-types` 27.0.1;
there is no second `wgpu`, `wgpu-core` or `wgpu-hal` family. The following build exits 101: `quinn-proto`'s rustc reports a 2 MiB allocation
failure and status `0xc0000409`. Its transcript/result remain a failure
receipt; resolver and source checks do not qualify compilation or native
behavior. A serialized one-job retry has a separate gate. See the
decoder compatibility receipts (`Code/testing/turnstone/receipts/browser_supplier_integration_20261006/fontsan-compatibility/qualification-summary.json`).

Upstream `WebView::paint` renders without presenting. Both the Turnstone host
and the corrected winit donor explicitly present through the importing context
before taking the texture. The earlier donor native build passes compilation
but predates that call and remains diagnostic. Corrected-source checks pass
on default wgpu 29 and native wgpu 30. The actual native smoke exits 101 before
a verified pixel: Surfman 0.13's preservation blit reports GL_INVALID_OPERATION.
The bounded same-binary backtrace reproduces it through the import context's
present call. Both runs load the exact native-build ANGLE DLLs. The later
raw-swap control also fails with the same GL error and no importing context
in its stack, reproducing the preservation failure without the importer.
A narrow no-preservation swap change is assigned, retaining GL synchronization
and frame custody. Its fresh native wgpu 30 smoke passes with exit 0 and 49
GPU-imported frames: initial `[23,97,181,255]` at 1024×600, then
`[221,79,54,255]` after a click and resize to 960×640. Actual native ANGLE
paths/hashes are observed and no CPU fallback qualifies. The changed-source
default wgpu 29 check also passes. Tested supplier source and native receipts
are pushed as `dec11bbd2c9c8676e66987fb6ca32cd4ae6310eb`; documentation-only
`79261674fa1eaf8f31383eca15e147028838e40b` follows it with identical compiled
source/manifests. Fresh required CI checks are not yet confirmed green. This donor
uses `process::exit`, so full shutdown, orientation, text, two-view host and
accessibility acceptance remain separate. The current Windows adapter constructor requires DX12; lower-level
Vulkan import facilities do not establish a runnable Servo adapter route.
Matching native-build ANGLE outputs, PE imports and actual loaded-module
identities remain required. Typed-check DLL hashes cannot substitute for
those runtime observations.

### 2026-10-07 current Servo migration (Windows supplier qualified)

The renewed current-dependency instruction migrates the published diagnostic
checkpoint `e1fc5e6` to official latest stable
[Servo v0.7.0](https://github.com/servo/servo/releases/tag/v0.7.0), released
October 5, at immutable revision
`aac43a3f31a259f04a574f5ec4e959c943ad7cc7`. All ten Servo declarations across
nine adapter/demo manifests and both root/Iced locks use that one source.
Matching resolved dependencies are Surfman 0.14.0, mozangle 0.7.1, IPC 0.23.0,
SpiderMonkey wrapper 0.26.4, AccessKit 0.24.1, and fontsan 0.7 with wuff.
The obsolete Surfman `chains` feature is removed because 0.14 enables it
unconditionally. Six demos map 22 renamed Servo mouse-button sites while
preserving framework values; adapter/core Rust rendering code is unchanged.

Eleven separate Windows typed rows pass: core wgpu 28/29/30 + Surfman,
default winit donor29, Xilem, GPUI, Bevy, Blitz, egui, Slint, and isolated
Iced28. The wgpu 30 native donor build and GPU initial/click/resize smoke pass
with exact completed-build ANGLE DLLs, PE imports, actual loaded-module hashes,
and all 84 raw inputs archived. The donor exits through `process::exit`; full
process-root teardown is outside that gate. GPU synchronization remains default
`Existing`, PreserveBuffer::No is retained, and prior failures/raw receipts keep
their original identity. The [current supplier receipt](https://github.com/merely-made/wgpu-graft/blob/4c1631fb397366194e04f56ba86c5575ae71d988/docs/receipts/servo_current_20261007/README.md)
records commands, source/archive/artifact binding and the observed pixels.

Read-only formatting still fails on 138 existing root paths and the Iced demo;
changed-file normalized comparisons prove only the reviewed enum/comment edits.
Fresh CI and Linux/macOS runtime qualification remain open. Turnstone owns the
current consumer repin/host gates; Weld owns the separate CEF migration.
Accessibility trees/actions, intermittent default reopened-view reliability,
U9/current-stack acceptance, and version/tag/registry releases remain separate.
The source checkpoint and exact-installation documentation follow-up retain
separate identities, with the latter pointing to the qualified source commit.

### 2026-10-07 Servo GPU ordering diagnostic checkpoint

The additive `DiagnosticGpuSync` policy and
`ServoWgpuInteropAdapter::new_with_diagnostic_sync` expose producer completion,
normalization completion with a configurable exact-submission wait, and both
controls. Existing constructors retain `Existing` as their default. The fallible
import getter propagates diagnostic failures so the host can retire the surface.
This is an owner diagnostic checkpoint; the default import behavior is unchanged.

The source trace found a cached shared GL/DX12 allocation whose producer blit
normally omits completion before wgpu normalization, followed by asynchronous
normalization without an explicit wait before the next shared-source write.
The [supplier receipt](https://github.com/merely-made/wgpu-graft/blob/4c1631fb397366194e04f56ba86c5575ae71d988/docs/receipts/servo_present_hook_20261006/README.md)
separates this ordering gap from the still-unproved cause of the white reopened
Servo view. Six fresh-profile controls used the same Turnstone executable:
`Existing` passed one of two pixel reviews, with the other reopening view A white;
producer-only and normalization-only each passed once; `Both` passed twice.
All six exited normally with final producer, frame-cache, and view counts zero.
Scenario/title assertions remained positive in the failed pixel run, so they do
not replace the capture review. The bounded samples establish neither a default
fault fix nor a causal explanation.

Windows typed checks passed for core `wgpu-28,surfman`, core
`wgpu-29,surfman`, and adapter `wgpu-30,servo`. Native controls used the archived
preformat source. Before the initial diagnostic source checkpoint, the only
subsequent change formatted the new poll expression; byte-preserved preformat input and full-file rustfmt-normalized text
equivalence are recorded, followed by fresh passing checks for all three rows.
Whole-workspace `cargo fmt --all -- --check` still fails on the retained formatting
debt across 138 reported paths; the new formatting hunk was corrected without
applying the unrelated changes.

CI run `37578874532` on the Git diagnostic checkpoint `9ccccf9` then found
unused private helpers in the Linux and Windows core wgpu 28 rows with GL and
surfman omitted. Matching helper feature gates correct that warnings-as-errors
failure. Seven Windows rows now pass with `RUSTFLAGS=-D warnings`: core
28/29/30, GL-only 30, and surfman 28/29/30. Only two private-helper cfg attributes
changed; Windows GL/surfman retains the same bodies. The
[correction receipt](https://github.com/merely-made/wgpu-graft/blob/4c1631fb397366194e04f56ba86c5575ae71d988/docs/receipts/servo_present_hook_20261006/sync-diagnostic-cfg-fix-check-results.json)
records hashes and commands. Fresh cross-platform CI remains required; these
checks add no native evidence to the archived preformat controls.

This checkpoint accepts no accessibility gate, U9 coordinated consumer landing,
production default change, crate release, or broader platform qualification.
Foreign AccessKit subtree/action integration and the coordinated current-stack
Knot → Redshank → Turnstone gate remain open. The
[postformat checks](https://github.com/merely-made/wgpu-graft/blob/4c1631fb397366194e04f56ba86c5575ae71d988/docs/receipts/servo_present_hook_20261006/sync-diagnostic-postformat-check-results.json)
and [same-binary comparison](https://github.com/merely-made/wgpu-graft/blob/4c1631fb397366194e04f56ba86c5575ae71d988/docs/receipts/servo_present_hook_20261006/turnstone-sync-diagnostic-comparison.json)
retain the exact evidence boundaries.

### 2026-10-05 source audit and next gates

The source audit inspected local source, tags, and retained receipt records.
The orchestrator then read the current registry and GitHub workflow results;
it did not rerun native hardware. The recorded September
registry proof (`33916390001`) qualifies the released triplet above. It does
not qualify later source changes or an application that uses those libraries.

A separate fresh registry read by the Turnstone orchestrator on 2026-10-05
confirmed latest stable versions `grafting` 0.6.0, `grafting-frame` 0.1.0,
`scrying` 0.7.1 and `welding` 0.14.1 through the crates.io package API. This
confirms publication state, not a rerun of the earlier hardware receipts.

- Graft `main` is `403a30c2fab39c573d1eebb57a0995e2c3347ff1`; the
  `grafting-v0.6.0` tag peels to
  `816f3e7857afee863200e1c25b300c43b1532aae`. The manifest still says
  `0.6.0`, but `grafting/Cargo.toml` now depends on `grafting-frame` and
  `grafting/src/lib.rs` exposes its neutral custody vocabulary. Treat this as
  post-release source, not the exact registry 0.6.0 package. The new package's
  publication receipt is recorded above; Scry/Weld adoption, importer
  conversion, and the proposed breaking 0.7 cleanup remain open.
- Weld `main` is `65d057def7db2b5034add6e316cbd51d97c163a1`; its manifest
  says `0.15.0`, while the latest local release tag is `welding-v0.14.1`
  at `c7b7b4c52138643e22580a918542e8e036a0b24a`. Required owned frame
  delivery and ordered caller-id script/cookie completions have landed.
  The earlier parity run `33935649650` at `4784d07` was cancelled. Fresh
  [parity run 37205146754](https://github.com/merely-made/wgpu-weld/actions/runs/37205146754)
  at the current `65d057d` head passed NVIDIA, M4, Intel and RADV. This closes
  the old pending NVIDIA parity gate. Hardware run `37197779933` passed
  NVIDIA and both Macs but stopped RADV before product execution because its
  preflight hardcoded an expired logind session ID.
- Scry hardware run
  [37210994529](https://github.com/merely-made/wgpu-scry/actions/runs/37210994529)
  at current `99c0a9d` passed Windows and M4. Intel passed nine of ten gates:
  base capture cadence produced three complete frames against the required
  five, while resize passed. That acceptance failure does not identify its
  cause. RADV also stopped at the expired-session preflight. Scry and Weld
  now have local preflight patches that enumerate the runner user's sessions
  and require an active Wayland session for that UID; eight mocked acceptance
  and refusal cases passed in each repository. A real RADV rerun is still
  required. Scry's new capture-counter unit test also needs a native Mac run;
  the hardware workflow does not execute it.
- Mere's opt-in direct `WeldingSurface` adapter is implemented in
  `mere/crates/inker/engines/weld-engine/src/welding_0_15.rs`. It retains owned
  frames and projects ordered completions using the exact surface config.
  Runtime/bootstrap, profiles, host import, and app policy remain host-owned.
  Its reviewed Weld pin is `4784d07`; Turnstone currently pins `65d057d`.
  Align package identity before adopting it, then retain app-specific limits
  for winit input, native dragging, find selection, and zoom readback.
- Graft's Servo adapter supplies rendering and interop, not a complete browser
  producer. `mere/crates/inker/engines/graft-engine/src/producer.rs` still
  delegates through the host's `GraftSurface` composite and merges separate
  navigation/message polls. A real host must provide an ordered event source
  and explicit capability truth before claiming a unified browser contract.

**Next library release done-conditions:** choose and version the exact public
source; rerun declared-floor, OS/wgpu, ownership/failure, and platform-demo
gates; obtain fresh headed receipts on every claimed host; package and tag the
same source; repeat the registry-only four-host proof with the new versions.
The existing release stop conditions continue to apply. A unified neutral
browser contract is a separate claim and still requires its consumer proof.

**Application consumer gates:** Turnstone's Windows Weld consumer adopts the
shared version-pinned adapter, preserving ordered script/cookie completions
and owned-frame custody. The host validates each envelope and imports every
paint on its existing device. A narrow mouse/CHAR bridge remains until Mere
closes its shared input gate. Unsafe native DevTools stays refused; correlated
hosted capture, popup-widget composition, downloads and inspection remain
separate slices. The bounded Windows Scry and Weld factory/input/profile/find,
requested zoom/permission/teardown scope has native receipts. Servo still needs
a real process-owned browser producer, factory and registration. These
application gates inform practice and the combined-demo milestone; they do
not reopen the completed September package release. Track implementation in
`turnstone/design_docs/archive_docs/2026-11-02/2026-08-03_user_agent_taxonomy_plan.md`.

### 2026-10-05 B1 Windows Scry consumer source findings

Turnstone now has local Windows Scry factory, registry, input, and owned-frame
import changes. These are source implementation findings; full native consumer
qualification remains gated on cookie retention and current captured pixels.
The receipt home is
`Code/testing/turnstone/receipts/browser_scry_windows_20261005/README.md`. Earlier
compile and diagnostic receipts remain separate from full native qualification
and do not expand the released triplet claim. Initial two-page captures and
distinct-fence counters establish bounded construction/paint evidence; later
unassisted timer-driven progression and zero-resource close assertions are
recorded below. The latest full and separate restart scripts complete without
external repaint; bounded DOM input, owner selection, switching, resource
teardown and saved pin/localStorage/text restoration pass. Cookie and pixel
failures prevent full consumer acceptance.

- **Fence scope is per producer.** Scry 0.7.1's D3D11 capture signaler starts
  its counter independently for each capture context
  (`wgpu-scry/scrying/src/windows_capture.rs`, `D3d11FenceSignaler::signal`).
  A single fence shared by two producers could therefore satisfy a wait for
  one page with the other page's signal. Turnstone's
  `src/shell/scry.rs` creates a dedicated `Dx12FenceSynchronizer` for each
  producer and retains that same Arc in its wrapper and node importer. The
  outer Inker frame's borrowed fence identity/value must match the selected
  importer and native payload. Simultaneously live producers need distinct
  fence identities in the headed proof; handle identity is diagnostic and may
  be reused after close.
- **Mouse input is an adapter boundary.** The pinned Inker Scry adapter lowers
  a mouse `PointerEvent` into Scry's portable pointer path, while WebView2's
  native `SendPointerInput` accepts touch and pen. Turnstone's local wrapper
  routes mouse events through Scry's `send_mouse_input`, preserving changed
  buttons, held buttons, modifiers, and leave/cancel behavior. Touch/pen still
  use the existing pointer path. This host workaround does not qualify other
  hosts or change the published Scry API; an owner-side adapter correction is
  a separate slice.
- **Keyboard dispatch must return to the host event loop.** The published
  Scry 0.7.1 Windows keyboard helper submits CDP `Input.dispatchKeyEvent` and
  blocks while pumping thread messages with `DispatchMessageW`. Turnstone's
  scenario text input calls it inside a winit event handler. The initial
  two-page capture/count guards passed in the subsequent native run, but the
  input-stage capture never arrived; the stopped run is retained in
  `Code/testing/turnstone/receipts/browser_scry_windows_20261005/native/aborted.json`.
  Nested message dispatch is a concrete source seam consistent with that
  stall, rather than a captured native stack diagnosis. Turnstone's local
  `src/shell/scry.rs` now queues keyboard CDP commands per producer, with
  one request in flight and a completion callback through the already-locked
  native `webview2-com` 0.39.1 binding. Callbacks only record completion through
  Weak queue state; normal host polling submits the next command, without a
  nested message pump or dispatch from inside the callback. The queue preserves
  raw-key-down, character, and key-up completion order; asynchronous submission
  order alone would not prove processing order. Dispatch/completion errors or
  a two-second in-flight deadline retire queued commands and surface on the
  next fallible acquire/send. Pure regressions cover input parameters,
  completion ordering, timeout/failure retirement, and Weak teardown. The
  latest callback source compiled, and all five keyboard regressions passed
  within the 48 passing Shell tests; 15 Inspector tests also passed
  (`shell-tests-final.log` and `inspector-tests-final.log` in the receipt home).
  This did **not resolve or qualify native progression**: the callback
  executable, SHA-256
  `9221c083785fddf15c0a00347714532a0323e587682d3922496c1d64e95e30b0`,
  again reached the initial two-page capture but produced no input checkpoint
  after more than six minutes. The stopped run is retained in
  `Code/testing/turnstone/receipts/browser_scry_windows_20261005/native-nonblocking/aborted.json`.
  That stopped run did not establish its native stack or root cause. The
  subsequent loop trace below measures a consumer wake boundary; blocked COM
  and capture/occlusion are not established. Ordered DOM text without external
  intervention, current pixels after interaction, input, teardown, and restart
  qualification remain pending. This host adaptation changes neither the
  published Scry API nor any repository dependency pin.
- **Producer availability needs a host wake hook.**
  `Code/testing/turnstone/receipts/browser_scry_windows_20261005/native-loop-trace/`
  records native focus and mouse down/up returning, followed by completed
  render, accessibility update, and `trace-after-input-click` checkpoint.
  Further redraw callbacks then stop. `wait-chain.json` reports `cycle: false`;
  this is not a native stack diagnosis or evidence of blocked COM. A repaint
  to the uniquely named owned Turnstone product window resumes the remaining
  steps, ordered CDP `alpha`, and `RESULT ok`. This is an **intervened
  diagnostic**, not native acceptance. The first repaint probe targeted the
  private capture `Static` HWND returned by `Process.MainWindowHandle`;
  `owned-windows.txt` and `redraw-product-window.json` retain the corrected
  product-window target and intervention. The measured boundary is consumer
  window scheduling/wake, rather than a proved blocked native input call.
  Turnstone's retained deadline wake/redraw fallback now has three passing
  standalone timer regressions and 51 passing targeted Shell tests, including
  those three cases (`surface-poll-standalone-tests.log` and
  `shell-tests-wake-final.log` in the receipt home). The deliberately broken
  reset-on-every-event control fails the early-wake regression as expected
  (`surface-poll-reset-positive-control.log`). This distinguishes an independent
  retained deadline from a timer continually postponed by unrelated events.
  The fresh `native-wake/` full scenario completes normally **without external
  repaint**, but its final result is **`RESULT fail`**, not B1 acceptance.
  `source-manifest-wake-first.json` preserves that source and executable
  SHA-256 `1a1a2dc8fb512bd635984b3caba2618ea6273f687f55ab91fbd0ec66a44095ee`.
  Native frame/import/wait, custody, and teardown assertions advanced through
  all stages; `native-wake/closed.surface-frames.json` records zero live
  producers, cached frames, and importers. The strong fixture also exposed
  missing Enter carriage-return activation (`clicks=1`, expected `2`), missing
  cookies after reload/reconstruction while localStorage text/markers persist,
  and scenario selection through `OpenAddress` reloading an old page instead
  of selecting it. This remains a historical failed diagnostic. The latest
  result and repaired input/owner boundaries are recorded below; cookie and
  presentation gates remain open. Successful scheduling and teardown
  progression do not waive those product gates.
  The concrete trio/Inker integration requirement is a producer event-loop wake
  hook for frame, event, and completion availability, so host progress does not
  depend on paint coalescing or continuous polling. This belongs at the
  producer/adapter-to-host seam; Graft's resource importer retains its existing
  device/import ownership boundary.
- **Owned custody and every paint are retained.**
  `turnstone/src/shell/surface_frames.rs` validates the surface envelope
  against its owned DX12 payload before import and retains the imported
  texture on the host device. Fresh allocations wait through Scry's importer;
  an unchanged source/epoch/metadata reuse explicitly waits on its new producer
  fence before sampling. A failed owned-frame operation clears the cached
  texture. Replacement/close removes the producer, cached texture, and node
  importer with the synchronizer retained through disposal. Legacy Weld
  callback copying/import remains separate. Local regressions cover custody
  refusal/drop and mocked repeated-allocation waits. The unassisted failed
  native run above advances frame counters and zero-resource close checks;
  full product qualification still requires native cookie persistence and
  continued current pixels on both producers. Current
  WebView2 capture allocates a new texture per paint, so native frame/import/wait
  counters qualify that path rather than replacing the reuse regression.

**Latest bounded Turnstone result, 2026-10-05.**
`Code/testing/turnstone/receipts/browser_scry_windows_20261005/source-manifest.json`
binds 152 source/fixture inputs to executable SHA256
`a245130a4becccd35c81c78a5108a2a74d0e980fa52744937711f4e678421948`.
The `native-clipped/` full script completes without external repaint and fails
only four cookie assertions: B in-place reload, A reconstruction, and reopening
both closed pages. DOM input reports alpha/bravo and two activations (pointer
plus ordered CDP Enter); wheel/reset and sibling-preservation, pane resizing,
engine switching and capability refusal assertions pass. Closing both pages
records zero live producers, cached frames and importers. Workbench commands
follow their active member independently of graph selection; normal tab presses
use painted, cell-clipped hit rectangles. All 18 current Workbench tests pass,
including the long-title collision regression. Locked all-target default and
combined `scry,weld` checks pass. Earlier targeted Shell/Inspector runs passed
51/15 tests; there is no new full-suite success receipt.

`native-restart/` runs in a separate process with the same executable, profile
and origin, without reseeding or toggling content. Engine pins, two restored
cells/producers, localStorage markers and saved text pass. Its two cookie
assertions fail. Native CookieManager reads correlated across in-place reload
and the exact profile-store behavior are the next Scry/host boundary evidence;
the backend root cause is not established.

Manual review in `visual-review.json` detects additional presentation failures:
B's body shows an older click count than its current title/DOM assertion; A's
body shows scroll 285/wheels 1 after current DOM reset 0/wheels 2. Both reopened
tiles are blank in the final full-run capture; B is blank in the first restart
capture and appears later. Positive matching frame/import/wait counts and
distinct fences do not prove current pixels. Correlating native captured,
imported and composited images with the current page generation is a Scry plus
host adapter/compositor gate, with no proved cause yet. The producer wake hook
above also remains a reusable integration requirement. **B1 stays open.**
Turnstone's combined build uses Git `welding` 0.15.0 at `65d057d`, whereas Scry
and Graft are registry 0.7.1/0.6.0 through the existing Mere pin. This is not
the registry-only stable welding 0.14.1 release-consumer gate. RADV reruns,
Intel capture cadence, the new Mac counter-unit headed receipt and exact-source
package/registry-consumer gates remain separate; no release/workflow was
dispatched by this consumer lane.

Supplier review finds a concrete Scry 0.7.1 capture freshness defect: arrival
notifications are coalesced by marking all seen, but acquisition dequeues one
sample from the two-slot frame pool. The newer sample can remain unread if
painting stops. The bounded Scry owner fix drains the pool while retaining the
newest sample and closing superseded custody. All five focused Windows capture
tests pass, including the broken single-dequeue positive control; exact source
hash and command are in Turnstone's `supplier-scry-freshness.json`. A new
exact-source native consumer must qualify Scry commit `39818a7`. Only its source,
Windows plan and scoped index hunks are committed; the baseline Scry
audit/preflight WIP remains outside that commit because initial hunk ownership
is uncertain. This is consistent with the stale images,
not a proved explanation for all blank tiles. Turnstone commit `529d839`
retains the frozen published-0.7.1 receipt and pins. Mere's capability correction
has since landed at `b6a50a4d` on its own main; Weld's session-discovery repair
is committed locally at `b5cf043` with its native RADV rerun still open.

### Assessment snapshot

| Repository | Assessed HEAD |
|---|---|
| `wgpu-graft` | `2df70d69109c0e351cb9436a181c867f6f43efae` |
| `wgpu-scry` | `4aea1af654d507ae3e95c2506f55bc179a0c5c15` |
| `wgpu-weld` | `20577d81d256371ff8a3f3b0b22acd4f5aa95377` |
| `mere` (Inker and adapters) | `b57d2021bac2bb32febfd5b96098384a63ef58a4` |

These hashes anchor the findings, not the eventual release candidates. Each
phase records newer exact commits as it lands.

**2026-09-03. Dirty state:** `wgpu-graft`, `wgpu-scry`, `wgpu-weld`, `mere`,
and `genet` all reported `## main...origin/main` before this plan was written.

**2026-09-03. Published crate state:** crates.io reports `grafting` 0.5.1,
`scrying` 0.6.0, and `welding` 0.13.0. The local manifests are already bumped
to `grafting` 0.6.0, `scrying` 0.7.0, and `welding` 0.14.0.

**2026-09-03. Graft ownership blocker:** `grafting/src/lib.rs:322` documents
that `VulkanExternalImage` consumes `dmabuf_fd` and `wait_semaphore_fd`, but
`VulkanExternalImage` is `Clone + Copy` at `grafting/src/lib.rs:326` and
`TextureImporter::import_frame` still takes `&NativeFrame` at
`grafting/src/lib.rs:459`. The lower-level `VulkanDmaBufImport` path is closer
to the right shape: `grafting/src/vulkan_dmabuf.rs:195` takes the import by
value and `PlaneFdGuard` closes descriptors on error.

**2026-09-03. Weld threading blocker:** `welding/src/surface.rs:528` requires
`CefSurfaceProducer: Send`. `welding/src/linux_cef/mod.rs:119` and
`welding/src/macos_cef/mod.rs:150` have bare `unsafe impl Send` declarations.
`welding/src/windows_cef/mod.rs:154` has a Windows-specific rationale and can
remain if the trait-level `Send` requirement is removed.

**2026-09-03. Weld sandbox blocker:** `welding/src/runtime.rs:231` hardcodes
`no_sandbox: 1`, and `CefRuntimeConfig` has no public sandbox choice.

**2026-09-03. Scry capability blocker:** `scrying/src/wpe_producer/mod.rs:48`
returns a WPE capability struct whose `preferred_mode` and `imported_texture`
still say unsupported, while its reason string describes the working WPE
DMABUF path and `scrying/src/wpe_producer/producer.rs:214` installs those
capabilities into real producers.

**2026-09-03. GTK blocking bug:** the WebKitGTK and WebKit6 CPU snapshot paths
hardcode a two-second timeout at `scrying/src/webkitgtk_producer/capture.rs:35`
and `scrying/src/webkit6_producer/capture.rs:181`, despite comments naming the
configured `frame_timeout`.

**2026-09-03. Adapter contract mismatch:** Mere/Inker's
`SurfaceProducer` is deliberately not `Send`
(`mere/crates/inker/inker/src/surface_engine.rs:870`). Its `WebSurface`
contract already wants an ordered event stream
(`mere/crates/inker/inker/src/surface_engine.rs:942`), but cookies and
script-result APIs are still synchronous at
`mere/crates/inker/inker/src/surface_engine.rs:1003` and `:1035`. Weld already
exposes request/poll pairs for script results and cookies in
`welding/src/surface.rs:930` and `:958`.

**2026-09-03. Registry order gate:** Scry and Weld currently require
`grafting` 0.6.0 from a pinned Git revision while crates.io contains only
Graft 0.5.1. Their packages cannot become registry-only until Graft publishes.
`servo-wgpu-interop-adapter` has its own registry-dependency question and does
not gate the `grafting` crate publication.

**2026-09-03. Feature unification is not a release blocker:** the manifests
document that the newest enabled wgpu row wins, and Graft re-exports its
selected `wgpu` types. A consumer that also names an incompatible `wgpu` gets a
compile-time integration error, not an unchecked runtime mismatch. Clearer
diagnostics remain useful follow-up.

## Phase 1: Graft owned import API

*Landed 2026-09-04 (Progress). The forced Windows demo import-error
condition was not located in source; the new plan carries it.*

Goal: make the safe public API impossible to misuse for consumed native
handles.

Planned changes:

- Add move-only owned wrappers for consumed Linux descriptors, including
  per-plane DMABUF fds and optional semaphore fd.
- Represent shared-allocation multi-plane DMABUF as owned buffers plus
  plane-to-buffer indices so one kernel fd cannot be closed twice.
- Change safe Vulkan import entry points to take the owned frame by value.
- Remove `Copy` from any public type that owns or may own consumed descriptors.
- Represent reusable DX12 resource custody with `Arc<OwnedHandle>` plus a
  separate allocation key for import caches. `OpenSharedHandle` creates the
  imported COM reference without consuming the exported handle.
- Represent Metal custody with a retained Objective-C texture in the safe path.
- Keep raw borrowed/scalar descriptors available under an explicitly unsafe API
  whose docs state who closes each handle.
- Make failure semantics explicit: if Vulkan import fails before ownership
  transfers to the driver, Graft closes the owned descriptors or returns an
  error carrying the still-owned frame. Pick one behavior and test it.

Done conditions:

- Unit tests prove owned fds close once on validation failure.
- A forced Windows demo import error proves cleanup is not skipped by an early
  `?`; the current import-then-close call pattern leaks on that path.
- Linux DMABUF round-trip still passes on a compatible Vulkan host.
- Public docs and changelog describe the breaking API change.
- Scry and Weld can adapt without retaining duplicate fd-close sites.

## Phase 2: Consumer ownership cleanup

*Landed 2026-09-04 (Progress).*

Goal: remove hand-managed descriptor lifetime from producers and demos where
Graft can own it.

Planned changes:

- Update Scry's WPE DMABUF frame handoff to produce the new owned Graft input
  or a clearly borrowed raw descriptor, not a copyable consumed fd struct.
- Update Weld's Linux CEF DMABUF path the same way.
- Remove duplicate manual close logic from demos after ownership crosses into
  Graft.
- Keep producer-side stale-frame eviction closing only descriptors that have
  not been handed to Graft.

Done conditions:

- `cargo test -p grafting`
- focused Scry WPE ownership tests
- focused Weld Linux native-frame tests
- no reachable path closes a descriptor after a successful import handoff

## Phase 3: Weld threading and sandbox honesty

*Landed 2026-09-04 (Progress).*

Goal: make the CEF producer API match the thread-affinity contract hosts
actually need.

Planned changes:

- Drop the `Send` supertrait from `CefSurfaceProducer`.
- Remove `unsafe impl Send` from Linux and macOS producers.
- Keep the Windows `unsafe impl Send` only if its documented proxying rationale
  survives `cargo check` and local review after the trait bound is gone.
- Add `#[non_exhaustive] pub enum CefSandboxMode` with the initial variant
  `UnsandboxedTrustedContent`.
- Add `sandbox: CefSandboxMode` to `CefRuntimeConfig`; the current initializer
  sets `no_sandbox` only when the mode is `UnsandboxedTrustedContent`.
- Carry the same choice through CEF's subprocess entry path; its current
  path-only signature cannot express a process-wide sandbox policy.
- Update README and runtime docs to call Weld a trusted-content embedder until
  a sandboxed mode lands.

Done conditions:

- `cargo check -p welding --no-default-features`
- `cargo check -p welding --features cef-runtime`
- Weld docs no longer imply a sandboxed production process model.
- Linux/macOS producers no longer claim cross-thread movability.

## Phase 4: Capability and timeout repairs

*Landed 2026-09-04 (Progress).*

Goal: make probes and adapters describe actual runtime behavior rather than
hopeful defaults.

Planned changes:

- Record WPE headless as an imported-DMABUF Vulkan path with a fixed native
  render target. Its capability and degradation report must expose the runtime
  resize limit. The current WPE 2.52 headless toplevel remains 1024x768 and
  `resize` returns `Unsupported`.
- Make Scry capability fields one-to-one enough that adapters stop guessing
  about cookies, script, capture, devtools, downloads, popups, drag/drop, IME,
  accessibility, and degradation reasons.
- Fix WebKitGTK and WebKit6 CPU snapshot timeout handling to use
  `frame_timeout`.
- Override GTK producer non-blocking acquisition so Inker does not block and
  discard CPU frames in `scrying-engine`.
- Make Weld's capability probe account for the `cef-runtime` feature, not just
  the target OS.
- Add explicit capability tests for every changed field.

Done conditions:

- Scry and Weld capability probes have tests for feature-off and feature-on
  behavior.
- `scrying-engine` does not block inside `SurfaceProducer::acquire_frame` when
  the producer only has CPU snapshot output.
- Capability rows that are unsupported carry actionable reasons.

## Phase 5: MSRV and packaging hygiene

*Landed 2026-09-04 (Progress). The 1.92 floor was later replaced by the
family MSRV 1.97.1 (2026-10-13).*

Goal: ensure the release can be consumed from crates.io without local checkouts.

Planned changes:

- Declare an MSRV in every published crate manifest. Start from 1.92 because
  the supported wgpu 28 row declares that floor (wgpu 29/30 declare 1.87), then
  raise it only if an exact-version build of a complete publishable feature
  graph requires more. The demo workspace's 1.97.1 pin is not the library MSRV.
- Replace Scry and Weld git-rev `grafting` dependencies with crates.io
  `grafting = "0.6.0"` after Graft publishes.
- Ensure package metadata and READMEs match the release posture. Remove
  generated-by-AI boilerplate from public crate READMEs; it is process residue,
  not useful package documentation.
- Dry-run packaging before publishing each crate.

Done conditions:

- `cargo package -p grafting` and each crate's verified publish dry-run pass
  from clean candidate commits. Package contents are inspected before upload.
- Fresh temporary consumers can resolve `grafting`, `scrying`, and `welding`
  without git dependencies.
- `cargo metadata` in those consumers shows one selected wgpu major per test
  row.

## Phase 6: Publish and prove

*Landed 2026-09-04: final registry-only runs `33861094065` and
`33916390001` (Progress).*

Goal: publish in the only order that can prove the stack.

Order:

1. Land Graft ownership changes and publish `grafting` 0.6.0.
2. Update Scry and Weld to depend on crates.io `grafting` 0.6.0.
3. Build fresh external consumers of Scry and Weld against the published Graft.
4. Publish `scrying` 0.7.0 and `welding` 0.14.1. Weld 0.14.0 was published in
   the original sequence and superseded by 0.14.1 before the release gate
   closed.
5. Build a fresh consumer using only the three crates.io releases.
6. Dispatch `.github/workflows/registry-only-triplet.yml` (removed with the CI workflows on 2026-10-28, `0743b3b`; recoverable from history before that commit) with the immutable
   Scry/Weld source refs that produced the selected releases. It stages their
   demo/test source as fresh consumers; those checkouts are fixtures only and
   never Cargo dependencies. Each staged manifest pins `grafting` 0.6.0,
   `scrying` 0.7.0, and `welding` 0.14.1 exactly.
7. Run fresh, registry-only platform harnesses on DX12, Metal, and Vulkan. The harnesses must
   record `cargo metadata`/`cargo tree` evidence that all three library sources
   are registry packages, with no Git or path override.

Done conditions:

- DX12 proof uses Windows hardware and imports a live browser frame into a
  host-owned wgpu composition path.
- Metal proof runs on both Apple Silicon and Intel Mac when available.
- Vulkan proof runs the Linux DMABUF path on the RADV host.
- Graft's Servo lane and Weld's CEF lane each pass on DX12, Metal, and Vulkan.
- Scry passes WebView2/DX12, WKWebView/Metal, and WPE/Vulkan import at WPE's
  fixed native size. The WPE battery proves frame import, input, script, and
  cookies, plus an asserted `Unsupported` runtime-resize result. Its
  WebKitGTK 4.1 and WebKit6 CPU frames are uploaded into a host-owned wgpu
  texture, or those backends are explicitly excluded from the wgpu-composition
  claim. A native child overlay does not count as wgpu composition.
- Each claimed browser path loads a deterministic local page, produces a page
  pixel, observes pointer input, and proves script/cookie behavior. Paths that
  support runtime resize also prove resize; WPE instead proves its fixed render
  target and honest resize rejection. Weld's CEF path supports an explicit
  sandboxed mode on all three desktop platforms, with a bootstrap-owned sandbox
  context on Windows and native CEF sandbox initialization on Linux and macOS.
- Each WKWebView capture receipt wakes and holds the headed WindowServer session
  before the battery. At least one complete ScreenCaptureKit sample carrying an
  image buffer must arrive before acquire/import is testable. Status-only
  samples fail the capture preflight rather than counting as a zero-frame
  product result.
- The receipt records exact crate versions, host backend, selected wgpu row,
  hardware host, and the observed frame/pixel/input result.
- The registry-proof artifacts retain each staged `Cargo.lock`, full metadata,
  and dependency tree. The verifier requires exactly one registry source for
  every triplet crate. Graft's copied local Servo adapter and its commit-pinned
  Servo 0.5/git build scaffolding are recorded separately and cannot replace a
  triplet package.
- The Scry hardware batteries must cover script/cookie when their capability
  reports claim them. The staged Weld battery adds an ephemeral cookie
  round-trip case and requires its asynchronous `weld_probe` readback, in
  addition to the existing script receipt.
- One completed registry-only workflow run records green NVIDIA DX12, M4 Metal,
  Intel Metal, and RADV Vulkan jobs. Retained artifacts include each staged
  `Cargo.lock`, Cargo metadata/tree, registry verifier output, exact crate
  versions, physical adapter/backend, and browser gate logs. Progress records
  the run, harness commit, artifact names, and superseded failed runs.

## Non-gating parallel item

The neutral contract assessment landed in Mere commit `2f1fc77c` at
`mere/design_docs/inker_docs/research/2026-09-03_web_surface_contract_assessment.md`.
It recommends first settling Inker's correlated asynchronous request/event
model and capability truth, then factoring Graft's native-frame transport
behind a wgpu-free seam, and only then deciding whether to extract
`surface-engine-api`. This did not gate versions 0.6.0/0.7.0/0.14.1, but it
gates any future claim of a unified public browser-surface contract.

## Release stop conditions

- Any ownership test shows a double-close, leak, or reusable stale descriptor.
- A platform producer still claims `Send` while its required UI-thread affinity
  is unchanged.
- A capability report says `Supported` when the selected build cannot construct
  or emit that path.
- An ordinary frame poll blocks past its non-blocking contract.
- A fresh package consumer resolves a path or Git Graft dependency.
- A registry-only hardware consumer fails a backend or transport that the
  release claims.

Crates.io versions are immutable. If a published crate proves defective, stop
the train, yank only the affected version when necessary, and issue a new patch
release. A failure in Scry or Weld is not a reason to yank a healthy Graft.

## Post-release milestones

- [x] Implement CEF sandboxed modes for Weld and update the security posture from
  trusted-content preview to sandboxed embedding where proven.
- [x] Assess whether to publish a neutral `surface-engine-api` crate or keep
  complete per-engine capability structs without a shared crate. The assessment
  is recorded under the non-gating item above; implementation awaits the
  correlated asynchronous event model and capability cleanup it identifies.
- [ ] Add a polished host-owned wgpu browser-surface demo that compares Servo,
  system WebViews, and CEF under one host UI without implying they have the same
  process model or security guarantees.
- [x] Add an OS-level, host-wide mutual-exclusion lock shared by Graft, Scry, and
  Weld hardware workflows. GitHub concurrency groups do not coordinate across
  repositories or differently named workflows.
- [x] Add per-exit ScreenCaptureKit status/cadence diagnostics and a display-awake
  preflight so a sleeping WindowServer is distinct from a product capture
  failure.

## Progress

- 2026-09-03: Plan founded in `wgpu-graft/design_docs/` after the ownership,
  sandbox, neutral-contract, and post-publish-consumer decisions were confirmed.
- 2026-09-03: Phase 1 implementation started in Graft. Safe native frames now
  carry owned Vulkan descriptors, retained Metal textures, or shared RAII DX12
  resource custody and are consumed by import. Raw borrowed imports remain
  explicitly unsafe. Windows, Linux, and Apple compile/hardware receipts and
  the required new hardware workflow run remain open; the earlier green
  hardware baseline (workflow run 33826415538, commit 12dba60b) predates this
  ownership change and is not validation for it.
- 2026-09-03: Windows local receipt for the Phase 1 slice: isolated
  `cargo check -p grafting --no-default-features --features wgpu-29 -j 1` and
  `cargo test -p grafting --no-default-features --features wgpu-29 -j 1`
  passed. The latter exercised move-only structural assertions and real Win32
  handle custody tests. wgpu-28/30 and Linux/Apple compilation plus fresh
  hardware workflow proof remain required before release.
- 2026-09-03: Packaging hygiene added `rust-version = "1.92"` to the
  publishable `grafting` manifest. A standalone, source-identical package
  audit under Rust 1.92 listed only Cargo metadata, README/build script, crate
  sources, and `tests/dmabuf_roundtrip.rs`. Its exact publishable-core gate,
  `cargo +1.92.0 check --no-default-features --features wgpu-28 -j 1`, passed
  in 4m38s with `rustc 1.92.0`; an isolated all-features check passed in 5m48s.
  `cargo publish --dry-run` remains deferred: CI run 33831062281 is red at the
  pre-fix ownership commit and must rerun green before a registry simulation.
- 2026-09-03: Corrected the GL dispatch boundary exposed by Linux CI and the
  three non-Windows Servo hardware builders. `GlFramebufferSource` remains
  borrow-imported, while resource-bearing native frame variants are consumed;
  the all-features receipt above verifies that combined feature shape locally.
- 2026-09-03: The declared-floor complete publishable graph gate passed in the
  standalone source-identical package copy: Rust 1.92.0 (with `RUSTC`
  explicitly pinned to that toolchain) ran `cargo check --all-features -j 1`
  in 11m30s. This compiled Graft's wgpu 28, 29, and 30 feature rows together.
  `RUSTDOCFLAGS="-D warnings" cargo doc -p grafting --no-deps -j 1` then
  passed from the repository source. The pass required making the Windows-only
  DX12 link and the Linux-only DMABUF links plain code text when their modules
  are cfg-absent. `cargo publish --dry-run` remains deferred until the fresh
  CI and hardware candidate is confirmed green.
- 2026-09-03: Added the manually dispatched `registry-only-triplet` workflow,
  not yet runnable until all three specified versions exist on crates.io. It
  stages immutable Scry/Weld release-source demos and WPE integration tests in
  temporary standalone consumers, rewrites their manifests to exact registry
  triplet dependencies, records metadata/tree/lockfile proof, then runs the
  existing headed batteries on NVIDIA/DX12, M4/Metal, Intel/Metal, and
  RADV/Vulkan. Staging-source checkouts are never triplet dependencies in the
  resolved Cargo graph. Graft's unpublished Servo adapter remains copied test
  scaffolding, but both it and the live Servo demo consume the exact registry
  `grafting` release. The verifier permits only Servo's pinned release commit
  and the exact glslopt build fix outside the registry, records both, and still
  requires registry sources for all three triplet packages. The WPE gate
  rejects a prerequisite `SKIP`; its separate pixel/import and input tests
  jointly cover host-owned-wgpu composition, deterministic pixel, pointer,
  script, and cookie behavior at the backend's fixed 1024x768 render size. The
  Graft demo adds its own registry-backed live frame, page pixel, pointer, and
  resize proof on all four hosts.
- 2026-09-03: CI now enforces that same Rust 1.92 all-features library check on
  Linux, macOS, and Windows. Servo demos keep the workspace toolchain and do
  not expand the published library's MSRV contract.
- 2026-09-04: Graft phases 1 and 5 landed and `grafting` 0.6.0 was published
  from tag commit `816f3e7857afee863200e1c25b300c43b1532aae`. Candidate CI run
  `33845695867` passed all eight jobs, and hardware run `33845695847` passed on
  NVIDIA/DX12, M4/Metal, Intel/Metal, and RADV/Vulkan.
- 2026-09-04: Scry phases 2, 4, and 5 landed and `scrying` 0.7.0 was published
  from tag commit `f421c2ed9e312de112a003d7056cda7b4251da1a`. Exact-candidate
  runs passed the four-host hardware matrix (`33852408046`), wgpu matrix
  (`33852407929`), Rust 1.92 MSRV gate (`33852407757`), macOS tests
  (`33852407955`), and Linux tests (`33852408184`). Its package proof contained
  92 files and verified at 1.3 MiB unpacked / 318.3 KiB compressed.
- 2026-09-04: Weld phases 2 through 5 landed and `welding` 0.14.0 was published
  from tag commit `c8c7bc5b4d02433e683a26de5ddcd4d3e5e102fa`. Candidate runs
  passed the MSRV gate (`33850335500`), wgpu matrix (`33850335575`), parity
  battery (`33850335433`), and four-host hardware matrix (`33850335455`). The
  M4 job's successful rerun is part of that same hardware run.
- 2026-09-04: crates.io resolves exact, non-yanked `grafting` 0.6.0, `scrying`
  0.7.0, and `welding` 0.14.1. Scry and Weld use the published Graft release.
  Fresh staged registry consumers verify a single crates.io source for each
  triplet package before starting hardware work.
- 2026-09-04: Mere's non-gating consumer lane landed on `main` through
  `d7158864`, `a96f9e86`, and `d52428a3`. `OwnedSurfaceFrame` keeps
  `scrying::NativeFrame` owned until host import. Focused receipts passed Inker's
  98 tests, the scrying-engine's 15 tests, and the Scry/Weld adapter checks. The
  present downcast seam is temporary; CPU snapshot handling, complete capability
  projection, correlated ordered completions, direct Weld binding, and the
  factory's `Send + Sync` requirement remain outside this release claim.
- 2026-09-04: Registry-only runs before the final candidate exposed harness
  faults rather than published-crate defects: Windows metadata was decoded with
  the active code page instead of UTF-8, the staged WPE fixture lacked its local
  default/wgpu-30 feature and `pollster`, Weld executable paths were wrong on
  Windows and Linux, and an idle M4 display produced status-only
  ScreenCaptureKit samples. Commits `301d739`, `6bffe71`, `36e24be`, and
  `6f2afc7` corrected the harness. Manual replay of the exact registry-built M4
  application under a display wake/hold delivered five 1024x1536 frames; this
  diagnosed the preflight but does not replace the final workflow receipt.
- 2026-09-04: Registry-only run `33856680667` passed Graft and Scry on every
  host and passed Weld on RADV, M4, and Intel. NVIDIA's sole failure was Weld's
  native DevTools-window case: `open_devtools() ok` was followed by repeated
  CEF 151 GPU-process exits and the fatal `GPU process isn't usable` shutdown.
  The public README already described that Windows/Linux regression, while the
  capability probe still reported it supported and both producers still called
  `show_dev_tools`. This was a real 0.14.0 release defect, not a harness fault.
- 2026-09-04: Weld 0.14.1 was published from
  `c7b7b4c52138643e22580a918542e8e036a0b24a`. It refuses the unsafe native
  DevTools window on all platforms, reports the capability unsupported, and
  keeps CDP supported. Candidate MSRV run `33860036391` passed 12/12 jobs; wgpu
  matrix `33860036415` passed 13/13; headed parity `33860036458` passed on all
  four hosts; and headed hardware `33860036577` passed on all four hosts. Every
  parity job observed a CDP response and the native-window refusal followed by
  another imported frame. The package dry-run and upload each verified 35 files
  at 581.9 KiB unpacked / 136.4 KiB compressed.
- 2026-09-04: Final crates.io-only run `33861094065`, from harness commit
  `9beddecd167eca55591d0a7d169f27db9020fe5a`, passed M4/Metal
  (`100985482661`), NVIDIA/DX12 (`100985482854`), Intel/Metal
  (`100985482969`), and RADV/Vulkan (`100985482994`). Every host independently
  verified registry sources for exact `grafting` 0.6.0, `scrying` 0.7.0, and
  `welding` 0.14.1. Graft imported live 960x640 frames with the expected page
  pixel on all hosts. Scry passed WKWebView/ScreenCaptureKit frame and resize
  coverage on both Macs, WebView2/WGC frame import and scaling on NVIDIA, and
  WPE/DMABUF pixel, input, script, cookie, and post-input-frame coverage on
  RADV. Weld passed import and CDP on every host; its native DevTools refusal
  was followed by another imported frame. Artifacts `registry-triplet-metal-m4`,
  `registry-triplet-nvidia`, `registry-triplet-metal-intel`, and
  `registry-triplet-radv` contain the per-host receipts. This closes the release
  gate for the public claim stated above.
- 2026-09-04: Graft commit `781aa6aad3f63b83ad48b192a6a5d078be1d71b8`
  completed the shared OS-level host lock. The Node 24 action uses an atomic
  directory lock, owner metadata, bounded waiting, stale-lock takeover, and
  token-checked post cleanup. Graft hardware run `33866354785` passed all five
  NVIDIA, RADV, Intel, and M4 jobs. Scry and Weld consume the action through a
  sparse checkout; directly referencing the action subdirectory had caused
  GitHub to stage unrelated repository content and was rejected as the wrong
  integration shape. The final runs below exercised real cross-repository lock
  contention and completed without overlapping a host.
- 2026-09-04: Scry commit `17eb18f9e4fd4804fbb07d361b046093d381f144`
  closed the first macOS capture-reliability pass. The demo now treats winit
  resize targets as logical sizes, derives expected physical dimensions from
  the scale factor, keeps compositor presentation alive without stealing the
  producer sample, requires a distinct final resize frame, and uses the proven
  display wake/hold sequence. Earlier M4 runs exposed status-only
  ScreenCaptureKit samples and a false-positive final resize; those runs are
  superseded. Final headed run `33869967986` passed WKWebView capture and resize
  on M4 and Intel, WebView2 capture and scale on NVIDIA/DX12, and WPE DMABUF on
  RADV/Vulkan.
- 2026-09-04: Weld commit `759555c67f6e858f77deecbed7cf52a2fd000440`
  made the parity battery hermetic and taught it to fail on its own
  `VALIDATION FAIL` receipt. The visibility, API, and CDP cases now use the
  deterministic local animated fixture rather than the network default. That
  exposed zero-frame self-consistency passes before the fix. Final parity run
  `33868840816`, headed hardware run `33868840814`, wgpu matrix run
  `33868840900`, and MSRV run `33868840798` all passed; the hardware runs were
  green on NVIDIA, RADV, Intel, and M4.
- 2026-09-04: Weld commits `730c2d1b10e539f8f54bfebd27ce77fc35d59653`
  and `a4f5cf725b2cc3489930aed50bc4dd496f741295` completed the sandbox milestone.
  Linux enables CEF's native sandbox, macOS initializes and retains
  `libcef_sandbox.dylib` in helper processes, and Windows packages the CEF
  bootstrap executable with a client DLL that carries one bootstrap-owned
  sandbox context through subprocess entry and browser initialization. Headed
  parity run `33899247918` first proved the Linux, Intel Mac, and M4 paths.
  Final headed parity run `33902324155` and headed hardware run `33902324150`
  passed on NVIDIA, RADV, Intel, and M4; wgpu matrix `33902324151` and MSRV run
  `33902324233` also passed. The Windows DX12 pixel fixture additionally passed
  twice from a locally packaged sandbox bundle.
- 2026-09-04: Mere commits `f77e716e` and `b9b0ee13` advanced the neutral
  contract work without changing the released triplet. Inker now carries
  correlated script and cookie request ids on its ordered event stream, and the
  old blocking compatibility calls are gone from Inker and its Graft, Scry, and
  Weld adapters. Pelt consumes page readiness as a web message and imports
  Scry's owned DX12 frame with the same shared synchronizer used by WebView2.
  The headed mixed receipt passed at 1280x800 and 960x640 with three imports,
  three fence waits, thirteen host compositions, and artifact digest
  `85d1b0ba8a86778f`. Direct Weld binding and real Graft/Weld factories in the
  combined Pelt demo remain open.
- 2026-09-04: Scry commits `8be67eec9b75d25f952eb64208749a30a8eacfa6`
  and `8386502915e6bad0f9d9d13cc17bb7d4bbaa769a` added one native ordered event
  stream for navigation, page messages, script completions, and cookie
  completions on WebView2, WKWebView, and WPE. `scrying` 0.7.1 was published
  from the latter commit. Rust 1.92 MSRV run `33913518467`, wgpu matrix
  `33913492908`, Linux run `33913492164`, macOS run `33913491981`, and clean
  four-host hardware rerun `33914446585` passed. The first hardware run's three
  Windows startup/resource failures were superseded by that clean rerun.
- 2026-09-04: Mere commit `c767cb925b84188440712806d9cc02ef79bbd9bb`
  adopted `scrying` 0.7.1 in `scrying-engine`, forwards caller request ids,
  consumes only Scry's ordered queue, maps native completion payloads, and
  reports backend-specific capability limits. Registry-backed tests passed 99
  Inker tests, 24 Graft/Scry/Weld adapter tests, and six Pelt integration tests.
- 2026-09-04: Fresh crates.io-only run `33916390001` passed on NVIDIA/DX12,
  M4/Metal, Intel/Metal, and RADV/Vulkan with exact `grafting` 0.6.0,
  `scrying` 0.7.1, and `welding` 0.14.1. Each host independently resolved the
  registry packages before running the same live Servo/Graft, system-webview,
  and CEF batteries used for the prior release proof. This supersedes the
  0.7.0 registry receipt for the published triplet.
- 2026-09-04: Weld commit `52d74161fb5235c85372641c44fc1f2a101a2c2b`
  opened the breaking 0.15 line by requiring cross-platform owned-native-frame
  delivery on `CefSurfaceProducer`. The direct wgpu import and neutral-frame
  paths consume the same latest-frame mailbox. Local validation passed 49
  library tests and a Windows `cef-runtime` type check; wgpu matrix run
  `33918122258` passed all nine wgpu-version/platform rows and all three
  platform demo builds. Ordered native events and caller-minted completion ids
  still gated the opt-in Mere adapter at this checkpoint; they subsequently
  landed with the direct adapter, as recorded in the October audit above and
  Weld's producer parity plan. The new contract's Windows hardware gate remains
  open in the retained receipt.
