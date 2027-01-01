# Wgpu-graft documentation

Rust policy (2026-12-31): qualify the shared Rust 1.101 minimum and the working compiler separately. Canonical policy: `mere/design_docs/2026-08-12_family_composition_thesis_brief.md`, section "Shared Rust toolchain and minimum version".

This is the canonical index for active documentation in this repository.

## Working principles

- Graft owns native resource import into a host-owned `wgpu` device. Producer
  policy, browser navigation policy, profile policy, and app embedding remain
  in the producer or host crates.
- Treat resource ownership as part of the ABI. Copyable descriptors may carry
  only borrowed handles or scalar metadata; descriptors whose handles are
  consumed by a driver need move-only ownership in the safe API.
- A foreign image keeps its producer contents and explicit layout; a completed
  producer snapshot and a GL flush are different synchronization guarantees.
- Keep compile coverage, resource-import shape, pixel correctness, and headed
  hardware receipts as separate claims.
- Keep the feature-selected wgpu row identical to the host row and re-export
  the selected `wgpu` / `wgpu_hal` pair at the public boundary.
- Publish and tag the exact source being described. A public API change after
  publication receives a new crate version rather than reusing the old one.
- For cross-repo release work, record the plan here and cite sibling repos by
  path rather than copying their local plans.

## Active documents

- [Documentation policy](DOC_POLICY.md): shared documentation rules and the
  Wgpu-graft local addendum.
- [Triplet release plan](2026-11-01_triplet_release_plan.md): the next
  Graft/Scry/Weld release train, `grafting` 0.6.1's disposition, the gate
  mechanism after CI removal, the Servo GPU ordering fence and the remaining
  Servo consumer gates. Cut 2026-11-01 from the September triplet release plan,
  which is archived whole under `archive_docs/2026-11-01/` with its receipts.
  The completed Slint upstream sync plan (2026-05-07, superseded 2026-08-30)
  is archived in the same folder.
- [Linux native frames through Cue](2026-10-23_linux_native_cue_plan.md): owned
  producer snapshots, non-blocking Vulkan import and shared Turnstone receiving.

## Legacy reference documents

These predate this `design_docs/` root and still live under `docs/`. Treat them
as active reference material until a deliberate doc-hygiene pass moves or
archives them.

- `docs/testing.md`: runtime validation and demo receipts.
- `docs/project_wgpu_graft.md`: project context and platform-path summary.
- `docs/2026-05-27_metal_objc2_wgpu29_arm.md`: Metal/objc2 compatibility note.
- `docs/2026-05-27_xilem_zero_copy_seam.md`: Xilem zero-copy seam note.
- `docs/2026-06-02_bevy_gpui_zero_copy_plan.md`: Bevy shipped; GPUI zero-copy
  remains the goal (ruled 2026-11-01); the demo now runs on unpatched
  bite-gpui with GPU import on macOS, Linux and Windows (D4, replacing D3;
  2026-11-09 fork survey); deferred cleanup items 1 and 3 open.

## Moved receipts

The `docs/receipts/` folders moved to `Code/testing/wgpu-graft/receipts/` on 2026-12-12
(Mark's ruling: run evidence stays out of the public tree). The
[index](archive_docs/receipts/moved_receipts.json) lists every file with its
size, sha256 and git blob. Links into them are permalinks to `4c1631f`, the last
commit that holds them; archived plans keep the old paths.

## Maintainer-owned description

`design_docs/PROJECT_DESCRIPTION.md` is reserved for the maintainer and has not
yet been created. The root [README](../README.md) and
`docs/project_wgpu_graft.md` remain the public project description until the
maintainer supplies it.
