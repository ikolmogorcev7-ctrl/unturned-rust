# Agent 2 — CONTENT-010

Task: CONTENT-010
Branch: `codex/agent-2-content`
Base/ff-only checkpoint: `93bd0bd48466f07117c967902ac4d1e060051df25360f51bdc296d330e47bd44`.
Stage: implementation and synthetic checks in progress; no original rootBone result claimed yet.

Startup clean; git fetch origin + git merge --ff-only origin/codex/native-foundation PASS.
AGENTS/TASKS/ARCHITECTURE/DEPENDENCIES/current PROGRESS/assignment10/previous STATUS/C008 SDK/C009 layout read.
EnvironmentProbe PASS; Agent2 target/cargo-home/temp/cache/outputs on D. No reset/rebase/force.
CONTENT009/PR19 accepted through INT009; this is a separate task and will use a NEW draft PR.

Fresh original layout probe through tools/dev.ps1 -Agent2 PASS27.67s (test execution; compilation separate).
Command: .\tools\dev.ps1 -Agent 2 -CargoArgs @('test','-p','native-assets','--lib','--locked','bundle::character::root_bone::probe::original_renderer_layout_bridge','--','--ignored','--nocapture')
Explicit UNTURNED_ORIGINAL_ROOT=D:\SteamLibrary\steamapps\common\Unturned.
Output: Agent2 outputs/content-010-layout-probe.json, 22091B,
SHA2568994b49b9d3be6a87e1f19dcd9ab48e59e9b51399cd9af4c97d587118657c5e1.
Actual class137 core TypeTree78 nodes matches old_type_hash3b77c18ac0a8bce8b69803db72f96b7f,
Unity2022.3.62f3/serialized22/LE/platform19/class137/typeclass137/scriptIndex-1/noScriptId/unstripped.
Both original renderer3516/3506 have392bytes,352prefix/40trailing; the complete TypeTree (not40size)
proves RootBone PPtr12/AABB24/DirtyAABB1+align4. Full bridge/source hashes/license: CONTENT-010-LAYOUT.md.

Implemented separate companion and sealed full-map layout proof; rootBone resolution tests in progress.
Same C009 FrozenSource Regions bind target metadata/hash/prefix/tail to immutable renderer bytes.
Core reference uses exact hash/size and SHA-verified private snapshot, bounded existing BundleReader.
Old C008/C009 meaning/output and all mesh pins/preflight files remain unchanged.
Next: compile, meaningful malformed/budget/join checks, two fresh original companion reports,
exact C008/C009 baseline comparison, workspace checks, metadata-only receipt and NEW draft PR.
No common cache/Cargo/CI/engine/client/audio changes, SDK/Steam only read, no Unity/CLR.
Dependency proposal: optional upstream bounded class137 tail API; no new dependencies needed for this slice.
Source rootBone evidence will not close native bind-space, pose evaluation or animation evaluation.

First candidate original proof PASS76.24s: fresh content-010-probe-v1/v2.json,
390961B each SHA7450b1d5f2ff90d26cb3bb1666090906e6e9abf28ff1da0c38933dde14777762.
C008307170B and C009352704B canonical outputs exactly match accepted reports; geometry/pins unchanged.
Actual rawPPtr for both renderers: fileID0/pathID2805, class4Transform152B,
SHAfec968d5ce2c05bacb04ee1c1f5d2bd838c4722ae418e1acd3d50f3cac745ef7.
Owner class1/path2241, parentTF2813, orderedchildren2791,2799,2783,2883,2861,2880,3147.
Current graph node9 display-nameSpine (observed after source join, not used to select target).
Left_Hip2766/Right_Hip2775 are siblings under graphnode4; palette16 keeps its authored order.
Complete live78-node/reference_type_hash0 verification produced separate class137 fingerprint
 ef0ba43a89c6fdd29eedd01ea76992cbae1f4a1d5688c2d1faf72008128cb401.
Target offsets63678928/63675008, prefix352/tail40/consumed392, dirty0/padding000,
AABB finite/nonnegative; work129 each; separate rawcapture784B/identity hashing2629B.
New original regressions now assert these observed facts. Final newprefix repeat still pending.
Read-only peer review confirmed all78logicalmap tuples, sameFrozenRegion and unchanged legacy counters.
A reference snapshot provenance gap and scene-link64KiB-before-hash refinement were fixed before final proof.
Invalid class targets stay Unresolved with explicit actual-class diagnostic in source adapter;
pure joins API also exposes WrongClass. Failed/stale joins retain candidate palette as evidence only;
consumer must require Resolved+currentfingerprint. Runtime bind/pose/animation remain separate work.
