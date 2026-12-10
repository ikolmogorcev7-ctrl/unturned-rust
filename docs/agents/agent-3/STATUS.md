# Агент №3: GPU-004

Task: GPU-004
Owner: Agent3
Status: implementation/checks
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
Base: 312907a4835d21d66b2e7f8920ed298fb2896589010c576fa422509fe5247fbb

Начальный checkout чистый; PR7 merged подтверждён через GitHub. Разрешённый
ff-only origin/codex/native-foundation выполнен до312907a. AGENTS/TASKS/
MATERIAL_CONTRACT и зависимости прочитаны; EnvironmentProbe подтвердил Agent3 D.

Production Renderer::from_material_scene / draw_material использует существующий
validated MaterialScene. Отдельный WGSL/pipeline: template
native.synthetic.opaque-unlit-base-color version1, fixed explicit opaque state,
linearRGBA tint, UV0dim2 NativeWorld indexed triangles, transform затем orientation.
Exact nearest/clamp/no mip/AF1 sampler. Неизвестные/pending/unsupported данные
диагностируются; новый source/material DTO не создаётся. Разные encodings —
раздельные homogeneous arrays. Geometry и textures принадлежат MaterialGpu,
recreate меняет только swapchain resources. Общий legacy путь сохранён.

Первый debug production GPU calibration PASS:24draws,2resources/4layers/80bytes,
20interior patches×4phases (initial/repeated/recreate/resize),RGBtol2/A1,
linear tint/UV/depth/cull/order/alpha0; validation0. CPUnegative/budgets tests и
actual residency guards добавляются; полные fmt/Clippy/tests/release/legacy GPU
и frozen Tutorial checks ещё не завершены. Независимый review без blockers;
замечание UVoverflow guard учтено, sampling diagnostic уточнён.

Legacy scene.wgsl/main/Cargo/CI/cache не меняются. Full source shader/lighting
parity, HDR/compression/normal packing не заявлены. Все outputs/builds в runtime
Agent3 через dev.ps1, GPU только с -Gpu. Следующий шаг: завершить CPU/GPU и
legacy regressions, сохранить результаты, новый draft PR с Task: GPU-004.
