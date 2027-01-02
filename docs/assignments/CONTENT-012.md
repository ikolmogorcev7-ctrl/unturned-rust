> Архив: принято через INT012, sourcec0b41d5d/treebb77cd06.
> CONTENT012/PR24 и GPU013/PR25 завершены; не повторять.
> Новые назначения: CONTENT-013.md и GPU-014.md.
> Приёмка: ../reports/2026-12-12-integration-12.json.

# CONTENT-012 — retained original skinned geometry и authored influence components

Статус: назначено после принятого INT011 (CONTENT011/PR23, GPU012/PR22).
Начать от exact опубликованного foundation SHA, содержащего это назначение и policy.
Не повторять CONTENT011/его102 curves и832 keys; завершённый PR не переиспользовать.
Новый draft PR в `codex/native-foundation`, отдельная строка `Task: CONTENT-012`.

№2: `D:\UnturnedRust\worktrees\agent-2-content\unturned-rust`,
`codex/agent-2-content`. Assigned base — точный опубликованный foundation SHA,
содержащий принятый CONTENT011 и это назначение; записать до изменений.
Worker C011 head `41b1c8261ac15a2b72a66c9eecbb922ef27e1f3be677850ac2936988855c35a0`
— исторический implementation input, не замена будущему assigned base.
Прочитать AGENTS/TASKS/DEPENDENCIES/ARCHITECTURE, текущую STATUS, C009/C010/C011
notes/receipts и NativeRig contract. Проверить branch/dirty/exact heads/PR;
сохранить свои изменения и синхронизировать чистую ветку только разрешённым ff-only.
Без reset/rebase/force/self-merge и изменений чужих checkouts. Все outputs/cache/
temp/target только own Agent2 runtime на D через `tools/dev.ps1 -Agent 2`.
Steam/SDK read-only; Unity/CLR/vendor/private-core patch не вводить.

## Результат и граница

Callable immutable owned `SourceSkinnedMesh` для двух existing pinned Mesh:
source mesh-local positions, normals, tangents, все доступные UV/color channels,
indices/submesh facts с authored presence/dimensions/format provenance и точные
authored skin components2/4. Новые payload arrays без Serialize/Deserialize,
public mutable fields/interior mutability и неограниченного Clone.
Только shared getters и bounded metadata report; исходные numeric arrays вне Git.

Это source-only geometry bridge для следующего lead B2. Root связывает данные с
SourceRig по полным mesh/renderer identities и generation, затем отдельно решает
native conversion/runtime identity/frame/math. Готовый native cache/DTO/loader,
проверенный renderer frame и B2 implementation НЕ являются prerequisite задания.
Не менять engine/client/renderer/cache или добавлять assets→engine runtime dependency.
Не реализовывать evaluator/animation, native reflection/UV flip, world transform,
normal/tangent deformation, material/texture binding, LOD merging, mesh welding,
index optimization/vertex reorder, weight clamp/normalization или pose fitting.
Source geometry готовность не равна original render/animation/frame readiness.

## Проверенные исходные данные

| Source Mesh / renderer | Object bytes | Exact object SHA256 | Vertices / indices | Existing geometry digest |
| --- | ---: | --- | --- | --- |
| `resources.assets:1815` / renderer3516 | 36360 | `50498aa46cb0405891c3d509cb990057e27011801d13a449e7a2e2b21b465af4` | 464 /1464 | `3faab38385093b294c5ab72f574f27071969106599125c3245fa97d77a7d6c52` |
| `resources.assets:1818` / renderer3506 | 18404 | `95be07548f01a4725bc9fe44f9fd0c415668b9056802bb95f6ec72793ac78872` | 188 /366 | `ec752fb1d5639844e52ac94272ed5552de562347802f8abffc0601c43d2737dc` |

Суммарно652 vertices/1830 decoded indices, raw objects54764 B. Оба имеют16 binds,
один submesh ordinal0, topology0/triangles, baseVertex0, firstByte0/firstVertex0,
source indexFormat0. Это metadata expectations, не hardcoded replacement payload.
Все geometry values по-прежнему должны быть прочитаны public decoder после guards.

Class43: Unity2022.3.62f3/format22/LE/platform19/unstripped/scriptIndex-1/noScriptId,
old_type_hash `c18fd529f71dbfc0f9b3cdbfb98ea7cd`; существующий239-node layout proof
`b6dd59db0636cce1bf62d56151fb50f3a2fc52c26c8788e6cbcd097f22e296f4`.
Существующие preflight/independent exact pins остаются обязательными.
Оба Mesh: compression0, все packed item counts0, external stream size0,
variable weights0, serialized legacy skin отсутствует.

Observed resident channels одинаковы, кроме skin dimensions:

| Channel | Meaning | Format / raw dimension | Stream / offset |
| --- | --- | --- | --- |
| 0 | Position | Float32=0 /3 | stream0 /0 |
| 1 | Normal | Float32=0 /3 | stream0 /12 |
| 2 | Tangent | Float32=0 /4 | stream0 /24 |
| 3 | Color | UNorm8=2 /4 | stream1 /0 |
| 4 | UV0 | Float32=0 /2 | stream1 /4 |
| 12 | Weights | Float32=0 /N | stream2 /0 |
| 13 | Palette indices | UInt32=10 /N | stream2 /8 дляN2, /16 дляN4 |

UV1..7 отсутствуют. Stream0 stride40, stream1 stride12; skin stream2 stride16/N2
или32/N4. Mesh1815 N2:928 weight+928 index scalars; Mesh1818 N4:752+752.
Всего1680 source weight scalars +1680 indices =13440 B при u32-bit/u32 хранении.
Raw dimension high bits у admitted source отсутствуют.

Accepted compatibility baselines (canonical typed bytes + один newline):

| Projection | Bytes | SHA256 |
| --- | ---: | --- |
| C008 | 307170 | `fb40732b0ee7ae430a26100608036acd679bbee2f0fe3475c0e0a8b2cf52e47e` |
| C009 | 352704 | `d4d972009933ae26ceee7eecaaaebaa47bed67ded47cde705634bac841f15b4e` |
| C010 | 390961 | `7450b1d5f2ff90d26cb3bb1666090906e6e9abf28ff1da0c38933dde14777762` |
| C011 metadata view | 239365 | `610ade2c0e5767a565d51b0168797666bdbd09f3cdbc906c34a5551e11d6286f` |

Файлы baselines передаются явно через UNTURNED_C008/C009/C010/C011_BASELINE_REPORT
(каждая переменная отдельная); новый prefix — UNTURNED_CHARACTER_GEOMETRY_PREFIX.

Pinned public `unity-rs-core =0.6.3`, MIT, VCS
`bc6e2a78f60d93d6e21b9445171fb431dff18c30`;
`src/mesh.rs`178891B/SHA
`987db172af25fcfefdcbe6aee49e539e088993372552447a8b50a60a087c3922`.
Public `read_mesh_geometry` возвращает `MeshGeometry { mesh, channels }`:
Mesh base плюс tangents/colors/full-dimensional UV0..7. Нужный API уже существует,
новый binary Mesh/channel/packed decoder не нужен. Source notices сохранить.

## Разрешённый узкий helper reuse, без скрытого root prerequisite

Предпочтительно вызвать существующий generic `preflight::before_decoder` с
callback `unity_rs_core::mesh::read_mesh_geometry` для resident source на том же
FrozenSource file/object. Helper уже связывает raw SHA/layout/preflight И
independent exact pins перед callback и поддерживает произвольный return type.
`preflight_bound_object` сам по себе decoder authorization не даёт.

В рамках CONTENT012 явно разрешена ОДНА правка `character/preflight.rs`:
`fn before_decoder<T>` → `pub(super) fn before_decoder<T>`.
Body, signature/arguments/result, pin checks, early guards, counters и прежние
call sites НЕ менять. Это внутреннее visibility расширение; отдельного готового
root Rust API/нового prerequisite PR не требуется. Ведущий заранее включает путь
в policy и проверяет точный hunk. Не менять текущий INT011 ради будущего задания.
Не дублировать guard sequence в geometry module и не расширять decoder pins.

Альтернатива nested child of preflight технически возможна, но не требуется:
обычный `character/geometry.rs` с этим узким reuse проще и сохраняет понятный API.
Если нужны другие изменения shared helpers — точное предложение ведущему ДО них.

## 1. Source admission и ownership

Новый entrypoint/companion использует те же private immutable FrozenSource
Regions, metadata и Reader source identities, что accepted import. Проверить
metadata/context/byte caps до object capture; полный SHA/raw preflight/exact pins
до нового decoder callback. Gate и decoder должны читать тот же immutable object,
не повторно открытый mutable original/scratch file. Source_IO/create-new правила прежние.

Выбирать два Mesh через фактические skin.renderer→mesh references accepted
character selection; полные renderer/mesh identities, source graph generation и
ordered palettes сверить с C010/C011. Pins — только admission, не lookup по имени.
Не связывать разные arrays по случайному одинаковому ordinal; duplicates/missing/
wrong-class/out-of-scope/hash/size/layout mismatch дают явный отказ.
Ни bbox, rootBone/name hash, mesh name, Model_N и palette slot0 не заменяют identity.
Не объединять Model_0/Model_1 в одну mesh/LOD или общий vertex buffer.

Legacy C008/C009/C010/C011 entrypoints/output/limits/counters/limitations остаются
прежними. Новый geometry pass имеет отдельные counters и разрешение максимум двух
дополнительных `read_mesh_geometry` calls; старые legacy Mesh reads учитываются
отдельно, не объявлять всего два decoder calls для полного combined import.
Обработка sequential, до публикации проверены ОБА Mesh. Ошибка второго не оставляет
успешный частичный result/report. Thin import assembly может переиспользовать
существующую C011 orchestration, но не переписывает source parsers/selection rules.

## 2. Retained geometry и attributes

После public decoder проверить pathID, vertex/submesh/index/bind counts и source
identity against bound preflight; вычислить существующий
`projection::geometry_sha256(&geometry.mesh)` ДО перемещения arrays и сравнить с
accepted C009 digest того же полного mesh identity. Старый digest не переопределять:
для нового полного attribute payload нужен отдельный versioned fingerprint.

Перемещать owned arrays в private source result без лишних full clones; сохранять
vertex order, seams/duplicates, mesh-local Unity coordinates и signed-zero bits.
Attribute presence устанавливается из raw channel descriptors И decoder result,
не по отсутствию ненулевых values. Absent отличается от present-with-zero-data;
длина present attribute обязана равняться V×dimension. Сохранить dimension,
raw format/stream/offset/dimension bits и явно названное decoded representation.
UV0 authoritative full-dimensional channel; не подменять его усечённым legacy
`Mesh::uv0`. Проверить согласованность legacy projection; учитывать его transient copy.
UV1..7 не терять молча: retained present supported channel либо explicit Unsupported.

Color format2 — source UNorm8. Public decoder выдаёт его нормализованные floating
values; это format decoding, не gamma/color-space conversion и не byte-identical
UNorm8 storage. Сохранить original format и decoded f32 bits; не объявлять их
исходными color bytes. Нормали/тангенты не нормализовать и не реконструировать;
UV V/tangent handedness не отражать, color components/default alpha не добавлять.
Нельзя использовать preview cache fallback UV=[0,0], white color или face normals.

Начальный admitted profile — только показанные resident layouts/форматы и exact
два Mesh. Unknown extra channels/dimensions/formats/topology/baseVertex, nonempty
packed/compressed/blend-shape/streamed/variable representation — explicit Unsupported
до usable source result; не писать новый unpacker. Nonfinite positions/attributes
дают explicit Invalid/Unsupported без repair; finite nonunit directions/необычный
handedness сохраняются с диагностикой, не получают native/render-ready claim.

Indices хранить в public-decoder u32 representation с source indexFormat и raw
submesh facts: ordinal, topology, baseVertex, firstByte/indexCount/firstVertex/
vertexCount, отдельные ordered indices каждого submesh. Не remap/rebase/retriangulate
и не применять winding reflection. Для known profile source triangles/baseVertex0
должны совпасть с decoded counts/ranges; unknown topology не угадывать.
Material references/bindings остаются отдельным будущим join, не material0 fallback.

## 3. Authored N2/N4 influences без нового decoder

Feasible exact slice: raw channels12/13 ОБА присутствуют, равный N∈{2,4}, raw high
bits0, formats Float32=0/UInt32=10, validated resident streams/offsets/stride;
legacy serialized skin=false, variable weights0, packed/compression/streaming пусты.
Public core `decode_skin_vertex` начинает с4 нулей и прямо копирует первыеN values,
без normalization/reorder. Index-only weight1 synthesis требует missing weights +
indexdimension1 и не принадлежит admitted profile. Это закрепить source anchors/tests.

Проверить `Mesh.skin=Some`, records=V; сохранить только первыеN элементов каждого
record vertex-major как weight u32 bits и index u32, всего V×N каждого массива.
ДляN2 проверить decoded slots2/3 равными canonical +0 weight bits/index0, затем
НЕ включать их в source arrays/count/fingerprint. Любое отклонение — отказ.
Не выдавать fixed4 `MeshBoneWeight`/старый padded SkinAudit за authored4.
Никаких sort/merge duplicate bone slots, clamp/normalize, omitted weight synthesis.
Source N/raw descriptors/palette slot order входят в fingerprint и metadata.

C009 raw guard отвергает ЛЮБОЙ source index≥bind_count, включая weight0.
Это правило сохранить: native kernel zero-weight sentinel allowance НЕ разрешает
ослабить source admission. Старый SkinAudit Unsupported/projection semantics прежние;
C012 добавляет новое доказательство, не меняет задним числом C008 evidence.
Сумму weights старый raw preflight не проверяет: это отдельная проверка старого
SkinAudit с Invalid/diagnostics. Для нового usable influence status явно проверить
sum первыхN transmitted f32 в f64 с abs(sum-1)≤1e-4; zero/nonunit sum диагностировать,
не нормализовать и не называть его прежним raw preflight rejection.

General Float16/normalized/packed weights либо иной skin route через decoded fixed4
не объявлять lossless source bits. Public raw component accessors отсутствуют;
не копировать private Channel/VertexData/component_bytes reader. Если safe admitted
prefix не подтверждается source/code/fixtures, сохранить только geometry/attributes
с explicit PendingRawInfluences/diagnostic и сообщить blocker ведущему; не фабриковать
weights и не начинать новый decoder. Текущие exact N2/N4 данные имеют описанный safe route.

## 4. Budgets и report

Все checked counts/products/offsets/remaining/budgets проверять до соответствующих
allocation/read/retention. Старые raw/core limits не расширять молча:

- 2 Mesh; raw capture≤4MiB/object,≤8MiB aggregate; actual36360+18404=54764 B.
- Public geometry parse limits≤existing skin_read_limits:50k vertices,150k indices,
  32submeshes,256bones,16channels,4MiB resident bytes,8MiB decoded/output per Mesh;
  остальные string/array/auxiliary limits явные и не больше C009. Unsupported packed/
  streaming данные не получают decoder authorization. Existing source-freeze128MiB
  aggregate/container limits прежние.
- Shared retained two-mesh caps:100k vertices,300k indices,64submeshes,512bind refs,
  ≤16MiB numeric representation; общий retained strings≤64KiB, каждый≤1KiB.
  Influence arrays: checked V×N и8×V×N bytes; при Vtotal≤100k иN≤4 максимум400k
  weight/index pairs (800k scalars),3200000 B (около3.052MiB) при таком representation.
- Учитывать base+extra attribute arrays, decoded fixed4 skin, legacy UV0 duplicate,
  ownership-transfer/transient copies и retained old C011 separately. Public
  maximum_output_bytes не является пределом allocator/RSS всего процесса.
- Metadata companion≤2MiB INCLUDING newline; outer publication≤32MiB, bounded sink
  до create-new publication. Raw payload не Serialize/Deserialize и не Git artifacts.

Для original arrays ожидаются652 positions/652 normals/652 tangents/652 RGBA
records/652 UV0dim2,1830 indices,1680 weights+1680 indices. Actual raw/copy/retained
bytes/counts/decoder calls измерить и отразить отдельно; no RSS/FPS/speedup claim.
Canonical full geometry hash: отдельный versioned domain, explicit framing,
source identity/layout/attribute presence+format+dimension, vertex/submesh/slot
order, LE f32 bits/u32 indices. Не хешировать platform memory layout/decimal floats.

## 5. Acceptance и передача

Independent synthetic fixtures — handwritten source writers + public reader,
не original numeric dumps и не второй decoder:

1. Correct-SHA raw valid synthetic input всё равно не проходит original exact pins:
   callback0. Wrong class/layout/hash/size/span/overflow/unsupported shape/cap даёт
   отказ до соответствующего decode/retention. Helper body/pin gates неизменны.
2. Asymmetric known position/normal/tangent/UV/color streams с разными vertices,
   signed zero, nonunit directions, tangent sign, UNorm8 color values и absent channels;
   explicit independent expected bits/dimensions/order. No defaults/conversion.
3. N2/N4 interleaved Float32/UInt32 streams с разными vertex/slot values; exact
   prefix bits, N2 padding exclusion, N2 vs padded-looking N4 different fingerprint.
   Missing weights/index-only synthesis, missing indices, N1/N3/unequal/high-bit dims,
   wrong formats, legacy/variable/packed/streamed cases do not acquire usable influences.
4. Invalid/nonfinite/out-of-range weights и source indices сохраняют прежний raw
   rejection; zero-weight out-of-range запрещён. Zero/nonunit sums диагностируются
   новой influence-domain проверкой и не получают usable influence status; не
   приписывать эту проверку старому raw preflight. Nonzero decoded tail/record/count
   mismatch останавливает projection; никаких repair/normalization.
5. Multi-submesh firstByte/ranges/ordinal/order, no concatenation/reindexing; bad
   indices/counts/attribute dimensions, two-mesh aggregate limits, immutable result
   после изменения fixture/второй generation; ошибка второго не публикует первый.
6. Identity-based renderer/mesh joins при перестановке input inventories; duplicates,
   missing/wrong source/hash/layout/generation; geometry content change при прежнем
   source graph не должно сохранять payload generation. RootBone/palette не lookup.
7. Metadata view не содержит numeric arrays/legacy payload, fingerprints воспроизводимы;
   cap/newline/create-new/source boundary guards, exact failure diagnostics и counters.

Original: два fresh imports с НОВЫМ bounded prefix, guard `UNTURNED_AGENT_ID`1|2,
own wrapper/output/scratch, raw source arrays только в immutable callable memory.
Сравнить ВСЕ payload bits/presence/order/submesh facts/influences двух результатов
без dump original arrays при failure; metadata reports побайтно равны. Source hashes
всех прочитанных files/references до/после неизменны. Mesh counts/old geometry digests,
N2/N4/source scalar counts и exact pins подтверждены. Не предсказывать новый полный
payload digest до первого корректного capture и не подгонять expectation к readback.
Если явно задействован описанный fallback, результаты маркируются geometry-ready /
influences-pending с точным blocker; counts/provenance доступны как metadata, но
не заявляется successful authored-influence admission и не разрешается B2 deformation.
Default цель остаётся полным подтверждением известных safe N2/N4 profiles.

C008/C009/C010/C011 direct canonical typed projection bytes сохраняются для обоих
imports; explicit accepted baselines не обновлять автоматически и не parse/reserialize
floats через generic JSON Value. C011 raw keys/bindings также неизменны, но не являются
новым CONTENT012 deliverable. В metadata-only receipt: exact base/tested head, sources,
reader hashes/gates, observed profile/modes/counts/bytes/legacy+new digests, проверки,
Pending/Unsupported и границы. Original native frame/pose/render/evaluator не заявлять.

## Точный whitelist и проверки

- `crates/assets/src/bundle/character/geometry.rs`, `character/geometry/**`.
- `crates/assets/src/bundle/character.rs` — только module/export.
- `crates/assets/src/bundle/character/import.rs` — только thin new companion assembly.
- `crates/assets/src/bundle/character/preflight.rs` — ТОЛЬКО разрешённая visibility
  `before_decoder` fn→pub(super); body/gates/limits/counters/old call sites unchanged.
- `crates/assets/tests/original_character_geometry.rs`.
- `docs/agents/agent-2/**`.

Raw_mesh/packed/frozen-source/pin logic, old skin/animation/curves/rootBone modules,
assets lib/bundle/main/CLI, rig_source/NativeRig, shared DTO/cache/Cargo/lock/CI,
engine/client/renderer/audio/common docs не менять. Ведущий проверяет полный diff,
включая узкую visibility правку. Если whitelist недостаточен — предложение ДО расширения.

Проверки через own tools/dev.ps1 -Agent2: fmt --check; Clippy workspace all-targets
locked -Dwarnings; workspace tests; assets no-default lib; release workspace;
новые geometry/layout/retention/presence/influence tests, fresh original repeat;
ownership/path/policy regressions и git diff--check. GPU не нужен. Actual NOT RUN
и blockers отделять от PASS; existing tests не считать новым geometry proof.
Checkpoint/STATUS: Task/exact assigned base/head/tested head, результат/ограничения,
checks с фактическими commands/artifacts/digests и следующий шаг. Новый draft PR,
самостоятельно не сливать; leading B2/native/frame и отдельный GPU013 не включать.
