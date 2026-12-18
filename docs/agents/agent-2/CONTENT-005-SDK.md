# CONTENT-005: terrain surface selection по pinned SDK

Task: CONTENT-005. Агент №2, 10 декабря 2026. Рабочая база:
`9a5df976b537f85134ccd24a8a04381cdac7034b3989902367ba1b1a18fed46a`.
SDK: `SmartlyDressedGames/U3-SDK`, revision
`c8f74c43e229e0510f246b17c0650c050ae0d203`.
Это аудит исходной логики выбора поверхности, не проверка наличия splatmap/GUID
конкретного Tutorial slice и не готовность runtime audio.

## SourceLogic: координаты и layout

Landscape19–34: tile size1024, splat resolution256, cell size4,8 слоёв
(`2 splatmaps × 4 channels`). Мир использует горизонтальную плоскость XZ.
LandscapeCoord78–82 выбирает tile через `Mathf.FloorToInt`:

```text
tile.x = floor(world.x / 1024)
tile.y = floor(world.z / 1024)
splat.x = clamp(floor(((world.z - tile.y*1024) / 1024) * 256), 0, 255)
splat.y = clamp(floor(((world.x - tile.x*1024) / 1024) * 256), 0, 255)
```

Последние две строки — SplatmapCoord57–61. Следовательно,
`splatmap[splat.x,splat.y,layer]` означает **[world-Z index, world-X index, layer]**.
Lookup не интерполирует веса и не вычитает половину texel. Отрицательные
координаты требуют floor, а не усечения к нулю.

Конечные точно представимые примеры, world Y произволен:

| world X,Z | tile X,Y | splat X,Y |
| --- | --- | --- |
| `0,0` | `0,0` | `0,0` |
| `0,4` | `0,0` | `1,0` |
| `4,0` | `0,0` | `0,1` |
| `-0.5,0` | `-1,0` | `0,255` |
| `-1024,-1024` | `-1,-1` | `0,0` |
| `-1024.5,0` | `-2,0` | `0,255` |
| `1023.5,1023.5` | `0,0` | `255,255` |
| `1024,1024` | `1,1` | `0,0` |

В overload с world position tile выбирается первым: правая граница1024
принадлежит следующему tile. Явный `SplatmapCoord(existingTile,position)` вместо
этого clamp-ит координату к краю переданного tile. Нельзя заменять отсутствующий
соседний tile краевым texel предыдущего.

SDK operands — `float`/f32. Для строгого переноса сохраняется порядок операций
из формул; f64, `floor(world/4)` или integer cast не являются доказанной заменой.
Субнормальные/очень большие значения и NaN/Inf не покрыты обычными примерами:
вход и преобразование к ограниченному целому требуют явной проверки. Код SDK
не задаёт безопасный native контракт на эти случаи.

Обратный helper Landscape328–341 возвращает **центр** splat cell:
`world.x = RoundToInt(tile.x*1024 + splat.y/256f*1024) + 2`,
`world.z = RoundToInt(tile.y*1024 + splat.x/256f*1024) + 2`;
Y берётся через `getWorldHeight`. Для допустимых целочисленных grid coords
округляется уже целая grid boundary, после чего добавляются2m. Это не правило
world→splat lookup. HeightmapCoord57–61 отдельно использует RoundToInt и
resolution-minus-one256; его формулу нельзя переиспользовать для splat lookup.

## Сохранённые веса и GUID слоёв

LandscapeTile235–276 читает только
`Landscape/Splatmaps/Tile_{tile.x}_{tile.y}_Source.splatmap` относительно карты.
Concrete Landscape.read951–954 создаёт именно LandscapeTile и вызывает read.
Альтернативный runtime suffix этим путём не подтверждён.

Файл содержит `256*256*8 = 524288` bytes без заголовка; циклы259–268:
первый индекс outer, второй next, layer inner. Для `(sx,sy,layer)` byte offset
равен `((sx*256)+sy)*8+layer`; значение в памяти — `raw / 255f`.
Нет endian-преобразования, deinterleave RGBA-plane или нормализации суммы.
`normalizeSplatmap`552–571 — отдельная операция, не вызываемая readSplatmap;
она сама не защищает деление на нулевую сумму. Исходные8 bytes и их порядок
нужно сохранять, а не заменять нормализованными весами.

LandscapeTile148–198 читает `Materials` по ordinal и присваивает
`materials[layer]`. Constructor705–748 создаёт8 slots: weight layer0=1,
material0=`498ca625072d443a876b2a4f11896018` (DEFAULT_MATERIAL828,
SDK comment Fallback_Green), остальные material refs invalid. Если сохранено
меньше8 slots, оставшиеся constructor slots не переписываются; больше8 не
ограничивается безопасно этим SDK циклом. Native reader должен сохранять
отличие authored GUID / omitted slot / доказанного constructor default.

Отсутствующий splat file250–254 вызывает warning и return, оставляя прежний
массив. SDK reader также не проверяет точную длину и EOF каждого byte.
Для CONTENT-005 отсутствующий/обрезанный/лишний payload — явный диагностируемый
blocker. Доказанный SDK default разрешено описать отдельной provenance;
он не доказывает существование данных выбранного source slice.

## Выбор слоя и physicsMaterialName

Landscape205–249: world→tile/splat→highest-weight layer→`tile.materials[layer]`.
Landscape252–272 сканирует ordinal0..7, начинает с highestWeight=-1 и меняет
победителя только при строгом `>`. Равные максимумы выбирают **первый, меньший
ordinal**; восемь нулей выбирают0. Никакой сортировки слоёв, epsilon comparison,
random tie break или поиска второго доступного GUID здесь нет.

Missing tile: getSplatmapLayer возвращает false/layer=-1; material overload
возвращает false/invalid ref. При существующем tile material overload возвращает
true и выбранный ref даже для invalid/unresolved слота. PhysicsTool153–172
вызывает `Assets.find(reference)` и возвращает `physicsMaterialName` только
если asset найден; иначе result остаётся null. Отсутствующий выбранный asset
не переключает выбор на следующий по весу слой. Invalid ref, missing asset,
пустое итоговое имя и missing tile должны оставаться разными evidence outcomes.

LandscapeMaterialAsset144 читает authored `Physics_Material`,147–150 вызывает
`System.Enum.TryParse` без ignoreCase, и лишь при успехе заменяет имя через
PhysicsTool.GetNameOfLegacyMaterial96–151. Raw string сохраняется отдельно;
произвольное lowercase/uppercase преобразование не подтверждено.
EPhysicsMaterial10–33 — implicit int ordinals0..21; mapping результата:

| Enum ordinals | Physics name |
| --- | --- |
| `0` и неизвестное успешно разобранное enum value | null |
| `1,2` | Cloth |
| `3,4` | Tile |
| `5,6` | Concrete |
| `7` | Flesh |
| `8,9` | Gravel |
| `10,11,12` | Metal |
| `13,14` | Wood |
| `15,16` | Foliage |
| `17 / 18 / 19 / 20 / 21` | Snow / Ice / Water / Alien / Sand |

Например, enum spelling `FOLIAGE_STATIC` отличается от custom name `Foliage`.
Неуспешный TryParse оставляет raw string; успешно разобранный numeric enum вне
таблицы попадает в null/default, а не становится custom name.
[Контракт Enum.TryParse](https://learn.microsoft.com/en-us/dotnet/api/system.enum.tryparse?view=netframework-4.8#system-enum-tryparse-1(system-string-0@))
также описывает case-sensitive names, numeric values и comma-separated names
с OR. Реализация Unity/Mono библиотечного parser не включена в этот SDK-аудит;
частичный native parser обязан явно помечать неподдержанные формы.

## Raw source и условный runtime context

LandscapeTile159–191 может изменить valid material ref **при чтении**:
если Level.shouldUseHolidayRedirects, используется getHolidayRedirect;
иначе возможен EditorAssetRedirector. LandscapeMaterialAsset84–100 выбирает
Christmas/Halloween/AprilFools ref либо invalid. Исходный ordinal/GUID и
условные redirect references должны сохраняться отдельно. Offline unredirected
query нельзя объявлять эквивалентным неизвестному seasonal/editor runtime.

Дублирующийся tile coord в Landscape934–968 логируется, dictionary сохраняет
первый tile; это не разрешение native reader выбирать случайный first/last.
Для детерминированного source inventory конфликт должен быть видимым.

## Происхождение и граница проверки

SHA-256 рассчитаны по raw Git blob bytes; загруженные pinned HTTPS payload
сверены с blob SHA-1 в локальном pinned tree. Blank lines учтены в anchors,
checkout CRLF-конверсия не участвует. SDK/original files не изменялись.

| Точный SDK source path и строки | SHA-256 |
| --- | --- |
| [Framework/Landscapes/Landscape.cs:19–34,205–272,328–341,934–968](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Framework/Landscapes/Landscape.cs#L205-L272) | `7714ea5948227bd4731c0785797ff93ab146fc8ad31f7c73c920ef52bd6b63b8` |
| [Framework/Landscapes/LandscapeCoord.cs:78–82](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Framework/Landscapes/LandscapeCoord.cs#L78-L82) | `30a2a818e4bfbff0bbb31fb0791d2abe2c6f62799c5cccae255a7527f51dbc03` |
| [Framework/Landscapes/SplatmapCoord.cs:57–61](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Framework/Landscapes/SplatmapCoord.cs#L57-L61) | `d7ee568d3b415b74213840ba21cfa10a287db539e99e18b204ccbe2e1dea119c` |
| [Framework/Landscapes/HeightmapCoord.cs:57–61](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Framework/Landscapes/HeightmapCoord.cs#L57-L61) | `6e21f124de9b242e0ecea6e646b579ab66932c32a380c8921ba099027f4da4da` |
| [Framework/Landscapes/LandscapeTile.cs:148–198,235–276,705–748,828](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Framework/Landscapes/LandscapeTile.cs#L148-L276) | `52d70ccc60852d58c03f9bb9d95d987f2190091ac53cc4ee6250dd0e3c28059a` |
| [Unturned/Tools/PhysicsTool.cs:96–172](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Tools/PhysicsTool.cs#L96-L172) | `f3d906ae2764da702e157647026ec0a613a6222b1e1cd98b29484501562a3daf` |
| [Unturned/Bundles/LandscapeMaterialAsset.cs:84–100,138–155](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/LandscapeMaterialAsset.cs#L138-L155) | `a1713206dc159cd409648a44a566255315aee260729b8239a19e72a12b1484b1` |
| [Unturned/Tools/EPhysicsMaterial.cs:10–33](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Tools/EPhysicsMaterial.cs#L10-L33) | `ab1e0ff0ab78054a080d9b153e77943f091e54684b989493570b9f7852f29d16` |

Для native acceptance нужны отдельные synthetic tests: transpose X/Z, floor
на отрицательных координатах, обе стороны tile/cell borders, equal/all-zero
weights, invalid/missing selected GUID без second-best fallback, unknown
coordinate/array/byte counts, duplicate tiles, source/effective redirect context.
Перечисление — требования к проверкам, не заявление об их выполнении.
Rust builds/tests и original Tutorial inventory в рамках этой заметки не запускались.
