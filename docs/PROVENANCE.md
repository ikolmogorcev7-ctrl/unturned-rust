# Происхождение и условия использования

На 13 декабря 2026 [INT017](reports/2026-12-13-integration-17.json) повторно прочитал только закреплённый blob SDK для таблицы Third. [B2B2D](reports/2026-12-13-character-frame.json) использовал локальный результат [экспорта](reports/2026-12-13-character-export.json) без повторного доступа к Steam. Диагностическая окраска задана клиентом. В Git содержатся код и метаданные. PNG, кэш, численные массивы исходной модели и драйверы остаются локальными.

Это личный некоммерческий Mod на основе U3 SDK. Упоминание UNTURNED используется
исключительно для некоммерческого, информационного и описательного указания на
исходную игру, а не в качестве товарного знака в смысле Trademarks Act, RSC 1985,
c T-13 и применимого законодательства о товарных знаках. Проект не связан со
Smartly Dressed Games Ltd., не одобрен этой компанией и не производит, не
использует и не продаёт предоставляемые ею товары или услуги.

## Зафиксированные пакеты · 20 декабря 2026

Для каждого `Cargo.lock` выполнены `cargo metadata --format-version 1 --locked` с выводом JSON в отдельный файл и `python tools/dependency_inventory.py Cargo.lock metadata.json` (Python 3.11+). В отдельном измерителе указать `--manifest-path tools/layout-bench/Cargo.toml` и его собственный lock. Инвентарь сверяет название, версию, источник и контрольную сумму из lock, требует декларацию лицензии и перечисляет найденные в корне пакета уведомления с SHA-256. Включены транзитивные зависимости всех целевых платформ. Получено 308 внешних пакетов основной сборки и 38 у измерителя. Множества пересекаются. У 41 и 1 соответственно нет файлов с префиксом LICENSE, COPYING или NOTICE непосредственно в корне. Декларация есть у каждого. Проверка не доказывает комплектность уведомлений для распространения.

Отдельно учитывать составные условия у brotli, dpi, jpeg-encoder, unicode-ident и zstd-sys, MPL-2.0 у symphonia и трёх её пакетов. Инвентарь библиотек не распространяется на входные материалы и не меняет режим проекта, описанный ниже. У native-host нет зависимостей native-assets, native-client, ash, winit или cpal по локальному `cargo tree -p native-host --locked`.

`cargo audit` 0.23.0 с базой [RustSec](https://rustsec.org/) c5d0516f проверил оба lock. В rustix установлена 1.1.6 с исправлением [RUSTSEC-2026-0486](https://rustsec.org/advisories/RUSTSEC-2026-0486.html). Отозванные версии семейства serde и owned_ttf_parser заменены. Для совместимости с новым парсером нужен ab_glyph 0.2.33. Повторный запуск не обнаружил известных уязвимостей в этом снимке базы. Остались предупреждения о прекращении поддержки [paste](https://rustsec.org/advisories/RUSTSEC-2024-0436.html) через texture2ddecoder и [ttf-parser](https://rustsec.org/advisories/RUSTSEC-2026-0192.html) через ab_glyph. При смене декодера и текстового пути перепроверить их транзитивные зависимости и точность декодирования. Запускать заново с актуальной базой перед выпуском.

## Предметы, анимация и сверка мира · 18 декабря 2026

Для личного прототипа владелец предоставил `core.masterbundle`, экспорт Unity и видеозаписи. [Справочник источников](CONTENT_SOURCES.md) различает происхождение материалов, индекс и анимации. Проверять хеш архива, версию SDK, ссылки префабов и тип редакторских данных. CONTENT-046/047 — отдельно подготовленные движения. CONTENT-048 содержит отсчёты из предоставленного архива. При подготовке локальных моделей использовались геометрия, разметка UV, материалы, крепления и отдельные варианты для отображения в руке и в мире. Для подбора использованы данные карты и одноразовый клип из комплекта CONTENT-044.

[Сравнение поведения](reports/2026-12-18-world-pickup.md) выполнено по U3 SDK c8f74c43, установленной Unturned 3.26.3.16 в одиночной игре и локальным прогонам. Правила состояния в `5061272` сверены с SDK и 19 определениями. Реализация на Rust использует собственную последовательность случайных чисел. В Git передаются код, документация и результаты проверок. Архив, экспорт, оригинальные клипы, кадры, сохранения и личные сведения остаются на ПК. Наличие локального материала не устанавливает разрешение на распространение.

## Инвентарь · 17 декабря 2026

[Сценарий 4277a5a](reports/2026-12-17-inventory-chat.md) опирается на предоставленный SDK c8f74c43, локальные описания двенадцати предметов и записи владельца. Чтение размеров и имён вынесено в tools/local-launch/new-inventory-profile.ps1. Файлы Steam, шрифт, профиль, кадры и видеозаписи остаются локальными. Значки, превью одежды и сценарий ввода реализованы в клиенте. Условия SDK приведены в LICENSE.txt и THIRDPARTYNOTICES.txt.

## Уточнение по лестницам · 17 декабря

В [3958059](reports/2026-12-17-ladder-hint.md) источник наблюдения — видео и три фрагмента владельца. Сверены восемь объектов закреплённого SDK, локальная строка Climb и уже подготовленный атлас. Контур в старом эксперименте опирался на общую ветку SDK. Для лестницы учтено показанное владельцем поведение. Ресурсы, видео и снимки остаются вне Git.

## Зафиксированный источник

- Репозиторий: [SmartlyDressedGames/U3-SDK](https://github.com/SmartlyDressedGames/U3-SDK).
- Ревизия: [`c8f74c43e229e0510f246b17c0650c050ae0d203`](https://github.com/SmartlyDressedGames/U3-SDK/tree/c8f74c43e229e0510f246b17c0650c050ae0d203).
- Дата проверки: 7 декабря 2026 года.
- Исследованный файл механики регионов:
  [`Assets/Runtime/Assembly-CSharp/Unturned/Regions/Regions.cs`](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Regions/Regions.cs).

Первый перенос касается математической модели регионов: сетки 64 × 64,
размера региона 128 мировых единиц и границ мира по горизонтальным осям от
−4096 включительно до 4096 исключительно. Граничное поведение должно
проверяться тестами Rust. Это не перенос всего `Regions.cs`: сетевые операции,
Unity-типы и зависимости SDK в исполняемую программу не включены.

Параллельная демонстрационная симуляция и тестовая геометрия служат основой
нового движка. Они не подтверждают совпадение физики, графики или игрового
поведения с оригиналом. Код C# используется как источник для изучения механики;
Unity и CLR не нужны для запуска Rust-программы.

На следующем этапе сверены `PlayerMovement.cs`, `PlayerLook.cs`,
`PlayerStance.cs` и `ProjectSettings/DynamicsManager.asset` той же ревизии.
Из них взяты базовые параметры управляемого персонажа; контроллер
переписан под собственную физику AABB. Полная эквивалентность движения
оригиналу не заявляется. Точные значения и ссылки: [PLAYER.md](PLAYER.md).

## Сохранённые уведомления

Файлы [LICENSE.txt](../LICENSE.txt) и
[THIRDPARTYNOTICES.txt](../THIRDPARTYNOTICES.txt) извлечены из Git-объектов
указанной ревизии без изменения байтов. Контрольные суммы SHA-256 рассчитаны
для исходных файлов с переводами строк LF:

| Файл | SHA-256 |
| --- | --- |
| `LICENSE.txt` | `122f386daa860e8f662c2aab3e692d3eab5d75dadfad313824b151c9478d0eb8` |
| `THIRDPARTYNOTICES.txt` | `fe0c0131ebc7a5d1bb553222642054f5e973d03c948781020351e66791b8adcb` |
| `Regions.cs` в исходном SDK | `c8bc6a30e7c66637cf77ce17e869a41f8bbf7326e899fe84209bdcbc907c9bb6` |

Copyright Notice: Copyright © 2026 Smartly Dressed Games Ltd. All rights reserved,
unless expressly granted herein.

В соответствии с пунктом 1 лицензии этот Mod предоставляется третьим лицам
бесплатно и строго на некоммерческой основе. Любое дальнейшее использование
или распространение Mod третьими лицами должно соответствовать приложенному
U3 SDK License Agreement. При распространении исходников и сборок необходимо
сохранять уведомление об авторских правах, полный текст LICENSE.txt и полный
THIRDPARTYNOTICES.txt. Текст лицензии имеет приоритет над этим кратким описанием.

Пункты 1–4 задают разрешённые компьютерные платформы и запрещённые способы
использования; перенос не расширяет эти разрешения. Пункт 5 регулирует
описательное упоминание товарного знака. В репозитории не предоставляется
отдельное разрешение на материалы третьих лиц.

## Граница переноса ресурсов

В Git-репозиторий и его исходные фикстуры не входят оригинальные карты,
модели, текстуры, звуки, шрифты или Unity AssetBundle. Локальный preview
Tutorial теперь читает выбранные ресурсы пользовательской установки и
сохраняет производный кэш отдельно от Git. Steamworks, BattlEye и библиотеки
навигации SDK не включены в исполняемый Rust-клиент.
Сохранение полного THIRDPARTYNOTICES.txt выполняет требование SDK и не означает,
что перечисленные в нём компоненты используются Rust-программой.

[Официальный FAQ SDK](https://docs.smartlydressedgames.com/en/stable/u3-sdk/faq.html#assets)
сообщает об исключении core asset bundle из SDK, наличии сторонних материалов
и отсутствии общего разрешения на распространение всего набора core assets.
Оригинальные ресурсы требуют учёта происхождения и прав для каждого
импортируемого набора. Проверен частичный импорт участка Tutorial;
совместимость всех карт и сохранение оригинальной графики в полном объёме
ещё не подтверждены.

Rust-зависимости имеют собственные лицензии. `Cargo.lock` фиксирует версии;
он не заменяет их лицензионные тексты. CI этого этапа проверяет исходники и
сборку, не создавая публичного релиза или готового пакета распространения.

## Ресурсы Steam Workshop

Подписка на мод сама по себе не подтверждает разрешение на перенос,
преобразование или распространение его ресурсов в отдельном движке.
Для импортируемых модов учитывать условия Steam, права автора и отдельных
сторонних материалов, сохранять сведения о происхождении и необходимые
уведомления. Проверять правила принадлежности ресурсов Workshop ID по SDK;
не отключать эти проверки и не обходить ограничения доступа. Исходные файлы
и подписки сохраняются неизменными. Не включать сторонние ресурсы в GitHub
или сборки без соответствующих прав; локальный кэш допустим только в рамках
применимых условий. При неясных правах или ограничениях зафиксировать
блокер вместо обещания совместимости.

Требование полного контента и функциональной совместимости плагинов не
расширяет лицензию SDK. Для плагинов и дополнительных/косметических ресурсов
проверять права на использование и адаптацию, сохранять уведомления,
соблюдать штатные ограничения владения/доступа. Если исходник или разрешение
недоступны, фиксировать блокер; согласовывать законный эквивалент или
исключение, не обходить проверку принадлежности или защиту.

## Этап текстовых данных — 9 декабря 2026

Текстовый читатель `native-dat` основан на `DatTokenizer`, `DatParser`,
`DatDictionary`, `DatList` и контрольных тестах той же закреплённой ревизии.
В `crates/dat/tests/fixtures` находятся пять декодированных тестовых строк
из `DatParserTests.ParseSafeV1Asset` / `ParseSafeV2Asset`, а не игровые
бинарные ресурсы. 9 декабря байтовое содержимое всех пяти файлов сверено
с соответствующими C# литералами после снятия удвоенного экранирования кавычек.
Точные источники, SHA-256 и границы совместимости: [DAT.md](DAT.md).
Условия U3 SDK распространяются на производный читатель и адаптированные тесты.

Дополнительно изучены поиск определений в `AssetsWorker`, поля v1/v2 в
`Assets.LoadFile`, конфигурация MasterBundle и передача источника Workshop.
Инвентаризация метаданных и распознавание контейнеров не являются разрешением
на использование или подтверждением импорта их содержимого. Контракты,
включая намеренное сохранение исходных файлов без автодобавления GUID:
[CONTENT_PIPELINE.md](CONTENT_PIPELINE.md).

Следующие SHA-256 рассчитаны по байтам исходных Git blob ревизии
`c8f74c43e229e0510f246b17c0650c050ae0d203` без изменения переводов строк.
Пути первых четырёх файлов начинаются с
`Assets/Runtime/Assembly-CSharp/Unturned/Bundles/`.

| Файл | SHA-256 |
| --- | --- |
| `AssetsWorker.cs` | `ec7e5b30528872e7f6b943ccf9d141af78bbd496625437cbe67911a06d758b83` |
| `Assets.cs` | `da277e475ae312bce900e683cb0d72e1c49d668bc3e3d2a6efd9cb73cf295449` |
| `MasterBundleConfig.cs` | `7d5a09674f79e19c27e2364e05d3e276756c648e31f12c96b5a21b7ca016d5be` |
| `AssetOrigin.cs` | `4b8779fa2440b3b7294e35fc458c260db4b17e26657023a378f3bbfd5956cfd7` |
| `Assets/Runtime/Assembly-CSharp/Provider/Services/TempSteamworksWorkshop.cs` | `3f5bec30a81833228b440b68fc8248fa58a10003171a894b739926fbac38490d` |

Эта таблица относится к исследованию исходников SDK на этапе текстовых данных.
Последующее чтение установленного официального Tutorial описано ниже.
Установленные Workshop-моды и плагины пользователя ещё не инвентаризированы.

## Локальный импорт Tutorial — 9 декабря 2026

Пользователь явно выбрал установленную игру
`D:\SteamLibrary\steamapps\common\Unturned` для чтения. Отдельная команда
`import-tutorial` читает `Maps/Tutorial`, выбранные определения объектов и
landscape-материалов и официальный Windows `Bundles/core.masterbundle`.
Исходники игры и сохранения не изменяются. Крупный декодированный поток,
производный версионированный cache, отчёты и GPU-кадры хранятся локально на D,
вне установки и Git. Уровень, геометрия, текстуры и decoded bundle не
коммитятся; автотесты репозитория используют синтетические данные.

Каждый использованный вход сопровождается относительным путём, размером и
SHA-256; в текущем контрольном кэше 32 таких записи. Для bundle проверяется
совпадение fingerprint до и после импорта.
Кэш также хранит SDK revision, `source_version` и `rights_status`;
`installed-version-unverified` и `not_assessed-local-preview-only` не
являются проверкой игровой версии или разрешением на распространение
производных ресурсов. Unity version контейнера не подменяет версию Unturned.
Эта команда не проверяет подписки Steam и не снимает требования владения
Workshop/косметикой. Сведения о происхождении не заменяют применимые права.

Новые производные читатели и правила размещения привязаны к той же SDK
ревизии. В таблице ниже пути начинаются с
`Assets/Runtime/Assembly-CSharp/`; SHA-256 рассчитаны непосредственно по
байтам Git blob, без преобразования переводов строк:

| Исходник SDK | Использованный контракт | SHA-256 |
| --- | --- | --- |
| `Framework/Landscapes/Landscape.cs` | Tile 1024 м, высота 2048 м, координаты с перестановкой row/column | `7714ea5948227bd4731c0785797ff93ab146fc8ad31f7c73c920ef52bd6b63b8` |
| `Framework/Landscapes/LandscapeTile.cs` | Heightmap 257² big-endian u16, splatmap 256²×8 u8 | `52d70ccc60852d58c03f9bb9d95d987f2190091ac53cc4ee6250dd0e3c28059a` |
| `Unturned/Level/LevelObjects.cs` | Версии Objects.dat, GUID и persistent instance ID | `0b73a371cc60349c50ba9c844c0b66f3da1c28b9456cd46e745b8b260ebbffc3` |
| `Unturned/Level/LevelObject.cs` | Map position/rotation заменяют root pose prefab; scale применяется условно | `16e24a9b7de54e72295715b281623d1e49d85d59969cfe0593a82a88234c680b` |
| `Unturned/Level/LevelPlayers.cs` | Исходная точка/yaw player spawn | `97380ab051708a9fdab3a2bc46509a339a6a2df9768064b932513da2b5fdb9b2` |
| `Unturned/Provider/Provider.cs` | Новый login spawn: исходная точка +0,5 м по Y | `8abcdc04020898a74bf3300e9e155e2b965c0b92407a1d7365612a1ca68e102f` |
| `Unturned/Bundles/ObjectAsset.cs` | useScale при root scale около единицы с допуском 0,01 | `a0855db09c8a2781b943ed83f9c7660bc59659ae232d4fbfd74f2f9ca1e4edcc` |
| `Unturned/Bundles/LandscapeMaterialAsset.cs` | Texture/Mask/Physics_Material, vanilla tile repeat 16 м | `a1713206dc159cd409648a44a566255315aee260729b8239a19e72a12b1484b1` |

Двоичные примитивы дополнительно сверены с `Unturned/Files/River.cs`;
пути внутри контейнера — с `Unturned/Bundles/{Assets,MasterBundle,MasterBundleConfig}.cs`.
Замена root pose и scale следует `LevelObject.cs:705,722–724` и
`ObjectAsset.cs:113–124`; offset нового персонажа — `Provider.cs:1466–1469`.
Корень prefab нельзя повторно поворачивать вместе с map placement.
Применяется одна конверсия SDK `[x,y,z]→[x,y,-z]` в нативную сцену.
Полные правила и границы читателей: [CONTENT_PIPELINE.md](CONTENT_PIPELINE.md).

Свежие Camera/Poster с `Rubble Destroy` получают начальное состояние 255
из `ObjectAsset.getState`; `InteractableObjectRubble.updateState/updateRubble`
включают Alive и выключают Dead. Одновременная активность обеих исходных
ветвей prefab не принимается за игровое состояние. Это перенос начального
вида без системы урона/разрушения, сохранения и восстановления rubble.

Проверенный Vulkan-кадр и маршрут подтверждают первый частичный локальный
импорт mesh/diffuse/terrain/collision; они не устанавливают визуальную или
поведенческую эквивалентность оригиналу. Для текущего кэша проверены 98658
вершин, семь текстур (7340032 байта RGBA), 23 box и 1664 triangle collider;
статический upload — один, 3551688 байт. Локально пройдены 132 обычных теста,
два GPU-теста, пять CPU-маршрутов и Vulkan-прогон 120 кадров без validation
errors; удалённый CI учитывается отдельно. Base colour preview, terrain bake
512×512 и неперенесённые shader effects/decals/normal/transparency,
анимации и игровые системы перечислены в
[TUTORIAL_PREVIEW.md](TUTORIAL_PREVIEW.md). Полная приёмка конвейера,
Workshop, игровых состояний и редактора остаётся открытой.

## Ступени и вертикальные лестницы — 10 декабря 2026

Эталонные файлы ревизии c8f74c43e229e0510f246b17c0650c050ae0d203;
хеши получены по исходным Git blob байтам без перекодировки:

| Путь SDK | SHA-256 |
| --- | --- |
| Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerStance.cs | 9e79e5b1bab70c8397f495daa18d0945ec7dfd510cd8d065ae332db979ad2bd6 |
| Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs | 4c05367ddfc99f08700c4b851a43b766d0981627bd737d6bd9d47c137420c7b4 |
| Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerLook.cs | 6838fa258990bc277c2bd9a7d28cff199472e546d9109fd711729b09033de7b5 |
| Assets/Runtime/Assembly-CSharp/Unturned/Utils/RayMasks.cs | 095e29c07d8c6fb92ea91917c750fe50f3bf4107bbb9cd902a9aa013c2ab6417 |
| Assets/Resources/Characters/Player_Server.prefab | 406204c13dc40e947653114b4a7694a87f400addf17804cd28082808db2410aa |
| ProjectSettings/TagManager.asset | 866c7e633a8b78234b2cdf7180eaa84b6a0508629ca035d0c846449f50ab7255 |

Импортер читает исходные BoxCollider Ladder_Wood_0 и проверяет runtime
TagManager: Ladder tag20017 и layer25, поддержанный Unity layout. Trigger
сохраняется отдельным семантическим компонентом, не становится стеной.
В provenance нового кэша добавлен Unturned_Data/globalgamemanagers;
fingerprint сверяется до/после импорта. Сам файл и ресурсы не коммитятся.

Native standing AABB использует собственные непрерывные проверки для step-up,
присоединения и безопасного выхода через верх. Это воспроизведение выбранных
SDK-правил и результатов, а не копия закрытого алгоритма Unity capsule.
Конкретные границы и реальные/синтетические проверки:
[STAIRS_AND_LADDERS.md](STAIRS_AND_LADDERS.md).

## Приседание и ползание — 10 декабря 2026

Ревизия SDK и fingerprints Movement/Stance/Look/Player_Server выше не меняются.
Дополнительно сверены исходные Git blob без перекодировки:

| Путь под Assets/Runtime/Assembly-CSharp/Unturned/ | SHA-256 |
| --- | --- |
| Settings/ControlsSettings.cs | 2c4926c89d8d0890a6a373ee60754d66b1d76ffa314a9cbe9dc5c94b649148f5 |
| Player/PlayerInput.cs | cadb49bd594e08405cca67ca5714e01a0b7292c60aeacfd8a153c3d6b4ed0511 |

Перенесены базовые STAND/CROUCH/PRONE параметры, запросы и ограничения
роста формы, порядок ladder→stance→movement, default toggle-ввод и eye Lerp.
Native AABB и консервативный camera-box сохраняют явно описанные отличия
от capsule/SphereCast. [Контракт и границы](STANCES.md).
Scene cache schema 2, исходные ассеты и notices не меняются; QA-копии карты
с иными spawn/yaw остаются локально на D и не включаются в Git.

## Повторная сверка прыжка и CCT — 10 декабря 2026

Дополнительные byte-exact SDK blobs той же ревизии:

| Путь SDK | SHA-256 |
| --- | --- |
| ProjectSettings/DynamicsManager.asset | 9bf943747aec72a38ca83ef5d5ddb38af3521379c2edfe01af3e6e8e0343a9a4 |
| ProjectSettings/TimeManager.asset | 80f41649412954e86ea1cd85ac62ce4755eaee19f3ba36170097c934dacb8e12 |
| Assets/Runtime/Assembly-CSharp/Unturned/Utils/CharacterExtension.cs | b1eaf51ef5ed1e8b04b6c5e53399ed01494e88855c41e4d898cac5ac40866276 |
| Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerSkills.cs | 2267a104a8034d6dbf8dfeb8d70e232f656ea73a10938acfe4e8ea40b148abe4 |

SDK/installed metadata3.26.3.16 и Unity2022.3.62f3 сопоставлены только
по разрешённым исходным/версионным файлам; закрытая runtime-логика не изучалась.
Дополнительный открытый поведенческий эталон — PhysX4.1 CCT,
commit a2c0428acab643e60618c681b501e86f7fd558cc; CctCharacterController.cpp
SHA-25612a50ead365a66c3dc8abf54ef89f6418c3a334e99df5f664fae7a40ce9a8526.
Он объясняет различие airborne/grounded step; код/библиотека PhysX не
включались и Unity не подключалась. [Точные ссылки и границы](TABLE_JUMP.md).
Основная source-cache геометрия и SDK notices не изменяются.

## Нормали и поверхности Tutorial — 10 декабря 2026

Повторный импорт читает vertex normals из тех же оригинальных mesh и
преобразует их обратной транспонированной матрицей. Новый preview-cache
SHA256 a7232e7e0946bf18a8ce8fcb681b855520acf2c176d0ec23c94a4b4a1074c771:
все поля, кроме baked vertex colors, равны прежнему ab1cd022. Исходные
positions, UV, высоты, collider, текстуры, ladder volumes и33source records
не изменились. Schema2 сохранена; original mesh normals применены offline,
нового runtime normal-map/shader-паритета не заявлено. Диагностик отсутствия
normals на этих6импортированных asset types нет.

Исходные compiled shader states всех6типов подтверждают Back/LEqual;
состояния считывались для аудита, оригинальный shader-код в Vulkan не
включался. Native mip-фильтр написан отдельно, без новых зависимостей.
SDK LICENSE/THIRDPARTYNOTICES сохраняют прежние SHA256. Кэши, исходные ассеты
и PNG с оригинальным контентом остаются локально на D, в Git не добавляются.
Источники и ограничения: [SURFACE_CONTACT](SURFACE_CONTACT.md).

## CONTENT-004 / INT-004: оригинальные AudioClip

Принят exact1b8c15f через PR9. Native original audio audit ведущего совпал
побайтно с worker v4/v5:877208bytes, SHA256d68d73e5978556ac7cddf19cb9ba437c18e11f2bade70a386ba98b299a0708c6.
27sources (core/metadata),24surfaces/72bindings/29definitions/367clips;
source hashes до/после совпали, coreSHAa3c7fc77 прежний. Полные object/resource/
payload hashes и14pinned SDK witnesses — docs/agents/agent-2/CONTENT-004*.
Минимальный grasswalk06 PCM decode:12078frames mono48000Hz,
PCM16LE SHA9d4c3be6eb232c31e9b76b368491ba98b573c6d16a69b3c8d5b61f71d805a7f0.
Metadata и этот decode не доказывают playback/полный audio catalogue parity.
Source version остаётся installed-version-unverified, права на распространение
клипов этим audit не устанавливаются. Payload/PCM не коммитятся.

FSB Vorbis notice pinned unity-rs-core0.6.3 сохранена отдельно в docs/licenses;
SDK LICENSE/THIRDPARTYNOTICES не меняются. GPU-004 synthetic shader написан для
явного native template; source Standard shader/lighting пока не исполняется.
Frozen release Tutorial ведущего: PNG SHA0e41e5580a07be24c703c12379a651ccc91a48ef75ecd417791c8cf17aa58eb9
побайтно совпал с принятым GPU-003/GPU-004 baseline; validation0/staticupload1.

## CHAR-RIG001: новая native-математика и source bridge — 11 декабря 2026

Engine::rig реализует новую CPU-математику скелета/position skinning. Формула
mesh-relative bind palette сверена с Unity2022.3 Mesh.bindposes и Renderer frame
API; raw quaternion XYZW и последовательное чтение16f32 — с pinned core0.6.3.
Ссылки, source SHA и численные ограничения: contracts/NATIVE_RIG_V1.md.
Это не перенос Unity Animation/Animator или доказательство original rendering.

Original source-layout opt-in читает metadata class43 core.masterbundle:
source117317144bytes/SHAa3c7fc77…, old_type_hashc18fd529…,239nodes/fingerprint
b6dd59db…. Шестнадцать float fields e00..e33/64bytes подтверждают row-major
для exact context2022.3.62f3/format22/LE/platform19. Hash до/после неизменен,
numeric Mesh decoder не вызывается. Metadata report reports/2026-12-11-rig-layout.json
не содержит raw matrices/vertices/SDK prefab. Неизвестные layouts не разрешены.

Default-TRS diagnostic использует исторический accepted C009 report, а не
живой Unity sample. Его residuals не являются animation/visual parity failure
и не разрешают fitting/recompute authored binds. Matrix-slot spread не длина,
translation palette выражена в mesh-local units. Нужны source initialization,
renderer frame и pose sample. SDK LICENSE/THIRDPARTYNOTICES сохранены побайтно;
новых библиотечных versions нет, engine reused locked glam0.30.10/Rayon.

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

Import-only CharacterSourcePair сохраняет SourceRig и существующий C012 payload
из одного live source snapshot после прежнего sealed class43 proof/pins.
Public pinned unity-rs-core reader и исходные Steam/SDK files неизменны;
новых dependencies, decoder, cache format, Unity/CLR runtime или numeric original
payload в Git нет. Root original repeat151.23s: C010/C012 accepted typed canonical
bytes и source4hashes прежние. Metadata receipt1941B/SHA4df4b84e лежит только D;
Git содержит его provenance/counts и ограничения, не исходные arrays.
Source defaults не объявлены bind/idle/clip или effective runtime appearance.
[Receipt B2B1](reports/2026-12-12-source-pair.json).

## INT013: authored material associations и native draw — 12 декабря 2026

C013 связывает same-live renderer/submesh с одним authored Material21 и тремя
Texture2D object identities, сохраняя raw saved property bits/options/order в
immutable памяти. Это SavedPrefixOnly/TextureObjectIdentityOnly; HumanClothes
заменяет sharedMaterial, effective appearance остаётся Pending. Root2fresh reports
23626B/SHA35d0936a, старые C008..C012 и4source hashes unchanged. Нового decoder,
texture/resource payload, runtime Unity/CLR или dependencies нет.
G014 synthetic CPU PreparedSkin/SkinOutput→existing Vulkan Renderer проверен
отдельно; explicit tint не выдаётся за оригинальный material/shader. Original
numeric arrays, PNG/PNGhex/raw receipts остаются только D. Source761f8ecd и
точные tests/CI/ограничения: [receipt INT13](reports/2026-12-12-integration-13.json).

## CHAR-RIG001B2B2A: neutral position cache — 12 декабря 2026

Новый собственный canonical binary cache не является Unity decoder и не меняет
original source admission или прежние cache schemas. Input model/SHA256 содержат
полные declared identities, ordered graph/binds/positions/authored N2/N4/index
bits; omitted C012 channels не восстанавливаются по их provenance digest.
Тестовые данные созданы авторами; original numeric payload/decode/export не
выполнялись. Самохеш cache подтверждает целостность, не подлинность источника,
sealed proof, runtime pose/frame/selection/material. Dependencies/lockfile прежние.
[Receipt](reports/2026-12-12-character-cache.json).

## INT014 — 12 декабря 2026

C014 source-only recipe проверяет pinned HumanClothes input/write ordering;
null writes и requested face keys не превращены в texels/runtime identities.
Missing pinned StandardClothes shader не получен и не подменён. G015 additive
native renderer composition использует прежние shaders/templates/ABI; new synthetic
positions/tints не выдаются за original actor. Original payload/PNGhex/raw receipts
остаются на D. Source dc38f612/tree d8c55d92, no dependencies/schema changes.
[Receipt INT14](reports/2026-12-12-integration-14.json). C015 далее читает только
config/core source identities; G016 observability не переносит SDK mechanics.

## B2B2B / INT015 — происхождение новых outputs, 13 декабря 2026

B2B2B sourced154d6bc производит neutral UPOSCHR1 cache37304B/SHAaac272d1 из одной
live SourceRig/C012 pair; metadata1469B/SHAe6971188,30nodes/2skins/652V/1830I/1680pairs.
Два fresh imports сохранили full manifest4sources/C010/C012 bits. No original numeric
payload в Git; cache/metadata/raw receipts остаются own D, installation readonly.
Binary format/SDK notices/dependency versions прежние; generic binary publication
сохраняет JSON pretty+LF. Обнаруженный P2 original harness write-inside-installation
исправлен до original run, raw output filename guard действует до normalization.
Persisted hash/generation — integrity/declared provenance, не fresh-source/sealed proof,
native basis/frame/pose/effective material. [Receipt](reports/2026-12-13-character-export.json).

C015/PR31 и G016/PR30 приняты через sourceda9a6767/tree73001f62. C015 читает только
config/core, сохраняя raw chains/hash/duplicate/null facts. Texture class28 unique1488B;
EmissionMissing/closurefalse не runtime null/default pixels. G016 сохраняет successful
requested allocation bytes, не shader/source appearance/physical VRAM proof.
[Receipt INT15](reports/2026-12-13-integration-15.json); exact merged-source CI pending.

C016 будущие original pixels допускаются только own D по отдельным metadata/profile gates;
G017 native Hermite — новая математика без source/Unity evaluator/weighted/wrap/quaternion
claims. Новые contracts/scopes533PASS подготовлены, но publication CI/base/handoff pending.
PR1 не объединён в main; Desktop прежний. Root следующий B2B2C normal-client CPU bridge.
