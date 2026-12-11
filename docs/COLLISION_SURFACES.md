# Физические поверхности объектов: companion B2B

Это отдельный collision-only файл `native-collision-surfaces`, schema1.
Существующий `SceneCache` schema2, движение и пользовательская сборка не меняются.
Файл связывает исходный Collider/PhysicMaterial с конечными индексами геометрии,
чтобы следующий звуковой adapter мог выбирать материал найденного контакта.
Terrain/effective context и source pre/post-move phase относятся к B2C.

## Контракт и границы

`cache::surfaces::SceneBinding::from_cache_bytes` проверяет и хэширует один
и тот же ограниченный буфер сцены. Binding содержит точный SHA256 bytes,
schema/map/SDK и размеры box/triangle arrays. Повторная сериализация JSON или
отдельное открытие пути для hash/load не являются тем же snapshot. Изменение
даже пробельного символа требует новой привязки. Hash не подтверждает права
пользования контентом или достоверность caller metadata.

`CollisionSurfaces` immutable после `new`/`from_json`: все native boxes и
исходные triangle ordinals должны быть покрыты ровно один раз. BVH может
пропускать вырожденные треугольники, но таблица исходных индексов их сохраняет.
Пересечения, пропуски, пустые/неправильные диапазоны, duplicate Collider identity
в одном instance и неподдерживаемые wire fields/schema отвергаются.
Один prefab Collider в разных instance допустим.

Запись хранит instance, container-scoped SourceObjectId и object SHA исходного
Collider, исходный kind Box/Mesh, native geometry target, source physical
material identity/name/hash и отдельно query facts. Source name не является
visual texture, готовым audio binding или доказательством effective terrain.
Отсутствующие сведения остаются `Pending { reason }`. Значения layer/tag
и trigger/enabled/activity должны поступать из CONTENT-006; B2B их не угадывает.

B2C1 переносит эти подтверждённые AUTHOREDfacts из отдельного C006 query companion
после exact identity/range/order/count join. Purehelper требует полный owner/
Transform chain и согласованные scalar/activity facts; I/O wrapper связывает
tag names через проверенный installed catalog. Missing/inconsistent остаются
Pending. Такие Resolvedfacts не подтверждают runtime repairs/region/rubble/
Rigidbody state и сами по себе не разрешают sound query eligibility.

Ограничения: JSON8MiB, boxes10000, triangles100000, source colliders16384,
ограниченные строки и коллекции до роста выше cap. Dense index→record lookup
создаётся один раз; lookup не выделяет память, не читает диск и не блокируется.
Данные Unity/CLR или импортёр в игровой запуск не добавляются.

## Offline replay и проверка источников

`audio_inventory::surface_map::build_companion` принимает выбранные placements
в порядке существующей сцены и уже импортированные `ImportedPrefab`.
Он повторяет f32 placement math из preview, сравнивает каждый конечный box
и triangle через `to_bits()` и проверяет instance ID/GUID/order. Если legacy
importer изменит арифметику или порядок, replay откажется выпускать companion.
Этот pure helper сам не доказывает заявленное происхождение prefab.

Для каждого placement сначала обрабатываются ВСЕ prefab boxes: axis-aligned
box получает один native box index; повёрнутый — диапазон12triangles с kind Box.
Mesh base устанавливается после всех box conversions, затем сохраняются mesh
ranges и legacy winding0,2,1. Mixed порядок source metadata не меняет этот порядок.
Пустой принятый Mesh range пока даёт explicit unsupported error.

`surface_map::import::import_tutorial_companion` — read-only оригинальный
Tutorial adapter: сверяет fingerprints scene sources до/после, проверяет map/
definition source subset, импортирует выбранные prefabs и дважды выполняет pure
replay для byte identity. Полного равенства provenance списков не требует:
старая сцена содержит также определения вне выбранного участка. Неоднозначные
case-alias source paths и несовпадающие hash/bytes отвергаются. Источники ограничены
4096files/512MiB per file/1GiB aggregate. Scratch находится вне Steam root.

`write_tutorial_companion` проверяет output до импорта и публикует через
ограниченный create-new writer вне original root; существующий файл не заменяет.
CLI и автоматический игровой запуск этим этапом не подключаются.

## Query filtering

`engine::collision::TrianglePolicy` задаёт Ignore/TwoSided/FrontFaceOnly.
Политика применяется ВНУТРИ BVH до выбора ближайшего результата. Фильтрация
только последнего hit ошибочно скрыла бы следующий допустимый пол.
`motion_audio::ground::probe_filtered` принимает borrowed box/triangle policies
и terrain eligibility; длина triangle policy соответствует constructor input,
включая degenerate ordinals. Старые probe/sweep остаются TwoSided.

FrontFaceOnly отбрасывает raw winding face при dot(face,delta)>0;
parallel попадает в прежний native sweep. Box-derived triangles сохраняют
TwoSided, независимо от соседних MeshCollider. Это явная native policy,
не полная Unity/PhysX initial-touch/edge/overlap equivalence.

Неизвестный/null material НЕ делает коллайдер Ignore: ближайший допустимый
объект продолжает закрывать поверхность под ним, даже когда звук не выбран.
Eligibility определяется source mask/trigger/activity/kind, а не наличием имени
материала. Pending query facts нельзя молча превратить в mask0/Grass/Tile.

## Следующее подключение

CONTENT-006 заполняет подтверждённые source query facts и terrain effective
context. Ведущий готовит source filter routing, scene-bound terrain данные,
pre/post move phase и contact→audio selection. Только после проверки всего пути
обычные footsteps/landing можно включить в Desktop release. Исходный CCT и
полный пространственный Unity mixer этим этапом не переносятся.

## Проверенная контрольная точка

Source6c06c3f/tree272c3774:601ordinary invocations/60reused,9new no-default
targeted/fmt/Clippy/release PASS. Exact CI48543420691 Windows/Linux-Vulkan/
MSRV1.88 SUCCESS. Original49colliders→23boxes/1664triangles/5materials,
source fingerprints до/после и дваpure replay PASS; artifact60217bytes,
SHA53c617ab. Frozen3frame original Tutorial PNG побайтно прежний,validation0.
Точные logs/hashes/непроведённые проверки:
[receipt](reports/2026-12-10-collision-surfaces.json).

## Отдельное поле материалов ландшафта — B2C2

`cache::surfaces::terrain` использует тот же `SceneBinding`, но отдельный формат
`native-terrain-surfaces`, schema1. Это исходная сетка splat256², не сетка высот
или native collision mesh. До64tiles/128palette entries/4096 dependencies,
32MiB JSON и4MiB cell IDs; ссылки, GUID, provenance и длины проверяются до
передачи immutable объекта потребителю. Codec доступен без import-bundles.

`audio_inventory::surface_map::terrain` готовит поле в явном normal/no-holiday/
no-editor context. Победитель определяется один раз при импорте; runtime не
читает Unity-файлы/weights/redirects. Lookup по native XZ возвращает borrowed
Resolved/Pending либо отдельное отсутствие tile, без ложного Grass fallback.
Original test проверил все262144 centres четырёх cooked tiles через source
resolver, точные координаты/name/GUID, codec roundtrip и запрет перезаписи/
записи внутрь Steam. Полноту tile обеспечивает compiler и original count4;
отдельного независимого input tile-set oracle нет. Значения высот не сверялись.

Это новый companion, не изменение SceneCache2 или collision companion1.
Источник физических материалов не определяет eligibility коллайдеров;
source repairs/activation/Rigidbody и фаза движения требуют следующего адаптера.

## C4: подготовка контракта и последующая реализация

Не менять смысл authored `QueryFacts::Resolved`. Предлагается отдельный
immutable effective/native-static companion, привязанный к exact SceneBinding,
SHA collision companion и C007 witness, pinned SDK и явному context ID.
По instance/source identity/hash/range хранить effective flags, hit-transform
owner route, sharedMaterial/terrain-at-query-feet/Pending и причину exclusion.
Плотные box/triangle policies готовить один раз. Unknown material закрывает
дальнюю поверхность; unknown eligibility не должен превращаться в Ignore.

Ограниченный исходный context: normal Object client, no editor/holiday,
settled initialization, все выбранные объекты фактически активированы,
conditions satisfied, intact255 с положительным rubble health, explicit clutter,
без внешних/runtime Rigidbody и дальнейших mutations. Одной загрузки регионов
недостаточно: LevelObject activation time-sliced. Это caller-owned контекст
текущей native-static сцены, не доказательство всей runtime иерархии оригинала.

Readonly preparation по C007 и повторно хешированным шести .dat установила:

| Source collider | Effective owner layer/tag в этом context | Ground mask/material route |
| --- | --- | --- |
| Tutorial mesh | root15/Large | Include; Tile_Static |
| Table mesh | root16/Medium | Include; Wood_Static |
| Ladder solid mesh | root16/Medium | Include; Wood_Static; CLIMB Tile — отдельный override |
| Poster Box | child Alive16/Medium | Include при intact; Cloth_Dynamic |
| Camera Box | root17/Small | Exclude layer17; source material Metal_Dynamic не делает его eligible |
| Tank mesh | root15/Large | Include; Metal_Static |
| Tank Block Box | sibling Block21/Clip | Include; Metal_Static |

Все семь object hit tags не Ground: route — shared collider material.
Tank root и Model_0 уже correct, оба repair passes no-op; Block/Target не
перекрашиваются. Poster root имеет только Transform; collider находится в Alive.
Camera Small+Destroy+IsClutter=true не попадает под Small+NONE/NONE removal.
18 complete prefab inventories доказывают source RB absence; external parent
по-прежнему отдельный caller input. Intact byte255 не заменяется rawactiveSelf.

Границы подготовки: C007 typed facts не включают Conditions/Gore/Holiday/
redirect поля; в этих шести повторно хешированных .dat они отсутствуют.
Для произвольного нового контента нужен новый verified input либо Unsupported.
UnturnedDat2/base InteractableObject blobs локально недоступны при no-lazy-fetch;
они не подгружались, общая absence-of-mutations proof не заявляется. Terrain
collider layer/tag/activity/RB context и landscape collision parity здесь не
доказаны таблицей object colliders и требуют отдельной проверки в C4.
SDK anchors: ObjectAsset126–170/687–700/760–824, LevelObject180–187/784–815/
973–984/1047–1073, InteractableObjectRubble259–295/424–522, RayMasks126.

Реализация C4 завершена source `d4dad7ef`: отдельный format1
`cache::surfaces::runtime::EffectiveSurfaces`, bounded codec8MiB/16384records,
strict compiler только для этих шести GUID и проверенных DAT keys. Exact C1
bytes, scene и fresh C007 witness связываются хэшами; ordered records, source
kind/identity/hash/range и полное geometry coverage проверяются до runtime.
Authored C1 смысл не меняет. Новые runtime states/данные не принимаются по
умолчанию. Producer повторяет C1 placement, проверяет source fingerprints до
и после; compact publication create-new/flush/sync/persist_noclobber.

Terrain evidence дополнительно подтверждён pinned
`Assets/Runtime/Assembly-CSharp/Framework/Landscapes/LandscapeTile.cs`,
SHA25652d70ccc60852d58c03f9bb9d95d987f2190091ac53cc4ee6250dd0e3c28059a:
layer20/tagGround. Enabled/active/nontrigger/noRB — явный native construction
context, не снимок Unity. Движение и geometry не изменены; finite terrain
triangulation/holes/PhysX boundary по-прежнему не доказаны этой metadata.

Client `ContactWorld` создаёт плотные flags и borrowed material tokens на
startup; map compiler/Unity decoder в игровой цикл не входят. Включено29из49
placed records,20Small/layer17 исключены. Tile original gameplay без override,
native output и Desktop запуск проверены. Terrain route/unknown occlusion/
queryfeet/nativeZ/CCTmiss/ladder покрыты synthetic tests; original terrain
field ранее проверен на262144centres. Отдельный original игровой trace для
каждой поверхности не выполнен. [Receipt](reports/2026-12-11-audio-contacts.json).
