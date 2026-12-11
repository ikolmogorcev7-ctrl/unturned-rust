# GPU-009: независимые численные fixtures

Task: GPU-009. База `58f7bf7b5e1a3b274475b69a9151ce8644723edadd54b9a315d7e4e78ef031a7`.
Дата: 11 декабря 2026. Это authored CPU reference для выбранной source branch,
не оригинальный кадр, не material DTO и не доказательство Unity/Vulkan parity.

## Независимость расчёта

[independent-reference.ps1](independent-reference.ps1) использует отдельное ядро
на `System.Decimal` (до28значащих десятичных цифр), собственный Newton square
root с десятичной арифметикой и таблицу аналитически заданных входов.
Создатель fixtures **не читал и не запускал Rust BRDF implementation**.
Скрипт не загружает Rust/WGSL, не вызывает Cargo/Unity/игру и не использует
результат Rust для вычисления expected.

`fixtures.json` получен этим независимым расчётом. JSON содержит28cases,
20trace fields/34scalar components на случай, всего952checked terms.
Вектора представлены поданными f64-числами; их shortest-roundtrip decimal
strings переводятся в Decimal. Финальные Decimal-результаты округляются в
f64 лишь при записи JSON. Задан double-precision mathematical reference,
**не** побитовая эмуляция source `half`, `float`, `rsqrt`, FMA или device shader.

Таблица не является случайной выборкой: front/oblique/grazing, backlight,
отрицательный N·V, opposite/near-opposite L/V, zero/colored terms, smoothness0/1,
roughness по обе стороны floor, яркости16 и source dot clamps заданы явно.

## Source/provenance и выбранные условия

Использованы только matching Unity2022.3.62f3 built-in includes из GPU008.
Происхождение/ZIP SHA/license:
[source-receipt.json](../gpu008/source-receipt.json),
[official release page](https://unity.com/releases/editor/whats-new/2022.3.62f3),
[MIT notice](../gpu008/UNITY-BUILTIN-SHADERS-LICENSE.txt).
Архив и исходные cginc остаются локально на D; в Git этих payload нет.

| Source file | SHA-256 | Используемые anchors |
| --- | --- | --- |
| `UnityStandardBRDF.cginc` | `abed4236a788bf9a6e8ac05abf7206f32901e45f49059af2f4480a629b950054` | 14–34 roughness;80–85 Schlick;99–106 Disney;131–168 active SmithJoint approximation/GGX;211–215 SafeNormalize;235–315 BRDF1 |
| `UnityStandardUtils.cginc` | `933ebc67abe331d2120397b50323af034a2c8324db91505bbba140d4245f1dcc` | 11–32 SpecularStrength/default monochrome energy conservation |
| `UnityCG.cginc` | `44719b29ed7d8ecd513d123e415e8cec4814ef4944194529be8f1b5cda4503ad` | 6/9 PI/INV_PI source literals;1000 opaque alpha1 |
| `UnityStandardCore.cginc` | `65cf62e69685f2de67a4b5c0c9dc890c7c3971da9cb65273aca2b674d7628328` | 193–207 SpecularSetup;317–324 OutputForward |
| `UnityStandardConfig.cginc` | `b859bce770fa777cb7e0c01692c81e4534c525a07da6cf1032ca5a9f948d7169` | 14–20 conserve-energy defaults;59–61 GGX default |

Условия вычисления: `BRDF1_Unity_PBS`, linear/specular/opaque, target≥30,
`UNITY_BRDF_GGX=1`, `UNITY_CONSERVE_ENERGY=1`,
`UNITY_CONSERVE_ENERGY_MONOCHROME=1`, highlights enabled,
`UNITY_HANDLE_CORRECTLY_NEGATIVE_NDOTV=0`, non-Switch epsilon,
active approximate SmithJoint branch (`#if 0` exact-sqrt branch не выбирается).
Указанные defines — **выбор oracle scenario**, не обнаруженный installed variant.

`UNITY_PI=3.14159265359`, `UNITY_INV_PI=0.31830988618` подняты как отдельные
десятичные source literals; не заменены на математический PI/его reciprocal.
Source `f`-suffix округление в float здесь не эмулируется. Half vector:
`(L+V)/sqrt(max(0.001, dot(L+V,L+V)))`, а не безусловный normalize.
При exact opposite L/V он нулевой; near-opposite case проверяет floor0.001.

Inputs `albedo`/`specular` уже в linear domain. Diffuse color вычисляется как
albedo×(1−max(specularRGB)); material sampling/default resolution остаётся
вне этого расчёта. BRDF получает прямой lightRGB и явно заданный уже resolved
indirectDiffuse. IndirectSpecular=0; attenuation1; no shadows/fog/probes/lightmaps/
normal map/emission/detail/parallax — условия этого контролируемого сценария,
не утверждение об оригинальной игре. Alpha output1. RGB не ограничивается LDR1.

## Входная политика и source clamps

Допустимы только finite vectors/colors/scalars. N/L/V должны иметь squared
length с отклонением≤1e-12 от1; скрытой нормализации нет. Albedo/specular RGB
и smoothness находятся в[0,1], direct/indirect RGB — в[0,16]. Это явно выбранная
**oracle validation policy**, не доказанная универсальная Unity input policy.
Rust tests отдельно проверяют отказы nonfinite/out-of-range/неединичных inputs.

После валидации применяются только source operations: N·L/N·H/L·H saturate;
N·V берётся через abs **без** saturate; roughness=max((1−smoothness)²,0.002).
Тест `unit-roundoff-positive-dot-clamp` допускает small unit roundoff и показывает
различие между saturate и abs. Тест `small-negative-ndotl-clamp` проверяет
отрицательный dot без недопустимой нормали. Fresnel остаётся цветным, zero
specular подавляет specularTerm, но не удаляет Disney diffuse/view dependence.

## Сопоставление с GPU008

- `front-specular0-gpu008`: Disney1, direct multiplier1, roughness1;
  соответствует GPU008 `brdf1-front-spec0`.
- `oblique-specular0-gpu008`: N=(0,0,1), L=V=(sqrt(3)/2,0,1/2), smoothness0;
  Disney=`1.095947265625`, direct multiplier=`0.5479736328125`;
  соответствует GPU008 `brdf1-oblique-spec0-not-lambert`.
  Для albedo[.8,.4,.2] и белого direct света итоговый RGB
  `[0.43837890625,0.219189453125,0.1095947265625]`, а не Lambert[.4,.2,.1].
- SpecularSetup с albedo[.8,.4,.2], specular[.1,.2,.3] даёт factor.7 и
  diffuseColor[.56,.28,.14], как GPU008 `specular-monochrome-energy`.
  Это первый шаг полного нового расчёта, а не весь BRDF.

## Команды и фактические результаты

```powershell
# Пересчитать stored expected из независимого authored catalog:
& ./docs/agents/agent-3/gpu009/independent-reference.ps1 -Generate
# Проверить catalog inputs, expected и5точных source size/SHA:
& ./docs/agents/agent-3/gpu009/independent-reference.ps1
# Численная проверка на машине без локального Unity ZIP:
& ./docs/agents/agent-3/gpu009/independent-reference.ps1 -SkipSourceHashes
```

Выполнены generate/default/SkipSourceHashes:28cases/952terms PASS,
stored-vs-independent recalculation max absolute/scaled error0.
Default проверил5source size/SHA. Это самопроверка независимой таблицы;
Rust-vs-fixtures error фиксируется отдельно root-тестами и итоговым GPU009 report.

Проверены негативные copies в Agent3 temp на D: изменение input albedo и
изменение expected Disney term получили ожидаемые rejection. Header schema,
count/order/ids, input/expected keys/shapes и fixed tolerance проверяются.
Numeric acceptance: `abs(actual−expected) ≤ 2e-10 + 2e-10×abs(expected)`.
Это CPU mathematical tolerance; будущий GPU tolerance ещё должен быть выбран
с учётом float/half/device/output representation, не заимствован автоматически.

В ходе написания helper были исправлены собственные ошибки: decimal parse
shortest-roundtrip exponent требовал NumberStyles.Float; strict-mode enumeration
count потребовал явного array wrapper. Это не Rust/GPU ошибки. Никаких
сборок/GPU tests/source game/Editor/golden/performance здесь не запускалось.
