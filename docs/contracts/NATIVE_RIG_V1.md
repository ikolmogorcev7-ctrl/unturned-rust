# NATIVE_RIG_V1 — skeleton pose and position skinning

Root-owned CHAR-RIG001 contract. CPU math only; no Unity/CLR, Vulkan, source
decoder, clip evaluator or serialized cache schema is introduced. Assets retain
source identities/generation/evidence; engine consumes explicitly converted,
validated native values. This slice does not yet animate the original character.

## Coordinates and matrices

Column vectors, column-major [f32;16], mesh-local input and output positions.
Local TRS is T*R*S; quaternion input order is XYZW. Unit quaternion squared norm
must differ from1 by at most1e-4; it is not silently normalized. Translation,
rotation and scale are finite. Negative/nonuniform scales and invertible shear
are allowed; singular or non-finite f32 matrices/inverses are rejected.
Affine last row is exactly [0,0,0,1]. This is a declared native numerical scope.

Explicit Affine::from_cols/from_rows prevent storage inference. Unity→native
reflection C=diag(1,1,-1,1): point'=C*point, matrix'=C*matrix*C, exactly once.
reflect_z changes basis; it does not guess whether an input was already native.
No quaternion sign canonicalization or matrix decomposition is needed here.

For all nodes, including unweighted intermediate ancestors:
W[root]=instance_world*local[root]; W[child]=W[parent]*local[child].
Input node order is preserved; a separate validated traversal handles arbitrary
parent indices and forests. Reject cycles/out-of-range parents before evaluation.
Skin palette order is the supplied renderer.bones order, independent of DFS.
The renderer node can have its own non-identity world transform.
SkinPalette::update uses that node frame for the native convenience case.
update_with_renderer accepts an explicit renderer matrix; an original adapter
must not assume Renderer.localToWorldMatrix equals Transform.localToWorldMatrix
when batching or another source feature can alter the rendering frame.

Bind_i = inverse(W_bone_i(bind))*W_renderer(bind).
Palette_i(pose) = inverse(W_renderer(pose))*W_bone_i(pose)*Bind_i.
Position_out = sum(weight_i * Palette_i * mesh_local_position).
Do not replace renderer-relative matrices with rootBone-relative matrices;
rootBone is separate source/bounds evidence and need not contain all bones.
Multiply the resulting mesh-local position by renderer world only at placement.

The API semantics are cross-checked against Unity2022.3 Mesh.bindposes and the
pinned SDK C008 note. **CoreFlatSerializedOrder bind-pose arrays currently lack
a proven serialized row/column bridge.** They are not automatically fed into
this kernel. Named TypeTree e[row][column] can explicitly use from_rows after
separate source validation. Installed rootBone evidence remains CONTENT010.

## Ownership, bounds and execution

Skeleton is immutable Arc-owned flat parents/traversal. Pose owns separate flat
world/scratch arrays. Binding owns ordered node indices and bind matrices and
shares the exact Skeleton Arc. Palette and mesh/output retain the exact Binding
Arc. Mixing separately created skeleton/binding generations is rejected even
when sizes/names match. Source-generation validation before construction remains
the future asset adapter's responsibility; Arc identity is a runtime guard.

Limits:1..4096 skeleton nodes,1..256 palette entries,1..50000 mesh vertices,
four influences per vertex. Validate counts before allocations. Geometry uses
separate position/index/weight arrays (SoA); no heavy object graph per vertex.
Every weight is finite and in[0,1], sum differs from1 by at most1e-4. Positive
weights require an in-range palette slot. Zero-weight indices are ignored.
Never clamp, renormalize, synthesize weight1 or reorder palette entries.

Pose, palette and deformed output have reusable scratch buffers and publish by
swap only after full successful evaluation. Initial outputs are unavailable.
An error preserves the last published output; it is not a partial new pose.
Preallocated CPU loops do not allocate result collections each update; Rayon
scheduler allocation behavior is not claimed or measured by this contract.

Serial is the default explicit kernel. Parallel position deformation accepts a
caller-owned Rayon pool (never a global pool or a pool per character), uses
128-vertex output chunks and immutable inputs, and has no locks inside the work.
Per-vertex arithmetic/order is identical. If several results overflow, report
the minimum failing vertex index deterministically and do not publish output.
No speedup/cutoff is assumed without a measured workload.

Only positions are deformed in this stage. Normal/tangent skinning under shear,
nonuniform scale and blended singular transforms needs its own contract; this
stage must not silently apply the position matrix as a normal matrix.

## Acceptance

Independent hand/f64 fixtures: noncommuting parent rotation/translation/scale;
arbitrary parent order; unweighted ancestor; renderer and rig in different
non-identity spaces; bind-pose identity deformation; palette order not DFS;
hips outside rootBone subtree; negative/nonuniform scale and invertible shear;
single native Z reflection; weighted deformation without normalization.

Adversarial fixtures: cycles, wrong counts/indices, NaN/Inf, singular matrices,
nonunit quaternion, bad/zero weight sums, mixed Arc generations, output before
evaluation, finite arithmetic overflow and transactional last-output retention.
Serial vs1/2/4/8workers must be bit-identical, including repeat/error selection.
Tests are mathematical native evidence, not original animation/Unity parity.

API: engine::rig::{Affine,Skeleton,Pose,SkinBinding,SkinPalette,Influences,
PreparedSkin,SkinOutput,RigError}. No engine dependency on assets or renderer.
Existing locked glam0.30 is reused for matrix/quaternion operations; no version
upgrade, decoder dependency or imported numeric payload is required.
