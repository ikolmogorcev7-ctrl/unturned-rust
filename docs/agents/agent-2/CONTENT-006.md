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
TagCatalog, collider query facts, raw redirects у восьми definitions и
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

Initial11 bundle/surfaces synthetics PASS. Это7 новых query/tag tests и4 прежних
material/range tests; они не заменяют финальную проверку замороженного кода.
Full checks, original Tutorial, repeatability и fresh legacy result пока pending;
итог будет записан в STATUS/metadata receipt после запуска.

Raw resources/SDK payload не включены в Git. Steam только read-only. Source
fingerprints повторно проверяются перед публикацией, output create-new/atomic.
Client/engine/audio/cache/Cargo/CI не менялись. Следующий шаг после приёмки —
adapter ведущего: placement remap, scene companion, source query/runtime state
и выбор звука; текущий source report этого не подменяет.
