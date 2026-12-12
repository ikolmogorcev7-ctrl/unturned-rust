> Архив: принято через INT013, source761f8ecd/tree6f718862.
> CONTENT013/PR27 и GPU014/PR26 завершены; не повторять.
> Новые назначения: CONTENT-014.md и GPU-015.md.
> Приёмка: ../reports/2026-12-12-integration-13.json.

# CONTENT-013 — authored character material slots and texture-reference joins

Назначено после принятого INT012 / CONTENT012 PR24 и GPU013 PR25.
Начать от exact опубликованного foundation SHA с этим назначением и новой policy.
Не продолжать PR24 и не повторять C008..C012 как новое поручение.

## Почему выбран этот срез

В существующем C008 `import::build` public `read_skinned_mesh_renderer` уже читает
`renderer.renderer.materials`, но `SkinBinding` сохраняет только renderer/Mesh/
palette/rootBone evidence. Материальные PPtrs теряются до source geometry bridge.
Принятый C010 root report отдельно подтверждает у renderer3516/3506 по ОДНОМУ
material slot, prefix352B/tail40B. C012 подтверждает по одному triangle submesh.
Следовательно, есть маленький отсутствующий source join без нового unpacker:
full renderer/Mesh identity + submesh ordinal -> ordered authored material PPtr ->
Material21 -> ordered saved texture-environment PPtr -> Texture2D28 object identity.

Это НЕ повтор GPU008: там проверены семь материалов объектов Tutorial из core,
Standard include availability и предложение effective DTO. Здесь исходные
renderer slots выбранного Player_Client/Third впервые связываются с двумя C012
Mesh. Общий MaterialScene/cache, effective defaults и production shader не меняются.

Публичные нужные readers уже существуют в pinned MIT unity-rs-core0.6.3:

| Source file | Bytes | SHA256 | Подтверждённая возможность |
| --- | ---: | --- | --- |
| renderer.rs | 38148 | b8a42af4cb783c3988842d7c8be72ef3080e2aa4f4b864a97c8a1a690aa7ce7d | Renderer.materials: Vec<ObjectReference>, owner, Mesh и ordered bones |
| material.rs | 33903 | ef493d70bc5d41ab0ab13dc09106dd5c875bebf3180c4d7a133871a06db66bac | read_material; shaderPPtr, keywords/flags/queue/tags/pass names, все ordered duplicate saved occurrences, texturePPtr/UV scale/offset; trailing_bytes |
| texture.rs | 189129 | 3d68a6d4a8e71fb04c86521dd7df2ec5150ca4c5b9e9948ebcf82d14504410ab | read_texture2d даёт shape/format/mips/Region, но sampler и color-space поля ПРОПУСКАЕТ |

VCS pin `bc6e2a78f60d93d6e21b9445171fb431dff18c30`. Хэши выше заново проверены
при планировании. Ни public renderer/material reader, ни reference resolver не
нуждаются в готовом новом root API. Старый BundleReader::material/texture для
preview НЕ использовать: там `_Color`/`_MainTex` fallback, выбор первого occurrence,
RGBA decode и row flip; эти действия не являются source-only сохранением.

## Важная runtime граница, проверенная ДО назначения

Pinned SDK Player_Client.prefab содержит у обоих Model_0/Model_1 одну authored
ссылку `fileID2100000/guid0a4f9df584bde8342bcc32870604f1c8/type2` (1144..1145,
1384..1385). SDK GUID не является installed pathID и не используется вместо join.
Installed material IDs/SHAs/texture counts в этом proposal НЕ предсказаны.

`HumanClothes.Awake` создаёт `new Material(Shader.Find("Standard/Clothes"))` и
`setCharacterMaterial` заменяет sharedMaterial обоих renderers. Далее лицо/кожа/
рубашка/штаны и handedness задают новые textures/colors/floats. Поэтому serialized
renderer material — **AuthoredPrefabDefaultBeforeHumanClothes**, не effective
runtime clothing appearance. Это обязательный явный статус и blocker, даже если
все authored PPtrs разрешились. Не выдавать его за материал готового игрока.

Проверенные cached SDK witnesses повторно сопоставлены с `git ls-tree` pin
`c8f74c43e229e0510f246b17c0650c050ae0d203`, с GIT_NO_LAZY_FETCH=1:

| File | Bytes | Git blob | SHA256 |
| --- | ---: | --- | --- |
| Assets/Resources/Characters/Player_Client.prefab | 49107 | 034ac34951b89bd25ade63f05f142fed1bdc528b | b98e4df57e8fceb78bd6abb61c8abbffccf72c60a38d3a96d5dd463b0882f8f3 |
| Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs | 43350 | 5ceae647b70a7151a0455972decd9dcf30ea398e | d0916fbff6fcc5f2737de18034f0cb83ee8ef8e90714c76ce54705654354755b |

Source anchors: HumanClothes.cs1612..1620 setCharacterMaterial,1623..1685 Awake;
969..1063 runtime setters. Existing detailed evidence: CONTENT-008-SDK.md.
No new SDK checkout/fetch/writes; use verified own cached witnesses or readonly
available blobs. If further needed blobs are absent, do not lazy-fetch into shared SDK.

## Исполнитель, база и результат

Agent2, worktree D:\UnturnedRust\worktrees\agent-2-content\unturned-rust,
branch codex/agent-2-content. Новый отдельный draft PR в codex/native-foundation
со строкой `Task: CONTENT-013`. Assigned base — exact опубликованный foundation
SHA с accepted INT012 и этим assignment/policy. Before edits record base/head/
branch/dirty/status/PR and EnvironmentProbe. Clean branch ff-only allowed; no
reset/rebase/force/self-merge/чужие checkouts. Builds/runtime/temp/output только
own Agent2 D через tools/dev.ps1 -Agent2. Steam/SDK readonly.

Новый immutable in-memory SourceCharacterAppearance/SourceMaterialSlots companion
(точные имена выбирает исполнитель в пределах этого контракта). Private fields,
shared getters, no raw Serialize/Deserialize/full Clone/interior mutability.
Сохранить raw source flags/options, full identities, ordered slots/submeshes,
property kinds/names/occurrences, exact f32 bits/int values, raw PPtrs and resolved
reference status. Immutable payload owns bounded values; metadata view содержит
только identities/order/names/counts/statuses/hashes/provenance/limits/diagnostics,
без full numeric property arrays, texels, shader programs или geometry/curve dumps.

Root продолжает SourceRig+SourceGeometry native bridge отдельно. Не нужен готовый
native material DTO/cache loader/frame API. Не реализовывать renderer, effective
property precedence, shader defaults, transfer/gamma, UV conversion, sampler,
texture decoding/mip generation, HumanClothes runtime, LOD/visibility selection,
normal/tangent deformation или clip evaluator. Source relationships полезны
bridge/editor, но сами не разрешают original-runtime appearance/render parity.

## 1. Same-source orchestration и полные joins

Работать с тем же immutable CharacterSource/BundleReader, что accepted C012.
Разрешена узкая private orchestration extraction/callback в character/import.rs,
чтобы после создания CharacterGeometryImport выполнить новый appearance pass ДО
последней проверки источников. C012 path без callback должен сохранить прежние
выборы/read calls/counters/canonical report bytes; source parsers/pins/guards не
переписывать. Не делать second reopen original между gate и новым reader.
Это часть C013, не скрытый prerequisite ведущему; helper ещё НЕ объявлен готовым.

Новый public audit/write entrypoint живёт в character/appearance.rs. Assembly
использует существующие private C012 capture/finish и readonly getters legacy(),
meshes(), preflight()/sub_meshes(); не добавляет public FrozenSource constructor.
Новым pass отдельные budgets/counters. Все старые source/reference hashes, raw
Mesh pins, C010 class137 joins и C011 class74 gates остаются обязательными.

Для каждого из ДВУХ admitted C012 SourceSkinnedMesh:

1. Full renderer/Mesh identities, source graph и C012 payload generation совпадают
   с companion. Metadata byte count/class/context/SHA проверить до reader.
2. Найти ровно один matching C010 resolved renderer/rootBone companion; его proof
   получен live в этой orchestration. Проверить owner/current graph/ordered palette.
   Не mint proof из JSON/одного переданного digest. Existing class137 proof и
   accepted full renderer identity привязывают повторное prefix reading к тем же bytes.
3. Public read_skinned_mesh_renderer на SAME file/object с прежними bounded limits.
   Повторно проверить owner PPtr→GO reverse membership, Mesh PPtr→точный C012 Mesh,
   bones→тот же ordered palette, prefix/trailing counts. Source material array
   используется в авторском порядке, каждый raw fileID/pathID сохраняется.
4. Первоначальный admission — exact existing pair, materials=1/submeshes=1 каждого.
   Связать slot0 с submesh ordinal0 по source facts. Это проверенный one-to-one
   профиль, не универсальная Unity rule для extra/fewer materials. Любой mismatch
   или иной batching/slot profile получает explicit Unsupported, без repeat-last,
   material0 fallback, объединения meshes или silent truncation.
5. Scope PPtrs относительно ТОГО serialized file, где находится renderer/material,
   не относительно Mesh file или collection ordinal. Use existing bundle.reference/
   locate/public resolver. Preserve authored null, unresolved, wrong class and
   ambiguous/external reference errors distinctly; negative/zero pathIDs не терять.

Duplicate references to ONE material/texture are valid aliases and should share
one immutable payload record while preserving every slot/occurrence. Duplicate
source identities with conflicting bytes, duplicate scoped target candidates,
wrong class/hash/generation and missing joins reject association. Same pathID
in different serialized file/hash is a different object, never a global key.

## 2. Material21 saved prefix, shader и texture references

Only unique bounded nonnull Material21 targets after full identity/context gates.
Use public read_material; no byte-offset parser or copied private MaterialReader.
Before numeric read check Unity2022.3.62f3/format22/LE/platform19/nativeclass21,
record old_type_hash/stripped/script/TypeTree context. Preserve exact object hash.
If TypeTree exists, bounded public tree can crosscheck saved-property prefix;
if target is stripped, do not claim independent full-layout proof merely from
version enum. The deliverable is explicit bounded public-reader saved-prefix
evidence, not a fully interpreted Material layout or effective material.

Read first original closure under predeclared limits, then freeze observed full
IDs/sizes/SHAs/profile and reader provenance before accepting it as a stable
reference. Do not invent target IDs/hashes/texture counts in advance or replace
an expected value merely to hide a mismatch. Synthetic guarded wrong-SHA/class/
context/cap cases stop BEFORE reader callback. Original identity is always selected
by renderer PPtr, not by material name/hash search or SDK GUID coincidence.

Retain Material.shader raw PPtr and resolve class48 identity/hash when available;
do not decode Shader programs, pick pass/variant/macros or equate name with binary.
Retain exact ordered legacy/valid/invalid keyword lists, optional flags, queue,
tags, disabled passes and all saved integer/float/color/texture-env occurrences.
Duplicate property names remain separate even across kinds. No first/last winner,
_MainTex/_Color special fallback, shader-default insertion, authored null→white,
gamma conversion, clamping or normalization. Nonfinite numeric values reject
usable saved-property payload instead of serde null substitution. Signed zero
and raw float width are retained. Lossy/U+FFFD source names are explicit
Unsupported/diagnostic and cannot establish an exact raw UTF8 name claim.

read_material intentionally leaves newer m_BuildTextureStacks tail unparsed.
Record trailing_bytes and exact object hash; do not require/pretend EOF0, invent
tail semantics, or mark full-material/effective readiness. An unverified material
profile/tail receives saved_prefix_only/Unsupported as appropriate, not shader parity.

For EACH texture environment preserve occurrence ordinal/name/raw PPtr/scale+offset
bits, including nulls. Resolve every nonnull PPtr to full Texture2D28 OBJECT identity
(file/pathID/class/size/SHA) within the admitted immutable collection. A texture
object hash does NOT include an external .resS payload: mark encoded payload,
pixels and effective sampler/color-space **NotRead/NotAdmitted**. Missing external
object references remain explicit unresolved, not empty textures.

Required slice does NOT call read_texture2d/decode_mip_rgba8. The public Texture2D
struct omits GL filter/wrap/aniso and color-space fields; copying private reader
or writing a header decoder to recover them is forbidden. If first inventory
discovers a true necessary extra source/API, provide exact target/path/size/error
to root before widening scope. No implicit external file opens/path traversal.
This keeps C013 feasible with existing public renderer/material APIs and resolver.

## 3. Budgets / ownership / publication

Class/context/object-size/expected-hash guards precede the public reader callback.
Public-reader transient parsing is bounded by its available object/string/aggregate
array limits. Per-kind and decoded semantic checks occur AFTER read_material but
BEFORE retention, reference resolution and target hashing. Do not promise per-kind
counts/nonfinite/name checks before parser allocation or add a private header parser.
Checked counts/products/additions apply before each corresponding supported operation:

- 2 renderer slots; same admitted 2 Mesh/1submesh each. Hard renderer reader limit
  still32 materials/256bones/256blend weights/64KiB object/16KiB references, but
  C013 usable association requires observed1slot each. Do not widen C010 limits.
- At most8 unique Material21 targets,32 texture-env occurrences per material,
 64 total texture references,32 unique Texture2D28 object identities and8 shader
  identities; these are wire/discovery ceilings, not predicted observed counts.
- Material object≤256KiB, all material captured/hashed objects≤2MiB. Public
  MaterialReadLimits string≤1KiB,total strings≤64KiB/object,array elements≤512
  aggregate/object. Texture-env≤32/material and total refs≤64 are POST-READER
  admission limits applied before retained transfer/resolution/hashing; parser
  transient arrays are allowed up to the public aggregate512 limit. Decoded
  nonfinite/U+FFFD/other semantic rejection occurs at the same admission boundary.
  Shared retained strings≤256KiB and property occurrences≤4096.
- Shader identity hashing≤4MiB/object; Texture2D object identity hashing≤16MiB/object;
  new pass total hashed object bytes≤64MiB. Hash Region streams with bounded fixed
  buffers, no full texture/shader object copies or decode. Counts/size checked
  before hashing. Identity filename/path/hash string lengths bounded independently.
- Raw saved numeric retained representation≤1MiB; reference/occurrence/palette
  metadata≤2MiB logical, report≤2MiB INCLUDING LF. Separate aliases/unique counts,
  reader calls, hash bytes, retained strings/numeric bytes, reused region/source
  bytes, old C012 coexistence. These are not allocator/RSS/frame-time bounds.
- Existing character source-freeze128MiB/source+aggregate and source container/
  core reference decompression limits unchanged. Existing3 frozen serialized files
  plus existing core metadata reference are the only authorized source set.
  No new texture-stream file loading; no modification to Steam/SDK/shared caches.
- Private immutable result created only after both renderer associations are
  validated. If second fails, no partial success file. Metadata bounded sink before
  create-new output outside source; no baseline overwrite or raw JSON payload.

Unknown real closure exceeding these bounds is a measured blocker to root, not
permission to silently enlarge constants. Empty/null authored slots are preserved
with status; they never become a usable invented Material/Texture payload.

Versioned fingerprint protocol must length-frame full source identities, graph,
C012 mesh/pair payload generations, ordered submesh/material/reference/property
occurrences, raw PPtr bits, all authored numeric bits/options, keywords/tags/tail
counts and explicit unresolved/null status. LE integer/f32 bits, no platform struct
memory/decimal float hashing. Texture OBJECT vs encoded PAYLOAD hash domains must
be separate; do not label object hash as pixel/content hash. Runtime revision is
not a source generation. Reordered input inventories preserve associations; authored
slot/property reordering changes the appropriate source payload fingerprint.

## 4. Acceptance

Independent handwritten synthetic source writers through public renderer/material
readers and bounded resolver fixtures, not a second decoder/original numeric dump:

1. Scoped fileID/pathID resolution, two renderers to shared/different materials,
   same pathID in different files, renderer/GO/Mesh/rootBone/C012 generation joins;
   reordered inventories succeed, conflicts/missing/wrong class/hash fail.
2. Authored single submesh+single slot succeeds. Missing/extra material slots,
   other submesh profiles, nulls and unresolveds give precise statuses/Unsupported;
   no fallback/repeated-last slot. Preserve duplicate refs without duplicate payload.
3. Material occurrence order/duplicate names/across-kind duplicates, absent vs
   explicit null texture, raw PPtrs, nonidentity UV scale/offset, signed zero,
   integer extremes, optional bool/flags/queue, tags/keywords/pass names unchanged.
4. Nonfinite/surrogate/replacement-name cases, unexpected version/class/context,
   object/span/hash/context and public parser caps reject at the supported reader
   boundary; decoded per-kind counts/nonfinite/U+FFFD/shared budgets reject AFTER
   public read and BEFORE retention/resolution/target hashing. Test both boundaries
   and counters separately. Trailing bytes counted without inventing their meaning.
5. No effective defaults/first-property winner/gamma/UV flip/white texture;
   private immutable result survives source-fixture mutation. Fingerprints change
   for each saved bit/occurrence/ref/status/generation mutation.
6. No texture decoder invocations/resource opens: only class28 object identity
   hash+metadata. Report cannot contain texels, programs, full saved numeric arrays,
   C012 geometry/curve/bind dumps. Missing sampler/color-space stays NotAdmitted.
7. Second association failure does not publish first; alias budget counts refs
   separately from unique objects; bounded LF/create-new/source path guards.

Original opt-in: two fresh same-source imports via own Agent1|2 guard and new
ASCII prefix UNTURNED_CHARACTER_APPEARANCE_PREFIX, compare ALL raw retained bits/
options/order/status/joins/fingerprints without raw values in assertion output.
Reports byte-equal; all4 original/reference source hashes before/after unchanged.
Direct typed C008/C009/C010/C011/C012 canonical bytes remain accepted baselines
(explicit UNTURNED_C008...UNTURNED_C012_BASELINE_REPORT; no generic JSON float
parse/reserialize), including C01241412B SHA
`e5fd94838273f3811b6e0d4d1814d89a483ce02149e9de72b2705f99d9d99bf5`.
Legacy counters/geometry/clip keys unchanged; new appearance counts separate.

The report must clearly distinguish:
AuthoredSlotsResolved / AuthoredNull / UnresolvedReference / SavedPrefixOnly /
TextureObjectIdentityOnly / RuntimeHumanClothesOverridePending. Resolving all
authored refs does not clear the last runtime blocker. No claim of first original
textured animated runtime character merely from this source companion.

## Exact whitelist / delivery

- crates/assets/src/bundle/character/appearance.rs, character/appearance/**.
- character.rs: module/export only.
- character/import.rs: thin new assembly and only necessary private orchestration
  reuse to preserve SAME FrozenSource; old public C012 entrypoint/report semantics
  unchanged. Explain exact extraction hunks and run C008..12 compatibility.
- crates/assets/tests/original_character_appearance.rs.
- docs/agents/agent-2/STATUS.md, docs/agents/agent-2/CONTENT-013.md and
  docs/agents/agent-2/content013/** ONLY; prior notes/receipts/frozen evidence
  immutable. No edits to old geometry/curves/rootBone/raw/pins/
  frozen_source, rig_source, assets/lib.rs/bundle.rs/main/CLI/material_audit,
  shared cache/MaterialScene, engine/client/renderer, Cargo/lock/CI/common docs.

If a needed old helper is inaccessible, first propose its exact narrow visibility
change to root; do not copy private parsing, expand policy or assume a ready root
material/frame API. Normal new worker modules plus thin import assembly suffice
for the inspected current APIs; the proposal promises no unimplemented dependency.

Required via own wrapper: fmt check, Clippy workspace/all-targets/locked/-Dwarnings,
workspace tests, assets no-default lib, release workspace, new targeted tests,
fresh original repeat, exact ownership/path/policy and git diff--check. No GPU.
Receipt records base/final/tested heads, exact sources/reader hashes/profiles,
all counts/bytes/calls/fingerprints, raw-tail/status/runtime blockers, PASS/NOT RUN
and local evidence paths+sizes+SHAs. New draft PR, no self-merge/runtime promotion.
