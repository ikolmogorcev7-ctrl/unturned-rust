# BRDF-PROBE-001: controlled numeric Vulkan protocol, version1

Владелец — ведущий. Это test-only batch protocol рядом с GPU009 oracle, не
MaterialScene/asset DTO и не подключение игрового shader. Существующие scene,
lighting и camera contracts сохраняются для последующей production интеграции.
Здесь N/L/V и resolved linear values передаются явно для проверки математики.

Root codec: `client/src/renderer/brdf_probe_contract.rs` под cfg(test).
Входная политика переиспользует GPU009 `validate`; затем явное f64→f32 rounding.
После него нет renormalization, coordinate reflection или clamps. Ошибка от
quantization и GPU arithmetic требует отдельного численного допуска в GPU010.

Header — отдельные16bytes push constants: u32LE count,version1,0,0. Count1..64;
workgroup64. Descriptor0 — readonly storage inputs, descriptor1 — write storage
outputs. Input stride112bytes: семь vec4f32 в порядке N.xyz0, L.xyz0, V.xyz0,
albedo.xyz0, specular.xyz+smoothness, lightRGB.xyz0, indirectDiffuse.xyz0.
Максимальные размеры7168input/20480output bytes; бюджеты до allocations.

Output stride320bytes:20vec4 в точном Trace declaration order GPU009:

| Slot | Field | Active lanes |
| --- | --- | --- |
|0|half_direction|xyz|
|1|one_minus_reflectivity|x|
|2|diffuse_color|xyz|
|3|perceptual_roughness|x|
|4|roughness|x|
|5|nv|x|
|6|nl|x|
|7|nh|x|
|8|lh|x|
|9|disney_diffuse|x|
|10|diffuse_term|x|
|11|visibility|x|
|12|distribution|x|
|13|fresnel|xyz|
|14|specular_term|x|
|15|direct_diffuse|xyz|
|16|direct_specular|xyz|
|17|indirect|xyz|
|18|rgb|xyz|
|19|alpha|x|

Все80words должны быть finite,46inactive lanes имеют canonical zero bits;
active signed zero разрешён. Exact byte length обязателен; trailing/truncated
payload не принимается. Decoder проверяет весь payload до output allocation
и возвращает34named active components. Структурная валидность не подтверждает
правильность BRDF. Никакой HDR clamp/тонмаппинг/UNORM conversion не выполняется.
GPU010 должен подтвердить math по independent expected и отдельному tolerance.

Compute queue/features/limits, storage usage/barriers, fences и host memory
flush/invalidate принадлежат Vulkan harness. Codec не выполняет Vulkan или
unsafe casts. Tests root проверяют wire, rounding, весь набор reserved/finite
lanes, bounds/max batch и28independent cases только как protocol data.
Original shader variant, textures/defaults/sampling, runtime lighting/golden,
SH/probes/shadows/half emulation и FPS остаются вне этого controlled slice.
