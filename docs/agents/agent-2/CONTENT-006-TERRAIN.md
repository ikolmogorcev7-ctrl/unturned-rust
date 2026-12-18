# CONTENT-006: явный effective terrain context

Task: CONTENT-006. База:
`663a5b63420af5a1a17a901fbafb57d6e8ef81acbeb18dbc759741b696e60f44`.
Изменены только `terrain_effective.rs`, согласованные helper/diagnostic/tests в
`terrain_surfaces.rs` и эта заметка. Сборки/тесты выполняет ведущий через
собственный `tools/dev.ps1 -Agent 2`; в рамках этой передачи они не запускались.

## Контракт для интеграции

`TerrainEffective::new(tiles, splatmaps, materials, redirects, context)` заимствует
existing `TileDefinition`, `SplatmapTile`, `ResolvedDefinition` и отдельные
`TerrainMaterialRedirects`. Registry structs не расширялись. Ведущий читает
redirect/provenance из exact `.asset` bytes и передаёт поля
`Christmas_Redirect`, `Halloween_Redirect`, `AprilFools_Redirect` как
`ExplicitGuidRef::{Absent,Invalid,Valid,Malformed}`. Отсутствие поля, parsed
invalid/null и неподтверждённая malformed форма не склеиваются.

`DefinitionProvenance` содержит relative path и SHA-256 исходных bytes.
Это caller-supplied evidence: модуль проверяет форму и пределы, но не открывает
файлы и не пересчитывает hash. Effective material без такого evidence получает
`material_provenance_missing`, сохраняя известные имя/GUID отдельно.

Для штатного сценария вызывается `TerrainContext::normal_runtime_no_holiday()`:
holiday flag false, holiday None, editor Disabled. Дата и настройки компьютера
не читаются. Другие сценарии требуют явных inputs. `EditorContext::ExplicitResults`
содержит подтверждённые результаты одного `EditorAssetRedirector.Redirect<T>`;
это не guessed recursive map. Missing target/wrong type сохраняют original,
неизвестный результат и отсутствующие данные подтверждённого target дают Pending
status. Список ExplicitResults считается полным; отсутствие записи означает
отсутствие mapping. Unknown editor — отдельный input.

`sample`/`sample_cell` возвращают прежний source sample и effective evidence.
Старый `TerrainSurfaces` сохраняет unredirected смысл и сериализованные поля.
`resolve_layer(tile, layer)` не зависит от weights и позволяет сохранять только
8 compact slot records на тайл; существующий `selected_layer` индексирует их.
Это предпочтительный путь отчёта вместо повторения полного effective context
в каждой из terrain points. Возвращаются authored/initial/effective GUID,
slot origin, максимум один redirect step, reason/provenance, raw physical name,
нормализация, physical status, effective status и diagnostic.

## Подтверждённый порядок SDK

SDK revision: `c8f74c43e229e0510f246b17c0650c050ae0d203`.
`LandscapeTile.read:148–198` проходит **только сохранённые** Materials slots.
Constructor:705–748 создаёт layer0 GUID
`498ca625072d443a876b2a4f11896018` (Fallback_Green), остальные slots invalid.
Поэтому omitted layer0 сохраняет default **без redirects**; явно сохранённый
тот же GUID может redirect. Authored null перезаписывает default и пропускает
redirect branches. Omitted, authored invalid и missing asset различаются.
Missing splat input не считается доказательством чтения constructor weights;
`sample` возвращает missing, хотя `resolve_layer` может разрешить сам слот.

Holiday branch сначала требует существования original asset, затем делает
**один** `getHolidayRedirect` и заменяет valid reference без проверки target
existence. Missing target сохраняет effective GUID; second-best layer и
original fallback не подставляются. Holiday flag подавляет editor branch даже
при отсутствии original или valid holiday redirect. Constructor slots вне
read loop не требуют неизвестного editor/holiday контекста.

Editor branch — `else if`; `EditorAssetRedirector.Redirect:22–38` делает одно
mapping lookup и `Assets.find(newGUID) as T`. Null/missing/wrong type возвращает
null, и LandscapeTile сохраняет original ref. Два взаимных redirects и self
reference не запускают рекурсию: SDK выполняет максимум один hop. Native API
следует этому порядку, не объявляет такие графы бесконечным обходом.

Pinned source paths начинаются с `Assets/Runtime/Assembly-CSharp/`.
Предыдущие hashes/anchors для LandscapeTile/LandscapeMaterialAsset — в
[CONTENT-005-SDK.md](CONTENT-005-SDK.md). Дополнительный
`Unturned/Edit/EditorAssetRedirector.cs`: blob
`61c310ff3a6fbca16a713033e42ca2bab8b7b540`, SHA-256
`b7f7964c1704168a4bfbe457bd96aaee16892142848f43f04ab3e5795365e475`
по SDK-аудиту. Level.updateCachedHolidayRedirects подтверждает flag как
`!isEditor && config.Allow_Holiday_Redirects && activeHoliday != NONE` при
доступных info/config; API принимает уже установленный flag явно.

## Ограничения и проверки

Существующие caps:64 tiles,4096 material definitions,8 layers,32 MiB borrowed
splats. Новые caps:4096 redirect records и4096 editor outcomes до построения
индексов; GUID32 hex/nonzero, provenance path/raw/diagnostic до1024 bytes,
SHA-25664 hex. Duplicate GUID/editor source conflicts отвергаются, one-hop
resolution исключает неограниченный cycle traversal. Успешные queries не
выделяют память. Ни clock, ни FS, ни runtime code в resolver не вызываются.

Все comma-containing `Physics_Material` формы получают **явный unsupported**:
`normalization_pending`/`normalization_unsupported`, сохранённый raw value и
`COMPOSITE_ENUM_UNSUPPORTED`. Они не становятся arbitrary authored name.
Single case-sensitive names и int32 остаются прежними; полного Unity/Mono
Enum.TryParse для composite forms этот срез не обещает.

Добавлены meaningful synthetics: source API preservation, default versus authored
GUID, null/default-invalid, weight-independent slots, all holidays, holiday/editor
precedence, missing original/target, editor null/wrong type/unknown, one-hop cycles
и self links, duplicate/budget/provenance inputs и compound unsupported cases.
Итоговые test results, original8definition evidence, source/report hashes и CI
фиксирует ведущий в STATUS/общей CONTENT-006 передаче после фактического запуска.
