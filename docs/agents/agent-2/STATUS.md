# Agent 2 — CONTENT-004

Task: CONTENT-004
Owner: Agent2
Status: implementation/local/source validation complete; draft PR9 for Agent1 acceptance
Branch: codex/agent-2-content
Assigned/ff-only base: 312907a4835d21d66b2e7f8920ed298fb2896589010c576fa422509fe5247fbb
Source validation: 3e6094197cfd9ea07740a38ef988ee7840df05d3a0b683be2bdd0049f7fb21db
PR: https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/9

Initial checkout clean; authorized ff-only succeeded, no reset/force/rebase.
Read updated AGENTS/TASKS/PROGRESS. All local builds/tests used tools/dev.ps1
-Agent2; runtime/outputs/cache/temp confined to own Agent2 D directories.
Cargo/CI/shared cache/renderer/physics/launcher untouched; ownership13files,
26policy cases PASS. Source/incremental checkpoints pushed to assigned branch.

Read-only audit-movement-audio CLI: official PhysicsMaterials→GUID fallback→
FootstepWalk/FootstepRun/BipedLand→OneShotAudioDefinition→AudioClip→internal
resource ranges. Related landing→breakLegs→BonesRef GUID663158e0a71346068947b29978818ef7
also traced through selected Effect.prefab/AudioSource. Pinned jump branch has
no separate audio reference; none invented. SDK evidence:14exactsource hashes
in CONTENT-004-SDK.md. Full paths/commands/bounds in CONTENT-004.md.

Strict final v4/v5:27sources/24surfaces/72bindings (64references+8authoredabsences),
29OneShot definitions/1related effect/367AudioClips,0blockers. 366surface clips
Vorbis48kHzmono/load_type0; Bones Vorbis48kHzstereo/21888frames/0.456s/load_type1.
Total encodedpayload1299552bytes. Metal_Static hasMetalLow Walk/Run;
Metal_Dynamic hasMetalHigh Walk/Run; Metal_Slip inheritsHigh. Only specific
MetalBase has no ownWalk/Run; it supplies BipedLand. Corrected explanation and
added explicitmetalregression. Alien/Flesh lackall3surfacebindings; no fallback
sounds fabricated. Authored null/empty/missing/duplicate/cycle remain distinct.

Minimal native decode PASS: footstep_grass_walk_06,FSB5Vorbis48kHzmono,
12078frames/0.251625s/PCM16/24156bytes/finite/peak0.61260986328125,
PCM SHA2569d4c3be6eb232c31e9b76b368491ba98b573c6d16a69b3c8d5b61f71d805a7f0.
PCM transient only: no WAV/PCM files or audio samples committed. Existing
unity-rs-core0.6.3 decoder needs no new Cargo dependencies; licenses/MSRV and
FSB notice recorded. Source/container/object/payload/PCM hashes kept separate.

Final manifests byte-identical:877208bytes,
SHA256d68d73e5978556ac7cddf19cb9ba437c18e11f2bade70a386ba98b299a0708c6.
Files: D:\UnturnedRust\agents\agent-2\outputs\content-004-movement-audio-v4.json
and content-004-movement-audio-v5.json. Compact sanitized verification receipt:
CONTENT-004.json (metadata/hashes only). All27source files rehashed before
create-new output. Core SHAa3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf;
validated legacycache SHAa7232e7e0946bf18a8ce8fcb681b855520acf2c176d0ec23c94a4b4a1074c771
unchanged. Full runtime reports/bundle spools/raw audio are not in Git.

Local PASS: fmt, workspace/alltargets Clippy-Dwarnings,400ordinary test
invocations (24reused modules), release workspace,85no-default assets library,
26ownershippolicy tests. New CONTENT-004 tests:29Windowsunit+1CLI, plus Unix
symlink case. Bounds/malformed/finite/counts/offsets/nulls/ownership/cycles/
source unchanged/create-new covered. LocalGPU not rerun (backend unchanged);
final-head CI Windows/Ubuntu/Vulkan/MSRV results and exact final head are
recorded in PR9 after checks complete; no further source changes planned.

Checkpoints:fe39d6d initial sourceaudit/decoder; b3f7a4c strictaliases/nulls/
GUID/fallbacks and first verified source slice;3e60941 relatedBones andmetal
regression. Local final validation/source audits refer exactly to3e60941;
last handoff commit changes only own notes/metadata receipt. Worktree clean
expected after final commit; no PR merge performed.

Limits: official default core generation6 + selected relatedBones effect;
mods/extensions/load-order/fullaudio catalog not claimed. Metadata_verified is
header verification, not decoded-ready; one source clip decoded. Unknown codec/
CRC/layout/selector/reference failures explicit, no replacement. Data budgets
are input/output/work bounds, not RSS/FPS or codec/runtime parity measurements.
Next: Agent1 acceptance/integration with AUDIO-001; do not merge autonomously.
