# CONTENT-014: вызовы настройки тела персонажа

Это статический аудит двух точных исходников SDK, а не запись состояния работающего Unity. Для выбранного remote `Player_Client/Third` настройка ссылок в `PlayerClothing.InitializePlayer` и полный `HumanClothes.apply` — разные действия. В заданном профиле `Provider.isServer=false` сама инициализация одежды не вызывает `apply`.

## Источники и пределы проверки

Pinned SDK: `c8f74c43e229e0510f246b17c0650c050ae0d203`. Читались только два разрешённых файла из `D:\UnturnedRust\agents\agent-2\cache\content-008-sdk`; перед чтением проверены размеры. Полные SHA-256 и Git blob SHA-1 сверены ведущим с pinned SDK в `D:\UnturnedRust\agents\agent-2\outputs\content014-inventory-initial.json`.

| Файл в SDK | Байты | Git blob SHA-1 | SHA-256 |
| --- | ---: | --- | --- |
| `Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs` | 63702 | `97f4d6aa393d0df40ccf2737a977db082a6e441d` | `b0666f657353e341c19b70132e1cd591da80ccd3b34fbdd6654640b2458e12ff` |
| `Assets/Runtime/Assembly-CSharp/Unturned/Player/Player.cs` | 62557 | `841bf6c9c8e49db9932b0574b831f6aba63ce910` | `adcfaf200549e424d436375833a59af335b76256ae8d48d32978db757c64f1a2` |

Все номера ниже — номера сырых строк этих файлов, без перенумерации декомпилятором. Поиск ограничен этими двумя файлами. Тела `HumanClothes`, network dispatcher, economy/owner constructors, `Assets`, `Resources.Load`, savedata и остальные SDK callers в этой записке не исследовались. Выводы о setter dirty flags и собственно рецепте `apply` должны опираться на отдельный аудит `HumanClothes`.

## Как выбираются Third, First и Inspect

`Player.InitializePlayer` вызывает `InitializePlayerStart` в строке 1638, затем `clothing.InitializePlayer` в 1639; остальные компоненты следуют после одежды. Комментарий 1625–1627 описывает этот метод как замену `Start`, вызываемую после выдачи net IDs и до отправки player state. Это документированный порядок внутри метода; он не доказывает общий порядок `Awake` между Unity-компонентами. [Player.cs:1625–1662][player-init]

В `InitializePlayerStart` различаются две ветви. [Player.cs:1556–1599][player-start]

| Условие | Найденные/созданные объекты | Что эта ветвь не доказывает |
| --- | --- | --- |
| `channel.IsLocalPlayer=true` | Находит `First` и `Third`, активирует оба. Отдельно создаёт `character` из `Characters/Inspect` либо `Characters_NoRedist/Inspect` под compile-time условием; переименовывает в `Inspect`. | Inspect не является выбранным remote Third; viewmodel First также отдельный объект. |
| `channel.IsLocalPlayer=false` | Явно присваивает `_first=null`, находит и активирует `Third`. Затем общий код находит `Third/Skeleton/Spine/Skull/Spot`. | Это не присваивание `HumanClothes.isMine=false` и не подтверждение состояния остальных полей компонента. |

Затем `PlayerClothing.InitializePlayer` при недедицированном запуске подписывает `onStanceUpdated`. Выбор компонентов идёт после этой подписки. [PlayerClothing.cs:1742–1776][pc-init-select]

| Ветвь | HumanClothes и присваивания |
| --- | --- |
| Local First, если существует | `player.first/Camera/Viewmodel`; явно `isMine=true`, затем `ShouldHairOverridesUseFallbackColor=!owner.isPro` (1751–1755). |
| Local Third, если существует | `player.third.GetComponent<HumanClothes>()`; задаёт fallback-color flag из `!owner.isPro` (1758–1761). |
| Local Inspect, если существует | `player.character.GetComponent<HumanClothes>()`; тот же fallback-color flag (1764–1767). |
| Remote Third, если существует | Только `player.third.GetComponent<HumanClothes>()` (1770–1775). В этой ветви нет присваивания `isMine`, fallback-color flag, skin или face. |

После выбора компонентов метод копирует значения владельца. Точный порядок для Third: `visualShirt`, `visualPants`, `visualHat`, `visualBackpack`, `visualVest`, `visualMask`, `visualGlasses`, затем `hand=owner.IsLeftHanded` (1784–1793). First получает только `visualShirt` и `hand` (1778–1781); Inspect получает семь visual IDs и `hand` (1796–1805). Далее выставляется `PlayerClothing.isSkinned=true` (1808). `load()` вызывается только внутри `Provider.isServer` (1810–1815). Вне этого условия прямого `apply` в методе нет. [PlayerClothing.cs:1778–1816][pc-init-inputs]

Таким образом, отсутствие косметических ссылок, `hand=false`, `isMine=false`, `isRagdoll=false`, `isVisual=false`, `canWearPro=false`, конкретные skin/face в контролируемом профиле — явно выбранные входы/условия. Нельзя называть их значениями, захваченными у owner, или defaults remote-ветви только на основании этих двух файлов.

## Все найденные прямые вызовы body apply

В двух разрешённых файлах найдено ровно **28** строк `.apply()` — все в `PlayerClothing.cs`; в `Player.cs` их нет. `markAllDirty` не найден ни в одном из этих файлов. В таблице приведены все 28 позиций, включая First и Inspect, чтобы не спутать их с выбранным телом Third.

| Caller | Изменение перед вызовом | Third / First / Inspect: строки apply |
| --- | --- | --- |
| `ReceiveWearShirt` (326) | При наличии Third ставит его `shirtGuid`, quality/state; затем опционально shirtGuid First и Inspect. | **336 / 341 / 347** [326–347][pc-shirt] |
| `ReceiveWearPants` (461) | Third `pantsGuid`, quality/state; затем опционально Inspect. | **471 / — / 476** [461–476][pc-pants] |
| `ReceiveWearHat` (590) | Third `hatGuid`, quality/state; затем опционально Inspect. | **600 / — / 605** [590–605][pc-hat] |
| `ReceiveWearBackpack` (716) | Third `backpackGuid`, quality/state; затем опционально Inspect. | **726 / — / 731** [716–731][pc-backpack] |
| `ReceiveVisualToggleState` (844), `COSMETIC` | `isVisual=toggle` отдельно для каждого существующего компонента. | **852 / 858 / 864** [844–866][pc-toggle-cosmetic] |
| Тот же метод, `MYTHIC` | `isMythic=toggle` отдельно для каждого существующего компонента. | **882 / 888 / 894** [878–901][pc-toggle-mythic] |
| `ReceiveWearVest` (954) | Third `vestGuid`, quality/state; затем опционально Inspect. | **964 / — / 969** [954–969][pc-vest] |
| `ReceiveWearMask` (1083) | Third `maskGuid`, quality/state; затем опционально Inspect. | **1093 / — / 1098** [1083–1098][pc-mask] |
| `ReceiveWearGlasses` (1202) | Third `glassesGuid`, quality/state; затем опционально Inspect. | **1212 / — / 1217** [1202–1217][pc-glasses] |
| `ReceiveClothingState` (1318) | Полный набор owner/body и полученных gear/flag входов, см. ниже. | **1414 / 1427 / 1453** [1378–1453][pc-state-body] |
| `ReceiveFaceState` (1600) | Сначала `owner.face=index`, затем face Third и Inspect. | **1607 / — / 1613** [1600–1615][pc-face] |
| `load` (1820), принятые savedata | Семь actual clothing refs/GUIDs, качества, state и version-dependent flags. | **1958 / — / —** [1820–1962][pc-load] |
| Тот же `load`, путь без принятых savedata | Семь actual assets в `null`, qualities=0, пустые state arrays. | **1987 / — / —** [1965–1989][pc-load-reset] |

Каждый из семи `ReceiveWear*` сначала возвращается, если `thirdClothes==null`; First/Inspect в них обновляются только при наличии соответствующего компонента. Ветки `ReceiveVisualToggleState.SKIN` (868–875) меняют `isSkinned` и вызывают equipment visual methods, а не `HumanClothes.apply`. Equipment visual calls в `MYTHIC` также не прибавлены к этим 28 body calls. [PlayerClothing.cs:844–905][pc-toggle-all]

### Полный update из ReceiveClothingState

Метод получает seven GUID/quality/state и три флага через `context.reader`; это входы network state, а не установленные настоящим аудитом значения. [PlayerClothing.cs:1318–1368][pc-state-read]

Для Third порядок таков: owner `face`, `hair`, `beard` → owner `skin`, `color`, `BeardColor` → семь actual gear GUIDs в порядке shirt/pants/hat/backpack/vest/mask/glasses (с interleaved quality/state) → `isVisual` → `isMythic` → **один apply в 1414**. Внутри этого блока нет присваивания hand: его передаёт `InitializePlayer`, описанный выше. [PlayerClothing.cs:1378–1416][pc-state-third]

First получает только owner skin, shirtGuid и два флага перед своим apply (1418–1428). Inspect получает face/hair/beard, skin/color/BeardColor, семь GUIDs и два флага перед своим apply (1431–1453). Поэтому First нельзя использовать как доказательство полной рецептуры тела Third. Последующие `Characters.active` обновления относятся к preview state; они не устанавливают remote owner provenance. [PlayerClothing.cs:1418–1460][pc-state-preview]

### Как эти inputs доходят до callers в пределах файла

Сами network/economy/asset-resolver реализации за границей аудита. Здесь видны следующие локальные мосты; наличие метода отправки не доказывает, что в контролируемом запуске было принято соответствующее сообщение.

| Группа | Найденные локальные входы/отправки |
| --- | --- |
| Семь gear updates | Старые `tellWear*` передают `asset?.GUID ?? Guid.Empty` в соответствующий `ReceiveWear*`: 321, 456, 585, 711, 949, 1078, 1197. `askWear*(Item*Asset,...)` использует `SendWear*.InvokeAndLoopback`: 433, 562, 681, 817, 1055, 1174, 1293. [Shirt example][pc-shirt-bridge]; остальные точные apply scopes перечислены выше. |
| Toggle | `tellVisualToggle` передаёт type/toggle в receiver (837–839); `ServerSetVisualToggleState` отправляет type/isVisible через loopback (907–909); `ReceiveVisualToggleRequest` посылает инверсию текущего relevant флага (924–937). [837–943][pc-toggle-bridge] |
| Полный clothing state | `updateClothes` сначала использует `Assets.find` для семи входных item IDs, затем пишет GUID-or-empty, quality/state и flags в `SendClothingState.InvokeAndLoopback` (1509–1546). Оба `SendInitialPlayerState` отправляют `WriteClothingState` (1582–1589); writer использует текущие seven assets/GUIDs, quality/state и flags (1553–1579). [1509–1589][pc-state-bridge] |
| Face | Старый `tellSwapFace` вызывает receiver (1593–1595); `ReceiveSwapFaceRequest` вызывает `ServerSetFace` (1641–1643), который проверяет face count/pro access, затем отправляет `SendFaceState.InvokeAndLoopback` (1617–1630). [1593–1648][pc-face-bridge] |

`Assets.find`, nullable asset conversion, экономические item IDs и owner skin/face/hand здесь не вычисляются независимо. Для данного профиля значения задаёт `AuthoredControl`, а не подразумеваемый network/owner snapshot.

## Reset и изменения без прямого apply

`load` сначала копирует семь visual item IDs из owner. Если существует savedata Survival с принятой версией (`version>1`), читает version-dependent gear GUID/legacy IDs, flags и states, затем вызывает apply и возвращается. Иначе очищает **только семь actual assets**, quality и state, после чего вызывает apply. Это не полный reset face/skin/visual/hand; ранее назначенные visual IDs остаются. Вызов `load` из `InitializePlayer` закрыт `Provider.isServer`, хотя сам `load` публичный и внешние вызовы по двум файлам исключить нельзя. [PlayerClothing.cs:1810–1989][pc-load]

`onLifeUpdated` при server-side смерти и включённой потере одежды очищает seven actual assets, quality и state; затем вызывает `SendClothingState.InvokeAndLoopback` (1736). Прямого body apply в этом методе нет: visible receiver-chain и transport implementation — разные уровни доказательств. [PlayerClothing.cs:1668–1740][pc-life-reset]

`onStanceUpdated` меняет только `thirdClothes.hasBackpack` из vehicle/passenger state либо ставит true; прямого apply нет. Dirty effects этого setter нельзя устанавливать по caller-файлу. [PlayerClothing.cs:1651–1666][pc-stance]

Поиск `markAllDirty` в этих двух файлах дал ноль совпадений. Следовательно, свежий successful `Awake`, explicit setter inputs, полная dirty-state подготовка и единственный полный apply в контролируемом сценарии должны быть обоснованы рецептом `HumanClothes`; их нельзя объявить выполненными одним `PlayerClothing.InitializePlayer`, reset ветвью savedata или самим отсутствием refs.

## Что это разрешает утверждать для CONTENT-014

Для remote non-dedicated Third используем исходную модель после свежего успешного `Awake`, затем явно задаём выбранные caller inputs и один полный apply по отдельному рецепту. Описание должно маркировать этот профиль как **source-conditional / AuthoredControl**: `isMine=false`, `isRagdoll=false`, `Provider.isServer=false`, `Provider.isPvP=true`, `isVisual=false`, `canWearPro=false`, `hand=false`, skin `[0.2f,0.3f,0.4f,1.0f]`, face0; все заданные actual/visual gear refs отсутствуют. Сам факт отсутствия refs в профиле не является доказательством того, что настоящий player owner имел пустые inputs.

Здесь не установлены: реальный captured default player, глобальный Unity Awake/Start порядок, effective runtime HumanClothes material override, fallback asset existence, shader defaults, sampler/texture pixels или результат GPU. Эти пробелы нельзя заполнять состоянием First/Inspect. Вывод относится только к перечисленным двум exact source blobs и явным условиям профиля.

Проверки этого документа: scoped `rg -n '\.apply\(|markAllDirty|InitializePlayer\(|InitializePlayerStart\('` и `rg -c '\.apply\('` только по двум разрешённым исходникам; адресное чтение перечисленных диапазонов. Rust/Cargo/GPU/декодирование не запускались; прежние тесты не представлены как свежая проверка CONTENT-014.

[player-init]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/Player.cs#L1625-L1662
[player-start]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/Player.cs#L1556-L1599
[pc-init-select]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L1742-L1776
[pc-init-inputs]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L1778-L1816
[pc-shirt]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L326-L347
[pc-pants]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L461-L476
[pc-hat]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L590-L605
[pc-backpack]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L716-L731
[pc-toggle-cosmetic]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L844-L866
[pc-toggle-mythic]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L878-L901
[pc-vest]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L954-L969
[pc-mask]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L1083-L1098
[pc-glasses]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L1202-L1217
[pc-state-body]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L1378-L1453
[pc-face]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L1600-L1615
[pc-load]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L1810-L1962
[pc-load-reset]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L1965-L1989
[pc-toggle-all]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L844-L905
[pc-state-read]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L1318-L1368
[pc-state-third]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L1378-L1416
[pc-state-preview]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L1418-L1460
[pc-shirt-bridge]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L318-L433
[pc-toggle-bridge]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L837-L943
[pc-state-bridge]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L1509-L1589
[pc-face-bridge]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L1593-L1648
[pc-life-reset]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L1668-L1740
[pc-stance]: https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L1651-L1666
