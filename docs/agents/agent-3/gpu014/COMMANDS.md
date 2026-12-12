# GPU-014 executed commands and evidence boundaries

All local commands ran in the assigned Agent3 D checkout. Every local Cargo command used its
own `tools/dev.ps1 -Agent 3`; all Vulkan launches additionally used `-Gpu`.
No fetch/prune/gc/reset/rebase/force/self-merge or Desktop promotion was performed.
Leading had already supplied shared objects/refs. Initial clean9a3a53ca was updated
with `git merge --ff-only b3adff19b86dd91468d451a2975d70b17693cc68a3af60e67eda6192923fb6df`.

## CPU and build checks

```powershell
& ./tools/dev.ps1 -Agent 3 -EnvironmentProbe
& ./tools/dev.ps1 -Agent 3 -CargoArgs @('check','-p','native-client','--locked')
& ./tools/dev.ps1 -Agent 3 -CargoArgs @('fmt','--all','--','--check')
& ./tools/dev.ps1 -Agent 3 -CargoArgs @('clippy','--workspace','--all-targets','--locked','--','-D','warnings')
& ./tools/dev.ps1 -Agent 3 -CargoArgs @('test','-p','native-client','--test','imported_gpu','--locked','character','--','--nocapture','--test-threads=2')
& ./tools/dev.ps1 -Agent 3 -CargoArgs @('test','--workspace','--locked','--','--test-threads=2')
& ./tools/dev.ps1 -Agent 3 -CargoArgs @('build','--release','--workspace','--locked')
& ./tools/tests/check-ownership.Tests.ps1
& ./tools/check-ownership.ps1 -BaseRef b3adff19b86dd91468d451a2975d70b17693cc68a3af60e67eda6192923fb6df -HeadRef HEAD -HeadBranch codex/agent-3-renderer -PullRequestBody 'Task: GPU-014'
git diff --check
```

PASS11new CPU tests,1ignored GPU child; workspace1144ordinary invocations/44ignored,
including the new11tests in both renderer targets. Compilation4m08s is walltime,
not a performance measurement. Final production release2m05s; Clippy after the
evidence-only follow-up15.04s. Environment/runtime/fmt/132policy cases/path checks
PASS. Earlier missing nested-module paths, insufficient pre-GPU authored overlap,
and routine Clippy errors were fixed before GPU. Original fixed pixel criteria
were not relaxed. Full logs remain in own Agent3 outputs with `gpu014-` prefix.

## Hardware Vulkan

Process-only environment for the new child (v1 source491d097, v2 source64f1703):

```powershell
$env:GPU014_HEAD_SHA='<exact source head of this run>'
$env:GPU014_RECEIPT_PATH='D:/UnturnedRust/agents/agent-3/outputs/gpu014-hardware-v2-receipt.json'
$env:VK_IMPLICIT_LAYER_PATH='D:/UnturnedRust/agents/agent-3/outputs/vulkan-no-implicit'
$env:VK_LOADER_LAYERS_DISABLE='~implicit~'
$env:VK_LAYER_VALIDATE_SYNC='1'
$env:VK_VALIDATION_VALIDATE_SYNC='1'
& ./tools/dev.ps1 -Agent 3 -Gpu -VulkanLayerPath D:/UnturnedRust/session/work/validation/nightly-16a0af0 -CargoArgs @('test','-p','native-client','--test','imported_gpu','--locked','character_cpu_positions_reuse_existing_renderer_transactionally','--','--ignored','--nocapture','--test-threads=1')
```

Same explicit Khronos/sync/implicit-isolation environment for affected regressions:

```powershell
& ./tools/dev.ps1 -Agent 3 -Gpu -VulkanLayerPath D:/UnturnedRust/session/work/validation/nightly-16a0af0 -CargoArgs @('test','-p','native-client','--test','imported_gpu','--locked','--','--ignored','--nocapture','--test-threads=1','material_','explicit_texture_encodings_sample_mips_alpha_and_recreate_without_reuploads','frustum_culling_matches_full_draws_after_rotation_and_resize','imported_scene_keeps_textures_resident_and_player_on_its_heightfield','imported_mips_filter_distant_checker_and_cull_reverse_faces_after_recreation')
& ./tools/dev.ps1 -Agent 3 -Gpu -VulkanLayerPath D:/UnturnedRust/session/work/validation/nightly-16a0af0 -CargoArgs @('test','-p','native-client','--test','gpu','--locked','--','--ignored','--nocapture','--test-threads=1')
```

PASS new child v1/v2,7affected imported scenarios and1legacy captured scene. No
redundant local old compute replay. First multi-filter invocation was rejected
before launch because the additional filters preceded `--`; the corrected command
above is the actual passing command. Loader environment is process-local, explicit
validation callbacks are unfiltered, and no system/driver/registry setting changed.

## Independent replay

```powershell
& 'C:/Program Files (x86)/Brackets/node.exe' docs/agents/agent-3/gpu014/verify-captures.js D:/UnturnedRust/agents/agent-3/outputs/gpu014-hardware-v1-receipt.json D:/UnturnedRust/agents/agent-3/outputs/gpu014-hardware-v1-independent-png-audit.json
& 'C:/Program Files (x86)/Brackets/node.exe' docs/agents/agent-3/gpu014/verify-captures.js D:/UnturnedRust/agents/agent-3/outputs/gpu014-hardware-v2-receipt.json D:/UnturnedRust/agents/agent-3/outputs/gpu014-hardware-v2-independent-png-audit.json
```

The helper performs no GPU work and writes only a new own-D result (`wx`). It
decodes bounded PNGs independently, verifies CRC/filter/inflate/hash, recomputes
authored scalar f64 coverage/colors and f32 guarded position/index digests, and
checks counters/identity/replacement/resource budgets. Hardware v1/v2 PASS with
all11PNG and RGBA hashes identical across the receipt-only change. Not all17live
snapshots are exported:10retained summaries/40guard digests are independently
reconstructed; all17were checked internally by the Vulkan test.

Software v1 has remote PNG paths but no PNG transport, so its independent audit
is explicitly metadata/54reported centers only. Software follow-up embeds actual
encoded PNG payloads with4096B/image and45056B total cap. Original raw budget
3036864B remains; raw+PNG evidence bound3081920B<4MiB. Full PNG hex stays on D;
Git receipts are compact metadata plus full-local-receipt hash/path.

Existing CI runs all unchanged ignored Vulkan entrypoints on llvmpipe. CI runtime
head:null remains null; source-head/run/job/actual merge-checkout binding is
recorded separately. CI's existing broad old-probe coverage is preserved.

The same helper replayed the full software-v2 receipt transported by unchanged
CI48886104439/job150340440557. Per device all11PNG/486control pixels/1458RGB and
486alpha/828clear comparisons passed; hardwaremax0/softwaremax1 <=fixed2.
Hardware/software total evidence1031377/1031381B <=3081920B. The software runtime
head:null remains unchanged; source64f1703 and actual merge7321a252 are bound in
software-v2-binding.json. Full unchanged software imported suite16ignored +legacy1
PASS. Later notes-only delivery head is verified by PR26's current checks.
