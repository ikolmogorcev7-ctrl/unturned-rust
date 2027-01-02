# GPU-016 commands and results

All commands ran from the assigned Agent3 checkout on D. Every Cargo command used
this checkout's tools/dev.ps1 -Agent3 and own runtime. GPU commands used -Gpu.
No source or old frozen test was changed after source/test head
6a60cedc980751d24747b23562e50545c1151de678f0a9552fbb7c4d62eb1ec9.

```powershell
./tools/dev.ps1 -Agent 3 -EnvironmentProbe
git merge --ff-only f6d29398357fc6740da7d2fb87afcd9d959f7c8906968a43fc72b07bfdaaa7ca
./tools/dev.ps1 -Agent 3 -CargoArgs @('check','-p','native-client','--locked')
./tools/dev.ps1 -Agent 3 -CargoArgs @('test','-p','native-client','--test','imported_gpu','--locked','material_memory','--','--nocapture','--test-threads=2')
./tools/dev.ps1 -Agent 3 -CargoArgs @('fmt','--all')
./tools/dev.ps1 -Agent 3 -CargoArgs @('clippy','--workspace','--all-targets','--locked','--','-D','warnings')
./tools/dev.ps1 -Agent 3 -CargoArgs @('test','--workspace','--locked')
./tools/dev.ps1 -Agent 3 -CargoArgs @('build','--release','--workspace','--locked')
./tools/dev.ps1 -Agent 3 -CargoArgs @('fmt','--all','--','--check')
./tools/tests/check-ownership.Tests.ps1
./tools/check-ownership.ps1 -BaseRef f6d29398357fc6740da7d2fb87afcd9d959f7c8906968a43fc72b07bfdaaa7ca -HeadRef HEAD -HeadBranch codex/agent-3-renderer -PullRequestBody 'Task: GPU-016'
git diff --check
```

PASS: normal check19.62s, eight new CPU tests, Clippy28.00s, workspace1258ordinary/
50ignored (36 result groups), release2m39s, fmt,345policy cases/exact path scope.
Ignored GPU/original tests in ordinary workspace results are not ordinary passes.

Hardware graphics: process-only layer variables, no registry/settings changes.
The existing own empty implicit-layer directory excludes unrelated implicit
layers; Khronos errors/warnings are unfiltered.

```powershell
$env:GPU016_HEAD_SHA='6a60cedc980751d24747b23562e50545c1151de678f0a9552fbb7c4d62eb1ec9'
$env:GPU016_RECEIPT_PATH='D:/UnturnedRust/agents/agent-3/outputs/gpu016-hardware-v1-receipt.json'
$env:VK_IMPLICIT_LAYER_PATH='D:/UnturnedRust/agents/agent-3/outputs/vulkan-no-implicit'
$env:VK_LOADER_LAYERS_DISABLE='~implicit~'
$env:VK_LAYER_VALIDATE_SYNC='1'; $env:VK_VALIDATION_VALIDATE_SYNC='1'
./tools/dev.ps1 -Agent 3 -Gpu -VulkanLayerPath D:/UnturnedRust/session/work/validation/nightly-16a0af0 -CargoArgs @('test','-p','native-client','--test','imported_gpu','--locked','material_allocation_bytes_match_live_requirements','--','--ignored','--nocapture','--test-threads=1')
./tools/dev.ps1 -Agent 3 -Gpu -VulkanLayerPath D:/UnturnedRust/session/work/validation/nightly-16a0af0 -CargoArgs @('test','-p','native-client','--test','imported_gpu','--locked','--','--ignored','--nocapture','--test-threads=1','material_scene_runs_production_unlit_with_uv_alpha_and_residency','material_v2_rectangular_sampling_wrap_mips_and_residency','material_lambert_normals_lights_alpha_and_immutable_uniforms','character_cpu_positions_reuse_existing_renderer_transactionally','material_character_profile_reuses_renderer','explicit_texture_encodings_sample_mips_alpha_and_recreate_without_reuploads','frustum_culling_matches_full_draws_after_rotation_and_resize','imported_scene_keeps_textures_resident_and_player_on_its_heightfield','imported_mips_filter_distant_checker_and_cull_reverse_faces_after_recreation')
./tools/dev.ps1 -Agent 3 -Gpu -VulkanLayerPath D:/UnturnedRust/session/work/validation/nightly-16a0af0 -CargoArgs @('test','-p','native-client','--test','gpu','--locked','--','--ignored','--nocapture','--test-threads=1')
```

New tiny test1 PASS; affected frozen imported9 PASS and legacy1 PASS. New dataset
contains zero captures; old tests retain their existing capture behavior. The
new harness has no readback/snapshot/calibration/FPS comparison. No separately
redundant local old compute-probe replay; full unchanged software CI covers them.

Source CI48963013217 four jobs SUCCESS, Ubuntu job150596403216. Unchanged CI uses
xvfb-run cargo test --locked -p native-client --test imported_gpu -- --ignored
--nocapture (18PASS) and --test gpu (1PASS), both syncvalidation env flags1.
Existing CI runs on GitHub runner infrastructure; local D/runtime boundary is
preserved. Full CI log downloaded to own D, never committed. Its exact source,
merge checkout, receipt bytes and independent audit binding are in AUDIT.md.

Independent numeric audits (Node6 builtin modules, no Vulkan):

```powershell
& 'C:/Program Files (x86)/Brackets/node.exe' docs/agents/agent-3/gpu016/verify-memory.js D:/UnturnedRust/agents/agent-3/outputs/gpu016-hardware-v1-receipt.json D:/UnturnedRust/agents/agent-3/outputs/gpu016-hardware-v1-independent-audit.json
& 'C:/Program Files (x86)/Brackets/node.exe' docs/agents/agent-3/gpu016/verify-memory.js D:/UnturnedRust/agents/agent-3/outputs/gpu016-source-software-v1-receipt.json D:/UnturnedRust/agents/agent-3/outputs/gpu016-source-software-v1-independent-audit.json
```

Both PASS: per backend14saved-query/14lifecycle/14oldcount comparisons,
30summary/180usage records, <=64KiB, no captures/PNG, postdrop validation0.
These commands and timings establish correctness checks, not performance or
original appearance. Physical material failures/device loss/unknown idle and
explicitly proven physical noncoherent execution NOT RUN.
