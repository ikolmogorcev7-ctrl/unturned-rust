# GPU-008: сопоставление с общим MaterialScene

Task: GPU-008. Review базы `633777bbb0f7cfc1c2f7e03bb9f77a616d40ce71313b2960cd7699d08f2cde5e`.
Это предложение ведущему, не изменение DTO или production renderer.
Пути/строки ниже относятся к этой базе. Версия источников Unity — **2022.3.62f3**;
точное происхождение/хэши/лицензия фиксируются в основном отчёте GPU-008.
Наличие matching includes не доказывает набор defines установленного compiled shader.

## Уже достаточно для переноса фактов

| Необходимый вход | Существующий контракт | Решение адаптера и граница доказательства |
| --- | --- | --- |
| Точная material/shader identity | `SourceObjectId`: origin + SHA256 контейнера + logical serialized file + i64 pathID; `MaterialInput.source_material/shader`; `SceneInput.shaders` | Использовать фактический core hash/pathID, не название family. SDK source/Unity ZIP не выдавать за установленный Unity object с придуманным pathID. |
| Family и выбранный executable slice | `TemplateSelection::Confirmed {shader,template_id,version,workflow,evidence}`; `Workflow::StandardSpecular/StandardMetallic` | Готовые варианты enum уже есть. Подтверждённое имя family не разрешает автоматически все проходы и BRDF. Версию привязать к source receipt и явному набору ограничений. |
| Authored tint, specular, glossiness и switches | `MaterialProperty {source_slot,property,PropertyValue::{Scalar,Color}}`, `ValueEncoding` | Сохранять все occurrences и исходное значение. `SourceGammaAnnotated` — annotation, не команда пересчитать scalar. Подстановки defaults держать в проверенном template, не дописывать их как authored свойства. |
| Keywords, queue, tags, отключённые passes | `MaterialInput.keywords/render_queue/tags/disabled_passes`; `PassInput` | Сохранённые material keywords и выбранные compiler/platform defines — разные факты. Empty material keywords не означает отсутствие SHADOWS/FOG/BRDF defines. Saved queue -1 сохранить, effective queue разрешать по template отдельно. |
| Pass identity/state | `PassInput {subshader,pass,variant,lod,name,light_mode,keywords,raw_states,effective}`; `StateExpression` и `Resolution` | Разрешать property-bound `_ZWrite`/blend из нужного material occurrence. Unknown/sentinel остаются Pending. Не превращать source raw val в effective default. |
| Texture identity/null/slot UV | `TextureBinding {source_slot,property,texture,uv}`; `TextureRef::{Null,Pending,Resolved}` | Per-slot authored scale/offset и explicit null сохранить. Missing property — отсутствие occurrence, не Null. Effective UV берётся из exact template: Standard maps используют `_MainTex_ST`, а detail — `_DetailAlbedoMap_ST`, не автоматически собственный ST каждого slot. |
| Размеры, sampler, decode, semantic encoding | `TextureInput {metadata,decoded}`; `TextureUse.interpretation`; `SamplingDescription` | Raw Texture2D enums не выбирают PixelEncoding. Нужен evidence отдельно для RGB transfer, sampler, channel use и UV orientation. У alpha нет sRGB transfer. |
| Геометрия и normal frame | `VertexInput` с normals/tangents/colors/UV0..7, `VertexSpace`, sign-adjustment/normalization metadata | Для no-normal-map slice хватит authored normal + position + UV0. Для normal maps нужны tangent.xyz/W и проверенное преобразование frame; отсутствующий канал не восстанавливать из legacy RGB. |
| Простая явная калибровка света | `LightingInput::LinearAmbientDirectional`: linear ambient, ≤8 unit toward-light directions с linearRGB | Представляет заданный плоский diffuse input. Не кодирует Unity tri-light→SH, световые probes или engine conversion raw C# Light.color/intensity. |
| Позиция камеры | Уже runtime-параметр `Renderer::draw_material(eye,target,...)` | Сериализовать вторую камеру в MaterialScene не требуется. Будущий specular shader должен получить этот world-space eye через renderer-owned frame input. |

Точные определения:
[identity/binding](../../../../crates/assets/src/cache/materials.rs#L115),
[template/workflow/property](../../../../crates/assets/src/cache/materials/semantics.rs#L139),
[pass/state/material](../../../../crates/assets/src/cache/materials/semantics.rs#L505),
[texture/sampling/light](../../../../crates/assets/src/cache/materials/resources.rs#L24),
[vertex spaces/channels](../../../../crates/assets/src/cache/materials/vertices.rs#L14),
[scene/provenance](../../../../crates/assets/src/cache/materials/scene.rs#L23),
[runtime eye](../../../../crates/client/src/renderer.rs#L405).

Валидация MaterialScene проверяет форму и связи, не соответствие source bytes.
Текущий production `materials.rs:294–320` исполняет только synthetic unlit/Lambert;
`Workflow::StandardSpecular` в валидном DTO сейчас закономерно unsupported.
Это ожидаемая граница, не дефект audit.

## Что пока нельзя выразить как готовый original input

1. **Активный default texture при authored Null.** `scene.rs:228–232` разрешает
   resolved `SamplingDescription` только для `TextureRef::Resolved`. Это сохраняет
   различие Null и настоящего ресурса, но пока не хранит effective default при Null.
   Для шести выбранных specular materials nonnull `_MainTex` снимает лишь один
   случай: `fragForwardBaseInternal` всегда вызывает `Occlusion(i.tex.xy)`
   (`UnityStandardCore.cginc:439`), а `Occlusion` читает `_OcclusionMap.g`
   (`UnityStandardInput.cginc:119–128`) даже без keyword. У выбранных materials
   этот slot null, поэтому default white тоже требует решения. Metallic material
   дополнительно имеет null `_MainTex`. Только доказанно inactive null slots
   могут оставаться Pending с точной причиной
   «не потребляется выбранным вариантом»; это не подтверждает их texture packing.
2. **Authored mip chain.** `DecodedTexture::Rgba8` хранит один mip0 width/height/RGBA,
   а metadata только исходный mip_count. GPU-006 создаёт собственные mips.
   Одинаковый mip0 не доказывает совпадение source mips и minification. Для первого
   surface/BRDF proof фиксировать mip0/LOD0. Нужен отдельный lead-owned extension
   только если критерий включает исходные mip уровни; не приписывать собственным
   mips происхождение Unity.
3. **Normal unpack.** `swizzle:[Channel;4]` умеет перестановку/константы, но не
   произведение R×A, восстановление Z, sqrt/saturate и bump scale. Эти операции
   подтверждены matching `UnityStandardUtils.cginc:100–147` и выбираются defines.
   Минимум: один доказанный mode закрепить в template version + semantic; для
   нескольких source packing modes ведущий отдельно определяет typed per-use
   режим с evidence. Не нужен guessed enum сейчас, и swizzle не заменяет unpack.
4. **Original lighting context.** В текущем LightingInput нет Unity SH coefficients,
   per-vertex/per-pixel SH selection, lightmap UV transforms/decoder, shadow/probe/
   reflection cubemap/HDR context. Это реальные входы соответствующих branches
   `UnityStandardCore.cginc:266–312,428–447`,
   `UnityGlobalIllumination.cginc:88–146,151–205`. Не все обязательны для ограниченного
   no-shadow/no-reflection/no-lightmap сценария, но отсутствие должно быть явно
   доказанным ограничением выбранного slice, а не неявной подстановкой нулей.

## Минимальный следующий контракт для ведущего

Предлагается разделить prerequisite на небольшой проверяемый surface slice и
отдельное подтверждение окружения. Это предложение; GPU-005 назначает ведущий.

- **Authored surface facts без расширения schema1:** один exact core **specular** material с
  nonnull MainTex, subshader/pass/variant строго по source receipt; opaque,
  no normal/detail/parallax/spec-map/emission, если это подтверждает material+
  variant. Использовать текущие properties/bindings/vertices/state/Workflow.
  Не объявлять весь Standard поддержанным. Остальные authored slots сохранять,
  отказывать неизвестным active inputs. Не фильтровать raw occurrences под
  ограничения старого synthetic renderer. Для исполняемого original slice
  нужен lead-owned способ разрешить active default `_OcclusionMap=white` при
  сохранённом authored Null. Минимальный prerequisite — явное effective default
  с template/version/evidence рядом с прежним raw binding, без фиктивной
  source texture identity; точный API/версию определяет ведущий.
- Зафиксировать verified template/version manifest: installed shader identity,
  SDK wrapper SHA, matching Unity ZIP/file SHA, pass/BRDF/platform defines,
  property/default resolution, encodings, UV order и ограничения. Это metadata
  registry/adapter contract, не копия SceneInput. `Evidence.locator` может указывать
  на entry такого receipt; архив не получает фиктивную original object identity.
- **Для первого directional + ambient proof** явно определить `gi.light.color/dir`,
  attenuation=1 только при подтверждённом no-shadow сценарии, linear `gi.indirect.diffuse`
  и `gi.indirect.specular=0` только при заданном контролируемом окружении. Это
  BRDF reference input, ещё не original LevelLighting parity. Разрешение Unity
  tri-light/SH в тот же плоский ambient по среднему цвету запрещено.
- Для первого **original-lighting** сценария ведущий выбирает минимальный новый
  shared lighting variant только после source/golden witness: например bounded
  SH coefficients + ровно тот режим SH evaluation и directional light, который
  реально используется. Указать coordinate basis, conversion color/intensity,
  coefficient packing, границы яркости, provenance и версию; camera остаётся
  runtime input. Не добавлять полный environment DTO заранее.
- Active default textures, normal-map modes и authored mip payload вводить
  отдельными lead-owned changes только когда выбранный slice их потребует.
  Сохранить authored Null/occurrences рядом с effective resolution; не создавать
  Original resources с придуманными hash/pathID. Все новые arrays должны иметь
  aggregate budgets **до** allocations и отдельные roundtrip/invalid tests.

Препятствия к заявлению original parity: неизвестные runtime variant/quality/
BRDF defines, active engine conversion light/material colors, source ambient/
probe/reflection/shadow context и исходный golden при тех же условиях. Точные
matching includes снимают блокер отсутствующих формул, но не эти runtime inputs.

Проверка этой заметки: определения DTO и renderer прочитаны на базе выше;
SDK wrapper/LevelLighting прочитаны через `git show c8f74c...:path`, без изменения
sparse checkout. Matching includes прочитаны локально на D, не скопированы в Git.
Никакие production/DTO файлы не изменены; сборки/GPU проверки здесь не запускались.
