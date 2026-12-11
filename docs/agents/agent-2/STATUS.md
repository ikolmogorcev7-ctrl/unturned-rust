# Agent 2 — CONTENT-010

Task: CONTENT-010
Branch: `codex/agent-2-content`
Base/ff-only checkpoint: `93bd0bd48466f07117c967902ac4d1e060051df25360f51bdc296d330e47bd44`.
Implementation checkpoint: `e76a9393d1510ab4bc9e961c95f8e71152ec5b1dd942e2acbdab4a2c79fb6325`.
Tested Rust head: `38ee3f3a234a4e49f9e56a98de4524f5ca305ada81d85e1ead094052c86c56ae`.
Stage: all local checks and final original repeat PASS; NEW draft PR prepared for lead acceptance.
After tested Rust head only own notes/receipt; exact final documentation head and CI belong to the NEW PR.
CONTENT009/PR19 verified merged; not reused. No self merge.

Startup clean; `git fetch origin`, `git merge --ff-only origin/codex/native-foundation` PASS.
AGENTS/TASKS/ARCHITECTURE/DEPENDENCIES/current PROGRESS/assignment10/previous STATUS/C008 SDK/C009 layout read.
EnvironmentProbe PASS; Agent2 target/cargo-home/temp/cache/outputs on D. No reset/rebase/force.
No common cache/Cargo/lock/CI/engine/client/audio edits; SDK/Steam only read, no Unity/CLR.
Whitelist ownership PASS10files at tested head; policy regressions52cases PASS.

Implemented separate callable APIs:
- tail::verify_layout_tree: sealed proof of the complete78-node logical class137 TypeTree.
- tail::{validate_context,read_tail,read_bound_tail}: context/SHA/count/span/remaining/work gates,
  raw signed rootBone PPtr/AABB bits/DirtyAABB/padding; unknown layout Unsupported before callback.
- joins::{graph_fingerprint,validate_root_bone}: exact identity/class/owner/scope/links/current graph.
- root_bone::{audit_original_character_bindings,write_original_character_bindings}: new companion;
  thin import assembly, unchanged C008/C009 projections, guards and counters.
Successful raw fields survive later join failure. Only Resolved+current fingerprint permits indices.
Wrong target class in source adapter is Unresolved with actual class diagnostic; pure join has WrongClass.
Authored null and unknown remain distinct; no name/SDK Spine/slot0/descendant fallback.

Layout: Unity2022.3.62f3/serialized22/LE/platform19/class137/typeclass137/unstripped/scriptIndex-1/noScriptId.
Opaque old_type_hash3b77c18ac0a8bce8b69803db72f96b7f matches targets and core reference.
Full map/refhash0 verified on live core TT; separate class137 production fingerprint
`ef0ba43a89c6fdd29eedd01ea76992cbae1f4a1d5688c2d1faf72008128cb401`.
Core117317144B/SHAa3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf,
SHA-verified private snapshot + pre/post source hashes. Complete sources/licenses/field map:
[CONTENT-010-LAYOUT.md](CONTENT-010-LAYOUT.md). Metadata/hash/prefix/tail target reads share C009 FrozenSource.
Reference bounded existing loader512MiB input/2GiB expanded scratch/64MiB dictionary; ~1.34GiB D scratch.
No RSS/benchmark claim. New tail64KiB/object, max32materials/256bones/256blend weights,
16KiB references/4096logicalwork, two-renderer raw budget128KiB; scene links64KiB before hash,
1MiB scene-read budget; identities inherited bounded1,024/32MiBhash. Companion2MiB, outer32MiB.

First candidate original proof PASS76.24s: fresh content-010-probe-v1/v2.json,
390961B each SHA7450b1d5f2ff90d26cb3bb1666090906e6e9abf28ff1da0c38933dde14777762.
C008307170B/SHAfb40732b0ee7ae430a26100608036acd679bbee2f0fe3475c0e0a8b2cf52e47e,
C009352704B/SHAd4d972009933ae26ceee7eecaaaebaa47bed67ded47cde705634bac841f15b4e:
canonical source-typed bytes match accepted baselines for BOTH imports, mesh identities/geometry unchanged.
Both original renderer3516/3506:392B, prefix352/tail40/consumed392, dirty0/padding000,
AABB finite/nonnegative; work129 each; raw captures784B/identity hashing2629B.
RawPPtrfileID0/pathID2805 -> class4Transform152B,
SHAfec968d5ce2c05bacb04ee1c1f5d2bd838c4722ae418e1acd3d50f3cac745ef7.
Owner GameObject2241, parentTF2813, children2791,2799,2783,2883,2861,2880,3147.
Graph node9 observed nameSpine AFTER exact source join. Hips2766/2775 are siblings underTF2813.
Graph generation090ad801a1200d34f2a894bca09658f3e12b5f0ff206c581e6d1f0b34a577de0.
All30nodes/2meshes/652vertices/2clips/legacy limitations and exact Mesh pins remain byte-identical.

Fresh CONTENT010:30 NEW synthetic tests,15tail/layout/budget +15identity/graph joins.
Final workspace at tested Rust head916PASS/31explicitignored/0fail; includes all30 new tests.
Old regressions are compatibility coverage, not new rootBone evidence. Original opt-ins are separate below.
Rehashed malformed layouts/counts/truncations/AABB fail with correct SHA, not only hash mismatch.
Context/count/work/reference/span/overflow gates keep capture0; malformed captured bytes keep afterCallback0;
valid source invokes each once. Null/unresolved/wrong-class/out-of-scope/stale generation/owner/order/cycles,
nonDFS palette/hips siblings covered. Peer read-only source/layout review PASS; provenance/scene-budget
refinements fixed before final proof. Initial Clippy test-module ordering corrected without lint suppression;
final workspace --all-targets -Dwarnings PASS43.84s.

Exact check commands (all Cargo through own wrapper; logs Agent2 outputs/content-010-*):
- .\tools\dev.ps1 -Agent 2 -EnvironmentProbe
- .\tools\dev.ps1 -Agent 2 -CargoArgs @('fmt','--all')
- .\tools\dev.ps1 -Agent 2 -CargoArgs @('clippy','--workspace','--all-targets','--locked','--','-D','warnings')
- .\tools\dev.ps1 -Agent 2 -CargoArgs @('test','--workspace','--locked')
- .\tools\dev.ps1 -Agent 2 -CargoArgs @('test','-p','native-assets','--no-default-features','--lib','--locked')
- .\tools\dev.ps1 -Agent 2 -CargoArgs @('build','--release','--workspace','--locked')
- .\tools\dev.ps1 -Agent 2 -CargoArgs @('test','-p','native-assets','--lib','--locked','bundle::character::root_bone','--','--nocapture') ->30PASS/1ignored
- .\tools\dev.ps1 -Agent 2 -CargoArgs @('test','-p','native-assets','--lib','--locked','bundle::character::root_bone::probe::original_renderer_layout_bridge','--','--ignored','--nocapture') ->PASS27.67s;
  content-010-layout-probe.json22091B/SHA8994b49b9d3be6a87e1f19dcd9ab48e59e9b51399cd9af4c97d587118657c5e1.
- .\tools\dev.ps1 -Agent 2 -CargoArgs @('test','-p','native-assets','--test','original_character_bindings','--locked','--','--ignored','--nocapture')
  Env explicit UNTURNED_ORIGINAL_ROOT=D:\SteamLibrary\steamapps\common\Unturned;
  UNTURNED_C008_BASELINE_REPORT=Agent2outputs/content-008-final-v1.json;
  UNTURNED_C009_BASELINE_REPORT=Agent2outputs/content-009-final-v1.json;
  UNTURNED_CHARACTER_BINDINGS_PREFIX=content-010-probe (candidate); final prefix=content-010-final (PASS below).
- After own EnvironmentProbe: tools/check-ownership.ps1 -BaseRef <base above> -HeadRef HEAD -HeadBranch codex/agent-2-content -PullRequestBody 'Task: CONTENT-010'
- tools/tests/check-ownership.Tests.ps1 ->52PASS. Git diff --check PASS.

Dependency proposal: optional upstream bounded class137 tail/DTO with source Region/hash/context gate;
no private API/vendor patch or new dependencies needed for this slice. General layout registry/persistent
proof cache and shared skeleton DTO belong to lead. Native reflected-Z bind/renderer-to-mesh space,
pose evaluation, source animation evaluation and runtime reload consumer remain separate prerequisites.
Installed game version remains unverified; proven Unity layout is not a game-version claim.

Final build checks PASS: no-default library149/0fail; release workspace --locked PASS4m38s;
fmt --all -- --check PASS. Cargo workspace summary916PASS/31ignored/0fail (30test binaries/doc summaries).
No Rust changes after tested head. Final original newprefix=content-010-final PASS with added assertions
for observedPPtr2805/owner2241/parent2813/7orderedchildren/hips siblings/full78-node proof and raw limits.
Final original PASS59.84s at tested Rust head: TWO fresh imports content-010-final-v1/v2.json;
390961B each SHA7450b1d5f2ff90d26cb3bb1666090906e6e9abf28ff1da0c38933dde14777762.
All additional source-pointer/layout/owner/order/hips assertions PASS; accepted C008/C009 bytes unchanged.
Independent Node proof PASS: bounded full source hashes for all4files, both published bytes equal,
parsed legacy comparisons and exact metadata/ordered joins; metadata-only content-010-receipt.json.
After own EnvironmentProbe: & 'C:\Users\User\.cache\codex-runtimes\codex-primary-runtime\dependencies\node\bin\node.exe' 'D:\UnturnedRust\agents\agent-2\cache\content-010-independent.cjs'.
Nodev24.22.3 used explicitly; initial PATH selected obsolete BracketsNode6 lacking node:fs, rerun corrected;
this auxiliary tool resolution issue required no Rust/dependency change.
Final fmt: tools/dev.ps1 -Agent2 -CargoArgs @('fmt','--all','--','--check') PASS.
All immutable mesh guards/source projections unchanged; no raw numeric assets in Git.
New PR head/CI receipt is recorded on GitHub and own Agent2 outputs after documentation-only final commit;
CI statuses are not preclaimed here. Self merge prohibited; lead acceptance pending.
