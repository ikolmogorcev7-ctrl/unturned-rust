# Агент №3: GPU-003

Task: GPU-003
Owner: Agent3
Status: PR/review; проверки завершены, ожидает приёмки ведущим
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
Base: f8c5b292a60f4362987860a2d9af6b9b3d702dd2b61d3674e0ada9dc23cf566b
Implementation head: 86fa7c63fcd1e6ff0fbe69d06a15873832dd9ba6d1e5857202e9f55bee549e37
PR base: codex/native-foundation; новый draft с Task: GPU-003

## Начало и границы

До начала checkout чистый на b06549f, незавершённых изменений не было.
PR №4 проверен как merged; разрешённый --ff-only origin/codex/native-foundation
успешен до точного f8c5b29. AGENTS/TASKS/MATERIAL_CONTRACT прочитаны.
EnvironmentProbe подтвердил выделенный Agent3 runtime на D.

## Реализация

Explicit backend TextureEncoding::SrgbColor / LinearRgba8Data, соответственно
R8G8B8A8_SRGB / R8G8B8A8_UNORM. Один enum определяет RGB mip arithmetic и
форматы image/view. Linear data — четыре independent scalar channels, не
normal decoder; alpha всегда линейная. Raw RGBA API принимает borrowed слои
независимо от SceneCache. Layout/budgets/все длины проверяются до большого
mip allocation; device sampled/linear-filter limits — до image allocation.
Legacy new(scene) остаётся sRGB с прежними mips/AF/sampler/alpha policy.

Свой минимальный cfg(test) fragment probe читает явный LOD и полный RGBA,
не выполняет ручной transfer/cutoff. SPIR-V проверен read-only review и реальным
Vulkan validation. Отдельный filtered child process обходит ограничение Winit
одним EventLoop. Тестовые generation и successful transfer counter доказывают
residency отдельно от неизменной логической статистики TextureStats.

## Проверки

Через свою tools/dev.ps1 -Agent 3:
- fmt --all -- --check — PASS.
- clippy --workspace --all-targets --locked -- -D warnings — PASS.
- test --workspace --locked — 319 обычных invocations PASS, из них24 повторяют
  imported modules;5 новых CPU test functions, прежние mip goldens сохранены.
- build --release --workspace --locked — PASS.

Через dev.ps1 -Agent 3 -Gpu с Khronos nightly-16a0af0 и sync validation:
- Полный debug GPU suite:8 test functions PASS, включая старые movement,
  texture/filtering/residency и16 Tutorial/culling RGBA comparisons.
- Новый encoding probe в debug и release:по12 phase records /24 layer samples,
  initial/recreate/resize; constantRGB128 -> targetRGB128/188 по encoding;
  checker mip1 корректен; alpha128/64, validation0, texture transfer1,
  static upload1/dynamic0, stable generation. При замене Renderer generation
  новая. Actual target B8G8R8A8_SRGB; допуски RGB2LSB/alpha1LSB.

Frozen release Tutorial:baseline получен до изменений из f8c5b29, после повторён
тот же CLI (3frames/player-smoke/workers2/640x360/validation). PNG побайтно
идентичны, SHA256 0e41e5580a07be24c703c12379a651ccc91a48ef75ecd417791c8cf17aa58eb9.
Mesh:98658vertices,staticupload1/dynamic0,3551688uploaded bytes — прежние.
Textures:7×512²,10mips,9786700logical bytes,AF8 — прежние. Validation0 до/после.
Original PNG и полные логи остаются только в своём runtime outputs.

Scene cache SHA до/после: a7232e7e0946bf18a8ce8fcb681b855520acf2c176d0ec23c94a4b4a1074c771.
Diff assets/cache, scene/production WGSL, main, Cargo и CI относительно base
пустой. Общий PROGRESS/контракт не правился. Ownership PASS.

Подробности: GPU-003.md и GPU-003.json. Exact checkpoint head/CI фиксируются
в новом PR; код реализации указан выше. Самостоятельного слияния нет.

## Ограничения и следующий шаг

Один encoding на квадратный RGBA8 array. Mixed encodings в одном array,
HDR/compressed formats, source semantic inference, normal packing и полный
material pipeline не добавлялись. GPU probe — диагностический test-only pass;
production opaque alpha/shader semantics сохранены. Logical upload bytes
проверены; total VRAM и performance benefits не измерялись и не заявлены.

Ведущий проверяет exact base/head и принимает GPU-003. Следующий production
material slice — GPU-004 после DATA-001B/CONTENT-003 и отдельного назначения.
