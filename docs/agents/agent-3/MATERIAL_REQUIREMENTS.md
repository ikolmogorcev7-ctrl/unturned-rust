# GPU-002: требования к материалам и освещению

Task: GPU-002. Подготовка для ведущего DATA-001, 10 декабря 2026.
База: `8c4e8d38ea879714e4e1533f17493ca058d355e3c5cc1fd6ee7a8dbb4a67f149`.
Производственный material pipeline и scene schema2 здесь не меняются.
Владелец общего формата — ведущий; подключение renderer — GPU-003.

## Как читать доказательства

- **SDK** — факт из исходника закреплённого SDK; не доказательство того, что установленный compiled program собран именно из него.
- **AUDIT** — наблюдение выбранных serialized metadata CONTENT-001; не runtime parity.
- **REQ** — предлагаемое требование к DATA-001 или критерий будущей проверки; пока не реализация.
- **PENDING** — семантика или соответствие, которых доступные данные не подтверждают.

Исходники SDK закреплены на `c8f74c43e229e0510f246b17c0650c050ae0d203`.
Полные SHA-256 исходных Git blob bytes, индексы/JSON pointers и metadata witnesses
собраны в [MATERIAL_EVIDENCE.json](MATERIAL_EVIDENCE.json). CRLF рабочей копии
не использовались для этих source hashes. Original shader/mesh/texture payload
в этот пакет не включён.

Обозначения источников: [S-M] — metallic wrapper, [S-S] — specular wrapper,
[S-U] — StandardShaderUtils, [S-L] — LevelLighting, [S-P] — ProjectSettings,
[A] — проверенный snapshot аудита; [C-B]/[C-P]/[C-F]/[C-T]/[C-V] — текущий Rust preview.
SDK и Rust-код закреплены на commits; external API links версионированы,
а для Unity enum дополнительно сохранён Git blob hash. Metadata доказательства [A]
ссылаются на audit SHA-256, а не на изменяемое имя локального файла.

## Обнаруженные families и граница выборки

**AUDIT:** snapshot SHA-256 `049f5c153d943c717bab1716dcf5408eb4004d73f97eedee68b8a5470222d570`,
343885 bytes, core `a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf`,
entry `CAB-13bab8a01683773dc7e9ece82d58bc7a`. Все 19 перечисленных source files
повторно хешированы в GPU-002 и совпали со snapshot. Это проверка выбранных
входов, не всей установки. Game version в отчёте — caller-declared unverified. [A]

| Family | Installed shader pathID, строка | Audit pointer | SDK template |
| --- | --- | --- | --- |
| Standard (Specular setup) (Decalable) | `2648795551334219967` | `/manifest/nodes/62` | [S-S], строки 6–53; SpecularSetup |
| Standard (Decalable) | `9145526283680762489` | `/manifest/nodes/88` | [S-M], строки 6–54; MetallicSetup |

**AUDIT:** 7 материалов: nodes `8,17,30,47,68,71,83`; шесть связаны со specular
family, node47 — с metallic. Все сохраняют `_Mode=0`, `_SrcBlend=1`, `_DstBlend=0`,
`_ZWrite=1`, queue `-1`, пустые keyword arrays. У шести только `_MainTex` nonnull;
у node47 все texture slots null, `_Glossiness≈0.9` и `_Color=(0.75,0.75,0.75,1)`.
У specular-материалов `_Glossiness=0`, `_SpecColor=(0,0,0,1)`. Это сохранённые
значения, не вывод об отсутствии всех specular effects. [A] ( material witnesses)

**REQ:** family выбирать по разрешённой shader reference и version/hash, не по
имени material или наличию `_Metallic`: AUDIT содержит лишние properties другой
family. Не выполнять каждый сохранённый параметр автоматически. [A]

## Properties и texture channels

Следующая таблица фиксирует **SDK declarations**, а последний столбец — **REQ/PENDING**.
Общие properties: [S-M] 6–50, [S-S] 6–49; variants: [S-M] 78–90 и [S-S] 77–89.

| Группа | Подтверждено в wrapper | Что должен сохранить DATA-001 / что ещё pending |
| --- | --- | --- |
| Base | `_Color` RGBA, `_MainTex`, `_Cutoff`; declared main default `white` | REQ: alpha отдельно от RGB, source/default/override identity; PENDING: точное вычисление albedo/alpha в Unity includes |
| Specular workflow | `_SpecColor`, `_SpecGlossMap`, SpecularSetup | REQ: отдельный workflow; PENDING: точная RGB evaluation, Fresnel/BRDF и сочетание scalar/map |
| Metallic workflow | `[Gamma] _Metallic`, `_MetallicGlossMap`, MetallicSetup | REQ: сохранить Gamma annotation и исходный scalar; PENDING: преобразование saved/editor/runtime values, не считать scalar заведомо linear |
| Smoothness | `_Glossiness`, `_GlossMapScale`, `_SmoothnessTextureChannel` | SDK enum: map alpha=0, albedo alpha=1; для specular это Specular Alpha, для metallic — Metallic Alpha. PENDING: sampling/formula/scale/clamp и effective variant |
| Normal | `_BumpMap`, `_BumpScale`, declared `bump`; detail normal/scale | REQ: tangent frame и data encoding; PENDING: unpack, green polarity, BC5/DXT5nm/platform packing, bump scaling |
| Other maps | parallax/scale, occlusion/strength, emission map/color, detail mask/albedo | REQ: slot semantics и distinct presence; PENDING: конкретные R/G/B/A packing и формулы. Нельзя угадывать metallic.R или occlusion.G |
| Secondary UV | `_UVSec` enum UV0=0 / UV1=1; per-slot transforms в AUDIT | REQ: UV sets и transform каждого slot, availability flags; PENDING: точное потребление UV в includes |
| Switches | `_SpecularHighlights`, `_GlossyReflections`; normal/alpha/emission/gloss/detail/parallax keywords | REQ: variant/state identity; нулевой parameter не заменяет keyword resolution |

**SDK:** declared defaults включают `white`, `bump`, `black`, `grey` для разных
слотов. Это не raw texture и не доказательство уже реализованной подстановки
Unity при null. **REQ:** explicit null, отсутствующее property, unresolved PPtr,
неподдержанный encoding и неизвестная semantic — разные состояния. Default
можно разрешить только по подтверждённому template/variant; otherwise pending. [S-M] [S-S] [A]

## Состояния проходов и runtime mode

**SDK:** high SubShader LOD300 / target3.0 и low LOD150 / target2.0 различаются.
Metallic low ForwardBase отключает detail/parallax, но specular low ForwardBase
сохраняет detail; оба low ForwardAdd также сохраняют detail. Low passes имеют
разные skip-variants, которые нужно хранить по family/pass; fallback
`VertexLit` объявлен, но его реализация и выбор runtime здесь не подтверждены.
Наличие source LOD не является заданием внедрить geometric LOD в GPU-002. [S-M] (57–60,74,238–264,358–359)[S-S]

| Source pass | Явное состояние | Anchors S-M / S-S |
| --- | --- | --- |
| High/low FORWARD, ForwardBase | Blend по `_SrcBlend`/`_DstBlend`; ZWrite по `_ZWrite` | 64–98,245–249 / 63–97,243–247 |
| High/low FORWARD_DELTA, ForwardAdd | Source blend property, destination One; ZWrite Off; ZTest LEqual; additive black fog | 101–134,279–284 / 102–133,277–282 |
| ShadowCaster | ZWrite On; ZTest LEqual; shadow caster variants | 139–162,310–313 / 137–160,308–311 |
| DEFERRED, high | Decal stencil Ref1, WriteMask1, Pass Replace | 170–206 / 168–204 |
| META, high/low | Cull Off; lightmap/GI extraction, не обычный scene pass | 212–231,334–352 / 210–229,331–348 |

**AUDIT:** доступны state records subshader0/pass0–3 и subshader1/pass0–2:
raw culling `{name:"<noninit>",val:2}`, zTest аналогично с val4, zClip1,
alphaToMask0. Unity enum reference [N-E] связывает 2 с Back и 4 с LessEqual.
Это не универсальная настройка всех source passes: META имеет Cull Off.
Отсутствие других state records не доказывает compiler stripping; reader
собирает их только при наличии `m_State`. [A] [C-A] (618–640)

**REQ:** хранить source pass identity, shader/variant, queue/tags/disabled passes,
depth compare/write/clip, cull/front-face, blend RGB/alpha factors/ops, color mask,
stencil и offsets/alpha-to-coverage. Не сводить весь shader к Back/LEqual/ZWrite.
Raw metadata и подтверждённое effective state должны различаться. Fixed state,
property binding, default и unknown должны иметь различимые причины. [S-M] [S-S] [A]

**AUDIT:** forward `zWrite={name:"_ZWrite",val:0}`, но saved material `_ZWrite=1`.
**REQ:** разрешить named binding по выбранному material; raw val0 не является
готовым состоянием или fallback при missing property. Неизвестный sentinel,
duplicate/nonfinite/nonintegral/out-of-enum value оставлять invalid/pending,
не подставлять «обычный» material. Synthetic fixture проверяет эту политику,
а не интерпретатор всех Unity serialized states. [A] [S-U]

**SDK policy StandardShaderUtils:** [S-U] 47–100 задаёт согласованный набор:

| Mode | Blend source/destination | ZWrite | Keywords/queue |
| --- | --- | --- | --- |
| Opaque0 | One/Zero | 1 | alpha keywords выключены, queue -1 |
| Cutout1 | One/Zero | 1 | alpha-test, AlphaTest queue |
| Fade2 | SrcAlpha/OneMinusSrcAlpha | 0 | alpha-blend, Transparent queue |
| Transparent3 | One/OneMinusSrcAlpha | 0 | alpha-premultiply, Transparent queue |

`isModeFade/Transparent` проверяют keywords, не только `_Mode` (37–44).
`fixupEmission` учитывает emission threshold0.01 и nonnull map, но
`maybeFixupMaterial` вызывает его лишь в своей условной ветке исправления
Fade/Transparent (106–170). **PENDING:** loader call sites и применимость к
конкретному installed material; нельзя переносить это условие на все opaque
материалы и объявлять emission выключенным только из-за null map. [S-U]

**REQ:** opaque не должен получать безусловный cutoff; cutout/blend/premultiply
различаются. Для прозрачных материалов нужны согласованные depth/sort policy
и отдельные alpha factors. Порядок двух слоёв проверить обоими вариантами.
Точное alpha evaluation/clipping source variant пока **PENDING** из-за includes.
Текущий preview в textured branch всегда clip alpha<0.5; output alpha1 в обеих
ветках — это отдельный legacy
контроль, не эталон original material mode. [C-F] (22–29)[S-U]

## Vertex input, space и missing data

**AUDIT:** все 10 meshes имеют descriptors position3/normal3/tangent4/UV0=2,
color0. Это metadata presence; tangent payload ещё не декодирован. Source
потребление vertex COLOR, UV1/lightmap UV и TBN формулы остаются **PENDING**
до проверки Unity includes. [A] ( mesh witnesses)

**REQ:** position, authored normal, tangent.xyz и sign.w, optional RGBA color,
UV sets и availability flags должны оставаться раздельными. Сохранять
space/basis, source winding и transform identity. Не восстанавливать normals,
tangents, alpha или цвета материала из baked RGB. [C-B] (99–111,864–926)[C-V] (208–212)

**REQ / mathematical reference:** normal использует inverse transpose,
tangent — linear transform и ортогонализацию; translation не применяется.
В выбранной canonical convention `B=cross(N,T)*w`, sign меняется один раз при
отрицательном determinant. Generic tangent convention подтверждена [N-T];
это не утверждение о точном внутреннем Unity TBN для каждого variant.
Сингулярный transform, invalid/zero normal, missing tangent при normal-map request
не превращать молча в готовый material. Генерация каналов — отдельная политика
с provenance. Fixtures задают именно эту предлагаемую convention. [N-T] [C-B] (1083–1129)

**CURRENT:** preview отражает SDK Z, меняет triangle order, затем применяет
slot UV scale/offset и один V-reflection. Source image rows также преобразуются
при decode; нельзя механически повторять эти операции при новом конвейере.
**REQ:** определить image-row origin, native basis, UV transform order и normal
map green convention ровно один раз для importer/renderer/editor. Не делать
UV reflection глобальным скрытым свойством всех slots. [C-P] (174–215,318–367)[C-B] (500–511)

**CURRENT:** missing UV0 становится нулями, missing color белым; absent normal
получает диагностированный face-normal fallback, invalid authored normal
отвергается. Эти preview defaults не являются подтверждённой семантикой
original shader. **REQ:** missing, malformed и generated различать. [C-B] (864–905)[C-P] (328–340)

## Linear/sRGB, sampler и lighting

**SDK:** ProjectSettings raw `m_ActiveColorSpace=1`; [N-E] enum называет1 Linear.
Это настройка SDK-проекта, не измерение active color space установленной игры.
**AUDIT:** у шести texture nodes raw `m_ColorSpace=1`, `m_TextureFormat=3`,
но разные размеры/filter/wrap. Отождествление texture serialization enum с
ProjectSettings enum и точное source encoding остаются **PENDING**. [S-P] (50)[A] [N-E]

**REQ:** у каждого slot сохранять raw encoding/import metadata и resolved
semantic encoding. Цветовые RGB и числовые normal/mask данные не должны
автоматически попадать в один sRGB interpretation. Vulkan sRGB decode
применяется к RGB, alpha остаётся UNORM; data sampling обходит RGB transfer.
Нормативные основы: [N-VK], [N-C], общая Unity API-политика [N-D]. Это не
доказательство конкретного channel packing оригинальных maps.

**REQ:** source width/height/mips, UV set/scale/offset, sampler/filter/wrap и
mip bias должны иметь явных владельцев и byte/residency budgets. Текущий
preview декодирует mip0, пересэмплирует в512² и использует общий sRGB array
с REPEAT/trilinear, поэтому не воспроизводит все source sampler settings.
Численные budgets/формат/миграцию утверждает DATA-001, не этот документ. [C-B] (500–511)[C-P] (343–367)[C-T] (230,373–386)

**SDK:** LevelLighting задаёт sun color/intensity, три ambient colors и shadow
strength, интерполирует их и применяет local/weather/nightvision overrides;
отдельно задаёт fog. [S-L] (964–1000,1058–1116,2148–2155)
**REQ:** lighting input отделить от material и baked vertex RGB; сохранять
направления/цветовые пространства, light intensity, ambient/environment,
shadow visibility и camera-dependent specular inputs. Editor использует тот
же контракт. **PENDING:** original BRDF, probes/reflections/lightmaps,
shadow filtering/bias/cascades, fog composition, dynamic variant selection
и активные quality settings. Перечисление C# параметров не раскрывает эти формулы.

**CURRENT:** baked RGB уже содержит material tint и собственный свет
`0.65+0.35*max(NdotL,0)`; authored vertex/material alpha не доходит до RenderVertex
и output alpha. Texture alpha сохранена в RGBA и участвует в textured cutoff.
Runtime shader не получает
normals/tangents. **REQ:** legacy schema2 обозначить как baked preview;
не применять поверх него новый material tint/light повторно. Нужна явная
reimport/legacy policy ведущего; версия DTO здесь не предлагается. [C-P] (191–215)[C-V] [C-F]

## Синтетические эталоны и приёмка следующего этапа

Пакет [material-reference](material-reference/README.md): придуманные числовые
inputs/expected values в JSON, 8 CPU reference tests. Это test fixture format,
**не runtime DTO**, не renderer implementation и не снимки оригинальной игры.

| Контроль | Проверка сейчас | Критерий будущего GPU-003 — REQ |
| --- | --- | --- |
| Color transfer | byte128 RGB→0.2158605001, alpha→0.5019607843; linear0.5→byte188 | Synthetic texel readback без double conversion; согласованный target format/допуск |
| UV | Nonzero offset, negative scale, один явно выбранный V-reflection | Асимметричные углы2×2, per-slot transforms, отсутствие double flip |
| TBN | Nonuniform scale + reflection; determinant sign, orthogonality; invalid frame | Различимые оси synthetic normal map после согласования packing |
| State binding | fixed / named / missing / duplicate / fractional | Pixel/depth distinction для named ZWrite0/1; missing не становится val0 |
| Alpha/blend | Opaque alpha0 остаётся; cutout boundary; continuous transparent alpha; отдельные RGB/A blend factors | Два перекрывающихся слоя в обоих порядках; premultiplied/straight и depth write не смешиваются |
| Lighting | Только NdotL calibration, явно не Standard BRDF golden | Unlit/control → согласованный BRDF slice → original runtime reference |
| Missing data | Полнота каталога null/unresolved/missing/unknown | Настоящие DTO/importer diagnostics, invalid refs и budgets после DATA-001 |

CPU tests доказывают численные reference invariants и самосогласованность
каталога; они **не проверяют production material validation**. Новых material
GPU pixel tests пока нет. GPU-003 должен отдельно проверить validation0,
resize/recreation, residency, matched CPU/GPU/memory measurements и original
reference при одинаковых условиях. Фактический original runtime reference
недоступен в этом этапе; визуальная эквивалентность остаётся **PENDING**.

Для завершения DATA-001 ведущему нужны решения: минимальный material slice;
явные channel/encoding/default mappings; pass/variant/state resolution;
наличие vertex channels; provenance/budgets; schema2 legacy/reimport policy;
тесты roundtrip/invalid references. Затем отдельное назначение GPU-003.

[S-M]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Shaders/Standard/StandardDecalable.shader
[S-S]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Shaders/Standard/StandardSpecularDecalable.shader
[S-U]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/StandardShaderUtils.cs
[S-L]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Level/LevelLighting.cs
[S-P]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/ProjectSettings/ProjectSettings.asset
[A]: MATERIAL_EVIDENCE.json
[C-B]: https://github.com/ikolmogorcev7-ctrl/unturned-rust/blob/8c4e8d38ea879714e4e1533f17493ca058d355e3c5cc1fd6ee7a8dbb4a67f149/crates/assets/src/bundle.rs
[C-P]: https://github.com/ikolmogorcev7-ctrl/unturned-rust/blob/8c4e8d38ea879714e4e1533f17493ca058d355e3c5cc1fd6ee7a8dbb4a67f149/crates/assets/src/preview.rs
[C-A]: https://github.com/ikolmogorcev7-ctrl/unturned-rust/blob/8c4e8d38ea879714e4e1533f17493ca058d355e3c5cc1fd6ee7a8dbb4a67f149/crates/assets/src/bundle/audit.rs
[C-F]: https://github.com/ikolmogorcev7-ctrl/unturned-rust/blob/8c4e8d38ea879714e4e1533f17493ca058d355e3c5cc1fd6ee7a8dbb4a67f149/crates/client/src/scene.wgsl
[C-T]: https://github.com/ikolmogorcev7-ctrl/unturned-rust/blob/8c4e8d38ea879714e4e1533f17493ca058d355e3c5cc1fd6ee7a8dbb4a67f149/crates/client/src/renderer/textures.rs
[C-V]: https://github.com/ikolmogorcev7-ctrl/unturned-rust/blob/8c4e8d38ea879714e4e1533f17493ca058d355e3c5cc1fd6ee7a8dbb4a67f149/crates/client/src/scene.rs
[N-E]: https://github.com/Unity-Technologies/UnityCsReference/blob/2022.3/Runtime/Export/Graphics/GraphicsEnums.cs
[N-T]: https://docs.unity3d.com/2022.3/Documentation/ScriptReference/Mesh-tangents.html
[N-D]: https://docs.unity3d.com/2022.3/Documentation/Manual/LinearRendering-LinearTextures.html
[N-C]: https://registry.khronos.org/DataFormat/specs/1.3/dataformat.1.3.html
[N-VK]: https://docs.vulkan.org/spec/latest/chapters/images.html#images-reads-decode

