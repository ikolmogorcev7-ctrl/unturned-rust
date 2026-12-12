# CONTENT-014 — границы hand, override, visual priority и vest fallback

Task: CONTENT-014. Только source-conditional evidence; Unity execution и runtime
appearance не проверялись. Рабочий HEAD при чтении:
`cf3ce660121107ba3b3d8a778cb99e99d98b4cdc9e920f9ddbcf5c3b6a92b04a`.
SDK pin: `c8f74c43e229e0510f246b17c0650c050ae0d203`.

Это дельта к [C008 SDK](../CONTENT-008-SDK.md) и
[C013 authored inputs](../CONTENT-013.md): известный Awake replacement остаётся
предпосылкой, а ниже уточняются последующие conditional selection, dirty-state и
restore dependencies. Поддерживаемый в C014 сценарий — bare body после успешного
Awake, explicit caller inputs и одного полного apply; экипированная одежда и
исполнение остальных веток не становятся поддержанными по этой записке.

## Проверенный поднабор источников

Ниже пять из начальных семи cached files и отдельно разрешённый восьмой;
размер каждого проверен до чтения,
SHA256 и Git blob SHA1 пересчитаны последовательно чанками до65536B. Сумма
прочитанного поднабора113520B; полный разрешённый набор восьми239779B подтверждён
inventory ведущего. Все шесть blob IDs совпали с readonly `git ls-tree` exact
SDK pin при `GIT_NO_LAZY_FETCH=1`. Для последующего независимого review caller
note дополнительно проверены size/SHA256/Git blob SHA1 и адресно прочитаны
разрешённые Player.cs/PlayerClothing.cs; их полные pins — в [inventory](inventory.json).
Итоговый прочитанный набор8/239779B; за пределы восьми источников чтение не выходило.

| Source path в pinned SDK | Bytes | Git blob SHA1 | SHA256 |
| --- | ---: | --- | --- |
| `Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs` | 43350 | `5ceae647b70a7151a0455972decd9dcf30ea398e` | `d0916fbff6fcc5f2737de18034f0cb83ee8ef8e90714c76ce54705654354755b` |
| `Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ItemClothingAsset.cs` | 10398 | `2fe3d1b8f8397aced6a414e2b76e06efd753c616` | `4ca6033482b11b484cff377cc934f6f234d463afc366c7f00e8bfa21fa1805b2` |
| `Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ItemShirtAsset.cs` | 6579 | `c4e4ca4441441ddb773fcb33d06b47a8cd46d322` | `ea4cbf4ae8b0706e76a1e5bc7ceebdcf837361397bea04a2d54d5bd7d5c3e345` |
| `Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ItemPantsAsset.cs` | 2668 | `a194abc7909885f09e9761019c649720d0e844db` | `7ed3f4c5910f2066f9601343cfe7e1af93dd68494b8d62ab6b643de37fc46a45` |
| `Assets/Resources/Characters/Player_Client.prefab` | 49107 | `034ac34951b89bd25ade63f05f142fed1bdc528b` | `b98e4df57e8fceb78bd6abb61c8abbffccf72c60a38d3a96d5dd463b0882f8f3` |
| `Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ItemVestAsset.cs` | 1418 | `ce5d1eec1d0a6145b37f05c497b090b1cf223dc4` | `d0bb2bc4aca9e1851c11f2dcb4c167cb4044ce9104017ab7b7683d066b18ab9c` |

Здесь SDK sources под U3 SDK License Agreement, не MIT. Сохраняются
[уведомления проекта](../../../PROVENANCE.md) и
[pinned LICENSE](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/LICENSE.txt).
В Git записана метаинформация и изложение поведения, исходники/ассеты не копируются.

## Conditional branches и границы прежнего состояния

| Сценарий | Точные условия / изменения | Что нужно следующему resolver |
| --- | --- | --- |
| Hand изменился | Setter сравнивает старый и новый `_isLeftHanded`; только различие вызывает `markAllDirty(true)`. Это отмечает все11 dirty flags, а не только shirt. [HumanClothes118–130,774–786](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs#L118-L130). | Старое hand и полный dirty-state; setter false на свежем false сам флаги не выставляет. После Awake они уже true, независимо от этой no-op assignment. |
| `_FlipShirt` при visible shirt | Только `shirtDirty && shirtReal!=null && shirtReal.shouldBeVisible(isRagdoll)` пишет shirt textures и float, равный1 при `hand && ignoreHand`, иначе0. [HumanClothes999–1029](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs#L999-L1029). | `ignoreHand` определяется presence `Ignore_Hand`, не Bool value: [ItemShirt206](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ItemShirtAsset.cs#L206). В bare/remove ветке только три null SetTexture; `_FlipShirt` не сбрасывается. Его старое значение/неизвестный shader default нельзя заменить предполагаемым0. |
| Shirt mesh override | При visible shirt выбирается 1p/3p array по `isMine`; **nonnull array**, включая пустую, переключает candidate usingHumanMeshes=false и сразу передаётся `setCharacterMeshes`. [HumanClothes1011–1016](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs#L1011-L1016). | Remote Third требует 3p array identity/order и presence отдельно от length. `setCharacterMeshes` на null/empty выставляет sharedMesh=null; иначе назначает по renderer array order и повторяет последний mesh для оставшихся renderers: [1575–1607](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs#L1575-L1607). Это runtime SDK helper, а не разрешение расширить C013 one-slot profile. |
| Shirt material override | `characterMaterialOverride!=null` сразу назначается всем nonnull character renderers; candidate usingHumanMaterials=false. [HumanClothes1018–1022,1612–1620](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs#L1018-L1022). | Body properties выше продолжают писаться в сохранённый `materialClothing`; они не доказывают свойства override Material. Нужны отдельная material identity и generation/invalidation. |
| Override → human restore | Каждый shirtDirty pass начинает candidates true. Только false→true `usingHumanMeshes` вызывает `setCharacterMeshes(humanMeshes)`; только false→true `usingHumanMaterials` возвращает `materialClothing`. [HumanClothes1001–1002,1031–1047](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs#L1031-L1047). | Нужны прежние usingHuman flags и сохранённые при Awake human meshes. Fresh bare true→true не делает restore/sharedMesh assignment. Нельзя объявить restore unconditional или считать, что он заново копирует authored Material21. |
| Actual/visual priority | Сначала disallowed actual pro assets обнуляются при `!canWearPro`; vest проходит через setter. Затем `ignoreCosmeticPriority=(Provider.isServer&&!Dedicated)||!Provider.isPvP`; visual item выбирается лишь при его наличии, `isVisual` и `(ignorePriority||actual==null||!actual.TakesPriorityOverCosmetic)`. [HumanClothes926–975](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs#L926-L975). | Для controlled client PvP значение ignore=false, а isVisual=false всегда исключает visual selection. `canWearPro=false` не означает, что вся visual branch выключена: за это отвечает отдельный `isVisual`. |
| Base priority declaration | `TakesPriorityOverCosmetic` выбирает explicit override при успешном `TryParseBool("Priority_Over_Cosmetic",out...)`, иначе вызывает virtual method; base virtual возвращаетfalse. [ItemClothing111–124,246,299–301](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ItemClothingAsset.cs#L111-L124). | Это base behavior, не универсальный default всех subclasses. Shirt/Pants напрямую наследуют `ItemBagAsset` (ItemShirt20, ItemPants9); intermediate declaration и runtime asset population не проверялись. Bare profile с actual/visual=null от этого чтения не зависит. |
| Ragdoll visibility | Base `shouldBeVisible` есть `!isRagdoll || visibleOnRagdoll`; populated `Visible_On_Ragdoll` defaults true. [ItemClothing59–62,221](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ItemClothingAsset.cs#L59-L62). | При isRagdoll=false этот base gate true. Отсутствие shirt/pants всё равно выбирает null-texture branch; поле visibility не создаёт asset. |
| Vest fallback | Только после actual/visual выбора, если shirtReal==null, vestReal!=null и hasFallbackShirt, вызывается `fallbackShirt.Get<ItemShirtAsset>()`. Missing target остаётсяnull, validation может сообщить ошибку. [HumanClothes977–984](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs#L977-L984). | Fallback не является unconditional shirt0/default. Actual vest setter и visual vest setter дополнительно помечают shirtDirty только при изменении boolean hasFallbackShirt; смена одного nonnull fallback на другой при true→true сама этот флаг не выставляет: [514–520](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs#L514-L520), [346–374](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs#L346-L374). |

## Asset population: точные дополнительные input names

Это declarations/requested bundle keys, не найденные installed identities.

- [ItemShirt57–156](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ItemShirtAsset.cs#L57-L156): dedicated явно обнуляет override arrays/material. Non-dedicated читает Bool `Has_1P_Character_Mesh_Override` defaultfalse и UInt16 `Character_Mesh_3P_Override_LODs`; для Third запрашивает `Character_Mesh_3P_Override_{index}`, затем legacy `Character_Mesh_Override_{index}` при null GameObject. Нужен MeshFilter.sharedMesh каждого найденного объекта; array entry может остатьсяnull при неудаче. Материал запрашивается как `Character_Material_Override` лишь при Bool `Has_Character_Material_Override` defaultfalse; missing Material не становится готовым override.
- [ItemShirt154–206](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ItemShirtAsset.cs#L154-L206): shirt texture requests выполняются только non-dedicated и при `characterMaterialOverride==null`: required `Shirt`, optional `Emission`/`Metallic`. `Ignore_Hand` — presence flag. Не выводить доступность texture из имени или nullable поля.
- [ItemPants20–77](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ItemPantsAsset.cs#L20-L77): non-dedicated requests required `Pants`, optional `Emission`/`Metallic`. Body apply использует эти три references; отдельного `_FlipPants` write в рассматриваемом pants block нет.

Восьмой source `ItemVestAsset.cs` отдельно разрешён ведущим после size/pin check;
собственный cache `content014-sdk/ItemVestAsset.cs` независимо проверен до чтения.
[ItemVest18–19,25–39](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ItemVestAsset.cs#L18-L39)
подтверждает `internal bool hasFallbackShirt` и `internal CachingAssetRef
fallbackShirt`. Non-dedicated PopulateAsset запрашивает required GameObject
`Vest` на27; читает `ParseBool("Has_Fallback_Shirt")` на35 и только при true
назначает `ParseAssetRef("Fallback_Shirt")` на38. Это **DeclarationObserved**;
поведение missing/malformed ParseBool/ParseAssetRef, полная реализация
CachingAssetRef/Get, Assets registry и resolved target identity остаются
**ResolutionPending**: declarations не доказывают target availability. Bare
vest=null от этих веток не зависит.
`ItemBagAsset` не запрашивается: его virtual override behavior нужен лишь для
будущего equipped profile, а bare branch уже исключает selection этих assets.

## Bare prerequisites и честная граница полного apply

1. Successful Awake должен найти Skeleton/Spine/Skull и direct Model_0/Model_1;
   renderer array строится **Model_0, затем Model_1**, а humanMeshes сохраняются
   в том же порядке до замены sharedMaterial. `usingHumanMeshes` и
   `usingHumanMaterials` source-initialized true; Awake заканчивается
   `markAllDirty(true)`. [HumanClothes757–786,1623–1684](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs#L1623-L1684).
   В YAML Third children идут Model_0, Skeleton, Model_1, поэтому child ordinal
   не равен renderer array ordinal. Third inactive в authoring не подтверждает
   фактический lifecycle: [prefab1194–1229](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Resources/Characters/Player_Client.prefab#L1194-L1229).
2. HumanClothes на Third ссылается на тот же GO; YAML `isMine/isView/canWearPro/
   isRagdoll=0` лишь authoring facts, а controlled context задаёт caller.
   [prefab1290–1309](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Resources/Characters/Player_Client.prefab#L1290-L1309).
   Fresh instance, успешные shader/material creation, сохранённые human meshes,
   отсутствие промежуточного apply/override/Destroy — явные предпосылки, не
   доказанный порядок callbacks Unity. `_SkinColor` задаётся explicit setter,
   face255→0 делает faceDirty; hand false→false сам ничего не меняет. Setter
   isVisual true→false помечает всё dirty. [HumanClothes86–130,684–740](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs#L684-L740).
3. Full remote apply не ограничивается body block. При !isMine newHair/newBeard
   начинают true. Без gear они остаютсяtrue; hasHair/hasBeard начинают false,
   поэтому запрашиваются `Items/Hairs/{hair}/Hair.prefab` и
   `Items/Beards/{beard}/Beard.prefab`, возможны instantiate/material assignments.
   Материалы hair/beard получают `color`/`BeardColor`. Эти auxiliary lookups,
   input values и результаты относятся к **NonBodyAuxiliaryPending**; успешность
   всех side effects полного apply здесь не утверждается.
   [HumanClothes1066–1069,1428–1515](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs#L1428-L1515).
   Awake также условно запрашивает cached shader `Standard (Specular setup)`
   для этих материалов и `Standard/Clothes` для body; имена не доказывают
   installed Shader identities. После normal завершения apply все dirty flags
   сбрасываются на1515; при исключении до конца этот reset не доказан.
4. Необходимые body requests в bare profile остаются face0 `Texture.png` и
   `Emission.png`. Для продолжения body block требуется usable
   `Assets.coreMasterBundle` и normal return обоих LoadAsset; Texture2D null
   result допустим. На993–996 сначала происходят оба lookup, затем оба
   face SetTexture: если второй lookup бросит исключение, skin write на988 уже
   был, но face/shirt/pants writes ещё не достигнуты. Успешный Awake сам по себе
   не удостоверяет эту предпосылку.
   [HumanClothes986–996](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs#L986-L996).
   Shirt/pants SetTexture(null) не читает clothes assets и не
   доказывает white/black texels. `_FlipShirt` bare write отсутствует. Shader
   `StandardClothes.shader` blob `f073e09689dd8e186ad9ff2fe65ae0fdaf762735`
   не читался/не получался; defaults, sampler/color-space, compiled variant,
   native draw и runtime appearance остаются за границей C014.

## Проверки и следующий ограниченный контракт

Выполнены readonly size checks, streaming SHA256 + Git blob SHA1 и exact
`git ls-tree` сравнение шести перечисленных путей; source reads привязаны к
raw LF line numbers. Независимый повтор дал5/5 совпадений size/SHA256/Git blob
SHA1 с initial inventory, снова112102 unique source bytes; позднее разрешённые
1418B ItemVest проверены отдельно теми же hash и pinned-tree checks. Три локальные Markdown
ссылки существуют; whitespace check этого файла не выявил ошибок. Никаких
shader reads, fetch/lazy-fetch, Steam writes,
Unity/Cargo/GPU/decode/tests не выполнялось. Это source reasoning, не executed
boundary scenarios. Whitelist/diff/links/output limits проверяет также ведущий
для общего docs-only результата.

Следующий bare body resolver должен получать explicit controlled context,
hand/skin/face, свежесть material instance, all-dirty provenance и source graph /
renderer / humanMesh generations из live admitted pair; сохранять requested
face keys отдельно от unresolved immutable resource identities. Обязателен
явный статус source-null SetTexture и отсутствующего `_FlipShirt` write. Для
equipped extension дополнительно нужны selected actual/visual asset identities,
priority/visibility/ignoreHand, override arrays/material и прежние usingHuman
flags, а для vest — доказанная fallback declaration и resolved target generation.
Эти дополнительные ветки не объявляются готовыми по name/hash/JSON и не
очищают C013 `RuntimeHumanClothesOverridePending`.
