# Звуковые события и нативное воспроизведение

## Травма при падении · 18 декабря 2026

В манифесте взаимодействий версии 1 поддерживается необязательное поле `fracture` с индексом определения [звука перелома](CONTENT_SOURCES.md#жизнь-персонажа-и-травмы--18-декабря-2026). При прежнем банке событие учитывается как отсутствующее. Тело, состояние и движение работают и при полном отсутствии аудио. В новом комплекте 87 клипов взаимодействий и 366 движения. Громкость эффекта 0,33, изменение высоты тона от 0,9 до 1,1, линейное затухание от 0,5 до 8 м. Свой генератор выбора, общий выход. Учитывается переход от целой к сломанной ноге при приземлении. Повтор при уже сломанной ноге продлевает травму без нового звука. Отдельный удар о поверхность продолжает обслуживаться движением. Локальная аппроксимация расстояния от глаз до ног, без пространственной панорамы, сетевой рассылки и настроек качества эффектов.

## Звуки предметов · 18 декабря 2026

Клиент принимает два дополнительных параметра `--item-audio` и `--item-audio-sha256` вместе с инвентарём и банком движения. [Источник и проверка](CONTENT_SOURCES.md#звуки-предметов). Без пары сохраняется прежний запуск. Формат версии 1 содержит `pcm_sha256`, заголовки клипов (каналы, частота, кадры), общие определения (упорядоченные индексы клипов или null, громкость и диапазон тона), таблицу предметов по kind и пустую карту ui. Соседний `interactions.pcm` хранит чередующиеся f32 LE, без заголовков и промежутков. Сначала проверяются размеры, версии, хеши, ссылки, уникальность kind и сигнал. Ошибка данных останавливает запуск с пояснением. При недоступном устройстве продолжается симуляция.

Версия 2 требует отдельные параметры вызова use_settings у каждого предмета с привязкой Use. У предмета без Use этих параметров быть не должно. В них записаны коэффициент громкости и признак фиксированной высоты. При чтении версии 1 остаются прежний коэффициент 0,5 и признак из действия. Поддержка звука сама по себе не запускает действие.

Индекс до 256 КиБ, до 256 предметов и определений, до 128 слотов на определение и 128 клипов предметов. Движение сохраняет пределы 32 МиБ и 10 секунд, дополнительный банк взаимодействий получает до 40 МиБ и 12 секунд на клип. Один клип занимает до 16 МиБ. Суммарно не более 512 клипов и 72 МиБ отсчётов. Во время чтения файла взаимодействий добавляется до 40 МиБ его исходных байтов. Один поток вывода и 32 голоса. Файлы читаются при старте. За кадр принимается до 128 уведомлений инвентаря. Звук и состояние мира используют разные последовательности случайных чисел.

| Подтверждённое событие | Источник и условия |
|---|---|
| Начало переноса, поворот, завершение или отмена | InventoryAudio выбранной вещи, локально ×0,2. Повтор клавиши, обновление интерфейса и отпускание мыши не создают нового действия |
| Ручной выброс и успешный подбор | InventoryAudio у исходной точки, ×0,25 с линейным затуханием от 0,5 до 8 м. Перенос через сетку дополнительно имеет собственные локальные события |
| Надевание | WearAudio принятого предмета, дистанция 1–32 м. Снятие и повторный запрос без изменения молчат |
| Взятие в руку | Equip при наличии клипа, изменение высоты тона 0,95–1,05. У всех 19 сейчас связь отсутствует |
| Начало лечения себя | Use принятого предмета, множитель 0,5, тон 0,9–1,1 для двух проверенных средств, дистанция 1–32 м. Длина звука не задаёт момент лечения |
| Загрузка, автоматический избыток, касание опоры, отказ в подборе | Нет дополнительного звука мира |

Один индекс определения означает общую очередь вариантов для разных предметов. Панорама остаётся по центру. Из девяти проверенных привязок Use выпуск life-3a8752b использует две. При переносе остальных читать параметры вызова отдельно. Для консервов отключено изменение высоты тона. [Матрица и ограничения](reports/2026-12-18-interactions.md).

## AUDIO-001A: границы первого среза

Engine `motion_audio` наблюдает локальное движение после фиксированного тика;
клиентский `audio/{backend,mixer}` принимает уже декодированный mono/stereo PCM.
Физика не открывает устройство, не читает файлы и не зависит от CPAL. После
принятия CONTENT-004 подготовлен банк оригинальных записей; C4 подключил
автоматический выбор поверхности к обычному локальному движению. Запуск требует
банк и полный набор collision/effective/terrain companions одной сцены.
Процедурные тоны используются только явным `--audio-self-test`,
который завершается до создания мира, окна и Vulkan. Это не оригинальные звуки.

## Подтверждённое поведение SDK

Источник: pinned U3 SDK `c8f74c43e229e0510f246b17c0650c050ae0d203`,
[PlayerMovement.cs](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs).

- 1622–1659: временная cadence строго `elapsed > 2.1f / nominal_speed`.
  Timestamp продвигается перед moving/ground/prone/material gates, даже idle.
  Ввод, упирающийся в стену, может создавать шаги; измерять distance неправильно.
- 2051: начальный lastFootstep равен времени инициализации. Stand/climb4.5,
  sprint7,crouch2.5; mastery/speed modifiers требуют подтверждённых значений.
- 726–839: CLIMB считается grounded и использует physics material Tile;
  Run только для effective sprint, иначе Walk. Gain0.125, Sneakybeaky уменьшает
  его множителем `1-0.75*mastery`, crouch дополнительно×0.5. Rolloff1..32.
- 1354–1359,778–812: local landing вне resim, при airborne→ground и abs(velocity)>1;
  gain0.15 с теми же mastery/crouch множителями, rolloff1..24. Timer сбрасывается
  после найденного nonnull clip. Это logical handling, не доказательство DAC/
  native queue acceptance; не связывать ACK с full ring или ошибкой устройства.
- 1308–1315: проверенная jump branch задаёт скорость/stamina без прямого audio
  call. Отдельный cue здесь не добавлен. Отсутствие звука во всех animation/other
  systems этим не доказано. CONTENT-004 подтвердил related Bones landing injury;
  полнота всех audio/animation effects этим не заявлена.

С автоматическими contacts клиент использует source-phase landing candidate и
`move_vertical_velocity()`: рабочую signed скорость после gravity/jump integration,
до collision zeroing. `landing_impact()` остаётся descending-only диагностикой и
старым путём без contacts. Оба чтения не меняют solver и не являются точной копией
Unity CCT velocity. Ladder entry/exit исключён клиентом. Frame Update/Time.time
SDK заменён явно переданным временем fixed ticks; quantization отличается.

Physics material/fallback chain, source clip RNG (definition-scoped shuffle),
pitch ranges, attached3D source, Doppler0, attenuation, water/swim/vehicle sounds
и source mixer groups относятся к AUDIO-001B. Визуальный материал не подменяет
physics material. `MotionSoundTracker` не выбирает clip и не выполняет DSP.

Raw Git blob witnesses, без CRLF преобразования:

| Файл под Assets/Runtime/Assembly-CSharp/Unturned | SHA-256 |
| --- | --- |
| Player/PlayerMovement.cs | `4c05367ddfc99f08700c4b851a43b766d0981627bd737d6bd9d47c137420c7b4` |
| Bundles/PhysicMaterialCustomData.cs | `022ed68e6240363eb4940161c02c7da0d55db2a8591b95ec2f6fda52c9eab0a6` |
| ModHooks/OneShotAudioDefinition.cs | `3a66e5ca120345899663f6d1a5b1c5681424baafc31b4f67c7594c36ee6cfef6` |
| Managers/AudioSourcePool.cs | `a30c7a1d69b60174112ac1f3054c1ca2b2a9f0888711bec884b9cfb4f4f176ff` |
| Tools/PhysicsTool.cs | `f3d906ae2764da702e157647026ec0a613a6222b1e1cd98b29484501562a3daf` |
| Player/PlayerStance.cs | `9e79e5b1bab70c8397f495daa18d0945ec7dfd510cd8d065ae332db979ad2bd6` |

## Поток и владение

CPAL `=0.18.2`, default-features=false: WASAPI Windows/ALSA Linux. rtrb `=0.4.0`
даёт единственный producer/consumer и128 Copy commands. Callback обрабатывает
максимум128 команд, mixer —32 фиксированных голоса; переполнение отвергает новый
запрос с диагностикой. Ни world locks, ни I/O/новых allocations в собственном
нормальном data callback нет. CPAL error delivery может использовать свой Mutex
и allocated Error; обработчик лишь обновляет atomics, без logging/reopen.

Банк immutable и удерживается control owner и callback. Голоса хранят ClipId,
не отдельный Arc: окончание не освобождает PCM. Windows CPAL StreamDrop прекращает
и join-ит callback перед освобождением queue/bank у владельца. Трёхсекундный
activation/callback-progress timeout не ограничивает системный shutdown join.

PCM: finite samples±16,mono/stereo8..192kHz,≤10s/16MiB на клип,512clips/32MiB
на банк; checked sizes перед compaction. Gain0..1,pan−1..1,pitch0.25..4.
Linear interpolation и простой stereo pan не воспроизводят Unity DSP/3D.
Endpoint рассчитывается точно из dyadic f32 pitch через u128 ceil, без лишнего
кадра из-за округления. f32/i16/u16 output и1..8channels; дополнительные каналы
silent, mono — average. Non-silent diagnostic считает записанные samples после
downmix/quantization. Успешные callbacks не доказывают физическую слышимость.

Тесты работают offline без устройства. Native diagnostic — отдельный opt-in
запуск; headless без устройства, game открывает output только с --audio-bank.

## Зависимости и лицензии

[CPAL0.18.2](https://docs.rs/cpal/0.18.2/cpal/), rust-version1.85, Apache-2.0;
[rtrb0.4.0](https://docs.rs/rtrb/0.4.0/rtrb/), MSRV1.38, MIT OR Apache-2.0.
Сборка всего graph на1.88 проверяется CI; metadata сама по себе её не заменяет.
Linux build/MSRV jobs устанавливают libasound2-dev. License copies — docs/licenses.
SDK LICENSE.txt/THIRDPARTYNOTICES.txt не меняются. Точные версии — Cargo.lock.

## После CONTENT-004 / INT-004

Принят PR9 exact1b8c15f, combined code50dc44d. Ведущий повторил strict original
audit:27sources/24surfaces/72bindings/29definitions/367clips (366 movement плюс
related Bones),0blockers, source unchanged. Полный metadata report877208bytes
SHA256d68d73e5978556ac7cddf19cb9ba437c18e11f2bade70a386ba98b299a0708c6
побайтно совпал с двумя worker runs. Единственный decoded grasswalk06:
48000Hz mono/12078frames, PCM16LE24156bytes,
SHA2569d4c3be6eb232c31e9b76b368491ba98b573c6d16a69b3c8d5b61f71d805a7f0.
Это actual native decode, не playback всего каталога. Источники и raw audio/PCM
в Git не добавлены; SDK branch-level jump conclusion остаётся узким.

AUDIO-001B разделяется по зависимости данных:

1. Ведущий выделяет bounded typed PCM result из существующего native decoder
   и независимый native bank/cache contract. Клиент читает свой cache, без Unity
   format parser/Steam I/O в игровом тике или callback. Validate hash/rate/channels/
   frames/finite samples и aggregate budget до allocations; publish create-new.
2. Agent2 CONTENT-005 поставляет collider PhysicMaterial и terrain layer surface
   provenance в import intermediate. Ведущий связывает это с cache и contact
   query, не выводя surface из визуального material.
3. Source definition-owned selection/shuffle/pitch/fallback отделены от DSP и
   queue. Logical handled ACK означает найденный nonnull clip, а не успешную
   отправку/слышимость. Политика переполнения остаётся наблюдаемой.
4. Listener/attached3D/attenuation подключаются с отдельными проверяемыми
   границами относительно Unity DSP. Текущий mixer pan не объявляется 3D parity.

Исторический cap256 не вмещал366movement clips. До B1 для первого
Tutorial slice строить полное closure действительно используемых surface
definitions с исходным порядком и всеми clip slots; если оно превышает cap,
сначала отдельное обоснование/измерение нового бюджета. Нельзя молча обрезать
варианты. Сохранять explicit absent/null/unresolved и MetalLow/MetalHigh variants.
Importer source handlers остаются у ведущего в audio_inventory/audio_audit;
Agent2 не меняет эти файлы и assets/main.rs, ведущий не меняет параллельно
surface exports в assets/lib.rs/bundle.rs. Подробные назначения — TASKS.

## AUDIO-001B1: оригинальный банк и воспроизведение

Полный movement closure:366unique clips/366slots,29definitions,24surfaces,
28994260f32bytes. Cap256→512 обоснован фактическим объёмом;32MiB/32voices/
SPSC128 прежние, slots не урезаны. Bones injury clip остаётся отдельным inventory.

`cache::audio` immutable format1: NATPCM01/u32LE JSONlength/bounded compactJSON
≤2MiB/contiguous interleavedf32LE≤32MiB. Native hash отдельно от encoded/source
PCM hash. Counts/links/provenance/offsets/finite проверяются до retained allocation,
streaming hash pass и повторная проверка чтения; create-new atomic output.
Caller path проверяется до Windows normalization (trailingdot regression fix).

`native-assets import-movement-audio INSTALL --scratch D:\... --output
D:\...\movement.native-audio.bank` использует прежний audited graph и decoder.
Typed decode≤8MiB сохраняет signedzero/PCM normalization/float values; обычный
audit не выделяет f32. Финальные source fingerprints проверяются до публикации.
Payload толькоlocalD; extension в .gitignore, новых dependencies/lock changes нет.

Selection переносит positional shuffle, null/duplicate slots и shared definition
cycle state. Предыдущий последний SLOT исключается из frontswap, не все равные
ClipIds.2slots допускают repeats; null расходуетslot безpitch RNG. NativeSplitMix64
deterministic, без обещания Unity RNG bitsequence. Logical ACK после nonnull
selection независимо от device/distance/queue; physics/landing timer прежние.

--audio-bank читает только native format. --audio-bank-test BANK
[--audio-test-surface Tile] до Vulkan проверяет original walk/run/landing через
WASAPI. Launcher передаёт bank отдельным OS argument. Device failure отключает
звук с report. Source position=parent.position/parent transform, spatialBlend1,
Doppler0, actual MainCamera listener, linearrolloff1..32/1..24 подтвержденыSDK.
Native local cue пока centred с linear envelope на onset, не полная moving
attached3D/Unity spatializer/mixer DSP. Listener — последняя rendered camera с
height interpolation/ceiling constraint. Volume доdistance ограничен0..1 по
[AudioSource.volume2022.3](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/AudioSource-volume.html);
[Linear mode](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/AudioRolloffMode.Linear.html).

Ladder Tile подтверждён source; CONTENT005–007 и C4 обеспечивают обычный ground
route в ограниченном static/intact контексте. Hidden --audio-surface остаётся
explicit diagnostic override, виден в PlayerReport и исключает автоматические
companions; пользовательский launcher его не включает.

Локально509ordinary/40reused PASS после pathfix. Original import всех366 клипов
PASS/source unchanged: bank29183175bytes,metadata188903,
SHA25661f850ce27eed7959367bc513943936c54dbf9f4c9b4b94bc2435b1a3d6590bf.
Native Tile walk/run/landing:3scheduled/3completed,49callbacks/24096frames,
23986non-silent,errors0. Это output proof, не физическая слышимость.
Source1439491:fmt/Clippy/release/509ordinary/94no-default и9targetedcache tests
PASS. CI48525530146 Windows/Linux-Vulkan/MSRV1.88 PASS. Original Tutorial240frame
diagnostic с explicit Tile override:2footsteps/2landings/4logicalACK/4scheduled/
4completed,errors0/validation0/staticupload1/dynamic0. PNG0e41e558 побайтно прежний.
Этот override не доказывает ground surface mapping. Desktop release54e247b прежняя.
Полный receipt: reports/2026-12-10-original-audio-bank.json.

B2 source query prerequisite: PlayerMovement732–735 sphere radius
float32(PlayerStance.RADIUS-.001f), тот жеradius вorigin.y; deltaY=-.125f,
BLOCK_COLLISION layers14/15/16/19/20/21/26/27/28, Ignore triggers, earliest hit
без slopefilter. Ground-tag/terrain branch и missing fallback сохранять отдельно.
SDK DynamicsManager m_QueriesHitBackfaces=0. Native movement sweeps двухсторонние:
для аудио нельзя молча приписывать всем triangles MeshCollider backface policy,
поскольку rotated BoxCollider тоже становится12triangles. Нужны sourcekind/layer/
tag и mapping через placement к final boxes/triangle ranges. Finite terrain
spherecast сlength.125 нельзя заменить unbounded capsule_support. Точные origin/
initial-touch/Unity CCT parity требуют отдельных тестов; движение не менять.

Фаза B2: source checkGround сбрасываетmaterialName каждый вызов. Для обычного
local tick snapshot предыдущего cached source isGrounded берётся ДО precheck.
Послеmove query повторяется только если этот snapshot был false, даже когда
precheck уже нашёл опору. Footsteps читают сохранённоеmaterialName; не переносить query только
послеmove без обозначения boundary difference. Grounded черезCCT безSphereCast
hit не восстанавливаетmaterial. Terrain sampling использует player transform
position, неhit.point; SDK tilefloor(world/1024), splat axes worldZ→x/worldX→y,
floor/clamp0..255, strict> max из8weights (tie/allzero — первый). ОтражениеZ один
раз. Holiday/editor redirects/default slots не выводить из unredirected source
intermediate. Это отдельные условия приёмки B2, не готовый effective context.

## AUDIO-001B2A: geometry probe

Продолжение: B2B companion и source eligibility policies описаны в
[COLLISION_SURFACES.md](COLLISION_SURFACES.md). Они сохраняют native geometry
indices/source kinds и Pending query facts; ordinary runtime audio этим ещё
не включён. Повёрнутый BoxCollider остаётся двухсторонним, а отсутствие имени
материала не разрешает искать слышимую поверхность сквозь ближайший объект.

engine::motion_audio::ground::probe добавлен отдельно отPlayer solver: short
sphere-as-capsule sweep по boxes/mesh/finite heightfield. Stable GroundKind и
original input index/fraction/normals, native exact tie policy; query безalloc/
locks/BVH rebuild. Terrain candidate window использует реальные rounded f32
vertex coordinates,≤64cells, finite patch borders; distant ground не подставляется.
10tests прошли вcombined572ordinary run. Boxes требуют positive extents;
degenerate AABB получают explicit error. Source r вычитаетсявf32, но centre
feet+r строитсяnativef64: translatedexacttouch Unity parity не заявлена.

Это ещё не физический материал: source filters/layer/tag/mesh backface, source
pre/post move phase, placement remap и effective terrain context — следующий
adapter. CONTENT006 поставляет недостающуюmetadata; источник005 сохранён.

## AUDIO-001B2C1: native authored query facts

После принятого CONTENT006 native collision companion сохраняет подтверждённые
authored layer/tag/enabled/trigger/activity через exactqueryjoin. I/O wrapper
читает verified installedTagCatalog; converter проверяет identity/PPTR/class/hash,
полную цепочку доprefabroot, согласованностьtyped/rawvalues иANDactivity.
Неизвестные/противоречивые сведения остаютсяPending; falseflags сохраняются.
ВoriginalTutorial49recordsResolvedauthored,5материалов игеометрия прежние.
Это неeffective runtimefilters: SDKrepairs/rubble/regionactivation иRigidbody
hittransform потребуют CONTENT007witness/явногоcontext. Terrain/phase/gameplay
route иDesktoppromotion впереди. Общий банк содержит aliases всех7source
материалов участка сwalk/run/land bindings; bank не привязан к одной карте.

## AUDIO-001B2C2: готовое поле материалов земли

Новый `cache::surfaces::terrain::TerrainSurfaces` хранит scene-bound поле:
256×256 однобайтовых индексов на tile и общую палитру физических материалов.
Контекст первой схемы явно normal runtime/no holiday/no editor. Неизвестный
выбранный слой остаётся Pending; отсутствующая tile отдельно возвращает None.
Вызов `sample_native` отражает Z ровно один раз и повторяет source f32 floor/
clamp arithmetic. Чтение готового поля не требует I/O, locks или allocations.

Offline producer `audio_inventory::surface_map::terrain` проверяет происхождение
и исходные fingerprints до/после, использует общий C006 redirect resolver и
выбирает слой по strict > из восьми весов. Равные/нулевые веса сохраняют первый
слот; неизвестный победитель не заменяется вторым. Дополнительное определение
допустимо только для реально запрошенного GUID, включая SDK default slot0.
Публикация compact JSON — create-new вне original root, через временный файл
в том же каталоге; существующий результат не перезаписывается.

На оригинальном Tutorial проверены четыре tile и все 262144 cooked cell centres:
physical name/GUID и native XZ совпали с существующим source resolver. Палитра:
три definition GUID, физические имена Gravel/Foliage; 20 зависимостей. JSON
528764 байта, SHA25664522416b787f2e6be00b0b04f8c0978dd76d20d8eec7edd15782398afb55eb0.
Это проверка материалов/XZ, не height values/triangulation, Ground eligibility,
holiday/editor режимов или готового звука. Runtime context, pre/post move
contact routing и Desktop promotion остаются следующими подэтапами.

## AUDIO-001B2C3: фаза ground-запроса

Повторная сверка pinned PlayerMovement.cs уточнила порядок normal simulation:
field `_isGrounded`180 без initializer (начальное false); snapshot1176;
precheck1177; Move1341–1344; conditional postcheck1347–1349; onLanded1354;
audio gates1357; velocity feedback1408. Snapshot — cached source audio state,
не результат precheck и не native `Player.grounded`.

Новый pure `engine::motion_audio::phase` хранит отдельный cached state и целиком
заменяет результат каждого check. Generic Copy payload позволяет передавать
borrowed material name/token без владения ресурсами, I/O или allocations.
Результат сохраняет query-time feet и отдельный landing candidate. Если старый
snapshot true, материал остаётся от precheck даже после движения к другой
поверхности; звук при этом может испускаться уже от новой позиции персонажа.
Terrain material определяется по query-time transform XZ, не hit.point.

`NormalBranch::MoveAndLanding` означает достижение соответствующей source
ветки: disabled controller/нулевое displacement не отменяют postcheck.
`LocalLoadingBlocked`1331–1337 сохраняет precheck и пропускает post/landing.
Missing/unexpected post sample — явная ошибка, не подстановка старого материала.
CCT override передаётся caller-ом только после `(local||server)&&enabled&&grounded`;
сам по себе miss+override может дать grounded=true, но material=None.
CLIMB/SWIM/DRIVING/SITTING — отдельные source branches; их готовый check можно
сохранить отдельно. Выбор Tile/Water и runtime eligibility остаются у адаптера.

Landing candidate не равен звуку: рабочий signed velocity в фазе Move, non-prone,
abs(vy)>1, non-dedicated, !resim и выбранный ненулевой clip проверяются отдельно.
`Player::landing_impact()` остаётся native descending-contact diagnostic, не
эквивалентом этого source velocity. Resim обновляет query state; remote Update
1633–1640 имеет иной route без local velocity/resim guards. Этот helper не
расширяет поддержку remote/swim/vehicle и не меняет physics solver.

Helper и regressions проверены:13unit+4geometry→phase→tracker, combined730,
Clippy/release PASS; independent source review без P1/P2. C4 ниже подключает
этот helper к игровому клиенту и обычному запуску без surface override. Fixed60Hz
вместо frame Update/Time.time и Unity/PhysX boundary остаются явно незакрытыми.

## AUDIO-001B2C4: автоматические поверхности в обычной игре

Source `d4dad7ef`, tree `922b91d6`; receipt
[2026-12-11-audio-contacts.json](reports/2026-12-11-audio-contacts.json).
Отдельный `cache::surfaces::runtime::EffectiveSurfaces` format1 связывает exact
scene/C1 bytes и C007 witness. Compiler принимает только шесть проверенных
Tutorial GUID: verified DAT, source graph, полные component inventories и
необходимые no-op repairs. Fresh cook дал49records:29included/20layer17excluded.
Unknown eligibility не принимается; ближайший unknown material остаётся
препятствием, без поиска слышимой поверхности сквозь него.

Контекст `settled_static_intact`: normal native client, все выбранные объекты
активны/conditions satisfied, rubble intact255 с положительным health, нет
external Rigidbody/parent, editor/holiday и последующих мутаций. Это явные
условия текущей native-сцены. SDK LandscapeTile layer20/tagGround подтверждены;
enabled/active/nontrigger/noRB — условия native construction, не Unity snapshot.
Общий evaluator произвольных SDK runtime states этим не реализован.

`client::audio::contacts::ContactWorld` создаёт плотные flags/token IDs на startup.
Successful query не делает I/O, allocation или locks. Material name заимствуется
из immutable cache; terrain sampling использует query-time feet и native Z.
PRE/POST выбираются по старому source cached state; начальный loading check
выполняет реальный probe. CCT-grounded miss не восстанавливает material.
`selected_materials` считает выборы при queries, включая начальный/PRE/POST;
ladder overrides добавляются отдельно. Это не число воспроизведённых шагов.

765 ordinary invocations/689unique/76reused, fmt/Clippy/release,15targeted
no-default cache tests,9compiler/I/O и8contact tests PASS. Независимые reviews
cache/producer и client wiring без P1/P2. GPU regressions:11GPU functions,
4isolated children; incidental CPU geometry test выполнен при компиляции и не
используется как performance baseline. Exact PR CI48675691220 —4/4SUCCESS.

Оригинальный Tutorial release trace:1200frames,374fixed ticks, без override,
335Tile_Static selections,2footsteps+2landings,4scheduled/4completed,
51656non-silent output frames; backend/contact/motion/Vulkan errors0.
Это output proof, не подтверждение физической слышимости. Original terrain
field ранее проверен на262144cell centres, routing покрыт synthetic tests;
отдельного игрового trace по original terrain/каждому объекту в этом срезе нет.

Desktop entrypoint `D:\UnturnedRust\play-tutorial.cmd` теперь использует
`releases/audio-contacts-d4dad7e` и `cache/movement-contacts-d4dad7e` на D.
Трёхкадровый entry smoke: IMMEDIATE,366clips, backend startup без ошибки,
surface override отсутствует. Idle smoke не обязан воспроизводить записи.
Fixed60 cadence, finite terrain/PhysX boundaries, remote/swim/vehicle sounds,
moving attached3D/Unity DSP и полный audio parity остаются отдельной работой.

Проверены последующие наблюдения коротких W/CLIMB/камеры: три новые regressions,
combined768/fmt/Clippy PASS, production rules прежние. SDK timer может пропускать
короткие принятые движения между deadline; CLIMB явноTile; Small17 camera может
оставить CCT-grounded без sound material. Положительные контроли и границы —
[отдельная проверка](reports/2026-12-11-audio-observations.md).

## Синхронизация тестового движения

`advance_with_timing` использует ту же проверку времени, что и `advance`. Эталон SDK для интервалов и условий приведён выше. Визуальная привязка — отдельное решение клиента. Для `--character-step-sync` запрос шага завершает полцикла. Сброс таймера при остановке или обработанном приземлении не создаёт второй звук. В [проверке на Tutorial](reports/2026-12-15-step-sync.json) запись о завершённом воспроизведении относится к микшеру. Время физического вывода звука относительно показа кадра не измерялось.

## Шаги в игровой сцене

[Замеры на d171f269](reports/2026-12-16-ground-sync.json) с настройками skin-43e748e охватывают 15 045 кадров. В четырёх запусках с разрешениями 1280×720 и 3440×1440 и двумя вариантами выбора клипа поверхность определилась автоматически как Tile_Static. Все 20 команд ходьбы, 20 бега и 8 приземлений дошли до микшера. В паузе и полёте лишних шагов нет. Датчик поверхности в обоих случаях увидел землю на такт раньше опоры контроллера. Повторного приземления на следующем такте нет.

От запроса до начала смешивания медиана 5,26 мс, 95-й процентиль 9,11 мс. Первая отправка кадра с позой не раньше такта события происходила через 18,15 мс по медиане. Отдельная оценка драйвера от вызова до вывода составляла около 32 мс. Диагностическая сборка выводила тишину. Эти интервалы не определяют задержку между динамиком и экраном.

Начало сигнала в выбранных шагах после изменения высоты тона занимает до 0,519 мс. У приземления после прыжка это 0,066 мс для записи 319 и 91,464 мс для записи 80. Для восьми шагов после переходов разность между тактом запроса и ближайшим пересечением подошвой нулевой высоты при движении назад составила от −9,3 до +13 тактов. Такое пересечение не задаёт опору в клипе. Общую поправку времени по этим измерениям вводить нельзя. Оставляем независимые часы движения и звука.
