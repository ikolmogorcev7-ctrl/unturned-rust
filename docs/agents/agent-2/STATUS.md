# Agent 2 — CONTENT-008

Task: CONTENT-008
Branch: `codex/agent-2-content`
Status: local checks complete; new draft PR prepared for lead acceptance. Do not merge.
Base/ff-only checkpoint: `58f7bf7b5e1a3b274475b69a9151ce8644723edadd54b9a315d7e4e78ef031a7`.
Required934e69f ancestor and CONTENT008/GPU009 coordination verified.
Production head: `cf34eea311118b13f5ce27fc67acae52a7e985b4f140d44d1f45334555814cb9`.
Final tested Rust head: `225c47bb6d73168a33487d75f0ad9088e639747c284021f66a43c612a59a114f`.
After this head only own notes/receipt; exact final documentation head and GitHub CI are recorded in new PR.
PR15 was accepted and is not reused. No reset/rebase/force or PR merge.

Startup clean; `git fetch origin` and `git merge --ff-only origin/codex/native-foundation` PASS.
AGENTS/TASKS/assignment/ARCHITECTURE/ROADMAP/DEPENDENCIES/PROGRESS/previous STATUS read.
`.\tools\dev.ps1 -Agent 2 -EnvironmentProbe` PASS; all build/cache/temp/outputs ownAgent2 on D.
SDK read with GIT_NO_LAZY_FETCH=1; missing exact blobs in own cache/content-008-sdk with pinned blob/hash checks.
Original Steam installation read-only; Unity not installed, shared SDK not modified.

New separate API `bundle::character::{audit_original_character,write_original_character_audit}`.
Selection: SDK remote `Characters/Player_Client`, unique root-direct Third, direct Model_0/Model_1
with one class137 each; one Third legacy Animation111, slots0Idle_Stand/3Move_Walk.
Actual names/legacy checked against SDK expectation. Ordered hierarchy/rawTRS/identities/objectSHA,
exact child Transform reverse joins, owner/parent/class/cycle checks; palette/bind-pose/index joins.
No C007 APIs/report meanings changed. Existing C007 source files are byte-unchanged in Git diff.

Final original proof:30nodes/2meshes/652vertices (464+188),16bindposes/palette each,
1Animation111/28cliprefs/2selected clips,30Hz/explicit length1s each, compressed flags false.
Numeric skin checks: no invalid indices/weights; sums within explicit1e-4 tolerance.
Three source fingerprints rechecked pre/post; immutable hashed snapshots bind object hash+decode.
Final reports307170bytes each, byte-identical SHA256:
`fb40732b0ee7ae430a26100608036acd679bbee2f0fe3475c0e0a8b2cf52e47e`.
Own outputs/content-008-final-v1.json and v2.json. Object hash work959562bytes;
payload source work136044bytes. Full numeric payload remains on D, metadata-only Git receipt excludes it.

Known limits/blockers retained (6): two unverified raw skin channel-presence/projection statuses,
two unavailable installed rootBone PPtrs (typed reader omits tail; SDK Spine not substituted),
two packed/muscle/streamed animation evaluation prerequisites. decoded_animation=false always.
Names/30Hz/1s are source metadata, not imported runtime motion. Full wardrobe/first-person/equipment
clips/procedural pose/retargeting/native rendering/reload are not implemented by this audit.
Source version remains installed-version-unverified; source SHA is exact, SDK/content parity not assumed.

Memory-safety review caught upstream0.6.3 packed NumItems reserve before decoded-count guards.
Stripped mesh fixed-layout decode now admits only the two exact verified objectSHA+size pins BEFORE
core decoder, from the same immutable snapshots. Unknown stripped meshes Unsupported before decode.
General packed-count preflight and source channel/rootBone exposure are explicit prerequisites,
not hidden by post-decode Unsupported. Independent read-only review confirmed guard closure.

Fresh character proof (not reused old results):
- 35 NEW synthetic tests PASS/0fail, including invalid joins/cycles/TRS/weights/matrices/counts,
  unknown compression, before-I/O/expansion/retention budgets, pin rejection, immutable snapshot/hash checks.
- Original opt-in PASS6.92s, TWO imports with real count/name/rate/length/palette assertions and byte comparison.

Separate freshly RUN project regressions (not additional character proof):
- workspace765 passed/24ignored/0failures (invocations, includes reused module tests).
- assets no-default library134 passed/0failures; import feature excluded here.
- fmt PASS; Clippy workspace/all-targets/locked/-Dwarnings PASS.
- release workspace/locked PASS2m08s. No GPU/runtime skinning or FPS claims.
- ownership policy40cases PASS; final changed paths checked at notes commit.

Exact commands, all from own assigned checkout (logs own outputs/content-008-*.log):
```powershell
.\tools\dev.ps1 -Agent 2 -CargoArgs @('fmt','--all','--','--check')
.\tools\dev.ps1 -Agent 2 -CargoArgs @('clippy','--workspace','--all-targets','--locked','--','-D','warnings')
.\tools\dev.ps1 -Agent 2 -CargoArgs @('test','-p','native-assets','--lib','--locked','bundle::character')
.\tools\dev.ps1 -Agent 2 -CargoArgs @('test','--workspace','--locked')
$env:UNTURNED_ORIGINAL_ROOT='D:\SteamLibrary\steamapps\common\Unturned'
$env:UNTURNED_CHARACTER_REPORT_PREFIX='content-008-final'
.\tools\dev.ps1 -Agent 2 -CargoArgs @('test','-p','native-assets','--test','original_character','--locked','--','--ignored','--nocapture')
.\tools\dev.ps1 -Agent 2 -CargoArgs @('build','--release','--workspace','--locked')
.\tools\dev.ps1 -Agent 2 -CargoArgs @('test','-p','native-assets','--no-default-features','--lib','--locked')
.\tools\check-ownership.ps1 -BaseRef 58f7bf7b5e1a3b274475b69a9151ce8644723edadd54b9a315d7e4e78ef031a7 -HeadBranch codex/agent-2-content -PullRequestBody 'Task: CONTENT-008'
.\tools\tests\check-ownership.Tests.ps1
```
Original command writes create-new; choose a NEW prefix for a future run. Earlier discovery/typed1
and initial snapshot-fixture failure logs are not final proof; canonical fixture roots fixed in225c47b.

Bounds:3snapshots128MiB/file; graph256nodes/64depth/64components/256children;
scene64KiB/object; selected payload4MiB/object/16MiB work; identity hash32MiB/1024entries/64KiBbuffer;
TypeTree32MiB materialized/object; skin50000vertices/256bones/4influences/8MiB numeric;
clip512curves/16384keys/4096refs, typed8MiB allocations; final32MiB pretty metadata envelope.
Logical/work/serialized bounds are not RSS guarantees. ExactUnity2022.3.62f3,
serialized22/little-endian/Windows19 source layouts only. Metadata publication atomic create-new.

Dependency proposal: no dependency additions. Minimal versioned skeleton/skin/animation DTO proposal
in SDK note covers mesh/rig/bind spaces, nativeZ D*M*D once, immutable asset generation vs pose,
reload joins and editor stable references. Raw channel/rootBone exposure and bounded packed-count
preflight must precede general unknown-content/runtime skinning. Lead owns shared DTO/cache changes.
No audio_inventory/cache/effective/client/engine/launcher/Cargo/CI/shared docs changes.

Saved checkpoints:78685b1 initial API/synthetics; cf34eea pin+snapshot guard;225c47b canonical fixture tests.
[Implementation](CONTENT-008.md), [SDK/DTO proposal](CONTENT-008-SDK.md), [metadata receipt](CONTENT-008.json).
Next: new draft PR final-head CI, lead reviews this exact head/limits and accepts or assigns prerequisite.
