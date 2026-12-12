> Архив: принято через INT011, source e0c2abee/treea4262aee.
> CONTENT011/PR23 и GPU012/PR22 завершены; не начинать повторно.
> Следующие активные задания: CONTENT-012.md и GPU-013.md.
> Полная приёмка: ../reports/2026-12-11-integration-11.json.

# CONTENT-011 — source keyframes Idle/Move и точные Transform bindings

Статус: назначено агенту №2 после принятого INT010.
Assigned base — опубликованный SHA origin/codex/native-foundation, содержащий
это назначение и новую ownership policy; записать точный SHA до изменений.
Выполненный CONTENT010/PR21 не продолжать и не переиспользовать.
Новый draft PR: отдельная строка `Task: CONTENT-011`, base `codex/native-foundation`.

Исполнитель №2: `D:\UnturnedRust\worktrees\agent-2-content\unturned-rust`,
ветка `codex/agent-2-content`. Кодовая prerequisite база — завершённый INT010:
`59415a2e85e5749a39f4168ba8bd6bf16de4c67fe2f36f3bfa77de3ff20c7218`.
Опубликованное назначение содержит эту кодовую базу; исполнитель фиксирует
точный foundation SHA как assigned base до начала изменений.
Не начинать от старого CONTENT010 head и не угадывать будущий assigned SHA.

Прочитать актуальные AGENTS/TASKS/DEPENDENCIES/ARCHITECTURE/PROGRESS,
это назначение, свою STATUS, CONTENT008-SDK/CONTENT010-LAYOUT.
Проверить branch/dirty-state/точные heads/состояние PR. Сохранить свою работу;
это назначение разрешает fetch и merge --ff-only origin/codex/native-foundation
для своей чистой ветки перед новой задачей.
Без reset/rebase/force/self-merge и без изменений чужого checkout.
Все изменяемые данные — только own Agent2 runtime на D через `tools/dev.ps1 -Agent 2`.
SDK/Steam read-only; Unity/CLR не устанавливать и не включать в поставку.

## Цель и измеримый результат

Получить callable source companion для двух уже выбранных ordinary legacy clips:
полные authored quaternion/position/scale keyframe records и однозначную
Animation-owner-relative привязку каждой кривой к exact Transform текущего
source graph/generation. Это извлечение и проверка исходных данных, не evaluator.

Не реализовывать interpolation/resampling/looping/mixing, coordinate conversion,
quaternion normalization/sign fixing, native pose/bind-space, runtime reparenting,
procedural corrections, renderer/GPU animation или shared persistence/cache.
NativeRig, общий DTO/cache и evaluator принадлежат ведущему.

## Подтверждённая исходная точка

Metadata receipt INT010: `int010-character-root-v1.json`, 390961 bytes,
SHA256 `7450b1d5f2ff90d26cb3bb1666090906e6e9abf28ff1da0c38933dde14777762`.
Его численные/metadata projections C008/C009/C010 — accepted baselines,
не новая проверка interpolation или numeric curve values.

| Source / Animation111 list ordinal | Object bytes | Exact object SHA256 | Ordinary curves / keyframes |
| --- | ---: | --- | --- |
| `resources.assets:1953`, slot0, observed `Idle_Stand` | 43240 | `8e446792fda63dc67f664b509abacd49cf0e95f20710c471b1b496d3fe8af7a8` | 17 quaternion/382 keys; 17 position/34; 17 scale/34; total450 |
| `resources.assets:1954`, slot3, observed `Move_Walk` | 37256 | `98a988d4e69f92fd4d157fd71f4e78db3bd27d8c9b56e7b154c35ed5698b1a74` | 17 quaternion/314 keys; 17 position/34; 17 scale/34; total382 |

Оба: class74, legacy=true, compressed=false, high-quality curve=true,
sampleRate30, wrapMode2, explicit muscle start/stop0..1. Число102 ordinary curves,
832 keyframe records суммарно. Это counts, не доказательство значений ключей.
CompressedRotation/Euler/Float/PPtr arrays пусты; generic bindings/PPtr mappings count0.
Muscle container присутствует; наблюдавшиеся streamed/dense/constant regions
имеют count0/bytes0; external streaming отсутствует, ACL evidence отсутствует.
Legacy C008 `unsupported_compressed_data` консервативно сохраняется из-за
muscle container; не менять его смысл и не выдавать его за необходимость
произвольного packed decoder для этих двух ordinary arrays.

Независимо проверенные header/type/object metadata `resources.assets`:
Unity2022.3.62f3/format22/endian0/platform19/TypeTreeEnabled=false;
оба class74/typeclass74/unstripped/scriptIndex-1/noScriptId;
old_type_hash `b4377c9ecdec903d985ce3c669308faa`.
Observed type index6 принадлежит только этому serialized file и не является
глобальным layout ID. Object starts:1953→40752240,1954→40795480.
Файл64059360B/SHA `3e3f9f8bba584cee3ca231e7ae03b8ee76356a143849e295d852273c36d1e428`.
Эта metadata проверка не читала численные curve records.

Animation111 `resources.assets:3480`,380B,
SHA `67cb6a4abb93088d40489a7f588e3385f2f4752dc48e15b76b6fa12f1141fe0e`
принадлежит Third graph node1 / GameObject2292 / Transform2826.
Существующий graph fingerprint:
`090ad801a1200d34f2a894bca09658f3e12b5f0ff206c581e6d1f0b34a577de0`.
Все102 direct paths однозначно проходят от этого owner через direct children.
Observed target order каждой из шести groups:
`[4,9,12,23,26,28,13,24,27,29,14,7,10,19,8,11,20]`.
Это original acceptance expectation, не hardcoded production mapping.

## 1. Сначала class74 proof и preflight stop

До включения численного curve capture подтвердить exact-version class74 layout:
matching original TypeTree либо независимо pinned reader/type database,
с полным provenance/version/hash/license и field map выбранных записей.
Одного совпадения общего размера, названия clip или old_type_hash недостаточно.
Зафиксировать class/script/version/platform context, byte order/alignment,
quaternion/vector key fields и curve trailer; если target имеет TypeTree,
проверять её согласованность с проверенной картой.

Pinned public `unity-rs-core =0.6.3` уже возвращает ordinary keyframes через
`animation_clip::{AnimationClip,AnimationCurve,Keyframe}`: time/value/in_slope/
out_slope/weighted_mode/in_weight/out_weight, curve pre/post infinity и rotation_order.
Локальный проверенный `src/animation_clip.rs` SHA:
`1545120c54461d75d23ec0abc94247fa74192fec738fd95fbce993326d9978dd`.
Сохранять существующий public typed parser; не создавать его второй бинарный
эквивалент и не патчить private fields/vendor/Cargo.

Новый C011 entrypoint должен выполнить metadata-only class74/selection preflight
после открытия immutable source и ДО ordinary clip parser/capture. При необходимости
новый module отдельно читает bounded Animation111 component/slot references
существующим public reader, затем thin import вызывает preflight перед legacy build.
Выбранные clips подтверждать actual ordinal0/3 PPtrs через AssetCollection,
а не поиском по имени; exact original pins допустимы только как admission guards.
После сборки graph повторно сверить полный owner/component/clip identity join.
Старые C008/C009/C010 entrypoints и их последовательность не менять ради этого gate.

Unknown/missing/wrong class74 layout/context, непроверенная reference map,
несовпадение source identity/SHA/размера или невозможность source selection:
явный Unsupported/Invalid/Budget результат, численный parser/capture callback0,
никаких принятых keys/bindings и никакой частичной публикации.
Если layout bridge недоступен — остановить numeric часть и передать точный
provenance/dependency blocker с проверенными metadata; не угадывать parser,
не расширять accepted layouts/pins и не заявлять successful CONTENT011.

## 2. Bounded source capture, отдельный companion

Metadata/context/hash, typed parser и retained keys должны относиться к тем же
private immutable FrozenSource Regions, что приняты в C009/C010. До parse сверить
source/object provenance и metadata limits; offsets/lengths/remaining/consumed
bytes проверяются public parser. Сохранить exact EOF requirement.
Счётчики C011 отдельные; не менять legacy report fields/counters/limitations.

Хранить raw authored f32 bit patterns для time/value/in/out slopes и weights,
signed weighted_mode, наличие optional fields, pre/post infinity и rotation_order;
не заменять raw bits только десятичными JSON floats. Сохранять group/curve/key order,
raw path, source identity, actual counts, schema и canonical payload fingerprint.
Никакой normalization, averaging, shortest-path quaternion/sign correction,
unit conversion, tangent/weight repair или вывода интерполяции по sampleRate.

Source facts и пригодность для будущего evaluator разделить: finite/order/duplicates,
quaternion norm, unusual weights/modes и nonfinite/sentinel slopes явно диагностируются.
Infinite tangents могут иметь специальную source семантику: не заменять их нулём и
не объявлять все nonfinite slopes повреждением без proof. Исходные bits сохраняются;
непригодный/неподтверждённый профиль не получает evaluator-ready статус.
Не угадывать отсутствие полей/defaults. Не менять source-key order для исправления времени.

Slice принимает ordinary quaternion/position/scale records двух выбранных clips.
Nonempty compressedRotation/Euler/float/PPtr/generic bindings/streamed/dense/
constant/ACL/external stream — explicit Unsupported для этого slice до публикации
ordinary usable result; не добавлять их импорт и не обещать general import.
Bounded public typed parse может прочитать обычные неподдерживаемые lists для
обнаружения их nonempty presence; это не их приёмка и не новый decoder. Parser0
требуется для metadata/layout/SHA/selection gate failures; unsupported content
останавливается до companion projection/publication. Region packet materialize,
injected packet decoder и evaluator остаются0. Второй binary walker не нужен.
Наличие пустого muscle container само по себе не блокирует ordinary raw capture.

Callable result должен предоставлять immutable owned source keys и validated
bindings для следующего lead adapter; это локальный source API, не NativeRig/cache DTO.
Original numeric arrays/raw dumps остаются на D вне Git. Отчёт и Git receipt —
metadata only: identities, counts, modes/status summaries, lengths, fingerprints,
proof provenance, diagnostics/limitations. Hash representation задать версионным
domain и однозначным framing/order/LE float bits; не хешировать platform memory layout.

## 3. Exact Animation-owner-relative bindings

Путь начинается от фактического owner Animation111, не renderer rootBone/Spine
и не prefab root по умолчанию. Сохранить component identity, owner GO+Transform,
selected ordinal/raw clip PPtr/full clip identity и current graph fingerprint.
Owner component list и обратная component→owner ссылка должны совпасть.

Каждый raw segment разрешать только среди direct children текущего node:
точное case-sensitive сравнение, ровно один результат; сохранить source group/ordinal,
raw path и full target identity/index. Не использовать global/basename search,
path hash guessing, casefold, filesystem normalization, DFS/palette sorting,
имена SDK или fallback на первый подходящий Transform.
Missing/ambiguous/out-of-scope/stale-generation/unsupported paths — отдельные
состояния, без usable node index. При reload/change индексы требуют новой проверки.

Здесь raw path означает сохранённую decoded source string public reader, не
обещание исходных UTF8 bytes: core EndianReader::read_utf8 использует replacement
для invalid UTF8. В первом slice отклонять U+FFFD в curve paths и source graph names
как Unsupported binding, чтобы два повреждённых имени не соединились после replacement.
Не заявлять general lossless raw-string import. Для произвольных raw bytes нужен
отдельный upstream span/API; не писать второй binary parser ради обхода этого.
Все наблюдавшиеся selected paths — ASCII; source/object SHA сохраняют byte identity.

Одинаковый path в разных TRS groups допустим. Повтор `(group,path)` явно диагностировать,
не сливать и не выбирать последний/первый автоматически. Empty path/leading или
trailing slash/repeated separators/backslash/dot/dotdot требуют explicit policy:
поддерживать только при pinned source semantics; иначе Unsupported, без normalization.
Hips вне rootBone subtree допустимы. Не ограничивать skeleton renderer palette:
curve bindings могут включать Skeleton root или transform вне конкретной palette.

## 4. Hard budgets до соответствующей работы

Текущий deliverable — максимум2 clips. Новые caps не расширять молча:
Они относятся к новому C011 parse/projection. Прежний parse внутри C008 legacy
build сохраняет старые limits/counters; его повторное чтение и DTO учитывать отдельно.

- 64KiB/clip object,128KiB aggregate numeric source input; source-freeze и container
  budgets C009/C010 прежние и проверяются до allocation/decompression.
- Public typed parse: максимум64 curves на каждую source list,1024 keys/curve и
  1024 keys total/clip; источник≤64KiB и total allocation≤2MiB/clip. Parser проверяет
  свои counts/products/remaining/allocations до соответствующих reserve/read.
  Остальные public limits задать явно и не превышать принятые C008 caps.
- Новый retained companion:128 curves/2048 keys aggregate для обеих clips;
  actual102/832. Это общий cap ДО projection clone/retention, не обещание общего
  curves preflight до public typed parse. maximum_curves public core применяется
  к каждому списку, а strings/keys/allocation budgets — к одному clip; их нельзя
  объявлять общим двухклиповым gate. Два parse по1024 keys дают верхнюю границу2048.
- 1KiB UTF8/path/string,64KiB aggregate retained strings, graph1..256nodes,
  depth≤64; без неограниченного split/clone/derived path catalogue.
- 16KiB reference bytes/clip,2MiB typed parse allocation/clip и2MiB aggregate retained
  raw key representation; общие array/sample/packed limits явно задать и проверить.
  Для неподдерживаемых numeric packet payloads новые materialize/decode вызовы0.
- 65536 logical binding work units; charge до child-name comparison/segment work,
  checked products/offsets/counters; превышение останавливает работу без fallback.
- 2MiB нового metadata companion; outer report≤32MiB. Размер проверять bounded sink
  до публикации. Учесть одновременно retained typed DTO и новый raw result.

Если public reader API не позволяет заявленный pre-allocation/storage/work gate,
не имитировать его post-check: описать точную границу и minimal lead prerequisite.
Не требовать второй бинарный parser для aggregate retention caps: отдельно показать
per-clip parse ceilings, shared retention charging и их совмещённую верхнюю границу.
Обрабатывать clips последовательно; reference layout bundle/scratch освобождать
после получения proof, до повторного legacy/rootBone bridge, если он больше не нужен.
Профилирование/RSS/FPS этим offline этапом не объявлять; объёмы source/copies/work
показать измеренными счётчиками, повторное чтение/копирование обосновать.

## 5. Synthetic и original acceptance

Synthetic fixtures независимые/рукотворные, без original numeric payloads в Git:

1. Layout/context/typehash/class/script/version/endian/platform и exact source SHA;
   неизвестный bridge/wrong metadata — parser/capture0. Sealed/verified proof нельзя
   заменить произвольной fingerprint string. Correct SHA malformed fixture обязателен.
2. Quaternion/vector records со всеми weighted fields/trailer и known float bits;
   truncation каждого участка, negative/huge counts, offset/size/overflow/EOF,
   aggregate curves/keys/strings/allocations/metadata/work и отказ до соответствующей
   reserve/clone/read/callback. Бюджет двух clips, не только одиночной, обязателен.
3. Signed zero, NaN/Inf/sentinel slopes, unknown weighted/infinity/rotation-order modes,
   zero quaternion, duplicate/reversed times и отсутствующие optional fields:
   raw evidence сохраняется, defaults/repair/evaluator readiness не выдумываются.
4. Exact owner/component/clip joins, null/missing/wrong-class/external source refs;
   одинаковые descendant names у разных Animation owners, leaf names в разных ветках,
   duplicate siblings/missing intermediate/case mismatch/malformed paths/U+FFFD;
   invalid UTF8 fixture не должен дать успешный replacement-name join; stale graph,
   owner/target hashes/sizes, nonDFS/nonpalette order, hips вне rootBone subtree.
5. Same path в трёх группах допустим; duplicate same-group curve не сливается.
   Unsupported representations не вызывают packet decoder или evaluator.

Original opt-in: два fresh imports с НОВЫМ prefix, не переиспользовать отчёты C010.
Guard допускает `UNTURNED_AGENT_ID`1|2 для own lead/content wrapper; нельзя spoof ID
или направлять wrapper в чужой runtime. Prefix ограничен, publication create-new,
scratch/output вне Steam; ошибки не оставляют успешный частичный report.

Проверить102 curves/832 keys, exact clip/source/layout identities и Animation111
owner/slot refs; все102 direct path joins однозначны с authored order и current graph.
Сравнить source key bits/modes/fingerprints двух imports, одинаковые metadata reports,
pre/post hashes всех прочитанных source/reference файлов и private snapshot consistency.
Опубликовать только metadata receipt с точными base/tested head, sources/proofs,
actual bytes/counts/modes/statuses/digests, commands/results и limitations.

Прямое canonical byte сравнение accepted projections C008/C009/C010 обязательно:
не parse→reserialize floats через generic JSON Value. Baselines задаются явно,
не обновляются автоматически; сохранить старые reports/limitations/counters,
оба Mesh exact pins и geometry digests. Source curve capture не снимает C009 guards
и не означает native pose/animation readiness.

## Whitelist, проверки и передача

Разрешены только:

- `crates/assets/src/bundle/character/curves.rs`
- `crates/assets/src/bundle/character/curves/**`
- `crates/assets/src/bundle/character.rs` — только module/export
- `crates/assets/src/bundle/character/import.rs` — только thin preflight/companion assembly
- `crates/assets/tests/original_character_curves.rs`
- `docs/agents/agent-2/**`

Не менять прежние animation.rs/skin.rs/hierarchy/root_bone/raw_mesh/packed/frozen-source/
pin guards, assets lib/bundle/main/CLI, shared DTO/cache/Cargo/lock/CI, engine/NativeRig,
renderer/audio/launcher или общие документы. Не дублировать parser/graph fingerprint.
Если thin assembly/public API недостаточны — точное предложение ведущему ДО расширения.

Проверки исполнителя через own `tools/dev.ps1 -Agent 2`:
fmt --all -- --check; Clippy workspace --all-targets --locked -Dwarnings;
workspace tests --locked; assets no-default lib --locked; release workspace --locked;
новые source/layout/budget/binding tests и original repeat; ownership/path guard,
policy regressions и git diff --check. GPU для этого задания не нужен.
NOT RUN/blockers отделять от PASS; старые тесты не считать новым source proof.

STATUS/checkpoint: Task ID, exact assigned base/head/tested head, class74 proof,
что прочитано/непрочитано, actual budgets/counts/digests, все проверки и границы,
блокеры/следующий шаг. Новый draft PR в foundation, самостоятельно не сливать.
Ведущий отдельно проверяет exact head/base, original replay через Agent1 wrapper,
всю интеграцию и acceptance; NativeRig/evaluator/cache follow-up остаётся у него.
