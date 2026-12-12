# CONTENT-011 — class74 layout и gate перед ordinary numeric parser

Task: CONTENT-011, агент №2; assigned base
`b634ab4417729dc8ed8decbf9aee72819742cfd6a189a76e27febf9eb11526fb`.
Scope этой части — `curves/layout.rs`, `curves/layout/**` и эта записка.
Новый binary clip walker не вводится. Численные ordinary records читает прежний
public `unity-rs-core =0.6.3::animation_clip` parser. Capture/bindings/selection
и thin assembly реализуются отдельно; NativeRig/evaluator/cache не затрагиваются.

## Завершённый metadata-only original proof

Ведущий запустил через собственный `tools/dev.ps1 -Agent 2`:
`bundle::character::curves::layout::probe::original_animation_layout_bridge`
с `--ignored --nocapture`, source root задан явно,
`UNTURNED_CURVE_LAYOUT_PREFIX=content-011-layout-1`.
Результат **PASS28.13s /1 passed /0 failed**. Автор этой части Rust не запускал;
независимо проверил завершённый JSON и metadata comparisons.

`outputs/content-011-layout-1.json` только в Agent2 runtime:
**204331 bytes**, SHA256
`c05f2aeb5b4e29d773f0a64463415c7e9e4898981de3d4bd4908d4c3e2296845`.
В нём `numeric_parser_calls=0`, `sources_unchanged=true`. Probe читает source
metadata/TypeTree и хеширует objects, не вызывает clip numeric parser,
packet materialize/decode или evaluator. Повтор probe требует НОВЫЙ prefix;
publication create-new. Полный reference TypeTree остаётся вне Git на D.

| Source path | Bytes | SHA256 |
| --- | ---: | --- |
| `Unturned_Data/resources.assets` |64059360 | `3e3f9f8bba584cee3ca231e7ae03b8ee76356a143849e295d852273c36d1e428` |
| `Unturned_Data/globalgamemanagers.assets` |910192 | `a18c9b90400b6b6d9594052daa9ce6630f36dcfbf005c73afc104fd540ba31ed` |
| `Unturned_Data/globalgamemanagers` |348012 | `2b78cacda8fb7639a942d6c3f533d53dd9f32697bb99e21aae0e0864e48d8b85` |
| `Bundles/core.masterbundle` |117317144 | `a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf` |

Reference: serialized file `CAB-13bab8a01683773dc7e9ece82d58bc7a`, class74 object
`-9211169907440004053`, byte start2950800, object68292 bytes. Полное дерево:
**529 nodes**, root `AnimationClip Base`, version7; все `reference_type_hash=0`.
Размер reference witness **не** ограничивается64KiB numeric clip cap: для bridge
читаются только type metadata, object numeric payload не декодируется.

| Target | Absolute byte start | Object bytes | Exact object SHA256 |
| --- | ---: | ---: | --- |
| `resources.assets:1953` |40752240 |43240 | `8e446792fda63dc67f664b509abacd49cf0e95f20710c471b1b496d3fe8af7a8` |
| `resources.assets:1954` |40795480 |37256 | `98a988d4e69f92fd4d157fd71f4e78db3bd27d8c9b56e7b154c35ed5698b1a74` |

У reference и обоих targets совпали Unity2022.3.62f3/format22/endian0/platform19,
object/type class74, `is_stripped_type=false`, script index−1/no script ID и
`old_type_hash=b4377c9ecdec903d985ce3c669308faa`. Reference имеет TypeTreeEnabledtrue;
targets — false/tree=None. Old hash не выдаётся за полную map fingerprint.

## Полный logical map и независимый источник

Exact-version [AssetRipper/TypeTreeDumps class74](https://github.com/AssetRipper/TypeTreeDumps/blob/20ba06e00e0625de0e49a502c6868d6cc86d0f0b/StructsDump/release/2022.3.62f3.dump#L4009-L4538):
commit `20ba06e00e0625de0e49a502c6868d6cc86d0f0b`, full dump Git blob
`24ca5fffde72d32e2bbc3e790096e8dda275d279`. Class header4009/root4010,
last node4538, next class75 begins4540. Прочитан excerpt, не весь raw dump;
SHA256 полного dump здесь не заявлен.

Независимый разбор сравнил **все529** tuples
`[level,type,name,byte_size,meta_flags,version,index,type_flags]` с original core:
полное равенство, без пропущенных node indices0..528. `reference_type_hash`
дополнительно взят из original probe, а не угадан из текстового dump.
String-table offsets также экспортированы probe; они не определяют logical
field map и намеренно не входят в её fingerprint.

Production `verify_layout_tree` хеширует bounded **весь** logical tree и
сверяет count529 плюс pin
`749db6e21a4305c0b93b840b6484539f4ef9d3fbf2af4defd0e588781e2ccdf3`.
Огромная дублирующая529-node карта в Rust не хранится. Domain:
`unturned-content011-animation-layout-v1\0unity-rs-core=0.6.3\0Unity=2022.3.62f3\0serialized=22\0LE\0platform=19\0class=74\0`.
Затем raw16 old hash, LE u64 nodeCount; для каждого node два length-framed UTF8
strings(type/name, LE u64 length), пять LE i32(byteSize/metaFlags/version/index/
typeFlags), LE u32 level и LE u64 reference_type_hash. Порядок исходный.
Hard hash bounds: ровно529 nodes, string table≤64KiB, каждое имя≤128 bytes,
node depth≤64. Это отдельный versioned class74 domain, не Mesh/C010 checksum.

## Ordinary key records: точный storage contract

В этом layout keyframe version3; ordinary AnimationCurve version2.
Все scalar fields little endian, float32 сохраняется через raw bits.

| Поле в source order | Quaternion key | Vector3 key |
| --- | --- | --- |
| `time` | f32,4 bytes | f32,4 bytes |
| `value` | xyzw,16 | xyz,12 |
| `inSlope` | xyzw,16 | xyz,12 |
| `outSlope` | xyzw,16 | xyz,12 |
| `weightedMode` | signed i32,4 | signed i32,4 |
| `inWeight` | xyzw,16 | xyz,12 |
| `outWeight` | xyzw,16 | xyz,12 |
| Итого | **88 bytes** | **68 bytes** |

Weights имеют размерность значения, не один scalar. Источники:
[quaternion4026–4053](https://github.com/AssetRipper/TypeTreeDumps/blob/20ba06e00e0625de0e49a502c6868d6cc86d0f0b/StructsDump/release/2022.3.62f3.dump#L4026-L4053),
[position4139–4161](https://github.com/AssetRipper/TypeTreeDumps/blob/20ba06e00e0625de0e49a502c6868d6cc86d0f0b/StructsDump/release/2022.3.62f3.dump#L4139-L4161),
[scale4177–4199](https://github.com/AssetRipper/TypeTreeDumps/blob/20ba06e00e0625de0e49a502c6868d6cc86d0f0b/StructsDump/release/2022.3.62f3.dump#L4177-L4199).
Каждый ordinary curve содержит i32 key count и записи, затем три signed i32:
`m_PreInfinity`, `m_PostInfinity`, `m_RotationOrder`, затем aligned `path` string.
Array flags0x4001 включают align4 после массива. Для этих размеров records
уже кратны4; bool/header/string alignment не отменяется.

Top-level source order: name; legacy/compressed/high-quality bools+align4;
rotation, compressed rotation, Euler, position, scale, float, PPtr lists;
sampleRate f32; wrapMode i32; AABB; muscle size/container; binding constant;
generic-root/motion-float flags+align4; events+align4/EOF. Полный map pin
охватывает также неподдерживаемые representations и trailers: выбор ordinary
slice не означает, что остальная схема была пропущена при proof.

Public typed reader
[animation_clip.rs:1004–1112](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/animation_clip.rs#L1004-L1112)
читает этот порядок. `Keyframe<T>` предоставляет `time/value/in_slope/out_slope`,
`weighted_mode:Option<i32>`, `in_weight/out_weight:Option<T>`; в подтверждённом
2022 weighted layout эти поля сериализованы. Сохранять наличие optional fields,
не подставлять mode0/weights/defaults при невозможности доказательства.
Storage map не устанавливает interpolation/weighted-mode enum semantics.
Infinite/sentinel slopes требуют отдельной оценки, без repair/normalization.

## Gate API, ownership и budgets

`LayoutProof` имеет закрытые поля, не Deserialize. Production constructor —
только `verify_layout_tree`; caller string не заменяет полную проверку.
`known_layout_proof()` доступен **только cfg(test), pub(crate)** для handwritten
typed-parser fixtures; original numeric/schema dumps в тесты не копируются.

`load_original_layout(root,scratch)` проверяет root/scratch boundary, exact core
size/SHA, создаёт SHA-verified private snapshot и использует прежний bounded
BundleReader. Reference class/script/version/hash context проверяется отдельно
от numeric-object limits. BundleReader/snapshot освобождаются **до return**
малых `(LayoutProof,LayoutReference)`; source pre/post fingerprints совпадают.
Прежние container caps512MiB input/2GiB expanded scratch/64MiB LZMA dictionary
не расширены. Нет dummy object hash/size для reference witness.

`validate_context(ClipContext,GateLimits)` проверяет metadata, sealed proof,
nonempty/aligned span/checked absolute end, SHA format и byte cap до object I/O.
Если target TypeTreeEnabledtrue, source adapter обязан отдельно проверить её
полную map через `verify_layout_tree` до gate. Сам bool не является proof.
`read_bound_clip(context,&Region,limits,&mut GateBudget,parse_callback)` затем
проверяет Region length, aggregate counters и SHA256 прямым bounded чтением
того же immutable FrozenSource Region. Буфер16KiB; whole-clip Vec не создаётся.
Parser callback вызывается только после совпадения SHA. Metadata/layout failure
означает source read0/parser0; SHA failure — parser0. Counters учитывают попытки
чтения и не откатываются при I/O/parser error.

Hard caps:64KiB/object,2 objects/128KiB на pass. Root использует независимые
budgets для selection preflight двух SHA(noop callback, numeric0) и двух новых
typed captures. Старый legacy build/counters остаются отдельными. Source
metadata/hash/typed parse должны относиться к тем же private FrozenSource bytes;
generic Region API сам по себе не доказывает неизменяемость произвольного Source.
Root selection/ordinal0/3/full owner joins и отсутствие частичной публикации
при ошибке второго clip — обязанности companion assembly, не single-clip gate.

Public reader проверяет per-list curves, per-curve/total keyframes, checked
count×record-size/remaining до reserve; allocation budget списывается до
`try_reserve_exact`: [counts1619–1652](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/animation_clip.rs#L1619-L1652),
[reserve1802–1829](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/animation_clip.rs#L1802-L1829).
Новый adapter задаёт все limits явно:64 curves/list,1024 keys/curve и total/clip,
2MiB allocation/clip; aggregate128 curves/2048 keys/2MiB retention проверяется
перед projection. Per-list cap не выдаётся за aggregate curve preflight.
Никакие ByteRegion/F32Array materialize, packed decoder или evaluator gate
не вызывает. Public parser требует exact EOF; ordinary usable result не
публикуется при unsupported nonempty representations.

String reader bounded, но invalid UTF8 заменяет replacement character. Поэтому
`path` здесь decoded source string, не исходные UTF8 bytes. Binding adapter
должен отвергать U+FFFD в paths/graph names, не соединять два replacement имени.
Полноценный lossless raw-string API — отдельное минимальное upstream предложение;
второй binary walker для него не вводится.

## Provenance, лицензии и передача

Pinned reader: `unity-rs-core =0.6.3`, MIT, VCS
`bc6e2a78f60d93d6e21b9445171fb431dff18c30`; Cargo checksum
`b2d3180d1f555f0b76bc8e4b5419f3e6b7394256f83ae542004de87c4885cf8c`.
`src/animation_clip.rs`:104559 bytes, SHA256
`1545120c54461d75d23ec0abc94247fa74192fec738fd95fbce993326d9978dd`.
Remote Git blob `97ba2411f4d90dbaf8ec11520135c4f136233bc9` независимо совпал
с локальными raw bytes. MIT [LICENSE](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/LICENSE)
и notices сохраняются; private fields/vendor/Cargo не менялись.
У TypeTreeDumps отдельная лицензия в root/API не установлена: только linked
factual cross-check, dump не vendor и не переносится в Git. Original/SDK rights
из лицензии reader не выводятся. SDK pin/notices прежние, см.
[CONTENT-008-SDK.md](CONTENT-008-SDK.md) и [CONTENT-010-LAYOUT.md](CONTENT-010-LAYOUT.md).

Добавлены8 synthetic gate tests: wrong metadata/proof/span/SHA; pre-I/O limits;
correct-SHA malformed source с единственным parser callback;2-clip aggregate
bytes/count/overflow; node-count-alone не proof; bounded full-tree hashing.
Результаты этих тестов и финальные original numeric/capture/repeat checks
публикует ведущий в [STATUS.md](STATUS.md). Автор их не запускал и PASS не заявляет.
Original metadata bridge не доказывает authored key values, bindings, pose
evaluation либо runtime readiness. Code/metadata notes в Git; source/numeric
assets, raw full trees и runtime outputs остаются на D вне Git.

## C011 callable keys, bindings и metadata-only result

`curves::{audit_original_character_curves,write_original_character_curves}` возвращают
immutable owned `CharacterCurvesImport`: `keys()` — raw authored records с shared
getters, `bindings()` — validated conditional identities/indices, `selection()` —
actual Animation111/owner/slot source facts, `legacy()` — unchanged typed C010 snapshot.
`report()` — borrowed Serialize view: counts/modes/diagnostics/fingerprints/paths/joins,
без key arrays, legacy numeric TRS/Mesh или новой persistence schema. Decoded paths
в новом capture owned один раз; report сериализует их по ссылке. Старый legacy
snapshot сохраняет собственную старую metadata; эти старые данные учитываются отдельно.
Raw types не реализуют Serialize/Deserialize/Clone; source bits сравниваются через Eq.

Сначала resource `characters/player_client` проверяется до единственного direct
`Third`, attached Animation111 и обратных owner/Transform/source links. Actual list
PPtrs ordinal0/3 разрешаются AssetCollection; exact original pins — только admission.
Оба selected class74 metadata/layout/SHA gates проходят ДО неизменённого legacy build.
Затем private immutable FrozenSource file/object повторно проверяется и читается
публичным typed parser. Separate counters не меняют legacy report. Public parser
сам требует exact EOF; unsupported lists/packets останавливают projection до publication.
Две old selected reads сохраняются ради совместимости; два new typed DTO читаются
последовательно и освобождаются перед следующим clip. Reference529 loader/spool
освобождён до legacy/rootBonebridge; accepted C010 bridge отдельно переоткрывает core.

Caps:64KiB/clip,2clips/128KiB на каждый SHA pass; typed parser64curves на список,
1024keys/curve+total/clip, string1KiB/total64KiB, reference16KiB, allocation2MiB/clip.
Остальные explicit typed limits≤C008: arrays16384/total32768, packed64KiB/total64KiB,
streamed32768words, samples65536/total65536. Это per-clip ceilings public reader,
не aggregate preflight всех source lists. Shared retention128curves/2048keys/
64KiBstrings/2MiBrepresentation проверяется ДО projection clone/reserve; source paths,
имя, struct/key slots, curve summaries и digest strings учтены. Optional metadata_copy
самостоятельно charges extra owned summary; main report view обходится без этой копии.
Bindings65536logicalunits, charged до segment/child comparison; reused graph fingerprint,
1..256nodes/depth64; metadata retention/sink2MiB. Source scene64KiB/object/1MiBaggregate
before reads. Published metadata2MiB INCLUDING final newline; outer source_io32MiB.
Это bounded logical requested storage/counters; allocator/transient scratch и RSS
не выдаются за измеренные2MiB. Старые reader/report limits/copies отдельно прежние.

Canonical source-key fingerprint schema1 (SHA256, без decimal floats/memory layout):

- Curve domain: `unturned-content011-source-trs-curve-v1\0unity-rs-core=0.6.3\0`;
  groupu8 Q1/P2/S3, dimensionsu64LE, sourceOrdinalu64LE, path frame(u64LE UTF8length
  +decoded bytes), pre/post infinity и rotation_order i32LE, keyCountu64LE.
- Каждый key в authored order: keyOrdinalu64LE,timeu32LE, value/inSlope/outSlope
  components u32LE в XYZW/XYZ; mode presenceu8 + optional signed i32LE; in/outweight
  presenceu8 + optional component u32LE. Absent отличается от Somezero, signedzero/
  NaN payload/Inf/modes/trailers/order не чинятся и участвуют в digest.
- Clip domain: `unturned-content011-source-trs-clip-v1\0unity-rs-core=0.6.3\0`;
  pathIDi64LE,nameframe,3flagbytes legacy/compressed/HQ,sampleRatebitsu32LE,wrapi32LE,
  musclepresenceu8,eventCountu64LE; группы Q/P/S с groupu8/countu64LE, затем каждого
  sourceOrdinalu64LE+raw32-byte curve digest. ObjectSHA и graph/generation identity
  — отдельные provenance fields, не подмена key-payload fingerprint.

Диагностика сохраняет raw evidence: finite/nonfinite/order/duplicates, quaternion
squared norm, weighted field presence и unusual signed modes/ranges, NaN/Inf/maxfinite
slopes. Inspection ranges не объявляются Unity enum semantics или interpolation.
Никакой normalization/sign fixing/resampling/evaluator. U+FFFD в paths/graphnames
не получает usable binding; raw decoded string не обещает lossless raw UTF8 bytes.
Будущий general reader потребует upstream raw-string span/API, не второго walker.
Текущий slice обходится без private API/vendor/Cargo/new dependencies. NativeRig/
shared source DTO/evaluator/coordinate/frame/bind-space остаются у ведущего.
