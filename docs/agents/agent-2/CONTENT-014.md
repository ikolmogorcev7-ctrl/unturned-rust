# CONTENT-014 — исходные входы HumanClothes для bare Third body

Task: CONTENT-014

Owner: Agent2. Branch: `codex/agent-2-content`.
Exact assigned base: `cf3ce660121107ba3b3d8a778cb99e99d98b4cdc9e920f9ddbcf5c3b6a92b04a`.
Начало: чистая ветка, previous head `88bb411573fd28aaf866448b391990bde474fd6a0334cf97bd96dad270db49a3`;
`git merge --ff-only` к supplied exact base выполнен успешно. Ничего сохранять из dirty worktree не потребовалось.
Без fetch/lazy-fetch/prune/gc/reset/rebase/force, изменения shared SDK или чужих worktrees.
Назначение: [CONTENT-014](../../assignments/CONTENT-014.md).

Результат — source-only witness выбранной последовательности **post-Awake → explicit inputs → один полный apply**.
Он объясняет выбор body-входов и операции материала по pinned C#, не наблюдает Unity и не заявляет effective runtime appearance.
C013/PR27 принят через INT013; его Task/PR и frozen evidence не переиспользуются.

## Что добавлено к принятым аудитам

| Прежнее покрытие | Новый вопрос CONTENT-014 | Новое доказательство | Оставшаяся граница |
| --- | --- | --- | --- |
| [C013](CONTENT-013.md): authored renderer/submesh → Material21 → Texture2D objects до HumanClothes | Какие входы изменяют новый body material после Awake? | [Setters и recipe](content014/setters-recipe.md): all-dirty initialization, setters, ordered nine writes | C013 Material21 и три authored texture identities не удостоверяют runtime materialClothing или face lookup results |
| [Rig-init](../../reports/2026-12-11-rig-init-source.md): init, mesh retention, pose/frame prerequisites | Кто задаёт Third hand/visual IDs и кто вызывает apply? | [Caller chain](content014/callers.md): InitializePlayer, actual apply sites, First/Inspect separation | Порядок методов C# не доказывает глобальный Unity lifecycle; owner/network/economy inputs внешние |
| C013 Awake material replacement — известная стартовая предпосылка | Выполняется ли restore mesh/material в fresh bare apply? | HumanClothes1031–1047: independent usingHuman flags true→true, restore calls отсутствуют | Retained entry sharedMesh и runtime material generation ещё требуют immutable instance joins |
| Прежние source audits не задавали skin/face/hand control | Что именно записано, что не записано, когда сброшен dirty? | [witness.json](content014/witness.json): AuthoredControl inputs, 9 ordered writes, NotWritten flip, 11 dirty groups | Requested keys ≠ installed identity; AssignNull ≠ shader default texels; normal completion условно |
| Старые audits не проверяли одежду как будущую dependency | Какие hand/priority/vest/override условия потребуются позже? | [Boundary table](content014/boundaries.md), exact optional eighth declaration | Только bare profile поддержан; ItemBagAsset/Assets/economy resolution и shader surface остаются за пределами slice |

## Источники и пределы

SDK pin: `c8f74c43e229e0510f246b17c0650c050ae0d203`.
[inventory.json](content014/inventory.json) хранит exact path, size, SHA256 и Git blob SHA1 каждого файла.
Начальные семь: **238361B**; необходимый восьмой ItemVestAsset: **1418B**; всего **8 files / 239779B**.
Размеры всех initial files проверены до content read; eighth size проверен отдельно до cat-file blob.
Все digest вычисляются последовательно с chunk ≤65536B и Git header `blob <size>\0`.
Cached raw bytes сверены с exact readonly pinned tree, а не только с именами файлов.

Семь исходников остаются в own `D:\UnturnedRust\agents\agent-2\cache\content-008-sdk\`.
Восьмой exact blob `ce5d1eec1d0a6145b37f05c497b090b1cf223dc4` уже был локально доступен;
readonly `cat-file` с `GIT_NO_LAZY_FETCH=1` сохранил его только в own `cache/content014-sdk/ItemVestAsset.cs`.
Никаких SDK/network fetch, установки Unity или чтения Steam assets не потребовалось.
ItemVest SHA256: `d0bb2bc4aca9e1851c11f2dcb4c167cb4044ce9104017ab7b7683d066b18ab9c`.

Source caps: max8 exact files, 1MiB/file, 4MiB aggregate; один source text для anchors за раз.
Tracked C014 outputs ≤1MiB; каждый JSON ≤512KiB; names/anchors/strings ≤128KiB aggregate.
Полные SDK sources, meshes, texture pixels, numeric assets, PCM и private reader copies в Git не добавляются.

## Единственный поддерживаемый controlled profile

`AuthoredControl`: remote non-dedicated Third `isMine=false`, `isRagdoll=false`,
`Provider.isServer=false`, `Provider.isPvP=true`, `isVisual=false`, `canWearPro=false`.
Все семь actual и visual references подтверждённо отсутствуют; no overrides и no fallback-shirt asset.
`hand=false`, `skin=Color(0.2f,0.3f,0.4f,1.0f)`, `face=0` — выбранные значения, не original defaults.
Значения skin сохранены и как authored f32 bit patterns; никакого gamma/linear преобразования не выполняется.

Предпосылки: успешный Awake, выбранные non-null Model_0/Model_1 renderers, сохранённый входной sharedMesh,
нет intervening apply/setters/external mesh/material/context changes. Имена renderer slots заданы Awake;
prefab child order не используется вместо них. Fresh usingHumanMeshes/usingHumanMaterials=true взяты из source initialization.

Для полного девятиоперационного body plan нужен usable `Assets.coreMasterBundle` и нормальный возврат **обоих**
`LoadAsset<Texture2D>` face lookups993–994; возвращённый null допустим как результат lookup, но здесь он не предполагается.
Если второй lookup бросит исключение, skin write988 уже мог произойти, а face writes995–996 ещё нет.
Это дополнительная source prerequisite, а не заявление об успешной загрузке.
Полный remote apply затем выполняет nonbody gear/hair/beard действия; их нормальное завершение требуется для tail reset1515.
Ни эти внешние операции, ни их identities не объявлены выполненными.

Source initialization, setters и полный recipe с точными pinned links находятся в
[setters-recipe](content014/setters-recipe.md); machine-readable ordered body portion — в [witness](content014/witness.json).
Caller-selected owner values и deserialize/Assets/economy результаты остаются внешними inputs;
контрольный порядок setters не выдаётся за неизменный порядок реальной игровой сессии.

## Проверяемый body recipe

1. После successful Awake retained humanMeshes уже взяты из entry sharedMesh, новый materialClothing назначен body renderers,
   все 11 dirty flags true. Static cached clothingShader может уже существовать: fresh instance не гарантирует новый Shader.Find.
2. Задать controlled context и explicit null actual references, подтвердить private visual refs absent;
   `isVisual=false` меняет source true и снова выставляет all dirty. Hand false→false не добавляет dirty;
   skin setter выставляет skinColorDirty без equality guard, face255→0 выставляет faceDirty.
3. Один full apply: dedicated return исключён; null pro-assets не фильтруются; ignoreCosmeticPriority=false;
   все `*Real=null`, vest fallback не входит.
4. `_SkinColor` ← authored Color; запросить `Items/Faces/0/Texture.png`, `Items/Faces/0/Emission.png`;
   присвоить результаты `_FaceAlbedoTexture`, `_FaceEmissionTexture`.
5. `_ShirtAlbedoTexture`, `_ShirtEmissionTexture`, `_ShirtMetallicTexture` ← null.
   `_FlipShirt` **NotWritten**. Fresh usingHuman flags true→true: нет mesh/material restore calls, Awake binding сохранён.
6. `_PantsAlbedoTexture`, `_PantsEmissionTexture`, `_PantsMetallicTexture` ← null.
7. Продолжить remote nonbody section. Hair/beard color writes, prefab lookup и возможное instantiate не являются body material writes.
   Только нормальное достижение tail `markAllDirty(false)` сбрасывает все 11 flags; это не finally.

Итого: 1 Color +8 Texture assignments, из них 6 explicit null. Всего проверены **10 property key declarations**,
включая `_FlipShirt`, который не записывается в этом bare profile. Невыполненная запись не означает numerical zero/default.
Null assignment не доказывает white/black/default texel. Два face keys — requested resource paths, не installed object identities.
Подробные hand/override→restore/actual-visual/vest причины будущих inputs: [boundaries](content014/boundaries.md).

## Следующий небольшой resolver: предложение ведущему

Следующий root-owned slice может построить immutable **план source body operations** для этого единственного controlled profile.
Минимальные входы:

- Explicit context/hand/skin/face/null-ref assumptions с provenance и проверенными previous dirty/usingHuman states;
  отдельные Pending/Unsupported для несоответствия профилю или неизвестного intervening mutation.
- Immutable instance/renderer/entry sharedMesh identities, source/container/object hashes и generation joins к принятому
  C012 geometry и C013 authored appearance. Имена Model_0/Model_1 и digest отдельного JSON не создают эти связи.
- Отдельный source-verified Awake initialization witness и runtime clothingShader selection/cache generation.
  Authored Material21 не подставляется вместо runtime new Material identity.
- Два exact face requested keys и bounded lookup result `Resolved(identity) / Null / Unresolved` с closure provenance;
  отсутствие lookup success нельзя подменять authored C013 texture slot или null.
- Ordered `AssignColor`, `AssignLookupResult`, `AssignNull`, `NotWritten` и previous-state dependence;
  отдельный outcome normal full-apply completion, nonbody Pending и conditional dirty reset.

Existing public `bundle::character::appearance::{audit_original_character_appearance,write_original_character_appearance}`
и immutable `SourceCharacterAppearance` дают authored associations; они не предоставляют скрытого готового root/runtime resolver.
Текущий snapshot может быть dependency, но proof token/accepted payload нельзя mint из JSON/name/hash.
Root prerequisites: явный same-source/generation input contract, bounded master-bundle resource-key resolver,
подтверждение initialization instance joins. DTO/cache/native/frame changes остаются ведущему отдельным назначением.
Новые dependencies и Cargo/lock/CI изменения: **0**.

Shader-default/surface blocker остаётся отдельным будущим этапом:
`Assets/Game/Sources/Shaders/Standard/StandardClothes.shader`, pinned blob
`f073e09689dd8e186ad9ff2fe65ae0fdaf762735`, отсутствовал локально при планировании и **не получался для C014**.
`Shader.Find("Standard/Clothes")` удостоверяет source request/selection, не installed compiled variant.
Sampler/color-space, pixels, shader defaults, lighting и golden остаются недоказанными.
C013 `SavedPrefixOnly`, unexposed DoubleSidedGI и `TextureObjectIdentityOnly` сохраняются;
rig-init frame/pose/bind/procedural blockers этим witness не закрыты.

## Проверки и публикация

Локальные source/docs проверки PASS на tested head `ef2c086993ecca8a0912580f5e4e96b63522d229f4937ccec07dbedc54cc0bed`:
8files/239779B, streaming SHA256 + Git blob/tree,17 anchors,10 keys,9 ordered writes,9 negative cases;
257 policy cases, assigned-base→HEAD ownership и whitespace PASS. Два stdout receipt по4097B совпали:
SHA256 `a49a30ba6b2dae3ac1f56be06940cbe9072c232357bef93ba662430bb939eb27`.
Точный размер receipt указан также в [metadata receipt](content014/receipt.json); он относится к tested head до добавления handoff notes.
80 pinned SDK source-link extents,27 reference definitions/28 uses и18 relative links проверены.
Единственная ссылка вне восьми файлов — SDK LICENSE.txt: NotVerified, не читалась/не получалась.
Conservative full output/string bytes125756 на tested head; final head повторно проверяется после notes.

Exact повторяемые команды из assigned checkout (Node24.22.3, PowerShell; отчёты только own D):

```powershell
.\tools\dev.ps1 -Agent 2 -EnvironmentProbe
$content014Node='C:\Users\User\.cache\codex-runtimes\codex-primary-runtime\dependencies\node\bin\node.exe'
$content014Outputs='D:\UnturnedRust\agents\agent-2\outputs'
& $content014Node .\docs\agents\agent-2\content014\verify-source.cjs > "$content014Outputs\content014-tested-v1.json"
& $content014Node .\docs\agents\agent-2\content014\verify-source.cjs > "$content014Outputs\content014-tested-v2.json"
Get-FileHash "$content014Outputs\content014-tested-v1.json","$content014Outputs\content014-tested-v2.json"
& .\tools\tests\check-ownership.Tests.ps1
& .\tools\check-ownership.ps1 -BaseRef cf3ce660121107ba3b3d8a778cb99e99d98b4cdc9e920f9ddbcf5c3b6a92b04a -HeadRef HEAD -HeadBranch codex/agent-2-content -PullRequestBody 'Task: CONTENT-014'
git diff --check cf3ce660121107ba3b3d8a778cb99e99d98b4cdc9e920f9ddbcf5c3b6a92b04a HEAD
```

Фактические shell runs проверяли exit status каждого шага и равенство обоих hash; prefix tested сохранён,
после handoff notes новый prefix final. Helper ничего не пишет, lookup/Unity не выполняет.
EnvironmentProbe PASS; local Cargo/workspace/release/GPU/Unity/original decoder **NOT RUN**: source-only/docs-only.
CI фиксируется по реальному run: текущая workflow не обещает docs-only skip. Старые C008..C013 тесты не свежий proof.
Final documentation head/NEW draft PR — в PR body и own outputs/content014-handoff.json;
[STATUS](STATUS.md) и receipt содержат exact tested head, без невозможной self-hash ссылки на собственный commit.
