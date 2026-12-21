# CONTENT-006: source ground-query metadata и TagManager

Task: CONTENT-006. Агент №2, 10 декабря 2026. Base:
`663a5b63420af5a1a17a901fbafb57d6e8ef81acbeb18dbc759741b696e60f44`.
U3 SDK pinned revision `c8f74c43e229e0510f246b17c0650c050ae0d203`.
Это доказательная записка к source intermediate; она не объявляет raw prefab
flags результатом Unity simulation или готовым runtime ground/audio resolver.

## checkGround: query и routing

[PlayerMovement726–775](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L726-L775)
сбрасывает materialName/materialIsWater и выполняет **Physics.SphereCast**735:
radius=`PlayerStance.RADIUS−0.001f`, origin=`position+(0,radius,0)`,
length=`SKIN_WIDTH+0.025f=0.125f` (SKIN_WIDTH=0.1f,57),
mask=`RayMasks.BLOCK_COLLISION`, `QueryTriggerInteraction.Ignore`.
Ignore задан явно и не является зависимостью от глобального queriesHitTriggers.

[RayMasks126](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Utils/RayMasks.cs#L126)
и [LayerMasks56–70](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Utils/LayerMasks.cs#L56-L70)
дают `BLOCK_COLLISION = 473546752 = 0x1c39c000`:

| Layer index | Name |
| --- | --- |
| 14 | Resource |
| 15 | Large |
| 16 | Medium |
| 19 | Environment |
| 20 | Ground |
| 21 | Clip |
| 26 | Vehicle |
| 27 | Barricade |
| 28 | Structure |

Default0, Water4, Small17, Ladder25 и Ground2 layer31 не входят в mask.
Тег Ground и слой Ground — независимые данные: mask проверяет layer, routing
после попадания проверяет tag. Ни один не заменяет другой.

После grounded check: CLIMB748–752 задаёт `Tile`; SWIM или underwater от
`transform.position`753–757 задаёт `Water`; затем
`ground.transform.CompareTag("Ground")`760 направляет к
`PhysicsTool.GetTerrainMaterialName(transform.position)`762. Иначе используется
`ground.collider?.sharedMaterial?.name`766. Terrain sample берётся в **позиции
игрока**, не в hit.point и не обязательно в переданном checkGround position:
вызов checkGround(newPosition)678 показывает различие этих inputs.
Overrides controller.isGrounded/stance738–746 могут дать grounded без cast hit
и без materialName; из одного bool grounded нельзя выводить surface.

## TagManager: три разные версии и явный numeric mapping

SDK [ProjectSettings/TagManager.asset](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/ProjectSettings/TagManager.asset#L1-L72)
имеет YAML class78, `serializedVersion: 2` на5,29 custom tags7–35 и32 layers37–68.
[ProjectVersion.txt1–2](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/ProjectSettings/ProjectVersion.txt#L1-L2)
фиксирует Unity `2022.3.62f3`, editor revision `96770f904ca7`.
Это не serialized-file format22 установленного player file и не TypeTree hash.

YAML перечисляет **custom names**, но сам не содержит built-in numeric table
или offset20000. Для этих чисел отдельно проверен внешний reference reader:
[AssetRipper TagManagerExtensions17–53,57–94](https://github.com/AssetRipper/AssetRipper/blob/f60b38cc3726ae8dd7097c5ad2744b6e4f35f893/Source/AssetRipper.SourceGenerated.Extensions/TagManagerExtensions.cs#L17-L94)
и [TagManagerConstants5–11](https://github.com/AssetRipper/AssetRipper/blob/f60b38cc3726ae8dd7097c5ad2744b6e4f35f893/Source/AssetRipper.SourceGenerated.Extensions/TagManagerConstants.cs#L5-L11),
pinned commit `f60b38cc3726ae8dd7097c5ad2744b6e4f35f893`.
Это corroborating reader evidence, не реализация native Unity TagManager из SDK
и не новая runtime dependency; код reader не переносился.

| Raw built-in ID | Confirmed name |
| --- | --- |
| 0 | Untagged |
| 1 | Respawn |
| 2 | Finish |
| 3 | EditorOnly |
| **4** | **reserved/unknown; не назначать имя** |
| 5 | MainCamera |
| 6 | Player |
| 7 | GameController |

Custom ID=`20000+zero-based index` подтверждён обоими направлениями reader.
Полный SDK порядок custom tags:

```text
0 Logic       1 Enemy       2 Viewmodel   3 Debris     4 Item
5 Resource    6 Large       7 Medium      8 Small      9 Sky
10 Environment 11 Water    12 Ground     13 Clip      14 Navmesh
15 Zombie    16 Agent      17 Ladder     18 Vehicle   19 Barricade
20 Structure 21 Tire       22 Trap       23 Ground2   24 Animal
25 UI        26 Border     27 Viewport   28 Node
```

Следовательно Ground=`20012` (YAML19/index12), Ladder=`20017` (24/index17),
Ground2=`20023`. Это не номера layers20/25/31.
ID8..19999 и custom index вне подтверждённого каталога должны быть unresolved,
а не fabricated tag name. Reader отдельно содержит старое исключение для
Unity5.0..5.5; переносить его на2022.3 нельзя.

Installed audit должен отдельно подтвердить version/layout class78, порядок
tags/layers и source/object hashes конкретного globalgamemanagers. Совпадение
SDK имён не доказывает fingerprint установленной игры или всех её prefab IDs.
Для Ground20012 и Ladder20017 нужны реальные raw owner IDs в original receipt.

## Owner GameObject и hierarchy facts

UnityCsReference tag `2022.3.62f3` разрешён в commit
`277e5afe7e4ed8f738b11913291a943b62b781d7`.
[Component.bindings26–29](https://github.com/Unity-Technologies/UnityCsReference/blob/277e5afe7e4ed8f738b11913291a943b62b781d7/Runtime/Export/Scripting/Component.bindings.cs#L26-L29)
возвращает GameObject **этого component**. Поэтому owner collider берётся из
его source m_GameObject link с проверкой class1, identity/hash; renderer или
первый подходящий parent не являются заменой неразрешимого owner.
[GameObject.bindings268–322](https://github.com/Unity-Technologies/UnityCsReference/blob/277e5afe7e4ed8f738b11913291a943b62b781d7/Runtime/Export/Scripting/GameObject.bindings.cs#L268-L322)
разделяет layer, tag, activeSelf и activeInHierarchy.

Raw m_IsActive означает authored local activeSelf. Для authored активности
внутри prefab нужны self и все подтверждённые ancestor flags; пропуск/цикл/
несогласованная ownership chain не равны true. Активность внешних map/region
parents и runtime mutations — отдельный context. Семантика conjunction также
подтверждается [Unity2022.3 activeInHierarchy](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/GameObject-activeInHierarchy.html).
Отсутствующие/malformed m_Enabled/m_IsTrigger/layer/tag следует сохранять
отдельно, не заменять предполагаемыми enabled=true/trigger=false/layer0/tag0.

[Dynamics.bindings320–342](https://github.com/Unity-Technologies/UnityCsReference/blob/277e5afe7e4ed8f738b11913291a943b62b781d7/Modules/Physics/ScriptBindings/Dynamics.bindings.cs#L320-L342)
разделяет Collider.enabled, isTrigger, attachedRigidbody и sharedMaterial.
**Hit transform может иметь другого owner:** RaycastHit.transform61–75 этого
же файла возвращает attached Rigidbody.transform, иначе collider.transform.
Следовательно raw collider-owner tag не всегда равен тегу ground.transform,
который использует SDK routing. Неизвестную Rigidbody attachment нельзя
заменять предположением, что это всегда collider owner.

В самом SDK raw authoring также не гарантирует окончательный runtime state:

- ObjectAsset.validateModel113–170 задаёт ожидаемые Small/Medium/Large tag/layer
  для root и Model_0; вызовы server/client207/222. Это до shouldValidateAssets172.
  Исправление760–824 запускается только при несовпадении соответствующего root,
  меняет совпадающий preorder prefix и останавливается на первом differing child.
  Нельзя присвоить type-layer всем descendants или игнорировать частичный repair.
- InteractableObjectRubble259–295 переключает Alive/Dead секции и aggregate
  hierarchy. Source-active и принятый intact-rubble context следует различать.
- LevelObject784–816 может удалить root collider у части small/decal объектов
  и Rigidbody вне editor. Root activation1040–1074 зависит от runtime conditions;
  renderer visibility1068/1077 — отдельное состояние. Invisible не равно inactive.

Source metadata и optional bounded eligibility description не меняют порядок,
число или координаты принятых collision arrays и не доказывают full query parity.

## Effective terrain: точные условия для отдельного API

LandscapeTile constructor705–748 создаёт8 slots: slot0 GUID
`498ca625072d443a876b2a4f11896018` (Fallback_Green828), slots1..7 invalid.
Read148–198 переписывает только authored Materials count. **Omitted slot**
сохраняет constructor value и вообще не проходит redirect loop; явно authored
invalid/null slot заменяет default, skip-ит redirects и остаётся invalid.

Для valid authored ref алгоритм160–191:

1. Если Level.shouldUseHolidayRedirects, Find original asset; при успехе взять
   ровно один getHolidayRedirect и заменить ref, только если ref valid.
   Существование target перед заменой не проверяется; missing target сохраняет
   новый effective GUID и получает known-missing registration184–187.
2. Editor — **else if**, только при Level.isEditor && HasRedirects154.
   Holiday flag подавляет editor даже при отсутствии active holiday, target
   или original asset. EditorAssetRedirector22–38 делает один old→new lookup,
   Assets.find(new) и cast к LandscapeMaterialAsset. Missing/wrong-type target
   возвращает null: LandscapeTile оставляет original ref.
3. Присвоить конечный ref в тот же ordinal191. Нет recursive holiday/editor
   chain traversal и нет перехода к следующему по весу material.

LandscapeMaterialAsset84–100: CHRISTMAS/HALLOWEEN/APRIL_FOOLS выбирают refs;
прочие holidays дают invalid. Поля154–156 — `Christmas_Redirect`,
`Halloween_Redirect`, `AprilFools_Redirect`.
EditorAssetRedirector85–96 сохраняет первый old-GUID mapping при конфликте
и предупреждает; native bounded input должен явно диагностировать duplicates.
Циклы в declared graph могут быть диагностикой, но не поводом изобретать
неограниченный recursive SDK redirect algorithm. Context задаётся input, не датой.

Physics_Material147 использует case-sensitive Enum.TryParse; comma forms нельзя
превращать в произвольное custom name. По TASKS допускается точный unsupported
result с сохранением raw value. Full Mono parser parity этой запиской не заявлена.

## Raw-byte provenance

SHA-256 рассчитаны по raw HTTPS bytes в памяти и сверены с Git blob SHA-1
GitHub API/pinned tree; BOM и blank lines сохранены. Публичные anchors относятся
к physical source lines. SDK и originals не изменялись, Unity/game binaries
не запускались.

Пути U3 ниже относительно `Assets/Runtime/Assembly-CSharp/Unturned/`, кроме
явно указанных ProjectSettings и Framework:

| Source | SHA-256 |
| --- | --- |
| ProjectSettings/TagManager.asset,1–72 | `866c7e633a8b78234b2cdf7180eaa84b6a0508629ca035d0c846449f50ab7255` |
| ProjectSettings/ProjectVersion.txt,1–2 | `b51164d22c4d2716ba8aee7f0b59d6b7dd0efa8552fd1db2a8c3b123fae3a1ec` |
| Player/PlayerMovement.cs,726–775 | `4c05367ddfc99f08700c4b851a43b766d0981627bd737d6bd9d47c137420c7b4` |
| Utils/RayMasks.cs,126 | `095e29c07d8c6fb92ea91917c750fe50f3bf4107bbb9cd902a9aa013c2ab6417` |
| Utils/LayerMasks.cs,56–70 | `26036779e20ef9cb9d20deb3ddc5f31106a67f41b5e5dfc68d135cc9125ac6a4` |
| [Bundles/ObjectAsset.cs,113–170,760–824](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ObjectAsset.cs#L760-L824) | `a0855db09c8a2781b943ed83f9c7660bc59659ae232d4fbfd74f2f9ca1e4edcc` |
| [Level/LevelObject.cs,784–816,1040–1074](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Level/LevelObject.cs#L784-L816) | `16e24a9b7de54e72295715b281623d1e49d85d59969cfe0593a82a88234c680b` |
| [Interactable/InteractableObjectRubble.cs,259–295](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Interactable/InteractableObjectRubble.cs#L259-L295) | `87b6f6258bce28439d5102dd79f0e45b5532a0ee66bd437e36fcdb533fa61375` |
| [Edit/EditorAssetRedirector.cs,17–38,85–96](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Edit/EditorAssetRedirector.cs#L17-L38) | `b7f7964c1704168a4bfbe457bd96aaee16892142848f43f04ab3e5795365e475` |
| [Framework/Landscapes/LandscapeTile.cs,148–198,705–748,828](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Framework/Landscapes/LandscapeTile.cs#L148-L198) | `52d70ccc60852d58c03f9bb9d95d987f2190091ac53cc4ee6250dd0e3c28059a` |
| [Bundles/LandscapeMaterialAsset.cs,84–100,138–156](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/LandscapeMaterialAsset.cs#L138-L156) | `a1713206dc159cd409648a44a566255315aee260729b8239a19e72a12b1484b1` |

Внешние references закреплены отдельно от U3 SDK:

| Repository revision / source | SHA-256 |
| --- | --- |
| AssetRipper `f60b38cc…`, Source/AssetRipper.SourceGenerated.Extensions/TagManagerExtensions.cs | `50209a601c7a157aa2872bf85f5e07165a206c5995544593719e86df919d36b8` |
| AssetRipper `f60b38cc…`, Source/AssetRipper.SourceGenerated.Extensions/TagManagerConstants.cs | `2067d18e992de5385ea6da007c95f894d74607907feb2f7b4b940a906dd1f164` |
| UnityCsReference `277e5afe…`, Runtime/Export/Scripting/Component.bindings.cs,26–29 | `f8d15b75e8ac8cfec5fe6125d5d905ad4d72fd9a6675800e804f83e01b8fb611` |
| UnityCsReference `277e5afe…`, Runtime/Export/Scripting/GameObject.bindings.cs,268–322 | `8db7687e53c6f87bbd37ea163ea23445416a2e65fae3a095ad30196c1d93d08e` |
| UnityCsReference `277e5afe…`, Modules/Physics/ScriptBindings/Dynamics.bindings.cs,61–75,320–342 | `3aec46a4e4e8f69f3001b74e6c37432d33c08ff7156f48e4382f7f83ebc0e6ba` |

Нужные последующие checks: raw owner links/class/null/malformed flags; complete
bounded hierarchy и missing parent; numeric tag4/unknown/custom bounds;
Ground-tag против Ground-layer; actual query mask без изменения геометрии;
constructor omitted против explicit invalid; one-hop holiday/editor precedence;
source/object hashes и повторяемый original report. Этот список — критерии
следующей проверки, не заявление об уже выполненных Rust tests/original run.
