# Agent 2 — CONTENT-013 (in progress)

Task: CONTENT-013. Branch codex/agent-2-content. Exact assigned clean ff-only base
`b3adff19b86dd91468d451a2975d70b17693cc68a3af60e67eda6192923fb6df`.
Startup clean. NO fetch/prune/gc; lead supplied shared objects/refs. Merge --ff-only
exact SHA and EnvironmentProbe Agent2 PASS. CONTENT012/PR24 accepted; not repeated.
New appearance module + SAME FrozenSource callback assembly, public Material/renderer
readers; old geometry/preflight/curves/rootBone/pins/cache/source-rig immutable.
First original discovery PASS117.68s, two22507B/SHA8d037a99 reports, C008..C012 byte-equal,
four sources unchanged. First observed closure frozen content013/observed-closure.json:
one Material21 resources.assets:2/976B,9texture-envs/16floats/3colors,6authorednull/
3Texture2D object refs/1Shader identity; tail4B. Final checks pending.
AuthoredPrefabDefaultBeforeHumanClothes / RuntimeHumanClothesOverridePending mandatory;
DoubleSidedGI unavailable public reader, texture payload/pixels/sampler/color-space NotAdmitted.

## Historical accepted CONTENT-012 checkpoint

Task: CONTENT-012
Branch: codex/agent-2-content.
Exact assigned clean ff-only base before edits:
`5d737d4d5c8b2235036d9b1ad5caf7e64eef1fa3ae89ad8a5e8d2363fd1f7a25`.
Implementation and tested Rust head:
`d629416e3651d533478903429e8554d2ef7121b3e84aed4c1612c17547a1bf79`.
Status: all required local/source checks PASS; NEW draft PR prepared for lead acceptance.
Only own notes/metadata receipt follow tested Rust head. Final documentation head,
PR/CI exact merge parents are recorded in NEW PR and own outputs/content-012-handoff.json.
CONTENT011/PR23 verified merged f2323e9e; accepted INT011, not reused.

Startup clean, no unfinished changes. git fetch origin; git merge --ff-only
origin/codex/native-foundation; exact HEAD recorded above. EnvironmentProbe Agent2 PASS.
Read current AGENTS/TASKS/assignment12/ARCHITECTURE/DEPENDENCIES/PROGRESS,
SOURCE_RIG/NATIVE_RIG contracts, own prior STATUS/C009/C010/C011 notes/receipts/SDK note.
Own worktree/runtime on D. No reset/rebase/force/self-merge, Steam/SDK writes,
Unity/CLR/vendor/private-reader changes. No common cache/Cargo/lock/CI/engine/client/
renderer/audio/curves/rootBone/raw/frozen/pin edits. before_decoder visibility-only hunk.

Implemented bundle::character::geometry::{audit_original_character_geometry,
write_original_character_geometry}: private immutable owned SourceSkinnedMesh pair,
source positions/normals/tangents/UNorm8-decoded f32 colors/full UV0, authored ordered
submesh indices/raw facts, palette and exact N2/N4 weight bits/index components.
Raw presence/dimensions/formats/stream/offset retained separately; absent differs
from zero. N2 decoded tail must be exact +0bits/index0, then excluded from arrays,
counts and new hash. No synthesize/normalize/clamp/reorder/conversion/defaults.
New sum-domain f64±1e-4 validation does not redefine old raw/SkinAudit semantics.

Gate and decoder read identical private FrozenSource Regions. Existing raw preflight
and independent exact object SHA+size pins retained; generic before_decoder reused.
Public pinned MIT unity-rs-core0.6.3 read_mesh_geometry; no new decoder/dependency.
mesh.rs178891B SHA987db172af25fcfefdcbe6aee49e539e088993372552447a8b50a60a087c3922 verified.
Unity2022.3.62f3/format22/LE/platform19/class43/typehashc18fd529f71dbfc0f9b3cdbfb98ea7cd;
accepted239-node b6dd59db... layout provenance retained. Installed game version unverified.

Fresh final original PASS129.33s (compile1m37 separately), TWO imports at tested Rust head:
outputs/content-012-final-v1.json and-v2.json,41412B each,
SHAe5fd94838273f3811b6e0d4d1814d89a483ce02149e9de72b2705f99d9d99bf5.
All payload bits/presence/order/submesh facts/N2-N4 arrays equal, no raw dump on failure.
All four source/reference files unchanged before/after; exact hashes in receipt.
652V/1830I/1680weights+1680indices; raw54764B, new callbacks2 +legacy Mesh reads2.
New logical output77304B, retained62744B; attributes+indices moved49048B,
authored prefix copy13440B, transient fixed4skin20864B/legacyUV05216B,
resident47344B/source-u32-index7320B; owned source strings902B. Not RSS/allocator bounds.
1815/renderer3516:464V1464I,N2/928pairs,43104retainedB,
FP12fe2cd4a8a4f295e94c6a061853f0b284be8e7e2648dac01ed1217ff016a28e.
1818/renderer3506:188V366I,N4/752pairs,19640retainedB,
FPd7183d7bf1b8d04e1f3655eff07f7606d9a8e9fb5c4bae784bfbbe16d3aa43d2.
Pair generationdc8294550dc5bfedc519f68276d9662fd5a428ed5a43c41ce524197c69cbe733.
Legacy C008307170B/fb40732b...,C009352704B/d4d97200...,C010390961B/7450b1d5...,
C011239365B/610ade2c... direct typed canonical bytes unchanged; full SHA in receipt.
Old geometry1815:3faab383.../1818:ec752fb1... unchanged; C011 raw keys unchanged.

Fresh required checks, all via tools/dev.ps1 -Agent 2 -CargoArgs:
- @('fmt','--all','--','--check') PASS.
- @('clippy','--workspace','--all-targets','--locked','--','-D','warnings') PASS7.98s.
- @('test','--workspace','--locked') PASS1094ordinary/40ignored/0fail;
  982unique/112reused;46new geometry tests. Old tests are regressions, not new source proof.
- @('test','-p','native-assets','--no-default-features','--lib','--locked') PASS149/0fail13.61s.
- @('build','--release','--workspace','--locked') PASS3m07s.
- @('test','-p','native-assets','--lib','bundle::character::geometry','--locked')
  targeted46/0fail/0ignored PASS0.75s:7fixture/8attributes/14influence/8join/9root tests.
- @('test','-p','native-assets','--test','original_character_geometry','--locked','--','--ignored','--nocapture')
  PASS129.33s. Explicit UNTURNED_ORIGINAL_ROOT plus four separate baseline variables
  UNTURNED_C008/C009/C010/C011_BASELINE_REPORT=own outputs/content-008/009/010/011-final-v1.json;
  UNTURNED_CHARACTER_GEOMETRY_PREFIX=content-012-final (create-new; future run needs NEW prefix).
- tools/tests/check-ownership.Tests.ps1 PASS117cases; check-ownership.ps1 against assigned
  base/HEAD and Task: CONTENT-012 PASS (final receipt scope rechecked after documentation commit).
- git diff --check PASS; fresh independent bounded Node metadata/source-profile/legacy
  fingerprint verifier PASS; receipt21412B. Full logs outputs/content-012-*.log, helper own cache.

Budgets before read/decode/retention:2Mesh/raw4MiB each8MiB aggregate; old limits
50kV/150k decodedI/32submeshes/256binds/16channels/resident4MiB/8MiB numeric perMesh.
Aggregate100kV/300kI/64submeshes/512bindrefs/400kpairs/16MiB numeric/64KiBstrings,
1KiB perstring. Aliased source index ranges charged as separate output arrays BEFORE
callback. Metadata borrowed view≤2MiB INCLUDING LF, outer32MiB unchanged, create-new.
Versioned explicit LE full-payload hash; no decimal float/platform-layout hashing.
Independent exact-source static review: no P1/P2. No local GPU test needed or run.

Earlier test-only issues, resolved before final checks: moved borrowed test value;
Windows boundary test needed canonical source root; raw-array leak scan confused
packed field-name string with object key. Probe143.00s was FAILED, not used as final PASS.
Final repeat fresh prefix proved intended checks; test assertions were corrected, not weakened.

Remaining boundaries: known exact source N2/N4 admitted; no PendingRawInfluences fallback.
Unknown channels/layouts/packed/streamed/variable profiles explicit Unsupported.
No B2 instance/frame/LOD/native renderer frame, reflection/UV policy, animation evaluator,
normal/tangent deformation/material binding or original render parity. Legacy blockers
retain their old meanings. No new cache, native DTO or runtime loader/publication.
Dependency proposal: no new upstream reader/dependency needed. Lead B2 joins full
Mesh/renderer identities+graph/payload generations with SourceRig, then supplies explicit
native instance/frame/pose/LOD and conversion policy. Shared API/cache changes stay lead-owned.
Full evidence/memory/commands in CONTENT-012.md + content-012-receipt.json.
