# Объём SDK и фактическое покрытие Rust-портом

Исходная инвентаризация — 7 декабря, покрытие уточнено 9 декабря 2026 года по ревизии
[`c8f74c43e229e0510f246b17c0650c050ae0d203`](https://github.com/SmartlyDressedGames/U3-SDK/tree/c8f74c43e229e0510f246b17c0650c050ae0d203)
официального U3 SDK. Это инвентаризация исходников и границ первого рабочего
среза, а не утверждение о полном изучении или переносе SDK.

На 13 декабря 2026 приняты [INT016](reports/2026-12-13-integration-16.json), [INT017](reports/2026-12-13-integration-17.json) и [статический кадр B2B2D](reports/2026-12-13-character-frame.json). Таблица SDK подтверждает две строки LODGroup у Third. Номер для кадра указан явно в порядке UPOSCHR1. Соответствие идентификаторов разных источников и выбор уровня во время игры требуют отдельных доказательств.

## Подбор с земли · 18 декабря 2026

[Сценарии подбора и точные границы проверки](reports/2026-12-18-world-pickup.md) включают живую проверку на Yukon и Germany, сопоставление с SDK и прогоны Rust/Vulkan. Поддержаны взаимодействие по лучу, единое размещение с Nearby, возврат на землю, редкость, состояние и выбор анимации.

## Проверка поведения механик

После каждой новой функции обязательно повторно сверить общий сценарий и граничные случаи с оригинальной игрой и прототипом. Совпадение должно быть точным. Зафиксировать ожидаемое, фактическое, версию, параметры и доказательства. При расхождении исправить и повторить. Без подтверждения не считать функцию принятой и не переводить на неё запуск. У вариантов одной механики дополнительно проверять индивидуальные данные и привязки.

Для каждой новой механики и каждого изменения составить список всех применимых сценариев. Уточнение владельца от 18 декабря действует и во время его отсутствия. Владелец разрешил №1 при необходимости открывать оригинал и самому проверять механики в игре. Сверять также кадры владельца. Тесты в одиночной игре, сохранять миры, настройки и персонажей, после проверки возвращать паузу. Указывать, что наблюдалось в оригинале, что выведено из данных и что подтверждено только тестами прототипа. Найденные отличия закреплять тестами. Ресурсы и код для сверки искать по [справочнику источников](CONTENT_SOURCES.md).

- Определить предмет по видимым признакам и пояснениям. Проверить ID, путь и ссылки на префаб, модель, коллайдер, клипы и параметры по применимости. Проверить условие срабатывания в SDK. При пробелах продолжить поиск в остальных подключённых папках. Если варианты неразличимы, указать неопределённость. Отделить вывод по кадру от вывода по коду. Скриншот показывает положение в конкретный момент. Для движения полезны последовательные кадры или описание, для звука — описание или запись. Один кадр сам по себе не доказывает траекторию или момент воспроизведения. Пока кадра нет, можно проверять источники и прототип с пометкой о границах сравнения.
- Задать версию игры, режим, настройки, исходное состояние, последовательность ввода и наблюдаемый результат. Для интерфейса учитывать разрешение и масштаб, для движения и анимаций ещё и время, частоту кадров, стойку и вид камеры.
- Проверить успешное действие, повтор, отказ, предельные значения, отмену, потерю цели, прерывание другой командой, смену предмета и взаимодействие с другими системами. По решению владельца от 18 декабря живую сверку общей механики проводить на одном показательном предмете. На других совместимых объектах проверять параметры по данным оригинала и повторять автоматические тесты. Например, для общей физики образцом служит канистра, форма каждого другого предмета берётся из его префаба. Отдельная механика получает самостоятельный образец. Проверить как видимый результат, так и сохранность игрового состояния.
- Разделять наблюдения в запущенной игре, переданные владельцем записи, выводы из SDK и проверки прототипа. Сохранять результат для каждого сценария. Для непроверенных ветвей указать причину и способ проверки. Если требуется изменение сохранения, использовать отдельную тестовую среду. Отсутствие безопасного сценария отметить явно.
- Зафиксировать различия, включая согласованные владельцем отклонения. По одному совпавшему кадру или только по тестам прототипа нельзя подтверждать полное совпадение механики.

## Названия предметов и время сообщений · 17 декабря

В установленной Unturned 3.26.3.16 проверены запуск и главное меню при 3440×1440. Игровую сессию не открывали. Обработчик обучения в `MenuPlayUI.cs` (78–91) удаляет прежние данные Tutorial выбранного персонажа. Для живой проверки внутри мира требуется отдельное сохранение.

- **Наведение.** Проверены `Glazier_uGUI.CreateTooltip` (515), материал и шейдер из [справочника](CONTENT_SOURCES.md). В кадре прототипа при масштабе 1,000 сравнили буквы Maplestrike с фрагментом оригинала от владельца. На 388 цветных пикселях эталона среднее абсолютное отклонение по каналам RGB уменьшилось с 7,63 до 0,43 из 255. Фон и тень в замер не вошли. Для кириллицы остаётся запасная отрисовка без поля расстояний.
- **Применимость.** В отдельной диагностической сборке на Vulkan при 3440×1440 и 1920×1080 проверены 19 названий, редкость, правая граница экрана и наведение на оба оружейных слота. Отдельный профиль добавляет двадцатое длинное название через данные. Для остальных названий попиксельного эталона нет.
- **Сообщение при выборе.** `UseableFuel.cs` (525, 548) передаёт процент наполнения. `PlayerUI.cs` (976, 1677) задаёт две секунды реального времени. В прототипе проверены появление, истечение срока с предметом в руках, повторное взятие и отмена. Тесты охватывают обновление инвентаря без перезапуска отсчёта и замену на `Missing Space`. Состояние предмета в панели привязок от этого таймера не зависит.

## Подсказка лестницы · 17 декабря

В [3958059](reports/2026-12-17-ladder-hint.md) проверены PlayerUI, PlayerInteract, InteractableLadder и uGUI. Поддержана проекция трансформа секции Tutorial без дочернего Target. Из наблюдения владельца следует отсутствие контура лестницы. Это ограничение конкретного сценария. Другие интерактивные объекты и полный импорт Target остаются вне проверки.

## Метод и измеренный объём

Имена файлов получены командой `git ls-tree -r --name-only` для указанной
ревизии. Посчитаны пути с окончанием `.cs`; полная выгрузка ресурсов и запуск
Unity не выполнялись. На первоначальном шаге прочитаны `Regions.cs` и начальные участки
`DatParser.cs`, `DatTokenizer.cs`, `DatTokenizerTests.cs`. Остальные строки
матрицы подтверждали наличие исходников. Последующие проверенные участки
перечислены отдельно; отсутствие полного аудита поведения остаётся ограничением.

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
| Текстовый формат ресурсов | `D/DatTokenizer.cs`, `D/DatParser.cs`, `D/DatDictionary.cs`, `D/DatList.cs` | Частично проверено: `native-dat`, 25 тестов, пять исходных строк SDK. ASCII-ключи, UTF-8 значения, strict/recovery и лимиты; Unicode-сравнение ключей и редакторские метаданные не перенесены. См. `DAT.md`. |
| Реестр и типы ресурсов | `U/Bundles/Assets.cs`, `U/Bundles/Asset.cs`, `U/Bundles/ItemAsset.cs`, `U/Bundles/Bundle.cs` | `inspect`: инвентаризация SHA-256, источника, Type/ID/GUID/Name и конфликтов; контейнеры всё ещё классифицируются `unsupported_container`. Отдельный `import-tutorial`: частичный offline UnityFS/LZMA reader и разрешение выбранных официальных объектов/материалов до нативного кэша. Полный реестр, все зависимости/ресурсы и Workshop ещё не реализованы. См. CONTENT_PIPELINE.md. |
| Карта, объекты и ландшафт | `U/Level/LevelObjects.cs`, `U/Level/LevelObject.cs`, `U/Level/LevelPlayers.cs`, `F/Landscapes/Landscape.cs`, `F/Landscapes/LandscapeTile.cs` | Частично: оригинальный участок Tutorial 256×256 м, четыре исходные heightmap/splatmap, 47 экземпляров шести моделей, GUID/instance ID и базовые материалы. Правила root pose/scale и offset нового spawn сверены с SDK. Полная карта, объекты других типов, holes, foliage и игровые взаимодействия не приняты. См. TUTORIAL_PREVIEW.md. |
| Освещение, эффекты и звук | `U/Level/LevelLighting.cs`, `U/Managers/LightingManager.cs`, `U/Managers/EffectManager.cs`, `U/Player/PlayerMovement.cs`, `U/Bundles/PhysicMaterialCustomData.cs`, `U/ModHooks/OneShotAudioDefinition.cs` | Частично: source movement event observer/native PCM output foundation, read-only original AudioClip audit и один bounded decode приняты. Игровые bindings/3D ещё AUDIO-001B. GPU-004 исполняет synthetic MaterialScene template, source Standard/lighting/normal maps/decal/effect parity не подтверждён. См. AUDIO и CONTENT-004-SDK. |
| Персонаж и выживание | `U/Player/PlayerInput.cs`, `U/Player/PlayerMovement.cs`, `U/Player/PlayerLife.cs`, `U/Provider/Provider.cs` | Частично: WASD, бег, прыжок, мышь; собственные AABB/heightfield/triangle столкновения. На контрольном участке проверено движение по исходному полу; новый spawn получает SDK offset +0,5 м. Ступеньки, лазание, полный Capsule/TerrainCollider, выживание и PlayerLife остаются неполными. См. PLAYER.md и TUTORIAL_PREVIEW.md. |
| Инвентарь, экипировка и крафт | `U/Player/PlayerInventory.cs`, `U/Player/PlayerEquipment.cs`, `U/Player/PlayerCrafting.cs` | Нет. |
| Оружие и предметы в мире | `U/Useable/UseableGun.cs`, `U/Managers/ItemManager.cs`, `U/Bundles/ItemAsset.cs` | Нет. |
| Строительство | `U/Managers/BarricadeManager.cs`, `U/Managers/StructureManager.cs` | Нет. |
| Зомби и животные | `U/Zombies/Zombie.cs`, `U/Managers/ZombieManager.cs`, `U/Managers/AnimalManager.cs` | Нет. Движущиеся кубы не являются переносом AI. |
| Транспорт | `U/Interactable/InteractableVehicle.cs`, `U/Managers/VehicleManager.cs`, `U/Bundles/VehicleAsset.cs` | Нет. |
| Задания | `U/Player/PlayerQuests.cs` | Нет. |
| Игровой интерфейс | `U/Menu/MenuUI.cs`, `U/UI/Menu/Play/MenuPlayUI.cs`, `Assets/Runtime/SDG.Glazier/` | Нет. Консольный лаунчер — отдельная новая Rust-программа, без оригинального меню. |
| Сеть и платформенная интеграция | `U/Provider/Provider.cs`, `Assets/Runtime/Assembly-CSharp/SteamworksProvider/SteamworksProvider.cs`, `Assets/Runtime/SDG.NetPak/` | Нет. Параллельная локальная симуляция не реализует сервер, репликацию, Steam или совместимость протокола. |
| Steam Workshop, пользовательские карты и контентные моды | `U/Bundles/Assets.cs`, `U/Bundles/Bundle.cs`, `U/Provider/Provider.cs`, `U/ModHooks/` — начальные точки для дальнейшего аудита | Нет. Чтение подписок, импорт, зависимости, обновление кэша, проверка происхождения и совместимость по типам контента ещё не реализованы. Точные исходники Workshop уточнить по зафиксированной ревизии до реализации. |
| Плагины и API расширений | `U/ModHooks/` и используемые фактическими плагинами API SDK; фреймворки и версии уточнить инвентаризацией | Нет. Нативный API, перенос существующих плагинов и поведенческая совместимость обязательны, ещё не реализованы. |
| Редактор уровней и инструменты моддинга | `U/Edit/`, `Assets/Editor/`, SDK-редакторские инструменты и Devkit (точные контракты уточнить аудитом) | Нет. Отдельный графический Rust/Vulkan-редактор и функциональность авторинга обязательны; план и приёмка в EDITOR.md. |
| Сохранения оригинала | `U/Managers/SaveManager.cs`, `U/Files/ReadWrite.cs`, `U/Files/Data.cs` | Нет. Реализован только собственный версионированный JSON состояния прототипа. |

Собственные рабочие потоки Rayon проверяются отдельно от механик SDK.
Существующие тесты подтверждают детерминизм локальной симуляции, базовые
столкновения, сохранение её состояния и математику регионов. Они не являются
сравнительным прогоном Unturned. Особое округление `f32` возле +4096 в
исходном `tryGetCoordinate` сохранено и проверяется отдельным тестом.

## Исходный план этапа данных и его текущая граница

Пункты 1–3 следующего плана реализованы в `native-dat`/`inspect` с
ограничениями [DAT.md](DAT.md). Пункты 4–5 частично реализованы на Tutorial
в отдельном offline-импорте, описанном ниже; это ещё не общая приёмка всех
форматов карты, ресурсов и модификаций. Список сохранён как исходный объём
работ, а не утверждение, что уже работающие читатели нужно писать заново.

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
изменения источника. Частичная загрузка моделей и ландшафта теперь проверена
на Tutorial; полное визуальное совпадение остаётся отдельной задачей. Условия SDK и ограничения
ресурсов описаны в [PROVENANCE.md](PROVENANCE.md); общий порядок работ — в
[ROADMAP.md](ROADMAP.md).

На том же этапе данных учесть Workshop: инвентаризатор должен уметь различать
оригинальные ресурсы и разрешённые локальные пакеты модов, сохранять Workshop
ID, ID/GUID ассетов, версии и зависимости. Исследовать форматы `.asset`,
`.masterbundle`, `.unity3d` и бинарные разновидности `.dat` по исходникам
и контрольным образцам, не заявляя поддержку до тестов. Ранний контрольный
импорт должен включить небольшой разрешённый контентный мод; пользовательскую
карту и сложные механики проверять по мере реализации соответствующих систем.
Отдельно фиксировать отсутствие поддержки Unity Mod Hooks и плагинов C#,
пока не разработаны проверенные нативные эквиваленты.

## Контрольный импорт Tutorial — 9 декабря 2026

`native-assets import-tutorial` прочитал установленный официальный Tutorial,
разрешил mesh/material/texture/transform и создал отдельный версионированный
локальный кэш. Входные файлы не изменяются; исходные ресурсы, decoded scratch
и cache в репозиторий не добавляются. Самостоятельная метка игровой версии
не считается подтверждением совпадения версии установки с SDK.

Дополнительно сверены `F/Landscapes/Landscape{,Tile}.cs`,
`U/Level/Level{Objects,Object,Players}.cs`, `U/Files/River.cs`,
`U/Bundles/{MasterBundle,ObjectAsset,LandscapeMaterialAsset}.cs`,
`U/Provider/Provider.cs`. Источники и правила осей/height/splat, замены root
pose, масштаба и нового spawn +0,5 м: [CONTENT_PIPELINE.md](CONTENT_PIPELINE.md).
Проверены не все ветки этих исходников.

Контрольный Vulkan-прогон 120 кадров завершился без validation errors:
47 instances, 98658 vertices, семь текстур (7340032 байта RGBA), 23 box collider
и 1664 mesh triangles; один upload 3551688 байт, 32 исходных fingerprint.
Персонаж переместился на 10,5 м,
прыгнул и остался на исходном полу Y≈33,82535. Подробный сценарий:
[TUTORIAL_PREVIEW.md](TUTORIAL_PREVIEW.md). Это не сравнительный прогон с
оригинальной игрой и не подтверждение её графики/физики в полном объёме.
Локально пройдены 132 обычных автотеста, два GPU-теста и пять CPU-маршрутов
по импортированной сцене. Статус удалённого CI проверяется отдельно.
Для разрушаемых Camera/Poster применено исходное начальное состояние
Alive/Dead; это не реализация разрушения и восстановления объектов.

Для следующей приёмки нужны исходные shader effects/lighting/decals,
normal/transparency, точные terrain materials вместо preview bake 512×512,
анимации и игровые состояния объектов, полный capsule/slope-паритет, предметы/AI,
меню, масштабирование карты и цикл редактора. Полный конвейер данных ещё
не принят. Условия и ограничения ресурсов: [PROVENANCE.md](PROVENANCE.md),
общий порядок: [ROADMAP.md](ROADMAP.md).

## Учёт полноты контента и расширений

В дополнение к матрице систем вести по мере импорта машинно проверяемый
реестр официального контента соответствующей версии игры и установленных
пользователем Workshop-пакетов и плагинов (без предположений об их составе).
Сопоставлять идентификаторы, зависимости, тип, источник/версию, права,
статус импорта и поведенческой проверки; перечислять пропуски и блокеры.
Для плагинов учитывать фреймворк, API, конфигурацию и доступность исходников;
проверять нативный эквивалент по сценариям оригинала. Ни число файлов C#,
ни количество импортированных моделей не доказывают полноту контента.

## Актуальное дополнение: ступени и вертикальные лестницы

Перенесены grounded step-up до0,4м, ограниченный спуск и автоматическое
лазание по исходным Ladder-триггерам. Проверены10 оригинальных объёмов,
верхние выходы, связанные секции, удержание/спуск/поворот, перекрытые подходы.
Обычного ступенчатого марша в Tutorial нет; лестничные марши проверяются на
синтетической геометрии, а оригинальная карта — по реальным лестницам/бортикам.
Объём, source refs и ограничения AABB/capsule: [STAIRS_AND_LADDERS.md](STAIRS_AND_LADDERS.md).

## Актуальное дополнение: STAND/CROUCH/PRONE

Сверены размеры формы, скорости, eye heights/pitch, строгий ростовой gate
>0,5 с, headroom, default X/Z/O Toggle и held Space, а также порядок
ladder→stance→movement. Реализация и проверки: [STANCES.md](STANCES.md).
Дополнительные blob fingerprints Input/Controls — в PROVENANCE.
Настраиваемые профили Hold/Toggle, stamina/skills, animation, swimming и
Unity capsule/SphereCast parity этим объёмом не закрываются.

## Прыжок на стол: свободный apex и доступная кромка

Сообщение пользователя воспроизведено на Table_Wood_0 высотой1.187496м.
Повторная сверка подтверждает JUMP7/gravity29.43/интервал0.08 и свободный
apex1.114944м. Ошибкой был grounded-only допуск UP→XZ→DOWN: открытый CCT
допускает step на фазе снижения. Добавлена ограниченная посадка собственного
прыжка, реальная верхняя нормаль опоры и общий height-budget; константы
прыжка не усилены. Это адаптация текущего AABB, не полный Unity capsule.
Источники/тесты/границы: [TABLE_JUMP.md](TABLE_JUMP.md).

## Поверхности и крутые контакты Tutorial

Сопоставлены исходные Landscape/heightmap/Holes, Tutorial mesh-пол и
Tank_Fuel_0 render/physical mesh плюс enabled CLIP. Геометрия сохранена.
Устранены native-завышение опоры и остановка падения на крутой грани;
полный source slide16/friction/air feedback ещё не перенесён. Импортируются
исходные vertex normals; checked shader passes требуют Back culling и
LEqual, что отражено в pipeline. Mip/AF исправляют preview sampling;
оригинальные lighting, specular, decals и terrain shader ещё отсутствуют.
Доказательства, pinned SDK ссылки и ограничения:
[SURFACE_CONTACT.md](SURFACE_CONTACT.md).

## CHAR-RIG001A — 11 декабря 2026

Проверены native pose/bind/position kernels и exact-source matrix field order,
но original animation не принята. Root metadata-only audit подтвердил239-node
class43 layout16float32 e00..e33/64bytes row-major, source hashes до/после прежние.
20independent rig+2layout CPUtests, workspace908invocations/811unique/97reused,
149no-default/fmt/Clippy/release/exactCI4/4 PASS; sourceb325375d.

Исторические C009 default TRS не доказывают bind pose. SDK выбирает clip states,
CrossFade и first/third/inspect context, затем применяет procedural pose и
временное parenting; один prefab snapshot не заменяет эти фазы. Source anchors,
6verified hashes и точные ограничения: reports/2026-12-11-rig-init-source.md.
Residual default-pose diagnostic не объявлен ни ошибкой original binds, ни
original parity failure. Следующий adapter требует acceptedCONTENT010 и source
frame/pose/clip evidence; guessed correction/recomputed authored binds запрещены.

## INT011: source legacy TRS и контролируемый GPU skinning — 11 декабря 2026

CONTENT011/PR23 принят: exact529-node class74 layout, два pinned ordinary legacy
clips Idle/Walk,102curves/832authored keys/102exact owner-relative Transform joins.
Два fresh metadata reports239365B/SHA610ade2c, raw bits/options/key order и
C008/C009/C010/mesh pins/geometry сохранены; четыре source/reference hashes прежние.
Используется public pinned unity-rs-core0.6.3 reader на immutable bounded source,
без второго binary decoder, vendor patch или numeric original payload в Git.
Source version остаётся installed-version-unverified. Числа mode/trailer не
доказывают interpolation semantics, pose evaluation или renderer frame.
GPU012/PR22 проверяет новую synthetic test-only position math, не исполняет
оригинальные clips. Engine/assets/runtime/cache dependency boundary прежняя.
Точные hashes, commands и ограничения: [receipt INT11](reports/2026-12-11-integration-11.json),
[CONTENT011 layout](agents/agent-2/CONTENT-011-LAYOUT.md),
[GPU012 notes](agents/agent-3/GPU-012.md). SDK notices сохранены; новых versions нет.

## INT012: retained character source geometry — 12 декабря 2026

CONTENT012/PR24 сохраняет два actual pinned Mesh464/188: source positions/normals/
tangents/UNorm8-decoded colors/full UV0/indices/submesh facts и authored N2/N4.
Reader padding проверен и исключён; public pinned decoder и same FrozenSource
admission/pins прежние. New callbacks2 +legacy Mesh reads2; source hashes4 прежние.
Root fresh repeat111.73s: два41412B/SHAe5fd94838273f3811b6e0d4d1814d89a483ce02149e9de72b2705f99d9d99bf5;
C008..C011 canonical typed bytes сохранены. Numeric source arrays только immutable
memory/local D, не Git. Source/material/runtime appearance не смешиваются:
следующий C013 authored renderer material не отменяет HumanClothes sharedMaterial
runtime override. GPU013 independent synthetic compute-to-indexed draw не доказывает
original frame/pose/shader parity. [Receipt INT12](reports/2026-12-12-integration-12.json).

## CHAR-RIG001B2B1: same-source pair — 12 декабря 2026

Новая import-only пара SourceRig/C012 не добавляет SDK-механик или decoder.
Sealed matrix layout proof остаётся прежним; SourceRig проецируется из C010,
сохранённого тем же live C012 import. Два fresh reads подтвердили неизменность
typed C010/C012 bytes, numeric bits в памяти и четырёх исходных hashes.
Ни animation sample, ни original Renderer frame, effective HumanClothes state,
native PreparedSkin или gameplay draw не выведены из prefab defaults.
[Receipt B2B1](reports/2026-12-12-source-pair.json).

## INT013: authored material associations и native draw — 12 декабря 2026

C013 same-source joins проверяют renderer/owner/reverse membership/Mesh/ordered
palette/static-batch profile и authored slot0/submesh0→один Material21. Public
reader transient arrays512 отделены от post-reader texture-env32/ref64 admission
до target resolution/hash/retention. Root repeat сохранил C008..C012 и4sourcehashes.
HumanClothes.Awake override не очищен: следующим C014 исследуется explicit
body-input/apply recipe. Texture sampler/color-space, skipped DoubleSidedGI и
shader defaults остаются NotAdmitted. G014 рисует synthetic native CPU positions
с explicit tint; original frame/pose/evaluator/effective clothing/parity отдельно.
[Receipt INT13](reports/2026-12-12-integration-13.json).

## INT014 — 12 декабря 2026

C014 source-only recipe проверяет pinned HumanClothes input/write ordering;
null writes и requested face keys не превращены в texels/runtime identities.
Missing pinned StandardClothes shader не получен и не подменён. G015 additive
native renderer composition использует прежние shaders/templates/ABI; new synthetic
positions/tints не выдаются за original actor. Original payload/PNGhex/raw receipts
остаются на D. Source dc38f612/tree d8c55d92, no dependencies/schema changes.
[Receipt INT14](reports/2026-12-12-integration-14.json). C015 далее читает только
config/core source identities; G016 observability не переносит SDK mechanics.

## B2B2B / INT015 — source admission без runtime equivalence, 13 декабря 2026

B2B2B sourced154d6bc связывает same-live SourceRig/C012 geometry с neutral UPOSCHR1
cache: полные identities/graph/rootBone/submeshes/authored N2/N4 проверены до copy.
Original2fresh30nodes/2skins/652V/1830I/1680pairs,4sources и C010/C012 bits unchanged.
Это завершённый source producer, не native basis conversion/normal-client pose/frame/draw
и не новый SDK decoder или механизм. [Receipt](reports/2026-12-13-character-export.json).

C015/PR31 mergedda9a6767: SAME public class142 reader/immutable Regions дают Texture.png
UniqueTexture2D class28/pathID-4814103724627405627/1488B; Emission.png MissingContainer,
closure=false. Отсутствие container не доказывает Unity LoadAsset null/default texel;
color/sampler/mips/pixels/effective HumanClothes не прочитаны этим этапом.
G016/PR30 merge2ce55a31 — native successful-allocation bookkeeping, не перенос SDK
shader/lighting semantics. Worker+readyCI4/4 и root combined/original/HW audits PASS;
exact merged-source CI pending. [Receipt INT15](reports/2026-12-13-integration-15.json).

C016 отдельно исследует raw texture metadata и gated inline mip0 теми же public readers;
unsupported actual profile — measured refusal. G017 — только native scalar Hermite;
C011 raw mode0 не доказывает unweighted Unity semantics и не разрешает source adapter.
Оба новых задания ожидают exact green publication SHA; root далее B2B2C CPU bridge.
