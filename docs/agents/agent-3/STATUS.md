# Агент №3: GPU-001

Task: GPU-001
Owner: Agent3
Status: PR/review; ожидает приёмки ведущим, самостоятельного слияния нет
Bootstrap: 77814ad9eff02bcfc8e548cc9dccd83d87e40e55abcfea9c9673ffd5c0d55d22
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
PR base: codex/native-foundation
PR: https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/3
Код и QA: 18b0c2c79ba6b3e2dc1fdd6e3fa025aa4b607231b2c10b8bf850ea62eae307b1

## Реализация — 10 декабря 2026

AABB и draw ranges вычисляются один раз по render vertices. Отсечение CPU
использует фактическую матрицу GPU и шесть плоскостей Vulkan0<=z<=w.
Касание/численная неопределённость остаются видимыми; invalid matrix рисует всё.
Запас округления учитывает исходные clip rows до вычитания far-plane;
независимый review нашёл этот случай, добавлен regression test.

Только полное упорядоченное разбиение static tail допускает отсечение.
Schema2-valid gaps/overlap/reordering/terrain-crossing сохраняют прежний
полный tail draw. Соседние видимые ranges объединяются. Terrain рисуется
целиком; primitive order, static revision/storage и однократный upload сохранены.
Cache DTO, physics, main/report/CLI, зависимости и GPU allocations не менялись.
Test-only on/off и счётчики используют тот же renderer для QA; дублирующего
рендерера или модели сцены нет. Статистика static vertices/draws включает
terrain, исключает dynamic bodies; пустые instance ranges не считаются objects.

## Проверки

Через свою tools/dev.ps1 -Agent3: fmt --all -- --check; Clippy --workspace
--all-targets --locked -- -D warnings; test --workspace --locked;
build --release --workspace --locked — PASS. После последних QA-уточнений
повторены fmt и client all-targets Clippy. Ownership gate — PASS.

CPU: все6 плоскостей, касание/пересечение, near/far, camera-inside, rotations/
aspects, invalid matrix/bounds, f32 far-boundary cancellation, clip oracle,
range fallback, terrain-only и сохранение storage/revision — PASS.
Path-import GPU harness повторяет19 unit tests; это не19 новых сценариев.

Через dev.ps1 -Agent3 -Gpu с Khronos nightly-16a0af0 и sync validation:
7 GPU test functions — PASS, включая прежние movement/texture/residency.
Отдельный GPU-001 harness в debug и release: по16 точных RGBA-сравнений
on/off, synthetic partition/gap/overlap и read-only Tutorial, front/rear180,
recreate и реальный resize640x360 ->360x640 — PASS. Validation errors0,
в каждой imported scene static uploads1/dynamic0, geometry builds1/dynamic0.
CI точного18b0c2c:48470935127 — ownership/Windows/Linux-Vulkan/MSRV1.88 PASS.

## Сопоставимые измерения

Результаты и определения метрик: GPU-001.json. i5-12400F, RTX5060Ti,
Windows10, driver32.0.16.2140, actual1920x1080/IMMEDIATE, release,
validation/capture выключены. Три запуска, в каждом3 ABBA на каждый из2 видов:
30warmup +120samples/block; всего8640 GPU samples, пропусков нет.
Перед первым запуском gate дождался3s без сборок/audit/CPU benchmark;
до/после каждого запуска конкурирующих project processes не обнаружено.
Ведущий ранее остановил CPU-001; запрос окна зафиксирован в PR.

Медиана block-p50 GPU: front0.277504 ->0.263488ms; rear0.288288 ->0.277760ms.
CPU range preparation:2.13 ->563.32ns /2.13 ->623.93ns (front/rear),
это медиана run-p50 средних21x10000 batches, без Vulkan и без построения VP.
Draws2 ->6/8; vertices98658 ->93078/94272; culled objects29/24 из47.
Draw-wall, включая fence/acquire/presentation: median block-p50
0.35345 ->0.33975ms /0.36105 ->0.35370ms. Это не изолированное CPU-время.

Профили короткие, фон Windows/частоты не изолировались; batch/block percentiles
не являются pooled frame p99 или доказательством FPS полной игры/старого GPU.
Total VRAM не измерялся; код GPU allocations и resident buffer не изменён.

## Данные, ограничения и следующий шаг

Tutorial SHA-256 до/после: a7232e7e0946bf18a8ce8fcb681b855520acf2c176d0ec23c94a4b4a1074c771.
Steam/SDK/shared cache только читались; raw mesh/texture/PNG в Git не включены.
QA camera=spawn+1.65Y — фиксированная тестовая поза. Pixel identity относится
к прежнему renderer, не доказывает полный shader parity с оригинальной игрой.
LOD/occlusion/streaming/lighting и цель60FPS слабогоПК остаются открытыми.
X11/Xvfb покрывается CI; Wayland/macOS не проверялись.

Следующий шаг: №1 проверяет exact head/base и интегрированный результат
в INT-001, затем обновляет общие TASKS/PROGRESS. При необходимости product
CLI/report statistics — отдельный prerequisite №1. GPU-002 не начиналась:
нужны DATA-001, CONTENT-001 и явное назначение ведущего.
