# GPU-011: общий kernel и координаты raster wrapper

Статический review до первого GPU readback; actual GPU/SPIR-V результаты
записываются отдельно. Этот документ не является original/runtime parity.

## Сохранение принятой арифметики

Из принятого `brdf_probe.wgsl` на базе
`93bd0bd48466f07117c967902ac4d1e060051df25360f51bdc296d330e47bd44`
в `brdf_shared.wgsl` перенесены `ProbeInput`, `ProbeOutput`, две независимые
source-константы, `pow5`, арифметика BRDF1 и все присваивания trace.
Функция `evaluate_brdf(ProbeInput) -> ProbeOutput` возвращает тот же trace.
Wrapper compute сохраняет header/version/count/reserved checks перед чтением
storage; вместо inline тела записывает `evaluate_brdf(input)`.

Сравнение с `git show 93bd0bd:crates/client/src/renderer/brdf_probe.wgsl`
после нормализации CRLF→LF подтвердило точное совпадение:

- constants/`pow5` от комментария `Preserve the two independent source decimal
  literals` до compute entry;
- 83 строк body от `Inputs have already passed f64 policy` до последнего
  присваивания `trace.fields[19]`, включая comments/whitespace.

Изменились только границы функции и финальная операция: `return trace`
в kernel, `outputs[index] = evaluate_brdf(input)` в compute wrapper.
Disney/specular0, источник PI/INV_PI, rsqrt floor, GGX cancellation expression,
approx-Smith epsilon, Fresnel cosine, grouping final RGB не переписаны.
Это source-operation preservation, а не утверждение о совпадении driver ISA
или FMA schedule после function extraction. Принятый compute остаётся regression.

SHA-256 canonical LF UTF-8 исходников до compilation/readback:

| Файл | SHA-256 |
| --- | --- |
| `brdf_shared.wgsl` | `d217820d67f0e4c4a58337a291f45dc2d39002dc819e48a2f6bcc7dfe4c1ea95` |
| `brdf_probe.wgsl` | `5472751b824f771f8cfff609d12cd2d8bedb485de9ee5a06306ba6c0ed47fd94` |
| `brdf_raster.wgsl` | `3e710121db77608d2c83e279445089d2f54d7801756295916350aab2eb687421` |

MIT notice Unity2016 сохранён в shared source и в прежнем
`gpu008/UNITY-BUILTIN-SHADERS-LICENSE.txt`; source/branch manifest GPU009 прежний.

## Память и границы shader stages

Host uniform binding0: column-major view-projection matrix bytes0..63;
eye64, linear albedo80, specular RGB/smoothness96, light direction112,
direct linear RGB128, explicit indirect diffuse144. Каждый последующий slot —
vec4/f32/16bytes, итог160bytes. Albedo поступает **до** kernel energy conservation.
Vertex stride24: position float3 offset0 и authored normal float3 offset12.
Push constant16: diagnostic mode и3zero reserved words.

VS вычисляет только `view_projection * vec4(position,1)` и передаёт worldP/N
с `@interpolate(perspective, center)`. Нормализации в vertex stage нет.
FS нормализует интерполированную N и `(eye-interpolatedP)`, затем использует
общий BRDF kernel. Diagnostic modes1/2/3 выводят P/unitN/unitV; mode0 —
`trace.fields[18].xyz`. Все passes возвращают alpha1; нет discard, clamp,
гамма-преобразования, текстур или tone mapping. Finite/geometry validation
принадлежит CPU preallocation checks, а не скрытой shader fallback policy.

## Компилятор и единственное Y отражение

`Cargo.lock:1113–1114` фиксирует `naga 27.0.3`. Build uses WGSL parse,
all validation flags, PUSH_CONSTANT capability и `spv::Options::default()`;
наши wrappers содержат только f32, не f16/enable directives. Options читаются
из собственного Agent3 cargo registry, без загрузки другой версии:

`D:\UnturnedRust\agents\agent-3\cargo-home\registry\src\index.crates.io-1949cf8c6b5b557f\naga-27.0.3\`.

`src/back/spv/mod.rs:877–900`:

- flags=`ADJUST_COORDINATE_SPACE | LABEL_VARYINGS | CLAMP_FRAG_DEPTH`;
- DEBUG добавляется только при `cfg!(debug_assertions)` самой Naga;
- SPIR-V version1.0, default binding map/bounds-check policies;
- `use_storage_input_output_16=true` — default option, не использование f16
  этим shader и не запрос Float16 feature.

`mod.rs:790–793` описывает Y flip только BuiltIn::Position output.
`block.rs:240–246` вызывает epilogue только для этого output; `block.rs:156–181`
обращается к component1 и выполняет FNegate. Нет Z reflection или изменения
передаваемых worldP/N. С положительным viewport host mapping должен применять
`screenY=(1-clipY/clipW)*height/2`, единственное Y отражение. Matrix WGSL не
отражается дополнительно. Положительные fixtures должны отдельно проверить
это асимметрией, а actual uploaded matrix фиксируется в numeric receipt.

SHA-256 прочитанных Naga source bytes:

| Файл | SHA-256 |
| --- | --- |
| `src/back/spv/mod.rs` | `20ab263c44ce41ebc39b5fe120116cd42b8543fa0471e60b8344e39c15834fe1` |
| `src/back/spv/block.rs` | `7fbe28ab6679070d8960201c97890f2f69d80dc1105eae1a992a5b82f4490d35` |

Наличие/значение DEBUG у конкретного binary не выводится по имени Cargo profile;
compiled SPIR-V hash необходимо измерять отдельно. Exact top-left/subpixel
edge matching, universal f32/FMA error bound и фактический driver ISA этим
статическим review не установлены.

## CPU reflection первого release SPIR-V, до GPU

После выполненной ведущим release-сборки прочитаны generated bytes из собственного
`target/release/build/native-client-98f1348517c89db1/out`. Это не GPU запуск.
Простой проход по checked SPIR-V instruction word counts дал:

| Entry | Bytes | SPIR-V | Float widths | OpCapability | OpFNegate count |
| --- | ---: | --- | --- | --- | ---: |
| raster `vs_main` | 6244 | 1.0 | только32 | толькоShader(1) | 1 |
| raster `fs_main` | 7116 | 1.0 | только32 | толькоShader(1) | 0 |
| compute `cs_main` | 6180 | 1.0 | только32 | толькоShader(1) | 0 |

`OpMemberDecorate Offset` для raster uniform:0/64/80/96/112/128/144,
для push constant:0/4/8/12. Это согласуется с указанной layout.
В этих release modules `OpName` count0. Единственный vertex FNegate согласуется
с указанным Naga Y epilogue; какой-либо shader Z flip в исходнике отсутствует.
Типов Float16 и соответствующих capabilities нет. Точный SPIR-V hash именно
test build/readback необходимо записать отдельно: release/test profile или
DEBUG flags могут изменить binary, не меняя выбранную арифметику.

SHA-256 именно этих первых **release**, не будущих test/CI modules:

| Файл | SHA-256 |
| --- | --- |
| `brdf_raster_vs_main.spv` | `34d2ddf52192f9da959e0fc110a10e84c34452cca2f130c90fcea48a5291c670` |
| `brdf_raster_fs_main.spv` | `c7e8ae7e05de0f2e13a79347ec09f124e3f7a30c06ff8b45d65252554a63d117` |
| `brdf_probe_cs_main.spv` | `1196a1957384bc7784f207cfbc2710fd18910548d5638035da36041a90e488c7` |
