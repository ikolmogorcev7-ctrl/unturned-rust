# Параллельная разработка

Обновлено: 10 декабря 2026. Единственный редактор этого распределения — агент №1.
Цель — полный личный некоммерческий Rust/Vulkan-порт по ROADMAP; этот список
задаёт ближайшие зависимости и не исключает остальные обязательные системы.

## Проверенная база

Интеграция: `codex/native-foundation`, draft [PR №1](https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/1).
Приняты CONTENT-001 и GPU-001 через PR №2/№3. Общий код — `1bc11ca`.
[CI 48474301493](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48474301493):
Windows, Linux/Vulkan, MSRV1.88 — PASS. Локально264 обычных test invocations
(19 повторяют переиспользованные модули),7 GPU functions и16 on/off RGBA comparisons.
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
Оба PR завершены и приняты ведущим: №2 head024963d → merge9252c8a;
№3 heada06fa4d → merge1bc11ca. CI точных heads и объединённого кода PASS.
Проверенное local candidate tree совпало с реальным GitHub merge tree.
Для следующей задачи использовать новый PR после синхронизации своей базы.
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
| CPU-001 | №1 / проверено | INFRA-001 | Полный quiet release run на clean94f9b5a:15 modes/cases,7 repeats,720 lockstep ticks, все состояния побитово совпали. На65536 bodies p50 serial296,3мкс,4workers86,0мкс,8workers81,1мкс. На64 serial быстрее. Не AI/FPS; подробности в cpu-baseline receipt. |
| CONTENT-001 | №2 / принято | INFRA-001 | PR №2 merge9252c8a;98nodes/103refs/19sources, workers1/2/4 byte identity. Integrated real audit даёт тот же SHA049f5c15. Cache/schema/runtime прежние. |
| GPU-001 | №3 / принято | INFRA-001 | PR №3 merge1bc11ca; conservative frustum/range fallback,16 RGBA comparisons/validation0/residency PASS. Terrain полный, source order/cache/physics прежние. |
| INT-001 | №1 / проверено | CONTENT-001, GPU-001 | Независимое review без blockers, последовательные merges,264tests/fmt/Clippy/release/7GPU/actual routes/CI PASS. Версионная сборка releases/int-001-1bc11ca, Desktop smoke3frames. |
| DATA-001 | №1 / частично реализовано | CONTENT-001, требования GPU-002 | DATA-001A identity/bindings готов:12 новых tests,276workspace/30no-default/21scope cases,fmt/Clippy/release PASS. DATA-001B shader/channel/vertex semantics и scene migration остаются в проектировании после приёмки GPU-002. |
| DATA-001A | №1 / проверено | CONTENT-001 | Code7f8af3b, CI48484442452 Windows/Linux-Vulkan/MSRV1.88 PASS;276local/30no-default/21scope tests,fmt/Clippy/release PASS. cache::materials identity/bindings, schema2/published renderer прежние. Receipt: reports/2026-12-10-material-inputs.json. |
| DATA-001B | №1 / проектирование | DATA-001A, принятый GPU-002 | Полный общий material/channel/vertex контракт, budgets/legacy/reimport policy и версия сцены. Новый prerequisite до GPU-003; shader semantics из audit автоматически не выводить. |
| CONTENT-002 | №2 / назначена, можно начинать | CONTENT-001, INT-001 | Read-only Workshop inventory/resolution с explicit root/source-kind/itemID, deterministic GUID conflicts/dependencies/provenance, synthetic fixtures и доступные реальные пакеты. Подробности ниже. |
| GPU-002 | №3 / назначена, можно начинать подготовку | CONTENT-001, INT-001 | Таблица source shader semantics и требований к DATA-001, synthetic material reference fixtures; production pipeline и serialized DTO пока не меняются. Подробности ниже. |
| GPU-003 | №3 / очередь | DATA-001, GPU-002 | Первый production material/lighting slice по согласованному DTO, original semantics и pixel fixtures, budget/validation/profile. Этап полного переноса материалов сохранён, подготовка GPU-002 его не заменяет. |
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

## Следующие поручения после INT-001

CONTENT-002: отдельная CLI/library возможность inventory/resolution локального
Workshop root, переданного явно. Пакеты идентифицируются published item ID,
source-kind/version/hash и asset GUID; зависимости/конфликты/неподдержанное
видимы в детерминированном отчёте. Повторно использовать provenance и bounded
readers; raw assets/бинарный код не исполнять и не публиковать. Начать с synthetic
packages: shared/missing/duplicate GUID, dependencies/cycles, traversal/reparse,
лимиты, workers1/2/4 и unchanged inputs/create-new output. Реальный root, если
существует: `D:\SteamLibrary\steamapps\workshop\content\304930`, только чтение.
Отсутствие папки/пакетов описать явно; не загружать и не менять подписки/Steam.
Runtime mod loading и общая совместимость этим этапом не объявляются готовыми.
Новые notes — docs/agents/agent-2/CONTENT-002.md и STATUS.md; Task: CONTENT-002.

GPU-002: подготовить docs/agents/agent-3/MATERIAL_REQUIREMENTS.md и synthetic
reference fixtures по MATERIAL_CONTRACT.md: shader families/properties/pass
bindings, spaces/channels, linear/sRGB, null/missing cases, alpha/cull/depth,
необходимые данные импортера и expected checks. Для каждого утверждения —
source/hash или явное pending; недоступный original runtime не выдумывать.
Production shader pipeline/cache/vertex DTO не менять до DATA-001.
Подготовка не требует остановки разработки №2. Task: GPU-002, отдельный PR.

Перед началом сохранить свои изменения, проверить clean checkout, выполнить
разрешённый fast-forward своей ветки к origin/codex/native-foundation и прочитать
обновлённые AGENTS/TASKS. Ведущий обновляет общие remote refs; самостоятельный
force/rebase/reset чужих данных запрещён. Новые задачи не добавлять в PR №2/№3.
