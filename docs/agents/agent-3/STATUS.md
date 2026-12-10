# Агент №3: GPU-002

Task: GPU-002
Owner: Agent3
Status: PR/review; подготовительный этап, ожидает приёмки ведущим
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
Base: 8c4e8d38ea879714e4e1533f17493ca058d355e3c5cc1fd6ee7a8dbb4a67f149
Implementation head: 5fe8c410e75e80fadfd9912866171c64dda002f5d9f961dc826eb539ac7053ff
PR base: codex/native-foundation
PR: https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/4

## Синхронизация — 10 декабря 2026

До начала checkout был чистым на a06fa4d; незавершённых изменений не было.
PR №3 проверен как merged. Локальный origin/codex/native-foundation совпал
с live remote8c4e8d3. Разрешённый git merge --ff-only выполнен успешно.
AGENTS/TASKS/MATERIAL_CONTRACT и принятый CONTENT-001 прочитаны.
EnvironmentProbe подтвердил выделенные Agent3 target/cargo-home/temp/cache/outputs.

## Результат

MATERIAL_REQUIREMENTS.md: две подтверждённые families, properties/defaults,
pass/variant/state bindings, opaque/cutout/fade/premultiply, alpha/depth/cull,
normal/tangent/UV/color/space, linear/sRGB, sampler, missing data и lighting inputs.
SDK/AUDIT факты, предлагаемые REQ и PENDING разделены. Требования не являются
DATA-001 DTO: общий формат, версия/миграция и budgets остаются у ведущего.
MATERIAL_EVIDENCE.json содержит source hashes и компактные metadata witnesses,
не shader programs/mesh/RGBA payload. Проверены11 SDK/Rust Git blob hashes,
2 shader/7 material/10 mesh witnesses; raw Texture2D enum не угадывается.

material-reference/{fixtures.json,verify.rs,README.md}: придуманные числовые
inputs/expected values (JSON6281B), 8 CPU reference tests и будущие GPU criteria.
Покрыты RGB transfer/linear alpha, UV order, reflected nonuniform TBN,
named state vs raw val, separate-alpha blend, mode-specific alpha/cutout,
calibration-only NdotL и missing-data catalogue. Это не production validator
и не original BRDF/pixel oracle. Тесты подключены только в imported_gpu.rs.

Независимые read-only reviews исправили различия low detail variants между
families и уточнили textured-only legacy cutoff. После исправлений существенных
замечаний по исследованным источникам/математике не осталось.

## Проверки

Через свою tools/dev.ps1 -Agent3:
- fmt --all -- --check — PASS.
- clippy --workspace --all-targets --locked -- -D warnings — PASS.
- test --workspace --locked, включая 8 новых reference tests — PASS.
- build --release --workspace --locked — PASS.

Через dev.ps1 -Agent3 -Gpu с Khronos nightly-16a0af0 и sync validation:
существующий frustum_culling_matches_full_draws_after_rotation_and_resize — PASS;
16 RGBA comparisons, synthetic/Tutorial/front/rear/recreate/resize,
validation0/static upload1/dynamic0. Это baseline regression, не material GPU test.
Лог в своём runtime outputs/gpu002-existing-renderer-regression.log.
Новые material pixel tests и performance/VRAM measurements здесь не выполнялись:
production pipeline не менялся, эти проверки относятся к GPU-003.

Все19 выбранных original source files повторно хешированы до/после и неизменны.
Scene до/после: a7232e7e0946bf18a8ce8fcb681b855520acf2c176d0ec23c94a4b4a1074c771.
Diff production client/src, assets/src, engine и Cargo относительно base пустой.
Implementation head указан выше; exact checkpoint head/CI фиксируются в PR №4.
Общий PROGRESS не правился.

## Границы и следующий шаг

SDK wrappers доступны, UnityStandard includes в SDK отсутствуют. BRDF/packing,
raw texture encoding mapping, loader fixup applicability, installed program
соответствие SDK и original runtime reference остаются PENDING. Подготовка
GPU-002 завершена с этими явными пробелами; полного переноса материалов нет.

Ведущий принимает требования, выбирает минимальный полный slice и реализует
DATA-001 с provenance, validation, budgets и legacy/reimport policy. После
готовности контракта и отдельного назначения GPU-003 подключает production
pipeline. Передача через новый draft PR; самостоятельного слияния нет.
Предыдущий GPU-001 принят ведущим; его исходный отчёт сохранён в GPU-001.json.
