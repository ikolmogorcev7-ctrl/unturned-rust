# Объём SDK и фактическое покрытие Rust-портом

Проверено 7 декабря 2026 года по ревизии
[`c8f74c43e229e0510f246b17c0650c050ae0d203`](https://github.com/SmartlyDressedGames/U3-SDK/tree/c8f74c43e229e0510f246b17c0650c050ae0d203)
официального U3 SDK. Это инвентаризация исходников и границ первого рабочего
среза, а не утверждение о полном изучении или переносе SDK.

## Метод и измеренный объём

Имена файлов получены командой `git ls-tree -r --name-only` для указанной
ревизии. Посчитаны пути с окончанием `.cs`; полная выгрузка ресурсов и запуск
Unity не выполнялись. Отдельно прочитаны `Regions.cs` и начальные участки
`DatParser.cs`, `DatTokenizer.cs`, `DatTokenizerTests.cs`. Остальные строки
матрицы ниже подтверждают наличие исходных файлов, но не аудит их поведения.

Для первого игрового среза дополнительно сверены базовые параметры и ветки
движения в `PlayerMovement.cs`, `PlayerLook.cs`, `PlayerStance.cs`, а также
гравитация проекта. Подробный охват и отличия нового контроллера:
[PLAYER.md](PLAYER.md). Это не полный аудит всех состояний персонажа.

В дереве **1959 файлов C#**, включая генерируемый код, тесты, редакторские
инструменты и сторонние интеграции. Из них **1658** находятся в
`Assets/Runtime/Assembly-CSharp/`, а **1118** — в его подкаталоге `Unturned/`.
Количество файлов не является процентом готовности игры.

| Группа SDK | Число `.cs` |
| --- | ---: |
| `Assets/Runtime/Assembly-CSharp/` | 1658 |
| `Assets/com.rlabrecque.steamworks.net/` | 107 |
| `Assets/Editor/` | 49 |
| `Assets/Runtime/SDG.Glazier/` | 35 |
| `Assets/Runtime/UnturnedDat/` | 26 |
| `Assets/Tests/` | 26 |
| `Assets/Runtime/SystemEx/` | 18 |
| `Assets/Runtime/UnityEx/` | 18 |
| `Assets/Runtime/SDG.NetPak/` | 11 |
| `Assets/Runtime/SDG.NetTransport/` | 5 |
| `Assets/Runtime/SDG.HostBans/` | 3 |
| `Assets/Runtime/LiveConfig/` | 2 |
| `JenkinsBootstrapper/` | 1 |

Крупные группы внутри `Assets/Runtime/Assembly-CSharp/Unturned/`: `Bundles/`
236, `Level/` 106, `Command/` 95, `UI/` 86, `Sleek/` 62, `Interactable/` 55,
`Managers/` 52, `ModHooks/` 46, `Player/` 44, `Provider/` 44. Вне этого
подкаталога находятся, например, `Framework/` с 200 файлами и `NetGen/` со
107 файлами. Поэтому перенос одних классов персонажа не покрывает весь SDK.

## Матрица систем

Чтобы пути оставались читаемыми, далее используются точные префиксы:

- `U/` = `Assets/Runtime/Assembly-CSharp/Unturned/`.
- `F/` = `Assets/Runtime/Assembly-CSharp/Framework/`.
- `D/` = `Assets/Runtime/UnturnedDat/`.

Каждый путь относится к зафиксированной выше ревизии. «Нет» означает, что
соответствующая система оригинала ещё не перенесена.

| Система | Исходные точки SDK | Фактическое состояние Rust |
| --- | --- | --- |
| Координаты регионов | `U/Regions/Regions.cs` | Частично: сетка 64×64, размер 128, преобразования X/Z, границы, выбор по ограничивающему квадрату радиуса и clamp. Сетевой сбор клиентов из этого класса не перенесён. |
| Текстовый формат ресурсов | `D/DatTokenizer.cs`, `D/DatParser.cs`, `D/DatDictionary.cs`, `D/DatList.cs` | Нет. JSON собственного прототипа не читает SDK `.dat`. |
| Реестр и типы ресурсов | `U/Bundles/Assets.cs`, `U/Bundles/Asset.cs`, `U/Bundles/ItemAsset.cs`, `U/Bundles/Bundle.cs` | Нет. Демо-кубы не являются оригинальными моделями или AssetBundle. |
| Карта, объекты и ландшафт | `U/Level/Level.cs`, `U/Level/LevelInfo.cs`, `U/Level/LevelObjects.cs`, `U/Level/LevelGround.cs`, `F/Landscapes/Landscape.cs` | Нет. Есть собственная генерируемая тестовая сцена и плоскость. |
| Освещение, эффекты и звук | `U/Level/LevelLighting.cs`, `U/Managers/LightingManager.cs`, `U/Managers/EffectManager.cs` | Нет эквивалентности. Новый Vulkan-путь выводит тестовую цветную геометрию; оригинальные материалы, свет, эффекты и звук не перенесены. |
| Персонаж и выживание | `U/Player/PlayerInput.cs`, `U/Player/PlayerMovement.cs`, `U/Player/PlayerLife.cs` | Частично: управляемый персонаж с базовыми параметрами SDK, WASD, бегом, прыжком, мышью и новым AABB-контроллером. Полная модель движения, выживание и состояния `PlayerLife` ещё не перенесены. См. `PLAYER.md`. |
| Инвентарь, экипировка и крафт | `U/Player/PlayerInventory.cs`, `U/Player/PlayerEquipment.cs`, `U/Player/PlayerCrafting.cs` | Нет. |
| Оружие и предметы в мире | `U/Useable/UseableGun.cs`, `U/Managers/ItemManager.cs`, `U/Bundles/ItemAsset.cs` | Нет. |
| Строительство | `U/Managers/BarricadeManager.cs`, `U/Managers/StructureManager.cs` | Нет. |
| Зомби и животные | `U/Zombies/Zombie.cs`, `U/Managers/ZombieManager.cs`, `U/Managers/AnimalManager.cs` | Нет. Движущиеся кубы не являются переносом AI. |
| Транспорт | `U/Interactable/InteractableVehicle.cs`, `U/Managers/VehicleManager.cs`, `U/Bundles/VehicleAsset.cs` | Нет. |
| Задания | `U/Player/PlayerQuests.cs` | Нет. |
| Игровой интерфейс | `U/Menu/MenuUI.cs`, `U/UI/Menu/Play/MenuPlayUI.cs`, `Assets/Runtime/SDG.Glazier/` | Нет. Консольный лаунчер — отдельная новая Rust-программа, без оригинального меню. |
| Сеть и платформенная интеграция | `U/Provider/Provider.cs`, `Assets/Runtime/Assembly-CSharp/SteamworksProvider/SteamworksProvider.cs`, `Assets/Runtime/SDG.NetPak/` | Нет. Параллельная локальная симуляция не реализует сервер, репликацию, Steam или совместимость протокола. |
| Сохранения оригинала | `U/Managers/SaveManager.cs`, `U/Files/ReadWrite.cs`, `U/Files/Data.cs` | Нет. Реализован только собственный версионированный JSON состояния прототипа. |

Собственные рабочие потоки Rayon проверяются отдельно от механик SDK.
Существующие тесты подтверждают детерминизм локальной симуляции, базовые
столкновения, сохранение её состояния и математику регионов. Они не являются
сравнительным прогоном Unturned. Особое округление `f32` возле +4096 в
исходном `tryGetCoordinate` сохранено и проверяется отдельным тестом.

## Следующий проверяемый этап: данные до игрового мира

1. Реализовать Rust-токенизатор и дерево текстового `.dat` по `D/DatTokenizer.cs`
   и `D/DatParser.cs`: флаги, пары ключ/значение, словари `{}`, списки `[]`,
   строки в кавычках, escape-последовательности, комментарии, LF/CRLF и
   сообщения об ошибках с номером строки. Политику повторных ключей и ошибок
   взять из исходника, а не предполагать.
2. Перенести контрольные примеры из
   `Assets/Tests/UnturnedDat/DatTokenizerTests.cs`, `DatParserTests.cs` и
   `DatParserErrorTests.cs`. Сохранять происхождение производных фикстур и
   сверять ожидаемые токены/дерево/ошибки с той же ревизией SDK. Тесты
   форматирования с метаданными находятся в соседних `DatParserMetadata*Tests.cs`.
3. Добавить отдельную команду инвентаризации явно выбранного каталога данных:
   относительный путь, тип ресурса, ID/GUID при наличии, зависимости, ошибка
   чтения и происхождение. Команда должна читать данные и писать отчёт в
   отдельный каталог, не изменяя исходный каталог и сохранения игры.
4. Для карты сначала разобрать вызовы чтения в `U/Level/Level.cs`,
   `U/Level/LevelInfo.cs` и `U/Files/ReadWrite.cs` и зафиксировать разновидности
   файлов. Расширение `.dat` само по себе не доказывает текстовый формат;
   двоичные файлы карты потребуют отдельных читателей и фикстур.
5. Проверить небольшой точно установленный по происхождению ресурс и набор
   метаданных карты: получить воспроизводимый отчёт о распознанных полях и
   неразрешённых ссылках. Примеры настоящих ассетов и тесты по ним добавлять
   после проверки состава и прав; до этого использовать синтетические и
   лицензионно допустимые SDK-фикстуры.

Условие готовности этого этапа: автотесты парсера проходят, инвентаризатор
повторяемо читает выбранные контрольные данные и показывает ошибки без
изменения источника. Загрузка моделей, оригинального ландшафта и визуальное
совпадение останутся следующими отдельными этапами. Условия SDK и ограничения
ресурсов описаны в [PROVENANCE.md](PROVENANCE.md); общий порядок работ — в
[ROADMAP.md](ROADMAP.md).
