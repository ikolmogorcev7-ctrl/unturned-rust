# CONTENT-009: raw Mesh layout и проверяемый source token

Task: CONTENT-009, агент №2. База
`40b5cb19de211301a79f7325bec31db36adb0a9fde892fa2242638f22c3df553`.
Scope — standard Unity `2022.3.62f3`, serialized format22, little endian,
platform19, class43 Mesh. Это source-layout evidence для bounded preflight,
не разрешение неизвестного контента и не изменение C008 exact object pins.
SDK pin проекта остаётся `c8f74c43e229e0510f246b17c0650c050ae0d203`;
Unity binary layout устанавливается reader source и original TypeTree, а не
догадкой по SDK C# именам. SDK/Unity/оригиналы этим аудитом не изменялись.

## Публичный API уже содержит metadata gate

В `unity-rs-core =0.6.3` доступ к metadata не требует private fields:

```text
file.objects[object_index].{class_id,serialized_type_index,byte_start,byte_size}
file.types[type_index].{class_id,is_stripped_type,script_type_index,
                       script_id,old_type_hash,type_tree}
file.{header,unity_version_string,unity_version,target_platform,type_tree_enabled}
file.object_region(object_index) -> bounded Region
```

Точные public declarations:
[serialized.rs:101–143](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/serialized.rs#L101-L143)
и [223–238](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/serialized.rs#L223-L238).
В format22 `ObjectInfo.type_id` — type-index input, не class43. Нужны оба
class checks и проверенный `serialized_type_index`, затем lookup в `types`.

`old_type_hash: Option<[u8;16]>` читается в serialized type header
[1177–1227](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/serialized.rs#L1177-L1227)
до отдельной ветки `type_tree_enabled`:
[1242–1268](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/serialized.rs#L1242-L1268).
Поэтому отсутствие дерева не означает отсутствие hash. При отключённом дереве
`type_dependencies`/class-name metadata helper возвращает пустые/None значения;
это не дополнительное доказательство отсутствия всех зависимостей.
`is_stripped_type`, `ObjectInfo.stripped` и `type_tree_enabled` — разные поля.
В проверенных resources meshes `is_stripped_type=false`, хотя дерева нет.

Сохранять hash как 16 raw bytes или 32 lowercase hex digits, без GUID endian
перестановок и без утверждения о конкретном hash algorithm. Он не является
object SHA256, source-file SHA256 или C003 полным TypeTree fingerprint.

## Original evidence bridge: embedded tree → stripped resources

Агент №2 выполнил bounded original probes; автор записки независимо прочитал
их завершённые metadata outputs. Rust/Unity автор записки не запускал.

| Источник | Наблюдение |
| --- | --- |
| `Bundles/core.masterbundle` | 117317144 bytes, SHA256 `a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf` |
| Embedded serialized file | `CAB-13bab8a01683773dc7e9ece82d58bc7a`, class43 type,239 TypeTree nodes |
| C003 exact layout fingerprint | `b6dd59db0636cce1bf62d56151fb50f3a2fc52c26c8788e6cbcd097f22e296f4` |
| Embedded type old hash | `c18fd529f71dbfc0f9b3cdbfb98ea7cd` |
| `resources.assets:1815` | class43,36360 bytes, objectSHA `50498aa46cb0405891c3d509cb990057e27011801d13a449e7a2e2b21b465af4`; тот же old hash |
| `resources.assets:1818` | class43,18404 bytes, objectSHA `95be07548f01a4725bc9fe44f9fd0c415668b9056802bb95f6ec72793ac78872`; тот же old hash |
| Общий metadata context | Unity2022.3.62f3 /format22 /endian0 /platform19; `is_stripped_type=false`, `script_type_index=-1`, `script_id=None` |

Resources имеют `type_tree_enabled=false`; reference имеет embedded tree.
Равенство **old hash + exact metadata context** связывает две stripped Mesh
identities с independently audited tree. Оно не означает, что stripped файл
имеет полный fingerprint `b6dd…`: C003 fingerprint включает сами tree nodes,
строки и другие metadata. Gate не должен подставлять этот fingerprint во
входной файл или автоматически принимать hash, только что вычисленный из него.

Evidence artifacts только в own Agent2 outputs:

- `content-009-baseline-geometry.json`:1266 bytes,
  SHA256 `914717c89f96476473a02061d26c6a33de267caf4d1cd7e052d8dd389cd4abf5`.
- `content-009-layout-reference.json`:634 bytes,
  SHA256 `b14963efdaa94ccfb9892df0b631a446320b5a4ffe2cfd18e74b3d5299fbda12`.
  Reference log:26.56s/PASS, `source_unchanged=true`; numeric Mesh decode
  для этого reference probe не требовался.
- Историческая независимая опора — [CONTENT-003.md](CONTENT-003.md):4560 Mesh
  objects с этим layout; source validation head
  `770f63471edf4bab4601c6dc3a12669771fecc48d4fe324995fe48f963caf45c`.
  Новый reference probe дополнительно подтвердил old hash, отсутствовавший
  в старом receipt, и воспроизвёл прежний full layout fingerprint.

Resources baseline связан с source-file SHA256
`3e3f9f8bba584cee3ca231e7ae03b8ee76356a143849e295d852273c36d1e428`
и длиной64059360bytes; полный трёхфайловый fingerprint catalog сохранён в
[CONTENT-008.json](CONTENT-008.json). Pre/post source fingerprints и immutable
snapshots должны сохраняться в C009 integration.

## Raw field order для этого layout

Порядок подтверждён core read path
[mesh.rs:780–823](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/mesh.rs#L780-L823)
и существующим аудированным C003 layout. Ниже размеры относятся к source bytes,
не к Rust `size_of` structs. Все counted lengths — nonnegative **i32**, кроме
явно названных u32. Для каждой операции нужны checked offset/product и remaining
bytes до seek/read/allocation; неизвестные ветки не пропускаются догадкой.

| Порядок | Raw поля для2022.3.62f3/platform19 | Core anchors |
| ---: | --- | --- |
| 1 | UTF-8 `m_Name`:i32 length +bytes, align4 после непустой строки. На platform19 **нет** editor hide-flags/prefab PPtr prefix | `2120–2131`, `2597–2623` |
| 2 | SubMesh array:count,48-byte records: `firstByte:u32,indexCount:u32,topology:i32,baseVertex:u32,firstVertex:u32,vertexCount:u32,AABB:24bytes` | `990–1015` |
| 3 | Blend shapes: vertices array40bytes/record (3×vec3f32+u32); frames array (`u32,u32,bool,bool,align4`); channels array (`aligned string,u32,i32,i32`); full weights array f32 | `2134–2256` |
| 4 | Bind poses:count +16f32/64bytes per matrix; bone-name hashes:count+u32; `rootBoneNameHash:u32` | `2267–2300`, `795–799` |
| 5 | Bone AABBs:count×24bytes; variable bone-count weights:count×4bytes, present because version>=2019 | `799–801` |
| 6 | Mesh compression:u8; three readability flag bytes; align4 | `1050–1069` |
| 7 | `indexFormat:i32`:0→u16,1→u32; index-buffer byteLength:i32 +bytes; u16 buffer затем align4 | `1077–1106` |
| 8 | VertexData: `vertexCount:u32`; channelCount:i32; channel records4×u8 `[stream,offset,format,rawDimension]`; dataByteLength:i32 +resident bytes; align4 | `2331–2426` |
| 9 | CompressedMesh vectors в строгом порядке: vertices F,UV F,normals F,tangents F,weights I,normalSigns I,tangentSigns I,floatColors F,boneIndices I,triangles I; затем `UVInfo:u32` | `2429–2455` |
| 10 | AABB24bytes; usageFlags4bytes; cookingOptions4bytes (>=2022.1); convex collision bytes:count+data,align4; triangle collision bytes:count+data,align4; metrics8bytes | `1123–1145` |
| 11 | StreamInfo:align4,offset8bytes (core reads nonnegative i64 for>=2020),size:u32,path:aligned UTF-8 string | `1155–1174` |
| 12 | **Exact object end**. Standard2022 has no Tuanjie shared/virtual geometry flags and no Unity6000.2 MeshLodInfo tail | `1148–1151`, `1219–1229`, `2680–2688` |

Matrix values здесь обозначены **flat serialized order**, без неподтверждённой
замены на named row-major. `Mesh.rootBoneNameHash` — hash scalar, не renderer
`m_RootBone` PPtr. C009 не должен заполнять rootBone identity из него.
Три readability bytes core пропускает; raw reader должен сохранять их отдельно
и не выдавать source flags за runtime readability/наличие данных.

### Alignment и resident channels

Все outer align4 вычисляются от **`object.byte_start + relative_position`**,
а не от нулевого offset извлечённого массива:
[2640–2652](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/mesh.rs#L2640-L2652).
Если pure parser не получает base position, допустим узкий явный gate
`object.byte_start % 4 == 0`. Перед StreamInfo.offset требуется align4,
**не align8**. В format22 `object.byte_start` уже публично разрешён относительно
file data offset; повторно прибавлять header.data_offset нельзя.

В 2022 **нет** legacy `m_Skin` перед VertexData (`<2018.2` only,807–811)
и нет old current-vertex-channels scalar (`<2018` only,2332–2334).
Modern skin — channel12 weights/channel13 indices; presence этих descriptor
slots сохраняется отдельно от decoded padded/synthesized four-component skin:
[1878–1940](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/mesh.rs#L1878-L1940).

Core берёт `dimension=rawDimension & 0x0f`; raw byte сохраняется полностью,
а неподтверждённые high bits нельзя молча обрезать. Форматы2022:
0 Float32/4bytes,1 Float16/2,2 UNorm8/1,3 SNorm8/1,4 UNorm16/2,
5 SNorm16/2,6 UInt8/1,7 SInt8/1,8 UInt16/2,9 SInt16/2,
10 UInt32/4,11 SInt32/4 —
[2792–2845](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/mesh.rs#L2792-L2845).

Serialized stream array здесь отсутствует: stream strides/offsets вычисляются
по descriptors. В каждом stream активные channel offsets должны согласоваться
с порядком/размером components; streams имеют отдельное **16-byte alignment**
(constant16 и2357–2409), не outer object alignment. Required active-channel
endpoints должны помещаться в resident bytes; не придумывать обязательное
дополнение последнего buffer до16bytes сверх подтверждённого layout.

### Packed vectors и before-decoder proof

F vector: `items:u32,range:f32,start:f32,byteLength:i32,data,align4,
bitSize:u8,align4`; I vector — тот же порядок без range/start:
[2485–2514](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/mesh.rs#L2485-L2514).
NumItems — число scalar items, не bytes и не всегда vertex count.
Проверять независимо per-vector/aggregate counts, expanded bytes/work,
bitSize, checked required storage и packet boundaries до unpack. Empty
`items=0,bitSize=0` не равен огромному zero-bit vector. Даже если decoder
отвергнет active zero-bit representation как unsupported, count limit нужен
до любого expanded allocation; подмены на большой массив нулей нет.

Upstream
[PackedIntVector:153–171](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/packed_bits.rs#L153-L171)
и float path85–132 резервируют count до обнаружения недостатка bits.
Например, tiny packet с huge items/bitSize1/empty data не становится безопасным
от `maximum_compressed_data_bytes=0`. Raw preflight не вызывает unpack.
Unknown compression/streaming/layout и неизвестный tail возвращают Unsupported
до опасного callback; `baseVertex!=0` несовместим с текущим core decoder.
Непустой streaming path не разрешается этим resident slice; пустой path
требует offset=size=0. Pins C008 остаются отдельным guard после нового proof.

## Source-derived layout token и dependency boundary

Минимальный token, полученный Reader из public metadata, должен включать:
schema/dependency version, exact Unity version, format/endian/platform,
object+type class43, source-local type metadata index/context, raw old_type_hash,
`is_stripped_type=false,script_type_index=-1,script_id=None`, object alignment
и связь с source-file/object identities immutable snapshot. Неверифицируемые
metadata или hash вне audited context → Unsupported, без private offsets.
`type_tree_enabled=false` — наблюдённое свойство этих двух inputs, не общая
эквивалентность флагу stripped. Token описывает разрешённую serialization
shape; он не заверяет значения bytes и не заменяет bounds/shape validation.
Type indices принадлежат конкретному serialized file; их численное равенство
между reference core и resources не требуется и не заменяет class/hash join.

**Для C009 public API достаточно:** type metadata и bounded object Region
уже доступны. Upstream/vendor patch для чтения old hash не требуется.
Для общего reusable API полезен минимальный lead-owned prerequisite:
non-decoding `MeshHeaderEvidence` с raw flags/descriptors/counts/byte ranges,
source format/token и packed-count/required-bits/expanded-work preflight
до decode. Не экспортировать guessed private struct layout, не расширять
версии автоматически. Raw presence и decoded projection должны оставаться
разными представлениями; rootBone/animation evaluation этим не закрываются.

## Закреплённые reader sources и границы результата

`unity-rs-core =0.6.3`, Cargo checksum
`b2d3180d1f555f0b76bc8e4b5419f3e6b7394256f83ae542004de87c4885cf8c`;
package VCS pin `bc6e2a78f60d93d6e21b9445171fb431dff18c30`.
Raw source hashes и Git blob IDs независимо сверены с этим pinned GitHub tree:

| Source в `crates/unity-rs-core/src/` | Bytes | SHA256 | Git blob SHA1 |
| --- | ---: | --- | --- |
| `mesh.rs` | 178891 | `987db172af25fcfefdcbe6aee49e539e088993372552447a8b50a60a087c3922` | `f7eee6a29ad9605c1b87e581c0a3418a8e44141b` |
| `packed_bits.rs` | 9352 | `08f267d6b8429d6d3f854b2c4262590bed1c0cfe2362cf8175bcf64ded18b9e4` | `5ad65bd54903a9c62067bd69e58013e96cd48e63` |
| `serialized.rs` | 95230 | `db71e50ac0b94a62e94c4ff5d5c7e5756b1e2c834977f2ae81504892cd9ea06a` | `d4c77c60f49c7688f00976bff37f83e0bcfa65da` |

Dependency лицензируется MIT; Cargo/registry files не менялись. Происхождение
SDK и notices сохраняется по [CONTENT-008-SDK.md](CONTENT-008-SDK.md).
В Git — только эта техническая записка, без original TypeTree/raw/numeric dumps.
Автор не запускал Rust builds/tests/Unity и не менял source installation/SDK.
Повторные original C009 imports, raw flags/counts двух meshes и callback tests
будут отдельным implementation proof; совпадение metadata token не выдаётся
за выполнение этих проверок или за полную runtime compatibility.
