# CONTENT-008: character rig / skin / animation — SDK evidence

Task: CONTENT-008, агент №2. Назначенная и проверенная база:
`58f7bf7b5e1a3b274475b69a9151ce8644723edadd54b9a315d7e4e78ef031a7`.
SDK pin: `c8f74c43e229e0510f246b17c0650c050ae0d203`,
[SmartlyDressedGames/U3-SDK](https://github.com/SmartlyDressedGames/U3-SDK/tree/c8f74c43e229e0510f246b17c0650c050ae0d203).

Ниже — проверка source selection и предложение контракта, а не утверждение о
декодировании installed meshes/clips или готовности native skinning. SDK YAML
GUID/fileID — editor source identity; installed serialized-file/pathID/hash
нужно подтвердить отдельно. Название clip не является декодированной анимацией.

## Метод и граница источников

Общий sparse SDK читался с `GIT_NO_LAZY_FETCH=1`, без fetch и изменений.
Отсутствующие blobs получены по exact pinned raw URL в собственный
`D:\UnturnedRust\agents\agent-2\cache\content-008-sdk`.
Скачивание ограничивалось 4 MiB на файл. Для 17 перечисленных ниже cached files
повторно вычислен Git SHA-1 от `blob <length>\0 + raw bytes` и проверено совпадение
с pinned `git ls-tree`. Ещё шесть animation-source files независимо сверены
read-only помощником тем же способом. Таблица содержит SHA256 точных bytes;
строки считаются по физическим source lines, без HTML-нормализации.
SDK/original installation, код проекта, cache DTO и Cargo не менялись.

## Выбор prefab: local, remote и inspect — разные источники

[GameMode.cs:11–31](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Game/GameMode.cs#L11-L31)
задаёт default `getPlayerGameObject`:

| Условие | Точный Resources key | Source prefab |
| --- | --- | --- |
| `Dedicator.IsDedicatedServer` | `Characters/Player_Dedicated` | `Assets/Resources/Characters/Player_Dedicated.prefab` |
| Не dedicated, `playerID.steamID == Provider.client`, `WITH_NOREDIST` | `Characters_NoRedist/Player_Server` | Альтернативный private-build path; не заменять публичным SDK prefab без явного selection context |
| Та же local branch без `WITH_NOREDIST` | `Characters/Player_Server` | `Assets/Resources/Characters/Player_Server.prefab` |
| Остальной non-dedicated player | `Characters/Player_Client` | `Assets/Resources/Characters/Player_Client.prefab` |

Это default виртуальный GameMode method. `Provider.addPlayer` вызывает текущий
`gameMode.getPlayerGameObject`, затем ставит placement position/rotation:
[Provider.cs:1183–1201](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Provider/Provider.cs#L1183-L1201).
Отсюда нельзя выводить выбор каждого custom game mode.

Local `Player.InitializePlayerStart` берёт непосредственные `First` и `Third`,
а отдельный inspect model создаёт через `WITH_NOREDIST ?
Characters_NoRedist/Inspect : Characters/Inspect`; inspect получает position
`(256,-256,0)` и rotation Euler `(90,0,0)`:
[Player.cs:1555–1579](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/Player.cs#L1555-L1579).
Это instance placement, не mesh-local или bind transform.

Для первого ограниченного source slice предлагаются ровно два renderers
**remote default `Player_Client/Third/Model_0` и `Model_1`**, а не смешение
viewmodel, inspect и third-person rigs. `Player_Server`, `Inspect`, `Preview`
проверены как соседние source contexts, но не расширяют выбранный mesh slice.

## Точные SDK YAML links выбранного slice

Источник:
[Player_Client.prefab](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Resources/Characters/Player_Client.prefab),
SHA256 `b98e4df57e8fceb78bd6abb61c8abbffccf72c60a38d3a96d5dd463b0882f8f3`.

| Object / property | Exact YAML evidence |
| --- | --- |
| Root `Player_Client` | GO `100000`, Transform `400000`; children source order `[400040,400096]` (lines 3–52) |
| `Third` | GO `100040`, Transform `400040`, parent `400000`; children order `[400082 Model_0,400036 Skeleton,400038 Model_1]` (1195–1229) |
| `Skeleton` | GO `100036`, Transform `400036`, parent `400040`; children order `[400024 Left_Hip,400026 Right_Hip,400034 Spine]` (1059–1090) |
| `Model_0` | GO `100082`, Transform `400082`; class137 `13700004` (1332–1433) |
| `Model_0.m_Mesh` | `{fileID:4300004,guid:246679131013f5246a6f32551d4f4b94,type:3}` (1410) |
| `Model_1` | GO `100038`, Transform `400038`; class137 `13700000` (1093–1193) |
| `Model_1.m_Mesh` | `{fileID:4300004,guid:c6470f913a4209046bf90adeda681408,type:3}` (1170) |
| Both renderers | `m_Bones` содержит 16 entries в одинаковом порядке; `m_RootBone={fileID:400034}` (1171–1189 /1411–1429) |

Mesh GUIDs подтверждены source importer metadata:
[Human/Model_0.fbx.meta:2](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Models/Characters/Human/Model_0.fbx.meta#L2) → `246679...`,
class43 internal ID `4300004` на 247;
[Ragdoll/Model_1.fbx.meta:2](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Models/Characters/Ragdoll/Model_1.fbx.meta#L2) → `c6470...`,
тот же class43 internal ID на 217. Имя каталога Ragdoll не является основанием
отбрасывать `Third/Model_1`: prefab прямо использует эту ссылку.
Human metadata содержит `meshCompression:0` (371), `skinWeightsMode:0`,
`maxBonesPerVertex:4`, `minBoneWeight:0.001` (389–391); это importer settings,
а не proof actual installed vertex influences/mesh encoding.

Palette нельзя сортировать по имени или заменять порядком DFS:

| Slot | Transform ID → source name | Slot | Transform ID → source name |
| --- | --- | --- | --- |
| 0 | `400034 Spine` | 8 | `400016 Right_Hook` |
| 1 | `400030 Left_Shoulder` | 9 | `400028 Skull` |
| 2 | `400014 Left_Arm` | 10 | `400024 Left_Hip` |
| 3 | `400022 Left_Hand` | 11 | `400010 Left_Leg` |
| 4 | `400018 Left_Hook` | 12 | `400008 Left_Foot` |
| 5 | `400032 Right_Shoulder` | 13 | `400026 Right_Hip` |
| 6 | `400012 Right_Arm` | 14 | `400006 Right_Leg` |
| 7 | `400020 Right_Hand` | 15 | `400002 Right_Foot` |

**`m_RootBone=Spine` не является ancestor всех palette entries.** Hips — siblings
Spine под Skeleton. Проверка «все bones должны быть descendants rootBone»
неверно отвергнет этот exact source rig. Полный Transform closure следует
строить от проверенного prefab/rig scope, сохраняя `rootBone` отдельно.
Нужно проверить `m_Father`, ordered `m_Children`, component-owner/reverse links,
уникальность identities, циклы и выходящие за scope ссылки.

## Animation binding: legacy Animation, два selected clip references

`Third` имеет **class111 Animation**, YAML object `11100000`, owner GO `100040`
(1232–1240). `m_Animation` на 1241 указывает
`guid:41517d18ddd3d0240918f54ebb749566,fileID:7400008`.
Список `m_Animations` содержит **28 source references** (1242–1270):

| Выбранный clip | List ordinal, с нуля | Raw source reference | Подтверждение имени |
| --- | ---: | --- | --- |
| `Idle_Stand` | 0 | GUID `41517d18ddd3d0240918f54ebb749566`, fileID `7400008` (1243) | `Idle/Animation.fbx.meta:166–167` |
| `Move_Walk` | 3 | GUID `76973de1820ed5c4d91df02d8aacd47f`, fileID `7400008` (1246) | `Move/Animation.fbx.meta:136–137` |

Пути metadata:
`Assets/Game/Sources/Animations/Characters/Human/Basic/{Idle,Move}/Animation.fbx.meta`;
точные [Idle ID/name anchors](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Animations/Characters/Human/Basic/Idle/Animation.fbx.meta#L166-L167)
и [Move ID/name anchors](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Animations/Characters/Human/Basic/Move/Animation.fbx.meta#L136-L137).
В Idle `Idle_Stand` frame range `[0,59]` на 231–235; Move `Move_Walk` `[0,29]`
на 251–255. `animationCompression:0` находится на Idle222/Move177,
`animationType:1` — Idle943/Move638. Эти числовые importer settings и frame
ranges не подтверждают actual installed `AnimationClip` compression, sample
rate, length или decoded curves. Не вычислять duration из source frame range
без проверенной временной базы. YAML `m_PlayAutomatically:0`,
`m_AnimatePhysics:0`, `m_CullingType:0` — отдельные raw authoring flags
(1272–1274), не результат проигрывания.

Проверенные runtime consumers:

- [CharacterAnimator.cs:13,202–218](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/CharacterAnimator.cs#L202-L218):
  field `Animation`, `GetComponent<Animation>()`, `Skeleton/Spine`, затем
  `Spine/{Skull,Left_Shoulder,Right_Shoulder,Spine_Hook}`. Имя C# класса
  CharacterAnimator не означает Unity class95 Animator.
- [PlayerAnimator.cs:1593–1694](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerAnimator.cs#L1593-L1694):
  local first — `MainCamera.instance/Viewmodel` (1605), third — `player.third`
  (1622/1684), inspect — `player.character` HumanAnimator (1670). Renderer links
  Model_0/Model_1 и Skeleton задаются отдельно; viewmodel camera на 1649 имеет
  path `Skeleton/Spine/Skull/ViewmodelCamera`.
- [CharacterAnimator.cs:41–85](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/CharacterAnimator.cs#L41-L85):
  clips добавляются по `clip.name`, recursive mixing выбирает shoulders/skull;
  equipped-animation mixing включает Spine_Hook и item transform. State/play
  lookups на 145–185 проверяют имя, а не гарантируют присутствие clip.
- [HumanAnimator.cs:29–64](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanAnimator.cs#L29-L64):
  procedural pose correction временно переподчиняет shoulders/Spine_Hook к Skull,
  затем возвращает к Spine. Authored hierarchy не равна evaluated runtime pose.
- [PlayerAnimator.cs:932–1015](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerAnimator.cs#L932-L1015):
  movement/stance выбирает `Move_*` и `Idle_*` strings; gesture mixing отдельно
  на 1702–1713. Строки не заменяют source clip identities/curve bindings.

В CharacterAnimator/HumanAnimator/PlayerAnimator не найден Mecanim
AnimatorController binding; выбранный SDK prefab явно содержит Animation111.
Это scoped вывод по этим источникам, а не утверждение «Animator отсутствует
во всём SDK/игре». Installed counterpart ещё требует class/link verification.

Equipped clips вне двух selected body clips: owner bundle загружает GameObject
`Animations` в [ItemAsset.cs:993–1015](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ItemAsset.cs#L993-L1015).
`initAnimations:744–794` берёт Animation, перечисляет states/clip references,
пропускает null с диагностикой и ожидает `Equip`.
[PlayerEquipment.cs:1619–1625](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerEquipment.cs#L1619-L1625)
выбирает `useableSkin?.overrideAnimations ?? asset?.animations`; это override,
не слияние. Legacy skin branch
[SkinAsset.cs:227–255](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/SkinAsset.cs#L227-L255)
также читает owner-bundle `Animations`, не global Resources.

## Одежда: selection context не равен отдельному mesh на каждую вещь

[PlayerClothing.cs:1742–1776](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L1742-L1776):
local first clothes — `player.first/Camera/Viewmodel`, `isMine=true`; third —
`player.third`; inspect — `player.character`; remote получает third clothes.
`HumanClothes.Awake:1623–1662` находит Skeleton/Spine/Skull, Model_0/Model_1
SkinnedMeshRenderer и кеширует их исходные `sharedMesh` как humanMeshes.

[HumanClothes.cs:969–1063](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs#L969-L1063):
visual clothing имеет условный cosmetic priority; если shirt отсутствует и vest
объявляет fallback shirt, используется этот AssetReference. Для видимого shirt
`isMine` выбирает `characterMeshOverride1pLODs` либо `3pLODs`, material override
применяется отдельно; возврат к humanMeshes/materialClothing явно отдельный.
Pants branch здесь назначает albedo/emission/metallic textures, не отдельную
skinned модель. Это не доказательство отсутствия иных clothing models вообще.

[ItemShirtAsset.cs:61–156](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ItemShirtAsset.cs#L61-L156):
dedicated branch обнуляет overrides. Non-dedicated source inputs:
`Has_1P_Character_Mesh_Override` ParseBool(false), один 1P slot;
`Character_Mesh_3P_Override_LODs` ParseUInt16; `Has_Character_Material_Override`
ParseBool(false). Bundle roots — `Character_Mesh_1P_Override_<index>` и
`Character_Mesh_3P_Override_<index>`, с fallback
`Character_Mesh_Override_<index>`. Mesh берётся у root MeshFilter.sharedMesh,
material — `Character_Material_Override`; при отсутствии material override
читается required `Shirt` texture. ItemPantsAsset:26/40/61 загружает
`Pants`/`Emission`/`Metallic` textures.

`setCharacterMeshes:1575–1607` сопоставляет непустые renderer slots по LOD index,
при нехватке mesh LODs использует последний mesh; null/empty array очищает
sharedMesh. Этот код не перестраивает renderer.bones. Следовательно replacement
mesh должен проверяться с фактической palette/bindposes; совпадение имён bones
само по себе не доказывает совместимость. Выбранные два body LOD meshes не
объявляются двумя полностью перенесёнными предметами одежды.

## Предложение минимального DTO ведущему — пока без изменения shared cache

1. `RigSource` хранит container SHA, serialized file/pathID/class/object SHA,
   selection context и generation. Ordered `RigNode` имеет source Transform/GO
   identity, parent index, ordered children, raw local TRS и validation status.
   Closure включает ancestors/intermediate nodes, а не только skin palette.
2. `SkinBinding` связывает exact renderer, mesh и rig generation: mesh-local
   vertex count, **ordered palette slot → RigNode**, raw rootBone reference,
   ordered bind matrices, raw bone indices/weights с явным layout/count.
   Mesh data разделяется через immutable Arc; instance pose хранится отдельно.
   Raw source и derived native data имеют разные явно названные поля/spaces.
3. `AnimationSource` хранит Animation111 owner/default/list ordinals и complete
   selected clip identity. `ClipMetadata` хранит реально прочитанные legacy,
   compression, sample-rate/time-range, curve groups/binding paths и статусы
   decoded/opaque/unsupported. Opaque compressed block hash/count не становится
   пустым успешно декодированным clip. Два selected metadata clips — верхний
   предел slice; прочие references можно инвентаризировать без их декодирования.
4. Reload заменяет validated immutable generation атомарно; skeleton/skin/clip
   joins одной generation проверяются до публикации. Editor использует тот же
   asset identity/registry, показывает source/derived/unknown, сохраняет authored
   edits отдельными командами с undo; bone names не становятся глобальным ID.
   Engine/renderer/cache DTO и runtime animation evaluator остаются у ведущего.

Для column-vector обозначения `W_b(bind)` и `W_m(bind)`:
`B_i = inverse(W_b_i(bind)) * W_m(bind)`;
mesh-local skin palette при pose `t` —
`P_i(t) = inverse(W_m(t)) * W_b_i(t) * B_i`.
Согласованность индексов bindposes/bones и пример этого mesh-relative bind
показаны в [Unity2022.3 Mesh.bindposes](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/Mesh-bindposes.html);
[SkinnedMeshRenderer.bones](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/SkinnedMeshRenderer-bones.html)
задаёт palette used for skinning. Это семантика API, не proof конкретного
serialized byte layout.

Native reflection `D=diag(1,1,-1,1)` применяется **один раз**: `v'=Dv`,
каждый local/world/bind matrix `M'=DMD`. Тогда `P'=DPD`, порядок умножения
сохраняется. Не отражать повторно после baked prefab/world placement и не
смешивать mesh-local vertices с prefab-space bind matrices. Raw authored
quaternion сохраняется; derived rotation можно получать из `DRD` с отдельной
проверкой и непрерывным выбором quaternion sign, без поключевой произвольной
канонизации. Матричный layout, affine/TRS scope, shear/reflection и единицы
должны быть указаны в контракте. Mesh winding/tangent handedness согласуются
с прежним native-Z контрактом, а не исправляются второй раз в skinning.

Необходимые independent oracles: bind-pose identity deformation; mesh и rig с
разными non-identity transforms; отражение/неравномерный scale; translation
на ancestor вне palette; palette order, отличный от DFS; hips вне rootBone
subtree; split/reload generation mismatch. Counts/matrix entries/weights должны
быть finite и bounded до allocation/expansion; positive influences требуют
валидного palette index. Missing/zero/invalid sums и unsupported encodings
не маскируются автоматическим renormalize, name remap или identity fallback.
Точные bounds/f32 tolerances и поддерживаемые influence layouts требуется
зафиксировать с reader implementation и её тестами.

## Raw-byte provenance

Пути `.cs` относительно `Assets/Runtime/Assembly-CSharp/Unturned/`.
Model/animation metadata paths ниже относительно `Assets/Game/Sources/`.

| Source | Bytes | SHA256 |
| --- | ---: | --- |
| `Game/GameMode.cs` | 1077 | `57fd246159a7c8a386e707851a52134f9ad7228700828675ece063fcd9187e6f` |
| `Provider/Provider.cs` | 233223 | `8abcdc04020898a74bf3300e9e155e2b965c0b92407a1d7365612a1ca68e102f` |
| `Player/Player.cs` | 62557 | `adcfaf200549e424d436375833a59af335b76256ae8d48d32978db757c64f1a2` |
| `Player/PlayerClothing.cs` | 63702 | `b0666f657353e341c19b70132e1cd591da80ccd3b34fbdd6654640b2458e12ff` |
| `Characters/HumanClothes.cs` | 43350 | `d0916fbff6fcc5f2737de18034f0cb83ee8ef8e90714c76ce54705654354755b` |
| `Bundles/ItemShirtAsset.cs` | 6579 | `ea4cbf4ae8b0706e76a1e5bc7ceebdcf837361397bea04a2d54d5bd7d5c3e345` |
| `Bundles/ItemPantsAsset.cs` | 2668 | `7ed3f4c5910f2066f9601343cfe7e1af93dd68494b8d62ab6b643de37fc46a45` |
| `Characters/CharacterAnimator.cs` | 4470 | `cd273939f1179465b228375c67a825642ead0b1298a57d298bcc3e1650112e1c` |
| `Characters/HumanAnimator.cs` | 2548 | `cb8b9eb9ab675efa8f8c191a5f1abacb9da3005faf7351d45f8d1c1829eaaa33` |
| `Player/PlayerAnimator.cs` | 58318 | `8c5ef88e97127b33114caa7185541902d9e523b6d57bdbcfa9dc28f502f1142c` |
| `Player/PlayerEquipment.cs` | 100788 | `683af0d6a0894558cd003f0d0c04fdea8c8be0c5e02728211a634487f0547f5c` |
| `Bundles/ItemAsset.cs` | 79922 | `c0814fd7ea14efa52e75c876e7d31f3cf5a7c1effe7d3ef27261afa37accd595` |
| `Bundles/SkinAsset.cs` | 8262 | `343d902f523b5d1eef96762d8d8f94e251e82d456c7d994dc782502d1aeb73d0` |
| `Assets/Resources/Characters/Player_Client.prefab` | 49107 | `b98e4df57e8fceb78bd6abb61c8abbffccf72c60a38d3a96d5dd463b0882f8f3` |
| `Assets/Resources/Characters/Player_Server.prefab` | 93304 | `406204c13dc40e947653114b4a7694a87f400addf17804cd28082808db2410aa` |
| `Assets/Resources/Characters/Inspect.prefab` | 38099 | `c51b3b99785cb3017a0c86723be0624c098c5172a9f74613fe68560a680f047e` |
| `Assets/Resources/Characters/Preview.prefab` | 27540 | `2de803765968611e51577ebdaf889a872d0531d71c549b965e2f8fc404796876` |
| `Models/Characters/Human/Model_0.fbx.meta` | 9283 | `ccb2250a438bccbeab18a81158d5c8d55a926b3d71125d08ae50810a1fabecf9` |
| `Models/Characters/Ragdoll/Model_1.fbx.meta` | 8663 | `bdcb21d38944e1224d5f8926b9d5231ea6e556ce4046e23b9c698aa1c533a100` |
| `Animations/Characters/Human/Basic/Idle/Animation.fbx.meta` | 25385 | `e6f2b5cf21722acc492f4e5b9ed7842cf5aff688866c8277fef57c8b5270be5e` |
| `Animations/Characters/Human/Basic/Move/Animation.fbx.meta` | 16828 | `ed4ab1a4c6f34f1325b721fe1c13bf1d7975df399f5eadb5f9768c8b299ff011` |
| `LICENSE.txt` | 6568 | `122f386daa860e8f662c2aab3e692d3eab5d75dadfad313824b151c9478d0eb8` |
| `THIRDPARTYNOTICES.txt` | 32179 | `fe0c0131ebc7a5d1bb553222642054f5e973d03c948781020351e66791b8adcb` |

## Лицензия и состояние проверки

Источник правил — закреплённые
[LICENSE.txt](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/LICENSE.txt#L14-L21)
и [THIRDPARTYNOTICES.txt](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/THIRDPARTYNOTICES.txt).
Лицензионное происхождение SDK и обязательные notices сохраняются; эта записка
не изменяет оценку прав installed/private content. В Git передаются ссылки,
hashes и описание, без FBX, prefab YAML, meshes/clips/textures/raw dumps.
Unity/CLR/Editor не устанавливались и не запускались.

В этом аудите Rust builds/tests не запускались. Installed source identities,
skin/bind/curve decoding, repeatable original report и renderer/runtime parity
здесь **не объявлены проверенными**. Их фактические результаты будут записаны
в отдельном implementation receipt ведущего. Следующий шаг этой части —
read-only review реализации reader/validation и границ supported/unsupported.
