# Параллельная разработка

Обновлено: 10 декабря 2026. Единственный редактор этого распределения — агент №1.
Цель — полный личный некоммерческий Rust/Vulkan-порт по ROADMAP; этот список
задаёт ближайшие зависимости и не исключает остальные обязательные системы.

## Проверенная база

Интеграция: `codex/native-foundation`, draft [PR №1](https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/1).
Последний проверенный игровой код — `cd479e8`, checkpoint — `0af0801`.
[CI 48465936544](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48465936544):
Windows, Linux/Vulkan, MSRV1.88 — PASS; локально218 обычных и6 GPU-тестов.
Tutorial:47 объектов,98658 вершин,7 текстур512²,23 box/1664 triangle collider,
10 лестниц; schema2. Исправлены capsule edge pause, steep-contact hover,
ложная terrain-опора, mips/AF/culling и импорт исходных normals.
Не заявлены полный shader/CCT/terrain/Workshop-паритет или60FPS слабогоПК.

## Исполнители и рабочие копии

| Агент | Рабочая копия | Ветка | Ответственность |
| --- | --- | --- | --- |
| №1 — ведущий | `D:\UnturnedRust\repo` | `codex/native-foundation` | Архитектура, engine/physics/CPU, интеграция, общие контракты, CI/документация, launcher/client orchestration |
| №2 — контент | `D:\UnturnedRust\worktrees\agent-2-content\unturned-rust` | `codex/agent-2-content` | Assets/dat, чтение оригинальных данных, реестр, зависимости контента, Workshop |
| №3 — графика | `D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust` | `codex/agent-3-renderer` | Renderer и scene geometry, Vulkan, shaders/materials/lighting, GPU |

Обе ветки созданы от bootstrap `77814ad9eff02bcfc8e548cc9dccd83d87e40e55abcfea9c9673ffd5c0d55d22`.
№2: [draft PR №2](https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/2),
№3: [draft PR №3](https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/3).
Их initial handoff содержал только собственный STATUS.md. Теперь пользователь
подтвердил, что оба агента работают; локальные изменения находятся в своих
назначенных worktrees и в разрешённых путях. CI initial handoff обоих PR
полностью PASS, включая ownership и Linux/Vulkan; будущий code head проверять снова.
Offline locked Cargo metadata и EnvironmentProbe подтвердили разные каталоги.
STATUS.md фиксирует bootstrap; дальнейший exact base/head хранится в каждом PR.
Рабочие копии не запускали агентов автоматически; запуск в отдельных чатах
подтверждён пользователем. Их процессы и файлы ведущий не перезаписывает.

### Владение файлами

№2: `crates/assets/src/` **кроме cache.rs**, `crates/assets/tests/`,
`crates/dat/src/`, `crates/dat/tests/`, `docs/agents/agent-2/`.
№3: `crates/client/src/renderer.rs`, `renderer/`, `scene.rs`,
`crates/client/tests/gpu.rs`, `imported_gpu.rs`, `docs/agents/agent-3/`.
Границы из `tools/agent-scopes.json` проверяются на полном diff PR, включая
удалённую сторону переименования. Неизвестная ветка или чужой файл — ошибка.
Ведущий делает предварительные изменения shared DTO/schema/manifests/main,
затем сообщает обоим новый контракт и базовый commit. Не дублировать типы.

## Ближайшие задачи

| ID | Исполнитель / статус | Зависимости | Результат и критерий приёмки |
| --- | --- | --- | --- |
| INFRA-001 | №1 / проверено | Проверенный0af0801 | TASKS/AGENTS,2 worktree на D, отдельные runtime, scope guard:19 cases PASS; draft PR №2/№3, EnvironmentProbe/offline Cargo metadata/CI bootstrap и обоих PR PASS. Receipt: reports/2026-12-10-agent-coordination.json. |
| CPU-001 | №1 / инструмент проверен, чистый замер ожидает окна | INFRA-001 | Код a53c358,226tests/fmt/Clippy/release/CI PASS. Serial/1/2/4/8 workers,64/4096/65536 bodies, seed42, побитовый oracle каждого тика; p50/p95/p99 с исключением warmup/reset/pool/JSON. Полный performance run отменён из-за активных параллельных агентов; timings не приняты. См. reports/2026-12-10-cpu-baseline.json. |
| CONTENT-001 | №2 / в работе | INFRA-001 | Продуктовый read-only аудит материалов/зависимостей6 импортируемых типов Tutorial. См. подробности ниже. Schema2/renderer/physics не меняются. |
| GPU-001 | №3 / в работе | INFRA-001 | Консервативное отсечение static instances вне камеры на основе существующего cache2, без изменения cache DTO. См. подробности ниже. Независима от CONTENT-001. |
| INT-001 | №1 / ожидание | Принятый результат CONTENT-001 или GPU-001 | Рассмотреть PR по одному, проверить exact base/head и объединённое дерево; fmt/Clippy/tests/release/CI, Tutorial-регрессии по затронутому поведению, checkpoint. Не смешивать обе реализации до проверки каждой. |
| DATA-001 | №1 / очередь | CONTENT-001 | Общий контракт материалов/нормалей/texture channels для runtime и редактора, версия/миграция/бюджеты/старые кэши. Отдельный prerequisite PR до изменений serialized DTO другими агентами. |
| CONTENT-002 | №2 / очередь | CONTENT-001, назначение №1 | Read-only inventory/resolution Workshop packages с explicit root и source-kind/ID, deterministic GUID conflicts/dependencies/rights. Synthetic fixtures плюс явно доступные установленные пакеты; без загрузки/подписок/изменения Steam и без обещания всей совместимости. |
| GPU-002 | №3 / очередь | DATA-001, CONTENT-001, назначение №1 | Первый точный material/lighting slice по исходным shader semantics с synthetic pixel fixtures и original reference, budget/validation/profile. Mips и baked preview не считаются полным shader-переносом. |
| CPU-002 | №1 / очередь | CPU-001 | Optional tracing и измеряемое сравнение serial cutoff/chunks64/128/256/SoA. Стабильный порядок команд/RNG и1/2/4/8 workers. Новые runtime pools — по реальной streaming-нагрузке, не заранее. |

Статусы: назначена → в работе → PR/review → проверено/интегрировано.
Блокер содержит конкретную отсутствующую зависимость и следующий шаг.
Исполнитель ведёт статус в собственном STATUS.md; общую таблицу обновляет №1.

## CONTENT-001: первое поручение агенту №2

В существующем native-assets оформить повторяемый аудит выбранных Tutorial
definitions: prefab → mesh/material → shader/texture slots. У каждого узла
source/version/fingerprint, стабильный ID и supported/pending/unresolved;
отдельно исходные normal/specular/smoothness/UV/color/alpha/cull/depth сведения,
если доступны. Не угадывать отсутствующие ссылки и не включать raw ассеты.
CLI и модуль аудита принадлежат assets, а не renderer; текущий preview-cache
и его colors/collider остаются прежними. Общий runtime DTO не расширять.

Приёмка: synthetic fixtures с missing/cyclic/duplicate references и бюджетами;
одинаковый отсортированный manifest при1/2/4 workers; ограниченный root,
отказ traversal/перезаписи источника; no raw mesh/RGBA в отчёте. На реальных
6 типах сохранить локальный аудит с source hashes и явными пропусками,
проверить неизменность источников и текущего cache. fmt/Clippy/tests/release,
MSRV/CI; краткая заметка в `docs/agents/agent-2/STATUS.md`.
Дальнейшая генерализация на Workshop — CONTENT-002, не скрытое расширение scope.

## GPU-001: первое поручение агенту №3

Один раз вычислить AABB и draw ranges объектов **по render vertices**,
не по collision proxies. Terrain пока рисовать полностью. Отсекать только
доказанно невидимые instances; использовать Vulkan clip0≤z≤w и настоящий
view-projection. Контакт с плоскостью остаётся видимым; invalid matrix — draw all.
Порядок оставшихся draw сохраняется, static revision/upload не меняются.
Соседние видимые диапазоны объединять, чтобы all-visible не увеличивал число
draw calls. Большой bounds Tutorial_0 ограничивает пользу instance-only culling;
последовательные triangle batches допустимы только без reorder/новой cache-схемы,
с измерением их CPU-цены и консервативной видимости.

Schema2 допускает range gaps/overlap: покрыть их консервативным fallback,
не потерять геометрию у валидного кэша. Не добавлять LOD/occlusion/streaming
и не выдавать CPU frustum culling за GPU-driven rendering. При необходимости
новых report/CLI полей согласовать отдельный main.rs-патч с №1.

Приёмка:6 planes, near/far, rotations/aspect/camera-inside/tangent,
invalid matrix и range fallback tests; GPU culling on/off одинакового кадра,
180° и resize/recreate, validation0/static upload1/dynamic0. Счётчики
submitted/culled objects/vertices/draws и одинаковые before/after CPU/GPU
замеры. До47 draws могут увеличить CPU-цену — показать её, не обещать FPS.
fmt/Clippy/tests/release/CI; заметка в `docs/agents/agent-3/STATUS.md`.

## Изоляция данных и ресурсов

Каждый агент использует `tools/dev.ps1` **из своей рабочей копии**:

```powershell
.\tools\dev.ps1 -Agent 2 -EnvironmentProbe
.\tools\dev.ps1 -Agent 2 -CargoArgs @('test','--workspace','--locked')
.\tools\dev.ps1 -Agent 3 -Gpu -VulkanLayerPath 'D:\UnturnedRust\session\work\validation\nightly-16a0af0' -CargoArgs @('test','-p','native-client','--test','imported_gpu','--locked','--','--ignored','--test-threads=1')
```

ДляN=1/2/3: `D:\UnturnedRust\agents\agent-N\target`, `cargo-home`, `temp`,
`cache`, `outputs`. Compiler jobs по умолчанию2 на агента; для точного CPU
профиля остальные сборки/профили остановить по координации с №1.
`-Gpu` удерживает общий exclusive lock `D:\UnturnedRust\coordination\gpu.lock`
на весь дочерний процесс. Занятый GPU не означает ошибку игры: дождаться окна.
Скрипт проверяет реальный checkout и отклоняет несовпадающий номер агента.

Steam `D:\SteamLibrary\steamapps\common\Unturned`, pinned SDK и проверенный
`D:\UnturnedRust\cache\tutorial-surface-fixes-v1.native-scene.json` — только
чтение. Новые cache/QA — только в своём runtime, отдельное имя/create_new.
Публикацией в пользовательский launcher занимается №1 после приёмки.
Не копировать credentials/config Cargo, не делать общие writable target/temp.

## Pull Request и интеграция

1. Начать с назначенного STATUS и проверить clean checkout, branch/base.
2. Реализация и checkpoints — только своя ветка; globals обновляет №1.
3. Push и draft PR в `codex/native-foundation`, Task ID отдельной строкой.
4. Ownership gate проверяет весь PR; затем Windows/Linux/MSRV и Vulkan.
   Worker push не дублирует PR CI. Изменение base требует нового CI/приёмки.
5. №1 проверяет shared contracts/источники/пределы/точные проверки. После
   последовательной интеграции проверяет объединённый код и пишет PROGRESS.
6. Никто не делает force-push или самостоятельный merge/rebase. Main/релиз
   не обновляются этим handoff. Если требуется разрешение на окончательное
   слияние, сначала подготовить полностью проверенный PR.

CI — проверка, а не административная защита веток: branch protection и
права GitHub не менялись. Приёмка зависит от exact head, а не старого зелёного
статуса или одних записей в журнале. Все цели лицензии/оптимизации/редактора
из AGENTS/ROADMAP сохраняются.
