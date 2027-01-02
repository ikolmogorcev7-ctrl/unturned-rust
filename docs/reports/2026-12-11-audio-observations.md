# Проверка коротких шагов, лестницы и камеры — 11 декабря 2026

Проверены сообщения пользователя после включения обычного звука AUDIOC4.
Производственный Rust, опубликованные EXE, scene/cache и правила таймера не
менялись. Добавлены только три regression tests. Это сверка pinned SDK и
детерминированных native сценариев; оригинальная Unity-игра в пользовательской
позе и точный временной trace клавиатуры не запускались.

## Короткие нажатия W

Pinned SDK c8f74c43e229e0510f246b17c0650c050ae0d203,
`Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs`:
initial timestamp2051; strict elapsed > 2.1f/speed1627; timestamp update1629
предшествует moving/ground/stance/material gates1643–1653. Local isMoving
обновляется по принятому simulate input1175, не по пройденному расстоянию.
Отпускание/повторное нажатие не сбрасывает timer; moving time не накапливается.

Два integration tests в `engine/tests/motion_audio_taps.rs` используют настоящий
Player на AABB полу Y1, geometry probe, SourceGroundState и MotionSoundTracker:

- 112 ticks, восемь принятых однокадровых импульсов W при tick%14==2: путь
  около0.6м, grounded/известный Wood_Static подтверждены геометрией. Все четыре
  deadline28/56/84/112 попадают в idle: запросов шагов0. Последующее удержание
  до140 даёт один FootstepWalk на140, без reset timer.
- Те же восемь ticks движения и путь, импульсы27/28,55/56,83/84,111/112:
  четыре FootstepWalk на28/56/84/112. Положительный контроль отличает timer
  gating от сломанной регистрации принятого движения.

Оба tests PASS. Это воспроизводит возможность «движение было, звука нет» по
source cadence, но не доказывает конкретный ритм пользователя. Frame Update
SDK и native fixed60 могут по-разному попасть на границу времени. Press/release
целиком между native ticks теряется и для движения; он не объясняет уже
принятое маленькое перемещение. Сброс timer на каждое W изменил бы механику.

## Звук лазания по лестнице

SDK checkGround743–751 задаёт CLIMB grounded и materialName="Tile" раньше
generic collider.sharedMaterial758–766. simulateCLIMB1106–1109 обновляет intent;
footstep815–818 использует Run только для SPRINT, потому CLIMB вызывает Walk.
Native contacts разделяет Ladder=>Tile и обычную опору=>shared material,
например Wood_Static. Это разные режимы, а не определение по видимой текстуре.

Проверен неизменный native bank SHA61f850ce27eed7959367bc513943936c54dbf9f4c9b4b94bc2435b1a3d6590bf:
единственная surface a774706cb88d411a90fe9f0f8f575eec имеет aliases
Tile/Tile_Dynamic/Tile_Static. Walk definition index10,
`CAB-13bab8a01683773dc7e9ece82d58bc7a:8110146723346202946`,22 nonnull clips,
volume1,pitch0.95..1.05. Run9/Land0 отдельны. Существующий native original bank
output proof и synthetic ladder override test сохранены; новый CLIMB gameplay
trace не выполнялся. Само слово Tile не доказывает субъективный тембр/слышимость.

## Тишина на камере

C007/C4 Camera_0 GUIDdaa453b1ed27491ea396a67fb2c0503f имеет Small/layer17,
Destroy/Is_Clutter=true и Metal_Dynamic. DAT174bytes,
SHA98a325807687f333550053516b164fad957d1739b152ef29fd6e0625ff69e28a.
SDK RayMasks126: BLOCK_COLLISION0x1c39c000 исключает layer17. PlayerMovement728–735
очищает material и выполняет короткий spherecast; CCT override738–740 может
оставить grounded=true без hit и без material. Landing780–781/steps1651–1653
без материала звук не воспроизводят.

Новый `excluded_small_camera_support_does_not_invent_metal_or_distant_terrain_sound`
PASS: камера-образный box layer17/Small с Metal_Dynamic и явным caller CCT
grounded=true; floor вне короткого probe. Результат grounded=true/material=None, без выдуманного
Metal/terrain. Контроль с той же геометрией на layer16 возвращает Metal_Dynamic.
Это synthetic контроль фильтра, не изменение оригинального профиля камеры.

Тишина ожидаема только если нет другого eligible hit в объёме query; соседняя
стена/пол/край могут дать материал. У source spherecast нет slope filter.
Native request counters могут расти без logical ACK/playback; они не означают
услышанный звук. Пользовательская screenshot сохранена только на D:
`D:\UnturnedRust\agents\agent-1\outputs\camera-user-2026-12-11.png`,
SHA256d669f60d53cf298fd87bb8a22099edc6640f2195f18f52da8956037f86ec724a.

## Проверки и границы

Полный workspace после трёх новых tests:768 invocations/692unique/76reused,
failed0. Fmt и Clippy workspace/all-targets/locked/-Dwarnings PASS.
Логи на D: audio-c4-observations-tests.log и audio-c4-observations-clippy.log.
Повторный release/GPU/audio output не требовался: изменены только tests/docs,
производственная реализация остаётся d4dad7ef. C4 actual output/frozen/entry/CI
доказательства — [audio-contacts receipt](2026-12-11-audio-contacts.json).
Отдельная exact-head CI проверка этого test checkpoint фиксируется в PROGRESS.
Независимый readonly source/test review: P1/P2 нет; уточнён комментарий о
положительном camera control без CCT override. Операции проверки не изменены.
