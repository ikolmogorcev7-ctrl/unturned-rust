# SOURCE_RIG_V1 — immutable authored-default source admission

CHAR-RIG001B1. This in-memory asset contract is independent of engine, window,
GPU, cache/serialization and runtime instance state. It is not a new disk format.
`native_assets::rig_source` is available with default features disabled; its
live reader is gated by `import-bundles`. Engine is a dev dependency of assets
only for interoperability tests; there is no production assets→engine edge.

`SourceRig` is not Deserialize, has private fields and immutable views. Its
public construction paths are the fresh live readers in `rig_source::from_audit`.
`read_original` returns the admitted descriptor and unchanged live C010 report;
changing that report cannot mutate the admitted descriptor.
CHAR-RIG001B2B1 adds `read_original_with_geometry`, returning a private-field
`CharacterSourcePair` with shared-reference `rig()` and `geometry()` views. It
projects the rig directly from the C010 snapshot retained inside the same live
C012 import. There is no second character import, caller-supplied report or JSON
constructor. The sealed layout proof still precedes the geometry reader and
must match the live reference source before projection succeeds.

## Source proof and associations

Before numeric Mesh reading, the reader checks the exact core bundle size/SHA,
Unity2022.3.62f3/format22/LE/platform19/class43/native script context, matching
239-node full TypeTree fingerprint and sixteen named e00..e33 float32 fields
covering64 bytes in row-major order. The proof is sealed, not minted from JSON
or a caller-supplied fingerprint. The reference reader/scratch is dropped before
the C010 live audit opens its reference. Source hashes are checked after reading.

The immutable C010 pipeline retains the accepted C008/C009 output, exact Mesh
pins, original raw preflight and source snapshot guards. The new private
projection recomputes the C010 graph fingerprint, joins full renderer and Mesh
identities to the corresponding companion/preflight records, and repeats the
rootBone owner/parent/ordered-children/current-generation join. Array order in
the preflight/companion list is not an identity. Palette order remains the
renderer's authored order; rootBone is separate evidence, not palette0/frame.

Bounds:1..256 graph nodes,1..2 renderers,1..256 palette entries per renderer,
at most16 source-file identities,1024bytes per identity filename/hash framing,
bounded canonical pathIDs and class/object sizes. Old source/hash/metadata/read
budgets remain in force. Node and binding counts are checked before retaining
the second graph. The original B1 reader adds no numeric decoder or geometry
arrays. B2B1 retains the existing bounded C012 geometry alongside that descriptor;
C012 decoding, pins, counters and payload limits remain unchanged. No extra
geometry clone, unbounded path catalogue or per-frame allocation path is added.
The returned full audit, compact descriptor and optional C012 payload coexist;
this is not an RSS bound.
Source nodes/identity strings are cold import/editor metadata. Runtime evaluation
uses the existing flat engine topology, pose and SoA skin buffers; this descriptor
must not be scanned as heavy per-vertex/per-entity objects in a simulation loop.

## Authored data, basis and generations

The descriptor retains original Unity local translation/XYZW rotation/scale.
The source hierarchy must be valid; rotations must meet the native1e-4 squared
norm tolerance without normalization. Binds retain exact source float32 values
from the proved CoreFlatSerializedOrder, with source-width mask1. Lossy f64→f32
narrowing, nonfinite, nonaffine or unsafe inverse/singular binds are rejected.
Signed zero is retained. No default-TRS-derived bind or fitted correction exists.

Native construction explicitly uses `Affine::from_trs(...).reflect_z()` and
`Affine::from_rows(...).reflect_z()` once, in the consuming engine bridge.
The source asset module does not execute engine pose evaluation. Engine remains
fallible for pose composition, inverse and arithmetic overflow; source admission
is not a guarantee of every future pose or instance transform.

Content generation uses a versioned, length-framed SHA256 domain covering the
full C010 graph digest, reference proof, source manifest, node identities/parents/
TRS bits, renderer/Mesh identities, rootBone, ordered palette and all bind bits.
It is a content evidence key. A bind/Mesh-only revision changes it even when
the graph is unchanged. It does not replace fresh Skeleton/Binding Arc identity
on reload or implement a runtime reload manager.

## Verification and boundary

Synthetic hand cases distinguish row/column confusion, absent/double reflection,
noncommuting hierarchy, non-DFS palette and an explicit non-node renderer frame.
They exercise the existing engine position kernel only with author-created
positions/weights. Other tests cover exact narrowing/storage/context failures,
generation framing/changes and immutable retention/native mixed-generation guards.

The ignored original opt-in does two fresh reads, compares canonical C010 bytes
to an explicit accepted baseline (therefore also C008/C009/pins/geometry), checks
reordered companion lists and corrupted joins, and constructs native Skeleton/
Pose/SkinBinding/SkinPalette with an explicitly caller-selected diagnostic frame.
It records no numeric original matrices or geometry in Git.

The B2B1 ignored original opt-in makes two fresh paired reads. It compares typed
canonical pretty+LF C010/C012 bytes against explicit accepted baselines, full
renderer/Mesh identities, ordered palettes/rootBone, exact authored TRS/bind bits
and all C012 attribute/index/influence arrays. The first pair remains alive and
unchanged across the second read. All four source sizes/hashes remain unchanged;
only a bounded metadata receipt is written to the explicit Agent1 output prefix.

The diagnostic pose is **SerializedDefaultsBeforeRuntime**, not bind/idle/clip0.
Its renderer frame is **CallerSelectedDiagnosticNodeFrame**, not a captured Unity
Renderer frame. Authored mesh is not a proved current LOD/clothing selection.
No animation sample, handedness override, procedural parenting or runtime frame
is supplied. C012 provides source positions and authored N2/N4 influences through
the paired companion; `SourceRig` itself still holds no geometry arrays. B2B1
does not convert them or construct an original PreparedSkin. A distinct bounded
cache/normal-client bridge, explicit native association/basis conversion,
normal/tangent skinning, clip evaluation, client draw and original visual parity remain
separate work. Desktop publication does not change for this source-only stage.
