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
The bind-definition formula does not authorize recomputing imported bind matrices
from an unproven prefab default pose. Preserve authored binds. The independent
default-TRS replay of the accepted C009 report does not produce identity palettes;
runtime initialization/renderer frame and actual bind/default pose correspondence
remain source-adapter prerequisites. Do not fit transforms to hide that difference.
Do not replace renderer-relative matrices with rootBone-relative matrices;
rootBone is separate source/bounds evidence and need not contain all bones.
Multiply the resulting mesh-local position by renderer world only at placement.

The API semantics are cross-checked against Unity2022.3 Mesh.bindposes and the
pinned SDK C008 note. The CHAR-RIG001 source opt-in now proves row-major field
order for the exact class43 layout: 239nodes/fingerprint b6dd59db…, old_type_hash
c18fd529…, Unity2022.3.62f3/format22/LE/platform19, source SHAa3c7fc77….
Its sixteen sequential float fields are e00,e01,…,e33, covering64bytes.
For that exact source bridge, core0.6.3's sequential values can explicitly use
from_rows, followed by one basis reflection. This does not reinterpret arbitrary
CoreFlatSerializedOrder data or wire the current audit output into the kernel.
The future adapter must verify the same context/pins before conversion.
Installed rootBone evidence remains CONTENT010.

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

## Source anchors and scope

- [Unity2022.3 Mesh.bindposes](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/Mesh-bindposes.html)
  demonstrates bone.worldToLocal * mesh.localToWorld and ordered palette joins.
- [Renderer frame warning](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/Transform-localToWorldMatrix.html)
  distinguishes Renderer.localToWorldMatrix from a blindly assumed Transform frame.
- [Matrix4x4 API](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/Matrix4x4.html)
  describes column-vector/index conventions, not stripped serialized byte order.
- Pinned unity-rs-core0.6.3 scene reader reads XYZW; source SHA256
  286cc87bab68a4168cb03edca4192ab99814ec1d0c8e208cc0dded613dc5d4bb.
  Mesh reader reads sixteen sequential f32 per bind matrix; source SHA256
  987db172af25fcfefdcbe6aee49e539e088993372552447a8b50a60a087c3922.
- SDK c8f74c43 Player_Client.prefab ordered palette/rootBone and sibling hips
  are documented in [CONTENT008 source audit](../agents/agent-2/CONTENT-008-SDK.md).
  Cached prefab SHA256b98e4df57e8fceb78bd6abb61c8abbffccf72c60a38d3a96d5dd463b0882f8f3
  and Gitblob034ac34951b89bd25ade63f05f142fed1bdc528b were independently verified.

These are API/reader/layout anchors. They do not prove installed animation pose,
normal/tangent deformation or original rendered output. Source notices remain
unchanged; no raw SDK prefab, numeric original matrices or geometry enter Git.

Source field-order receipt: [metadata-only original layout](../reports/2026-12-11-rig-layout.json).
The ignored test reads only the reference bundle metadata, verifies source SHA
before/after, and invokes no Mesh/TypeValue numeric decoder. Existing CONTENT009
provides the matching stripped Mesh context/pins; these are distinct proofs.

## Source admission checkpoint — CHAR-RIG001B1

[SOURCE_RIG_V1](SOURCE_RIG_V1.md) now defines an immutable, always-available
asset descriptor and a feature-gated live source admission path. The sealed
class43 proof is reused before numeric decode; exact C010 rootBone/owner/palette/
Mesh preflight joins and source content generation are checked. Descriptor TRS
remain raw Unity and binds remain exact source rows. Synthetic and original CPU
interop explicitly use the basis operations above; no default pose becomes a
proved bind pose. Original positions are not retained by the existing audit and
decoded padded influences are not admitted. Runtime instance/loader, original
PreparedSkin, clip evaluation, normals and draw consumption remain separate.

## Native instance aggregate — CHAR-RIG001B2A, 12 December 2026

RigInstance now composes existing pose and ordered palette operations behind one
whole-state publication. Explicit caller frames, caps, borrowed views and failure
retention are defined in [RIG_INSTANCE_V1](RIG_INSTANCE_V1.md). Source identity/
generation/native conversion and original geometry/frame/clip evidence remain
outside this wrapper. Existing math, low-level binding guards and source readers
are unchanged; sharing immutable binding data between instances remains valid.
Receipt: [B2A](../reports/2026-12-12-rig-instance.json).
