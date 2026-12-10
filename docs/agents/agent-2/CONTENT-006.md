# CONTENT-006: исходные свойства коллайдеров и действующий материал земли

Task: CONTENT-006. Агент №2, 10 декабря 2026.
Назначенная база после разрешённого ff-only:
`663a5b63420af5a1a17a901fbafb57d6e8ef81acbeb18dbc759741b696e60f44`.
SDK: `c8f74c43e229e0510f246b17c0650c050ae0d203`.
Точные источники, hashes и оговорки — [CONTENT-006-SDK.md](CONTENT-006-SDK.md).

## Что добавлено

У каждого принятого solid BoxCollider/MeshCollider сохранены исходный owner
GameObject, raw layer/tag/trigger/enabled и необходимые activity facts.
Существующие source collider/PhysicMaterial identities и prefab-local
box ordinals / half-open triangle ranges остаются на прежних местах.
Прежний трёхполейный `ColliderSurface` сохранён для существующих callers.
Новые `ImportedPrefab.collider_queries: Vec<ColliderQueryRecord>` содержат
source collider identity, тот же range и query facts. `validate_query_links`
проверяет точное соответствие количества, порядка, identities и ranges.
Данные не меняют включение коллайдера в legacy geometry и не фильтруют её
под звуковой запрос. Class64/65 остаются различимы.

Owner берётся из `Collider.m_GameObject`, а не renderer, текущего обхода или
предполагаемого родителя. Отдельно проверяется совпадение со traversed owner.
Подтверждённый owner имеет class1, logical file/pathID, object size/SHA-256;
контейнерный hash отчёта задаёт область этих identities. Raw PPtr остаётся
доступным; null/missing/malformed/unresolved/wrong-class различаются.

Raw layer/tag integer spelling сохраняется без потери signed/unsigned width;
layer принимает только0..31, tag — ushort. Boolean поля требуют настоящего
boolean, integer1 не становится молча enabled=true. Missing и malformed не
получают default. Для неверного non-scalar поля сохранён kind и ссылка на
исходный object hash, содержимое не обрезается до выдуманного scalar.

## Иерархия активности и теги

Цепочка `owner_to_root` идёт от владельца к выбранному prefab root через
Transform.m_Father. Каждая ступень подтверждает оба направления
GameObject.m_Component ↔ Transform.m_GameObject. Parent Transform должен
совпадать с Transform, прикреплённым к указанному parent GameObject.
Duplicate components, внешние/неразрешимые links, cycles и depth limit видимы.
`authored_active_in_prefab` вычисляется только на полной подтверждённой цепочке
с доступными activeSelf всех узлов. Это activity внутри выбранного prefab;
outside-root runtime ancestors этим результатом не описываются.

`inclusion_context` отдельно сообщает о legacy intact-rubble policy. SDK может
переключить Alive/Dead, исправить tag/layer и поменять root activity после
загрузки. Поэтому authored=false при принятой геометрии не является ошибкой
метаданных. Runtime effective flags этим этапом не объявляются.

Installed TagManager читается только на audited Unity2022.3.62f3/format22/
little-endian player layout. В отчёте — версия, target, class78 identity,
object hash/size, полный custom tag/layer catalog; fingerprint файла находится
в sources. SDK TagManager version2/hash и независимый numeric mapping source
документированы отдельно. Built-ins0/1/2/3/5/6/7, reserved4 остаётся unknown;
custom ID=20000+index. Ground20012 и Ladder20017 подтверждены.
Tag ID и resolved name — разные поля. Без проверенного catalog имя unavailable;
unknown ID не превращается в Untagged.

`block_collision_layer_member` — только членство исходного слоя в подтверждённой
SDK mask0x1c39c000. Это не готовый ground hit. QueryTriggerInteraction.Ignore,
Ground routing и Rigidbody caveats описаны в SDK note. В частности,
RaycastHit.transform может принадлежать attached Rigidbody, а не owner collider;
по одному raw owner tag нельзя объявить окончательный runtime route.

## Ландшафт и явный контекст

Старый `TerrainSurfaces` сохраняет unredirected смысл. Отдельный
`TerrainEffective::new(..., redirects, context)` принимает явные исходные
данные, holiday/editor inputs и provenance. Он не читает календарь или диск.
`sample`/`sample_cell` возвращают source + effective result;
`resolve_layer(tile,layer)` разрешает слот независимо от весов.

Сохраняются authored/initial/effective GUID, slot origin, причина и максимум
один redirect step, raw/normalized physical name и definition provenance.
Constructor default для omitted slot0 отличается от authored null и invalid
остальных слотов. Constructor slots не проходят read-loop redirects.
Holiday branch подавляет editor; оба выполняют максимум один hop. Цикл A→B→A
не обходится рекурсивно. Подтверждённый editor Asset сохраняет новый GUID даже
при отсутствии его физических данных; подтверждённый SDK null/wrong-type
outcome сохраняет original. Unknown inputs дают явный diagnostic.

Definition reader поддерживает scalar GUID и dictionary.GUID по AssetReference
SDK, различая absence/Flag/null/zero/malformed. Подтверждённый subset GUID —
32hex и36hex с дефисами; остальные spellings явно unsupported/malformed.
Comma-containing Physical_Material / Enum.TryParse forms остаются явным
unsupported, с raw value и точной причиной. Они не становятся custom name.
Подробные API и правила: [CONTENT-006-TERRAIN.md](CONTENT-006-TERRAIN.md).

## Callable import и отчёт

Старые `import_tutorial_surfaces` / `write_tutorial_surface_report` продолжают
возвращать source terrain. Новые `*_with_context` требуют явного сценария;
file harness поддерживает подтверждаемый normal runtime/no-holiday/no-editor.
Другой context отвергается до I/O с точным сообщением. Pure TerrainEffective
поддерживает остальные явные contexts с полным caller-supplied catalog;
автоматический seasonal/editor target closure файловым helper не загружается.
Omitted slot0 запрашивает constructor Green в normal registry отдельно.

Metadata report schema2 не является persisted cache schema. Он добавляет
TagCatalog, отдельные collider_queries рядом с прежними collider_surfaces,
raw redirects у восьми definitions и
`effective_terrain`: context плюс32 slot records (4tiles×8layers). Каждая
существующая terrain point selection ссылается на них через tile/selected_layer;
4225 point payload не дублируется. Standalone CLI не добавлена.

```powershell
$env:UNTURNED_ORIGINAL_ROOT = 'D:\SteamLibrary\steamapps\common\Unturned'
$env:UNTURNED_QUERY_SURFACE_REPORT_NAME = 'content-006-surfaces-review.json'
.\tools\dev.ps1 -Agent 2 -CargoArgs @(
  'test','-p','native-assets','--test','tutorial_query_surfaces','--locked','--',
  '--ignored','--test-threads=1'
)
```

Для fresh legacy comparison также задать `UNTURNED_CHECK_LEGACY_IMPORT=1`.
Harness создаёт отдельный `content-006-tutorial.native-scene.json` в Agent2 cache;
существующие результаты не перезаписываются. Проверяемый старый cache SHA-256:
`a7232e7e0946bf18a8ce8fcb681b855520acf2c176d0ec23c94a4b4a1074c771`.

## Ограничения ресурсов и проверки

Сохраняются прежние bounded bundle/geometry/source readers. Source object≤64KiB,
TypeTree depth16/4096values/256array/1024string/256KiB materialized. Новый owner
graph≤64ancestors,≤256components per node,≤32768work units per prefab. Это
консервативные work units, не точное число физических чтений. Metadata≤16384
records/8MiB до retention; serde counting writer учитывает query graph без JSON
DOM. Terrain input caps64tiles/4096materials/32MiB borrowed splats; redirects и
editor outcomes≤4096each, строки≤1024bytes, hop count≤1. Все counts проверяются
до индексов/обхода/размножения. 8MiB report budget ограничивает serialized work
и publication, не RSS всего процесса.

Финальная проверка Rust freeze
`e85eafb5c9d0fb3c6efe520bb52c79827679d45aa12770ef10e08aed40d9558b`:
fmt/Clippy PASS, workspace593PASS/18ignored/0failures. Добавлен21 unit test:
raw flags/owner refs/class, mask/tag mapping, hierarchy/cycles/budgets, companion
compatibility/links, explicit terrain contexts/defaults/redirects/provenance,
normalization и file context/redirect parser. Original harness — отдельный
ignored test, запускаемый только с явной установкой.

## Результат оригинального Tutorial

Final original v3/v4 PASS:28source files,6prefabs/47placements,7source colliders
и7query companions,8terrain definitions,4tiles/32resolved effective slots,
4225terrain points,0blockers. Все owner links и activity chains подтверждены;
enabled=true, trigger=false, authored activity=true у всех семи records.

| Source prefab / kind | Raw layer | Raw tag ID / name | BLOCK mask member |
| --- | --- | --- | --- |
| Poster_0 / Box65 | 16 | 20007 / Medium | true |
| Tutorial_0 / Mesh64 | 15 | 20006 / Large | true |
| Table_Wood_0 / Mesh64 | 16 | 20007 / Medium | true |
| Ladder_Wood_0 / Mesh64 | 16 | 20007 / Medium | true |
| Camera_0 / Box65 | 17 | 20008 / Small | false |
| Tank_Fuel_0 / Mesh64 | 15 | 20006 / Large | true |
| Tank_Fuel_0 / Box65 | 21 | 20013 / Clip | true |

Camera сохранена в прежней collision geometry. Её отсутствие в source BLOCK
mask не является основанием удалить коллизию движения. Terrain source points
и physical names прежние:1756Foliage/2469Gravel, selected layers2/3/5:
1756/28/2441. Два отчёта после companion correction побайтно совпали:
3 579 508bytes, SHA-256
`b87e7d04ad97f4355edcd74b2c0830353b6156ced3daee364ce7560e42ad8153`.
Имена локальных outputs: `content-006-surfaces-v3.json` и `v4`.

В v3 выполнен новый legacy import:38 789 304bytes, точный принятый SHA-256
`a7232e7e0946bf18a8ce8fcb681b855520acf2c176d0ec23c94a4b4a1074c771`.
Файл: `D:\UnturnedRust\agents\agent-2\cache\content-006-tutorial-v2.native-scene.json`.
C005 collider identities/materials/ranges, sources/container, instances, tiles
и source terrain points независимо сравнены и не изменились.

Release workspace PASS; assets lib без default features —111PASS/0failures.
Все локальные проверки завершены на замороженном Rust коде. Полный source
inventory и проверки — [CONTENT-006.json](CONTENT-006.json) / [STATUS.md](STATUS.md).
Code-head CI: [48547161573](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48547161573),
4/4SUCCESS: ownership/Windows/Ubuntu-Vulkan/MSRV1.88. Новый draft
[PR №12](https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/12) содержит
точный итоговый head и результат CI после final notes commit.

Raw resources/SDK payload не включены в Git. Steam только read-only. Source
fingerprints повторно проверяются перед публикацией, output create-new/atomic.
Client/engine/audio/cache/Cargo/CI не менялись. Следующий шаг после приёмки —
adapter ведущего: placement remap, scene companion, source query/runtime state
и выбор звука; текущий source report этого не подменяет.
