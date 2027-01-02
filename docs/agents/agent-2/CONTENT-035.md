# CONTENT-035 — когда движутся ноги и запрашивается звук шага

[Задание](../../assignments/CONTENT-035.md) · [Числа и контрольные суммы](content035/checks.json) · [Повторение расчёта](#повторение)

**У семи движений в клиенте и у шагов разные часы.** За 600 тактов ходьбы получилось 21 обращение за звуком и 21 пересечение плоскости при движении подошвы назад на каждой сетке. Ни один запрос не пришёлся точно на конец такого интервала. В приседе получилось 11 запросов без зарегистрированных пересечений. По этим данным нельзя назначать звуковые маркеры. Ниже отдельно приведены правила программ, численная модель и границы измерений.

## Что определяет SDK

Сверены 13 файлов пользователя с деревом `c8f74c43e229e0510f246b17c0650c050ae0d203` через `git --no-lazy-fetch ls-tree` и SHA-1 объекта с заголовком Git. В отчёте приведены также SHA-256. Сценарий ограничен локальным персонажем на сухой ровной опоре.

1. [Намерение игрока](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerStance.cs#L803-L856) проходит через [выбор стойки](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerStance.cs#L675-L713) и [проверки перехода](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerStance.cs#L328-L386). Для спринта нужны стойка стоя, движение, запас выносливости и прочие разрешения. [Выносливость расходуется](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerLife.cs#L1794-L1813). В локальном [FixedUpdate](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerInput.cs#L1524-L1544) [стойка вычисляется до текущего движения](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerInput.cs#L1574-L1591), поэтому проверка спринта видит ранее записанный `isMoving`. При штатных [0,02 с](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/ProjectSettings/TimeManager.asset#L4-L9) и [SAMPLES = 4, RATE = 0,08 с](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerInput.cs#L878-L884) это один обычный расчёт на четыре фиксированных вызова, номинально 12,5 в секунду. См. также [счётчик](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerInput.cs#L1717-L1721) и отдельный [повтор симуляции](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerInput.cs#L1327-L1336).
2. [PlayerMovement](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L1051-L1067) берёт ввод X/Z. [На земле](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L1173-L1185) движение определяется модулем хотя бы одной компоненты больше 0,1. Упор в стену может сохранить намерение. [Базовые скорости](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L91-L96) умножаются на [1 + 0,25 × мастерство упражнения](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L293-L325) и [множители плагина, одежды и предмета](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L125-L129). Это заданная скорость. [Трение и уклон](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L1222-L1271) и [проход контроллера](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L1339-L1349) влияют на реальный сдвиг. Для удалённого игрока [проверка движения другая](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L1804-L1824).
3. В [Update](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerAnimator.cs#L1259-L1265) у [локального Third](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerAnimator.cs#L1375-L1391) и [удалённого Third](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerAnimator.cs#L1554-L1561) вызывается [выбор Move по isMoving и стойке](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerAnimator.cs#L932-L960). Без движения выбирается [Idle](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerAnimator.cs#L1002-L1014) ([Stand или Crouch](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Animations/Characters/Human/Basic/Idle/Animation.fbx.meta#L165-L170)). Отдельной проверки контакта в этом выборе нет. [CharacterAnimator.state](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/CharacterAnimator.cs#L145-L153) проверяет наличие клипа и вызывает CrossFade с [0,25 с](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/CharacterAnimator.cs#L11). Явной перемотки, записи фазы или привязки времени этих трёх циклов к скорости в проверенной цепочке нет. [Изменение скорости](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/CharacterAnimator.cs#L98-L105) доступно, например [для велосипеда](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerAnimator.cs#L969-L973). [Числа 8, 10 и 6](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerAnimator.cs#L30-L34) из [PlayerAnimator.speed](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerAnimator.cs#L551-L566) участвуют в [покачивании вида от первого лица](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerAnimator.cs#L1408-L1415).
4. [Third.m_Animations](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Resources/Characters/Player_Client.prefab#L1241-L1249) связан с [GUID Move](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Animations/Characters/Human/Basic/Move/Animation.fbx.meta#L2) и [таблицей fileID](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Animations/Characters/Human/Basic/Move/Animation.fbx.meta#L135-L143). У [Animation](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Resources/Characters/Player_Client.prefab#L1271-L1274) автоматический запуск и AnimatePhysics выключены. В метаданных выбранных движений перечислены `wrapMode=2`, `loop=0`, `loopTime=0` и пустые списки событий. [animationType=1](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Animations/Characters/Human/Basic/Move/Animation.fbx.meta#L638). Источник времени — интервалы между границами дубля при [30 кадрах/с](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Animations/Characters/Human/Basic/Move/Animation.fbx#L16822). В таблице такты для расчёта при 60 Гц и единичной скорости.

| Стойка | м/с без модификаторов | Слот с нуля и fileID | Дубль и кадры | Длина, такты |
|---|---:|---|---|---:|
| STAND | 4,5 | 3 / 7400008 | [Move_Walk](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Animations/Characters/Human/Basic/Move/Animation.fbx#L14710-L14713) · [0…29](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Animations/Characters/Human/Basic/Move/Animation.fbx.meta#L251-L274) | 58 |
| SPRINT | 7 | 4 / 7400010 | [Move_Run](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Animations/Characters/Human/Basic/Move/Animation.fbx#L10601-L10604) · [0…19](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Animations/Characters/Human/Basic/Move/Animation.fbx.meta#L316-L339) | 38 |
| CROUCH | 2,5 | 6 / 7400012 | [Move_Crouch](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Animations/Characters/Human/Basic/Move/Animation.fbx#L6513-L6516) · [0…29](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Animations/Characters/Human/Basic/Move/Animation.fbx.meta#L381-L404) | 58 |

**По этим файлам остаются неизвестными** фактические веса и время AnimationState при повторном CrossFade, запуск с нуля либо продолжение после выключения, порядок Update разных компонентов и точная фаза показа относительно звука. Отсутствие явной перемотки в C# не доказывает непрерывную фазу в Unity.

## Откуда берётся запрос шага

[Инициализация](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L1966-L1971) [запоминает Time.time](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L2046-L2052). В [PlayerMovement.Update](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L1496-L1513) [проверяется строгое превышение 2,1 / speed](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L1622-L1659). Это один шанс за вызов. Время сразу заменяется текущим до фильтров опоры, движения, положения лёжа, воды и наличия материала. Поэтому и в покое таймер может продвинуться. Остаток не переносится. Успешный путь [приземления](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L777-L812) также обновляет время, см. [локальные условия](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L1346-L1361). У удалённого игрока проверка опоры и приземления есть и внутри таймера.

[Выбор материала](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L726-L768) использует физическую поверхность. [Звук шага](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L815-L839) для спринта — FootstepRun, для ходьбы и приседа — FootstepWalk. При нулевом навыке скрытности коэффициент до множителя материала равен 0,125 или 0,0625 в приседе. Отсутствующие определение или клип могут оставить запрос без звука. Время выхода аудио на устройство неизвестно.

## Что делает клиент на проверенной базе

- [Запрос позы и ввод](../../../crates/client/src/main.rs#L714-L761) → [принятая стойка](../../../crates/engine/src/player.rs#L246-L274) → [скорость](../../../crates/engine/src/player.rs#L470-L481) по [базовым значениям](../../../crates/engine/src/stance.rs#L91-L101). Здесь спринт задаётся Shift стоя. Шкала выносливости SDK в этой ветке не воспроизводится. [Звуковой отсчёт и передача намерения](../../../crates/client/src/main.rs#L890-L959) используют итоговую стойку. Звуковая опора может браться из отдельной проверки. [Таймер](../../../crates/engine/src/motion_audio.rs#L162-L211) сохраняет строгое сравнение, обновление до фильтров и сброс при обработанном приземлении. [Громкость](../../../crates/engine/src/motion_audio.rs#L252-L265) учитывает присед. При отсутствии ресурса или аудиовыхода счётчик запросов сам по себе не подтверждает воспроизведение.
- [Старт звуковых часов с нуля](../../../crates/client/src/main.rs#L1600). На такте i время равно i × [f32(1/60)](../../../crates/engine/src/lib.rs#L25) с умножением в f64. Порог сначала вычисляется в f32, затем расширяется. [За кадр](../../../crates/client/src/main.rs#L973-L1005) может пройти от нуля до нескольких тактов. Реальное время кадра ограничивается 250 мс. Это другой источник времени, чем Time.time в Update. В тесте без реального времени один такт на кадр и [alpha = 1](../../../crates/client/src/main.rs#L595-L603).
- Для [семи клипов](../../../crates/client/src/character_capture/world/inputs.rs#L135-L155) [синхронизация по таймеру запрещена](../../../crates/client/src/character_capture/world/inputs.rs#L201-L211). [Выбор](../../../crates/client/src/character_capture/world.rs#L245-L264) использует [принятую стойку и намерение](../../../crates/client/src/character_capture/ground_motion.rs#L48-L68) даже при нулевом сдвиге. Старт с [IdleStand](../../../crates/client/src/character_capture/world.rs#L110-L121), [смешивание за 15 тактов](../../../crates/client/src/character_capture/ground_motion.rs#L90-L129) с сохранением предыдущих весов при смене цели. [Расчёт позы](../../../crates/client/src/character_capture/world.rs#L281-L292) передаёт [общие ticks и alpha активным клипам](../../../crates/client/src/character_cpu/bridge/clip/ground.rs#L122-L156). Нулевой вес пропускается. Для [циклов](../../../crates/client/src/character_cpu/bridge/clip/ground.rs#L44-L49) [время выборки](../../../crates/engine/src/animation_clip.rs#L331-L356) при ticks > 0 равно `(ticks − 1 + alpha) mod D`, при нуле равно нулю. Последняя дробная выборка защищена от округления через шов. При повторном входе движение получает текущую общую фазу.

## Десять номинальных секунд

Стабильный выбранный режим с полным весом с начала окна, без начального перехода, множителей скорости, прыжков и приземлений. Есть ввод, выносливость и подходящая опора с материалом. Начало часов и предыдущая отметка равны нулю. В таблицах показан расчёт по коду, без запуска клиента. Поза на каждом из 600 тактов проверена отдельно от звука на паре собственных противоположных треугольных сигналов с периодом D. Сохранён хеш последовательности из трёх байтов на такт — фаза и два значения со смещением 128. Это проверка выбора фазы без извлечения движений.

| Режим | Порог, с | Интервал Rust, тактов | Запросы, первый…последний такт | Целые циклы и остаток при alpha=1 | Первые четыре фазы при запросе |
|---|---:|---:|---|---|---|
| Ходьба | 0,466666639 | 28 | 21, 28…588 | 10 + 20/58 | 28, 56, 26, 54 |
| Бег | 0,299999982 | 18 | 33, 18…594 | 15 + 30/38 | 18, 36, 16, 34 |
| Присед | 0,839999974 | 51 | 11, 51…561 | 10 + 20/58 | 51, 44, 37, 30 |

Для ходьбы и бега 28 и 18 шагов времени по 0,016666667536 с уже **больше** соответствующих порогов. Расчёт с точной десятичной дробью 2,1 и точной сеткой 1/60 дал бы при равенстве задержку ещё на один такт. При alpha=0 показ отстаёт от конца такта на один отсчёт. Фаза звукового запроса в таблице привязана к концу такта, момент показа и задержка микшера могут отличаться.

**Условный расчёт по формуле SDK.** Для проверки чувствительности задаём идеальные метки `f32(start + i / Hz)`, вычитаем в f32 и каждый раз отсчитываем от последнего срабатывания. Таблица показывает число запросов при разных частотах вызова Update и начальной эпохе. Связь с фазой в отчёте при 60 Гц предполагает непрерывный цикл с нулевой фазы и скоростью 1. Реальные метки Unity и активность клипа не измерялись.

| Режим | 30 Гц | 60 Гц | 120 Гц | 60 Гц со старта на 1000 с | Интервалы в вызовах при 60 Гц со старта на 0 |
|---|---:|---:|---:|---:|---|
| Ходьба | 20 | 21 | 21 | 21 | 14 раз по 28, 7 по 29 |
| Бег | 31 | 32 | 32 | 31 | 13 раз по 18, 19 по 19 |
| Присед | 11 | 11 | 11 | 11 | 11 раз по 51 |

### Сопоставление с измеренной геометрией

[Критерий пересечения](../../../crates/client/src/character_capture/world/contact_probe.rs#L15-L42) — минимум Y выбранных точек подошвы перешёл из положительного значения в неположительное. Знак изменения среднего Z разделяет движение назад и вперёд. [Минимум всей сетки](../../../crates/client/src/character_capture/world/contact_probe.rs#L54-L98) измеряется отдельно. Повторяем только интервалы из [отчёта о контакте](../../../docs/reports/2026-12-16-ground-contact.json#L16-L20) на той же сетке времени, без повторного измерения. Сравнение ниже требует точного совпадения такта запроса Rust с правой границей интервала. Это диагностический критерий с разрешением в один такт.

| Режим | Концы интервалов назад, модели 0 / 1 | Концы вперёд, модели 0 / 1 | Всего назад / вперёд за 600 тактов на каждой модели | Совпало назад / вперёд |
|---|---|---|---|---|
| Ходьба [0](../../../docs/reports/2026-12-16-ground-contact.json#L37-L73) · [1](../../../docs/reports/2026-12-16-ground-contact.json#L185-L221) | 7, 35 / 6, 33 | 3, 32 / 2, 31 | 21 / 21 | 0 / 0 |
| Бег [0](../../../docs/reports/2026-12-16-ground-contact.json#L76-L112) · [1](../../../docs/reports/2026-12-16-ground-contact.json#L224-L260) | 6, 24 / 6, 24 | 7, 25 / 7, 25 | 32 / 32 | 4 / 0 |
| Присед [0](../../../docs/reports/2026-12-16-ground-contact.json#L129-L141) · [1](../../../docs/reports/2026-12-16-ground-contact.json#L277-L289) | нет / нет | нет / нет | 0 / 0 | 0 / 0 |

При переносе ноги подошва тоже пересекает плоскость. Из направления нельзя вывести момент звука или гарантированный контакт. В приседе минимум **всей сетки** ниже нуля все 58 отсчётов, крайние значения −0,2241 м на такте 16 и −0,2270 м на 41. Пустой список пересечений не доказывает неподвижность стоп.

### Присед и прерывание жестов

- [Изменение стойки](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerStance.cs#L280-L305) меняет [высоту капсулы](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L49-L51) и [центр](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L241-L285) до 1,2 и 0,6 м. Выход ограничен [порогом 0,5 с](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerStance.cs#L17) от последней соответствующей проверки и [свободным местом](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerStance.cs#L348-L386). [Локальный Third](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L1739-L1752) следует за интерполированной позицией. Смещение −0,1 у [нелокального Third](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs#L1827-L1839) относится к положению лёжа. [Смещение 0,1 в приседе](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerAnimator.cs#L1032-L1043) применяется [вдоль направления головы](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanAnimator.cs#L29-L76). Там же при проигрывании жеста плечи временно переподчиняются голове. Основания поднимать весь персонаж на глубину самой низкой вершины нет.
- В SDK [запрос владельца](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerAnimator.cs#L804-L845) проходит ограничения. Принятые [Wave и Salute](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerAnimator.cs#L769-L778) вызывают play без сглаживания и сразу освобождают состояние жеста. Это допускает замену ещё играющего клипа. [Передача Third](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerAnimator.cs#L334-L369) → [проверка наличия, Stop предыдущего и Play нового](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/CharacterAnimator.cs#L140-L199). Отсутствующий у конкретного компонента клип оставляет прежний. Остановка по имени затрагивает только совпадение. [Остановка длительных жестов при смене стойки](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerStance.cs#L388-L411) эти два имени не перечисляет. [Выбор ветвей](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerAnimator.cs#L1709-L1710) и [слой 1](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/CharacterAnimator.cs#L36-L63) дают оба плеча с головой для Wave и правое плечо для Salute.
- В клиенте [G и J выбирают жест, K останавливает](../../../crates/client/src/character_capture/world/gestures.rs#L35-L88). У [Wave](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Animations/Characters/Human/Basic/Gestures/Animation.fbx.meta#L395-L408) 39 интервалов, у [Salute](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Animations/Characters/Human/Basic/Gestures/Animation.fbx.meta#L525-L538) 49. При пересчёте из 30 Гц в 60 Гц это [78](CONTENT-033.md) и [98](CONTENT-034.md) тактов. [Часы](../../../crates/client/src/character_capture/gesture_clock.rs#L42-L111) начинают жест на границе симуляции, повтор запускает заново, последний ключ включён, позже слой снят. [Меняется локальное преобразование выбранного узла](../../../crates/client/src/character_cpu/bridge/clip/ground.rs#L115-L156), фаза ног продолжается. [Проверка смены](../../../crates/client/src/character_capture/world/gestures/probe.rs#L78-L124) на 29,875 → 30 и [результат INT034](../../../docs/reports/2026-12-16-integration-34.json#L55-L101) показывают скачок до 1,598 м против 2–4 мм при продолжении. При старте Salute на 30 [на 128 ещё виден последний ключ, на 129 уже походка](../../../docs/reports/2026-12-16-integration-34.json#L218-L268). Это ранее принятые измерения. Граница завершения и величина скачка в Unity остаются неизвестными.

## Минимальные проверки для ведущего

Записывать на каждом такте принятую стойку, намерение, опору, скорость, предыдущую и текущую отметки таймера, запрос и результат выбора ресурса. Для позы фиксировать ticks, alpha, веса, время активного клипа и направление каждой подошвы. Для стабильного окна исключить [автопрыжок сценария на такте 30](../../../crates/client/src/main.rs#L707-L741). Сначала сравнить запись с таблицами без изменения алгоритмов.

- **Ходьба.** 20 тактов движения, 20 покоя и повторный вход. При alpha=1 на такте 41 фаза 41, на 55 полный вес с фазой 55. Сброс на границе 40 дал бы 1 и 15. Проверка таймера на 28 в покое расходуется, запрос на 56. Отдельно повторить с удержанием движения у стены для различения намерения и пройденного пути.
- **Бег.** При тех же 20/20 с удержанием Shift в Rust фазы на 41 и 55 равны 3 и 17. Запрос после покоя на 54. При непрерывном беге сравнить 600 тактов с разной частотой показа. Ожидаются те же 33 запроса. Для различения вариантов SDK нужны реальные метки Update, веса и время AnimationState до и после повторного входа. Одного счётчика кадров недостаточно.
- **Присед.** При 20/20 с сохранённой стойкой фазы 41 и 55, запрос на 51. Отдельно на ровной опоре 600 тактов сравнить 11 запросов с Y обеих подошв, корня и центра капсулы. Под низким потолком сверить отказ в подъёме. Это отделяет ошибку размещения от особенностей позы.
- **Жесты.** Сравнить продолжение Wave и замену на 30 с одинаковой фазой ног, затем K в середине и прохождение конца без отмены. Если нужна плавность, отдельно проверить короткое смешивание выбранных ветвей. Такой режим был бы улучшением клиента, прямой вызов SDK его не подтверждает.

## Повторение

Из корня проверенной ревизии в PowerShell указать в `$py` интерпретатор Python 3. В проверке использован CPython 3.13.14. Команда читает два файла отчётов. Для таблиц использованы только синтетические часы и позы. Предыдущий отчёт нужен для сопоставления с интервалами подошв. Форматы полей указаны в [checks.json](content035/checks.json).

```powershell
& ./tools/dev.ps1 -Agent 2 -EnvironmentProbe | Out-Null
@'
from collections import Counter
import hashlib, json, struct
from pathlib import Path

def f(x):
    return struct.unpack("<f", struct.pack("<f", x))[0]

def timer(speed, hz=60, start=0, sdk=False):
    last = f(start)
    requests = []
    period = f(f(2.1) / speed)
    for i in range(1, 10 * hz + 1):
        now = f(start + i / hz) if sdk else i * f(1 / 60)
        elapsed = f(now - last) if sdk else now - last
        if elapsed > period:
            requests.append(i)
            last = now
    return requests

def stamp(samples):
    gaps = [b - a for a, b in zip([0] + samples, samples)]
    return [len(samples), samples[0], samples[-1],
            sorted([k, v] for k, v in Counter(gaps).items())]

def shape(i, d):
    p = i % d
    return d - 4 * min(p, d - p)

def simulate(name, speed, d):
    native = timer(speed)
    period = f(f(2.1) / speed)
    assumed = timer(speed, 60, 0, True)
    sdk = {f"{hz}@{start}": stamp(timer(speed, hz, start, True))
           for hz, start in [(30, 0), (60, 0), (120, 0), (60, 1000)]}
    trace = bytes(x for i in range(1, 601)
                  for x in (i % d, 128 + shape(i, d), 128 - shape(i, d)))
    rows = []
    for rec in ground["measurements"]:
        if rec["clip"] != name:
            continue
        m = rec["measurement"]
        assert m["ticks"] == d
        counts = {}
        for direction in ("rearward", "forward"):
            ends = [r[2] % d for r in m["descending_brackets"] if r[3] == direction]
            assert len(ends) == len(set(ends))
            visits = [i for i in range(1, 601) if i % d in ends]
            counts[direction] = [len(visits), len(set(visits) & set(native))]
        rows.append([rec["mesh"], counts])
    assert len(rows) == 2
    return dict(period_s=period, native=stamp(native), sdk_scenarios=sdk,
                native_request_phase_ticks=[i % d for i in native],
                sdk60_unit_rate_phase_ticks=[i % d for i in assumed],
                idle40_first_native_request=next(i for i in native if i > 40),
                cycles_remainder=list(divmod(600, d)), pose_trace_sha256=hashlib.sha256(trace).hexdigest(),
                reentry_ticks=[41 % d, 55 % d], contact_counts=rows)

ground = json.loads(Path("docs/reports/2026-12-16-ground-contact.json").read_bytes())
cases = {s: simulate(s, v, d) for s, v, d in
         [("Move_Walk", 4.5, 58), ("Move_Run", 7, 38), ("Move_Crouch", 2.5, 58)]}
report = json.loads(Path("docs/agents/agent-2/content035/checks.json").read_bytes())
assert cases == report["cases"]
print("PASS: 3 modes, 15 schedules, 1800 pose samples")
'@ | & $py -B -X utf8 -
if ($LASTEXITCODE) { throw 'Timing comparison failed' }
```

Повторный расчёт PowerShell проверил 15 расписаний, 318 запросов суммарно по сценариям и хеши 1800 синтетических поз с независимым пошаговым изменением фазы. Никаких клипов заново не создавалось. В этом задании не запускались игра, Unity, аудиоустройство, GPU или общая локальная сборка. Проверки репозитория выполняются на GitHub.
