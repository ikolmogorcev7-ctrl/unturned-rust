# CONTENT-009 — контракт bounded raw Mesh preflight

Task: CONTENT-009, агент №2, `codex/agent-2-content`. База:
`40b5cb19de211301a79f7325bec31db36adb0a9fde892fa2242638f22c3df553`.
Rust head завершённого original proof:
`4ef8e20c2ec9d16beede34a95be8195f188eab87bc0269e9218648a564783a04`.
Финальные head, команды, original receipt и результаты общих проверок ведутся
в [STATUS.md](STATUS.md). Эта записка фиксирует контракт, а не приёмку runtime.

## API и порядок допуска decoder

Все новые API находятся в `native_assets::bundle::character`:

| API | Результат и граница |
| --- | --- |
| `raw_mesh::validate_layout(RawMeshLayout)` | Проверяет public source metadata до чтения/выделения raw object. Не аутентифицирует bytes. |
| `raw_mesh::preflight_bytes(bytes, layout, limits)` | Чистый bounded parser, возвращает `RawMeshEvidence`; не вызывает core decoder/unpack. |
| `preflight::preflight_bound_object(bytes, identity, layout, limits)` | Проверяет размер, class43, bounded identity и SHA256 bytes; возвращает `BoundMeshPreflight { object, raw }`. |
| `audit_original_character_preflight(root, scratch)` | Новый companion `CharacterMeshPreflightAudit { character, mesh_preflights, preflight_source_bytes, ... }`; прежняя C008 projection сохраняется в `character`. |
| `write_original_character_preflight(root, scratch, output)` | Пишет companion через create-new вне source root, с лимитом полного отчёта32MiB. |

Прежние `audit_original_character` / `write_original_character_audit` сохраняют
тип результата C008, проходя новый guarded import. `RawMeshLimits` можно
уменьшать; превышение hard caps самим набором limits отклоняется.
Ошибки raw API разделены на `Invalid`, `Budget`, `Unsupported`.

Production dispatch допускает callback `read_mesh` только после raw validation
и независимого C008 SHA256+size guard. До raw capture проверяется тот же pin;
после проверки bytes он проверяется ещё раз перед callback. Pure preflight
успешного synthetic объекта не даёт разрешения вызвать decoder.
Сохраняются только два object pins:

- 36360 bytes: `50498aa46cb0405891c3d509cb990057e27011801d13a449e7a2e2b21b465af4`;
- 18404 bytes: `95be07548f01a4725bc9fe44f9fd0c415668b9056802bb95f6ec72793ac78872`.

Повторная авторизация одного выбранного Mesh отклоняется; выбор ограничен
двумя meshes. Companion сохраняет отдельные raw evidence, decoder-call count
и digest decoded geometry. Он не вводит shared cache/renderer DTO.

## Привязка к тем же неизменяемым байтам

Три source fingerprints снимаются с оригиналов, затем файлы копируются только
в собственный Agent2 scratch с exact-length/EOF/SHA256 проверками. Перед
любым freeze allocation суммарный размер трёх файлов проверяется по128MiB.
`frozen_source::freeze` повторно проверяет SHA256 именно считанного `Vec<u8>`
и удерживает его в закрытом `Frozen(Vec<u8>)`, реализующем публичный
`unity_rs_core::source::Source`. `Region::new(Arc::new(Frozen(...)), ...)`
не требует замены private fields или дополнительной whole-buffer копии.
`read_exact_at` проверяет offset/range; изменяемого доступа к bytes нет.

Metadata, object identity hash, raw object capture/preflight и core decoder
читают регионы одного frozen source. Raw capture дополнительно сверяется
с object SHA256. Это связывает проверенное содержимое с decoder input;
изменение оригинала либо scratch-файла после freeze не изменяет этот input.
Финальные source fingerprints также сравниваются с начальными. Scratch и
выходной report проверяются вне installation; оригиналы и SDK только читаются.

Объём трёх установленных источников — **65 317 564 logical source bytes**
(около62.29MiB). Это дополнительное удерживаемое содержимое, не измерение RSS,
общего пика памяти, объёма metadata или стоимости decoder allocations.

## Подтверждённый layout и bounded resident slice

Gate: Unity`2022.3.62f3`, serialized22, endian0, platform19, object/type class43,
`is_stripped_type=false`, script index−1/no script ID, object alignment4 и
public `old_type_hash=c18fd529f71dbfc0f9b3cdbfb98ea7cd`.
Hash независимо сопоставлен с239-node TypeTree из original core.masterbundle,
fingerprint `b6dd59db0636cce1bf62d56151fb50f3a2fc52c26c8788e6cbcd097f22e296f4`.
Отключённый TypeTree resources не выдаётся за присутствующее дерево.
Source hashes, pinned reader anchors, byte order/alignment и различия metadata
описаны в [CONTENT-009-LAYOUT.md](CONTENT-009-LAYOUT.md).

Parser читает имя, submeshes, blend/skin auxiliary counts, bind poses/bone
hashes, compression/readability flags, indices, channel descriptors/resident
streams, все десять packed headers и tail. Counts/products/offsets/remaining
проверяются до соответствующих seek/read/allocation. Packed NumItems,
expanded bytes и минимальная работа ограничиваются до пропуска payload;
после BitSize проверяются required bits/storage и aggregate work. Huge count
не становится допустимым при BitSize0. Unpack не выполняется.

Поддержан resident slice с compression0, пустыми packed payloads/UVInfo,
triangle topology/baseVertex0, без blend-shape/variable-skin data и внешнего
streaming. Пустой stream path требует offset=size0. Неизвестные layout,
compression, active formats и trailing data не проходят к decoder.
Проверяются align16 stream offsets, channel dimensions/offsets/stride/endpoints,
skin dimension high bits, index ranges, finite weights и bone-index bounds.
Raw flags сохраняются без подмены effective runtime state.

Основные hard caps: object4MiB; strings1024 bytes/64KiB aggregate;
32 submeshes; 50000 vertices; 150000 source/output indices, включая сумму
alias ranges; 256 bones; 16 channels; 200000 array/packed items;
auxiliary256KiB; resident data4MiB; planned decoded bytes8MiB;
aggregate work1000000. Work включает source scans и размножение submesh
output indices. Отдельно ограничены source freeze128MiB, raw capture8MiB
для двух meshes и полный serialized companion32MiB. Это логические budgets,
не общий process-memory bound.

## Raw presence, projection и незакрытые зависимости

`RawSkinPresence` хранит наличие weights/indices, raw dimension byte,
число компонентов и scalar counts отдельно. Legacy skin block в этом layout
не сериализуется. Эти факты не выводятся из результата core, который может
дополнять channels либо синтезировать weight1. C008 decoded skin evidence
остаётся отдельной projection; raw success не доказывает её полную parity.
`projection_status` остаётся явным unverified для padding/synthesis/palette join.
`root_bone_name_hash` не подменяет renderer rootBone PPtr. RootBone availability,
bind-space/runtime skinning и animation evaluation этим этапом не закрываются;
SDK Spine и palette slot0 не используются как guessed замены.

`unity-rs-core =0.6.3` (MIT, VCS pin и SHA в layout note) не изменён.
Для этой ограниченной serialization shape достаточно public metadata/Region;
private API patch, vendor fork и новые зависимости не понадобились.
Будущее минимальное предложение ведущему: upstream non-decoding Mesh header
evidence с source token, raw descriptors/presence/ranges и packed
count/storage/expanded-work checks **до** decoder reserve/unpack. Raw и
projected skin API должны оставаться раздельными; source renderer rootBone
нуждается в отдельном public bounded reader/DTO. Расширение layouts требует
собственного evidence и не снимает pins автоматически.

## Проверки и передача

По выполненному агентом №2 targeted run: **69 PASS /1 ignored /0 failures**,
из них34 новых CONTENT009 tests и35 существующих C008 regressions.
Проверяются corrupted raw counts с пересчитанным valid source hash,
truncation/overflow/packet boundaries/huge zero-bit counts, weights/indices,
alias output work, отказ до decoder callback, независимые pins, freeze
immutability и aggregate budget до открытия/выделения источника.
Независимый read-only review последнего кода новых critical gaps не обнаружил;
автор этой записки сборки и тесты не запускал.

Final original PASS9.59s: два новых импорта, source fingerprints сохранены;
совместимые C008 output bytes и оба geometry digests совпали с baseline.
Независимо проверены `content-009-final-v1.json` / `-v2.json`: побайтно равны,
352704 bytes каждый, SHA256
`d4d972009933ae26ceee7eecaaaebaa47bed67ded47cde705634bac841f15b4e`.
`character` сравнен через Node JSON.parse с accepted C008 report
(307170 bytes, SHA256 `fb40732b0ee7ae430a26100608036acd679bbee2f0fe3475c0e0a8b2cf52e47e`):
полное равенство данных; формальный original test также проверил C008 output
bytes. Сохранены30 nodes и6 legacy projection/rootBone/animation blockers.
Identity, decoded counts и geometry digests обоих meshes отдельно совпали
с pre-C009 baseline. Raw capture составляет54764 bytes; три источника —
65317564 bytes с прежними fingerprints.

| Mesh | Raw vertices/indices | Raw weights/indices components | Readability/keep flags |
| --- | --- | --- | --- |
| resources.assets:1815 | 464 /1464 | 2 /2; scalar counts928/928 | [1,0,0] |
| resources.assets:1818 | 188 /366 | 4 /4; scalar counts752/752 | [1,1,1] |

Weights channel12: Float32(format0), indices channel13: UInt32(format10), stream2.
Model_0 stream offsets/strides:0/40,18560/12,24128/16; resident31552bytes.
Model_1:0/40,7520/12,9776/32; resident15792bytes. Источники имеют indexFormat0,
16bindposes/16boneAABBs, variable weights0, meshCompression0, все packed packets
empty и streaming offset/size/path0/0/empty. Raw legacy m_Skin block отсутствует
по подтверждённому2022layout; padding двух components до четырёх — поведение
projection, не исходное присутствие ещё двух weights/indices.

Final prefix/report hashes, workspace/fmt/Clippy/release/CI и точные heads
записываются после завершения проверок в [STATUS.md](STATUS.md) и receipt.
В Git входят code/tests/metadata notes; raw source, numeric assets, PCM,
snapshots и reports с исходными payloads не публикуются.
