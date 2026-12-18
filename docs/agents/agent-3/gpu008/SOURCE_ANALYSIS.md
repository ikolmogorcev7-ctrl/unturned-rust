# GPU-008: подтверждённые формулы и границы

Task: GPU-008. Matching built-in package **2022.3.62f3**, changeset
`96770f904ca7`. Точные file bytes/SHA256 — [source-receipt.json](source-receipt.json).
Здесь `Input`, `Utils`, `Core`, `BRDF`, `Config`, `PBS`, `CG` обозначают
соответствующие `CGIncludes/UnityStandard*.cginc`, `UnityPBSLighting.cginc`,
`UnityCG.cginc` из **этого архива**, а не latest GitHub mirror.
Все номера строк относятся к этим зафиксированным файлам.

## Что подтверждает пакет

Официальная [страница выпуска 2022.3.62f3](https://unity.com/releases/editor/whats-new/2022.3.62f3)
указывает changeset и ссылку Shaders. Скачан именно её
[ZIP](https://download.unity3d.com/download_unity/96770f904ca7/builtin_shaders-2022.3.62f3.zip),
а не установщик Editor. Внешний ZIP содержит один вложенный
`build/BuiltinShaders/builtin_shaders.zip`; внутри 401 entry, суммарно
1,651,008 распакованных bytes. Файлы остались в Agent3 cache на D.

Внешний SHA256:
`e2f98242a6ca7edc2c581e761ab7cc0dc6feca6572d0c1ab765e4d6a9adb9a31`.
Внутренний SHA256:
`c2f5d4a2915a8db7994e77c41decae046bfa4c28c1e91d9305519195af54afde`.
`license.txt` — MIT, Copyright (c) 2016 Unity Technologies; сохранена
[точная копия уведомления](UNITY-BUILTIN-SHADERS-LICENSE.txt).
Эта лицензия относится к данному shader package, не к оригинальным текстурам
или всему SDK. В Git нет ZIP, cginc/shader payload, texels или compiled programs.

**Подтверждена доступность формул нужной версии.** Не подтверждены байтовое
соответствие установленному compiled shader, выбранные платформенные defines,
активный pass/LOD и значения engine uniforms. Название Standard не выбирает
BRDF автоматически: `PBS:14–26` различает BRDF1/2/3 по target/defines.
`Config:22–26` отдельно связывает feature defines с TierSettings.

## Surface inputs

| Вход | Подтверждённая формула/ветвление | Anchor |
| --- | --- | --- |
| Основной UV | `uv0 * _MainTex_ST.xy + _MainTex_ST.zw`; main, spec/gloss, normal и occlusion используют полученный primary UV. Сохранённые transforms других slots нельзя механически применять ко всем sampling operations. | Input:72–77,131–173,203–205; Core:163–168,246–256 |
| Secondary UV | `_UVSec==0` выбирает uv0, иначе uv1; transform `_DetailAlbedoMap_ST` общий для detail path. Lightmap UV — отдельный вход. | Input:57–77; Core:327–352 |
| Base RGB | `_Color.rgb * sample(_MainTex).rgb`, затем только активная detail branch. В этом выражении нет дополнительного sRGB decode. Texture transfer и conversion uniform colors надо подтвердить до применения формулы. | Input:85–108 |
| Specular без map keyword | RGB=`_SpecColor.rgb`; smoothness=`_Glossiness`, либо `MainTex.a * _GlossMapScale` при `_SMOOTHNESS_TEXTURE_ALBEDO_CHANNEL_A`. | Input:131–150 |
| Specular с `_SPECGLOSSMAP` | RGB=`SpecGlossMap.rgb` **без умножения на `_SpecColor`**. Smoothness=`SpecGlossMap.a * _GlossMapScale`, либо `MainTex.a * _GlossMapScale` при albedo-alpha keyword. | Input:134–141 |
| Metallic | С `_METALLICGLOSSMAP` metallic=map.R, smoothness=map.A×scale; albedo-alpha keyword заменяет только smoothness на MainTex.A×scale. Без map metallic=`_Metallic`, smoothness=`_Glossiness` либо MainTex.A×scale. | Input:153–173 |
| Alpha поверхности | При albedo-alpha smoothness keyword alpha=`_Color.a`; иначе MainTex.A×Color.A. Alpha не проходит RGB transfer. | Input:110–117 |
| Opaque output | Alpha-test выполняется только при `_ALPHATEST_ON`; premultiply только в соответствующей branch. Для opaque Forward output alpha **1**, даже если surface alpha0; это отличается от synthetic templates. | Core:249–262,317–324; CG:1000 |
| Occlusion | Map.G; target≥30: `1-strength + G*strength`; target<30: G без strength. | Input:119–129 |
| Emission | Ноль без `_EMISSION`, иначе EmissionMap.RGB×EmissionColor.RGB. | Input:193–199 |
| Parallax/detail | Другие подтверждённые функции, но вне предлагаемого первого slice; не включать их лишь по наличию сохранённого property. | Input:80–108,207–220,227–235 |

Smoothness→perceptual roughness=`1-smoothness`; academic roughness=его квадрат
(`BRDF:14–34`). В BRDF1 GGX roughness дополнительно имеет минимум0.002
(`BRDF:275–280`). Это не clamp исходного saved material property.

В specular setup energy conservation зависит от target/config:
target≥30 использует `max(specRGB)`; target<30 использует spec.R.
При defaults `UNITY_CONSERVE_ENERGY=1`, `...MONOCHROME=1` diffuseRGB=
albedoRGB×(1−specStrength). Overrides должны входить в variant manifest.
Metallic setup использует linear dielectric F0=0.04 и factor0.96×(1−metallic)
**только в linear branch**; gamma constants иные.
Anchors: `Utils:11–50`, `Config:14–20`, `CG:28–38`, `Core:193–243`.

Raw metadata `m_ColorSpace`, `[Gamma]` scalar annotation и сохранённый Color
не являются доказательством уже готового linear uniform. Нельзя добавлять
GammaToLinear ни «на всякий случай», ни второй раз после hardware sRGB sampling.
Предложенный first slice требует явных per-use encodings и Color value encoding.
Текущая выборка подтверждает raw values, а не все engine upload conversions.

## Normal packing: формулы известны, фактический режим ещё не установлен

`Input:203–205` вызывает **UnpackScaleNormal** из `Utils:100–147`.
Это важно: похожий `CG.UnpackNormalWithScale` не заменяет проверку call chain.

| Условие в matching Utils | Unpack до world normalization |
| --- | --- |
| `UNITY_NO_DXT5nm` | RGB×2−1; target≥30 масштабирует только XY; Z сохранён из B. |
| Иначе `UNITY_ASTC_NORMALMAP_ENCODING` | XY=(A,G)×2−1; Z=sqrt(1−saturate(X²+Y²)); **после** этого XY×bumpScale. |
| Иначе RG-or-AG | Сначала R←R×A, затем XY=(R,G)×2−1; target≥30 XY×bumpScale; **после** scale восстановить Z через sqrt/saturate. |

Режим зависит от подтверждённых platform/compiler defines и decoder contract.
RG/BC5 и AG/DXT5nm поддерживаются произведением R×A при правильных остальных
каналах; простая перестановка R/A не является общей формулой. Не добавлять
инверсию green по названию файла. Row orientation, UV reflection и tangent
handedness — отдельные, однократно применяемые преобразования.

В выбранных original material records все normal slots null и нет normal
keyword. Здесь **нет наблюдаемого normal payload**, поэтому режим установленной
карты нормалей остаётся blocker, даже при доступных matching формулах.
Compressed source format и decoder output нельзя объявлять final normal vector.

World normal получается из TBN и нормализуется в high path (`Core:115–138`).
Tangent/normal transform и знак `tangent.w * unity_WorldTransformParams.w`:
`Core:397–408`, `Utils:155–160`; default per-pixel orthonormalization выключена
(`Config:63–70`). Общая математическая TBN-проверка GPU002 не доказывает
тождественность этому конкретному Standard path.

## Чем первый light scenario отличается от Lambert

`Core:38–44` получает основной цвет из `_LightColor0.rgb`, направление из
`_WorldSpaceLightPos0.xyz`. BRDF получает view vector к камере, world normal,
diff/spec/smoothness, отдельные direct light и indirect diffuse/specular.
ForwardBase включает GI, attenuation, emission, fog и финальную opaque-alpha
операцию (`Core:266–312,428–447`). Runtime C# light fields не равны автоматически
готовым значениям этих uniforms; подробные blockers в [SDK_LIGHTING.md](SDK_LIGHTING.md).

Для **явно выбранной** BRDF1/linear/high/default-energy branch с specRGB=0,
indirectSpec=0, no fog/emission и attenuation1 остаётся
`diffRGB * (indirectDiffuse + lightRGB * DisneyDiffuse(nv,nl,lh,1-smoothness)*nl)`.
`nv=abs(N·V)`, `nl=saturate(N·L)`, `lh=saturate(L·normalize(L+V))`;
DisneyDiffuse описана в `BRDF:99–106`, итог — `235–315`.

При N=L=V множитель direct равен1. При N=(0,0,1),
L=V=(sqrt(3)/2,0,1/2), smoothness0, он равен **0.5479736328125**.
Lambert дал бы0.5. Разница9.5947265625% относится к direct multiplier этого
условного численного примера, **не к FPS, всему кадру или измерению оригинала**.
Поэтому ни specColor0, ни старый Lambert test не доказывают Standard parity.
BRDF2/3 имеют свои выражения; фактический выбор пока не подтверждён.

## Независимые численные references

[references.json](references.json) содержит29 authored cases без исходных texels:
ветви scalar/map/albedo-alpha, roughness/GGX floor, RGB/RG/AG/ASTC unpack и порядок
scale/Z, opaque alpha, green occlusion, energy conservation и oblique BRDF1 diffuse.
Все ожидаемые значения заданы явно; helper не импортирует production Rust/WGSL
и не исполняет Unity shader source.

```powershell
& ./docs/agents/agent-3/gpu008/verify.ps1
# Без локального source package (например, на машине reviewer):
& ./docs/agents/agent-3/gpu008/verify.ps1 -ReferencesOnly
```

CPU допуск1e-10 относится к double calculations, не к shader half/GPU pixels.
Full проверка также сравнивает size/SHA256 двух ZIP и18 файлов.
Helper ничего не скачивает и не распаковывает. Exact-source branch selection
в references — заданное условие, не обнаруженный runtime variant.
Original Unity golden/readback, shader compilation, Vulkan validation и
производительность **этим пакетом не проверены**. Production path не изменён.
