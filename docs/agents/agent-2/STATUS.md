# Agent 2 — CONTENT-008

Task: CONTENT-008
Branch: `codex/agent-2-content`
Base/ff-only checkpoint: `58f7bf7b5e1a3b274475b69a9151ce8644723edadd54b9a315d7e4e78ef031a7`.
Required934e69f ancestor verified; coordination CONTENT008/GPU009 present.
Head: stage commits below; exact final head will be recorded in the new draft PR.
Status: bounded implementation and 32 new synthetic tests ready; original typed audit/final checks in progress.

Startup: clean checkout, `git fetch origin`, `git merge --ff-only origin/codex/native-foundation` PASS.
AGENTS/TASKS/assignment/ARCHITECTURE/ROADMAP/DEPENDENCIES/PROGRESS/previous STATUS read.
`.\tools\dev.ps1 -Agent 2 -EnvironmentProbe` PASS; target/cargo-home/temp/cache/outputs ownAgent2 on D.
No reset/rebase/force, no Steam writes, no Unity install, no shared SDK lazy-fetch.

SDK selection: remote `Characters/Player_Client`, root-direct Third/Model_0 and Model_1;
legacy Animation111 Third slots0Idle_Stand and3Move_Walk. SDK evidence/23sourcehashes/DTO proposal:
[CONTENT-008-SDK.md](CONTENT-008-SDK.md). Runtime clothing override/reparenting is separate.

New `bundle::character::{audit_original_character,write_original_character_audit}`.
Separate source hierarchy/raw TRS/renderer palette/skin/animation evidence, no shared cache DTO.
Exact file/pathId/class/objectSHA joins, reciprocal expected child Transform/owner/parent checks;
unique Third/models/components; fixed max2meshes/2clips. Raw unknown is never repaired.
Mesh/clip TypeTrees are stripped in installed resources: strict versioned bounded typed adapters
are separate evidence. Typed skin does not prove original channel presence/padding, remains Unsupported.
RootBone binary tail is not guessed; unsupported installed rootBone retained with renderer trailing size.
Animation output always decoded_animation=false; compressed/streamed unknown remains Unsupported.

Fresh command:
`.\tools\dev.ps1 -Agent 2 -CargoArgs @('test','-p','native-assets','--lib','--locked','bundle::character')`
PASS **32 new tests /0failures**,286 unrelated tests filtered out. Log ownoutputs/content-008-targeted.log.
Covers joins/cycles/order/invalid TRS/matrices/indices/weights/raw absence/unknown compression,
before-source-read callback and failed read work retention, count/expansion/metadata budgets.
Unchanged previous tests are not claimed as fresh proof.

Original preliminary probe verified30nodes/2SMRs/16palette each/ThirdAnimation28refs;
read meshes1815/1818 and clips1953/1954 identities. That probe had no typed payload evidence
and is not final import proof. Current opt-in `--test original_character -- --ignored --nocapture`
with explicit UNTURNED_ORIGINAL_ROOT repeats two reports create-new in own outputs and rehashes
all inputs before/after. Final fingerprints/blockers/checks to follow after current run.

Limits: graph256nodes/64depth/64components/256children; scene64KiB perobject;
selected payload4MiB/object/16MiB work; identity hash32MiB/1024entries/64KiB chunks;
TypeTree32MiB materialized perobject; skin50000vertices/256bones/4influences/8MiB numeric;
clip512curves/16384keys/4096refs, typed8MiB allocations; final32MiB metadata envelope.
Logical/serialized/work limits are not an RSS guarantee. Only exactUnity2022.3.62f3,
serialized22/little-endian/Windows19 source layouts admitted. Metadata publication atomic create-new.

All original numeric skin/bind payload and reports stay in isolated D runtime; Git contains only
code, synthetic fixtures, SDK references, and a metadata-only receipt. No original meshes/clips/textures/raw dumps.
No audio_inventory/cache/effective/client/engine/launcher/Cargo/CI/shared docs changes.
Dependency proposal: no dependency additions; shared skeleton/skin/animation DTO proposal in SDK note,
source-presence proof/decoder support remains explicit prerequisite before runtime skinning/cache changes.
Next: original typed results, independent review, required fmt/Clippy/workspace/release checks,
new draft PR with Task line (PR15 not reused), final-head CI and lead acceptance. Do not merge.

Checkpoint2: read-only review found upstream packed NumItems allocation before bounds.
Fixed with exact two objectSHA+size pins BEFORE stripped mesh decoder and all-source
immutable hashed snapshots; unknown stripped payloads explicitly Unsupported before decode.
Snapshot lifetime covers hash+decode; source still checked pre/post. Added pin/snapshot tests.
Selected clip observedname+legacy flags checked, nestedblockers accurate, source budget work named
payload_source_bytes. Fresh Clippy workspace/all-targets/-Dwarnings PASS after fixes;
full final tests/original repeat still pending. Preliminary typed proof:464/188vertices,
16bindposes/palette each; Idle_Stand/Move_Walk30Hz/1s, no animation evaluation.
