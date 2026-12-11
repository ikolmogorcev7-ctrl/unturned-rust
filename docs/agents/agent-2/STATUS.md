# Agent 2 — CONTENT-009

Task: CONTENT-009
Branch: `codex/agent-2-content`
Status: local proof complete; NEW draft PR prepared for lead acceptance. Do not merge.
Base/ff-only checkpoint: `40b5cb19de211301a79f7325bec31db36adb0a9fde892fa2242638f22c3df553`.
Tested Rust head: `4ef8e20c2ec9d16beede34a95be8195f188eab87bc0269e9218648a564783a04`.
Implementation checkpoint: `a4ba6c95eb0d74d27ac94825077a4f8993b24b51190e7771279523da09e26054`.
After tested head only own notes/receipt. Exact final documentation head and GitHub CI recorded in NEW PR.
CONTENT008/PR17 accepted through INT008; not reused. INT008 and BRDF-PROBE001 verified at startup.

Startup clean; `git fetch origin`, `git merge --ff-only origin/codex/native-foundation` PASS.
AGENTS/TASKS/ARCHITECTURE/DEPENDENCIES/STATUS/C008 contract+SDK note/assignment9 read.
EnvironmentProbe PASS; own target/cargo-home/temp/cache/outputs on Agent2 D.
No reset/rebase/force, no Steam/SDK writes, no Unity install, no common/cache/Cargo/CI edits.

Implemented separate callable APIs:
- raw_mesh::validate_layout/preflight_bytes: raw counts/storage/work validation, no decoder/unpack.
- preflight::preflight_bound_object: explicit source identity+SHA binding; success does not remove pins.
- audit_original_character_preflight/write_original_character_preflight: new C009 companion with raw evidence,
  exact-pin/callback evidence and geometry fingerprints alongside byte-compatible C008 character projection.
Current decoder gate performs raw preflight AND existing exact objectSHA+size pins before core read_mesh.
All metadata/hash/preflight/decoder reads share private immutable Source(Vec) Regions via public core API.
Aggregate source-freeze128MiB checked before allocation; actual65,317,564logicalbytes (~62.29MiB), not RSS.
Private fields/vendor patch/new dependencies were not needed for this limited layout.

Source layout/provenance:
Unity2022.3.62f3/serialized22/LE/platform19/nativeclass43/typeclass43/scriptIndex-1/noScriptId/
is_stripped_type=false/objectalignment4/old_type_hash c18fd529f71dbfc0f9b3cdbfb98ea7cd.
Resource meshes have TypeTreeEnabledfalse. Exact raw16typehash independently matches core.masterbundle
239-node Mesh TypeTree/C003 fingerprint b6dd59db0636cce1bf62d56151fb50f3a2fc52c26c8788e6cbcd097f22e296f4.
Reference source117317144bytes/SHA a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf
pre/post unchanged; reference opt-in PASS26.56s, no numeric Mesh decoder invocation.
Full bridge and exact upstream hashes/anchors: CONTENT-009-LAYOUT.md.

Final original proof PASS9.59s at tested Rust head: TWO fresh imports with newprefix content-009-final.
Both reports352704bytes; byte-identical SHA256:
`d4d972009933ae26ceee7eecaaaebaa47bed67ded47cde705634bac841f15b4e`.
C008 compatibility output bytes remain307170/SHAfb40732b0ee7ae430a26100608036acd679bbee2f0fe3475c0e0a8b2cf52e47e.
All source identities/counts/hierarchy/bind/weights/animation metadata/legacy limitations byte-unchanged.
Independent Node deep comparison and source/hash checks also PASS; no original numeric payload in Git.

Actual raw facts, separate from projected padding:
- resources.assets:1815, object36360bytes/SHA50498aa46cb0405891c3d509cb990057e27011801d13a449e7a2e2b21b465af4;
  464vertices/1464indices, weights/indices components2/2 (928scalars each), flags[1,0,0], resident31552bytes.
- resources.assets:1818, object18404bytes/SHA95be07548f01a4725bc9fe44f9fd0c415668b9056802bb95f6ec72793ac78872;
  188vertices/366indices, components4/4 (752scalars each), flags[1,1,1], resident15792bytes.
Both channel12 weightsFloat32format0/channel13 indicesUInt32format10 in stream2;16bindposes/boneAABBs,
indexFormat0, no legacy serializedskin/variableweights/compression/nonempty packed/streaming.
One decoder call per source/report AFTER raw and pin gates; rawcapture54764bytes total.

Geometry baseline captured BEFORE C009 integration from accepted C008 bounded/pinned reader (PASS2.41s):
first SHA3faab38385093b294c5ab72f574f27071969106599125c3245fa97d77a7d6c52;
second SHAec752fb1d5639844e52ac94272ed5552de562347802f8abffc0601c43d2737dc.
Final guarded output matches both exactly. Baseline capture test removed; final original test asserts digests.
Probe1's parsed-JSON comparison produced an f64 one-ULP artifact; corrected to stronger direct canonical
byte comparison, no Cargo feature change and no weakening. No raw-data dumps included in Git.

Fresh CONTENT009 proof:34 NEW tests (17raw layout/count+10packed+5bound callback+2frozen source).
Targeted69PASS/1ignored/0fail includes35existing C008 regressions, separately identified.
Corrupted fixtures recompute valid source SHA before raw checks, proving layout/count errors before decoder
rather than merely hash mismatch. Covers truncations/overflow/huge zero-bit counts/bit-storage/packet spans,
indices/weights/channel dimensions, alias output budgets, immutable source mutation and aggregate limits.
Valid unknown synthetic raw success still cannot remove independent pin guard; callback remains uncalled.

Separate freshly RUN project regressions (not additional character proof):
- workspace873PASS/26ignored/0failures (invocations, includes reused module tests).
- assets no-default library149PASS/0failures; importer excluded here.
- fmt PASS; workspace/all-target Clippy locked -Dwarnings PASS.
- release workspace locked PASS1m59s; no local GPU/runtime skinning/FPS claims.
- ownership policy46cases PASS; final paths checked after notes commit.

Exact commands (own checkout; full logs only own outputs/content-009-*.log):
```powershell
.\tools\dev.ps1 -Agent 2 -EnvironmentProbe
.\tools\dev.ps1 -Agent 2 -CargoArgs @('fmt','--all','--','--check')
.\tools\dev.ps1 -Agent 2 -CargoArgs @('clippy','--workspace','--all-targets','--locked','--','-D','warnings')
.\tools\dev.ps1 -Agent 2 -CargoArgs @('test','-p','native-assets','--lib','--locked','bundle::character')
.\tools\dev.ps1 -Agent 2 -CargoArgs @('test','--workspace','--locked')
$env:UNTURNED_ORIGINAL_ROOT='D:\SteamLibrary\steamapps\common\Unturned'
$env:UNTURNED_C008_BASELINE_REPORT='D:\UnturnedRust\agents\agent-2\outputs\content-008-final-v1.json'
$env:UNTURNED_CHARACTER_PREFLIGHT_PREFIX='content-009-final'
.\tools\dev.ps1 -Agent 2 -CargoArgs @('test','-p','native-assets','--test','original_character_preflight','--locked','--','--ignored','--nocapture')
.\tools\dev.ps1 -Agent 2 -CargoArgs @('build','--release','--workspace','--locked')
.\tools\dev.ps1 -Agent 2 -CargoArgs @('test','-p','native-assets','--no-default-features','--lib','--locked')
.\tools\check-ownership.ps1 -BaseRef 40b5cb19de211301a79f7325bec31db36adb0a9fde892fa2242638f22c3df553 -HeadBranch codex/agent-2-content -PullRequestBody 'Task: CONTENT-009'
.\tools\tests\check-ownership.Tests.ps1
```
Reference command: same libtest wrapper with filter bundle::character::projection::tests::original_mesh_layout_reference
and --ignored --nocapture (already captured; create-new reference name). Original future rerun needs a NEW prefix.

Limits: perrawMesh4MiB/strings1KiB+64KiB/32submeshes/50000vertices/150000source+aggregateoutputindices/
256bones/16channels/200000array+packeditems/aux256KiB/resident4MiB/planneddecoded8MiB/work1M;
2selected meshes, rawcapture8MiB/import, freeze128MiB aggregate, full companion32MiB.
Counts/products/offsets/remaining+packed required storage/expanded size/work checked before corresponding work;
unknown layout/streaming/compression returns Unsupported before decoder. Zero-bit huge counts are bounded.
Raw presence confirmed2/4, C008 projection intentionally retains conservative status as separate legacy evidence.
Renderer rootBone/animation evaluation/native bind-space implementation remain unresolved and unguessed.
General unknown-content/layout support requires new proof; pins never automatically expanded or removed.
No private-field API hack, dependency/vendor/Cargo/cache/schema/audio/client/engine/CI/common-doc change.
Future minimal upstream proposal: bounded non-decoding raw header/channel/packed-count plan before reserve,
source-bound immutable bytes, explicit raw-vs-projected dimensions; renderer rootBone reader separate task.

[Implementation](CONTENT-009.md), [layout provenance](CONTENT-009-LAYOUT.md), [small metadata receipt](CONTENT-009.json).
Next: final-head CI/new draft PR TaskCONTENT009; lead reviews exact head and integration. Do not merge.
