# DATA-001: проект общего контракта материалов

Статус: DATA-001A реализован и проверен; остальная часть контракта в проектировании.
Вход — принятый CONTENT-001, standalone metadata audit schema1.
Текущая scene schema2 сохраняется до отдельной реализации и проверки миграции.

Контракт должен быть общим для importer, renderer и будущего editor.
Audit graph не становится runtime DTO автоматически: `supported` означает
прочитанные метаданные; pending/unresolved и material-bound shader name/val
нельзя считать готовой семантикой рендера. Значение каналов не угадывается.

| Группа | Решение до реализации |
| --- | --- |
| Identity | Stable material ID, source bundle/file/pathID/GUID/version/hash, общие зависимости и конфликты |
| Vertex input | Position/normal/tangent sign/color/UV, space/handedness, inverse transpose, negative scale, missing channels |
| Textures | Semantic slot, linear/sRGB, sampler/wrap/filter, UV set/scale/offset, null/unsupported reference, budgets/residency |
| Parameters | Base color/alpha/specular/metallic/smoothness по подтверждённому template; неизвестное остаётся pending |
| Render state | Cull/depth/blend/alpha clipping/queue/pass semantics и разрешение material-bound properties |
| Lighting | Linear-light pipeline, normal/tangent transforms, ambient/directional/specular semantics и проверяемые эталоны |
| Compatibility | Версия, legacy/reimport policy: schema2 не содержит исходных normals/tangents и не восстанавливает их без данных |
| Ownership | Assets — проверенные CPU-данные, renderer — GPU-ресурсы, simulation независима; editor использует тот же контракт |

В принятом GPU-002 агент №3 подготовил `docs/agents/agent-3/MATERIAL_REQUIREMENTS.md`:
таблицу двух обнаруженных shader families и существенных properties/pass states
со ссылками/hash исходников; channels/spaces; null textures/alpha/missing normals;
отличия от baked preview. Нужны маленькие synthetic reference fixtures без
original payload, expected invariants и способ проверки. Недоступный runtime
эталон явно отмечать. Production pipeline/serialized DTO пока не меняются.

Ведущий после требований выбирает минимальный полный material slice и
реализует формат/валидацию/версию в отдельном PR. Нужны roundtrip, invalid
references, finite/range/byte budgets, provenance и однозначная schema2/reimport
политика. После этого GPU-004 подключает slice к production renderer.
Готовность контракта и проверки фиксируются ниже; оригинальное освещение
и подключение production renderer остаются следующими этапами.

## DATA-001B после приёмки GPU-002

Требования приняты в PR4:11source hashes и8 synthetic references проверены;
отсутствие UnityStandard includes/original runtime golden сохранено как pending.
Нельзя выдумывать BRDF, normal packing, raw Texture2D encoding или effective
default по одному имени свойства. Новый DTO реализован как отдельный material
companion; автоматической миграции baked preview в него нет.

Минимальная полевая матрица: отдельные material/shader source references,
template/workflow/version/evidence; authored scalar/colorRGBA occurrences,
keywords/tags/queue/disabled passes; texture metadata отдельно от подтверждённого
encoding/sampler/UV set; raw fixed/bound state отдельно от effective depth/cull/
blendRGB/alpha/mask с причиной; primitive→material link, authored position/
normal/tangent sign/color/UV availability/spaces и отдельный lighting input.
Дубли разрешаются только явной политикой, без случайного last-wins.

CONTENT-003 сохраняет mesh channels без потери размерности. GPU-003 проверяет
explicit SRGB/linear backend sampling независимо от scene DTO. Первый GPU-004
исполняемый контроль — synthetic opaque unlit/base-color calibration с known
sRGB RGBA,UV0/per-slot transform,explicit state/target/readback и alpha без
opaque cutoff. Это проверка data→GPU/conversion/flip/binding, не Standard BRDF.
Source-compatible этап требует конкретного shader/pass/variant с подтверждённой
sampling/default/state семантикой; недоступные includes не заменяются догадками.

Schema2 остаётся legacy baked-preview путём. Raw normals/tangents/material alpha
нельзя восстановить из baked RGB: нужен reimport либо безопасный отказ.
Существующий cache2 автоматически не переосвещается и не считается новым DTO.

## DATA-001B: материал и геометрия без потери исходных значений

Публичный API: `native_assets::cache::materials::{scene,semantics,resources,vertices}`.
`scene::MaterialScene::new(SceneInput)` потребляет недоверенный ввод и возвращает
неизменяемый проверенный объект. Persistence: `from_json`/`to_canonical_json`.
JSON имеет `format:"native-material-scene"`, `schema:1`, `scene:{...}`. Это
отдельное пространство версий, не SceneCache schema3; старый schema2 и запуск
прототипа не меняются. Импортер и клиент ещё не подключены к новому пути.

Semantics хранит shader Null/Pending/Resolved, template/workflow/version/evidence
с привязкой к точной shader identity; authored scalar/colorRGBA occurrences,
keywords/tags/queue/disabled passes. Повторные имена свойств допустимы по разным
source_slot; повторный ordinal отвергается. Raw fixed/property-bound/unknown
состояния прохода отделены от типизированных effective Pending/Resolved:
depth/cull/front-face, отдельные RGB/A blend factors/operations/masks, constants,
alpha clip/coverage, offset и stencil. `_ZWrite` raw val0 не подставляется вместо
authored1 и не разрешается автоматически. Opaque alpha не получает скрытый cutoff.

Resources хранит исходные числа format/color-space/sampler отдельно от decoded
RGBA8/Unavailable и отдельно от интерпретации каждого texture slot. Ни raw
color-space1, ни название свойства не выбирают encoding. Изображения top-row-first;
сначала authored binding scale/offset, затем явный Keep/ReflectVAfterSlotTransform.
Отсутствующее property, Null, Pending reference, unavailable decode и pending
sampling различимы. В этой версии confirmed sampling требует resolved authored
texture: подстановка null/default остаётся Pending до отдельного подтверждённого
адаптера. Swizzle/encoding/sampler/UV требуют явной записи с evidence.

Vertices хранит indexed triangle primitives со stable primitive_id и mesh/material
source identities. Position/optional normal/tangent sign, RGB/RGBA, UV0..7 размерности
1..4 сохраняются, отсутствующие каналы не создаются. SourceLocal и NativeWorld
с матрицей/normalization/reflection metadata различаются; формат не выполняет
преобразования сам. Native metadata — assertion импортера, не доказательство
правильности его математики. Degenerate triangles сохраняются. Общая сцена
проверяет typed registries, primitive→material и UV ссылки; порядок draw/indices
сохраняется, реестры и source ordinals канонизируются.

Ограничения: JSON input/output64MiB;4096 records каждого основного вида;
65536 texture uses;256 properties/bindings/keywords/tags на material,64passes,
128raw states/pass,8blend targets;220000vertices/660000indices суммарно;
64MiB retained geometry и32MiB decoded RGBA. Массивы ограничиваются во время
Deserialize, input bytes — до parser; output writer прекращает запись на лимите.
new() также проверяет размер wire через counting writer без копии геометрии.
Геометрия/RGBA compact-ятся до стабильных capacity до aggregate-проверки, чтобы
правильный canonical output можно было загрузить при том же бюджете. Это лимиты
wire/retained payload, не обещание абсолютного пика памяти процесса.

Для проверенного MaterialScene нет Deserialize, обходящего cross-reference
validation. Общий Serialize не является bounded persistence API. Provenance,
Evidence и зарегистрированная source identity проверяются структурно; проверка
source bytes/asset kind/прав принадлежит импортирующему адаптеру. Known sampling
может сосуществовать с unavailable decode или pending template: структурная
валидность не означает GPU readiness или поддержку shader варианта.

Lighting — отдельный Pending/SyntheticUnlit/explicit linear ambient-directional
вход; нет готового source BRDF или автоматического lighting evaluation. Приёмка
синтетических fixtures не подтверждает оригинальные материалы. `inspect_format`
обнаруживает legacy schema2, а from_json сообщает reimport requirement; baked RGB
не преобразуется в authored normals/alpha и повторно не освещается.

## DATA-001A: независимый фундамент идентичности и bindings

Основание реализовано в `native_assets::cache::materials`, без изменения полей
SceneCache/RenderVertex или scene schema2. Это входной контракт, не адаптер
CONTENT audit graph и не готовый shader/material pipeline. Дальнейшие параметры
освещения/каналов и миграция сцены остаются DATA-001B после приёмки GPU-002.

SourceObjectId определяет content-addressed объект конкретной версии:
origin(original/workshop/editor project), SHA-256 точных байтов владеющего
контейнера, case-preserved относительный logical serialized_file и nonzero i64
path_id. ID стабилен внутри одинакового источника, но не является постоянным
editor GUID при изменении контейнера. Хеш отдельного object/RGBA/имени shader
не заменяет container hash; проверка соответствия байтам принадлежит адаптеру.
Физические пути, cwd и временный file index в identity не входят.

path_id и Workshop published_file_id сериализуются каноническими десятичными
строками, сохраняя полную i64/u64 точность. Null texture — отдельный вариант,
а не path_id0. Resolved означает присутствие identity в переданном texture
registry, не decoded/GPU-ready или подтверждённую семантику каналов. Pending
содержит ограниченную причину и optional requested key: неизвестный container
не заполняется фиктивным hash. Отсутствие authored property выражается
отсутствием binding; explicit null и pending сохраняются отдельно.

Binding хранит source_slot ordinal, точное property name и UV scale/offset.
Повторные property names допустимы; duplicate ordinal отвергается. Canonical
JSON сортирует по ordinal, сохраняя авторский порядок без last-wins. Отрицательные,
нулевые и tiled UV допустимы при finite значениях; signed zero нормализуется.
Никакого V/Z flip, default texture, color-space mapping или shader inference
этот слой не выполняет.

Границы:256 bindings,4096 registered textures,1MiB JSON,1024bytes logical path,
256bytes property,1024bytes pending reason; source_slot<=65535. JSON bytes
проверяются до serde, canonical output ограничен во время записи. Связи,
дубли, finite/unknown fields/schema проверяются до получения валидного envelope.
MaterialBindings не предоставляет общего Deserialize, обходящего registry.

Ограниченный persistence API — `from_json`/`to_canonical_json`. Обычный trait
Serialize предназначен также для инспекции и сам по себе не даёт byte-budget
или canonical guarantees. Входной список `bindings()` сохраняет порядок
переданных записей; авторский порядок определяет source_slot, canonical JSON
сортируется по нему. Registry содержит подтверждённые вызывающим адаптером
texture identities: тип Unity object, подлинность hash/источника, права,
декодирование и готовность GPU здесь не проверяются.

## Локальная приёмка DATA-001A

12 новых unit tests: полная i64/u64 точность, неверные identity/path/hash,
Null/Pending/Resolved/dangling, повторные property и duplicate ordinal,
finite/signed-zero UV, canonical roundtrip/перестановка, лимиты входа/выхода,
schema/unknown/duplicate JSON fields. Тест выявил особенность Serde tagged
unit variants: private wire использует пустые struct variants, чтобы лишние
поля Original/Null действительно отвергались. Публичный JSON при этом прежний.

Workspace fmt/Clippy/release и276 ordinary test invocations PASS (19 повторяют
переиспользованные модули); no-default-features assets library30tests PASS;
ownership policy21cases PASS. Независимое статическое review не нашло blockers.
Рендерер и published prototype не менялись; локальные GPU-тесты в этом подэтапе
не повторялись. Полные проверки GPU входят в общий удалённый CI.

Подмодуль работает без import-bundles. Владелец cache.rs и cache/ — ведущий;
агенты контента/графики используют принятый API после согласования общей базы.

Source7f8af3b прошёл [CI48484442452](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48484442452):
Windows,Ubuntu/Vulkan,MSRV1.88 PASS. Exact source/hash, локальные проверки и
границы сохранены в [material-inputs receipt](reports/2026-12-10-material-inputs.json).

## Принятые CONTENT-003/GPU-003 и граница следующего adapter

INT-003 объединил raw authored mesh channels и explicit backend encodings с
DATA-001B без изменения общей схемы. ImportedVertexChannels — mesh-local raw
каналы плюс отдельно derived prefab tangents; NativeWorld/Z/winding/orientation
переход выполняет подтверждённый adapter ровно один раз. Arc разделяет channels
между submeshes. Новый renderer не получает shading inputs из baked cache2.

Важно для adapter: importer сохраняет любой finite nonzero tangent W и color
dimension1..4; MaterialPrimitive v1 требует W±1 и RGB/RGBA. Эти контракты нельзя
считать автоматически lossless-совместимыми. Неподдержанные случаи получают
явную диагностику; расширение общего DTO делает ведущий по source evidence,
без скрытого signum/padding/truncation. Для текущего Tutorial W±1/UV0dim2,
UV1/colors отсутствуют; остальные presence/dimensions проверены synthetic tests.

TextureEncoding backend выбирает и CPU mip arithmetic, и Vulkan image/view
format. Один encoding на homogeneous square RGBA8 array. PixelEncoding DTO
сопоставляется с ним явно; raw source enum ничего не выбирает. Для mixed
encodings GPU-004 создаёт раздельные ресурсы с общим бюджетом и однократными
uploads, не меняет legacy sRGB path. Точная приёмка/границы — TASKS и INT-003 receipt.

## Prerequisite для GPU-007 — INT-005

Workflow получил явный SyntheticLambert, без изменения format1 и существующих
unlit/Standard значений. Это не source shader mapping и не исполняемый pipeline:
прежний renderer отвергает такой workflow до реализации отдельного template.
Общий DTO уже хранит NativeWorld unit normals и LinearAmbientDirectional≤8lights;
новых shared fields нет. Generic RGB допускает finite nonnegative без uppercap,
поэтому GPU007 обязан явно применить backend0..16 readiness limit доallocations.
Точный lighting/alpha/UBO/normal-zero contract и приёмка — TASKS GPU007.

## GPU009 и BRDF-PROBE001 — INT008

Принят source-confirmed f64 BRDF1 oracle GPU009,28independentcases/952terms.
Это test-only математический эталон выбранного specular/linear/high/GGX slice,
не готовый material shader. Root добавил bounded test-only compute wire codec:
[BRDF_PROBE_V1](contracts/BRDF_PROBE_V1.md), VERSION1/header16/input112/output320,
1..64cases/34named outputs. Input f64 policy и явная f32 quantization отделены;
finite/padding/readback validation не сертифицирует численную правильность.

GPU010 принят через PR18/INT009: compute/readback28cases/952terms, отдельный
pre-GPU criterion, hardware/software validation+sync PASS. Root повторил
1/28/64batches на combinedtreeeb649294,952NVIDIAbits совпали worker. Это
test-only numeric proof, не production shader или original golden.
Новый протокол не дублирует MaterialScene и не меняет его schema/workflows.
Production material/camera/lighting inputs, installed exact variant/defaults/
texture sampling и runtime golden по-прежнему отдельные prerequisites GPU005.

GPU011 принят через PR20/INT010: controlled raster interpolation/fragment N/V/BRDF
в RGBA32F по [BRDF_RASTER_V1](contracts/BRDF_RASTER_V1.md),6fixtures/923interior
samples, hardware/software validation+sync и independent oracle PASS. Private
fixtures не являются runtime DTO; source arithmetic общего compute/raster kernel
сохранена, existing BRDF oracle/codec остаются root-owned. Original Standard
паритет по-прежнему не заявлен. GPU012 — отдельный private test-only position
skinning interop по [GPU_SKIN_POSITIONS_V1](contracts/GPU_SKIN_POSITIONS_V1.md);
production materials/lighting/normal policy этим этапом не меняются.
