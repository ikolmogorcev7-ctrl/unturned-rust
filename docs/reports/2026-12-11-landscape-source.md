# TERRAIN-QA-001A: landscape source и границы preview

Дата: 11 декабря 2026. Независимый source audit ведущего. Это записка о
подтверждённых формулах и путях исходников, не новый renderer, не исполнение
Unity и не воспроизведение пользовательской камеры X31.7/Y36.6/native Z−95.4.
Причина видимых полос или формы рельефа в этой позе пока не доказана.

SDK закреплён на `c8f74c43e229e0510f246b17c0650c050ae0d203`. Matching built-in
shader archive — Unity2022.3.62f3/revision96770f904ca7 из GPU008. Raw sources и
архивы остаются вне Git. Файлы CONTENT009/GPU010 не изменялись.

## Главный вывод: custom FirstPass использует другой control UV

В pinned SDK `LandscapeTile.applyGraphicsSettings:581–599` выбирает материалы
`Materials/Landscapes/Landscape_Forward`, `Landscape_Deferred` при blend=true
и соответствующем renderMode, либо `Landscape_Classic` при blend=false.

Полная source material→shader связь подтверждена `m_Shader` и `.shader.meta`:

| Материал под `Assets/Resources/Materials/Landscapes/` | Shader GUID | Shader под `Assets/Game/Sources/Shaders/` |
| --- | --- | --- |
| `Landscape_Forward.mat` | `57ad90a2578028f429c7ccc9bb1181b5` | `Landscapes/HeightTransition/Forward/FirstPass.shader` |
| `Landscape_Deferred.mat` | `87c4443cb2ba9b84a9fce423b35c4d59` | `Landscapes/HeightTransition/Deferred/FirstPass.shader` |
| `Landscape_Classic.mat` | `a29d05098c269e14e96c317c856444e3` | `Landscapes/LinearTransition/FirstPass.shader` |

Материалы имеют Git blob SHA-1 соответственно
`2b630eb7130fbaf9d80faf38b1b4556e27a3534f`,
`4888a3b24dbf7d8af187041bf10d152f1ee477a1`,
`8eeb0498f898ac4795310fe94d85e184b9dc4db3`.
Соответствующие `.shader.meta` blobs:
`062316ad11eba6b0861cd32c057b30729449b17a`,
`8d9b4e478abef7161556c749616f97112f431c48`,
`fe665094e5ee8a0cc4a589f6f802c6c8e8020b1b`; GUID на строке2 каждого meta.
Это цепочка **pinned SDK**, не наблюдение установленного compiled variant,
фактического renderMode или динамического состояния оригинальной игры.

Custom `LandscapeCommon.cginc:77–87,102` формирует `tc.xy` из terrain texcoord.
HeightTransition Forward/Deferred `FirstPass.shader:64` напрямую читает control
по `IN.tc`; LinearTransition `FirstPass.shader:63` делает то же. Ни одна из этих
`surf` функций не вызывает `SplatmapMix` из Common.

В matching built-in `TerrainSplatmapCommon.cginc:146–148` control UV, напротив,
преобразуется как `(tc*(N−1)+0.5)/N`. `Standard-BaseGen.shader:29–32` повторяет
эту поправку. Такая функция есть и в custom Common:125–127, но наличие функции
в include не доказывает её выполнение активным custom `surf`.

При стандартной normalized texture-coordinate convention:

| Путь | Continuous texel-index coordinate | Центры для tile1024м, N256 |
| --- | --- | --- |
| Custom FirstPass, raw control UV | `q=tc*N−0.5` | `2+4*i` метров |
| Built-in SplatmapMix, corrected control UV | `q=tc*(N−1)` | `1024*i/255` метров; края tile попадают в крайние центры |

Эти варианты нельзя смешивать. Для raw-UV Linear+Clamp режима midpoint между
соседними центрами2м и6м находится на4м; при Point режиме он выбирает один
texel. Поведение у края зависит также от wrap/clamp. При Clamp raw q на краях
равен−0.5/255.5 и ограничивается крайним texel; corrected q равен0/255.
Автоматический поиск или смешивание соседнего tile этим не предписан.

## Filter state и blend: что доказано и что отсутствует

Shader sources используют `sampler2D`/`tex2D`, но не назначают effective
Point/Bilinear/Trilinear, mip/LOD, wrap или anisotropy для `_Control`.
`LandscapeTile` передаёт splatmap в `TerrainData.SetAlphamaps:235–241`; явного
присваивания filterMode/wrapMode для создаваемых control textures в прочитанных
путях нет. **Bilinear filtering установленного оригинала пока не доказан.**

HeightTransition Forward/Deferred `FirstPass:91` добавляет к control каждому
его вес, умноженный на diffuse alpha. Строки94–100 вычисляют произведения трёх
попарных clamp-разностей с `_Fade`, затем нормализуют их сумму;102–103 задают
RGB blend и alpha1. Это нелинейный height-based transition четырёх слоёв pass.
У source materials `_Fade=0.05` (Forward:65); shader default0.1 не заменяет
effective значение. Дополнительные rain/snow/triplanar branches и add/base pass
нельзя считать выполненными либо отсутствующими без выбранного контекста.

LinearTransition `FirstPass:69–70` нормализует четыре веса через `sum+0.001`,
строки92–93 смешивают слои и сохраняют aggregate weight в alpha. Общие final
modifier функции восстанавливают вес pass. Полный многопроходный результат
не равен автоматически единой нормализованной сумме восьми RGBA8 текстур.

Custom planar sampling использует `worldPos.xz/scale`
(`CGIncludes/ProjectionMapping.cginc:22–30`); landscape wrapper передаёт
`_Triplanar_Primary_Size` (`LandscapeProjectionMapping.cginc:21–28`). Его
фактическое runtime значение здесь не проверено. `LandscapeMaterialAsset.cs:
123–131` задаёт TerrainLayer tileSize по readable texture width/height×0.25,
либо16м fallback. Это отдельное правило, не доказательство значения global
projection scale, sampler state или texture color-space.

## Height/splat orientation и физическая поверхность

Пути C# ниже под `Assets/Runtime/Assembly-CSharp/`:

- `Framework/Landscapes/Landscape.cs:19–35`: tile1024м, height2048м,
  heightmap257², splatmap256²,2maps×4channels=8layers.
- `LandscapeTile.cs:219–227`: BE-u16 height/65535;258–268: u8 splat/255.
- `Landscape.cs:317–325`: height first array index соответствует worldZ,
  second — worldX; worldY=`−1024+height*2048`. Размеры TerrainData задаются
  в `LandscapeTile:762–766`, положение tile —468–470.
- `HeightmapCoord.cs:57–60`: RoundToInt по256intervals; `SplatmapCoord.cs:
  57–60`: FloorToInt по256cells, с worldZ→first/worldX→second индексами.
- `Landscape.cs:252–271`: physical highest-weight layer — strict `>`;
  равные максимумы сохраняют первый ordinal. Это **дискретный** material lookup,
  не visual interpolation и не height-transition shader.

Native preview читает row-major weights `z*256+x`; отражение SDK Z→native−Z
выполняется один раз. Физический/audio lookup и его уже проверенные cached
terrain fields не следует сглаживать вместе с будущим visual sampling.
Source C# hashes/anchors дополнительно сохранены в
`docs/agents/agent-2/CONTENT-005-SDK.md` и `CONTENT-006-SDK.md`.

## Текущий preview и отдельный canonical-coordinate fix

`crates/assets/src/preview.rs::bake_terrain` берёт один control texel через
`floor(local/4)`, один diffuse texel и жёсткий16м repeat, нормализует восемь
весов и смешивает byte RGB. Это baked512px preview. Nearest sampling может
сохранять ступенчатые переходы, но причина конкретного screenshot и полная
эквивалентность control/sampler/color/shader оригинала этим не доказаны.

Отдельно root исправляет общую native согласованность grid coordinates:
cache `Terrain::vertex` и emitter должны использовать ту же формулу, что engine,
`f64(origin)+index*f64(spacing)` с одним последующим округлением в f32.
Старый отдельный f32 multiply/add мог давать другое положение вершины при
fractional/non-binary spacing. Это **native render/collision consistency fix**,
не перенос Unity sampler и не изменение physics solver, высот или splat bake.

Текущий Tutorial с4м spacing и кратными4м origins имеет те же координаты и при
старой, и при canonical формуле. Этот generic fix не объявляется исправлением
его видимого рельефа или подтверждением image parity. Старые schema2 grids с
неканоническим terrain vertex prefix должны получать явный reimport error;
молчаливая коррекция сохранённой геометрии не требуется. Schema и serialized
fields не меняются. Actual cache/frozen/output evidence фиксирует root отдельно.

Независимый readonly review текущего root fix не обнаружил P1/P2: grid validation
однократна, vertex access O(1), размеры/terrain prefix/budget проверяются до
обхода, emission использует fallible reserve. Изменения не добавляют работу
в fixed-tick controller. Сборки/GPU для этого review не запускались.

## Следующий ограниченный visual sampling prerequisite

1. Подтвердить installed material/shader/pass, blend/renderMode, control texture
   dimensions и effective filter/wrap/mips/LOD, texture color-space, projection
   scale и выбранные weather/triplanar/add/base branches. Missing facts остаются
   Unknown, наличие source/default не считается runtime witness.
2. При отдельном native preview улучшении явно выбрать Point либо Linear+Clamp
   policy и raw-custom UV convention; не использовать builtin edge-centre
   mapping для custom FirstPass. Четыре control samples интерполировать отдельно
   от physical dominant-material lookup. Bilinear weights сами по себе не
   реализуют HeightTransition alpha/Fade или original lighting.
3. Проверить асимметричные X/Z sentinels, centres/midpoints/edges, отрицательные
   tile coordinates, обе стороны tile borders, missing inputs и все8layer links.
   Не сглаживать authored границы tiles или высоты молча; сравнивать matching
   pose/resolution и numerical seam data, затем стоимость CPU/GPU/memory.
4. Новые visual cache bytes требуют новых exact SceneBinding и C1/effective/
   terrain companions. Публикация create-new на D; прежний проверенный Desktop
   не заменяется одним source audit. Полный terrain shader остаётся отдельной
   задачей; никакого raw original source payload в Git.

## Raw-byte provenance

SDK shader пути в таблице относительно `Assets/Game/Sources/Shaders/`.
SHA-256 рассчитаны по raw bytes; pinned HTTPS bytes сверены с Git blob SHA-1
из local pinned tree. Отсутствующие include/meta прочитаны в памяти, без
lazy-fetch и без изменения общего SDK object cache.

| Source | Raw SHA-256 |
| --- | --- |
| `CGIncludes/Landscapes/LandscapeCommon.cginc` | `e3c81f2792d92b4916f83cd5c7b28db4d55e863c19b6426cd8e275ef63784edd` |
| `Landscapes/HeightTransition/Forward/FirstPass.shader` | `96cb2b20c0f3885e8c9ba75895880eaeb7583fb9322533b9e731b40a3bded135` |
| `Landscapes/HeightTransition/Deferred/FirstPass.shader` | `eadec998104f3f36153ea4aa408f2f292ea301e45886e6d2c611d5cfe8050a72` |
| `Landscapes/LinearTransition/FirstPass.shader` | `3fad46fa7814d814f1ff73b66183e80a507bad0f57c9ccbbde900cd8f33af818` |
| `CGIncludes/Landscapes/LandscapeHeightTransition.cginc` | `64d21e374173bd5402222a584aa76f7744c3f1150472e859304642f5a873319d` |
| `CGIncludes/Landscapes/LandscapeLinearTransition.cginc` | `2f4ae18a6272b5ec24660ec7d6ebf693faf0d4334562999a8f07782fb4bae7e3` |
| `CGIncludes/Landscapes/LandscapeProjectionMapping.cginc` | `59ccb0fd8ae79d556eddbf04eb11b20203583024cd1730dc704aee039326cb45` |
| `CGIncludes/ProjectionMapping.cginc` | `0907eeead34515a31a08a5535839429b1c29d1da3e28bf40d510ce9e6e27b0f5` |

Matching Unity ZIP paths:
`D:\UnturnedRust\agents\agent-3\cache\gpu008\builtin_shaders-2022.3.62f3.zip`,
`builtin_shaders-inner.zip`; extracted root `sources-2022.3.62f3` там же.
Outer460182bytes/SHA256
`e2f98242a6ca7edc2c581e761ab7cc0dc6feca6572d0c1ab765e4d6a9adb9a31`;
inner524041bytes/SHA256
`c2f5d4a2915a8db7994e77c41decae046bfa4c28c1e91d9305519195af54afde`.
Исследованные extracted files побайтно совпали с inner ZIP entries:

| Archive source | Raw SHA-256 |
| --- | --- |
| `CGIncludes/TerrainSplatmapCommon.cginc` | `53f5b913caea2d69d5586bd6e8ea898da1fece49f963d5e0c1d54d4f121055a1` |
| `DefaultResourcesExtra/TerrainShaders/Splats/Standard-FirstPass.shader` | `0fdc78e0829d9471281f5d07fcf34fd8445d36dd83e944dedd6038b9bb273d74` |
| `DefaultResourcesExtra/TerrainShaders/Splats/Standard-BaseGen.shader` | `d0d9c56cae07d9fbf6d7c251aeeb1edc3e5c59f5881d79cd00ee1eba7880b8ca` |
| `DefaultResourcesExtra/TerrainShaders/Splats/Standard-AddPass.shader` | `510ed6bc816ff2d7086afe014814583e3355bdd47fe26bf864bf605694ff4480` |

Происхождение архива/MIT notice — `docs/agents/agent-3/gpu008/source-receipt.json`
и `UNITY-BUILTIN-SHADERS-LICENSE.txt`. SDK LICENSE.txt и THIRDPARTYNOTICES.txt
сохраняются; наличие материала или source файла не даёт прав на original assets.
