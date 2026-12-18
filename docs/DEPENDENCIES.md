# Зависимости и восстановление рабочего окружения

## Рабочее состояние — 18 декабря 2026

[Передача №1](reports/2026-12-18-lead-handoff.md) содержит контрольные суммы, состав запуска, диагностические каталоги и откат. Действующий комплект `D:/UnturnedRust/releases/pickup-b80bbd5` содержит `native-client.exe`, `player`, `ui`, `inventory` и сценарии запуска. Вне него обязательны сцена и четыре файла звука из таблицы ниже. Откат — `tooltip-6aa0a26`. Для нового кода `5061272` зависимости Cargo не изменились, проверенный EXE из target отличается от установленного. Справочник локальных материалов [здесь](CONTENT_SOURCES.md#корни).

## Рабочее состояние — 17 декабря 2026

На этом этапе запускался `D:\UnturnedRust\releases\equipment-870912c\play.cmd`. [Версия и контрольные суммы](reports/2026-12-17-equipment-uv.json). Сохранены equipment-fa686ff, inventory-7f98e1d, inventory-87494ec, inventory-1d50d2c, inventory-1a79375, inventory-005306d, inventory-6f0335d, inventory-7df9d1a, inventory-4277a5a и предыдущие выпуски. Обновлены клиент и inventory. Каталоги player и ui совпадают с equipment-fa686ff. Карта, банк звуков и таблицы поверхностей остаются на своих местах. Новых зависимостей Cargo нет.

Для восстановления [выпуска с предметами](reports/2026-12-17-equipment.md) сохранить весь каталог выпуска, inventory-7f98e1d и локальные материалы на D. Рецепт, преобразователь и проверочные данные находятся в `D:\UnturnedRust\agents\agent-1\outputs\holding-d82b57a`. Движения CONTENT-048 хранятся отдельно в `D:\UnturnedRust\agents\agent-2\outputs\motion-048-d82b57a`. При подготовке читается переданный core.masterbundle. Прежняя папка «Unturned Ассеты» использовалась для проверки GLB. Сейчас для поиска доступен экспорт Unity. Для запуска достаточно готового выпуска и его зависимостей на D.

Базовый профиль версии 2 без equipment.json состоит из inventory.json, inventory.ttf, dashboard.json, dashboard.rgba, glyphs.json и glyphs.r8. [Подготовку шрифта](../tools/local-launch/new-dashboard-font.ps1) вызывает основной скрипт PowerShell 7. Используется альфа-канал из поставленного SDK. Старые профили без ссылки на эти метрики читаются с TTF. Собрать пример inventory_art из native-assets с import-bundles. Для [скрипта](../tools/local-launch/new-inventory-profile.ps1) указать `-Sdk`, `-Items`, новый каталог на D в `-Destination` и полный путь к inventory_art.exe в `-ArtBuilder`. Необязательные `-Name`, `-ProBadge` и `-Skillset` задают карточку. Для проверки присланного изображения использован набор 3. Метаданные Steam, core.masterbundle и файлы SDK только читаются при подготовке. Артефакты и рецепт остаются на D вне Git. При запуске привязать профиль и его SHA-256, как описано в [отчёте](reports/2026-12-17-inventory-items.md).

## Рабочее состояние — 16 декабря 2026

[Передача после лестниц](reports/2026-12-17-lead-handoff-after-ladders.md) содержит пути, хеши, проверку и откат. [Старая передача](reports/2026-12-16-lead-handoff.md) описывает INT036. На 16 декабря запуск `D:\UnturnedRust\releases\ladder-9702059\play.cmd` использует локальные player, ui, карту, банк звуков и три таблицы поверхностей. Материалы владельца `C:\Users\User\Desktop\U3-SDK-main` сверять по файлам с `c8f74c43e229e0510f246b17c0650c050ae0d203` в `D:\UnturnedRust\session\work\u3-sdk`. Только чтение. Клон проекта без локальных данных не восстановит игровой кадр.

## История диагностики и прежних зависимостей

INT016 принят 13 декабря 2026. CONTENT-016 даёт чтение исходной текстуры лица 0,
GPU-017 — выборку значения нативной кривой Эрмита. Обе реализации входят в `bbf5a09f`.
Итоговый CI прошёл 4/4 проверок. [Отчёт INT016](reports/2026-12-13-integration-16.json).

B2B2C принят на `f1e48df3`. Обычному клиенту для CPU-диагностики нужны готовый UPOSCHR1 и
один явный узел системы координат на меш. Отдельная release-сборка native-client завершилась успешно,
дерево обычных зависимостей обходится без Unity-декодера и lzma. Статический кадр проверен на `951a5abe`. Для независимой сверки нужны Python и Pillow только в среде QA. [Команды B2B2D](contracts/CHARACTER_STATIC_CAPTURE_V1.md). [Контракт](contracts/CHARACTER_CPU_DIAGNOSTIC_V1.md) · [Отчёт](reports/2026-12-13-character-cpu.json).

Для [CONTENT-017](contracts/THIRD_BODY_LOD_SOURCE_V1.md) нужен локальный pinned blob SDK и установленный Node.js.
Для [GPU-018](contracts/CHARACTER_CAPTURE_FRAMING_V1.md) достаточно принятого native renderer и Vulkan для синтетической проверки.
[INT017 принят](reports/2026-12-13-integration-17.json). При аппаратном запуске через `tools/dev.ps1 -Agent 1 -Gpu` убрать переменные `VK_DRIVER_FILES`, `VK_ICD_FILENAMES` и `VK_ADD_DRIVER_FILES` из окружения процесса. При пустых строках PowerShell 7.7 оставлял переменные заданными и загрузчик не нашёл драйверов. Системные параметры и файлы драйвера менять не требуется.

Для восстановления использовать существующий кэш позиций B2B2B в `D:\UnturnedRust\agents\agent-1\cache`.
Локальные журналы ведущего лежат в `D:\UnturnedRust\agents\agent-1\outputs`, SDK расположен
в `D:\UnturnedRust\session\work\u3-sdk` и используется для чтения. Проверенная
пользовательская сборка на 13 декабря находилась в `D:\UnturnedRust\releases\terrain-grid-262d75e`.
[Точные пути, хеши и журналы](reports/2026-12-13-lead-handoff.md).

Предыдущая контрольная точка: 13 декабря 2026, INT015 sourceda9a6767/tree73001f62
равен testedcandidateb437e484. C015/PR31 и G016/PR30 приняты/closed/merged,
worker+readyCI4/4SUCCESS;1349ordinary/fmt/Clippy/release/rootoriginal/HW/audits PASS.
Exact merged-source PRCI48990310075 SUCCESS4/4; [receipt INT15](reports/2026-12-13-integration-15.json).
B2B2B same-live binary exporter/source producer sourced154d6bc/treed8a2a8bf принят,
1291ordinary/194no-default/original2fresh/CI48984271836 SUCCESS4/4;
[receipt](reports/2026-12-13-character-export.json). Root следующий B2B2C normal-client CPU bridge.
CONTENT-016 и GPU-017 выданы от `dfa40aa8`. CI публикации прошёл 4/4 проверок PR
(48995255165) и 3/3 проверок Rust при push (48995250765). Проверены 533 случая разграничения прав.
Первичное ревью выявило P2 по `m_MipsStripped` в PR33. Исправление принято в INT016.
Первоначальный объём CPU-этапа описан в [локальном плане B2B2C](../../agents/agent-1/outputs/B2B2C-client-cpu-plan.md).

Предыдущая точка: INT014 source dc38f612/tree d8c55d92,
candidate b5ad4a26 tree-equal; C014/PR29 и G015/PR28 приняты.1242ordinary/
1104unique/138reused/48ignored/fmt/Clippy/release/rootHW/8affected+legacy и
independent root/SW PNG+guards PASS; exact sourceCI48954490259 SUCCESS4/4.
[Receipt INT14](reports/2026-12-12-integration-14.json). Тогда C015/G016 переданы
после345policy/exact assignmentCI48960339187 SUCCESS4/4; теперь приняты через INT015.
Предыдущая B2B2A source937f0bdd/treec5c0cef4,
41new/1230ordinary/190no-default/fmt/Clippy/release PASS; exactCI48940403209 SUCCESS.
Neutral position cache/model/codec доступны default-features=false; existing
schemas/versions/dependencies прежние. Exporter позднее закрыт B2B2B; client/native bridge далее.
C014/PR29 и G015/PR28 позднее приняты через INT014 выше; старые IDs не повторять.
Предыдущий INT013 source761f8ecd/tree6f718862 equals
tested candidate1a0c8d5b; C013/PR27 и G014/PR26 приняты,1189ordinary/fmt/Clippy/
release/original/rootHW/7affected+1legacy/independent audits PASS;
exactCI48919323608 SUCCESS. Следующие C014 source-only HumanClothes witness и
G015 additive material+character composition; root cache/native/client отдельно.
Assignment/policycf3ce660 CI48924466957(push)/48924472709(PR) SUCCESS,
257local cases PASS. C014/G015 уже переданы существующим чатам №2/№3; не дублировать.
Предыдущий B2B1 sourcef98ee465/treea0efa3f1,
1122ordinary/149no-default/fmt/Clippy/release/fresh pair repeat PASS,
exactCI48897967539 SUCCESS. Paired source admission готов, native/cache/client
bridge впереди. На момент B2B1 C013/G014 были готовы; затем приняты через INT013.
Предыдущий INT012 sourcec0b41d5d/treebb77cd06,
1122ordinary/1001unique/121reused/fmt/Clippy/release/original/HW/readback PASS,
exactCI48836004374 SUCCESS. CONTENT012/GPU013 приняты; следующие CONTENT013/GPU014.
Assignment/policy07c490d3 exactCI48874125210 SUCCESS,132local cases PASS.
Предыдущий CHAR-RIG001B2A (`109f2513`, treef3c5d746),
1058ordinary/946unique/112reused/10new/fmt/Clippy/release/117policy и exactCI48797127375 PASS.
Принятый INT011 (`e0c2abee`, treea4262aee):
CONTENT011/PR23 и GPU012/PR22 приняты;1048ordinary/936unique/112reused,
fmt/Clippy/release/original repeat/root hardware PASS в указанных границах.
Exact merged-source CI48760341732 SUCCESS; helper-only e0push docs-ignored.
Assignment/policy7d5a3c86 exactCI48773456516 SUCCESS,117local scope cases PASS.
CHAR-RIG001A/B1 приняты ранее; B2A native instance aggregate готов, geometry/
source admission/original frame/evaluator/draw остаются далее.
Published runtime terrain-grid-262d75e сохранён; dependency versions прежние.
Assets добавил native-engine только в dev-dependencies для source interoperability;
normal no-default dependency graph не включает engine/Unity decoder/lzma/glam.
Справочник для продолжения разработки;
точные разрешённые версии находятся в `Cargo.lock`, требования — в Cargo.toml.
Обновлять вместе с изменениями библиотек, форматов и окружения. Не обновлять
все зависимости при возобновлении работы без причины.

## Где находится проект

| Назначение | Путь |
| --- | --- |
| Активная рабочая копия | `D:\UnturnedRust\repo` |
| SDK, отчёты, исследовательские инструменты | `D:\UnturnedRust\session` |
| Изолированные runtime агентов №1/№2/№3 | `D:\UnturnedRust\agents\agent-N\` |
| Cargo registry/cache агента | `D:\UnturnedRust\agents\agent-N\cargo-home` |
| Сборки агента | `D:\UnturnedRust\agents\agent-N\target` |
| Временная распаковка/тесты агента | `D:\UnturnedRust\agents\agent-N\temp` |
| Изменяемый кэш и результаты агента | `D:\UnturnedRust\agents\agent-N\cache`, `outputs` |
| Проверенный локальный прототип | `D:\UnturnedRust\releases\pickup-b80bbd5` |
| Сцена Tutorial | `D:\UnturnedRust\cache\tutorial-surface-fixes-v1.native-scene.json` |
| Проверенные audio/surface companions запуска | `D:\UnturnedRust\cache\movement-contacts-d4dad7e` |
| Локальный кэш оригинального контента | `D:\UnturnedRust\cache` |
| Original Unturned, только чтение | `D:\SteamLibrary\steamapps\common\Unturned` |
| Зафиксированный U3 SDK | `D:\UnturnedRust\session\work\u3-sdk` |

Ветка разработки — `codex/native-foundation`, draft PR #1. Проверять remote
HEAD и чужие изменения, прежде чем продолжать. Не создавать проектную копию,
кэш или временные ассеты в `.codex` на C. Компилятор использует общую установку
Rust; перенос/удаление этой установки не является задачей проекта.

Точные worktree/ветки и зависимости поручений — [TASKS.md](TASKS.md).
### История связей заданий

CONTENT007 агента №2 принят через PR15 merge45d7b869; GPU008 агента №3 через
PR14 mergef26f0cdc. CONTENT008/PR17 и GPU009/PR16 уже приняты через INT008,
повторно их не запускать. CONTENT009/PR19 и GPU010/PR18 также приняты через
INT009; CONTENT010/PR21 и GPU011/PR20 приняты через INT010, CONTENT011/PR23 и
GPU012/PR22 — через INT011. CONTENT012 geometry и GPU013 same-compute-buffer→indexed graphics приняты.
CONTENT013 (authored appearance refs) и GPU014 (reusable native position draw)
приняты через INT013. Следующие CONTENT014/GPU015 имеют отдельные scopes;
CHARACTER_MATERIAL_DRAW_V1 добавляет explicit material profile, сохраняя legacyV1
mixed refusals/frozen evidence. Root GPU_SKIN_DRAW_V1 продолжает принятый
GPU_SKIN_POSITIONS_V1, не меняя compute math/fixtures/gates.
CONTENT-006/GPU-007 приняты; AUDIOC4 подключил runtime context,
cooked terrain/source filtering/phase/contact audio adapter к обычному запуску.
GPU-008 — source audit и minimal shared-input proposal; Cargo/CI/main/cache
остаются у ведущего. Проверки объединённого кода —
[receipt INT-006/C1](reports/2026-12-10-integration-6-authored-surfaces.json).

AUDIO-001B1: native PCM bank format1 без новых dependencies/lock changes.
Клиент читает толькоNATPCM01; original decoder остаётся import-bundles. Shared
cache прошёл94no-default lib tests. Количество512clips при прежних32MiB основано
на полном movement closure366clips/28994260f32bytes. Native callback32voices/
SPSC128 прежний. Source1439491 CI48525530146 Windows/Linux-Vulkan/MSRV1.88 PASS.
Source mapping/attached3D границы — AUDIO; receipt original-audio-bank.

## Зависимости текущей работы и восстановление контекста

Сверять этот раздел с TASKS/PROGRESS и реальным Git HEAD перед продолжением.
Если факт неясен, читать указанный контракт/реализацию, не заполнять пропуск
догадкой. Проверка документации не заменяет проверку кода; найденный drift
исправлять в том же checkpoint. Рабочие кэши и outputs остаются на D. Исходные папки рабочего стола читаются на месте.

| Работа | Что уже принято | Что ещё необходимо | Где восстановить точные детали |
| --- | --- | --- | --- |
| Персонаж и камера | Локальные player и ui, поколение 504f4a64, девять циклов, семь жестов, две камеры, руки, выбор лица, наклоны, наведение и вход по F | Взяты отдельные клипы №2, в том числе Pickup и данные CONTENT-048. Остальные действия и переходы проверять по мере подключения | [Передача](reports/2026-12-17-lead-handoff-after-ladders.md), [набор анимаций](contracts/ANIMATION_SET_V1.md) |
| Original audio bank/playback | B1 366clips/29definitions/24surfaces; C4 ordinary contacts→source selection→native output, Desktop promoted | Moving attached3D/Unity DSP, remote/swim/vehicle и полный audio parity | AUDIO; client/audio/{route,selection,contacts}.rs; audio-contacts receipt |
| Sound ground probe | B2A/B policies insideBVH; C4 source-filtered adapter и PRE/POST route | Nativef64 centre/sourcef32 addition, finite terrain/PhysX boundary; gameplay traces остальных original surfaces | AUDIO; COLLISION_SURFACES; motion_audio/ground.rs; client/audio/contacts.rs |
| Physical surface import | CONTENT006/007; C4 strict6 GUID compiler, verified DAT/graph/identities,49effective records/29included/20excluded | Новые профили и mutable runtime states требуют verified inputs; не угадывать repairs/activation/external parents | cache/surfaces/runtime.rs; audio_inventory/surface_map/runtime{,/compiler}.rs; audio-contacts receipt |
| Runtime surface cache | C1 exactscene/C2 4tiles/C4 collision+witness hashes; immutable settled-static-intact, dense lookup; normal client consumer | General runtime state evaluator/region activation/mutations/editor/holiday context | Владелец — ведущий; COLLISION_SURFACES; cache/surfaces/runtime.rs; client/audio/contacts.rs |
| Material renderer | GPU007 PR13 exactdaa313cb; GPU008 PR14 exact773d53a1 принят: matching Unity2022.3.62f3 includes/source hashes + minimal DTO proposal | Installed program/pass/platform manifest, effective defaults/color/sampling, runtime lighting/golden; root contract иGPU005 production parity | MATERIAL_CONTRACT; agents/agent-3/GPU-008.md иgpu008/; renderer/{materials,lighting}.rs; cache/materials/resources.rs |
| Source query phase | C3 helper; C4 game-loop wiring, real loading check, signed pre-contact Move velocity, ladder Tile | Fixed60 vs frame Update/Time.time; role/mode/remote и численная Unity CCT parity | engine/motion_audio/phase.rs; engine/player.rs; client/main.rs; AUDIO; audio-contacts receipt |
| Character import | C009..C015 приняты. C016 прочитал исходную текстуру лица 0 (16×16 RGBA32, пять mip-уровней) и проверил байты mip0. | Для Emission сохраняется MissingContainer, полнота набора ресурсов не подтверждена. Внешний вид в игре требует отдельной проверки. | contracts/FACE0_TEXTURE0_SOURCE_V1.md; reports/2026-12-13-integration-16.json |
| Native rig math/source | CHAR-RIG001A/B1 kernel/source descriptor; B2A native instance; B2B1 same-live C010/C012 pair и B2B2B binary source producer приняты, authored N2/N4 сохранены | B2B2C и B2B2D приняты; renderer frame/default-vs-bind/clip evaluator/normal-tangent separate. Production engine/decoder edges не добавлены | rig_source.rs; engine/rig; contracts/SOURCE_RIG_V1.md; contracts/RIG_INSTANCE_V1.md; reports/2026-12-13-character-export.json |
| Position-only character cache | B2B2A codec + B2B2B same-live exporter/atomic create-new приняты;37304B/SHAaac272d1, source4/C010C012 unchanged; normal no-default graph unchanged | CPU-диагностика и статический кадр приняты. Cache integrity не source/frame/appearance authority | contracts/POSITION_ONLY_CHARACTER_CACHE_V1.md; contracts/LIVE_POSITION_CACHE_EXPORT_V1.md; reports/2026-12-13-character-export.json |
| BRDF/skin GPU calibration | G010..G015 calibration/native draw/composition и G016 successful-allocation bytes приняты; material/character категории раздельны,0new G016 captures | Original frame/pose/source-native bridge/variants/lighting/normals; physical VRAM/FPS/driverfault proof отсутствует | contracts/CHARACTER_MATERIAL_DRAW_V1.md; contracts/MATERIAL_ALLOCATION_BYTES_V1.md; reports/2026-12-13-integration-15.json |
| Native scalar curve | G017 принят через PR32 (`8ec15580`). Проверены скалярная интерполяция, ограничение памяти и двоичный поиск. | Привязка исходных кривых Unity к нативной семантике остаётся отдельной задачей. | contracts/NATIVE_SCALAR_HERMITE_V1.md; reports/2026-12-13-integration-16.json |
| Terrain grid/visual fidelity | Source4m/65² height samples и native diagonal; canonical cache/preview/engine grid fix TERRAIN-QA001A | Cross-crate/original proof PASS:846ordinary,4225heights/1028edges/24576vertices; source262d75e exactCI4/4, release/startup/frozen/entry PASS. Custom shader filter/variant/golden и Unity interpolation ещё не подтверждены | TERRAIN.md; cache.rs Terrain; preview.rs; original_terrain_grid.rs; reports/2026-12-11-landscape-source.md; reports/2026-12-11-terrain-grid.json |

C2 terrain companion: `native-terrain-surfaces` schema1, exact SceneBinding,
normal-runtime/no-holiday context, immutable validated palette/cells/dependencies.
Runtime lookup отражает Z один раз; без I/O/locks/allocations, Unity decoder или
движка. Producer переиспользует C006 redirect parser/resolver через внутренний
API (расширена только видимость, bodies прежние). Shared effective.rs закреплён
за ведущим в scope guard; принятый CONTENT007 находится в surface_witness.
Original output: Agent1 outputs/audio-b2c2-terrain-v1.native-terrain.json,
528764 bytes, SHA64522416. Fields source splat256² не являются heightfield mesh;
`ContactWorld` подключён как gameplay consumer в C4. Новых crates/lock changes нет.

INT-005 merge729ada70/tree7ae1d09f: worker exactCI4/4 и независимое review PASS.
Итоговый sourceefd1f70/treec9486144:572ordinary/100no-default/fmt/Clippy/release/
10GPUfunctions+3children/source audit/frozenTutorial/35scope PASS;
CI48534446768 Windows/Linux-Vulkan/MSRV1.88 SUCCESS. Новых dependencies нет.
Не путать source-unredirected
terrain с effective holiday/editor context и source material с visual texture.
Когда появляется новый общий контракт, здесь фиксировать владельца, входы,
выходы, сохранённый результат и потребителей; не копировать типы между модулями.

CONTENT-004 использует уже закреплённый unity-rs-core0.6.3 audio decoder;
новых Cargo packages/lock изменений нет. FSB5 Vorbis setup-header constants
из fsbex0.3.0 используются по MIT option; точная notice copy сохранена в
[docs/licenses](licenses/UNITY-RS-CORE-0.6.3-FSB-VORBIS-NOTICE.md), не заменяет
исходные SDK LICENSE/THIRDPARTYNOTICES. В importer graph уже присутствуют
lewton0.10.2(MIT OR Apache-2.0), ruopus0.1.2(MIT), symphonia0.6.1(MPL-2.0).
Отдельный asset importer использует их native Rust decoding; клиент без
import-bundles не включает декодер Unity formats. При распространении импортера
сохранять относящиеся dependency notices/source obligations. PCM/original
payload не коммитятся. Метаданные load_type не означают runtime streaming.

## Связи модулей

```mermaid
graph TD
  launcher[native-launcher] -->|отдельный процесс| client[native-client]
  client --> engine[native-engine: симуляция и коллизии]
  client --> cache[native-assets без default features: нативный кэш]
  importer[native-assets CLI: import-bundles] --> dat[native-dat]
  importer --> unity[unity-rs-core + lzma-rust2: чтение форматов]
  importer -->|локальный кэш| cache
  cache --> dat
```

Engine не зависит от окна, Vulkan или читателя Unity. Client собирается с
`native-assets default-features=false`: импорт выполняется заранее, игровой
запуск читает собственный кэш. В workspace-сборке Cargo может объединять
features для сборки импортера; это не загрузка Unity/CLR клиентом.
Launcher передаёт аргументы напрямую отдельному процессу, без командной оболочки.
Режимы персонажа не добавляют библиотек: `engine::stance` задаёт параметры,
`Player` принимает запрос на границе тика после ladder-phase; `stance_controls`
держит локальные переключатели, `camera` — только визуальную высоту и её
ограничение геометрией. Native scene schema 2 и импорт остаются совместимыми.
Профилирование `--gpu-timing` использует только существующий ash/Vulkan:
две timestamp query при поддержке очередью, без новых библиотек. Подробный
scope и отличие diagnostic acquire wait описаны в PERFORMANCE.
Графический редактор ещё не реализован; он должен использовать те же контракты
кэша, реестра, сцены и коллизий, а не дублировать их.

## Библиотеки

История изменений с 10 декабря. DATA-001A, CONTENT-002
и GPU-002 новых библиотек не добавили; DATA-001B также использует существующие
serde/serde_json/std без bundle/glam/GPU зависимостей. До AUDIO-001A lock прежний;
в AUDIO-001A добавлены CPAL/rtrb и необходимые transitive audio/platform packages.
CONTENT-003/GPU-003 также не добавили библиотек: authored channels используют
Arc/std, backend — существующий ash. Mesh preflight pinned к проверенному layout
Unity2022.3.62f3/platform19; неизвестные layouts требуют отдельного аудита.
SHA-256 Cargo.lock в `9702059` равен `e28f30bcb0dabe63d58abdbd759e8830be6f73629c22a94fe7e10fec1653542f`. Прежняя сумма на 10 декабря начиналась с 4c13ffbd.
SPDX-выражение лицензии конкретного пакета
проверять по его Cargo metadata/исходникам перед поставкой сборки.

| Библиотека | Версия в lock | Для чего |
| --- | --- | --- |
| rayon | 1.12.0 | Ограниченный пул настоящих рабочих потоков |
| ash | 0.38.0+1.3.281 | Вызовы Vulkan собственного рендерера |
| ash-window | 0.13.0 | Vulkan surface для нативного окна |
| winit | 0.30.13 | Окно, ввод, события ОС |
| raw-window-handle | 0.6.2 | Передача оконных дескрипторов |
| glam | 0.30.10 | Векторы/матрицы камеры и преобразования импорта |
| engine rig math | существующий glam0.30.10 + Rayon | Native pose/bind palette/position-only SoA; новых versions нет, Cargo.lock только связывает engine→glam. NATIVE_RIG_V1 и rig-layout receipt фиксируют row-major bridge exact source |
| naga | 27.0.3 | Сборка своих WGSL-шейдеров в SPIR-V, build dependency |
| cpal | **=0.18.2**, Apache-2.0 | Нативное WASAPI/ALSA output; opt-in diagnostics/game --audio-bank, headless без устройства |
| rtrb | **=0.4.0**, MIT OR Apache-2.0 | Bounded SPSC128 commands между управляющим и audio callback потоком |
| png | 0.18.1 | Сохранение Vulkan readback и проверка изображения |
| clap | 4.6.10 | CLI клиента, лаунчера, импортера |
| serde / serde_json | 1.0.229 / 1.0.157 | Версионированные данные, кэш и отчёты |
| sha2 | 0.10.9 | SHA-256 точных прочитанных источников |
| tempfile | 3.27.0 | Отдельные тесты, атомарная публикация, временный spool |
| unity-rs-core | **=0.6.3**, MIT | UnityFS/serialized objects, mesh/material/texture readers |
| lzma-rust2 | **=0.22.0**, Apache-2.0 | Потоковая распаковка большого LZMA-блока на D |
| zip (транзитивная) | **9.2.2** | Зависимость unity-rs-core; 9.9.0 требует Rust 1.89 |
| zstd-sys (транзитивная) | 2.2.0+zstd.1.6.0 | C-кодек, собирается инструментами C/C++ |

Проект — Rust edition 2024, заявленный MSRV 1.88. Зависимости импортера
закреплены явно; `zip 9.2.2` закреплён lock для сохранения MSRV. Сверка
объявленных rust-version не заменяет сборку на Rust 1.88.
Не называть весь граф зависимостей чистым Rust: есть транзитивный C-кодек.
Unity Editor, Unity runtime, C# и CLR для запуска клиента не используются.
Рендерер собственный, на `ash`; Bevy и готовый игровой движок отсутствуют.

ПланCPU-профилирования10декабря: собственных tracing spans/subscriber и
Tracy пока нет; tracing0.1.44 присутствует транзитивно через winit. Для
следующего opt-in подэтапа проверены опубликованные metadata tracing-tracy0.12.0,
tracy-client0.19.0 иtracy-client-sys0.30.0 (заявленныйMSRV1.70). Они не
установлены, не собирались и не включены в runtime. До принятия проверить
лицензии, native build requirements, protocol compatibility иactualMSRV/CI;
metadata не заменяет compile. [Rayon API](https://docs.rs/rayon/1.12.0/rayon/iter/struct.MinLen.html),
[Tracy candidate](https://docs.rs/crate/tracing-tracy/0.12.0). Layout/chunk/pool
контракты и порядок внедрения зафиксированы в ARCHITECTURE/BACKLOG.

Лицензии двух новых библиотек импортера сохраняются в `docs/licenses/`.
Оригинальные LICENSE.txt и THIRDPARTYNOTICES.txt SDK сохраняются побайтно.
Этот справочник не является полным пакетом уведомлений для публичного релиза.

## Внешние данные и версии

U3 SDK: `c8f74c43e229e0510f246b17c0650c050ae0d203`.
Образец исходников — ссылка в [PROVENANCE.md](PROVENANCE.md).
UnityFS оригинального core сообщает Unity `2022.3.62f3`; это версия формата
движка, а не подтверждённая версия игры Unturned. Игровая версия и совпадение
всего контента с SDK ещё не подтверждены.

Оригинальные ресурсы, распакованный core, PNG и нативный кэш остаются локально
на D и не коммитятся. Права не выводятся из наличия файла или лицензии SDK.
Кэш хранит SHA-256 и относительные пути использованных источников, GUID и
исходные instance IDs. Хеш core сравнивается до и после импорта.

Первый preview: Tutorial, участок 256×256м, 65×65 высот. Native frame:
SDK `[x,y,z]` → `[x,y,-z]`, строки высот и winding меняются один раз.
New-player spawn использует `Provider.loadPlayerSpawn`: точка +0.5м по Y;
это не общий offset для всех телепортаций/сохранений.
Schema кэша 2 содержит Ladder trigger volumes и stable instance refs. Старый
schema1 требует повторного импорта. В историческом выпуске 16 декабря команда рабочего стола вызывала
`D:\UnturnedRust\releases\ladder-9702059\play.cmd` с `--uncapped`, `--character-live`,
видом с правого плеча и проверкой хешей `player\preview.json` и `ui\player.json`. Нужны
`D:\UnturnedRust\cache\tutorial-surface-fixes-v1.native-scene.json`, банк звуков
и три файла поверхностей collision/effective/terrain из `cache\movement-contacts-d4dad7e`.
Предыдущие выпуски `ladder-9de4cb7`, `skin-43e748e` и более ранний `third-455fc158` сохранены отдельно. Исходные проверки
[рельефа](reports/2026-12-11-terrain-grid.json) и [звука](reports/2026-12-11-audio-contacts.json)
относятся к этим зависимостям. Прежняя проверка в [INT036](reports/2026-12-16-integration-36.json), первый выпуск лестниц в [отчёте](reports/2026-12-16-ladder-interaction.json), запуск с `--outline-quality ultra` в [INT044](reports/2026-12-16-integration-44.json).

`cache::materials::scene::MaterialScene` — отдельный material companion format1,
не schema3 сцены. API: new(SceneInput), from_json, to_canonical_json; работает
без import-bundles. Legacy schema2 определяется inspect_format и требует reimport
для authored shading. Наличие контракта не означает переход опубликованного
рендерера на новые материалы. Границы подтверждённого освещения см. в таблице выше.

## Сборка на этом ПК

Пример для ведущего. Выбирать связанные проверки по затронутой системе.
№2 и №3 работают из своих деревьев со своим номером агента.

```powershell
.\tools\dev.ps1 -Agent 1 -EnvironmentProbe
.\tools\dev.ps1 -Agent 1 -CargoArgs @('build','--release','--locked','-p','native-client','--bin','native-client')
.\tools\dev.ps1 -Agent 1 -CargoArgs @('test','--locked','-p','native-client','--bin','native-client','--','interaction::')
.\tools\dev.ps1 -Agent 1 -CargoArgs @('clippy','--locked','-p','native-client','--bin','native-client','--tests','--','-D','warnings')
```

Для `-p` и аргументов после `--` использовать именно массив `-CargoArgs`:
PowerShell может воспринять их как параметры самой обёртки.
Обёртка задаёт CARGO_HOME, CARGO_TARGET_DIR, TEMP и TMP на пути D из таблицы.
GPU-проверки запускать через её `-Gpu`, который берёт общий exclusive lock
`D:\UnturnedRust\coordination\gpu.lock`. Старые `D:\UnturnedRust\build.ps1`,
`repo\target` и общий cargo-home сохранены для ведущего; №2/№3 их не используют.
Не менять глобальные переменные HOME/CODEX_HOME.

Windows: Rust MSVC и Visual Studio C++ Build Tools, Vulkan driver. Для GPU-тестов
нужен Khronos validation layer; его проверенная локальная копия:
`D:\UnturnedRust\session\work\validation\nightly-16a0af0`.
Linux служит CI: window-system dev headers, Mesa Vulkan, validation и Xvfb
перечислены в `.github/workflows/ci.yml`. Готовый Linux-релиз пока не заявлен.

## Перед продолжением

1. Прочитать AGENTS, CONTRIBUTING, ARCHITECTURE, PROGRESS и относящийся этап.
2. Проверить Git status, remote HEAD, draft PR и CI конкретного коммита.
3. Сверить Cargo.lock и версии кэша; сохранить чужие изменения.
4. После этапа записать результат, проверки/ограничения и следующий шаг в PROGRESS.
5. Не считать импорт/кадр доказательством полного игрового поведения или 60 FPS
   на старом GPU. Производительность и визуальное совпадение проверяются отдельно.
