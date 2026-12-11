# CONTENT-008: контракт ограниченного character audit

Task: CONTENT-008. База `58f7bf7b5e1a3b274475b69a9151ce8644723edadd54b9a315d7e4e78ef031a7`.
SDK pin `c8f74c43e229e0510f246b17c0650c050ae0d203`.
Точные SDK paths, anchors, 23 source hashes, clothing selection и предложение
native DTO — [CONTENT-008-SDK.md](CONTENT-008-SDK.md).
Итоговые head/команды/результаты проверок ведёт [STATUS.md](STATUS.md).

## API и фиксированный slice

`bundle::character` предоставляет отдельные callable APIs:

- `audit_original_character(root, scratch) -> Result<CharacterAudit, String>`:
  bounded read-only аудит, без публикации файлов.
- `write_original_character_audit(root, scratch, output)`: тот же аудит и
  create-new metadata JSON вне source installation; перезапись запрещена.
- `hierarchy::validate_hierarchy`, `skin::{audit_skin,audit_decoded_skin}` и
  `animation::{audit_animation,audit_parsed_animation}` — отдельные проверки
  source/parsed evidence; их успешный вызов не означает runtime decoding parity.

ResourceManager разрешает exact normalized `characters/player_client` в
GameObject class1. Из его root-direct **единственного `Third`** выбираются
direct `Model_0` и `Model_1`, каждый с ровно одним SkinnedMeshRenderer137.
На Third требуется один legacy Animation111; metadata читается только для
двух clip slots: ordinal0 `Idle_Stand`, ordinal3 `Move_Walk`.
Actual clip name и legacy flag проверяются отдельно от SDK expectation.
Остальные clip references сохраняются с ordinals/diagnostics без декодирования.
Это два body LOD meshes; полный wardrobe, first-person и inspect rigs сюда
не входят. Runtime shirt overrides и процедурная поза не применяются.

`CharacterIdentity` содержит serialized-file name, полный signed pathID как
строку, class, object byte count и SHA256. Иерархия сохраняет ordered children,
parent/child ordinal, Transform и GameObject identities, raw Unity local TRS.
Importer проверяет component membership/owner, точное равенство child Transform
из `m_Children` уникальному Transform в child GO, обратный `m_Father`, классы,
дубликаты и циклы. Palette slot связывается с конкретным Transform node;
bind-pose count и индексы сопоставляются с palette, не с сортировкой bone names.

## Snapshots и защита fixed-layout mesh decoder

Перед разбором три source files fingerprint-ятся, затем потоково копируются
в собственный scratch: точная длина, SHA256 и EOF сверяются с fingerprints.
`CharacterSource` удерживает snapshots до завершения чтения; parser Regions,
object hashing и decoder используют одни snapshot bytes. Оригиналы повторно
fingerprint-ятся до возврата отчёта. Это устраняет смену original bytes между
проверкой object hash и fixed-layout decode.

Для stripped Mesh разрешены только class43 и две точные пары:

| Object bytes | SHA256 |
| ---: | --- |
| 36360 | `50498aa46cb0405891c3d509cb990057e27011801d13a449e7a2e2b21b465af4` |
| 18404 | `95be07548f01a4725bc9fe44f9fd0c415668b9056802bb95f6ec72793ac78872` |

`require_pinned_skin` выполняется до `unity-rs-core::mesh::read_mesh`.
Неизвестный stripped payload остаётся explicit unsupported **до decoder**.
Это узкое разрешение проверенного original slice, не универсальная поддержка
новых meshes/Workshop. TypeTree branch использует bounded source audit без
вызова packed geometry decoder.

Причина guard — upstream `unity-rs-core =0.6.3`, Cargo checksum
`b2d3180d1f555f0b76bc8e4b5419f3e6b7394256f83ae542004de87c4885cf8c`,
VCS pin `bc6e2a78f60d93d6e21b9445171fb431dff18c30`:

- [mesh.rs:2485–2514](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/mesh.rs#L2485-L2514)
  читает packed item count отдельно от payload byte count.
- [packed_bits.rs:153–171](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/packed_bits.rs#L153-L171)
  резервирует `item_count` до чтения первых bits; float path аналогичен на
  [85–132](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/packed_bits.rs#L85-L132).
- Vertices unpack предшествует vertex limit
  [mesh.rs:283–295](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/mesh.rs#L283-L295),
  triangles unpack — index limit на
  [1262–1279](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/mesh.rs#L1262-L1279).

Поэтому `maximum_compressed_data_bytes=0` само по себе не защищает от огромного
`m_NumItems` с `bitSize=1` и пустым payload. Existing C003 preflight требует
TypeTree; его ошибку нельзя игнорировать, продолжая decode stripped input.
Все три указанных upstream files независимо сверены с exact VCS blob IDs.

## Raw evidence, численные проекции и незакрытые зависимости

TypeTree skin audit сохраняет source dimensions/counts, named `e00..e33`
bind matrices и four-influence records, проверяет finite/non-singular matrices,
индексы/weights/sums и budgets. Missing/invalid/unsupported остаются явными;
clamp, renormalize, name remap и identity fallback не применяются.

Installed meshes этого slice не имеют TypeTree. Secondary
`audit_decoded_skin` сохраняет доступные численные данные core, но его source
`DecodedLibraryUnverifiedPresence` и итоговый **Unsupported** обязательны:
core может padding-ить отсутствующие influence components или синтезировать
index-only weight1. Корректные численные суммы не доказывают исходную dimension,
presence или encoding. Bind matrix flat serialized order отмечается отдельно
от TypeTree named row-major representation; native Z conversion не выполнена.

Installed `rootBone` остаётся unavailable: upstream typed
[SkinnedMeshRenderer:87–97](https://github.com/seiunx-dev/unity-rs/blob/bc6e2a78f60d93d6e21b9445171fb431dff18c30/crates/unity-rs-core/src/renderer.rs#L87-L97)
не предоставляет это поле, а reader заканчивает known prefix после
blend-shape weights; trailing byte count сохраняется. Palette slot0 не
подставляется вместо rootBone. SDK YAML показывает Spine как rootBone,
но это не installed serialized identity и не ancestor всех hips/legs.

Animation audit сохраняет legacy/compression/sample-rate/explicit time range,
типы и counts кривых, source binding paths/hashes, PPtr references и сведения
о packed/streamed Regions. Он не вычисляет pose, mixing, interpolation,
root motion или процедурное переподчинение. `decoded_animation=false`;
неподдержанные compressed/muscle/streamed данные не становятся пустым clip.

Минимальный prerequisite ведущему для общего переноса:

1. Upstream read-only Mesh header/channel exposure: exact declared vertex
   count, raw skin channel presence/dimension/format/stream/offset, influence
   encoding и bind-pose storage, до padding/decode. Поддержка variable weights
   должна быть явной, без усечения до четырёх влияний.
2. Packed **item-count / required-bits / decoded-size / aggregate** preflight
   до reserve/unpack для всех packed channels. После этого отдельно расширять
   поддержанный layout вместо автоматического пополнения object hash pins.
3. Version-gated typed rootBone PPtr/status и renderer trailing/layout evidence;
   source scope и ordered rig/palette/bind spaces должны войти в согласованный
   общий DTO. Native reflection Z выполняется один раз; immutable asset
   generation/instance pose/reload и editor references согласуются с ведущим.

Новых зависимостей и изменений shared cache/engine/renderer DTO здесь нет.
Dependency `unity-rs-core` остаётся `=0.6.3`; её файлы не патчились.

## Bounds и original proof

Hard layout gate: Unity `2022.3.62f3`, serialized format22, little endian,
Windows platform19. Source paths проходят checked-input/reparse guards,
scratch/output находятся вне installation. Snapshots: до128 MiB каждый,
ровно три файла. Graph: до256 nodes, depth64, component entries64/GO,
children256/Transform; identity cache1024. Scene object до64 KiB.
Source typed/tree reads: 4 MiB/object и16 MiB aggregate; object hashes32 MiB
aggregate; per-TypeTree materialized cap32 MiB. Mesh: 50000 vertices,
150000 indices,256 bones,4 influences, decoded numeric8 MiB. Clip:512 curves,
16384 keyframes,4096 retained refs, packed4 MiB, metadata2 MiB.
Полный pretty-JSON envelope32 MiB проверяется callable API и publication writer.
Это logical/work/serialized bounds, не гарантия RSS или peak allocator usage.

Final original opt-in на `225c47bb6d73168a33487d75f0ad9088e639747c284021f66a43c612a59a114f`
после snapshot/hash guards PASS: два импорта с проверкой источников,
`outputs/content-008-final-v1.json` и `v2.json` побайтно совпали:
**307170 bytes**, SHA256
`fb40732b0ee7ae430a26100608036acd679bbee2f0fe3475c0e0a8b2cf52e47e`.
Opt-in проверяет реальные counts/names/rate/length/palette и ожидаемые Unsupported,
а не только наличие файлов. Полный numeric skin/bind payload остаётся на D;
[CONTENT-008.json](CONTENT-008.json) содержит только metadata receipt.
| Наблюдение | Результат |
| --- | --- |
| Ordered source hierarchy | 30 nodes |
| `Model_0` mesh | `resources.assets:1815`,464 vertices,16 bind poses/16 palette slots |
| `Model_1` mesh | `resources.assets:1818`,188 vertices,16 bind poses/16 palette slots |
| Selected clips | `resources.assets:1953 Idle_Stand` и `:1954 Move_Walk`; legacy true,30 Hz, explicit length1s каждый |
| Незакрытые данные | 2 raw-skin-presence blockers,2 rootBone unavailable,2 animation-evaluation blockers (compressed flags false); runtime parity не заявлена |

Три source fingerprints final run:
`resources.assets`64059360bytes/SHA`3e3f9f8bba584cee3ca231e7ae03b8ee76356a143849e295d852273c36d1e428`;
`globalgamemanagers.assets`910192bytes/SHA`a18c9b90400b6b6d9594052daa9ce6630f36dcfbf005c73afc104fd540ba31ed`;
`globalgamemanagers`348012bytes/SHA`2b78cacda8fb7639a942d6c3f533d53dd9f32697bb99e21aae0e0864e48d8b85`.
В отчёте отмечена pre/post source preservation; поле `source_version` остаётся
`installed-version-unverified`.

Новые 35 character tests и отдельно workspace regressions выполнены после guards.
Точные команды/числа, release/no-default и final-head CI записываются в
[STATUS.md](STATUS.md), receipt и новом draft PR. Старые неизменённые проверки
не подменяют character proof. Runtime/GPU skinning здесь не подключён.
Raw meshes/clips/textures/SDK payload не коммитятся; SDK license и third-party
notices сохраняются по evidence note.
