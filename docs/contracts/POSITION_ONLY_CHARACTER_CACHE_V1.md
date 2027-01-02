# POSITION_ONLY_CHARACTER_CACHE_V1 — bounded neutral position data

Root CHAR-RIG001B2B2A. A distinct optional cache, available with assets default
features disabled. No SourceRig constructor/Deserialize, Unity decoder, engine
production dependency, pose evaluator, source exporter or client loader is added
by this substage. C014/G015 and their paths remain independent.

## Format choice and authority

The unpublished JSON design is replaced by a small canonical binary cache.
Fixed field widths and count prefixes permit a shared budget check before every
nested allocation, without a second JSON object graph or parser scratch. This
is a NEW native cache codec, not another original Unity/source decoder. Existing
scene/material/audio/surface schemas and their bytes remain unchanged.

CacheValidated means bounded structure and internally consistent data only.
Declared original generations/hashes are provenance labels; a self-hash does
not authenticate source files, sealed layout proof or omitted C012 channels.
The later live exporter must use read_original_with_geometry and full source
joins. Normal/tangent/color/UV arrays are explicitly omitted. This cache cannot
recompute the full C012 payload digest. No actual runtime selection, frame,
bind/default correspondence, clothing/material, animation or parity is proved.

Source values stay source-space and retain f32 bit patterns. Basis tag1 means
Unity source Z+, bind storage tag1 declares row-major authored rows, pose tag1
means SerializedDefaultsBeforeRuntime, selection tag1 means RuntimeUnproven.
Only a later native client reflects TRS/binds/positions and winding once. N2 is
stored as exactly two authored pairs; native fixed4 padding is later work.

## Public model

Module: native_assets::cache::character. Result<T> uses String errors without
numeric payload dumps. Input DTO fields are public and caller-owned; the admitted
PositionOnlyCharacterCache has private state, shared data() and generation()
views, no Deserialize/Clone or mutable getter. Input clone is an explicit caller
copy, not a cheap cache clone or source capability. ObjectIdentity is reused from
rig_source (filename, signed i64 pathID, i32 class, u64 size, SHA256[32]).

CacheInput: provenance:DeclaredProvenance; sources:Vec<ManifestInput>;
nodes:Vec<NodeInput>; skins:Vec<SkinInput>.
DeclaredProvenance: rig_content, graph, geometry: each [u8;32].
ManifestInput: path:String, bytes:u64, sha256:[u8;32].
NodeInput: transform:ObjectIdentity(class4), owner:ObjectIdentity(class1),
parent:Option<u32>, translation_bits:[u32;3], rotation_bits:[u32;4],
scale_bits:[u32;3]. Parents may be later in the ordered array; cycles reject.
SkinInput: renderer:ObjectIdentity(class137), mesh:ObjectIdentity(class43),
renderer_node:u32, root_bone_node:u32, palette_nodes:Vec<u32>,
bind_rows_bits:Vec<[u32;16]>, positions_bits:Vec<[u32;3]>,
influence_dimension:u8, weight_bits:Vec<u32>, palette_slots:Vec<u32>,
source_index_count:u32, triangle_indices:Vec<u32>, submeshes:Vec<SubmeshInput>.
SubmeshInput (all u32 except topology:i32): ordinal, output_start, output_count,
first_byte, index_count, topology, base_vertex, first_vertex, vertex_count.

Public API:

```rust
PositionOnlyCharacterCache::try_new(input: CacheInput) -> Result<Self>
PositionOnlyCharacterCache::data(&self) -> &CacheInput
PositionOnlyCharacterCache::generation(&self) -> &[u8; 32]
from_bytes(bytes: &[u8], expected_generation: Option<[u8; 32]>)
    -> Result<PositionOnlyCharacterCache>
write_to(cache: &PositionOnlyCharacterCache, writer: impl std::io::Write)
    -> Result<()>
```

An optional expected generation checks equality with caller-supplied bytes; it
is not an authenticity certificate. No filesystem publication/overwrite API in
this substage. The later exporter must reuse source_io atomic create-new logic.

## Exact canonical wire

All integers little-endian. Header48: magic8 ASCII UPOSCHR1, version:u32=1,
payload_bytes:u32, generation:32bytes. Exact file length=48+payload_bytes;
unknown version/tags, truncation and any trailing byte reject.

Generation=SHA256(domain ASCII "unturned.position-only-character-cache/v1"
followed by NUL, version LE u32, canonical payload bytes). The generation field
itself is excluded. It is an integrity/content key, not source authentication.

Payload order: four u8 tags above; provenance rig_content/graph/geometry;
sources; nodes; skins. Every Vec starts with u32 element count. A String is
u32 UTF-8 byte count followed by exactly those bytes. ObjectIdentity order is
serialized_file:String, path_id:i64, class_id:i32, object_bytes:u64,
object_sha256:[u8;32]. Manifest/Node/Skin/Submesh order follows the field lists
above. Parent is u32::MAX for None, otherwise the node ordinal. Bit arrays contain
their fixed number of LE u32 words without row length prefixes. Each individual
Vec still has its own count; malformed count relationships reject.

The hash covers every tag, identity, bit, source declaration, order and index.
Duplicate/conflicting identities and source paths reject, not first-winner.
Fixed widths mean no JSON fields, recursion or alternate float spelling.

## Shape and semantic admission

Sources1..16; each declared source1..128MiB, aggregate<=256MiB. This is a new
provenance-metadata cap, not an importer I/O cap (actual four files182634708B).
Relative source paths: bounded UTF-8, no traversal/root/empty component/backslash/
ADS; filenames identify exactly one declared source by final component. All
identity filenames are bounded plain filenames; pathID nonzero, object size
1..4MiB and expected class. Each referenced filename must occur exactly once.
Conflicting hashes/sizes/classes for one file/pathID reject. Node transforms,
owners, skin renderer/Mesh identities are unique for their respective roles.

Nodes1..256, skins1..2, palette1..256/skin, bind count=palette count. All parents,
renderer_node, ROOT_BONE_NODE and palette ordinals must be in graph range. Each
skin renderer belongs to a distinct renderer_node. No rootBone-as-frame inference.
Translation/scale/positions finite with absolute value<=1e6. Quaternion finite,
squared norm within1e-4 of1 without normalization. Binds finite, affine last row
exactly[0,0,0,1] numerically; signed zero bits retained. Singularity/inverse and
native arithmetic overflow still belong to fallible native construction later.

Vertices3..50000/skin, total<=100000. N exactly2 or4; weights/slots count=V*N.
Weights finite in[0,1], per-vertex sum within1e-4 of1, no repair/normalization.
EVERY authored slot <palette length, including zero-weight slots.
Indices3..150000/skin, total<=300000; triangle list and every index<V.
Submeshes1..8, ordinal0..S-1, contiguous output ranges cover flat indices,
output_count=index_count and multiple3, topology=0 (i32), base_vertex=0;
first_byte aligned2, first_byte/2+index_count<=source_index_count<=150000;
source vertex ranges bounded within V, every submesh index in its declared range.
Empty individual submeshes may remain empty; total geometry must be nonempty.

## Budgets before allocation

MAX_FILE_BYTES=8MiB INCLUDING header; MAX_NUMERIC_BYTES=8MiB;
MAX_OWNED_BYTES=10MiB for explicit retained Vec capacities and String capacities;
MAX_STRING_BYTES=64KiB across all owned strings, individual string<=1024bytes.
Numeric count includes graph bit arrays/parents, palette/binds, positions,
weights/slots, indices and submesh numeric records. Shape maxima main arrays are
5.6MB plus bounded graph/identity/submesh framing, well below8MiB; prove the exact
maximum writer length with a counting sink. Never increase caps to pass a test.

Decoder checks input/header/hash/expected-generation before payload allocations.
Each declared count is checked against its local cap, shared aggregate ledger,
checked products, and remaining minimum wire bytes BEFORE reserve/element parse.
Oversized third skin rejects at its count, without reading its payload. No
unbounded read_to_end, Vec::with_capacity(untrusted), implicit geometric growth,
serde_json::Value or independent unbounded DTO graph. Use try_reserve_exact;
charge requested capacity before allocation and verify actual capacity afterward.
All nested strings/containers share the ledger, not fresh per-skin budgets.

try_new accepts already allocated caller inputs but validates counts, numeric
bits and actual Vec/String capacities before retaining/moving them. It does not
clone numeric arrays. Decoder moves its checked input into the admitted cache,
not a second copy. Input slice storage<=8MiB and retained cache<=10MiB coexist;
caller encoding Vec, allocator/driver internals and RSS are separate categories.
Writer counts bounded bytes before each write and propagates short writes/errors;
failed output is a caller-owned partial stream, not published filesystem state.

## Acceptance and stop line

Author-created N2/N4 roundtrip, signed zero/order/all identities preserved;
independent canonical hash golden vector and little-endian framing checks;
every corrupt tag/count/reference/cycle/weight/slot/submesh/class/hash/trailing
case rejects. Tests include shared aggregate/capacity/string cap+1, tiny truncated
streams with huge declared nested counts, oversized third skin, zero-weight bad
slot, rootBone bounds, partial/erroring writer and maximum-shape counting writer.
Instrument decoder reservations so rejected counts do not reserve payloads first.
Normal no-default build/tests plus standard project checks. No original decode,
native PreparedSkin, client or GPU claim from synthetic codec tests.
