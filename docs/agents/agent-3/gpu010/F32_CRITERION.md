# GPU-010: отдельный f32 criterion до запуска GPU

Task: GPU-010. Base `40b5cb19de211301a79f7325bec31db36adb0a9fde892fa2242638f22c3df553`.
Дата: 11 декабря 2026. Этот preflight подготовлен независимо от shader/readback:
он не читает и не исполняет WGSL/Rust/GPU и не меняет root codec или oracle.

## Критерий

Для каждого из **34 active named components** каждого из28положительных cases:

```text
abs(gpu_f32 - independent_f64) <= 2e-5 + 3e-4 * abs(independent_f64)
```

`independent_f64` — сохранённое expected из GPU009 Decimal28 fixtures.
Параметры выбраны **до первого GPU readback**, по source arithmetic, conditioning
и независимому CPU sensitivity preflight. Они не получены из shader output.
GPU009 tolerance2e-10 не переносится на f32: он проверял другую арифметику.

Это критерий **конкретного фиксированного набора** и выбранного linear/high/
SpecularSetup/BRDF1/GGX/approxSmith/nonSwitch/highlightsON slice. Он не является
универсальным доказательством ошибок любой Vulkan реализации или новых inputs.
Новый case/branch требует отдельной проверки чувствительности. Никаких FPS,
original runtime или pixel/golden parity выводов из этого допуска нет.

Структурные проверки не используют numeric tolerance: exact count/length,
finite80words, canonical+0 в46inactive lanes, input immutability, tail/guard
sentinels проверяются точно. Неправильный wire и конечное, но неверное значение
BRDF — разные классы отказа. Любой case с nonfinite active output тоже failure.

## Почему f32 отличается от прежнего f64 oracle

Root VERSION1 ABI сначала проверяет f64 input, затем округляет22активных
скалярных input values в f32. После этого **нет** renormalization/clamps/basis
change. Unit directions могут уже не иметь squared length1. Повторный запуск
f64 `validate` на quantized directions был бы неверным этапом; независимое
Decimal-вычисление ниже исполняет только арифметику над этими rounded values.

Разделены три измерения:

1. **Input quantization:** Decimal28 formula на rounded inputs против GPU009
   expected на исходных inputs. Source decimal PI/INV_PI и прочие математические
   constants в этом сравнении прежние, чтобы отделить только input effect.
2. **Arithmetic/constant rounding:** явные f32 source-operation models против
   Decimal28 на тех же quantized inputs. Здесь PI/INV_PI/eps/floors также f32.
3. **Combined:** model output против исходного независимого GPU009 expected —
   именно такой reference target получает GPU harness, отдельно от модели.

Source PI=`3.14159265359f`, INV_PI=`0.31830988618f` округляются независимо,
не заменяются взаимно точными PI/1PI. `nv=abs(N·V)` не получает дополнительного
saturate; half direction использует source `rsqrt(max(.001,dot(L+V,L+V)))`.
Normal zero/near-opposite и roughness floor не подменены другими формулами.

## Обоснование запаса: чувствительность GGX

Наиболее чувствительное место — source
`d=(nh*a2-nh)*nh+1`, `D=INV_PI*a2/(d*d+1e-7)`.
Вычитание около1 теряет относительную точность маленького `d`; выражение
**нельзя** переписывать в более удобную формулу только ради совпадения чисел.
FMA может изменить последние биты, сохраняя исходные multiply/add зависимости.

Для fixed cases с `u=2^-24` first-order relative conditioning:

```text
abs(delta_D/D) from nh ≈ abs(4*nh*(a2-1)*d/(d²+1e-7))*abs(delta_nh)
abs(delta_D/D) from d  ≈ abs(2*d/(d²+1e-7))*abs(delta_d)
```

При консервативных sensitivity perturbations `abs(delta_nh)<=8u` и
`abs(delta_d)<=4u` максимум по28cases равен соответственно
`1.1916211038951399e-4` и `2.9790713789517247e-5`.
Их сумма≈`1.49e-4`, до округления остальных нескольких операций и передачи
ошибки в specular/RGB. Выбранный relative term3e-4 даёт дополнительный запас;
absolute term2e-5 покрывает близкие к нулю contributions, где relative-only
comparison не годится. These first-order estimates — **не формальный interval
proof** и не нормативная гарантия `inverseSqrt` конкретного driver.

Все28fixture normals после quantization осевые (один±1, остальные0), поэтому
`N·L`/`N·V` непосредственно выбирают input component, а не произвольную плохо
обусловленную сумму. Это свойство фиксированной sample, не общая гарантия для
новых нормалей. Input quantization оценивается отдельно, не прячется в `u`.

## Независимый preflight и его результаты

[independent-f32.ps1](independent-f32.ps1) содержит собственное CPU-ядро:
Decimal28 + Newton sqrt и explicit cast-to-single после отдельных операций.
Он не читает Rust implementation, shader, SPIR-V, device output или runtime.
Проверены six sensitivity models:

- отдельные f32 операции либо `MathF.FusedMultiplyAdd` для допустимых source
  multiply/add участков, включая dot/fd90/Fresnel/final RGB;
- каждый из этих двух вариантов с ideal-rounded f32 reciprocal sqrt и его
  representable shifts−2/0/+2ULP.

Эти samples позволяют оценить влияние FMA/rsqrt, **но не перечисляют все
legal compiler schedules и не утверждают normative±2ULP GPU accuracy**.
Actual GPU result проверяется независимо по выбранному критерию.

| CPU preflight measure | Max absolute error / location |
| --- | --- |
| Original Decimal vs stored GPU009 expected |0 по всем952components |
| Input quantization only |`0.00031272312298824545`, `grazing-both/visibility` |
| f32 arithmetic vs quantized Decimal |`0.0006284909617662038`, `roughness-near-floor-above/distribution` (separate ops, rsqrt−2ULP) |
| Combined vs original expected |`0.0006095404264669924`, тот же case/component/model |
| Worst fraction of proposed criterion |`0.10182801080913031` — запас≈9.82× |
| Max span across six models |`0.0006046295166015625`, `roughness-near-floor-above/distribution` |
| FMA-only span at unshifted rsqrt |`1.1920928955078125e-7`, `front-dielectric/rgb.x` |

Пример worst component: originalD=`19.886599683248733`, quantized-DecimalD=
`19.886618633784032`, nominal-f32D=`19.886594772338867`, model-minD=
`19.885990142822266`. Допустимый absolute error по выбранному критерию=
`0.005985979904974619`; reference scaleD здесь≈20, а не UNORM/LDR color.
Это **CPU predictions**, не actual GPU worst error: GPU results/driver и
observed worst case/component обязан отдельно зафиксировать Vulkan receipt.

[f32-preflight.json](f32-preflight.json) сохраняет все28 input records как
**28hex words каждого input112** с reserved0 и specular.w=smoothness,
34names, independent quantized-f64, nominal/fused models и min/max six models.
Это synthetic authored fixtures, не original texture payload и не новый DTO.
GPU harness должен записать/сверить фактически отправленные codec bytes;
preflight bits не заменяют факт device input.

## Повторение и provenance

```powershell
& ./docs/agents/agent-3/gpu010/independent-f32.ps1 `
  -OutputPath D:\UnturnedRust\agents\agent-3\outputs\gpu010-numeric-preflight.json
```

Без `OutputPath` helper печатает summary и ничего не записывает. Expected
fixture inventory/schema и canonical UTF-8/LF SHA256 закреплены до расчёта:
`b07a0babf2c81b6eae43a9f974da7aa454f270e76a6fb4c86cdaf042a801cb87`.
Он проверяет5точных source size/SHA по [GPU008 receipt](../gpu008/source-receipt.json).
Основной BRDF include SHA256:
`abed4236a788bf9a6e8ac05abf7206f32901e45f49059af2f4480a629b950054`.
Package — matching Unity2022.3.62f3/rev96770f904ca7; полный branch/source manifest —
[GPU009 SOURCE_MANIFEST](../gpu009/SOURCE_MANIFEST.md).

Формулы адаптированы из MIT Unity Built-in Shaders, Copyright(c)2016 Unity
Technologies; [полное сохранённое уведомление](../gpu008/UNITY-BUILTIN-SHADERS-LICENSE.txt).
Raw source/archive остаются в Agent3 cache на D. SDK Git, downloads, Cargo,
Unity/game, GPU, performance и original golden этим preflight не запускались.
