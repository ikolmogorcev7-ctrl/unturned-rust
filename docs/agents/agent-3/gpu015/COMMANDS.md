# GPU015 actual local commands

Assigned Agent3 D checkout/runtime only. Every local Cargo operation used this
checkout's own wrapper; every Vulkan run acquired its common GPU lock. Leading
provided all shared objects/refs; clean4ede1d5 was updated only with
`git merge --ff-only cf3ce660121107ba3b3d8a778cb99e99d98b4cdc9e920f9ddbcf5c3b6a92b04a`.
No fetch/lazy-fetch/prune/gc/reset/rebase/force/model/settings/other-checkout edit.

```powershell
& ./tools/dev.ps1 -Agent 3 -EnvironmentProbe
& ./tools/dev.ps1 -Agent 3 -CargoArgs @('check','-p','native-client','--locked')
& ./tools/dev.ps1 -Agent 3 -CargoArgs @('fmt','--all','--','--check')
& ./tools/dev.ps1 -Agent 3 -CargoArgs @('clippy','--workspace','--all-targets','--locked','--','-D','warnings')
& ./tools/dev.ps1 -Agent 3 -CargoArgs @('test','-p','native-client','--test','imported_gpu','--locked','material_character','--','--nocapture','--test-threads=2')
& ./tools/dev.ps1 -Agent 3 -CargoArgs @('test','--workspace','--locked','--','--test-threads=2')
& ./tools/dev.ps1 -Agent 3 -CargoArgs @('build','--release','--workspace','--locked')
& ./tools/tests/check-ownership.Tests.ps1
& ./tools/check-ownership.ps1 -BaseRef cf3ce660121107ba3b3d8a778cb99e99d98b4cdc9e920f9ddbcf5c3b6a92b04a -HeadRef HEAD -HeadBranch codex/agent-3-renderer -PullRequestBody 'Task: GPU-015'
git diff --check
```

Normalcheck22.09s, new6CPU/1GPUignored, ordinary1201/48ignored, Clippy4.13s,
finalrelease36.57s,257policy cases/path/fmt/diff PASS. Initial new test metadata
u32→existingi64 mismatch and fixture iteration Clippy correction were fixed before
GPU; shader/data/expected/criteria unchanged. Times are not performance proof.

Hardware first new child on source28a5d5078d4dcdc845a2350e5349261518f959f77fba5071ba991685d5165c86
(notes-only descendant of frozen code3e7a2ae; crates identical):

```powershell
$env:GPU015_HEAD_SHA='28a5d5078d4dcdc845a2350e5349261518f959f77fba5071ba991685d5165c86'
$env:GPU015_RECEIPT_PATH='D:/UnturnedRust/agents/agent-3/outputs/gpu015-hardware-v1-receipt.json'
$env:VK_IMPLICIT_LAYER_PATH='D:/UnturnedRust/agents/agent-3/outputs/vulkan-no-implicit'
$env:VK_LOADER_LAYERS_DISABLE='~implicit~'
$env:VK_LAYER_VALIDATE_SYNC='1'
$env:VK_VALIDATION_VALIDATE_SYNC='1'
& ./tools/dev.ps1 -Agent 3 -Gpu -VulkanLayerPath D:/UnturnedRust/session/work/validation/nightly-16a0af0 -CargoArgs @('test','-p','native-client','--test','imported_gpu','--locked','material_character_profile_reuses_renderer','--','--ignored','--nocapture','--test-threads=1')
```

The same explicit-layer/sync/implicit-isolation environment was used for existing
affected regressions, without repeating the new8captures or unrelated old compute:

```powershell
& ./tools/dev.ps1 -Agent 3 -Gpu -VulkanLayerPath D:/UnturnedRust/session/work/validation/nightly-16a0af0 -CargoArgs @('test','-p','native-client','--test','imported_gpu','--locked','--','--ignored','--nocapture','--test-threads=1','material_scene_runs_production_unlit_with_uv_alpha_and_residency','material_v2_rectangular_sampling_wrap_mips_and_residency','material_lambert_normals_lights_alpha_and_immutable_uniforms','character_cpu_positions_reuse_existing_renderer_transactionally','explicit_texture_encodings_sample_mips_alpha_and_recreate_without_reuploads','frustum_culling_matches_full_draws_after_rotation_and_resize','imported_scene_keeps_textures_resident_and_player_on_its_heightfield','imported_mips_filter_distant_checker_and_cull_reverse_faces_after_recreation')
& ./tools/dev.ps1 -Agent 3 -Gpu -VulkanLayerPath D:/UnturnedRust/session/work/validation/nightly-16a0af0 -CargoArgs @('test','-p','native-client','--test','gpu','--locked','--','--ignored','--nocapture','--test-threads=1')
```

PASS newchild1.27s,8existing imported/G01411.76s, legacy1.72s. G014's own accepted
capture dataset is a separate unchanged regression, not part of new GPU0158capture
evidence. The new child does not retry capture requests; noncapture settles bounded.
No system/driver/registry settings changed; callbacks remain unfiltered. Exact log
paths/hashes and validation-layer hash/settings are in checks.json.

Independent CPU replay, no GPU/build/dependencies:

```powershell
& 'C:/Program Files (x86)/Brackets/node.exe' docs/agents/agent-3/gpu015/verify-captures.js --reference D:/UnturnedRust/agents/agent-3/outputs/gpu015-independent-pre-gpu-reference-v2.json
& 'C:/Program Files (x86)/Brackets/node.exe' docs/agents/agent-3/gpu015/verify-captures.js D:/UnturnedRust/agents/agent-3/outputs/gpu015-hardware-v1-receipt.json D:/UnturnedRust/agents/agent-3/outputs/gpu015-hardware-v1-independent-audit.json
& 'C:/Program Files (x86)/Brackets/node.exe' docs/agents/agent-3/gpu015/verify-captures.js D:/UnturnedRust/agents/agent-3/outputs/gpu015-software-v1-receipt.json D:/UnturnedRust/agents/agent-3/outputs/gpu015-software-v1-independent-audit.json
```

New result paths use exclusive-create, preserving previous evidence. Pre-GPU
48control references and actual8PNG/432pixel/1296RGB/432alpha/288clear audits PASS;
HWmax0/SWmax1 under fixed2. Same actual240324B each <452704B<4MiB. Four exported
summaries/16guards independently reconstructed; unexported old-install whole-run
totals/world-before-after remain producer assertions, not invented raw exports.

CI48928145558/source3e7a2ae SUCCESS4/4; unchanged Linux workflow supplies software
Vulkan/Khronos/sync and full17ignored imported functions +legacy1. Ubuntu
job150483687157 checkout16d81454 differs from source head and is recorded precisely
in workflow-binding.json; runtimehead:null remains null. Full raw log/receipts/PNG
hex only D. Compact metadata/audit copies live here; no original payload or parity
claim. Final notes-only head and CI are exposed by new draft PR28.
