# CONTENT-005: исходные физические поверхности Tutorial

Task: CONTENT-005. Агент №2, 10 декабря 2026.
База: `9a5df976b537f85134ccd24a8a04381cdac7034b3989902367ba1b1a18fed46a`.
SDK revision: `c8f74c43e229e0510f246b17c0650c050ae0d203`.
Точные исходники, строки и hashes — в [CONTENT-005-SDK.md](CONTENT-005-SDK.md).
Итоговый head и результаты проверок — в [STATUS.md](STATUS.md).

## Что передаётся

Добавлен callable import intermediate для физических поверхностей существующего
Tutorial slice. Он связывает принятые solid BoxCollider/MeshCollider с их
`Collider.m_Material`, а исходные splat-слои terrain — с
`LandscapeMaterialAsset.Physics_Material`. Визуальный material, цвет и текстура
не определяют физическую поверхность. Звук, runtime contacts и новый cache
этим этапом не подключаются.

Основные API:

- `surface_import::import_tutorial_surfaces(installation, scratch, source_version)`
  возвращает `TutorialSurfaceImport` — metadata-only report schema 1.
- `surface_import::write_tutorial_surface_report(installation, scratch, output, source_version)`
  дополнительно публикует новый JSON вне installation, без перезаписи.
- `TerrainSurfaces::new(&[TileDefinition], &[SplatmapTile], &[ResolvedDefinition])`
  создаёт небольшие индексы, заимствуя исходные массивы; `sample([world_x,world_z])`,
  `sample_cell(tile,[x,z])` и `tile_summaries()` доступны отдельно от file I/O.
- `bundle::surfaces::validate_ranges` проверяет покрытие существующих collision
  arrays без дубликатов, пропусков, пересечений и изменения их порядка.

Standalone CLI не добавлена. Опциональный source harness:

```powershell
$env:UNTURNED_ORIGINAL_ROOT = 'D:\SteamLibrary\steamapps\common\Unturned'
$env:UNTURNED_SURFACE_REPORT_NAME = 'content-005-surfaces-review.json'
.\tools\dev.ps1 -Agent 2 -CargoArgs @(
    'test','-p','native-assets','--test','tutorial_surfaces','--locked','--',
    '--ignored','--test-threads=1'
)
```

Запуск — из назначенного checkout; wrapper выбирает собственные temp/cache/outputs
агента №2 на D. Для legacy cache regression harness также принимает
`UNTURNED_CHECK_LEGACY_IMPORT=1`. Артефакты создаются с отдельными именами и без
перезаписи; существующий результат не является разрешением заменить его.

## Collider provenance и граница диапазонов

У source collider и разрешённого PhysicMaterial сохраняются logical serialized
file, decimal pathID, classID, object size и SHA-256 именно object bytes.
Top-level SHA-256 `core.masterbundle` задаёт контейнер для этих identities;
его hash не подменяет hashes отдельных объектов. Raw PPtr fileID/pathID остаётся
в отчёте. Null, missing field, malformed/unresolved reference, wrong class и
недоступное имя различаются; Unity default material по null не придумывается.
PhysicMaterial подтверждается class 134. External reference требует точного
логического пути либо единственного basename; неоднозначность отвергается.

`CollisionRange::Box { ordinal }` индексирует `ImportedPrefab.boxes`.
`Mesh { triangles: [begin,end] }` — полуоткрытый диапазон triangle ordinals в
`ImportedPrefab.triangles`, не vertex IDs. Пустой mesh range допустим и явен.
Эти ranges относятся к prefab-space после принятой иерархии/политики root scale,
до map placement и преобразования повёрнутых boxes в world triangles.
Они **не являются индексами runtime contacts или persisted SceneCache**.

Для будущего адаптера сохранены instance position/euler/source scale и
per-prefab `use_placement_scale`. Ведущий отвечает за перенос соответствия
через placement, native coordinate conversion и rotated-box triangulation.
Ladder query volumes учитываются отдельно от blocking colliders. Пропущенные
неподдержанные collider cases остаются в `import_diagnostics`; они не скрываются
за корректным покрытием только принятых arrays. Неконечные box centers/corners
и mesh positions отвергаются.

## Terrain: исходный слой, без runtime redirects

Сохраняются authored GUID slots, восемь raw u8 weights и координаты выбранной
ячейки. Layout: `weights[z*256+x][layer]`; SDK SplatmapCoord использует обратный
порядок полей: `x=cell Z`, `y=cell X`. Tile выбирается через f32
`floor(world/1024)`, local cell — через floor и clamp 0..255. Отрицательные
координаты не усекаются к нулю; точная граница 1024 принадлежит соседнему tile.
Сумма weights не нормализуется. Строгий `>` выбирает первый максимальный слой;
при восьми нулях выбирается layer 0. Второй доступный GUID вместо выбранного
не ищется.

В каждом результате указан context
`unredirected_source_layers_runtime_redirect_context_not_applied`.
Holiday/editor redirects и constructor Fallback_Green не применяются по догадке.
Отсутствующий authored slot, явно null GUID, missing LandscapeMaterialAsset,
missing/empty physical name и legacy null — отдельные состояния. Другие типы
registry assets не индексируются как LandscapeMaterialAsset.

Legacy enum names разбираются с учётом регистра; int32 значения преобразуются
по подтверждённому SDK mapping, включая default null для неизвестного numeric
значения. Иное авторское имя сохраняется дословно. Составные comma enum формы
пока получают `normalization_pending`. `source_physical_name` подтверждает
исходное разрешение, но не текущую эффективную поверхность игры после redirects.

## Ограничения и защита данных

| Участок | Текущая граница |
| --- | --- |
| Terrain | До 64 tiles и 4096 material definitions; до 8 GUID slots; ровно 256×256×8 bytes на splat; до 32 MiB заимствованных splat bytes; строки до 1024 bytes |
| Surface slice | До 4096 selected instances до retention, 128 prefab types, 8192 terrain sampling points и 4096 source provenance files |
| Collider metadata | Object ≤64 KiB; TypeTree depth 16, values 4096, array 256, string 1024 bytes, byte/typeless arrays 4096 bytes, materialized data 256 KiB |
| Prefab | До 16384 surface records и 8 MiB logical record data; collision limits 10000 boxes / 200000 triangles |
| Report | 8 MiB serialized/work budget: terrain проверяется до owned string clones, весь assembled report проверяется повторно, publication writer также ограничен |

8 MiB отчёта — граница сериализации/работы, **не точный RSS или allocator peak**.
Typed owned terrain records не создают общий JSON DOM. Большие source arrays
заимствуются при sampling; успешный sample не выделяет память. Существующие
BundleReader/registry/map input budgets продолжают действовать; CONTENT-005
их не заменяет общей оценкой памяти отчёта.

Sources читаются только из выбранной установки. Source/scratch/output guards
отвергают traversal/reparse links, scratch/output внутри установки и перезапись.
Перед публикацией каждый включённый source повторно сверяется по размеру и
SHA-256; source version — метка вызывающего, а не доказательство версии/прав.
Raw assets, SDK payload, geometry и реальные private reports в Git не добавляются.
Report сохраняет `rights_status=not_assessed-local-audit-only`.

## Результат проверки оригинального Tutorial

Opt-in original harness PASS: 28 source files с hashes, 8 LandscapeMaterial
definitions, 6 prefab types, 47 placements, 7 принятых source colliders
(3 BoxCollider и 4 MeshCollider) и 4225 terrain sampling points. Все семь
collider references разрешены в PhysicMaterial class 134; missing/unresolved
references и source blockers в проверенном срезе отсутствуют. Все terrain
points имеют статус `source_physical_name`. Это проверка preview slice,
не всей карты или всех возможных ресурсов.

| Исходный prefab | Диапазон в prefab | Физический материал |
| --- | --- | --- |
| Poster_0 | Box ordinal 0 | Cloth_Dynamic |
| Tutorial_0 | Mesh triangles [0,596) | Tile_Static |
| Table_Wood_0 | Mesh triangles [0,52) | Wood_Static |
| Ladder_Wood_0 | Mesh triangles [0,24) | Wood_Static |
| Camera_0 | Box ordinal 0 | Metal_Dynamic |
| Tank_Fuel_0 | Mesh triangles [0,76) и Box ordinal 0 | Metal_Static |

У terrain выбраны Foliage в 1756 точках и Gravel в 2469. Выбранные слои:
2 — 1756 точек, 3 — 28, 5 — 2441. Полные GUID links, object identities,
object/file hashes, source paths и подробные import diagnostics приведены в
[CONTENT-005.json](CONTENT-005.json). JSON в Git — компактная metadata receipt;
исходные ресурсы и большой локальный отчёт туда не включены.

Три публикации одного отчёта (`content-005-surfaces-v2.json`, `v3`, `v4`)
побайтно совпали: 3 514 424 bytes, SHA-256
`3e47da2561a3a7a211838713d5d02b017f349a31d1f16da54591e755540dc9c1`.
Локальные отчёты лежат в `D:\UnturnedRust\agents\agent-2\outputs`.
V2 также выполнил новый legacy import: результат 38 789 304 bytes,
SHA-256 `a7232e7e0946bf18a8ce8fcb681b855520acf2c176d0ec23c94a4b4a1074c771`.
Он точно совпадает с принятым старым cache. V4 повторил source harness с
усиленными проверками ожидаемых names, counts, class и отсутствия blockers.

## Проверки и передача

Через `tools/dev.ps1 -Agent 2`: fmt PASS; workspace Clippy/all-targets/
`-D warnings` PASS; workspace tests — 490 PASS, 15 ignored, 0 failures;
workspace release build PASS; assets lib без default features — 91 PASS.
CONTENT-005 добавил 13 unit tests и отдельный ignored source integration test.
Ordinary CI не читает пользовательскую установку; source integration выше
запускалась отдельно с явным root.

Synthetic scope: class/null/missing/duplicate/external refs, full signed IDs,
range order/coverage/counts, bounded TypeTree/records/report, source/output
guards, terrain axes/ties/all-zero/negative/tile edges и legacy names.
Negative reference/catalog/budget cases преимущественно проверяют helpers;
полный набор повреждённых encoded Unity fixtures этим этапом не заявляется.
Review findings по finite boxes, typed report, bounded instance selection,
import diagnostics и placement policy исправлены. Эти проверки не доказывают
полный перенос surfaces, runtime audio или производительность.

Реализация: `93eeeac796d1699fd82104f9376d88d5ad5d01830cf73673fd97bc638ae1bee6`,
проверки provenance/legacy: `2ff9c1be12e89a4716c43a0de1c3d82566aa6f92891df938f60a8c7cfb5389f2`,
усиленные original assertions: `eef74d92b1caf49a57a1c4d6523dda77d2062bbc6dd3dea79f14c474eb8fa223`.
Итоговый head и GitHub checks фиксируются в новом draft
[PR №11](https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/11).

Audio import modules, assets main, persisted cache, engine/client, Cargo и CI
не менялись этим surface-срезом. Следующий шаг — приёмка metadata результата;
затем ведущий подключит cache/contact/audio
adapter без потери source provenance и диапазонов.
