# CONTENT-014 — HumanClothes body-input witness

ЗАВЕРШЕНО И ПРИНЯТО через INT014 source dc38f612/tree d8c55d92, CI48954490259 SUCCESS4/4. Это историческое назначение; не выполнять повторно. Следующие задания CONTENT-015/GPU-016 имеют отдельные scopes/contracts.

Task: CONTENT-014
Owner: Agent2
Assigned foundation base: `полный SHA опубликованного assignment/policy commit из сообщения ведущего (потомок INT013 source761f8ecd)`
Status: новое назначение после принятого INT013; exact base заполняет ведущий при выдаче.

Не начинать от самостоятельно выбранного SHA. CONTENT013/PR27 завершён; его Task ID, PR и frozen evidence не переиспользовать. Новый отдельный draft PR в `codex/native-foundation`, отдельная строка `Task: CONTENT-014`. Самостоятельное слияние или публикация runtime не разрешены.

## Рабочее место и начало

Worktree `D:\UnturnedRust\worktrees\agent-2-content\unturned-rust`, branch `codex/agent-2-content`. Прочитать актуальные AGENTS/TASKS/DEPENDENCIES/ARCHITECTURE, это назначение и свою STATUS; сохранить exact base/head/branch/clean-state. Продолжать только после clean ff-only синхронизации к **supplied exact commit**, содержащему accepted INT013 и это назначение/policy. Никаких fetch, lazy-fetch, prune/gc/reset/rebase/force/self-merge и изменений чужих worktrees. Если supplied commit отсутствует локально — сообщить ведущему точный missing object, не подкачивать его самостоятельно.

EnvironmentProbe и при необходимости проверки выполнять через `tools/dev.ps1 -Agent 2`. Все изменяемые cache/temp/output только `D:\UnturnedRust\agents\agent-2\...`. Steam и `D:\UnturnedRust\session\work\u3-sdk` только для чтения; SDK Git-команды с `GIT_NO_LAZY_FETCH=1`. Не получать отсутствующие blobs в shared SDK. Новые dependencies, Cargo/lock/CI изменения: **0**.

## Почему нужен именно этот результат

C013 сохранил authored renderer/submesh → Material21 → Texture2D-object associations через callable `bundle::character::appearance::{audit_original_character_appearance,write_original_character_appearance}` и immutable `SourceCharacterAppearance`. Результат имеет явную границу `AuthoredPrefabDefaultBeforeHumanClothes / RuntimeHumanClothesOverridePending`.

Pinned `HumanClothes.Awake` создаёт runtime `new Material(Shader.Find("Standard/Clothes"))`; `setCharacterMaterial` заменяет sharedMaterial body renderers. Далее `apply` зависит от setters, dirty-state, actual/visual clothing/context, hand, face, skin и возможной замены meshes/material. Authoring C013, включая его три texture identities, этим не становится runtime body appearance.

Прежний `docs/reports/2026-12-11-rig-init-source.md` уже фиксирует init/pose/frame/procedural boundaries; `docs/agents/agent-2/CONTENT-013.md` и `content013/` — authored joins и Awake blocker. **Не повторять эти аудиты.** Новая работа — точная body-input/selection/property/resource dependency между caller и одним полным apply, достаточная для следующего небольшого source resolver.

## Единственный обязательный controlled profile

Аудитировать выбранный существующий `Player_Client/Third` body, Model_0/Model_1, с последовательностью **post-Awake → явные caller inputs → один полный apply**. Это source-conditional сценарий, не наблюдение текущего Unity frame/игрока и не native implementation.

Предпосылки controlled profile задать явно:

- non-dedicated, remote-third context (`isMine=false`), `isRagdoll=false`;
- `Provider.isServer=false`, `Provider.isPvP=true`, `isVisual=false`, `canWearPro=false`;
- shirt/pants/vest и остальные gear/cosmetic actual/visual references отсутствуют; no mesh/material override и no fallback-shirt asset;
- hand явно false; skin Color components явно `[0.2f,0.3f,0.4f,1.0f]`, face index явно `0` — **author-created control inputs**, не original defaults или captured runtime values;
- свежий экземпляр после успешного Awake, human meshes и usingHuman flags берутся из описанного source initialization; полный dirty-state и order setters/apply нужно вывести по pinned source, а не предположить.

Если source показывает дополнительную обязательную body предпосылку, добавить её с anchor и объяснением. Не расширять профиль до экипированной одежды, cosmetics, network/session state, lifecycle coordinator или всех player contexts. Невыполненная/неизвестная предпосылка остаётся отдельным Pending/Unsupported; не подставлять prefab defaults.

## Конкретные deliverables

1. **Delta table к старым audit.** Для каждого нового вывода указать прежний документ/покрытие, новый вопрос, найденный source anchor и оставшуюся границу. Awake replacement лишь стартовая известная предпосылка.
2. **Setter/caller chain.** Для body inputs проследить HumanClothes setters, непосредственные вызывающие ветки `PlayerClothing.InitializePlayer` и других найденных body apply callers внутри выбранных файлов. Отделить remote Third от First/Inspect; caller-selected owner values и deserialize/Assets/economy inputs оставить внешними. Одна C# method order не доказывает глобальный Unity Awake/Update порядок.
3. **Полный controlled body recipe.** Ordered mutations материального экземпляра/renderer/sharedMesh, dirty transitions/reset, known read/unknown read dependencies и прежнее состояние. Указать, какие writes отсутствуют в bare profile: отсутствие `_FlipShirt` write, например, не означает доказанного численного shader default. Проверить существующие `usingHumanMeshes/usingHumanMaterials` branches и сохранённые human meshes.
4. **Точные property/resource keys.** `_SkinColor`, `_FlipShirt`, `_FaceAlbedoTexture`, `_FaceEmissionTexture`, `_ShirtAlbedoTexture`, `_ShirtEmissionTexture`, `_ShirtMetallicTexture`, `_PantsAlbedoTexture`, `_PantsEmissionTexture`, `_PantsMetallicTexture` сверить с source declarations. Для control face0 показать keys `Items/Faces/0/Texture.png` и `Items/Faces/0/Emission.png` как **requested lookup keys**. `Shader.Find("Standard/Clothes")` — request/selection, не authenticated installed Shader identity. Null SetTexture — source assignment, не white/black/default texel.
5. **Неподдержанные границы.** Краткая source-conditional таблица hand-dirty, shirt override→restore, actual/visual priority и vest fallback; указывать только доказанные условия и отмечать отсутствующие декларации. Эти ветки нужны как причины будущих input dependencies; mandatory supported profile остаётся bare body. Не переносить полный clothes system.
6. **Минимальное предложение следующего code slice.** Какие explicit inputs, immutable identities, source resource lookups и generation joins действительно нужны следующему bounded source resolver; какие existing public API подходят, где нужен root prerequisite. Это proposal в own notes, без нового общего DTO/cache/native/runtime кода. C013 proof tokens и authored payload не mint из JSON/hash/name.

Рекомендуемая metadata структура результата: pin/file inventory; controlled inputs с provenance `AuthoredControl`; branch/writes table с line anchors; ordered recipe; required unresolved resource identities; unavailable shader/sampler/default evidence; next input-contract proposal. Не хранить полные SDK sources или большие numeric arrays в Git.

## Source pin, точные пути и реальные blockers

SDK pin: `c8f74c43e229e0510f246b17c0650c050ae0d203`.
Начальные семь source files доступны в собственном `cache/content-008-sdk/`:

- `Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs`
- `Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs`
- `Assets/Runtime/Assembly-CSharp/Unturned/Player/Player.cs`
- `Assets/Resources/Characters/Player_Client.prefab`
- `Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ItemClothingAsset.cs`
- `Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ItemShirtAsset.cs`
- `Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ItemPantsAsset.cs`

Повторно проверить raw byte sizes/SHA256 и Git blob SHA1 против exact readonly pinned tree. Известный HumanClothes witness:43350B, blob `5ceae647b70a7151a0455972decd9dcf30ea398e`, SHA256 `d0916fbff6fcc5f2737de18034f0cb83ee8ef8e90714c76ce54705654354755b`. Его useful anchors:774–784 markAllDirty,919 далее apply,969–1063 body selection/writes,1515 dirty reset,1575–1620 sharedMesh/material setters,1623–1685 Awake,1731–1740 property IDs. Перепроверить exact lines по raw source. В PlayerClothing отдельно нужны InitializePlayer1742 далее и найденные actual apply callers; не выдавать соседний Inspect/First branch за selected Third.

Восьмой source file допускается только по конкретной необходимости, например `.../Bundles/ItemVestAsset.cs` для fallback boundary. Если он не доступен в supplied local objects/cache, сохранить точный missing pin/blob/path как blocker boundary. Не fetch, не копировать shared Git object store и не заменять другой ревизией. Missing vest declaration не блокирует bare profile без vest.

Shader `Assets/Game/Sources/Shaders/Standard/StandardClothes.shader`, blob `f073e09689dd8e186ad9ff2fe65ae0fdaf762735`, присутствует в pinned tree, но blob при планировании локально отсутствовал. Это **будущий shader-default/surface blocker, не обязательная входная зависимость C014**. Не получать shader ради расширения этого аудита. Installed compiled variant/lighting/golden остаются далее.

Public `unity-rs-core0.6.3::texture::read_texture2d` даёт shape/format/mips/Region, но skips sampler/color-space. `read_material` не экспортирует DoubleSidedGI. Известные C013 `TextureObjectIdentityOnly`, `SavedPrefixOnly`, HumanClothes pending не очищать по новым source выводам. Не копировать private readers, не патчить registry, не запускать preview decode/fallback path.

## Bounds и разрешённые записи

Начальные семь cached source files вместе238361B. Для этого узкого source question установить cap **8 exact files**, <=1MiB каждый, <=4MiB aggregate. Четыре MiB дают запас для непосредственно нужной declaration/caller, но не разрешают whole-SDK scan или увеличения scope. До чтения source содержимого проверить размер; хэшировать последовательно, chunk<=64KiB. Не держать восемь полных копий одновременно. Если лимит мешает обязательному proof, предложить root точное изменение и причину.

Git tracked output aggregate<=1MiB, один metadata/witness JSON<=512KiB, source names/anchors/strings<=128KiB aggregate. Не сохранять полный source excerpt ради заполнения бюджета. Generated helper не обязателен: достаточно воспроизводимых точных read/hash/source-line commands. Допустим лишь небольшой source-verification helper в own notes, если он проверяет meaningful inventory/pin/recipe facts; никакого Rust helper ради формального наличия кода. Код проекта и dependency graph не изменять.

Exact whitelist:

- `docs/agents/agent-2/STATUS.md`
- `docs/agents/agent-2/CONTENT-014.md`
- `docs/agents/agent-2/content014/**`

Всё остальное closed: прежние C008..C013 notes/evidence, assets production/tests/lib/bundle/main/rig_source/cache, client/renderer/engine/native adapter, common docs/contracts, tools/policy/Cargo/lock/CI. Root сам изменяет общие contracts/tasks/source-runtime/cache и публикует runtime.

## Acceptance, проверки и handoff

- Каждый source claim имеет exact file pin/blob/size/SHA256 и line anchor; raw cached bytes повторно соответствуют pinned tree. Scope/outcome reproducible без обращения к live game.
- Controlled inputs, source initialization/conditional derivation, caller-owned runtime values и Missing/Unsupported разделены явно. Нет fabricated installed IDs, texels, shader defaults, Unity frame/pose или утверждения что runtime appearance готов.
- Complete bare body recipe и dirty/order/selection dependencies проверены по source; старые C013 и rig-init claims не выданы за новую работу. Boundary hand scenarios — source-conditional reasoning, не executed Unity tests.
- Повтор source inventory/recipe verification даёт те же hashes/keys/anchors. Для маленького helper нужны его meaningful positive/negative checks; если helper отсутствует, сохранить точные executed read/hash/consistency commands.
- Required docs-only checks: exact whitelist/ownership check на assigned base→HEAD, applicable policy regression check, `git diff --check`, сверка Markdown links/anchors и input/output byte limits. Ненужные Cargo/workspace/release/GPU/original decoder прогоны не требуются. Не записывать их PASS, если не запускались; docs-only CI skip описать честно.
- Own STATUS и CONTENT-014.md: Task/base/tested/final heads, sources/limits/counts, что проверено/что нет, exact blockers и следующий bounded resolver. Новый draft PR; никакого самостоятельного merge/launch/Desktop promotion.
