# CONTENT-012 — immutable source geometry

Task: CONTENT-012. Agent2 checkout/branch unchanged.
Exact assigned ff-only base before edits:
`5d737d4d5c8b2235036d9b1ad5caf7e64eef1fa3ae89ad8a5e8d2363fd1f7a25`.
Startup clean; fetch + merge --ff-only PASS; EnvironmentProbe Agent2 PASS.
CONTENT011/PR23 accepted through INT011; not repeated/reused.

Implementation checkpoint in progress: separate callable source companion,
same immutable FrozenSource, accepted C011 selection and C009 preflight/exact pins.
Only helper visibility change before_decoder fn→pub(super) fn; body unchanged.
New geometry reader public unity-rs-core0.6.3 read_mesh_geometry; no binary decoder,
private access, vendor patch or dependency/schema change. Exact N2 first2 authored
slots retained separately from canonical zero padding; N4 retains4.

First original probe completed TWO fresh captures with identical full bits/reports and
accepted C008..C011 canonical typed bytes. Entire test NOT PASS yet: metadata-only
test incorrectly searched string values as field keys (`packed.field="bone_indices"`);
fixed to recursively inspect object KEYS, preserving the intended no-array check.
Targeted synthetic first pass44/45: Windows temp root in publication test needed the
same canonical source-root contract as production; fixed test, shared source_io unchanged.
Full final checks pending. Steam/SDK readonly, outputs/runtime on D.
Future lead B2 must join full identities/generation then supply explicit instance/
native reflection/frame/LOD and material policy; geometry does not provide evaluator,
original animation sample/render parity or normal/tangent deformation.

## Source reader and ownership

Pinned MIT unity-rs-core0.6.3, VCS bc6e2a78f60d93d6e21b9445171fb431dff18c30.
Local reader mesh.rs178891B SHA256
`987db172af25fcfefdcbe6aee49e539e088993372552447a8b50a60a087c3922`
freshly verified. [Public MeshGeometry API](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/mesh.rs#L145-L226)
and [skin prefix copy](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/mesh.rs#L1877-L1946)
establish the admitted Float32/UInt32 safe route. MeshBoneWeight::default116..122
starts four +0/index0 slots; index-only weight1 branch is excluded. No new decoder,
private access, source bytes reader or vendor patch. Existing notices preserved.

Same exact FrozenSource regions feed accepted C011, old C009 raw evidence and new
before_decoder callback. Legacy evidence supplies the pre-read allocation plan only
after matching full immutable Mesh identity. The existing helper independently
rehashes/current-raw-validates/exact-pins before read_mesh_geometry. Separate new
callback counters do not alter old reports/counters. Both results validated before
return/create-new publication; a second failure has no successful partial output.

SourceSkinnedMesh owns attributes/ordered submesh arrays/ordered palette/N2|4 raw
weight bits and indices. No payload Serialize/Deserialize/Clone or public mutability.
SourceSkinnedMesh/CharacterGeometryImport constructed only by private admitted path.
Attributes expose source descriptor/presence/dimension/representation separately;
UNorm8 colors are decoded f32, not original color bytes. Full UV0 is authoritative;
legacy Vec2 checked bitwise and dropped. UV1..7 nonempty/other dimensions/formats are
explicit Unsupported in this first profile. Zero/nonunit directions and unusual w
produce diagnostic counts without repair. N2 tail must be exact +0bits/index0, then
is excluded. All source indices remain strict even at weight0. New sum validation
uses f64/1e-4; it does not retroactively change raw preflight or padded SkinAudit.

## Bounds and canonical fingerprints

Fixed own pass2Mesh/raw4MiB each8MiB aggregate; old parse limits unchanged50kV/
150k decoded submesh indices/32submeshes/256binds/16channels/resident4MiB/8MiB numeric
perMesh. Output index budget sums submesh counts before decoder, including aliased
source ranges, and separately accounts source u32 index buffer. Shared retention
100kV/300kI/64submeshes/512bind refs/400kpairs/16MiB numeric/64KiB ownedstrings,
≤1KiB per string. Checked products/additions before capture/decode/retention.
Logical array accounting covers attributes, fixed4 temporary skin, legacy UV0
duplicate, source resident and index buffers, prefix copies and retained palette;
old C011 retained structures/counters reported separately. No allocator/RSS bound.
Metadata borrowed views have no intermediate Value/Vec clones,≤2MiB INCLUDING LF;
outer bound32MiB is not widened. Existing create-new/source path guards reused.

Full Mesh fingerprint domain `unturned-source-skinned-mesh-v1\0`; pair generation
`unturned-source-skinned-pair-v1\0`. Explicit u64LE byte lengths/counts and UTF8
strings, identities/classes/objectSHA/size, exact layout/context, channel descriptors,
streams, graph/palette, presence/dimensions, vertex/submesh/slot order, f32.to_bitsLE
and u32LE arrays. No platform struct layout or decimal float hashing. Legacy
geometry digest unchanged and computed BEFORE ownership transfer. Pair generation
contains graph plus ordered full renderer/Mesh identities and new payload digests.

First observed (not preselected) source-only payload fingerprints:
1815 `12fe2cd4a8a4f295e94c6a061853f0b284be8e7e2648dac01ed1217ff016a28e`;
1818 `d7183d7bf1b8d04e1f3655eff07f7606d9a8e9fb5c4bae784bfbbe16d3aa43d2`;
pair `dc8294550dc5bfedc519f68276d9662fd5a428ed5a43c41ce524197c69cbe733`.
Final acceptance will freshly recheck these without replacing accepted baselines.
