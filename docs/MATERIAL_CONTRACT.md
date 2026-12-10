# DATA-001: проект общего контракта материалов

Статус: проект ведущего, не реализованная версия runtime/cache.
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

В GPU-002 агент №3 готовит `docs/agents/agent-3/MATERIAL_REQUIREMENTS.md`:
таблицу двух обнаруженных shader families и существенных properties/pass states
со ссылками/hash исходников; channels/spaces; null textures/alpha/missing normals;
отличия от baked preview. Нужны маленькие synthetic reference fixtures без
original payload, expected invariants и способ проверки. Недоступный runtime
эталон явно отмечать. Production pipeline/serialized DTO пока не меняются.

Ведущий после требований выбирает минимальный полный material slice и
реализует формат/валидацию/версию в отдельном PR. Нужны roundtrip, invalid
references, finite/range/byte budgets, provenance и однозначная schema2/reimport
политика. После этого GPU-003 подключает slice к production renderer.
Этот документ не означает готовности DTO, миграции или оригинального освещения.
