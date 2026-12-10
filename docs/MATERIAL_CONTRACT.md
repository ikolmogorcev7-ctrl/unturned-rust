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
Этот документ не означает готовности DTO, миграции или оригинального освещения.

## DATA-001B после приёмки GPU-002

Требования приняты в PR4:11source hashes и8 synthetic references проверены;
отсутствие UnityStandard includes/original runtime golden сохранено как pending.
Нельзя выдумывать BRDF, normal packing, raw Texture2D encoding или effective
default по одному имени свойства. Код полного DTO и миграция ещё не готовы.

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
