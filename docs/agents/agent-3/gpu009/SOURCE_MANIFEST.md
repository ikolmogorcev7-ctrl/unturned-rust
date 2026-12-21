# GPU-009: точный source/branch manifest BRDF1

Task: GPU-009. Source review базы
`58f7bf7b5e1a3b274475b69a9151ce8644723edadd54b9a315d7e4e78ef031a7`,
11 декабря 2026. Это математический oracle выбранной ветви, не исполнение
установленного compiled shader и не подтверждение original Tutorial lighting.

## Происхождение и условия использования

Использованы уже сохранённые GPU008 matching sources **Unity2022.3.62f3**,
changeset **96770f904ca7**, из Agent3 cache на D. В GPU009 ничего не скачивалось,
SDK Git не читался, Unity Editor/игра/compiler/GPU этим review не запускались.
Official origin: [страница выпуска](https://unity.com/releases/editor/whats-new/2022.3.62f3)
→ [Shaders ZIP](https://download.unity3d.com/download_unity/96770f904ca7/builtin_shaders-2022.3.62f3.zip).
ZIP outer SHA256`e2f98242a6ca7edc2c581e761ab7cc0dc6feca6572d0c1ab765e4d6a9adb9a31`,
inner SHA256`c2f5d4a2915a8db7994e77c41decae046bfa4c28c1e91d9305519195af54afde`.
Все original source bytes остаются локально. Полный package receipt —
[GPU008 source-receipt.json](../gpu008/source-receipt.json).

Лицензия package — MIT, Copyright (c) 2016 Unity Technologies.
[Сохранённое уведомление](../gpu008/UNITY-BUILTIN-SHADERS-LICENSE.txt) применяется
к производным формулам этого oracle; это не лицензия оригинальных ассетов.
SHA256 notice:`9ce7cf0c6902bea1d3919d78c20ef28fb052b545fecace901e4d98e8c2bcf4ce`.

Прочитанные и повторно хешированные файлы (пути относительно `CGIncludes/`):

| Файл | Bytes | SHA-256 |
| --- | ---: | --- |
| `UnityStandardBRDF.cginc` | 17812 | `abed4236a788bf9a6e8ac05abf7206f32901e45f49059af2f4480a629b950054` |
| `UnityStandardUtils.cginc` | 10616 | `933ebc67abe331d2120397b50323af034a2c8324db91505bbba140d4245f1dcc` |
| `UnityStandardCore.cginc` | 24557 | `65cf62e69685f2de67a4b5c0c9dc890c7c3971da9cb65273aca2b674d7628328` |
| `UnityStandardConfig.cginc` | 3910 | `b859bce770fa777cb7e0c01692c81e4534c525a07da6cf1032ca5a9f948d7169` |
| `UnityPBSLighting.cginc` | 7939 | `b861bed9897b1fbf1a4907b0780899ade387bffba0783767c818c0e7587ba1db` |
| `UnityCG.cginc` | 45352 | `44719b29ed7d8ecd513d123e415e8cec4814ef4944194529be8f1b5cda4503ad` |
| `UnityLightingCommon.cginc` | 1389 | `a45068637ed7dccd9f9114d1c4fd8fc6d5e57107aa2c1dffdf161cb5f9f5992a` |
| `HLSLSupport.cginc` | 51851 | `dba953e040b60669e0af83a08647bb858c663b0f1cab3505fd37a30a5e2cfafa` |

Далее `BRDF`, `Utils`, `Core`, `Config`, `PBS`, `CG` обозначают именно эти
version-pinned файлы. Номера строк относятся к неизменённым source bytes.

## Выбранная ветвь

| Выбор | Значение и доказательство |
| --- | --- |
| BRDF dispatch | `UNITY_BRDF_PBS=BRDF1_Unity_PBS`, high target≥30, `UNITY_PBS_USE_BRDF1` определён, BRDF2/3 и `SHADER_TARGET_SURFACE_ANALYSIS` не выбраны (`PBS:14–26`). Не предполагаем, что установленный игрок выбрал эту ветвь. |
| Workflow | Specular setup: RGB specColor и smoothness уже разрешены из source properties; albedo уже linear (`Core:193–207`). Texture sampling/default resolution в oracle не входят. |
| Energy conservation | `UNITY_CONSERVE_ENERGY=1`, `UNITY_CONSERVE_ENERGY_MONOCHROME=1` (`Config:14–20`); high target SpecularStrength=max(specRGB), не только R (`Utils:11–32`). |
| Distribution | `UNITY_BRDF_GGX=1` (`Config:59–61`); не Beckmann/BlinnPhong. |
| Visibility | Активная approximation под `#else` в `SmithJointGGXVisibilityTerm`; formulation со sqrt находится под `#if 0` и не исполняется (`BRDF:130–160`). |
| Platform epsilon | `SHADER_API_SWITCH` не определён: epsilon visibility=`1e-5`, не `UNITY_HALF_MIN` (`BRDF:154–158`). Это явно выбранное условие. |
| Color space | `UNITY_COLORSPACE_GAMMA` не определён; не применяется gamma sqrt specularTerm (`BRDF:289–291`) и gamma surfaceReduction. RGB inputs уже linear. |
| Specular highlights | `_SPECULARHIGHLIGHTS_OFF` не определён (`BRDF:295–297`), но source `any(specColor)` guard сохранён (`308`). |
| NdotV | `UNITY_HANDLE_CORRECTLY_NEGATIVE_NDOTV=0` в теле функции: nv=abs(N·V), а не saturation, flip normal или rejection back-facing V (`BRDF:248–259`). |
| Opaque | `_ALPHATEST_ON`, `_ALPHABLEND_ON`, `_ALPHAPREMULTIPLY_ON` не определены. Нет clip/premultiply; output alpha1 (`Core:251–262,317–324`, `CG:1000`). |
| Geometry | N/L/V — явно заданные unit vectors одного world-space basis. V направлен к камере, L — к свету. Это вход после source normal/view setup; normal maps и TBN не вычисляются. |
| Light/environment | Direct linear lightRGB уже имеет выбранную attenuation1; indirectDiffuse задан явно как irradiance/input BRDF. `gi.specular=0`. Никаких SH/probe/lightmap/cookie/shadow/fog/emission данных oracle не восстанавливает. |

No shadows/fog/probes/lightmaps/normal map/indirect-specular — границы
**контролируемого сценария**. Это не assertion, что эти функции выключены
в оригинальной игре. Выбор ForwardBase-inspired input не переносит целиком
`fragForwardBaseInternal` (`Core:428–447`) или его GI resolution.

## Точные математические операции

1. `q=1-max(specRGB)`, `diffColor=albedo*q`. Это source monochrome energy
   conservation. Colored specular уменьшает все diffuse каналы одинаково;
   выражение `albedo*(1-specRGB)` принадлежит другой ветви (`Utils:23–32`).
2. `p=1-smoothness`; `r=p²`; GGX `a=max(r,0.002)` (`BRDF:14–34,275–280`).
   Floor относится к roughness, не к smoothness и не к perceptual roughness.
3. `S=L+V`; `H=S/sqrt(max(0.001,S·S))` (`BRDF:211–214,240`). Это **не** обычный
   normalize с zero fallback: при почти противоположных L/V длина H может быть
   меньше1, а при точно противоположных H=0. Величина0.001 — squared-length floor.
4. `nv=abs(N·V)`; `nl=saturate(N·L)`, `nh=saturate(N·H)`,
   `lh=saturate(L·H)` (`BRDF:259–266`). Дополнительный computed `lv` не участвует
   в результате выбранной функции. Не подменять Fresnel cosine на nv.
5. `fd90=0.5+2*lh²*p`; Disney scatter=
   `(1+(fd90-1)*(1-nl)^5)*(1+(fd90-1)*(1-nv)^5)`;
   `diffuseTerm=scatter*nl` (`BRDF:99–106,269`).
6. `lambdaV=nl*(nv*(1-a)+a)`;
   `lambdaL=nv*(nl*(1-a)+a)`;
   `visibility=0.5/(lambdaV+lambdaL+1e-5)` (`BRDF:149–158`).
7. `a2=a²`; `d=(nh*a2-nh)*nh+1`;
   `distribution=INV_PI*a2/(d²+1e-7)` (`BRDF:163–168`). Не удалять epsilon
   и не заменять active visibility более физически точной формулой.
8. `specularTerm=max(0,visibility*distribution*PI*nl)`, затем multiplication
   на0, если specRGB целиком0 (`BRDF:287–308`). FresnelRGB=
   `specRGB+(1-specRGB)*(1-lh)^5` (`81–85`).
9. `directDiffuse=diffColor*lightRGB*diffuseTerm`;
   `directSpecular=specularTerm*lightRGB*FresnelRGB`;
   `indirectDiffuse=diffColor*indirectDiffuseInput`;
   `RGB=directDiffuse+directSpecular+indirectDiffuse`, alpha1 (`BRDF:311–315`).
   В исходнике diffuse direct/indirect складываются до multiplication diffColor;
   f64 decomposition может менять только последние rounding bits, не формулу.

Оставшиеся source intermediates surfaceReduction/grazingTerm/FresnelLerp
умножаются на `gi.specular=0`. Поэтому они не добавляют цвет выбранному slice.
IndirectDiffuse input — уже разрешённое значение BRDF, не raw три ambient colors
из LevelLighting и не выполненный на CPU GI/occlusion evaluation.

**Константы/precision:** `CG:6/9` задают decimal literals
PI=`3.14159265359f`, INV_PI=`0.31830988618f`. Oracle поднимает эти десятичные
значения в f64; PI и INV_PI сохраняются отдельно. Это не symbolic reciprocal
и не попытка симулировать f32/half rounding, fused multiply-add, rsqrt hardware
или shader precision. Будущий GPU tolerance надо выбирать отдельно по readback.
Не делить весь diffuse ещё раз на pi: выбранный BRDF1 уже содержит source
исторический pi scaling specularTerm (`BRDF:272–287`).

## Validation policy oracle и source clamps

Разрешены только finite unit N/L/V, albedo/specRGB в[0,1], smoothness в[0,1],
direct/indirect RGB в[0,16]. Допуск squared length: `abs(dot(X,X)-1)<=1e-12`
для каждого N/L/V, без неявной нормализации. Не-unit/zero directions, NaN/±Inf и значения вне этих диапазонов
отклоняются, а не исправляются молча. Эти диапазоны — выбранная bounded
**oracle policy**, не утверждение, что source shader выполняет такие проверки.

Source clamps остаются именно указанными выше: dot saturate, SafeNormalize
squared-length floor, GGX roughness floor, nonnegative specularTerm и spec0 guard.
Суммарный HDR RGB **не** ограничивается1, не проходит gamma/tone mapping.
При backlight nl=0 direct terms исчезают, но explicit indirectDiffuse сохраняется.
При spec0 обнуляется direct specular, но **Disney diffuse не становится
автоматически Lambert**. В BRDF1 он зависит от V и при smoothness0.

## Связь с GPU008 и следующий минимальный контракт ведущему

GPU008 scalar cases `brdf1-front-spec0` и `brdf1-oblique-spec0-not-lambert`
сохраняются: front diffuseTerm1; при nv=nl=0.5, lh=1, p=1 —
scatter1.095947265625 и diffuseTerm0.5479736328125. Energy case
specRGB=(0.1,0.2,0.3), albedo=(0.8,0.4,0.2) даёт
q0.7/diffColor(0.56,0.28,0.14). GGX floor cases p/r также согласованы с GPU008.
Это scalar compatibility, не GPU pixel comparison и не original golden.

Для будущего controlled GPU сравнения ведущему достаточно утвердить:

- отдельный versioned executable template/branch manifest и те же resolved
  linear albedo/specRGB/smoothness plus N/L/V/direct/indirect inputs;
- precise N/V/L basis/normalization и camera eye через существующий runtime
  frame input; копия camera/MaterialScene в новом DTO не нужна;
- выбранный float shader output/readback format и abs+relative tolerance,
  диагностические промежуточные outputs при необходимости; сначала без
  gamma/LDR saturation, чтобы сохранить различия при HDR/grazing;
- typed effective texture/default/sampling resolution лишь после отдельного
  prerequisite ведущего, не считать null OcclusionMap белым по догадке;
- explicit unsupported features и aggregate budgets/static upload/recreate
  проверки при подключении GPU; существующие unlit/Lambert/legacy пути сохранять.

Original Standard parity дополнительно требует identity-pinned installed
compiled pass/LOD/platform/BRDF manifest, source material sampling/defaults и
engine light/ambient-SH resolution plus reproducible original golden.
GPU009 не выводит эти отсутствующие факты из выбранного mathematical branch,
не меняет shared DTO и не закрывает GPU-005.
