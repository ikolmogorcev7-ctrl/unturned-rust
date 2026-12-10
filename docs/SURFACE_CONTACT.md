# Поверхности Tutorial: геометрия, опора и скольжение

Проверены два разных дефекта: завышение опоры в нижней комнате и зависание
на крутой грани топливного бака. Исходная геометрия сохранена; исправлены
запрос опоры и обработка падения в native-контроллере. Цвет и заметность граней
проверяются отдельно от физических столкновений. Сходство с оригинальным
Unturned в запущенной Unity-сцене этим этапом ещё не доказано.

## Нижняя комната и точная опора terrain

В точке X24,6/Z10,7 оригинальный Tutorial mesh содержит ровный пол —
triangle590, Y17,8253403. AABB в этой точке не подменяет пол. При проверке
стоящей капсулы радиуса0,4м получены следующие высоты:

| Запрос | Высота ступней, м |
| --- | ---: |
| Terrain под центром | 17,7549324 |
| Прежний максимум terrain под квадратом0,8×0,8м | 17,9393082 |
| Точная капсула против локальных terrain triangles | 17,7777328 |
| Фактическая опора после исправления, на mesh-полу | 17,8253498 |

Прежний квадратный footprint ошибочно поднимал персонажа примерно на11,4см
над полом, хотя настоящая округлая подошва не касалась terrain выше этого
пола. В соседних точках максимум квадрата менялся, создавая неровную опору.
Сохранённый небольшой зазор над mesh соответствует существующему contact gap.

Теперь `HeightField::capsule_support` проверяет нижнюю сферу против
`cell_triangles`, общих с renderer. Максимум прямоугольника задаёт только
безопасную начальную высоту sweep и область поиска. Возвращаются foot height,
радиальная normal и actual face normal. Все позы сохраняют радиус0,4м,
поэтому такая нижняя сфера подходит STAND/CROUCH/PRONE; PRONE целиком сфера.
Запрос ограничен4096 ячейками, без временного BVH и heap allocations.
Высота округляется наружу; центр поверхности задаёт геометрическую нижнюю
границу и сохраняет точную отметку плоского нулевого пола.

В установленном Tutorial отсутствует `Landscape/Holes`; в `Level.hierarchy`
нет `LandscapeHoleVolume`. SDK при отсутствии hole-файла сохраняет сплошную
поверхность, а обычный TerrainCollider использует те же TerrainData:
[ReadHoles](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Framework/Landscapes/LandscapeTile.cs#L278-L310),
[инициализация и collider](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Framework/Landscapes/LandscapeTile.cs#L735-L805).
Отсутствие такой маски не доказывает точное визуальное совпадение runtime.
Ручное выравнивание heightmap, удаление terrain под комнатой или создание
неподтверждённой маски здесь не применяются. Видимый серый фрагмент сам по себе
не является доказательством неверного исходного mesh или допустимости его удаления.

## Tank_Fuel_0: действительная преграда и ошибка падения

У Tank instance48 есть два исходных твёрдых collider: nonconvex mesh76triangles
и дочерний `/Object/Block`, слой21CLIP, enabled, не trigger. Cache box21:
min[2,5598285;33,6253395;−6,4903131],
max[5,0598278;36,6253395;−0,9903140]. Cache triangle1389 сопоставлен исходной
collider triangle33 с ошибкой преобразования менее0,5мкм. Renderer использует
другой, более подробный mesh140triangles. Различие render/collider не основание
заменять исходную физику приблизительным box или удалять существующий CLIP.

Округлённые координаты HUD [3;35,6;−0,6] нельзя принимать за точный spawn:
такая точка уже пересекает collider. Воспроизведение использует свободную от
обоих collider позицию **[3;35,61979675;−0,57]**. Без ввода прежний контроллер
зависал120тиков: grounded=false, velocityY=0. Грань1389 имеет face normalY≈0,378,
уклон≈67,8°, выше ходячего предела59°. Прямой DOWN обнулял скорость при любом
контакте, но эта крутая грань правильно отвергалась как опора.

Новый gravity DOWN проецирует остаток движения на радиальную нормаль контакта
и разрешает только движение вниз/вбок. Непроходимая по уклону грань не получает
grounded и не обнуляет падающую скорость. Каждый участок проверяется sweep и
strict capsule overlap после округления вf32; бюджет8контактов. Прямые запросы
опоры, ступеней и лестницы сохранены. PositiveY guard, JUMP7 и предел шага0,4м
не ослаблены. В том же idle-сценарии теперь20воздушных тиков, затем полY33,8253517;
воздушных тиков с нулевой vertical velocity —0, strict mesh/AABB overlaps —0.
Остановка перед настоящим CLIP после спуска остаётся ожидаемой преградой.

SDK отдельно определяет уклон59° и скольжение с ускорением16, затем может
вычислять скорость по фактическому смещению:
[PlayerMovement1181–1220](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L1181-L1220),
[feedback1404–1408](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L1404-L1408).
Этот native antihover исправляет контактное зависание, но не заявляет полного
переноса friction/slide16/air-feedback. Размеры исходного контроллера:
[Player_Server.prefab405–411](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Resources/Characters/Player_Server.prefab#L405-L411).

## Проверки и стоимость

Engine105tests, fmt, Clippy-Dwarnings — PASS. Новые проверки: аналитические
плоскости и повёрнутые уклоны, координаты±3000м, вершина вне круглого footprint,
сравнение с полной triangle-сценой, flat0, ошибочные входы; mesh45/58° держит
игрока,60/68/75° даёт спуск по обеим осям и сторонам. Сохранены отрицательные
тесты ступеней0,401/0,5м, потолков, слишком высокого края и повторного подъёма.

Release,420000terrain queries,0alloc/0realloc; медиана batch-time/query:

| Сценарий | мкс/запрос |
| --- | ---: |
| Оригинальная точка нижней комнаты | 0,967 |
| Плоскость на стыке ячеек | 1,681 |
| Наклонная сетка с минимальным шагом0,25м | 8,304 |

Это CPU-стоимость запроса, не время кадра или подтверждение60FPS на слабомПК.
Локальные полные данные под `D:\UnturnedRust\session\outputs`:
`tutorial-lower-room-floor-qa.json`, `tutorial-tank-contact-before.json`,
`tutorial-tank-contact-after.json`, `terrain-capsule-support-bench.json`.
Трассы, оригинальные assets и cache не включаются в Git.

## Нормали, фильтрация и оставшиеся границы

Импортёр теперь сохраняет исходные vertex normals и преобразует их обратной
транспонированной матрицей при масштабе/повороте; отсутствие normals даёт
диагностированный face-normal fallback. Preview использует их в своём простом
освещении. Это требует повторной сборки render-cache и не меняет collider mesh.
Renderer строит полную mip-цепочку один раз при загрузке, использует trilinear
и anisotropy до8× при поддержке GPU, иначе1×. RGB усредняется в линейном свете,
alpha линейно. Для7слоёв512²:10уровней,9786700байт, разовый CPU build median83,77мс
без decode/validation/Vulkan upload; новых загрузок в обычном кадре нет.

Объединённые локальные проверки:218обычных тестов,6GPU test functions
(7fixture clients),fmt/Clippy/release — PASS. Новая texture/cull GPU-проверка
использует3слоя64²,7mip levels,65532байта и pixel oracle. В отдельном
frozen before/after кадре доля checker около sRGB188:39,31%→100%; blue
обратной грани951→0. Оба validation0, camera pose совпадает. Source normals
изменили baked colors17837из98658вершин; все non-color cache fields равны.
Actual Tutorial seam PNG просмотрены, filtering визуально исправляет муар;
table/ladder/crouch/prone Vulkan-маршруты повторены, validation0, grounded,
геометрия upload1/dynamic0,10mips. Удалённый CI записывается отдельно вPROGRESS.
Оригинальные lighting/shaders, terrain normal maps и полная текстурная система
не воспроизведены. Terrain support соответствует явной native-триангуляции;
полный terrain CCD, Unity diagonal/CCT, skin/friction и original runtime parity
не заявляются. Связанные контракты: [CAPSULE_MOVEMENT](CAPSULE_MOVEMENT.md),
[TUTORIAL_PREVIEW](TUTORIAL_PREVIEW.md), [PROVENANCE](PROVENANCE.md).
