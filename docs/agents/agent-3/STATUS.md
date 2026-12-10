# Агент №3: GPU-007

Task: GPU-007
Owner: Agent3
Status: implementation/checks
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
Base: 663a5b63420af5a1a17a901fbafb57d6e8ef81acbeb18dbc759741b696e60f44

Начальный checkout чистый на ff2ed998. PR10 merged проверен через GitHub.
По поручению пользователя выполнены fetch origin codex/native-foundation и
merge --ff-only до663a5b6; ancestor checkpoint проверен. Новые AGENTS, TASKS,
MATERIAL_CONTRACT, PROGRESS и DEPENDENCIES прочитаны; EnvironmentProbe: Agent3 D.

Добавлен отдельный native.synthetic.opaque-lambert version1 по общему workflow.
Lambert-only, NativeWorld/UnitLength normals, position+normal+UV0, mixed scenes
и неподдержанные каналы диагностируются. RGB каждого ambient/light <=16,
не более8 lights; sampling наследует GPU006. Packed lit vertex32bytes, unlit20
сохранён. Формула исполняется в fragment shader; near-zero N length²<=1e-12
даёт ambient-only, alpha не освещается. Исходная матрица не применяется повторно.

Owned UBO288bytes/set1binding0, отдельные descriptor/layout, upload после actual
coherent memcpy один раз. Push112bytes прежний. Device caps всех ресурсов до
material allocations; UBO bytes включены в geometry/resource preflight.
Отдельные lambert WGSL/build outputs/pipeline. Legacy WGSL/main/Cargo/CI/shared
DTO не меняются. Vulkan resources освобождаются после idle.

Production cargo check и workspace Clippy all-targets -D warnings через devAgent3 PASS.
Compile-time vertex/UBO layout guards добавлены; independent review без blockers. Полные
CPU/GPU/fmt/Clippy/release/legacy checks ещё не завершены; новые tests пишутся
в отдельных файлах. Ожидается independent read-only review. Не считать текущий
checkpoint завершённой приёмкой. Все outputs/builds Agent3 на D; GPU только-Gpu.

Next: закончить independent CPU/pixel oracles и отрицательные тесты, проверить
на GPU initial/repeated/recreate/resize и actual UBO generation/upload counters,
сохранить commits/receipt, новый draft PR с Task: GPU-007. Не сливать.
Original Standard/normal maps/shadows/source lighting остаются в GPU-005.

Checkpoint: первый workspace run остановился на прежнем exact diagnostic test.
Для unlit восстановлен прежний текст ошибки vertex channels; Lambert имеет отдельную
диагностику. Сам lighting code не менялся. Workspace run повторяется.
