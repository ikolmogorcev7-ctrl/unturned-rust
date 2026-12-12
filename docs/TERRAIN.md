# Native heightfield: координаты, геометрия и границы проверки

Общий контракт для cache/importer, engine и будущего редактора. Scene schema2
сохраняет origin[X,Z], положительный spacing, dimensions[columns,rows] и world-Y
samples. Хранение heights — Z*columns+X. Source SDK X/Y/Z преобразуется в native
X/Y/−Z ровно один раз; после отражения строки высот разворачиваются.

## Canonical grid

Каждая горизонтальная координата вычисляется как
`f32(f64(origin) + f64(index) * f64(spacing))`.
Промежуточный f32 multiply/add не эквивалентен этой формуле: origin2999.7,
spacing1.3,index197 давали3255.7998046875 в старом cache/preview и3255.800048828125
в engine. Текущий `cache::Terrain::vertex` совпадает с `HeightField::vertex`.
Обе реализации проверяются cross-crate bitwise regressions, зависимости между
asset DTO и engine не добавлены. Это native numerical contract, не эмуляция
неизвестной внутренней арифметики Unity Terrain.

`Terrain::validate` проверяет весь cache grid до сборки prefix; `vertex` — O(1)
checked sample accessor без allocations. Сам accessor не заменяет полную
валидацию envelope и не обещает готовность контроллера. Engine дополнительно
проверяет свой world/height/footprint scope. Renderer получает явно сохранённые
vertices; SceneCache проверяет их точное совпадение с canonical grid.

Native quad разбивается по p00→p11: [p00,p01,p11], [p00,p11,p10]. Engine
интерполирует плоскости этих треугольников. Совпадение vertices и этой native
диагонали не доказывает совпадение Unity TerrainCollider между samples.

Старый schema2 cache с fractional-grid prefix по прежней f32 формуле теперь
явно требует reimport. Молчаливая коррекция vertices или source heights не
выполняется. Текущий Tutorial с integer origin/spacing4 не меняется.

## Original Tutorial

SDK c8f74c43e229e0510f246b17c0650c050ae0d203 задаёт tile1024m, height2048m,
heightmap257×257 и шаг4m. Текущий65×65 patch — исходные samples участка256×256m,
а не уменьшенная копия полного tile. Четыре source heightmap BE-u16 связываются
с exact scene manifest; normalizing u16/65535 и Y scale/offset выполняются в f32.

Проверяемые сценарии:1028raw shared-edge comparisons,4225cached heights и4356
contributing sample references,24576render-prefix vertices. Opt-in harness
`assets/tests/original_terrain_grid.rs` читает только явные пути и проверяет
source sizes/SHA до и после. Он не запускает Unity или импорт bundle.

Preview нормали для освещения берутся из соседних samples. На внешней границе
patch используются односторонние разности; будущим отдельным соседним patches
потребуется halo/общий normal contract. Collision plane normals имеют другое
назначение. Unity GetInterpolatedNormal и Terrain.SampleHeight требуют отдельной
проверки внутренних алгоритмов; их parity здесь не заявляется.

## Visual blending и физическая поверхность

Физический материал/звук использует дискретный dominant layer по source floor
и strict greater-than (ties — первый ordinal). Его нельзя заменять visual blend.
Готовый C2 material field и C4 audio routing сохраняют эту семантику.

Preview texture512px сейчас использует point control/diffuse samples и простое
смешивание eight-layer byte RGB. У source custom landscape shaders другие
height/Fade/formula branches. Подтверждена material→shader связь и raw normalized
control UV, но runtime sampler/filter/wrap и effective variant ещё не доказаны.
Builtin edge-centre SplatmapMix не вызывается исследованным custom FirstPass.
См. [source audit](reports/2026-12-11-landscape-source.md).

Следующий visual этап требует installed/runtime selection и sampler evidence,
matching pose/captures и численных допусков. Изменение baked texture поменяет
scene bytes и потребует новых exact-bound collision/effective/terrain companions.
Простое размытие без этих доказательств не считается original shader parity.
