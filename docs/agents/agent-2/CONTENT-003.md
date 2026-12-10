# CONTENT-003: авторские mesh channels

Task: CONTENT-003. Агент №2, 10 декабря 2026.
База: `f8c5b292a60f4362987860a2d9af6b9b3d702dd2b61d3674e0ada9dc23cf566b`.
Source validation head: `770f63471edf4bab4601c6dc3a12669771fecc48d4fe324995fe48f963caf45c`.
Новый [draft PR6](https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/6)
содержит exact final head и результаты CI; принятие/слияние выполняет ведущий.

## Данные и пространства

`bundle::ImportedPrimitive.authored: Arc<ImportedVertexChannels>` разделяет
один набор каналов между material submeshes. `VertexAttribute` содержит
`dimension: usize` и vertex-major `values: Vec<f32>`; tangent, UV0, UV1 и color
представлены отдельными `Option<VertexAttribute>`. UV/color сохраняют все
1–4 компонента, включая RGB без придуманной alpha, extended UV и signed zero.
Это decoded authored floats, а не сохранение исходного encoded bitstream.

Raw tangent XYZ/W остаётся mesh-local; UV/color сохраняются без изменения.
`prefab_tangents: Option<Vec<[f32;4]>>` хранит derived XYZ/W в том же Unity
prefab-space, что `positions`/`normals`: descendant hierarchy и retained root
scale уже применены, root position/rotation заменяет будущий map placement.
Отсутствие normals сохраняет raw tangent, но оставляет derived frame `None`.

Для linear transform `M`: `N'=normalize(M^-T N)`,
`T'=normalize(MT-N'*dot(N',MT))`, `w'=w*sign(det M)`.
Вычисления directions и повторная ортогонализация выполняются в f64;
вырожденность проверяется относительно длины tangent, без world-scale epsilon.
Finite ненулевой W сохраняет исходную величину, determinant sign применяется
один раз. Нулевые/неfinite directions, неверные counts/dimensions и singular
tangent transform возвращают ошибку. Normals для legacy preview вычисляются
прежним `NormalTransform`, чтобы не менять существующие baked colors.

Legacy `uv`/`colors` остаются отдельными массивами: missing UV0 даёт нули,
missing color/components — единицы. Эти fallback не становятся authored data.
Native Z reflection, triangle winding и legacy UV V reflection остаются на
существующем preview этапе; channel adapter их повторно не выполняет.

## Preflight и бюджеты

Зависимость остаётся `unity-rs-core = 0.6.3`. Для packed Mesh нужен preflight
до fixed-layout decoder: одного post-decode лимита недостаточно для проверки
объявленных packed item counts до распаковки/выделения массивов. Проверяются
packed counts/bit sizes/buffers, resident channels, submesh ranges и суммарные
expanded indices, а также консервативная numeric allocation estimate.

TypeTree должен соответствовать проверенному layout: Unity `2022.3.62f3`,
platform `19`, fingerprint
`b6dd59db0636cce1bf62d56151fb50f3a2fc52c26c8788e6cbcd097f22e296f4`.
Layout сверялся с core SHA-256
`a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf`.
Fingerprint включает layout/version/platform metadata и версию dependency;
его allowlist не пополняется автоматически из входного файла. Неизвестный
layout явно отвергается до decoder и требует отдельного аудита.

Mesh object ограничен 32 MiB; decoded/output numeric arrays — 64 MiB на чтение.
Общий logical decoded counter на prefab включает render и collider meshes:
64 MiB. Retained render geometry ограничена 32 MiB на prefab до submesh copies:
raw/derived payload, indices, legacy arrays, Arc/primitive headers, имена и
material strings. Collision storage сохраняет отдельные прежние count caps.
Authored payload считается один раз благодаря Arc; данные materials/texture IDs
учтены резервом, bundle revision ограничен 128 bytes, texture ID — 256 bytes.
Это logical budgets, не точное ограничение RSS/allocator peak. Существующий
UnityFS/LZMA spool ограничен 2 GiB decoded storage на выбранном scratch-диске.

## Проверки — локальные результаты PASS

Все команды выполняются из назначенного checkout через Agent2 runtime на D:

```powershell
.\tools\dev.ps1 -Agent 2 -EnvironmentProbe
.\tools\dev.ps1 -Agent 2 -CargoArgs @('fmt','--all','--','--check')
.\tools\dev.ps1 -Agent 2 -CargoArgs @('clippy','--workspace','--all-targets','--locked','--','-D','warnings')
.\tools\dev.ps1 -Agent 2 -CargoArgs @('test','--workspace','--locked')
.\tools\dev.ps1 -Agent 2 -CargoArgs @('test','-p','native-assets','--no-default-features','--lib','--locked')
.\tools\dev.ps1 -Agent 2 -CargoArgs @('build','--release','--workspace','--locked')
$env:UNTURNED_ORIGINAL_ROOT = 'D:\SteamLibrary\steamapps\common\Unturned'
$env:UNTURNED_CHANNEL_REPORT_NAME = 'content-003-original-channels-rerun.json'
.\tools\dev.ps1 -Agent 2 -CargoArgs @('test','-p','native-assets','--test','tutorial_channels','--locked','--','--ignored','--test-threads=1')
```

Synthetic checks: present/absent, RGB/RGBA/extended UV, raw bit preservation,
plane-edge oracle для shear/nonuniform/reflection/tiny scale, handedness,
malformed counts/NaN/Inf/zero/parallel, packed preflight и decoded/retained caps
до submesh replication. Local-source ignored check проверяет intermediate;
его результат не заменяет отдельный bounded Tutorial reimport и точное сравнение
schema2 geometry/colors/colliders/textures с validated baseline.

На source validation head прошли fmt, workspace Clippy с `-D warnings`,
workspace tests:328 ordinary invocations (19 повторяют переиспользованные
модули), release workspace build и no-default assets library:53 tests.
CONTENT-003 добавляет19 synthetic tests:7channels,3budgets,9preflight.
Ownership PASS:7files; policy regressions:21cases PASS. Оригинальные tests
намеренно ignored в обычном CI и запускаются явно только с выбранной установкой.
Локальные GPU проверки не повторялись: backend/renderer не менялись;
обязательный CI Windows/Linux/Vulkan/MSRV относится к final PR head.

Explicit source-layout probe:4560Mesh objects с одним закреплённым layout.
Strengthened original IR test PASS:6types/7primitives; tangent4 и UV0dimension2
присутствуют, UV1/color отсутствуют, derived basis присутствует, legacy white
сохраняется. Tutorial_0 содержит2submeshes с одним shared authored set.
Метаданные первого и повторного запуска совпали; core hash до/после прежний.

Bounded reimport выполнен следующим вызовом через Agent2 wrapper:

```powershell
.\tools\dev.ps1 -Agent 2 -CargoArgs @('run','-p','native-assets','--locked','--','import-tutorial',
  'D:\SteamLibrary\steamapps\common\Unturned','--scratch','D:\UnturnedRust\agents\agent-2\temp',
  '--output','D:\UnturnedRust\agents\agent-2\cache\content-003-tutorial.native-scene.json',
  '--source-version','installed-version-unverified')
```

Preview implementation checkpoint: `6e60ca8bc2aa34894883519a63b94c1f5df62829d464b6190398921841103d40`.
Fresh и validated baseline имеют одинаковые длину38,789,304bytes и SHA-256
`a7232e7e0946bf18a8ce8fcb681b855520acf2c176d0ec23c94a4b4a1074c771`.
Совпадает весь сериализованный schema2, включая geometry/colors/colliders/textures:
33sources,98658vertices,47instances,7textures,23boxes,1664triangles,10ladders.
Validated baseline и core не перезаписывались. Последующий source checkpoint
меняет lint spelling, budget edge tests и комментарий; preview arithmetic прежняя.
Логи/receipt/raw cache хранятся только в runtime Agent2 на D, в Git не включены.

## Границы и происхождение

Реализация ограничена CPU intermediate; GPU/renderer, общий material DTO,
`cache.rs`/`cache/` и scene schema2 этим этапом не меняются. Shader/normal-map
семантика, runtime material parity и восстановление authored channels из старого
baked cache не заявляются. Неизвестные layouts остаются явным ограничением.
Preflight намеренно строже decoder: extra sign entries/trailing UV/reserved
flags/несвязанные bone indices и legacy packed colors явно отвергаются.
При необходимости расширения supported slice нужен отдельный audited fixture;
автоматического принятия неизвестного содержимого нет. UV1/RGB/RGBA/extendedUV
в этом Tutorial slice отсутствуют и проверены synthetic fixtures.
SDK provenance закреплена на `c8f74c43e229e0510f246b17c0650c050ae0d203`;
лицензионные требования и notices сохраняются. Оригиналы Steam только читаются;
mesh/texture payload, derived cache и изображения в Git не добавляются.
