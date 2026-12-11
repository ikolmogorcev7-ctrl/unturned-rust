# GPU-014: immutable plan and borrowed native frame

Assigned base: `b3adff19b86dd91468d451a2975d70b17693cc68a3af60e67eda6192923fb6df`.
Contract: `docs/contracts/CHARACTER_DRAW_V1.md`. This component receives explicit
native inputs. It does not decode original data, establish source/renderer/Mesh
associations, authenticate a content generation or check a SkinOutput Binding Arc.
Those joins remain the root consumer's responsibility.

## CPU API

`CharacterPlan::new(content_generation:[u8;32], meshes:&[CharacterMeshInput])`
returns an owned validated plan. Each constructor input borrows ordered u32
indices and supplies a vertex count and explicit linear RGBA tint. Counts,
products, aggregate budgets, every index and every tint are validated across
ALL meshes before the first retained Vec allocation/copy. Retained copies use
`try_reserve_exact`; failure drops only the private candidate. The resulting
plan has private fields, shared getters, no Deserialize, no interior mutability
and no automatic deep Clone. Caller uses `Arc<CharacterPlan>` for sharing.
Debug implementations expose bounded metadata rather than raw geometry.

`CharacterHandle` owns only an Arc plan and a fresh opaque Arc resource marker.
Its Clone is shallow. The backend calls the internal `installed` mint only after
candidate GPU resources/pipeline have succeeded. Each mint differs, even for
the SAME plan Arc, generation and layout. `matches_installation` compares both
Arcs exactly. CPU tests mint markers without a device to check these rules;
a separately minted handle cannot match an actual installed owner.

`handle.frame(instance_revision, position_slices, renderer_worlds)` validates and
returns a readonly borrowed `CharacterFrame`. The outer ordered position slice,
each position array, the model Affine slice and the handle are all borrowed.
No position/index copies, per-frame collection allocation, revision-based skip
or hidden identity/model fallback occurs. A revision is opaque diagnostic u64
metadata; zero, repeated values and decreases do not authenticate an instance.

The renderer/backend calls `frame.validate_for(current_handle,&VP)` BEFORE the
first map/write/acquire. It checks installation identity again, exact ordered
counts, every position/model, VP and every computed MVP. Only after success may
the caller start uploads. `frame.mvp(mesh_index,VP)` recomputes one matrix by
value for the bounded validated index; it does not allocate a result Vec.
The root integration owns completion/fence ordering and guarantees the full
preflight precedes any GPU-visible side effect. A CPU check cannot promise GPU
rollback after a later map/submit/device-loss failure.

## Exact bounds and accounting

- 1..2 meshes; each3..50000 vertices and3..150000 indices, index count divisible
  by3, each index below that ordered mesh's vertex count.
- Aggregate100000 vertices/300000 indices; checked usize products/additions.
- Position payload stride12, index payload stride4: maxima1200000B each.
- 64-byte prefix/suffix per position/index buffer: up to512B guard overhead,
  total logical2400512B. Transactional replacement can keep twice that set.
- `CharacterPlanBytes` records mesh/vertex/index counts, both payload sizes,
  combined payload, guards/logical bytes, actual retained index Vec capacities
  and retained mesh metadata Vec capacity. Arc/allocator metadata are additional.
  GPU requirements/alignment/candidate allocation peaks are backend accounting.
- Every native position and model component is finite, abs<=1e6. Models use the
  existing validated `engine::rig::Affine`; no basis conversion or repair occurs.
- Tint RGB is finite[0,1], alpha exactly1. Alpha0/partial alpha/HDR tint fail.
  Explicit RGB signed zero is retained rather than canonicalized or converted.
- VP components finite, abs<=1e6. MVP is `VP*renderer_world` once and must be finite.
  The input bounds imply each product<=1e12 and four-term sum<=4e12, far below
  f32 overflow; MVP itself is not incorrectly restricted to abs<=1e6.

## Camera

`validate_camera(eye:Vec3,target:Vec3,extent:[u32;2])` implements the CURRENT
Renderer policy exactly:65-degree RH perspective, near0.05/far300, native upY,
aspect=width/height. It rejects zero extent, nonfinite eye/target, zero or
nonfinite view direction, collinearity with upY and invalid final VP. No fallback
camera is supplied. The root passes this SAME checked VP to world and character.
The shader/backend retain the existing single Naga clip-Y flip and positive
viewport. This is diagnostic camera policy, not original camera/FOV evidence.

## CPU acceptance and ownership

`character_tests.rs` covers malformed count/index/tint inputs, checked overflow,
maximum payload accounting, exact content/ordered index retention and Arc sharing,
borrowed pointer identity, stale/foreign/reinstalled markers, count/order mismatch,
invalid last mesh position, recovery, native model/position domains, finite MVP
and exact existing-camera construction/invalid-camera rejection. A test-only
thread-local counter observes entry into the retained-copy phase; invalid LAST
mesh inputs leave it unchanged. It is not a global allocator or production state.

The CPU layer has no mutable upload buffers or success counters. Actual previous
GPU bytes, allocation failure/replacement, last-mesh rejection before writes,
remove/reinstall/resize, upload/submit/completion counts and teardown are verified
by the root/backend's Renderer integration tests. They must not be inferred from
these pure input checks alone. GPU012/GPU013 inputs/math/shaders/oracles remain
unchanged. This component does not establish original appearance, animation,
normal/tangent correctness, GPU skinning, speed or FPS.

Execution status is recorded by the root's command receipts/STATUS. The delegated
CPU implementation author did not run Cargo, GPU tests, Git mutations or install
additional dependencies; tests are supplied for the coordinated root run.
