# Где искать ресурсы для порта

Снимок от 17 декабря 2026 года. [Конвейер ресурсов](CONTENT_PIPELINE.md) · [Что читает клиент и как его запустить](DEPENDENCIES.md) · [Сверка моделей и движения](reports/2026-12-17-equipment-uv.md)

Начинайте с определения предмета в игре. Для модели и её креплений откройте префаб из экспорта Unity. Правила поведения сверяйте по SDK. Версию данных подтверждайте по архиву и его манифесту. Готовый клиент использует локальный комплект выпуска. Пути ниже нужны для проверки и подготовки данных.

## Корни

| Обозначение | Путь | Назначение |
|---|---|---|
| `Desktop` | `[Environment]::GetFolderPath('Desktop')` в PowerShell | Рабочий стол текущего пользователя |
| `Export` | `<Desktop>/Unturned Ассеты Unity` | Экспорт Unity 2022.3.62f3. Сохранять `ExportedProject`, соседний `AuxiliaryFiles` и все `.meta` |
| `A` | `<Export>/ExportedProject/Assets` | Общие меши, материалы, изображения и клипы |
| `C` | `<A>/coremasterbundle` | Каталоги объектов по назначению |
| `SDK` | `<Desktop>/U3-SDK-main` | Ревизия SDK `c8f74c43e229e0510f246b17c0650c050ae0d203` |
| `Game` | `<SteamLibrary>/steamapps/common/Unturned` | В этой установке библиотека находится в `D:/SteamLibrary` |
| `Port` | `D:/UnturnedRust` на рабочем ПК | Репозиторий `repo`, выпуски `releases`, результаты агентов `agents/agent-N/outputs` |

Исходные каталоги используются только для чтения. В Git хранятся ссылки, инструкции и результаты измерений. Локальные архивы, экспорт, кэши, кадры и готовые модели остаются за пределами репозитория. Прежняя папка GLB «Unturned Ассеты» использовалась для контроля геометрии и текстур. Её путь устарел. В ней не было треков анимации.

## Как пройти от ID к модели

1. Найти `<Game>/Bundles/Items/<категория>/<папка>/<имя>.dat`. Проверить ID, игровой GUID, тип, размеры, слот, доступное действие и ссылки на дополнения. Название и описание берутся из соседнего `English.dat`. Для новой версии заново проверить соответствие. У предмета, префаба и вложенных ресурсов разные идентификаторы.
2. Найти запись `Assets/CoreMasterBundle/Items/…` в `<Game>/Bundles/core.masterbundle.manifest` и сверить `<C>/items/…`. В экспорте имена папок приведены к нижнему регистру. Для инвентаря открыть `Item.prefab`, проверить узел `Icon`, дочерние модели и уровень детализации. Для удержания проверить `Equipable.prefab`, если он определён. Для надетой вещи использовать её модель или слой одежды.
3. В префабе пройти ссылки компонентов. Для локального `fileID` найти соответствующую запись этого файла. Для внешней пары `guid` и `fileID` найти `.meta` с точным `guid:`, открыть файл рядом и проверить тип и объект. `MeshFilter` либо `SkinnedMeshRenderer` указывает на меш. Материалы перечислены в рендерере. Сохранить соответствие между частями меша и материалами, координаты UV, масштаб, смещение и альфа-канал. Названия с числовыми суффиксами могут поменяться при повторном экспорте.
4. Для анимации найти компонент `Animation` в `Animations.prefab`, пройти список клипов в исходном порядке и проверить `m_Name` каждого файла. Индекс первого клипа не универсален. Проверить пути костей, частоту и длительность. Для предметов со своими костями сохранить также вложенные пути под `Right_Hook`.
5. Для сверки оригинального контейнера сохранить имя сериализованного файла и знаковый 64-битный PathID без преобразования в число с плавающей точкой. В `<Export>/AuxiliaryFiles/path_id_map.json` есть 11 467 записей. Это частичная таблица для текстур, мешей, звука, MonoScript и TextAsset. Ссылки на анимации и материалы разрешаются через префабы и `.meta`.

### Текущие 19 определений

Путь во втором столбце отсчитывается от `<C>/items`. Для установки используйте соответствующий каталог `<Game>/Bundles/Items` с исходным регистром. Во всех строках есть `Item.prefab`. В столбце Equip указан файл из `<A>/AnimationClip` для данного снимка. Прочерк означает отсутствие `Animations.prefab` у компонента для крафта.

| ID | Папка | Определение | Equip | Особенности |
|---|---|---|---|---|
| 13 | `food/canned_beans` | `Canned_Beans.dat` | `Equip_24.anim` | В руках `Equipable.prefab` |
| 14 | `water/bottled_water` | `Bottled_Water.dat` | `Equip_94.anim` |  |
| 15 | `medical/medkit` | `Medkit.dat` | `Equip_19.anim` |  |
| 28 | `fuels/gas` | `Gas.dat` | `Equip_118.anim` |  |
| 66 | `supplies/cloth` | `Cloth.dat` | — |  |
| 68 | `supplies/sheet_metal` | `Sheet_Metal.dat` | — |  |
| 69 | `supplies/tape` | `Tape.dat` | — |  |
| 95 | `medical/bandage` | `Bandage.dat` | `Equip_128.anim` |  |
| 97 | `guns/colt` | `Colt.dat` | `Equip_61.anim` | 1911, магазин 98 |
| 184 | `shirts/tee_black` | `Tee_Black.dat` | `Equip_80.anim` | `Shirt.png` на теле |
| 214 | `pants/trouser_pants` | `Trouser_Pants.dat` | `Equip_27.anim` | `Pants.png` на теле |
| 259 | `throwables/flare_red` | `Flare_Red.dat` | `Equip_125.anim` | Для броска `Throwable.prefab` |
| 333 | `optics/binoculars` | `Binoculars.dat` | `Equip_93.anim` |  |
| 337 | `refills/canteen` | `Canteen.dat` | `Equip_127.anim` |  |
| 363 | `guns/maplestrike` | `Maplestrike.dat` | `Equip_92.anim` | Прицел 364, магазин 6 |
| 462 | `water/box_milk` | `Box_Milk.dat` | `Equip_20.anim` |  |
| 463 | `water/box_orange` | `Box_Orange.dat` | `Equip_20.anim` |  |
| 1169 | `vests/vest_spec_ops` | `Vest_Spec_Ops.dat` | `Equip_91.anim` | `Vest.prefab` при ношении |
| 1185 | `backpacks/dufflebag_orange` | `Dufflebag_Orange.dat` | `Equip_9.anim` | `Backpack.prefab` при ношении |

Для 16 предметов с Equip нашлось 15 разных файлов анимации. Молоко и апельсиновый сок ссылаются на один и тот же `Equip_20.anim`. Идентификатор действия хранить вместе с владельцем.

### Примеры разрешённых ссылок

- **Вода, 14.** В `Item.prefab` найдены `Mesh/Model_0_1432.asset` и `Mesh/Model_1_297.asset`, материал `Material/Material_442.mat` с `Texture2D/Texture_347.png`. У фляги, молока и сока совпадают конечные повороты рук с водой. У каждого предмета проверять своё крепление.
- **Аптечка, 15.** В `Item.prefab` используются `Mesh/Model_0_467.asset`, `Material/Material_1342.mat` и `Texture2D/Texture_150.png`. Лицевая маркировка проходит по внутренней части грани. Выбор одного цвета для треугольника её теряет. У материала 8×8 используемый прямоугольник начинается со строки 1 от нижнего края при нумерации с нуля и занимает 8×7 пикселей.
- **Консервы, 13.** На корпусе из `Equipable.prefab` есть `Mesh/CanL_Part_0.asset`, `Material/Material_1203.mat` и `Texture2D/Albedo_169.png`. Наполнение использует `Material/Material_Can_Beans_Filling.mat` и `Texture2D/Texture_Can_Beans_Filling.png`. Проверенный участок корпуса 32×24 начинается со строки 0 от нижнего края. Для дальнейшей анимации учитывать `Bone_0…3` и `Model_2…3`.
- **Maplestrike, 363.** `Item.prefab` ссылается на `Mesh/Model_0_396.asset`, `Mesh/Model_1_332.asset` и `Material/Material_394.mat`. В материале находятся `Texture2D/Albedo_174.png` и `Texture2D/Metallic_13.png`. Отдельные дополнения лежат в `<C>/items/sights/maplestrike_iron_sights/Sight.prefab` и `<C>/items/magazines/military_30/Magazine.prefab`. Переходы бега в этом экспорте имеют имена `Sprint_Start_18.anim` и `Sprint_Stop.anim`.
- **1911, 97.** В игре путь `Bundles/Items/Guns/Colt/Colt.dat`. Для магазина используется `<C>/items/magazines/colt_7/Magazine.prefab`. Вход и выход из бега связаны с `Sprint_Start_11.anim` и `Sprint_Stop_12.anim`.
- **Животные.** Пример привязки костей и `SkinnedMeshRenderer` находится в `<C>/animals/bear/Animal_Client.prefab`. Рядом отдельные серверные префабы и `Ragdoll.prefab`.

## Другие источники

| Что нужно | Где искать |
|---|---|
| Ресурсы мира и окружения | `<C>/{animals,objects,vehicles,trees,level,terrain,roads,effects,sounds,music}` |
| Вещи, интерфейс и косметика | `<C>/{items,ui,skins,economy,fishers,guns,mythics}`. Оружие из таблицы находится в `items/guns` |
| Общие ресурсы | `<A>/{AnimationClip,Mesh,Texture2D,Material,AudioClip,PhysicMaterial,Font,MonoBehaviour,SpeedTreeWindAsset}`. Часть файлов лежит рядом с префабами |
| Определения | `<Game>/Bundles/MasterBundle.dat` и `<Game>/Bundles/{Items,Animals,Vehicles,Objects,Spawns,Assets,Effects,Trees,NPCs,Skins,Mythics}` |
| Карты | Пример `<Game>/Maps/PEI/{Level.dat,Level,Landscape,Terrain,Spawns,Environment,Config.json}`. Состав зависит от карты |
| Текст интерфейса | `<Game>/Localization/English/Player/PlayerDashboard.dat` и `PlayerDashboardInventory.dat` |
| Вкладки и инвентарь | `<C>/ui/player/icons/playerdashboard/{Inventory,Crafting,Skills,Information}.png` и `<C>/ui/player/icons/playerdashboardinventory/`. У Grid_Sprite и Slot_Sprite проверять также `.asset` для спрайта |
| Шрифты и тема | `<A>/Font/LiberationSans.ttf`, `<SDK>/Assets/Resources/Fonts/LiberationSans.ttf` и `<SDK>/Assets/Resources/UI/Glazier_uGUI`. Проверять кириллицу через резервный шрифт |
| Правила игры | От `<SDK>/Assets/Runtime/Assembly-CSharp/Unturned/` открыть `Player/PlayerInventory.cs`, `Player/PlayerEquipment.cs`, `Player/PlayerAnimator.cs`, `UI/Player/PlayerDashboardInventoryUI.cs`, `Tools/ItemTool.cs` |
| Персонаж и осмотр | `<SDK>/Assets/Resources/Characters/{Player_Client,Inspect}.prefab`. Теги и слои сверять по `<SDK>/ProjectSettings/TagManager.asset` |
| Базовые движения | 28 клипов в `<SDK>/Assets/Game/Sources/Animations/Characters/Human/Basic/{Idle,Move,Gestures,NPC,Punch}/Animation.fbx` и соседних `.meta` |

## Локальные результаты по анимации

Все пути отсчитываются от `<Port>/agents/agent-2/outputs`.

| Путь | Содержимое |
|---|---|
| `base-motion-044/catalog.json` | 12 подготовленных клипов из набора SDK |
| `motion-index-045/motion-index.json` | Индекс владельцев, слотов, клипов и путей. Для поиска нужны владелец, ID и имя действия. Ключей движения в индексе нет |
| `equip-046-d82b57a` | Шесть авторских вариантов доставания в локальных дельтах от стойки |
| `transitions-047-d82b57a` | 15 авторских переходов для 046 |
| `motion-048-d82b57a` | Отсчёты из предоставленного архива. 16 Equip и четыре перехода спринта для 363 и 97. Локальные абсолютные TRS Unity, 60 Гц, кватернионы XYZW, обе границы включены |

Данные 046 и 047 требуют приведения к тому же базису, что и 048. За подготовку инвентарных материалов отвечает [inventory_art](../crates/assets/examples/inventory_art.rs). Покачивание камеры рук во время движения рассчитано в [sway.rs](../crates/client/src/viewmodel/sway.rs). Параметры камеры и подходящий игровой код брать из SDK.

## Проверки и ограничения снимка

- SHA-256 `<Game>/Bundles/core.masterbundle` равен `a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf`. В `core.masterbundle.manifest` сверены 14 243 пути с учётом регистра, переносов длинных имён и замен расширений `.fbx → .prefab`, `.psd → .png`, `.wav/.mp3/.aiff → .ogg`. Это проверка наличия путей. Содержимое и поведение проверять отдельно.
- После замены расширений остаётся 14 242 разных имени. В `items/barricades/campfire` имена `Campfire.mp3` и `Campfire.ogg` дают одну строку. В экспорте у `Campfire.ogg` и `Campfire_0.ogg` разные GUID. Ссылка в `Barricade.prefab` ведёт к первому. Одних имён недостаточно, чтобы определить исходный звук для каждого из двух файлов.
- Экспорт содержит 51 725 файлов, 821 403 902 байта. В том числе 8 282 префаба, 5 482 PNG, 5 227 материалов, 717 клипов, 1 389 OGG и 21 физический материал. В карте ID есть 4 560 объектов Mesh. В отдельной папке Mesh лежат 4 544 файла мешей.
- По сверке №2 найдены 1 040 систем частиц, 444 физических тела и 8 203 коллайдера. Среди них 6 682 Box, 1 312 Mesh, 207 Capsule и 2 Sphere. Из 119 компонентов SkinnedMeshRenderer у 115 заполнены кости и корень.
- №2 сопоставил имена и порядок 2 806 привязок у 1 096 владельцев с индексом 045. Все 717 клипов разрешены однозначно. Из них 708 имеют частоту 30 Гц, шесть — 24 Гц, три — 60 Гц. Для `Swing.anim` учитывать сжатие. Эти числа не подтверждают совпадение всех ключей и воспроизведения.
- В экспорте отсутствуют сцены `.unity` и определения `.dat`. По сверке №2 все 35 файлов шейдеров и 30 C#-файлов в экспорте являются заглушками, встречаются теги `unknown_*` и две неразрешённые ссылки на один GUID резервного атласа LiberationSans SDF. Поведение шейдеров проверять в Vulkan.
- Эти измерения относятся к одному снимку основной поставки. Для Workshop, новой версии и других наборов необходимо повторное сопоставление.
