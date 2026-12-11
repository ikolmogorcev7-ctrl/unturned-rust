# CONTENT-010 — подтверждённый class137 renderer layout

Task: CONTENT-010, агент №2, `codex/agent-2-content`. Назначенная база:
`93bd0bd48466f07117c967902ac4d1e060051df25360f51bdc296d330e47bd44`.
Scope: standard Unity`2022.3.62f3`, serialized22, little endian, platform19,
class137 `SkinnedMeshRenderer`. Это доказательство serialization layout;
фактический rootBone target и Transform join должны проверяться отдельно.
SDK Spine, mesh root-bone hash, порядок palette и размер остатка не заменяют
installed renderer PPtr. Mesh preflight/pins CONTENT009 не меняются.

## Завершённый original bridge

Ведущий выполнил bounded metadata probe, автор записки независимо прочитал
его результат и сравнил metadata. `original_renderer_layout_bridge`:
**PASS27.67s**, без tail parser/model decoder; только существующий renderer
prefix reader и TypeTree metadata. Артефакты только в own Agent2 outputs:

- `content-010-layout-probe.json`:22091 bytes, SHA256
  `8994b49b9d3be6a87e1f19dcd9ab48e59e9b51399cd9af4c97d587118657c5e1`;
- `content-010-layout-probe.log`: завершённый1 passed /0 failed;
- отчёт подтверждает `sources_unchanged=true`, pre/post source hashes равны.

| Source path | Bytes | SHA256 |
| --- | ---: | --- |
| `Unturned_Data/resources.assets` | 64059360 | `3e3f9f8bba584cee3ca231e7ae03b8ee76356a143849e295d852273c36d1e428` |
| `Unturned_Data/globalgamemanagers.assets` | 910192 | `a18c9b90400b6b6d9594052daa9ce6630f36dcfbf005c73afc104fd540ba31ed` |
| `Unturned_Data/globalgamemanagers` | 348012 | `2b78cacda8fb7639a942d6c3f533d53dd9f32697bb99e21aae0e0864e48d8b85` |
| `Bundles/core.masterbundle` | 117317144 | `a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf` |

Reference serialized file:
`CAB-13bab8a01683773dc7e9ece82d58bc7a`, class137 object
`-9097442147140673178`, absolute byte start3546448, object224 bytes.
Найден один уникальный class137 serialized type с **полным деревом78 nodes**.
Root node: `SkinnedMeshRenderer Base`, version2. Resource objects имеют другой
размер из-за массивов; равенство layout не выводилось из равенства размеров.

| Resource renderer | Absolute byte start | Object bytes | Object SHA256 |
| --- | ---: | ---: | --- |
| `resources.assets:3516` | 63678928 | 392 | `2c3228168a1cd934ff6fa3c30b044e3b8b3355259b5c046cc6129752a8be5bb6` |
| `resources.assets:3506` | 63675008 | 392 | `7564a382ca5114dd41f58a36f91e7d22278dbf63f829932490908bcc7591360f` |

У всех трёх objects совпали object/type class137, Unity2022.3.62f3,
format22/endian0/platform19, `is_stripped_type=false`,
`script_type_index=-1`, `script_id=None` и public
`old_type_hash=3b77c18ac0a8bce8b69803db72f96b7f`.
Reference имеет `type_tree_enabled=true`; оба resources — false и tree=None.
Эти флаги не смешиваются. Existing prefix фактически потребил352 bytes,
оставил40, прочитал16 bones и0 blend weights у каждого resource renderer.
Сам по себе этот остаток layout не доказывает: bridge устанавливают metadata
hash/context и полный reference TypeTree.

## Независимый exact-version cross-check

Публичный [AssetRipper/TypeTreeDumps, class137 для2022.3.62f3](https://github.com/AssetRipper/TypeTreeDumps/blob/20ba06e00e0625de0e49a502c6868d6cc86d0f0b/StructsDump/release/2022.3.62f3.dump#L6815-L6893):
commit `20ba06e00e0625de0e49a502c6868d6cc86d0f0b`, file Git blob
`24ca5fffde72d32e2bbc3e790096e8dda275d279`. Загружен только excerpt класса;
файл целиком не скачивался и его SHA256 здесь не заявлен.
После разбора dump все78 tuples
`[level,type,name,byte_size,meta_flags,version,index,type_flags]` **в точности
совпали** с original core TypeTree. В dump `IsArray` сопоставлен `type_flags`.
Следующий class138 начинается на строке6895; дополнительных class137 fields
после `m_DirtyAABB` нет.

Для воспроизведения независимого metadata checksum: SHA256 от UTF-8 bytes
`unturned-skinned-renderer-tt-evidence-v1\0`, затем compact JSON массива этих78
tuples в source order, без whitespace/newline. Результат:
`bf937fc373a44388accfaff1cfb147507dc792008ef44af452507790246d40b4`.
Это checksum конкретного evidence representation, не `old_type_hash`,
не object SHA и не C003 Mesh fingerprint. Production fingerprint/token
должен иметь собственные versioned domain/context и проверенный алгоритм.
Probe не экспортирует raw string-table offsets и `reference_type_hash` nodes;
они не входят в это сравнение и checksum. Полнота field map означает наличие
всех78 nodes, а не побайтное равенство сериализованных TypeTree buffers.

## Prefix: source order и граница suffix

Public `unity-rs-core =0.6.3` [SkinnedMeshRenderer DTO/reader](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/renderer.rs#L87-L180)
заканчивается после `m_BlendShapeWeights`, сохраняя `trailing_bytes`.
Для standard2022/platform19 подтверждённый порядок ниже. Номера nodes —
исходные TypeTree indices, не object byte offsets.

| Nodes | Поля и размер |
| --- | --- |
| 1–3 | `m_GameObject`: PPtr12. Platform19 не содержит editor hideflags/prefab PPtrs. |
| 4–13 | `m_Enabled`, `m_CastShadows`, `m_ReceiveShadows`, `m_DynamicOccludee`, `m_StaticShadowCaster`, `m_MotionVectors`, `m_LightProbeUsage`, `m_ReflectionProbeUsage`, `m_RayTracingMode`, `m_RayTraceProcedural`:10 bytes, затем align4. |
| 14–17 | `m_RenderingLayerMask` u32; `m_RendererPriority` i32; два lightmap indices u16. |
| 18–27 | Два lightmap tiling offsets, каждый4 f32/16 bytes. |
| 28–33 | `m_Materials`: i32 count, затем count×PPtr12. |
| 34–36 | `m_StaticBatchInfo`: `firstSubMesh` u16, `subMeshCount` u16. |
| 37–45 | `m_StaticBatchRoot`, `m_ProbeAnchor`, `m_LightProbeVolumeOverride`: три PPtr12; затем align4. |
| 46–48 | `m_SortingLayerID` i32, `m_SortingLayer` i16, `m_SortingOrder` i16; align4. |
| 49–51 | `m_Quality` i32, `m_UpdateWhenOffscreen` bool1, `m_SkinnedMotionVectors` bool1; align4. |
| 52–54 | `m_Mesh`: PPtr12. |
| 55–60 | `m_Bones`: i32 count, затем count×PPtr12; align4. |
| 61–64 | `m_BlendShapeWeights`: i32 count, затем count×f32; Array meta_flags0x4000 → align4. |

Для object start, кратного4, prefix length равен
`148 +12×material_count +12×bone_count +4×blend_weight_count`.
Все products/sums должны быть checked и bounded до skips/reads; formula
не заменяет проверку prefix facts и полей исходного layout.
Для выбранных renderer1 material/16 bones/0 weights даёт352 bytes.

В core поле DTO `skin_normals` имеет историческое имя. На2022 его source
semantics — `m_SkinnedMotionVectors`, что прямо отмечено в
[renderer.rs:142–144](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/renderer.rs#L142-L144).
Его нельзя выдавать за authored flag нормалей. Tuanjie/2023+/6000 flags
не принадлежат этому standard2022 slice.

## Доказанный suffix

| Nodes / pinned dump lines | Поле | Бинарный layout и alignment |
| --- | --- | --- |
| 65–67 /6881–6883 | `m_RootBone`, `PPtr<Transform>` |12 bytes: signed i32 `m_FileID`, затем signed i64 `m_PathID`; без дополнительного align8. Parent meta_flags0; child flags0x800001 не содержат0x4000. |
| 68–76 /6884–6892 | `m_AABB` |24 bytes: `m_Center.x/y/z`, затем `m_Extent.x/y/z`, все f32. Parent flags0; vector/scalar flags0x200000 не требуют alignment. |
| 77 /6893 | `m_DirtyAABB` | bool byte1, meta_flags0x4001; **после** значения align4. |

Порядок непосредственно подтверждён
[exact-version field map](https://github.com/AssetRipper/TypeTreeDumps/blob/20ba06e00e0625de0e49a502c6868d6cc86d0f0b/StructsDump/release/2022.3.62f3.dump#L6877-L6893)
и полным installed TypeTree. Существующий reader реализует PPtr как i32+i64
для format≥14: [renderer.rs:409–439](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/renderer.rs#L409-L439).
Бит0x4000 означает align4 после значения/array;
[type_tree.rs:667–753](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/type_tree.rs#L667-L753).
Alignment берётся от `object.byte_start + relative_cursor`, не от
произвольного среза: [renderer.rs:490–503](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/renderer.rs#L490-L503).

При проверенном aligned prefix это12+24+1+3 padding=40 bytes, но именно
доказанный field map разрешает такое чтение. Для двух objects root PPtr
начинается на relative352, AABB364, dirty388, consumed end392.
Padding не объявляется равным нулю без отдельного наблюдения; чтение не должно
выходить за object Region. AABB хранится в source renderer space; этот layout
не доказывает world bounds, runtime culling state или актуальность dirty flag.

## Source-bound reader contract и границы

Public metadata достаточны: object `serialized_type_index` → native type
class137; exact version/format/endian/platform, raw old hash, script context,
strip/tree flags и object identity берутся из того же immutable source.
Индексы типов принадлежат своему serialized file, не являются global IDs.
Declarations и чтение hash до ветки TypeTree:
[serialized.rs:101–143](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/serialized.rs#L101-L143),
[1177–1268](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/serialized.rs#L1177-L1268).
Unknown/missing metadata → Unsupported; old hash alone не заменяет bounds.

Новый reader должен связать SHA/identity и bytes с неизменяемым CONTENT009
source, независимо проверить prefix counts/lengths/remaining и совпадение
core prefix facts, затем прочитать raw PPtr/AABB/flags/padding с exact EOF.
Signed pathID сохраняется полностью; raw null, unresolved и resolved —
разные состояния. Target разрешается через source reference/AssetCollection
и проверяется как exact Transform нужного graph/generation/owner/scope.
Name match/SDK Spine/slot0 fallback запрещены; все palette bones не обязаны
находиться в rootBone subtree. Наличие layout bridge ещё не доказывает
конкретное значение PPtr, его доступность или корректность Transform links.

Private-field patch/vendor/Cargo dependency для этой shape не требуется.
Минимальное будущее upstream предложение — bounded public class137 tail/DTO,
raw signed PPtr/AABB/flags и consumed lengths с versioned layout gate,
source-bound Region и checks до чтения/выделения. Не менять существующий
prefix API или старые C008/C009 reports ради удаления их limitations.
Native bind-space, pose evaluation и игровые анимации этим не закрываются.

## Hashes, лицензии и состояние передачи

Reader dependency: `unity-rs-core =0.6.3`, MIT, VCS pin
`bc6e2a78f60d93d6e21b9445171fb431dff18c30`, Cargo checksum
`b2d3180d1f555f0b76bc8e4b5419f3e6b7394256f83ae542004de87c4885cf8c`.

| Reader source | Bytes | SHA256 |
| --- | ---: | --- |
| `src/renderer.rs` |38148 | `b8a42af4cb783c3988842d7c8be72ef3080e2aa4f4b864a97c8a1a690aa7ce7d` |
| `src/serialized.rs` |95230 | `db71e50ac0b94a62e94c4ff5d5c7e5756b1e2c834977f2ae81504892cd9ea06a` |
| `src/type_tree.rs` |125134 | `63e858b8c4b53d5b0cd3b360809d9f3b4f2fa6eb2fd15bfc637d62b52cd075f1` |
| `LICENSE` |1125 | `63f9e12e6edc0116374728fb7db751eb7daea4631856a6d211fdb55eaf1bdcf1` |

Remote renderer Git blob `d43f238762270da30f5c2dd06b84e6d37ed367d0`
независимо совпал с Git blob SHA1 локальных raw bytes. MIT source и notices:
[pinned LICENSE](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/LICENSE).
У TypeTreeDumps отдельная лицензия в root/API не установлена; dump используется
только как linked independent factual cross-check, не копируется и не vendor.
Original installation/SDK rights не выводятся из лицензии reader. SDK pin
`c8f74c43e229e0510f246b17c0650c050ae0d203` и notices сохраняются по
[CONTENT-008-SDK.md](CONTENT-008-SDK.md).

Автор не запускал Rust builds/tests/Unity, не менял SDK/original/code/Cargo
и не делал Git fetch/commit. Сравнение78-node metadata выполнено отдельно
от Rust probe; source raw/TypeTree dumps остаются на D вне Git. В репозитории
только эта записка. Tail reader/Transform joins, synthetic failures, original
companion repeat и финальные проверки передаются ведущим через
[STATUS.md](STATUS.md); они не объявлены выполненными этим layout аудитом.

## Production companion proof (после исследовательского probe)

Новый `root_bone::tail::verify_layout_tree` проверяет все78 logical nodes из
SHA-verified private snapshot core.masterbundle, включая `reference_type_hash==0`.
Type/name string offsets и packing string table не определяют logical field map;
resolved strings, level, byteSize, flags, version, index, typeFlags и reference hash
включены в отдельный canonical class137 domain. Это новый schema, не Mesh fingerprint
и не исследовательский checksum восьми полей выше. Actual live verification:
`ef0ba43a89c6fdd29eedd01ea76992cbae1f4a1d5688c2d1faf72008128cb401`.

Domain bytes: `unturned-skinned-renderer-root-bone-layout-v1\0unity-rs-core=0.6.3\0Unity=2022.3.62f3\0serialized=22\0LE\0platform=19\0class=137\0`,
затем raw16 old_type_hash, LE u64 nodeCount; для каждого node два length-framed UTF8
strings (LE u64), пять LE i32(byteSize/metaFlags/version/index/typeFlags), LE u32 level,
LE u64 reference_type_hash. В коде есть полный78-node logical map; source dumps,
original model/animation/texture/numeric payloads в Git отсутствуют.
`LayoutProof` имеет закрытые поля и не Deserialize; нельзя подставить caller string
вместо проверки полной TypeTree. Для target с TypeTree дополнительно сверяется её
полная карта; без target TypeTree требуется весь matching context+raw old_type_hash.

Source metadata, identity SHA, core prefix и tail используют те же private immutable
FrozenSource Regions CONTENT009. `read_bound_tail` проверяет context/count/span/work
до capture, затем SHA и независимый prefix+tail до source resolution callback.
Отдельный Reader не меняет legacy counters/report. Mesh preflight/exact pins прежние.
Core reference открывается с SHA-verified private snapshot, удерживаемым до завершения
проверки; pre/post hashes исходной установки также совпадают. Core loader прежний:
512MiB input/2GiB expanded scratch/64MiB LZMA dictionary, source exact117317144B;
reference expansion около1.34GiB на D. Это offline proof, не игровой hot path,
RSS и benchmark не измерялись. На каждый original audit bridge проверяется заново.

Первый новый repeat уже подтвердил оба source PPtr fileID0/pathID2805, class4Transform
resources.assets:2805/152B/SHAfec968d5ce2c05bacb04ee1c1f5d2bd838c4722ae418e1acd3d50f3cac745ef7.
Owner GameObject2241, parent Transform2813, children в исходном порядке:
2791,2799,2783,2883,2861,2880,3147. Только ПОСЛЕ exact join observed имя узлаSpine;
SDK Spine, palette slot0 и Mesh name hash не участвовали в выборе. Hip transforms
2766/2775 имеют того же родителя2813 и не обязаны быть потомками rootBone.
Финальный repeat и все реальные команды/результаты — STATUS и metadata receipt.

Минимальное предложение ведущему: upstream bounded class137 tail/DTO поверх public
Region с raw signed PPtr/AABB bits/flags/consumed+version/context gate и source hashes.
Для general API нужен independently pinned layout registry/proof; persistent cache
этого proof и shared skeleton DTO принадлежат ведущему. Текущий slice обходится
без private-field/vendor patch, новых Cargo dependencies и изменения shared schema.
Следующие зависимости остаются: native reflected-Z bind-space/renderer-to-mesh space,
pose evaluation, source animation evaluation, runtime generation/reload consumer.
Наличие source rootBone не подтверждает их готовность и не снимает C009 mesh pins.
