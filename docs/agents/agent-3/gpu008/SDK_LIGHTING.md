# GPU-008: SDK wrappers и входы освещения

Дата проверки: 2026-12-11 (Asia/Vladivostok). Task: GPU-008.
Это source audit, а не новый renderer и не доказательство визуальной
эквивалентности установленной игре. Production-файлы не изменены.

## Уровни доказательства

- **SDK observed**: прочитан точный Git blob закреплённого U3 SDK, SHA ниже.
- **Unity source observed**: прочитан include официального shader archive
  `2022.3.62f3`; происхождение/package SHA/license фиксирует основной отчёт
  GPU-008. Здесь даны точные внутренние пути и номера строк.
- **Derived**: вывод только при явно указанных macro/scene inputs.
- **Missing**: нет измеренного shader-constant/runtime-variant/golden witness.
  Наличие текста source само по себе этого witness не создаёт.

SDK: `https://github.com/SmartlyDressedGames/U3-SDK`, commit
`c8f74c43e229e0510f246b17c0650c050ae0d203`.
Локальный read-only checkout: `D:\UnturnedRust\session\work\u3-sdk`.
Checkout sparse: `Assets/` и `ProjectSettings/` не материализованы; чтение
выполнено через `git show <commit>:<path>`. Это не установка Editor.
`git status --short` пуст до и после проверки; SDK HEAD прежний.

`ProjectSettings/ProjectVersion.txt:1–2` задаёт
`2022.3.62f3 (96770f904ca7)`. Это подтверждает **версию SDK-проекта**;
версия установленного core подтверждается отдельным material audit.
Совпадение строки версии не является доказательством identity compiled variant.

## Реестр прочитанных SDK blobs

SHA-256 рассчитаны над исходными blob bytes через Node
`child_process.execFileSync('git',['show','HEAD:'+path])` →
`crypto.createHash('sha256')`, без преобразования переводов строк PowerShell.
Первые пять совпали с GPU-002 `MATERIAL_EVIDENCE.json`.

| ID | SDK-relative path | Bytes | Git blob SHA-1 | SHA-256 |
| --- | --- | ---: | --- | --- |
| SM | `Assets/Game/Sources/Shaders/Standard/StandardDecalable.shader` | 12353 | `b4edda2ab23e59730f3e404c2cc6a268b9f1bae4` | `2856924e641f8cfa246ea43a4a2e85d9e80bff44bc79cef6298d09aef7b3abf9` |
| SS | `Assets/Game/Sources/Shaders/Standard/StandardSpecularDecalable.shader` | 12323 | `d577d52091af7a003e7555cac6cb2ccd102f3e9e` | `221b6a7495d66e6f0a8da852afd0e7551d8189e490316c1ff56c98a63a6ca5c5` |
| SU | `Assets/Runtime/Assembly-CSharp/Unturned/Bundles/StandardShaderUtils.cs` | 5850 | `287f251df777f308ceaa943e8a3ade0e80020022` | `a9ba8b0e7f541e827fe9dbde20310398f5b191749ca2257a2a5f58b83c673e40` |
| SL | `Assets/Runtime/Assembly-CSharp/Unturned/Level/LevelLighting.cs` | 93475 | `7894d296d2c7a24ea7ae5f9a0b7d9a5d0bead3f5` | `543d3d216464cd00c70af3809d23df5ef48856b6dbd98356061034c51111d889` |
| PS | `ProjectSettings/ProjectSettings.asset` | 24125 | `fd4f1d71a4833c130e3efc9b4b334a24a3b2e8aa` | `1147afb9fa3d81715abef4bebdbd38b03d6c9ba031d1cffc4bfe3d76132591b6` |
| PV | `ProjectSettings/ProjectVersion.txt` | 85 | `587f809d710c1fe50fdd2bb95769c489717251ee` | `b51164d22c4d2716ba8aee7f0b59d6b7dd0efa8552fd1db2a8c3b123fae3a1ec` |
| GS | `ProjectSettings/GraphicsSettings.asset` | 3463 | `9e2003fb3b6fa551b90b11aff6a786a6581c3b8f` | `8099a94c5c8fdfe8f655ba2db9188ae11120a39976f1a3f60f6a8ffe1812acf4` |
| QS | `ProjectSettings/QualitySettings.asset` | 6648 | `5456203934a835fb4aa7921bc725019942940f83` | `252fd5d020e0c6bdf45eb1a7e3065cce548a6240e8ce1314d4d2127aa999b9c9` |
| GC | `Assets/Runtime/Assembly-CSharp/Unturned/Settings/GraphicsSettings.cs` | 37031 | `cbc6f15b85b5e0a566934d4c07908e7038c06a46` | `fd2408843c830e583c5c8af08e36a965a5fdbb8ac546ac6baba82ed50f30ae9a` |
| LIC | `LICENSE.txt` | 6568 | `9e6274575a83235d2329e466824f6f0e253c9a96` | `122f386daa860e8f662c2aab3e692d3eab5d75dadfad313824b151c9478d0eb8` |
| NOTICE | `THIRDPARTYNOTICES.txt` | 32179 | `751389172ce1556eadc112692226360fa246de29` | `fe0c0131ebc7a5d1bb553222642054f5e973d03c948781020351e66791b8adcb` |

У wrappers заголовок ссылается на Unity MIT; NOTICE:649–670 содержит
уведомление Unity Built-in Shaders. U3 SDK имеет собственный LICENSE;
его условия и notices не заменяются лицензией downloaded Unity archive.
Payload и копии этих исходников в Git этим этапом не добавлены.

## Что wrappers подтверждают

SM:6, SS:6 задают **разные** shader names; CGINCLUDE SM:53 / SS:52 выбирает
MetallicSetup / SpecularSetup. Наличие сохранённого `_Metallic` в чужом
material не выбирает workflow. Identity установленного shader связывается
через source reference/hash из отдельного audit, а не только через строку имени.

| SDK declaration | Факт и граница |
| --- | --- |
| `_Color`, `_MainTex` SM/SS:10–11 | Color default `(1,1,1,1)`; texture default `white`. Это declarations, не bytes default runtime texture. |
| `_Glossiness`, `_GlossMapScale`, `_SmoothnessTextureChannel` SM/SS:15–17 | Defaults 0.5, 1, 0; channel enum 0 = specular/metallic alpha, 1 = albedo alpha. Выбор формулы также зависит от keyword. |
| Specular SS:19–22 | `_SpecColor` declared RGB `(0.2,0.2,0.2)`, `_SpecGlossMap=white`, highlights/reflections toggles default 1. Alpha недостающей четвёртой координаты здесь не выводится. |
| Metallic SM:19–23 | `[Gamma] _Metallic=0`, map `white`; marker `[Gamma]` требует сохранения source semantics, не произвольного sRGB-преобразования scalar. |
| Normal SM:25–26 / SS:24–25 | `_BumpScale=1`, `_BumpMap=bump`; packing задаётся includes/platform macros, а не названием `_BumpMap`. |
| Secondary SM:37–43 / SS:36–42 | Detail mask, detail albedo/normal и `_UVSec` UV0/UV1. Эти declarations не означают, что каждый slot использует собственный ST. |
| Opaque state SM:47–50 / SS:46–49 | `_Mode=0`, `_SrcBlend=1`, `_DstBlend=0`, `_ZWrite=1` — declarations; effective material values и named pass bindings проверяются отдельно. |

High-LOD ForwardBase: SM:60–96 / SS:59–95 имеет LOD300, target3.0,
Blend через material properties, ZWrite через material property, fwdbase/fog/
instancing variants; material keywords отдельно от engine global variants.
Low-LOD: SM:239–271 / SS:237–269 имеет LOD150/target2.0 и другие skip variants.
Следовательно один source family не равен одному безусловному shader program.

ForwardAdd: SM:104–132 / SS:103–131 — additive, ZWrite Off, ZTest LEqual,
black fog; ShadowCaster: SM:139–162 / SS:137–160 — отдельный pass.
Deferred: SM:170–206 / SS:168–204 пишет stencil1/mask1/Replace.
Meta: SM:216–231 / SS:214–229 имеет Cull Off, служит extraction.
FallBack VertexLit: SM:358 / SS:354. Выбор этих passes в установленной игре
не доказан чтением wrappers и не должен незаметно наследоваться из Lambert.

SU:37–44 распознаёт Fade/Transparent по keywords. SU:47–100 согласованно
меняет mode/blend/depth/alpha keywords/tag/queue для четырёх modes.
SU:107–136 включает emission только при подходящем GI flag **и** nonnull
EmissionMap (дополнительная SDK policy); SU:142–170 вызывает emission fixup
лишь в Fade/Transparent branches. Это не основание запускать этот fixup
для всех audit opaque materials или автоматически включать keyword по цвету.

## Точные Unity includes: изменения относительно старых pending требований

Локальные файлы только в
`D:\UnturnedRust\agents\agent-3\cache\gpu008\sources-2022.3.62f3`.
Это matching-version source; активные macros установленной игры ещё Missing.

| Файл archive | SHA-256 |
| --- | --- |
| `CGIncludes/UnityStandardCore.cginc` | `65cf62e69685f2de67a4b5c0c9dc890c7c3971da9cb65273aca2b674d7628328` |
| `CGIncludes/UnityStandardConfig.cginc` | `b859bce770fa777cb7e0c01692c81e4534c525a07da6cf1032ca5a9f948d7169` |
| `CGIncludes/UnityStandardUtils.cginc` | `933ebc67abe331d2120397b50323af034a2c8324db91505bbba140d4245f1dcc` |
| `CGIncludes/UnityPBSLighting.cginc` | `b861bed9897b1fbf1a4907b0780899ade387bffba0783767c818c0e7587ba1db` |
| `CGIncludes/UnityGlobalIllumination.cginc` | `4ff3908caccee9d946650edcf49f42f813e796c7c2e9796ccb6db1763536cafe` |
| `CGIncludes/UnityCG.cginc` | `44719b29ed7d8ecd513d123e415e8cec4814ef4944194529be8f1b5cda4503ad` |
| `CGIncludes/UnityStandardInput.cginc` | `3cfe7829b4194ca9657eafa4ff32740a4de0731d82d84f7c158b65abc235bd08` |

1. `UnityStandardInput:57–77`: vertex inputs — position/normal, UV0/UV1,
   conditional UV2, conditional tangent XYZW. **COLOR отсутствует**. Authored
   vertex color/baked RGB нельзя автоматически добавить в формулу Standard.
   UV0 проходит `_MainTex_ST`, secondary UV выбирается `_UVSec` и проходит
   `_DetailAlbedoMap_ST`. В `Core:439/443` occlusion/emission получают тот же
   primary transformed UV. Все authored per-slot ST надо сохранить как raw,
   но effective template mapping не обязан применять каждый из них.
2. `UnityCG:167–187`, `Core:396–408`, `Utils:155–160`: normal transform —
   inverse transpose с нормализацией (либо uniform-scaling branch), tangent
   transform — нормализованная linear часть; binormal использует
   `tangent.w * unity_WorldTransformParams.w`. Default
   `Config:69–70` выключает per-pixel tangent orthonormalization.
   Прежний generic orthonormal TBN reference GPU-002 **не доказывает** эту
   конкретную Standard convention. Переход NativeWorld должен учитывать
   determinant/basis ровно один раз; это prerequisite source adapter.
3. `Core:317–324` и `UnityCG:1000`: opaque Forward output устанавливает
   **alpha=1**, если alpha-blend/premultiply keywords выключены. Это отличается
   от synthetic alpha=`sampleAlpha*tintAlpha`; opaque Standard template должен
   иметь отдельный проверяемый output contract. `_ALPHATEST_ON` отдельно
   управляет clip в `Core:251–254`; отсутствие blending не заменяет clip policy.
4. `UnityPBSLighting:14–26` выбирает BRDF3 при target<3.0, иначе BRDF1/2/3
   через supplied macros. `Config:60` default GGX; `BRDF:235–315` — BRDF1,
   включая Disney diffuse:269 и viewDir/halfDir:239–266. Даже specular RGB=0,
   smoothness=0 не означает generic Lambert для BRDF1; BRDF2 использует другую
   direct diffuse форму (`BRDF:405`). Macro selection остаётся обязательным input.

## SDK → Unity lighting: что реально известно

| SDK anchors | Observed input | Чего это не доказывает |
| --- | --- | --- |
| PS:50 | `m_ActiveColorSpace=1` (SDK project raw setting) | Не измерение active runtime color space или decoded Texture2D encoding. |
| GS:56,59,61,76–77 | Built-in pipeline reference null, default render path raw1, tier settings empty; `m_LightsUseLinearIntensity=0`, color temperature0 | Не доказательство `_LightColor0 = rawColor * intensity` в linearRGB. Engine upload conversions отсутствуют в C# wrapper. |
| GC:718,884,904,908 | Runtime задаёт quality level и выбирает Forward/Deferred для main/scope/viewmodel cameras | Project default path и `m_CurrentQuality=0` в QS не заменяют effective runtime camera/quality. |
| SL:830–950 | Time/bias/transition выбирают два LightingInfo и blend; sun.rotation строится из time/bias/azimuth | Нет записанного выбранного frame/time/rotation для golden. Sea `_WorldLightDir` SL:846 нельзя выдавать за Standard shader light vector. |
| SL:964–1000 | Sun color/intensity/shadowStrength и три ambient colors берутся из LightingInfo либо интерполируются | Эти C# Color values не объявлены готовыми shader linear constants. |
| SL:1020–1074 | Weather меняет brightness/shadow multipliers, затем sun intensity и ambient colors | Одного Lighting.dat недостаточно для effective snapshot при активной погоде. |
| SL:1082–1135 | Local lighting blend и nightvision меняют sun/ambient; эти branches задают Trilight | Это не полная инвентаризация всех вызовов ambientMode во всём SDK. |
| SL:1143–1144 | Для специального skybox hack явно применяется Color.linear | Не причина второй раз преобразовывать ambient/Light shader constants. |
| SL:1295–1299,1360–1387 | Загружается Level/Lighting prefab, извлекаются Sun Light и Reflection camera; создаются custom cube textures32² | Полные serialized prefab Light/camera settings не прочитаны этим audit. |
| SL:1433–1443,1589–1632 | Map Environment/Lighting.dat читает version, azimuth,bias,fade,time,moon, ambient/sun/intensity/shadow values | Актуальные server state и runtime overrides всё ещё нужны. |
| SL:2148–2155 | Fog color/density различаются underwater/обычным состоянием | Fog нельзя неявно исключить из original golden. |
| SL:2265–2281,2284–2334 | Reflection capture обновляется по флагу/таймеру и назначается в customReflectionTexture | Нет cubemap snapshot/HDR metadata выбранного frame. |

Exact Unity `MainLight` (`Core:38–44`) читает `_LightColor0.rgb` и
`_WorldSpaceLightPos0.xyz`. Направление нужно зафиксировать как resolved
**toward-light** после однократного source→native basis conversion; сырой
`sun.forward` из sea-code не является этим подтверждением. `Core:396`
строит eye vector из world position и `_WorldSpaceCameraPos`; свет Standard
зависит от камеры даже при выбранном минимальном diffuse/specular slice.

`Core:266–312,327–345,428–447` связывает main light, attenuation, world/view
positions, ambient/lightmap UV, probe HDR/boxes, BRDF, emission, fog и alpha.
`AutoLight:200–202` для DIRECTIONAL получает attenuation из shadow macro.
`GlobalIllumination:88–105` умножает light RGB на attenuation и получает
indirect diffuse через SH; `Utils:164–229` имеет full-per-pixel, per-vertex и
split L2-vertex/L0L1-pixel branches. SH source coefficients linear
(`Utils:175`); clamp/interpolation порядок зависит от variant. Unity ambient
не равен произвольно усреднённым трём RGB.
`UnityCG:330–355` использует `unity_SHAr/g/b`, `unity_SHBr/g/b`, `unity_SHC`.
`GlobalIllumination:151–188` читает cubemap/probe data для indirect specular;
при `_GLOSSYREFLECTIONS_OFF` используется `unity_IndirectSpecColor`, не
безусловный zero. Lightmaps/mixed shadows/probe volumes имеют собственные
branches (`GlobalIllumination:94–145`, `Utils:190–223`).

## Первый directional + ambient scenario: предлагаемый проверяемый контракт

Это **proposal ведущему**, а не подтверждённая конфигурация original Tutorial.
Первый slice лучше зафиксировать как один opaque SpecularSetup/ForwardBase,
не смешивая с deferred, low-LOD, ForwardAdd и StandardMetallic. Выбрать точный
shader/material identity, source/hash, material keywords и полный macro manifest.
Не исключать остальные materials из будущего переноса: это граница первого proof.

Обязательные effective inputs для такого proof:

- Base texture/sampler/encoding и `_Color` после подтверждённой color conversion;
  `_SpecColor`/smoothness и точные keyword branches; source null/default policy.
- World position, authored normal, UV0, source→native basis/transform и camera
  position. Tangent/UV1/UV2 требуются только выбранными maps/variants, но их
  source наличие/отсутствие нужно сохранить, а не создать молчаливый fallback.
- Resolved `_LightColor0` и toward-light `_WorldSpaceLightPos0`, provenance
  intensity/color transfer; attenuation. Для первого shadow-free reference
  attenuation=1 задаётся **explicit controlled scenario**, не утверждением о
  source shadows. Отсутствие shadow snapshot блокирует original shadow parity.
- Ambient representation, соответствующий активному variant: explicit SH
  coefficients/интерполяция либо доказанный эквивалент constant irradiance.
  Не сводить Trilight к average RGB. Без engine Trilight→SH witness нельзя
  объявлять переносом оригинального ambient shader просто три C# colors.
- Reflection state/data/HDR decode; либо явно ограниченный controlled scenario
  с zero indirect specular **и** доказательством этого zero для выбранной ветки.
  Выключенный reflections keyword сам по себе zero не обеспечивает.
- Явно записанные отсутствующие local/vertex lights, lightmaps, shadowmask,
  probe volumes, fog, emission/detail/parallax; основание отсутствия — witness
  сценария/варианта, не значение случайного null texture slot.
- Render target/color space/HDR/resolve/postprocess и golden capture условия;
  precision/tolerance для half/fixed source vs native implementation.

Минимальный lead-owned prerequisite: не копировать MaterialScene DTO.
Сначала утвердить source adapter rules для существующих properties/keywords/
TextureUse/vertex channels, фиксированный shader/pass/macro identity и effective
lighting reference representation. Существующая camera position уже передаётся в draw_material как frame input:
её нужно подключить к будущему Standard shader, не добавлять в scene DTO.
Изменение общего lighting contract нужно только для подтверждённого ambient/SH
представления (подробнее DTO_REVIEW). Reflection/shadow/lightmap виды можно отложить
только с explicit unsupported diagnostics и ограниченным proof scenario.
К существующему `LinearAmbientDirectional` нельзя приписать полноту original
Standard: он хранит готовые linear RGB + ambient, но не их source resolution,
SH/probes/camera/reflection/attenuation.

## Проверки и точные оставшиеся блокеры

Выполнены: чтение/hash11 точных SDK blobs, сравнение первых пяти с GPU-002,
чтение/hash7 exact-version Unity includes, bounded source-anchor review,
проверка прежнего SDK HEAD/чистого tracked checkout. Новый production code,
сборки, renderer CPU/GPU-tests, original game/Editor и original golden capture здесь
**не запускались**. Этот source audit не является новым validation0 proof.

Одна общая `git grep` по sparse SDK была остановлена: она вызывала on-demand
fetch отсутствующих blobs. Её результаты не использованы и complete SDK-wide
call-site search не заявляется. Обычный `git show` также может lazy-fetch missing
blobs; объём загрузки не измерен. Это запись Git objects в существующий SDK `.git`
на D, **отклонение от требования GPU008 держать загрузки только в Agent3 cache**.
Tracked SDK files/HEAD не изменены; объекты не удалялись и история не переписывалась.
Последующие повторяемые проверки `compare-wrappers.js` используют exact paths
и `--no-lazy-fetch`; отсутствие SDK object-cache writes за весь audit не заявляется.
Официальные Unity ZIP и их распаковка целиком находятся в Agent3 cache на D.

Остаются Missing: installed compiled variant/macros и source↔compiled mapping;
effective camera/quality/colorspace, shader-upload light constants, Trilight→SH
и object probe selection; выбранные runtime time/weather/local/vision inputs;
reflection/shadow/lightmap witnesses; original golden с воспроизводимыми
условиями. Matching shader source снимает прежний include-availability blocker,
но не эти runtime/golden blockers. GPU-005 этим этапом не закрывается.

## Ссылки на закреплённый SDK

- [Metallic wrapper](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Shaders/Standard/StandardDecalable.shader)
- [Specular wrapper](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Shaders/Standard/StandardSpecularDecalable.shader)
- [StandardShaderUtils](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/StandardShaderUtils.cs)
- [LevelLighting](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Level/LevelLighting.cs)
- [ProjectSettings](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/ProjectSettings/ProjectSettings.asset)
- [ProjectVersion](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/ProjectSettings/ProjectVersion.txt)
- [GraphicsSettings raw](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/ProjectSettings/GraphicsSettings.asset)
- [GraphicsSettings runtime](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Settings/GraphicsSettings.cs)
- [QualitySettings](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/ProjectSettings/QualitySettings.asset)
- [SDK license](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/LICENSE.txt)
- [Third-party notices](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/THIRDPARTYNOTICES.txt)
- [Official Unity2022.3.62f3 release](https://unity.com/releases/editor/whats-new/2022.3.62f3)
- [Matching built-in source ZIP](https://download.unity3d.com/download_unity/96770f904ca7/builtin_shaders-2022.3.62f3.zip)

## Bounded source comparison: SDK Decalable и matching built-in wrappers

Выполнено отдельное сравнение двух пар из точного archive, без запуска compiler:

| Built-in path | Bytes | SHA-256 | SDK counterpart |
| --- | ---: | --- | --- |
| `DefaultResourcesExtra/Standard.shader` | 12595 | `8c8979174ab21b57b500f964454a4710806a1885ff4271b7dc43af649ae28d38` | SM |
| `DefaultResourcesExtra/StandardSpecular.shader` | 12574 | `b69b2acd51e8ec928be51304c1bdfd25ae219b6fd25298e96e25f52da6e4eaaa` | SS |

Выполнены no-index textual diff и повторяемое нормализованное сравнение
всего содержимого четырёх файлов. Помимо shader name, header notice/comment и добавленного deferred
stencil блока выявлены следующие различия:

- В matching built-in есть `[Normal]` у `_BumpMap` и `_DetailNormalMap`
  (Standard:23/38, Specular:22/37); в SDK соответствующих attributes нет.
  Это source declaration difference. Он не раскрывает installed texture
  importer metadata и не подтверждает BC5/DXT5nm/green polarity.
- В built-in используются `shader_feature_local`, `shader_feature_local_fragment`,
  для emission — `shader_feature_fragment`. SDK использует unqualified
  `shader_feature`. Например built-in Specular:74–82 против SS:77–85.
  Поэтому scope/stage keywords нельзя переносить из built-in wrapper в SDK
  wrapper без отдельного решения. Material keywords — лишь часть variant state.
- Explicit no-keyword placeholders `_` / `___` имеют разные написания/наличие
  в нескольких declarations. Сравнение ниже только удаляет эти markers для
  проверки остального текста; compiler/stripping equivalence не проверяется.
- Остальные изменения — comments/indentation/blank lines; отличий property
  defaults, pass state statements, target/include/entrypoint statements после
  перечисленной нормализации не обнаружено.

Нормализация: убрать только `Begin Unturned Changes` … `End Unturned Changes`
block; убрать suffix ` (Decalable)` в shader name; убрать `[Normal]`; заменить
`shader_feature_local_fragment`, `shader_feature_fragment`, `shader_feature_local`
на `shader_feature`; убрать explicit standalone `_`/`___` сразу после этого
pragma; убрать `//` comments, пустые строки и схлопнуть whitespace.
После **всех** этих операций normalized text равен для обеих пар.
Это **source-level comparison**, не утверждение, что исходные программы
равны по compiled variants или что compiled installed shader произошёл из SDK.

Counts: Standard built-in47 local/local_fragment +5 fragment +2 unqualified
EDITOR_VISUALIZATION; SDK54 unqualified. Specular48+5+2 против55 unqualified.
Normal attributes2 против0 у каждой пары. Числа описывают wrappers целиком,
не число runtime shader programs. Повторяемый read-only helper:
`compare-wrappers.js` рядом с этим отчётом; input hashes закреплены в helper.
Он требует только уже доступные Git blobs и local extracted matching archive,
ничего не загружает, не пишет и не вызывает Editor/compilers.
