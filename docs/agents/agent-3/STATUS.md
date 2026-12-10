# Агент №3: GPU-006

Task: GPU-006
Owner: Agent3
Status: implementation/checks
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
Base: 9a5df976b537f85134ccd24a8a04381cdac7034b3989902367ba1b1a18fed46a

Checkout был чистым наa22ce4ad; PR8 merged подтверждён через GitHub. Разрешённый
ff-only origin/codex/native-foundation успешен до9a5df97. AGENTS/TASKS Fifthwave/
MATERIAL_CONTRACT/STATUS/PROGRESS прочитаны. EnvironmentProbe: Agent3 runtime D.

Template id native.synthetic.opaque-unlit-base-color теперь version1 иversion2.
V1 сохраняет square/fixed sampler и прежний upload path. V2 rectangle RGBA8,
nearest/linear min/mag, none/nearest/linear mip, Repeat/Clamp/Mirror, finitebias,
explicitAF. Raw source enums не трактуются; shared DTO unchanged.

Grouping/dedup fullidentity+dimensions+encoding+sampler. Base32MiB/resources64;
all-v1 mipcap44739243 прежний, v2/mixed mipcap64MiB, exactmip extents/sums.
Rectangular area filtering сu64coverage, sRGB RGB/linearalpha. Hardware caps всех
групп доimage allocation; unsupportedbias/AF/filter capability — diagnostic,
безfallback. AF>1 поддержан только при explicitlinear min/mag. Request/effective
sampler stats видимы. None maxLOD0.25 при min!=mag/AF>1 сохраняет minification
с выбором base; v1maxLOD0. Это сверено с Khronos Samplers, no inferred source parity.

Новые CPU tests:9rectmip/10v2plan/1independentGPUoracle. Первый частичный CPU
прогон52PASS/1oldnegativefailed: старый test считалversion2unknown; changedto3.
Initial production check PASS; workspaceClippy-Dwarnings PASS послеcorechanges.
Workspace tests и первыйGPUv2 прогон сейчас выполняются; нельзя считать их
завершёнными. GPUscene34patches×4phases +AF invariant-only, productionshader.
Независимый review нашёл None/minmag maxLOD0bug; mainfix добавлен сnewGPUcases.

Static images/descriptors/buffers принадлежат renderer, recreate reused. Legacy
main/Cargo/CI/cache/scene.wgsl не менялись. Builds толькоdevAgent3, GPU с-Gpu.
Next: completeCPU/GPU, сохранитьimplementationcommit, release+legacy/frozen
Tutorial checks, finalreceipt и новыйdraftPR с Task: GPU-006. Не сливать.
GPU-005 original source shader/lighting остаётся отдельной задачей.
