# Agent 2 — CONTENT-009

Task: CONTENT-009 (new; CONTENT008/PR17 accepted through INT008).
Branch: codex/agent-2-content.
Base: `40b5cb19de211301a79f7325bec31db36adb0a9fde892fa2242638f22c3df553`.
Startup clean; fetch+ff-only PASS, INT008 and BRDF-PROBE001 verified. No reset/rebase/force.
EnvironmentProbe PASS; own target/cargo-home/temp/cache/outputs on Agent2 D.
AGENTS/TASKS/ARCHITECTURE/DEPENDENCIES/STATUS/C008 contract+SDK note/assignment9 read.

Stage1: baseline geometry captured from accepted C008 bounded/pinned decoder before C009 integration:
resources.assets:1815 —464vertices/1464indices, geometrySHA3faab38385093b294c5ab72f574f27071969106599125c3245fa97d77a7d6c52;
:1818 —188vertices/366indices, geometrySHAec752fb1d5639844e52ac94272ed5552de562347802f8abffc0601c43d2737dc.
Baseline test PASS2.41s, own outputs/content-009-baseline-geometry.json and .log.
This capture is NOT proof that new preflight ran. Temporary old-decoder baseline test removed;
final original test will use guarded C009 import and compare these recorded digests.

Stage2: source layout reference PASS26.56s, NO numeric mesh decode. Both resources source types
old_type_hash c18fd529f71dbfc0f9b3cdbfb98ea7cd matches original core.masterbundle Mesh metadata:
239-node TypeTree fingerprint b6dd59db0636cce1bf62d56151fb50f3a2fc52c26c8788e6cbcd097f22e296f4.
Core source SHA a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf preserved pre/post.
Unity2022.3.62f3/serialized22/LE/platform19/class43, scriptIndex-1/noScriptId/isStrippedTypefalse;
resources have TypeTreeEnabledfalse, core reference has available tree. Public API suffices.
Source evidence: CONTENT-009-LAYOUT.md and own outputs/content-009-layout-reference.json/.log.

In progress: raw binary parser+packed bounds; objectSHA/identity/snapshot binding; exact pins retained;
separate C009 companion preserving old C008 projection/report; new synthetic + original regressions.
No cache/schema/audio/client/engine/Cargo/CI/common-doc edits. Steam and SDK read-only; Unity not installed.
RootBone and animation evaluation remain outside scope. Full raw/numeric source assets remain on D.
First cargo check caught one parser syntax error, being fixed; no new preflight success claimed yet.
Next: compile/synthetic callbacks/layout/count tests, two original imports/newprefix and source/geometry
comparison, required workspace/fmt/Clippy/release checks, small metadata-only receipt, NEW draft PR C009.

Checkpoint1: new raw count/layout/packed helper + bound callback + frozen source implemented.
New character targeted run PASS69/1ignored/0fail (35 C008 regressions +34 NEW C009 tests).
Root callback fixtures recompute valid source hash after corrupting counts/packets/indices,
so rejection proves raw validation before callback, not just object hash mismatch.
A pure raw success on unknown synthetic content still fails independent exact-pin dispatcher.
Three verified source snapshots now freeze into private public-Source Vec Regions with
128MiB aggregate preallocation cap; metadata/preflight/hash/decoder use those immutable bytes.
This adds actual65,317,564logicalsourcebytes (~62.29MiB), not measured RSS.
Raw/source evidence/projection remain separate. Original C009 probe with newprefix currently runs;
no original raw flags/counts success claimed until it finishes. Read-only review found no remainingcritical.

Checkpoint2: original probe2 PASS10.56s, TWO imports; direct C008 compatibility output bytes
unchanged (baselineJSONdecoding was one-ULP comparison artifact; byte comparison is stronger).
Both independent baseline geometry digests unchanged; raw preflight54764bytes,2unique decoder gates/report.
Actualraw Model_0 weights/indices dimension2, sourcecount928 each; Model_1 dimension4/count752 each.
Both weightsFloat32format0/indicesUInt32format10 in stream2; no legacy serializedskin;
no compression/nonempty packed/streaming/variableweights;16boneAABBs,16bindposes each.
Flags [IsReadable,KeepVertices,KeepIndices]=[1,0,0] and[1,1,1].
Fresh workspace Clippy/-Dwarnings PASS21.14s; .is_multiple_of style fixes only, no allow.
Remaining finalchecks: currenthead fmt/69targeted/workspace/release/no-default, freshfinalprefixreports,
metadata-onlyreceipt and NEW draft PR TaskCONTENT009. RootBone/animationeval not closed.
