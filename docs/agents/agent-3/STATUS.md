# Агент №3: GPU-007

Task: GPU-007
Owner: Agent3
Status: PR/review — локальные проверки завершены, ожидает приёмки ведущим
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
Base: 663a5b63420af5a1a17a901fbafb57d6e8ef81acbeb18dbc759741b696e60f44
Initial implementation: 7197f421e378bcf05952079bd53518633a5cfb914327ecbac7c74e5e6b3d0686
Implementation head: a02bb682f1d4397b2271f9efa3bada09cad940625c62a1958c873b5041f88170
PR base: codex/native-foundation; новый draft с Task: GPU-007

## Начало и результат

Checkout был чистым на ff2ed998. PR10 merged проверен через GitHub. По поручению
пользователя выполнены fetch origin codex/native-foundation и merge --ff-only
до663a5b6; checkpoint ancestry проверен. Новые AGENTS/TASKS/MATERIAL_CONTRACT/
PROGRESS/DEPENDENCIES прочитаны. EnvironmentProbe подтвердил Agent3 runtime на D.

Отдельный native.synthetic.opaque-lambert version1 по shared SyntheticLambert:
Lambert-only сцены, NativeWorld UnitLength normals + UV0dimension2, без повторного
source transform. Mixed unlit/lit и unsupported channels дают диагностику.
RGB ambient/каждого из<=8 lights ограничен0..16 до allocations. Sampling наследует
GPU006. Fragment нормализует N после interpolation; при length²<=1e-12 остаётся
ambient. L направлен к свету и нормализуется безопасно. Alpha не освещается;
discard/tone mapping не добавлены, LDR saturation явная. Это не Standard parity.

Lit vertex32bytes, unlit20 прежний. Immutable owned UBO288bytes/set1binding0,
отдельный descriptor/layout, actual coherent host copy1. Push112bytes прежний.
Device caps всех material ресурсов и budgets (включая stride32 иUBO288) проверены
до allocations. Recreate/resize сохраняют свет/geometry/textures. Нового API
обновления света нет. Compile-time offsets/sizes guards добавлены; два review
без blockers. Старый unlit diagnostic восстановлен после exact-message regression.

## Проверки

Через свою tools/dev.ps1 -Agent 3: fmt, workspace Clippy all-targets -D warnings,
workspace tests, release workspace build — PASS. 604 ordinary invocations,
включая76 reused module tests. 15 новых readiness/budget functions и один
независимый f64 pixel oracle. Проверены normals/lighting/template/state readiness,
0/8/9lights, cap16, invalid/mixed inputs, max220000vertices/660000indices и
точные rectangular/sampler budgets; unlit не получает UBO и сохраняет stride20.

Все GPU-запуски через dev.ps1 -Agent 3 -Gpu, Khronos nightly-16a0af0 + sync validation:
- Полный debug GPU suite11functions PASS, включая GPU003/GPU004/GPU006 и16
  legacy Tutorial/culling RGBA comparisons с optional original scene.
- Lambert debug и release: по6сцен/24phase records/164patch comparisons,
  3×3pixels. Initial/repeated/recreate/resize641×361→361×641. +/-axes, oblique,
  ambient-only, zero lighting,8lights, zero/near-zero interpolated N, HDR cap/
  saturation, оба encodings иalpha0. Три varying-normal witnesses отличают
  fragment lighting от vertex lighting с заметной разницей.
- Target B8G8R8A8_SRGB, tolerancesRGB2/A1; максимальная измеренная ошибка1.
  UBO288bytes/upload1, поколения стабильны в каждой сцене и новые при замене
  Renderer; texture transfer1/resource, geometry upload1, validation0 включаяdestroy.

Frozen release Tutorial повторён тем же CLI и byte-identical принятому GPU003
baseline изf8c5b29: SHA2560e41e5580a07be24c703c12379a651ccc91a48ef75ecd417791c8cf17aa58eb9.
Staticvertices98658/staticupload1/dynamic0, textures7×512²/10mips/9786700logicalbytes/
AF8/validation0 прежние. Cache SHAa7232e7e0946bf18a8ce8fcb681b855520acf2c176d0ec23c94a4b4a1074c771.
Original PNG/payload остаются только в runtime. Engine/main/CLI/Cargo/CI/shared
cache/DTO иlegacy scene.wgsl не менялись. Build.rs меняет только новые shader outputs.

## Передача и границы

GPU-007.md описывает контракт; GPU-007.json содержит sanitised measurements обоих
builds, layouts/counters/границы. Exact final head/CI фиксируются в новом draft PR.
Ownership PASS. Самостоятельного слияния нет; приёмка и integration у ведущего.

Logical payload не включает Vulkan padding/driver allocations. Total VRAM/peak
RAM/FPS преимущества не измерялись и не заявлены. GPU-005 original Standard,
normal maps, shadows и source lighting остаются отдельными задачами.
