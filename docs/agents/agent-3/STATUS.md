# Агент №3: GPU-004

Task: GPU-004
Owner: Agent3
Status: PR/review; локальные проверки завершены, ожидает приёмки ведущим
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
Base: 312907a4835d21d66b2e7f8920ed298fb2896589010c576fa422509fe5247fbb
Implementation head: 36b8c882f08353ac3b986419bde1a87d7cac2fda4279e8d3daf2e54808536013
PR base: codex/native-foundation; новый draft с Task: GPU-004

## Начало и границы

Checkout был чистым на daaee16c; незавершённых изменений не было. PR7 проверен
как merged. Разрешённый ff-only origin/codex/native-foundation успешен до312907a.
AGENTS/TASKS/MATERIAL_CONTRACT и зависимости прочитаны; EnvironmentProbe
подтвердил Agent3 runtime на D. Общий DTO использован напрямую, не скопирован.

## Реализация

Production Renderer::from_material_scene / draw_material / material_stats
принимает validated MaterialScene. Отдельные WGSL/pipeline для template
native.synthetic.opaque-unlit-base-color version1: explicit opaque states,
linearRGBA tint, UV0dimension2, NativeWorld indexed triangles, authored slot
transform затем explicit orientation. Fixed nearest/clamp/no mip/AF1 sampler.
Pending/unknown/unsupported template/state/sampling/channels дают диагностику.
UVoverflow диагностируется до packing. Scene/cache/main/Cargo/CI/scene.wgsl
не менялись; build.rs добавляет отдельные material SPIR-V outputs.

Private upload plan и MaterialGpu владеют packed buffer/draws/resources;
source bytes borrowed только до завершения construction. Разные encodings —
раздельные arrays. Dedup identity+encoding; aggregate base32MiB/mips44739243bytes/
resources64 до больших allocations. Shared geometry/count caps сохранены.
Primitive/index order не сортируется по material. Общий window/device/frame/
swapchain/capture reused; recreate не заменяет static geometry/textures.
Дополнительного legacy white upload в новом constructor нет.

## Проверки

Через свою tools/dev.ps1 -Agent 3: fmt, workspace Clippy all-targets -Dwarnings,
workspace tests и release workspace build PASS.402ordinary test invocations,
включая40 повторных module tests;15 новых readiness/budget/order functions и
один independent color oracle. Pending/dangling/unsupported cases,64/65resources,
one decoded2049²texture×2encodings aggregate budget, finite UVoverflow проверены.

Через dev.ps1 -Agent 3 -Gpu с Khronos nightly-16a0af0 + sync validation:
- Полный debug GPU suite:9test functions PASS, включая старые movement/texture/
  culling и16 Tutorial RGBA comparisons, GPU-003 и новый production material pass.
- Новый material GPU в debug и release:20patches×4phases на build;24draws,
  2arrays×2layers,80texturebytes,1920vertexbytes/576indexbytes. Initial/repeated/
  recreate/actual640×360→360×640, target B8G8R8A8_SRGB,RGBtol2/alpha1.
- UV corners/negative scale/transform→orientation, linear tint, alpha0 opaque
  без discard/blend, depth test/write, cull и equal-depth authored order PASS.
- geometry upload1, actual texture transfer1 на каждый resource; actual texture
  generations стабильны во всех фазах. Validation0 включая destroy.

Frozen release Tutorial повторён тем же CLI и сравнен с принятым GPU-003
baseline из f8c5b29: PNG побайтно идентичны, SHA256
0e41e5580a07be24c703c12379a651ccc91a48ef75ecd417791c8cf17aa58eb9.
Mesh98658vertices/staticupload1/dynamic0/3551688uploaded bytes; textures7×512²/
10mips/9786700logical bytes/AF8 прежние. Validation0 до/после. Cache SHA прежний:
a7232e7e0946bf18a8ce8fcb681b855520acf2c176d0ec23c94a4b4a1074c771.
Original PNG/payload остаются только в runtime, в Git не добавлялись.

Независимый review без blockers; оба замечания устранены. Ownership PASS.
Подробности: GPU-004.md и GPU-004.json. Exact final checkpoint head/CI отмечаются
в новом draft PR. Самостоятельного слияния нет.

## Ограничения и следующий шаг

Один строго synthetic unlit/base-color template; square decoded RGBA8 и
NativeWorld position/UV0dimension2, остальные inputs требуют явного adapter.
Other templates/states/samplers, source Standard/lighting, HDR/compression,
normal packing не реализованы. Source identity/evidence структурно проверены
общим DTO и не доказывают original parity. Logical bytes не включают padding/
driver allocations; total VRAM/peak RAM/FPS преимущества не измерялись.

Ведущий принимает exact head и интеграционные regressions; source-compatible
shader/lighting — следующий GPU-005 после отдельного назначения. main/CLI и
общий source adapter остаются у ведущего.
