# Где искать ресурсы для порта

Снимок от 17 декабря 2026 года. [Конвейер ресурсов](CONTENT_PIPELINE.md) · [Что читает клиент и как его запустить](DEPENDENCIES.md) · [Сверка моделей и движения](reports/2026-12-17-equipment-uv.md)

Начинайте с определения предмета в игре. Для модели и её креплений откройте префаб из экспорта Unity. Правила поведения сверяйте по SDK. Версию данных подтверждайте по архиву и его манифесту. Готовый клиент использует локальный комплект выпуска. Пути ниже нужны для проверки и подготовки данных.

При отсутствии файла или нужной информации в SDK проверьте остальные подключённые исходные папки по таблице ниже. Сверяйте ссылки и версии, указывайте источник проверенного поведения и отдельно отмечайте расхождения. Подпись «Unturned Ассеты» в списке папок проекта здесь соответствует экспорту Unity с файлами .meta. На этом ПК фактическое имя каталога с экспортом указано в строке Export.

Для фляг см. [состояния и проверку луча](reports/2026-12-18-consumables.md#содержимое-фляг-и-луч-набора--после-883c10f5). Поле Clean_Water берётся из игры в Bundles/Items/Refills, форма воды из Maps/Tutorial/Level.hierarchy. Сопоставлять по идентификатору определения, GUID и ссылке действия.

Для [частей предмета](reports/2026-12-18-consumables.md#движение-частей-предмета--после-8b4b1933) сопоставить catalog.json из CONTENT-051, bindings.json из сборки рук и held.json из [GPU-050](agents/agent-3/GPU-050.md). Например, для №13 проверить RightHook, экземпляр 13, Equip_24 и Use_27 по PathID, затем пройти от модели к частям LOD0. Порядок вершин для контроля брать из [GPU-051](agents/agent-3/GPU-051.md). Статичная форма на земле остаётся отдельной.

Для [тепла и зрения](reports/2026-12-18-consumables.md#тепло-и-зрение--после-6d8f1aff) проверить поля Warmth и Vision в определениях, UseableConsumeable.cs 399–466, PlayerLife.cs 1266–1279, 1333–1348, 1383–1404, 2058–2070 и 2187–2364. Ввод проверять по onVisionUpdated в PlayerMovement, PlayerLook и PlayerEquipment. Значки Warm, Cold, Covered, Freezing, Burning и Acid брать из coremasterbundle/ui/player/icons/playerlife. Для карточки единицы переводятся в секунды по ItemConsumeableAsset.cs 221–225.

## Корни

| Обозначение | Путь | Назначение |
|---|---|---|
| `Desktop` | `[Environment]::GetFolderPath('Desktop')` в PowerShell | Рабочий стол текущего пользователя |
| `Export` | `<Desktop>/Unturned Ассеты Unity` | Экспорт Unity 2022.3.62f3. Сохранять `ExportedProject`, соседний `AuxiliaryFiles` и все `.meta` |
| `A` | `<Export>/ExportedProject/Assets` | Общие меши, материалы, изображения и клипы |
| `C` | `<A>/coremasterbundle` | Каталоги объектов по назначению |
| `SDK` | `<Desktop>/U3-SDK-main` | Ревизия SDK `c8f74c43e229e0510f246b17c0650c050ae0d203` |
| `Game` | `<SteamLibrary>/steamapps/common/Unturned` | В этой установке библиотека находится в `D:/SteamLibrary` |
| `Shaders` | `<Desktop>/Исходные шейдеры юнити` | Встроенные шейдеры и включения, пакеты TextMesh Pro 3.0.7 и Post Processing 3.4.0 |
| `Port` | `D:/UnturnedRust` на рабочем ПК | Репозиторий `repo`, выпуски `releases`, результаты агентов `agents/agent-N/outputs` |

Для проверки шрифта откройте `<SDK>/Assets/Resources/UI/Glazier_uGUI/{LiberationSans.asset,Font_Tooltip.mat}`. У материала поле `m_Shader` указывает на GUID `68e6db2ebdc24f95958faec2be5558d6`. В `<Shaders>/com.unity.textmeshpro-3.0.7/package/Package Resources/TMP Essential Resources.unitypackage` найдите по этому GUID запись `pathname` для `Assets/TextMesh Pro/Shaders/TMP_SDF.shader`. Для проверки смешивания цветов используйте также `TMPro.cginc` из того же пакета. Встроенные шейдеры и подключаемые файлы находятся в `<Shaders>/{DefaultResources,DefaultResourcesExtra,CGIncludes}`, постобработка в `<Shaders>/com.unity.postprocessing-3.4.0/package`. Материалы и код этих пакетов служат для сверки и остаются в исходных папках.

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

## Быстрый поиск в PowerShell

Подставьте путь к своей библиотеке Steam. Команды читают локальные файлы. Для другого типа замените категорию, для другого префаба возьмите GUID из его компонента.

```powershell
$desktop = [Environment]::GetFolderPath('Desktop')
$assets = Join-Path $desktop 'Unturned Ассеты Unity/ExportedProject/Assets'
$bundles = 'D:/SteamLibrary/steamapps/common/Unturned/Bundles'

# Поиск по имени и проверка соседней строки на перенос пути
Select-String -LiteralPath "$bundles/core.masterbundle.manifest" -SimpleMatch 'Assets/CoreMasterBundle/Items/Guns/Maplestrike/' -Context 0,1

# Верхнеуровневый ID в определениях оружия
Get-ChildItem -LiteralPath "$bundles/Items/Guns" -Recurse -File -Filter '*.dat' |
    Select-String -Pattern '^ID[ \t]+363[ \t]*$' -List |
    Select-Object -ExpandProperty Path

# Внешняя ссылка из рендерера аптечки в файл материала
$guid = '1c8d8fc579f21d54991d320dd6fa220b'
Get-ChildItem -LiteralPath "$assets/Material" -Recurse -File -Filter '*.meta' |
    Select-String -Pattern "^guid: $guid$" -List |
    ForEach-Object { $_.Path -replace '\.meta$', '' }
```

По ID 363 находится `Guns/Maplestrike/Maplestrike.dat`, по GUID из примера — `Material/Material_1342.mat`. Если ссылка не разрешилась, повторите поиск по всему `$assets`, включая `coremasterbundle`. Для объектов внутри одного префаба сверяйте локальный `fileID`.

Учитывайте категорию при поиске по номеру или имени. Так, ID 54 означает `Ambulance` в `Vehicles` и `Pillar_Pine` в `Items`. Для автомобиля ищите `Assets/CoreMasterBundle/Vehicles/Ambulance/` целиком. Короткое имя совпадает и со статическим объектом на карте. Указанные в определении пути и имя бандла имеют приоритет перед совпадением имён. Файлы `.asset` в игре могут описывать тип и правила, а в Unity-экспорте содержать сериализованные меши, спрайты и другие объекты.

## За пределами инвентаря

В таблице `B` означает `<Game>/Bundles`, `C` — `<A>/coremasterbundle`, `R` — `<SDK>/Assets/Resources/Characters`. Фигурные скобки объединяют варианты пути. Для медведя см. также `SkinnedMeshRenderer` и кости в `Animal_Client.prefab`. Номер проверяйте внутри нужной категории. Для компонентов карты сверяйте определение и экземпляр на уровне отдельно.

| Группа | Определение или размещение | Модель, звук или связанный ресурс |
|---|---|---|
| Медведь, 5 | `B/Animals/Bear/Bear.dat` | `C/animals/bear/{Animal_Client,Animal_Server,Animal_Dedicated,Ragdoll}.prefab`, `C/animals/bear/Roar_0.ogg` |
| Спавн животных | `B/Spawns/Animals/PEI_Wild/PEI_Wild.dat` | `Game/Maps/PEI/Spawns/Animals.dat` |
| Машина скорой помощи, 54 | `B/Vehicles/Ambulance/Ambulance.dat`, `B/Assets/VehiclePhysicsProfiles`, `B/Spawns/Vehicles` | `C/vehicles/ambulance/{Vehicle.prefab,Siren.ogg}`, `C/sounds/CarHorn_03.ogg` |
| Аэропорт, 272 | `B/Objects/Large/Buildings/Airport_0/Airport_0.dat` | `C/objects/large/buildings/airport_0/{Object,Nav,Skybox,Slots}.prefab` |
| Средние и малые объекты | `Game/Maps/PEI/Level/{Objects,Buildables}.dat` | `C/objects/medium/business/atm_0/{Object,Nav}.prefab`, `C/objects/small/business/cardboard_0/Object.prefab` |
| Палитры | `B/Assets/Material_Palettes/Bed.asset` | `C/objects/material_palettes/bed/{Bed_0,Bed_1}.mat` |
| Берёза, 3 | `B/Trees/Birch_0/Birch_0.dat` | `C/trees/birch_0/{Resource,Debris,Stump,Skybox}.prefab` |
| Дверной проём | `B/Items/Structures/Doorway_Birch/Doorway_Birch.dat` | `C/items/structures/doorway_birch/{Item,Structure,Nav,Animations}.prefab` |
| Костёр, 362 | `B/Items/Barricades/Campfire/Campfire.dat` | `C/items/barricades/campfire/Barricade.prefab` |
| Дороги | `B/Assets/Roads/Asphalt_16m/Asphalt_16m.asset` | `C/roads/Asphalt.png` |
| Грунт | `B/Assets/Landscapes/Materials/Germany/Peaks_Cobblestone_00_Material.asset` | `C/terrain/materials/peaks/Cobblestone_00.png` |
| Растительность | `B/Assets/Landscapes/Foliage/Grass/Germany/Peaks_Brambles_00_Foliage.asset` | `C/terrain/foliage/grass/Flowers_00_Mesh.prefab`, `C/terrain/foliage/grass/peaks/Brambles_00_Material.mat` |
| NPC, диалоги, задания и торговцы | `B/NPCs/{Characters/Captain,Dialogues/Armory/Armory_Ace,Quests/Barnacle_Cleanup,Vendors/Armory_Store}/Asset.dat`, рядом `English.dat` | `R/NPC_Client.prefab` |
| Зомби | `B/Assets/Zombie_Difficulty`, `SDK/Assets/Game/Sources/Animations/Characters/Zombie/Basic/Animation.fbx` | `R/{Zombie_Client,Ragdoll_Zombie}.prefab`, `C/sounds/zombies` |
| Эффект, 89 | `B/Effects/Explosions/Beach_0/Beach_0.dat` | `C/effects/explosions/beach_0/{Effect.prefab,Material.mat,Texture.png,Wood.ogg}` |
| Дождь | `B/Assets/Weather/DefaultRain.asset` | `C/effects/weather/{DefaultRainParticles.prefab,DefaultRainAmbience.ogg}` |
| Музыка | `B/Assets/Songs/PEI/PEI.asset` | `C/music/PEI_Loop.ogg` |
| Шаги по бетону | `B/Assets/PhysicsMaterials/Concrete.asset` | `C/effects/physics/footstep/concrete_walk/Footstep_Concrete_Walk.asset` и `C/effects/physics/footstep/concrete_run/Footstep_Concrete_Run.asset`, OGG рядом |
| Приземление, попадания и вода | `B/Assets/PhysicsMaterials` | `C/effects/physics/{bipedland/concrete,bulletimpact/concrete,swim/lightwading}` |
| Предметы на карте и звуки переноса | `B/Spawns/Items`, `Game/Maps/PEI/Spawns/Items.dat` | `C/sounds/inventory/HeavyMetalEquipment.asset` |
| Скин оружия | `B/Skins/Maplestrike/Accelerator/Accelerator.dat` | `C/skins/maplestrike/accelerator/Skin_Primary.mat` |
| Косметические эффекты | `B/Mythics/Burning/Burning.dat` | `C/mythics/burning/System_{Area,First,Hook,Third}.prefab` |
| Счётчик, рыбалка, лазер, самолёт | Соответствующие префабы в корне групп | `C/economy/attachments/Stat_Tracker.prefab`, `C/fishers/Bob.prefab`, `C/guns/Laser.prefab`, `C/level/Dropship.prefab` |
| Меню и редактор | Ветки `C/ui/menu` и `C/ui/edit` | `C/ui/menu/icons/configuration/menuconfiguration/Controls.png`, `C/ui/edit/icons/editordashboard/Terrain.png` |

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

## Звуки предметов

- Начать с `<Game>/Bundles/Items`, затем в `<SDK>/Assets/Runtime/Assembly-CSharp/Unturned/Bundles` проверить `ItemAsset.cs`, подкласс и порядок заполнения. Сопоставить явные ссылки и умолчания с GUID, локальным путём и PathID архива. Проверить `Sounds/Inventory`, `AudioClip`, связанные анимации, префабы и код вызова. Название файла не доказывает применимость. Например, Drop и Tick из `Unturned_Data/resources.assets` используются у косметического ящика, а единственный Equip из этой выборки источников относится к №116.
- [CONTENT-049](assignments/CONTENT-049.md) подготовил локальный `D:/UnturnedRust/agents/agent-2/outputs/item-audio-049`. Пара `interactions.json` и `interactions.pcm` копируется вместе. Источники и смещения в `sources.json`, порядок повторения в README.md. Для воспроизведения исходного журнала брать справочник из `b7a1e10`. Материалы, локальный декодер и личный профиль в Git не помещать. [Параметры событий](AUDIO.md#звуки-предметов--18-декабря-2026).

## Предметы на земле

- Для обучающей карты проверены `<Game>/Maps/Tutorial/Spawns/Items.dat` (таблицы) и соседний `Jars.dat` (точки по регионам). В этом снимке оба файла версии 4. Учитывать пустую таблицу. На входе 24 точки, совпадение проверять по определению. Правила генерации описаны в `Level/LevelItems.cs` и `Settings/PlayConfigData.cs` в дереве Unturned SDK.
- Ориентированную коробку брать из BoxCollider на `Item.prefab`, учитывая положение дочернего узла. Для консервов использовать отдельную модель предмета на земле. Для материалов без Equip геометрия тоже берётся из предмета. Правила выбора цели и размещения см. в `Player/PlayerInteract.cs`, `Managers/ItemManager.cs`, `Player/PlayerInventory.cs` и `UI/Player/PlayerDashboardInventoryUI.cs`.
- В каталоге результатов №2 у `base-motion-044/catalog.json` есть `anim_pickup.json`, действие правой руки на 28 тактов. Взаимодействие с действиями экипировки проверять по `Player/PlayerAnimator.cs` и `Managers/ItemManager.cs`.

## Состояние, содержимое и контрольные записи

От `<SDK>/Assets/Runtime/Assembly-CSharp/Unturned` в ревизии из таблицы корней сверять следующие участки.

- `Inventory/Item.cs`, строки 88–111 и 180–211, и `Managers/ItemManager.cs`, 812 и 881, различают WORLD и выдачу. `Bundles/ItemAsset.cs`, 410–422 и 928–944, задаёт границы состояния. В `<Game>/Bundles/Items/Water/Box_Milk/Box_Milk.dat` строка 11 задаёт `Quality_Max 50`. В остальных 18 определениях локального набора переопределений диапазона не найдено.
- `Settings/PlayConfigData.cs`, 594–682, задаёт шанс полного состояния, настройки категорий и множители. Выбор режима обучения проверять в `MenuPlayUI.cs` и `Provider.cs`. Содержимое смотреть отдельно в `Bundles/ItemFuelAsset.cs`, 27–37 и 61, `Bundles/ItemRefillAsset.cs`, 244–256, `Bundles/ItemGunAsset.cs`, 351–358. [Правило переноса в профиль](CONTENT_PIPELINE.md#состояние-предметов-на-карте).
- В `<Port>/session/work/u3-sdk` сохранён проверочный Git SDK. Для сравнения движения автомата и покачивания рук владелец предоставил локальные видео `D:/Видео/2026-12-17 17-31-21.mp4` и `D:/Видео/2026-12-17 18-06-36.mp4`. Оба пути существуют на 18 декабря. Снимки из буфера обмена временны. Проверенные результаты на стороне порта перечислены в [передаче](reports/2026-12-18-lead-handoff.md).

## Проверки и ограничения снимка

- SHA-256 `<Game>/Bundles/core.masterbundle` равен `a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf`. В `core.masterbundle.manifest` сверены 14 243 пути с учётом регистра, переносов длинных имён и замен расширений `.fbx → .prefab`, `.psd → .png`, `.wav/.mp3/.aiff → .ogg`. Это проверка наличия путей. Содержимое и поведение проверять отдельно.
- После замены расширений остаётся 14 242 разных имени. В `items/barricades/campfire` имена `Campfire.mp3` и `Campfire.ogg` дают одну строку. В экспорте у `Campfire.ogg` и `Campfire_0.ogg` разные GUID. Ссылка в `Barricade.prefab` ведёт к первому. По сверке №2 исходный `campfire.ogg` (PathID `-8051413264227714090`) соответствует `Campfire.ogg` с 732 255 отсчётами на канал, а `campfire.mp3` (PathID `-5270027492592043503`) соответствует `Campfire_0.ogg` с 809 856 отсчётами. Оба файла стерео, 48 кГц. Проверка метаданных не сравнивает звучание.
- В `C` 14 264 файла без `.meta`. Помимо 14 243 путей манифеста, №2 выявил 21 отдельный `.asset` по ClassID, в том числе 16 Mesh и 5 Sprite.
- Экспорт содержит 51 725 файлов, 821 403 902 байта. В том числе 8 282 префаба, 5 482 PNG, 5 227 материалов, 717 клипов, 1 389 OGG и 21 физический материал. В карте ID есть 4 560 объектов Mesh. В отдельной папке Mesh лежат 4 544 файла мешей.
- По сверке №2 найдены 1 040 систем частиц, 444 физических тела и 8 203 коллайдера. Среди них 6 682 Box, 1 312 Mesh, 207 Capsule и 2 Sphere. Из 119 компонентов SkinnedMeshRenderer у 115 заполнены кости и корень.
- №2 сопоставил имена и порядок 2 806 привязок у 1 096 владельцев с индексом 045. Все 717 клипов разрешены однозначно. Из них 708 имеют частоту 30 Гц, шесть — 24 Гц, три — 60 Гц. Для `Swing.anim` учитывать сжатие. Эти числа не подтверждают совпадение всех ключей и воспроизведения.
- В экспорте отсутствуют сцены `.unity` и определения `.dat`. По сверке №2 все 35 файлов шейдеров и 30 C#-файлов в экспорте являются заглушками, встречаются теги `unknown_*` и две неразрешённые ссылки на один GUID резервного атласа LiberationSans SDF. Поведение шейдеров проверять в Vulkan.
- Эти измерения относятся к одному снимку основной поставки. Для Workshop, новой версии и других наборов необходимо повторное сопоставление.

## Жизнь персонажа и травмы · 18 декабря 2026

В дереве `<SDK>/Assets/Runtime/Assembly-CSharp/Unturned` сверять `Player/PlayerInput.cs` (RATE, порядок Life, Stance и Movement), `Player/PlayerLife.cs` (показатели, интервалы, порог кровотечения и onLanded), `Player/PlayerStance.cs` и `Player/PlayerMovement.cs` (бег, прыжок и скорость приземления). Стандартные поля PlayersConfigData в PlayConfigData.cs. Уровень определяется по ссылке из `<Game>/Maps/Tutorial/Config.json` на `<Game>/Bundles/Assets/Levels/Tutorial.asset`. В нём не переопределён порог скорости падения. Проверять заново при смене карты.

Элементы PlayerLifeUI загружаются из `<C>/ui/player/icons/playerlife`. Шесть PNG по 20 × 20 — Health, Food, Water, Virus, Stamina, Oxygen. Файлы по 40 × 40 — Bleeding, Broken, Starved, Dehydrated, Infected, Drowned, AsphyxiatingStatus. Сверять с `UI/Player/PlayerLifeUI.cs` и оригинальной альфой, цвет уже в значках. [Упаковка](../tools/local-launch/life_hud.py) читает папку прежнего профиля и каталог значков. Выход — новая папка только для трёх изменённых файлов. В отдельной копии выпуска подменить эту тройку, проверить SHA-256 и обновить аргумент профиля. Повторить для Normal.

```powershell
python -B tools/local-launch/life_hud.py --source "$Kit/inventory" --icons "$C/ui/player/icons/playerlife" --output "$Staging/inventory"
```

Эффект Bones имеет ID 31 и GUID `663158e0a71346068947b29978818ef7`. От вызова breakLegs пройти по EffectAsset до `<C>/effects/general/bones/Effect.prefab`. AudioSource прямо указывает на Bones.ogg, GUID `a911bde12b9b82e4aa8a4fd05c58e844`. В архиве ключ имеет расширение mp3. Поле fracture в локальном interactions.json ссылается на отдельное определение. В исходной записи 21 888 кадров по два канала, 48 кГц, PCM F32LE 175 104 байта, SHA-256 `42ff22664eaea3154e1eefaf6a075cde52cca399a90238054659c5fdc25630d0`. Не заменять этим эффектом звук поверхности.

## Коллайдеры предметов в мире · 18 декабря 2026

Для переносимого предмета источником формы служит активный компонент на корне `Item.prefab`. У текущих 19 это единственный BoxCollider слоя 13 с единичным масштабом, без триггера и явного физического материала. Проверять принадлежность по ссылке m_GameObject, списку компонентов и родителю Transform. Размеры и центр находятся в локальных координатах. В родной системе меняется знак Z центра, затем применяется общая ориентация. Исходная позиция корня и его поворот заменяются при создании. Визуальный материал, размеры слотов, Icon и размеры видимой сетки не задают форму столкновения.

Контрольная пара для [проверки падения](reports/2026-12-18-rigid.md) — канистра 28 из `<C>/items/fuels/gas/Item.prefab` и кленовый стол 1284 из `<C>/items/barricades/table_rect_maple/Barricade.prefab`. У стола брать MeshCollider установленного объекта. Поле m_Mesh с GUID `6c1405805ef272341ae112f8f6967e99` ведёт через .meta к `<A>/Mesh/Model_0_954.asset`, 52 треугольника. В контрольной сцене с ножками на нулевой высоте столешница занимает 2,5 × 1,875 м на высоте 1,1875 м. Отдельно проверять положение корня установленного объекта и поворот осей.

Для каталога с числовыми ID запустить [инструмент импорта](../tools/local-launch/item_colliders.py). В примере переменные указывают на каталоги из обозначений в начале справочника и на подготовленный профиль. Исходные каталоги используются только для чтения.

```powershell
python -B tools/local-launch/item_colliders.py --items "$Game/Bundles/Items" --prefabs "$C/items" --inventory "$Profile/inventory.json"
python -B tools/local-launch/item_colliders.py --items "$Game/Bundles/Items" --prefabs "$C/items" --inventory "$Profile/inventory.json" --check
python -B tools/local-launch/test_item_colliders.py
```

Первая команда выдаёт массив colliders для ground.json и отдельный список sources с хешами исходных файлов. Список sources хранить в локальном отчёте. В профиле зафиксировать SHA-256 ground.json, в команде запуска обновить SHA-256 inventory.json. Вторая команда проверяет хеш, полноту каталога и все значения формы с точностью f32. Для новой версии перепроверять принадлежность экспорта соответствующему core.masterbundle. Проверить отдельно совпадение начала координат видимой модели и корня, включая model_offset при смещении. Не перемещать коллайдер для компенсации выступающего декора.

Для обычных предметов данного снимка проверены одноимённые DAT, Asset.dat и перенаправление Bundle_Override_Path внутри core.masterbundle. В частности, Cobra_Jam и Cobra используют один префаб. Из 1 170 определений без Pro у 1 156 есть подходящий корневой BoxCollider и у 14 отсутствует коллайдер. Пустая форма, дочерние или составные формы, капсулы, иной масштаб и нестандартные материалы требуют отдельной проверки перед подключением. При таких данных импорт должен сообщить причину отказа. Установка модов, Pro и все разновидности ссылок .asset в этот инструмент не входят.

При проверке всей папки `<C>/items` охвачены 2 298 префабов Item. У 2 248 один корневой Box стандартного масштаба, у пяти иной масштаб. Два префаба сочетают несколько Box, ещё у одного две капсулы, 42 не имеют формы. Это подсчёт префабов, в том числе косметики. Он отличается от числа определений, поскольку путь может быть общим, а часть префабов не имеет прямого владельца. Отсутствие формы не разрешает строить её по видимой сетке.

См. SDK в Assets/Runtime/Assembly-CSharp/Unturned, файлы Bundles/AssetsWorker.cs (307–380), Bundles/Assets.cs (1227–1368), Tools/ItemTool.cs (271–275, 314–345), Managers/ItemManager.cs (157–213, 475–518), а также ProjectSettings/DynamicsManager.asset и ProjectSettings/TimeManager.asset. Разбор пути при смене версии проверять по правилам SDK и манифесту.

## Лечение и входящий урон · 18 декабря 2026

Из каталога выше взять DAT, из соответствующих каталогов в C — Animations.prefab и Use.ogg. Сверить ссылку на GUID анимации и её имя. Для Bandage №95 это A/AnimationClip/Use_34.anim (138 шагов), для Medkit №15 — Use_49.anim (98). Основываться на последнем ключе, m_StopTime у этого экспорта ненадёжен. SDK в Assets/Runtime/Assembly-CSharp/Unturned, Useable/UseableConsumeable.cs 71–155, 226–282, 423–467 и 496–525. Оба восстанавливают здоровье без коэффициента качества, значения 15 и 75. Bleeding_Modifier Heal у обоих, Bones_Modifier Heal у аптечки.

Для воспроизведения запустить tools/local-launch/medical.py с --kit для промежуточного комплекта без Use, --output для нового отдельного каталога и парой повторяемых --bind DAT Animations.prefab Use_N.anim. В каталоге входа нужны positions.bin, preview.json, animations.json из player и оба профиля inventory.json с характеристиками из DAT. Инструмент проверяет GUID, сводит вращения и переносы к локальной системе скелета и записывает клипы и обновлённые манифесты с хешами. В командах запуска зафиксировать новые SHA-256 preview и профилей. Для нового предмета отдельно проверять анимацию самой модели, звук, побочные эффекты и допустимость применения. Исходные данные не изменять.

Урон и броня в том же SDK, Tools/DamageTool.cs 332–464 и 469–580, Player/Player.cs 1989–1999, Zombies/Zombie.cs 2504–2673, Useable/UseableGun.cs 2013. Взрыв использует среднее четырёх коэффициентов защиты и квадрат отношения расстояния к радиусу. У обычной атаки область тела определяет защищающую одежду. Пример свежих Tee Black и Vest Spec Ops даёт множители 0,9505 и 0,6535 после первого износа. У зомби особый порядок выбора одного слоя и целая треть рассчитанного удара по иммунитету.

## Расходники · 18 декабря 2026

В локальном `<Port>/agents/agent-2/outputs/consumables-051/` лежат `catalog.json` (SHA-256 `f0545516c739dc4c7801c731724961ab3b37b774ec796e284951d816c0b336b9`) и `interface.json` (`b923a454648d7bbb78ae74b38bfcca1ba6642bc567db63d2f8698aa1ddf37f0f`). Найти ID в `items`, затем клип по `clips[str(path_id)]`, звуки по `sounds[audio.use]` и `inventory_audio[audio.inventory]`. Для карточки №13 использовать `by_id["13"]`, для GUID — `by_id[by_guid[guid]]`. Исключения и сценарии находятся в `exceptions.json` и `live.md`. У банки №13 модель для рук отличается от предмета на земле. Узлы и контрольные позы проверены отдельно в `<Port>/agents/agent-3/outputs/can-048/`.

Для проверки тактов смотреть `PlayerInput.cs` 1571–1645, `PlayerEquipment.cs` 269–275, 1647–1649, 2631–2670, 2756, 3127–3152, 3324–3353 и `UseableConsumeable.cs` 71–82, 134–155, 495–501. Локальный `<Port>/agents/agent-1/outputs/categories-c84c6c7/measure-hand-tracks.py` перепроверяет длительности и границы каналов по каталогу и файлам `<A>/AnimationClip`. Рядом `hands-envelope.json` и `hands-scale.json`. Сравнение углов и смещений в тестовом комплекте воспроизводится через `compare-hand-tracks.py`, выход `hands-compare.json`.

В SDK сверить `UseableConsumeable.cs` 399–490, `ItemConsumeableAsset.cs` 168–258 и 300, `UseableRefill.cs` 468–655 и `ItemRefillAsset.cs` 373–399. Замена предмета после использования проверяется по `PlayerEquipment.cs` 2058–2082 и `PlayerInventory.cs` 252–274, 354–388. Для предупреждения используется `<Game>/Localization/English/Player/PlayerDashboardInventory.dat`. [Результаты и границы проверки](reports/2026-12-18-consumables.md).

Для плотных кривых рук использовать [held_clips.py](../tools/local-launch/held_clips.py) и Python 3.12. Локальный рабочий каталог W — `<Port>/agents/agent-1/outputs/categories-c84c6c7`. Передать через `--catalog` файл catalog.json из CONTENT-051, через `--assets` каталог A, через `--kit` комплект W/integration-kit и через `--output` новый соседний каталог. Из каталога перейти по animation_source в Animations.prefab и сверить слот по GUID. Запись в bindings.json хранит PathID отдельно от общего клипа рук. Для №13 кривые частей находятся в `<Port>/agents/agent-3/outputs/parts-049/bundle/parts.json`. Поле hook_control используется при сверке. Повторно применять его масштаб нельзя. Для звука локальный каталог `<Port>/agents/agent-2/outputs/consumables-audio-052` содержит events.json и компактную пару в compact. [Сведения о движении](agents/agent-3/GPU-049.md) и [звуке](agents/agent-2/CONTENT-052.md).

Для повторения проверки задать NATIVE_INTERACTION_PROFILE путём к W/hand-kit, NATIVE_ACTION_SAMPLES путём нового файла за пределами Git. Запустить через tools/dev.ps1 для №1 тесты native-client с фильтрами local_packed_action_samples и local_consumable_clips по отдельности, аргументы тестов `--ignored --nocapture --test-threads=1`. Из корня репозитория проверить файл через `python -B W/verify-shared-samples.py <файл>` с NumPy. Контрольный образец W/hand-samples2.json. Проверка привязана к контрольному каталогу и поколению W/hand-kit.

Проверка W/verify-action-sound.py связывает локальные GUID, длительности и PathID из hand-kit с CONTENT-051 и событиями CONTENT-052. На выходе W/sound-expected.json, SHA-256 `308e97765581aa1a325e1dd90b8ae901782e1af0370196dac8d041eb165f27d1`. При испытании микшера сопоставить ожидаемые слоты до смещения в банк движения, уровень у ближней границы и диапазон высоты звука.

## Оружие, режимы и эффекты выстрела · 18 декабря 2026

Это сверка данных перед боевой системой. Стрельба в прототипе ещё не реализована. Локально выполнить `python -B tools/local-launch/weapon_audit.py <Bundles/Items> <ExportedProject/Assets/coremasterbundle>`. Перенаправлять результат за пределы Git. Нужна также соседняя папка Bundles/Spawns/Items. Повторный запуск дал идентичный JSON. Срез штатных определений без Workshop, Pro и карт содержит 61 Gun, 59 Magazine, 48 Sight, 5 Tactical, 3 Grip и 14 Barrel. Две проверки по спискам и по пересечению множеств совпали для 7 869 пар, включая 2 542 формально совместимые. Это список типов, без гарантии появления в добыче. Записи без локализованного названия, включая встроенные детали, сохранены отдельно от вопроса их доступности. У трёх турелей 1300, 1394, 1471 нет крепления Magazine в Item. Их модель в машине проверять отдельно.

- SDK ItemGunAsset.cs 489–515, 938–1044, 1239–1241, ItemCaliberAsset.cs 197–200, Inventory/Items.cs 187–258, PlayerInventory.cs 296–310 и UseableGun.cs 2315–2932, 4005–4032, 5124–5341. Нужен слот требуемого типа. Использовать Magazine_Calibers для магазинов и Attachment_Calibers для остальных. Если второе отсутствует, брать первое. В старом формате оба берут Caliber. Пустой список у детали разрешён только при выключенном Requires_NonZero_Attachment_Caliber. Нулевое число в непустом списке остаётся обычным числом. В меню искать в переносимом инвентаре с ненулевым количеством, без слотов оружия и открытого хранилища. Быстрая перезарядка выбирает первый магазин с наибольшим остатком. Для №1362, 1375, 1377 в Germany стартовый магазин №6. №1337 выбирает через GUID таблицы Spawns/Items/Paintball_Hopper из шести равновесных вариантов.
- У №363 Maplestrike слоты всех пяти типов. Магазины №6 Military Magazine на 30, №17 Military Drum на 100, №1177 Military Tracer Magazine, №1200 Military Fragmentation Magazine и №1490 Swissgewehr Magazine по 20. Начальный прицел №364. Для №97 Colt включены Tactical, Barrel и Magazine, подходит магазин №98 на 7 и дульная насадка №477. Наличие узла в модели само по себе не разрешает слот.
- По кадру владельца 3423×1438 видны 30/30, Semi [V], Military Magazine [T]. Это одиночная стрельба. По UseableGun.cs 408–470, 3649–3680, 4036–4110, 4401–4475, 5344–5382 режим Safety блокирует выстрел. При прицеливании переключение недоступно. У №363 цикл с начального режима Auto → Safety → Semi, у №97 Semi → Safety. У 10 из 61 определений Safety отсутствует. Учитывать реальные клавиши. Панель внизу справа занимает 30% ширины контейнера и 70 пикселей по высоте. Патронам отведено 35% панели. При остатке ниже Ammo_Per_Shot они красные. Под режимом выводится магазин цветом редкости.
- Кадр 3440×1440 и UseableGun.cs 3546–3622, 4114–4198. В первом лице проецировать крепления камерой рук. На кадре центры примерно Barrel (1291,194), Tactical (1469,351), Grip (1560,628), Sight (2499,765), Magazine (1719,1023). Смещения в осях каждого крепления в метрах соответственно вверх 0.05, ноль, назад 0.05, вверх и вперёд по 0.05, назад 0.1. Это контрольные точки конкретного кадра. Для третьего лица есть другая раскладка.
- Проверены Bundles/Items/Guns/Maplestrike, Barrels/Military_Suppressor, Military_Muzzle и экспорт items/barrels. В обычной ветви shoot() по UseableGun.cs 681–693, 739–846, 936–939, 3338–3362, 3469–3508, 3917–3945, 4797–4835 и ItemBarrelAsset.cs 42–56 глушитель и пламегаситель занимают один слот. Отсутствие насадки означает штатный Shoot, громкость 1, дальность затухания 512 м и штатную вспышку. №7 Silenced заменяет Shoot, громкость 0.3, дальность 256 м, без обычного оповещения ИИ. Сохраняет вспышку и не блокирует трассер. №150 Braked подавляет вспышку, её свет и трассер, звук и оповещение штатные. У обеих насадок износ 2 после выстрела. При нулевом качестве обработчики света и звука используют обычное поведение. Точку эффекта брать из Muzzle насадки или отступать вверх на 0.25 м при отсутствии узла. Без насадки локальное смещение нулевое. Гильзы обрабатываются отдельно. Высота звука 0.975–1.025. Не распространять правила shoot() на project() без проверки.
- Muzzle 3 → Bundles/Effects/Guns/Muzzle_0 → effects/guns/muzzle_0/Effect.prefab. В префабе один ParticleSystem и Light. Отдельный дым на основании названия предмета не добавлять. Свет выключается после строго более 0.05 секунды. Проверить обе камеры, частицы, гильзы, звук и пограничный выстрел при износе в оригинале. Кадры владельца не фиксируют момент выстрела.

## Пакеты расходников для локальной проверки · 18 декабря 2026

- [События](agents/agent-2/CONTENT-052.md) → [item_audio.py](../tools/local-launch/item_audio.py). На вход подаются каталог с events.json и подпапкой compact, доверенная сумма events.json через --events-sha256 и новый выходной каталог. Таблица событий закрепляет хеши компактного манифеста и PCM. Полученный interactions.json версии 2 и interactions.pcm используют [общий выход](AUDIO.md). Правила относятся к вызовам конкретного предмета. У фляги звук привязан к питью, заполнение остаётся отдельной операцией.
- [Геометрия мира](agents/agent-2/CONTENT-053.md) → [item_world.py](../tools/local-launch/item_world.py). Источники по порядку — каталог базового инвентаря, ready, подготовленный шрифт и новая папка. Передать проверенные суммы inventory.json, files.json и glyphs.json через --inventory-sha256, --files-sha256 и --font-sha256. Флаг --existing-only ограничивает замену уже доступными ID. Только при подготовке местного тестового профиля Normal из карты Tutorial добавлять --new-world-quality для выбора качества при появлении ранее пропущенных определений. Не применять этот флаг к сохранённым экземплярам. Полный набор пока предназначен для проверки каталога и земли. Оба режима создают только пять файлов для локальной сборки. Другие составляющие профиля нужны отдельно.
- [Шрифт](../tools/local-launch/new-dashboard-font.ps1) берёт буквенные коды названий через необязательный -Catalog с путём к inventory.json. В SDK Assets/Resources/UI/Glazier_uGUI/LiberationSans.asset связать m_Unicode с m_GlyphIndex, затем с m_Index и m_GlyphRect. Для Salmon Meunière код 232 соответствует индексу 170. Символы исходного набора сохранены. [Описание сверки](reports/2026-12-18-consumables.md).

## Нормали моделей персонажа · 21 декабря 2026

В SDK под `Assets/Game/Sources/Models/Characters` проверить `Human/Model_0.fbx`, `Ragdoll/Model_1.fbx`, `Viewmodel/Model_0.fbx` и соседние метаданные. Импорт вычисляет нормали, угол 45°. В предоставленном экспорте под `Assets/Mesh` у Human файл `Model_0_84.asset`, у Ragdoll `Model_1_613.asset`. В поставляемых ресурсах клиента сопоставлены Mesh 1815, 1818 и 1820 соответственно. При смене версии заново сверить идентичности через префабы. Сопоставлять по позиции и UV с обращением V. Исходный порядок вершин отличается. В текущем комплекте вершины рук входят в первую сетку. Не объединять раздельные углы по совпадающей позиции.
