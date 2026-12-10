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
