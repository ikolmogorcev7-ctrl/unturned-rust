# RIG_INSTANCE_V1 — coherent native pose and renderer palettes

CHAR-RIG001B2A is a native engine prerequisite independent of CONTENT012 geometry
and GPU013 draw work. The original source adapter, geometry admission, animation
evaluator, native conversion and original renderer-frame evidence remain separate.
No assets dependency, new crate/cache schema, GPU path or runtime publication.

`engine::rig::RigInstance` captures one existing Skeleton Arc and an ordered slice
of1..16 existing SkinBinding Arcs. Every binding must reference that SAME skeleton;
all associations are checked before mutable state allocation. Binding order is
caller-supplied, never a renderer/Mesh identity lookup or palette/rootBone inference.
Sharing immutable skeleton/binding Arcs between multiple instances is valid.

Each update receives complete native local Affines, explicit instance_world and
exactly one explicit renderer_world per binding. There is no implicit node frame,
identity fallback, bind-pose fitting or source TRS/clip/default pose assumption.
Existing Affine/Pose/SkinPalette validation and arithmetic are reused unchanged.

Pose and each SkinPalette already publish transactionally in isolation. Calling
them successively can still expose a new pose/first palette alongside an old
second palette when that later calculation overflows. RigInstance owns published
and pending states and swaps the WHOLE state only after all calculations succeed.
Any count, arithmetic or revision error retains all preceding pose/palette/frame
bits and the publication revision. Before first success, frame() is NotEvaluated.
Failed pending data is private and overwritten by the next complete update.

The readonly borrowed RigFrame exposes pose and an indexed RigRendererFrame pairing
palette with placement from the SAME successful update. Rust borrowing prevents
updating or replacing that instance while a view is in use. Revision is only its
checked u64 successful-publication count; exhaustion rejects without mutation.
Revision is not a global instance ID, tick, source digest or reload token. Equal
counts/Arc topology do not establish original source identity. The later source
adapter must validate complete source identities/generations before construction.
Existing PreparedSkin exact Binding Arc guards remain effective across reloads;
sharing a binding between instances intentionally permits reuse of immutable mesh.
No public mutable Pose/SkinPalette or new detached snapshot constructor is added.

All result vectors are allocated at construction; updates reuse buffers and only
swap states. Both states retain existing transactional inner buffers, so four world
matrix arrays and four palette arrays coexist. Maximum explicit matrix payload:
4*(4096+16*256)*64 +2*16*64 =2,099,200B (about2.002MiB). Actual instance payload is
4*(node_count+sum(palette_len))*size_of(Affine)+2*renderers*size_of(Affine).
Shared immutable topology/binds, Vec/Arc/control metadata and allocator costs are
additional; this is neither a total allocation/RSS bound nor a speedup claim.
No global/per-character thread pool, I/O, locks or per-update collection creation.

Acceptance uses author-created native fixtures: distinct renderer frames/bind
order; complete rollback when the LAST palette overflows after earlier success;
pose overflow; first-failure unavailability; count/bounds errors; recovery and
bit-identical repeats; independent instance state; exact reload association guards;
revision exhaustion; unchanged owned-buffer pointers/capacities across updates.
Existing rig math/serial/parallel tests remain regressions. Original numeric assets,
Unity frame samples, clips, normals/tangents and production draw are not evaluated.
