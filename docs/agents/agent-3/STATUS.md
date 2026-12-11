# Агент №3: GPU-010

Task: GPU-010
Owner: Agent3
Status: в работе — WGSL и независимый f32 preflight готовы, Vulkan harness завершается
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
Base: 40b5cb19de211301a79f7325bec31db36adb0a9fde892fa2242638f22c3df553
Head: pre-GPU checkpoint; exact implementation/head будет записан после CPU checks

## Контрольная запись — 11 декабря 2026

Чистая a5bfec4 обновлена fetch+ff-only до40b5cb1 с INT008/BRDF-PROBE001.
AGENTS/TASKS/MATERIAL_CONTRACT/STATUS/GPU009SOURCE_MANIFEST/BRDF_PROBE_V1 и
GPU010 assignment прочитаны; EnvironmentProbe подтвердил Agent3 D runtime.
Root oracle/codec не меняются. Три production shader registrations сохранены.
Добавлен отдельный f32 compute entry cs_main; release workspace build PASS2m37s,
что проверило Naga validation/SPIR-V compilation. Vulkan ещё не исполнялся.

До первого GPU-прогона зафиксирован criterion:
abs(GPU-independent_f64)<=2e-5+3e-4*abs(independent_f64), отдельный отGPU009.
[gpu010/F32_CRITERION.md](gpu010/F32_CRITERION.md): independent CPU Decimal28 +
6f32/FMA/rsqrt sensitivity models,28cases/952terms, no shader-derivedexpected.
Max modeled criterion fraction0.10182801080913031, combined absolute6.0954e-4.
Это fixed-catalog sensitivity estimate, не universaldeviceerrorguarantee.
Все28слов quantizedinputbits и quantized-f64/nominal/modelspan сохранены.
WGSL SHA256 ba66f7253e3ed116d74e0b62cfaa743cd475f2ad82e2ba0f4c49de4e4e34b079
Source BRDF SHA abed4236a788bf9a6e8ac05abf7206f32901e45f49059af2f4480a629b950054
Fixture LF SHA b07a0babf2c81b6eae43a9f974da7aa454f270e76a6fb4c86cdaf042a801cb87
MIT notice изGPU008 сохранён; raw Unity source толькоAgent3 cache наD.

Далее: CPU harness/codec-vs-math checks, real Vulkan batches1/28/64+repeat28,
full guard/tail/input checks и finish validation/syncvalidation, hardwareGPU и
softwareCI отдельно. Missingcapability/layer будет failure, не PASS.
NOTRUN наэтомcheckpoint: GPU dispatch/readback, oldGPUregressions, CI, original
runtime/golden/performance/halfemulation. Gameplay/render/scene/DTO/Cargo/CI не
меняются. НовыйdraftPR будет Task: GPU-010, неPR16; GPU005 остаётся открытой.
