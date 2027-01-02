# CONTENT-007: prefab runtime-witness — SDK evidence

Task: CONTENT-007, агент №2. Назначенная база:
`633777bbb0f7cfc1c2f7e03bb9f77a616d40ce71313b2960cd7699d08f2cde5e`.
U3 SDK pinned revision `c8f74c43e229e0510f246b17c0650c050ae0d203`.
UnityCsReference `2022.3.62f3` pinned commit
`277e5afe7e4ed8f738b11913291a943b62b781d7`.
Ниже — source факты и требования к доказательствам. Witness не вычисляет
окончательные runtime layer/tag/activity/attachment и не меняет legacy geometry.

## Поля определения: raw input отдельно от SDK defaults

Gameplay `Type` из тела определения не равен `Metadata.Type`, который обозначает
класс asset. Для flat и nested Asset-layout требуется сохранить выбранный body
и source file fingerprint; malformed body не маскируется как flat definition.
Отсутствие, Flag/null, quoted empty string, scalar, dictionary/list и duplicate
key/parse failure не должны сливаться в присвоенное по умолчанию значение.

Минимальный набор для отдельного definition-facts helper:

| Raw key | Точный SDK call и условие |
| --- | --- |
| `Type` | ObjectAsset876: GetString → Enum.Parse(EObjectType, …, ignoreCase=true), без guard/default. Missing/invalid input не подтверждает какой-либо type. |
| `Interactability` | ContainsKey957; при наличии Enum.Parse(ignoreCase=true)959; при отсутствии в обычной model branch явно NONE1069. |
| `Interactability_Editor` | ContainsKey1016 → Enum.Parse(ignoreCase=true)1018; иначе NONE1022. |
| `Rubble` | В обычной branch Interactability.RUBBLE имеет приоритет1074–1097 и присваивает DESTROY1076. Только иначе ContainsKey1098 → Enum.Parse(ignoreCase=true)1100. |
| `Rubble_Editor` | В явной Rubble branch ContainsKey1122 → Enum.Parse(ignoreCase=true)1124; иначе ALIVE1128. Это не raw значение отсутствующего поля. |
| `Is_Clutter` | ParseBool1258, не ключ `Clutter` и не ContainsKey. |

NPC и DECAL обрабатываются **до** обычной branch: NPC878–894 принудительно
получает interactability NPC892; DECAL895–954 создаёт/инстанцирует Decal_Template,
а не проходит обычный Object/Clip prefab path. Поэтому raw Interactability/Rubble
нельзя объявлять применёнными без известного gameplay Type и загрузочной branch.

Дополнительное raw сырьё, если ведущему нужен соответствующий context:
`Has_Clip_Prefab` ParseBool(default=true)1132; `Has_Editor_Prefab` ParseBool1140;
`Decal_X`/`Decal_Y` ParseFloat(default=1)898–899;
`Decal_LOD_Bias` conditional ParseFloat914–916 при начальном1;
`Decal_Alpha` ContainsKey925; `Add_Kill_Triggers` ParseBool1201;
`Holiday_Restriction` ContainsKey1225/Enum.Parse1227/absent NONE1235;
`Exclude_From_Culling_Volumes` ParseBool1171;
visibility `Conditions`/`Condition_` parser1253.
Rubble branch использует `Rubble_*`, а Interactability.RUBBLE —
`Interactability_*`, включая Reset/Health/Effect/Finale. Эти источники не смешиваются.

Enum declarations с implicit int ordinals:

- EObjectType: `0 LARGE, 1 MEDIUM, 2 SMALL, 3 NPC, 4 DECAL`.
- EObjectInteractability: `0 NONE, 1 BINARY_STATE, 2 DROPPER, 3 NOTE, 4 WATER,
  5 FUEL, 6 RUBBLE, 7 NPC, 8 QUEST, 9 DIALOGUE`.
- EObjectRubble: `0 NONE, 1 DESTROY`; EObjectRubbleEditor: `0 ALIVE, 1 DEAD`;
  EObjectInteractabilityEditor: `0 NONE, 1 TOGGLE`.

Здесь Enum.Parse case-insensitive, в отличие от terrain Physics_Material
Enum.TryParse без ignoreCase. Неполный native enum parser обязан сохранять raw
и explicit unsupported, а не угадывать .NET numeric/compound compatibility.

**Is_Clutter bool:** DatDictionaryEx186–195 возвращает ParseBool default=false,
если TryGetValue/TryParseBool неуспешен. DatValueEx134–159 принимает односимвольные
только lowercase `y/t/1→true`, `n/f/0→false`; multi-character string передаётся
в bool.TryParse. Null/empty не разбираются. Bare Flag, quoted empty и missing
поэтому не являются authored true; raw witness сохраняет их раздельно, даже
если SDK fallback для них одинаков. Верхние `Y/T/N/F` не являются успешными
односимвольными значениями по этому коду.

Clutter — отдельный runtime input: LevelObject проверяет asset.IsClutter вместе
с Level.ShouldSkipInstantiatingClutter. Level301–306 вычисляет последний из
!editor, !dedicated server, graphics option, наличия level config и
Enable_Clutter_Option; dedicated build322 имеет false. Одного .dat bool для
решения о существовании runtime instance недостаточно.

## ObjectAsset repair: строгий порядок и частичное изменение

[ObjectAsset.validateModel113–193](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ObjectAsset.cs#L113-L193)
сначала проверяет root localScale115–124 и Block collider diagnostic126–133,
затем сохраняет `asset.transform.Find("Model_0")`135. Gameplay type определяет:
SMALL→Small/layer17, MEDIUM→Medium/layer16, LARGE→Large/layer15. Другой type
даёт diagnostic156–159, а не подстановку одного из этих layers.

Порядок160–170:

1. `fixTagAndLayer(asset, expectedTag, expectedLayer)`162.
2. Если найден Model_0, `fixTagAndLayer(mesh.gameObject, …)`166.
3. AssetValidation.searchGameObjectForErrors169.

Каждый fixTagAndLayer811–824 сначала, только при несовпадении root tag,
запускает recursivelyFixTag с **текущим** root tag813–816; затем независимо,
только при несовпадении root layer, recursivelyFixLayer819–822.
Tag traversal760–781 и layer traversal788–809 изменяют matching node перед
children, идут GetChild(index) по исходному порядку и возвращают false на первом
несовпадающем node. Ошибка всплывает до root и прекращает оставшийся обход.
Уже изменённый prefix не откатывается; вызывающий fix игнорирует bool return.

Следовательно root-tag pass → root-layer pass → Model_0-tag pass →
Model_0-layer pass работают последовательно над изменённым состоянием.
Уже правильный root не вызывает автоматический repair всех descendants.
Alphabetical sorting, полный repaint subtree или независимые решения из raw
snapshot не соответствуют SDK. Если прежний sibling subtree не наблюдён,
невозможно доказать, что repair дошёл до более позднего owner: нужен unknown,
а не предположение об отсутствии раннего abort.

Repair находится **до** Assets.shouldValidateAssets172. Client/server model
callbacks198–229 вызывают validateModel207/222; false validation option не
означает отсутствие repair. Client callback также может удалить client-only
components в dedicated context227. Требуется явно знать выбранный model/context.

## Decal, intact rubble и необходимые named links

LevelObject определяет isDecal через `transform.Find("Decal") != null`688/715
на инстанцированном model root. Это **не** эквивалент `.dat Type==DECAL`:
обычный Medium model тоже может иметь Decal child. Transform.Find по одному
имени ищет direct child, не произвольного descendant; disabled child видим.
Pinned Transform.bindings424–429 передаёт isActiveOnly=false.

[InteractableObjectRubble.updateState424–524](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Interactable/InteractableObjectRubble.cs#L424-L524):

- Root Find("Sections")428. При наличии N=min(childCount,8)432;
  lookup **по имени** `Section_0..Section_(N−1)`437, не child ordinal.
- Тогда root Alive444, Dead450 и Finale456 сохраняются как aggregate links.
  Без Sections создаётся один section=root460–464.
- Для каждого section ищутся его прямые Alive474 и Dead480, затем прочие
  effect/ragdoll links. Missing named section не заменяется соседним child;
  последующий section.Find в SDK не защищён от такого null.
- Last state byte bit index521 → updateRubble(index,isAlive,false,zero)522,
  по возрастанию index. Zero sections означает отсутствие этих update вызовов.

UpdateRubble259–295 задаёт section Alive=`!info.isDead`, section Dead=
`info.isDead && (!allDead || asset.IsRubbleFinaleEffectRefNull())`, aggregate
Alive=`!allDead`, aggregate Dead=`allDead`. Raw activeSelf сохраняется отдельно.
Не всякий node с именем Alive/Dead относится к этому exact SDK path.
Для intact initial context ObjectAsset.getState687–700 ставит last byte255,
кроме editor с Rubble_Editor.DEAD, где0. Это documented context, не raw .dat fact
и не доказательство текущего состояния загруженной/разрушенной карты.

Witness должен сохранить root direct children и child order, Model_0, Decal,
Alive, Dead, Sections и section-local links с identity/name/parent evidence.
Дублирующееся имя или missing path остаётся ambiguous/unresolved. Не выбирать
first candidate по имени или переименовывать nodes для удобства.

## LevelObject removal и hit transform ownership

[LevelObject782–816](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Level/LevelObject.cs#L782-L816)
работает с transform инстанцированного model **root** (присвоение682–683/705–706):

- isDecal && !editor && interactability NONE && rubble NONE784–790 вызывает
  singular root GetComponent<Collider>() и Destroy этого найденного component.
- В editor793–799 используется/создаётся root Rigidbody. В else800–806
  singular root GetComponent<Rigidbody>()802 уничтожается805. Children здесь
  не обходятся: дочерний Rigidbody не становится отсутствующим по этому правилу.
- !editor && type SMALL && interactability NONE && rubble NONE809–815 снова
  вызывает singular root GetComponent<Collider>(). Совпадение двух условий
  не доказывает удаление двух разных colliders.

[Unity2022.3 GetComponent](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/GameObject.GetComponent.html)
не определяет порядок проверки нескольких matching components.
Нужен **полный** root component inventory, включая Collider-derived классы,
не принятые geometry importer. Один accepted Box record не доказывает, что
root имеет всего один Collider. Несколько кандидатов/unknown component kinds
не разрешаются правилом remove-all или выбором первого source PPtr.
[Destroy](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/Object.Destroy.html)
отложен до окончания текущего Update: будущая effective policy должна назвать
settled/post-initialization context, не утверждать немедленный same-frame state.

В pinned Unity Dynamics.bindings61–75 RaycastHit.transform выбирает
attachedRigidbody.transform, иначе collider.transform, иначе null;
Collider getter46 и attachedRigidbody native GetRigidbody323 раздельны.
Rigidbody class54 наследует Component96, не Behaviour: наличие/отсутствие
m_Enabled или isKinematic/useGravity не доказывает отсутствия attachment.
Native GetRigidbody не раскрывает C++ resolver; внешние runtime parents,
несколько кандидатов или неизвестные mutations требуют caller context/pending.
Source collider material остаётся у hit.collider, даже если hit transform иной.

## Bounded source-reader contract — не эффективное решение

Для каждого принятого collider/range сохранить:

1. Collider.m_GameObject→class1 owner и reciprocal membership в полном
   owner GameObject.m_Component. Raw signed pathID нельзя переводить в float.
2. Единственный подтверждённый class4 Transform, его m_GameObject backlink;
   m_Father и ordered m_Children с reciprocal link checks, bounded walk,
   cycle/duplicate/missing/external/malformed outcomes.
3. Для каждого owner→root node — имя, raw layer/tag/activeSelf, identity/class/
   object hash и **все** component PPtrs/classes. Class54 Rigidbody имеет
   собственную identity/hash и подтверждённый owner/backlink.
4. Отсутствие Rigidbody подтверждается только полным разрешённым component
   catalog. Неизвестный component не равен non-Rigidbody. Неизвестный parent
   за prefab root не равен отсутствующему runtime Rigidbody.
5. Root/direct-child/named-link evidence с order/ambiguity и coverage facts;
   enough-to-decide либо explicit unknown для неполного repair prefix.

Class54 подтверждается [Unity class ID reference2022.3](https://docs.unity3d.com/2022.3/Documentation/Manual/ClassIDReference.html).
Managed Component/GameObject/Transform bindings подтверждают owner/parent API;
они не описывают binary layout m_GameObject/m_Component/m_Father/m_Children.
Точные поля/форматы должны проверяться по TypeTree установленного контейнера.
Bounds/count/work проверяются до expansion/clone; source failures не превращаются
в полные negative inventories. Документ не задаёт новое runtime решение.

## Pins, raw hashes и лицензирование

SHA-256 рассчитаны по raw HTTPS bytes в памяти, с проверкой Git blob SHA-1
закреплённого GitHub contents API/tree. BOM/blank lines не нормализовались.
SDK/originals не изменялись, временные source copies не создавались.

SDK sources: paths относительно `Assets/Runtime/Assembly-CSharp/Unturned/`,
кроме явно указанных UnturnedDat и license files:

| Source / physical anchors | SHA-256 |
| --- | --- |
| [Bundles/ObjectAsset.cs:113–229,667–703,760–824,870–1258](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ObjectAsset.cs#L870-L1258) | `a0855db09c8a2781b943ed83f9c7660bc59659ae232d4fbfd74f2f9ca1e4edcc` |
| [Level/LevelObject.cs:678–719,782–816](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Level/LevelObject.cs#L678-L816) | `16e24a9b7de54e72295715b281623d1e49d85d59969cfe0593a82a88234c680b` |
| [Interactable/InteractableObjectRubble.cs:259–295,424–524](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Interactable/InteractableObjectRubble.cs#L424-L524) | `87b6f6258bce28439d5102dd79f0e45b5532a0ee66bd437e36fcdb533fa61375` |
| [Level/Level.cs:301–306,322](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Level/Level.cs#L301-L322) | `d4976d570fa62cf88ec92c5b4d4c5f14fa78b5f3b4f84043ffbe18a2041234cc` |
| [Bundles/EObjectType.cs](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/EObjectType.cs) | `b198e6377cce40665d635e743bab369ebf44fb1a30c6fd512673a672850e81bf` |
| [Bundles/EObjectInteractability.cs](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/EObjectInteractability.cs) | `25c275fc3a46ba72256aee993c998cfe7a0fae734e161521f183db829136cc1c` |
| [Bundles/EObjectRubble.cs](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/EObjectRubble.cs) | `82e39db2ed594c3560b9148418c832bcf16569b0dcc7d2071da0039acc06a832` |
| [Bundles/EObjectRubbleEditor.cs](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/EObjectRubbleEditor.cs) | `9d1e65cac2e72a007e8ae579ea76cd0a1052bcafb5be32d3bd591908b238cecb` |
| [Bundles/EObjectInteractabilityEditor.cs](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/EObjectInteractabilityEditor.cs) | `73d9c0508866b72e61c582c9bb67a27952beac24c04d46f59c88f9a857c8c50f` |
| [Assets/Runtime/UnturnedDat/DatDictionaryEx.cs:186–195](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/UnturnedDat/DatDictionaryEx.cs#L186-L195) | `b53c3d0aae985bdd0c9a6b42bb5106e5f9c84f5285d2484e11fe1f38f0bb74f0` |
| [Assets/Runtime/UnturnedDat/DatValueEx.cs:134–159](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/UnturnedDat/DatValueEx.cs#L134-L159) | `b46414819a0ee011b348af9b915587635f2503d40d4f8df66b1bcf86f44b6e1c` |

UnityCsReference paths на указанном commit:

| Source / physical anchors | SHA-256 |
| --- | --- |
| [README.md](https://github.com/Unity-Technologies/UnityCsReference/blob/277e5afe7e4ed8f738b11913291a943b62b781d7/README.md) — прямо обозначает2022.3.62f3 | `1e85c80b8c76ee81d0e53500ce7e408335bb141246b3a915d448537fcaafc94c` |
| [Modules/Physics/ScriptBindings/Dynamics.bindings.cs:61–75,96–106,320–342](https://github.com/Unity-Technologies/UnityCsReference/blob/277e5afe7e4ed8f738b11913291a943b62b781d7/Modules/Physics/ScriptBindings/Dynamics.bindings.cs#L61-L106) | `3aec46a4e4e8f69f3001b74e6c37432d33c08ff7156f48e4382f7f83ebc0e6ba` |
| [Runtime/Export/Scripting/Component.bindings.cs:20–30](https://github.com/Unity-Technologies/UnityCsReference/blob/277e5afe7e4ed8f738b11913291a943b62b781d7/Runtime/Export/Scripting/Component.bindings.cs#L20-L30) | `f8d15b75e8ac8cfec5fe6125d5d905ad4d72fd9a6675800e804f83e01b8fb611` |
| [Runtime/Export/Scripting/GameObject.bindings.cs:30–43](https://github.com/Unity-Technologies/UnityCsReference/blob/277e5afe7e4ed8f738b11913291a943b62b781d7/Runtime/Export/Scripting/GameObject.bindings.cs#L30-L43) | `8db7687e53c6f87bbd37ea163ea23445416a2e65fae3a095ad30196c1d93d08e` |
| [Runtime/Transform/ScriptBindings/Transform.bindings.cs:81–98,397–400,424–429,498](https://github.com/Unity-Technologies/UnityCsReference/blob/277e5afe7e4ed8f738b11913291a943b62b781d7/Runtime/Transform/ScriptBindings/Transform.bindings.cs#L424-L429) | `bc6f562b36432bffeb383e70ce75ccda4dedadff462143c89a4d5104712dee1e` |

U3 SDK использует собственную [LICENSE.txt](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/LICENSE.txt),
не MIT: Mod распространяется бесплатно/некоммерчески на предусмотренных desktop
платформах; сохраняются copyright, полный license и THIRDPARTYNOTICES. Полный текст
имеет приоритет; существующие project notices не меняются. Hash license:
`122f386daa860e8f662c2aab3e692d3eab5d75dadfad313824b151c9478d0eb8`;
[THIRDPARTYNOTICES.txt](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/THIRDPARTYNOTICES.txt)
hash `fe0c0131ebc7a5d1bb553222642054f5e973d03c948781020351e66791b8adcb`.
UnityCsReference [LICENSE.md](https://github.com/Unity-Technologies/UnityCsReference/blob/277e5afe7e4ed8f738b11913291a943b62b781d7/LICENSE.md)
указывает Unity Reference-Only License; hash этого pointer file
`075413c1101c31d802ddd3386a16a4826c0232254da70f12db6154b242248bd1`.
Аудит не добавляет Unity/CLR runtime или копии original source/assets в проект.

## Граница проверки

SDK source facts подтверждены; C007 witness implementation и original Tutorial
receipt проверяются отдельно. Никаких Rust builds/tests, Unity/game execution,
изменений SDK/originals, CI или commit в рамках этой заметки не выполнялось.
Не заявляется полнота других интерактивных subclasses, native physics attachment
или runtime conditions. Full raw evidence/missing states остаются входом ведущего.
