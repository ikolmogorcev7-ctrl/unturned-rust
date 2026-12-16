# Контрольные записи разработки

Обновлять после каждого завершённого этапа. Это краткая точка восстановления
контекста; результаты и ограничения подробно описаны в связанных документах.

## Текущее состояние — 16 декабря 2026

- Репозиторий: `ikolmogorcev7-ctrl/unturned-rust`, приватный.
- Рабочая ветка: `codex/native-foundation`; исходная `main` содержала только README.
- Рабочая копия текущего ПК:
  `D:\UnturnedRust\repo` (перенесена 9 декабря по требованию пользователя).
- [Draft PR №1](https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/1).
- **Очередь после `c38ab6e`.** Проверка шага разделена между звуком в сцене, [началом клипа](assignments/CONTENT-043.md) и [временем показа](assignments/GPU-044.md). После неё по решению владельца идут лестницы, функциональный инвентарь, затем удержание и взаимодействие.
- **Шаги и приземление, `a01eae2`.** [Две сетки и 2 080 отсчётов](reports/2026-12-16-ground-stride.json) на ровном полу. Инерция сохраняется, в воздухе запросов шага нет, при касании один запрос приземления. После его успешной обработки при непрерывном движении следующий шаг через 28 тактов ходьбы или 18 бега. Дальше измерить задержку вывода звука. Таймер, графика и запуск сохранены.
- **[INT042](reports/2026-12-16-integration-42.json).** Приняты №84 и №85, на каждое слияние по четыре успешные проверки. В `3a04c7e` проверены 192 состояния у стены с моделью рук и без неё. Вид и фаза действия сохраняются у препятствия, ручная смена по H не сбрасывает время. Эффект предмета проверен только на модели.
- **Базовый вид персонажа.** На рабочем столе `skin-43e748e`. Профиль собран через `compose_surface` с прежним цветом кожи и лицом без слоёв одежды. На обеих сетках проверены все пиксели. Проверены кадры тела и рук, семь сценариев на 3440×1440 до и после смены запуска. Клиент, анимации и меню прежние. Версия с одеждой `camera-43e748e` сохранена.
- **[Взгляд и камера у стены](reports/2026-12-16-vertical-look.md)**. В `7f57c51` голова и корпус следуют за вертикальным взглядом. В выпуске `camera-43e748e` вид меняется вручную по H. 1 823 теста пройдены, 64 захвата Vulkan и 18 запусков на 3440×1440 проверены. В упоре лёжа возможны видимые края модели (CAM-03). Сохранён `motion-19d9fbc`. Следующая отдельная проверка — отчёты №84 и №85.
- **[Инерция прыжка и боковой наклон](reports/2026-12-16-air-lean.md)**. В `a73ff06` и `ace90d5` сохранена горизонтальная скорость в воздухе с учётом контактов. В `19d9fbc` удержание Q/E наклоняет камеру первого лица или корпус в третьем. Короткое нажатие от третьего лица выбирает плечо. Прошли fmt, Clippy, release, 1815 тестов workspace при 78 пропущенных, 1186 проверок границ. 16 кадров Vulkan, 9 сценариев движения, 14 проверок запуска. На рабочем столе motion-19d9fbc, сохранён menu-50368ad. Отдельно проверить вертикальный взгляд с креном и принять №84 и №85.
- **[Круг лиц и фон](reports/2026-12-16-face-ring-blur.md)**. В `5c84141` лёжа доступны лица, ввод жестов отключён. В `50368ad` уменьшена пикселизация при увеличении изображения за меню. При 3440×1440 дополнительные 0,624 мс GPU по медиане средних за три пары с открытым меню на RTX 5060 Ti. См. UI-02. Прошли fmt, Clippy, release, 1805 тестов workspace, 78 пропущены, 1186 проверок границ. 20 запусков Vulkan с захватом и 14 через CMD. На рабочем столе menu-50368ad, сохранён actions-c1600d0. Дополнительные [проверки рук на лестнице](reports/2026-12-16-pose-actions.md) пройдены. Далее наклон тела за камерой и независимые проверки CONTENT-042 и GPU-043.
- **[INT041](reports/2026-12-16-integration-41.json), [действия в двух видах](reports/2026-12-16-pose-actions.md)**. Приняты №82 и №83. В `c1600d0` один отсчёт для тела и рук, команды вне меню, разные маски и варианты по данным. 30 целевых тестов и полный набор из 1803 успешных и 78 пропущенных, fmt, Clippy, release и 1186 проверок границ. 16 сценариев Vulkan и 10 запусков до и после обновления CMD. На рабочем столе actions-c1600d0, сохранён hands-6858162. Остаются ANI-03/04, игровые действия и привязки предметов. Далее проверки CONTENT-042 и GPU-043, у ведущего наклон тела за камерой.
- **[Руки от первого лица](reports/2026-12-16-first-person-arms.md) в `6858162`**. Меню `2bc8548` прошло GitHub 49744813652 и 49744823054. Руки и рукава используют 144 треугольника основной сетки. 12 целевых тестов, 1797 успешных в workspace, 78 пропущены, fmt, Clippy и release прошли. 17 сценариев Vulkan и по пять запусков до и после обновления CMD. На рабочем столе hands-6858162, предыдущий выпуск сохранён. Лестница, действия и H проверены программно. Контрольные отчёты №2 и №3 принять отдельно. Затем наклон при взгляде вверх и вниз от третьего лица.
- **[INT040](reports/2026-12-16-integration-40.json)**. Приняты №80 и №81. [Меню и жесты](reports/2026-12-16-gesture-menu.md) в `121ff99` и `9ed0ad4`. 1790 тестов прошли, 78 пропущены, fmt, Clippy, release и 1168 проверок прав прошли. На рабочем столе menu-9ed0ad4, семь действий внутри круга, исходный масштаб 1,000. Проверены четыре запуска через CMD в 3440×1440, ввод по сценарию. Предыдущий запуск сохранён. По изменённому приоритету сначала руки в анимациях первого лица, затем наклон персонажа. CONTENT-041 и GPU-042 отвечают за независимую проверку данных и камеры.
- **[INT039](reports/2026-12-16-integration-39.json) на `48f78ceb`.** Приняты №79 и №78. Проверены 6 исходных файлов SDK для клипов, по 2 объекта SDK и Rust для разметки, 8 тестов, оба дерева слияний и GitHub 49729142468 / 49729151960. Только меню C. Следом CONTENT-040 (длительные позы), GPU-041 (тема и подписи), 1152 проверки прав. Исполняемый файл на рабочем столе прежний. Прототип №1 проверил два новых клипа в стороннем наборе, исправил сброс наведения при запуске сценария. Полная визуальная приёмка впереди.
- **[INT038](reports/2026-12-16-integration-38.json) на `d2c57b87`.** №77 и №76 приняты, дерево совпало. Сверены 16 файлов SDK, 12 файлов клиента, 6 локальных хешей и 15 строк расчёта света. 29 адресных тестов и 1118 проверок владения, GitHub 4/4. На двух запусках потребовался повтор Ubuntu из-за 403 сервера пакетов. Основа `54e248b` прошла push 49709974874 и PR 49709983027. Назначены CONTENT-039 и GPU-040 для меню C, 1152 проверки границ. На рабочем столе по-прежнему gestures-4f511354.
- **[Наборы анимаций](reports/2026-12-16-animation-set.md) в `8885ca2`**. [Формат](contracts/ANIMATION_SET_V1.md), условия, переходы, маски, назначение жестов. 78 адресных тестов, 5 локальных запусков тестов, 7 запусков Vulkan без ошибок и предупреждений, включая сравнение одежды. Полный набор Windows с fmt, Clippy и сборкой release прошёл. Из 1840 запусков тестов 1762 успешны, 78 пропущены. Переиспользованы старые клипы, скелет один. Далее меню по удержанию C, приёмка результатов №2 и №3, взгляд. Рабочий запуск прежний.
- База заданий CONTENT-038 и GPU-039 `be994eb`. Проверены 1118 случаев правил владения, GitHub push 49706181115 и PR 49706186973. Полный набор локально с fmt, Clippy и сборкой release прошёл, 1755 успешных и 77 пропущенных запусков тестов.
- **[Аудит и игровые изменения](reports/2026-12-16-player-audit.md)**. [Долг](TECHNICAL_DEBT.md) и замер коробок `fc93e72`, проекция `d96b6ba`, состояние движения `4f78b6d`, лестница `9c1416a` → `6572bad`. 108 + 25 + 71 целевых тестов, две локальные сетки и 11 запусков Vulkan без ошибок. Старый комплект принят, подмены отклонены. Физические клавиши и спуск в живой игре не проверены. Ярлык сохранён. Далее расширить описание движений и жестов, сверить поведение на лестнице и освещение одежды.
- **[INT037](reports/2026-12-16-integration-37.json) на `529ca8ae`.** Работа возобновлена. №74 и №75 приняты. Итоговое дерево совпало с кандидатом. Проверены 13 файлов SDK по источникам №2, 5 по №3, обе выгрузки, 10 тестов камеры, Clippy, 1110 проверок границ и CI. Проникновение за выступ воспроизведено. Подключение анимации и исправление проекции — отдельные коммиты ведущего.
- **[Передача №1 и пауза](reports/2026-12-16-lead-handoff.md)** после `372ac82f`. №74 и №75 открыты, CI каждого 4/4, приёмка впереди. У первого лица на 3440×1440 воспроизведено пересечение выступа. Смешивание 7/9 циклов сохранено отдельно в `44c32e3c` (22 теста, Clippy, rustfmt). Подключения в игре пока нет. Черновики взгляда, наклонов и штанов в `c47a3d9d`. На рабочем столе остаётся `gestures-4f511354`. После разрешения продолжить сверить оба PR и закончить загрузку лестницы.
- **[INT036](reports/2026-12-16-integration-36.json) на `9ee25cd3`.** Приняты PR73 и PR72. Проверены 42 расчётные позы на двух сетках и 14 тестов поворота корпуса и плеч. В игру взгляд ещё не включён. После сообщения пользователя файл на рабочем столе переключён на `gestures-4f511354`. Через него проверены оба жеста в сценарном режиме по 30 кадров в 3440×1440. Далее лестница по новой просьбе, CONTENT-037 и GPU-038.
- **[Фазы шагов в клиенте](reports/2026-12-16-ground-cadence.json) на `72d03774`.** За 600 тактов на каждой сетке получено 21 обращение за звуком при ходьбе, 33 при беге, 11 в приседе и 0 при ползании. Пересечение плоскости подошвой не даёт надёжной метки. При возврате после паузы фаза продолжается. Прошли 4 адресных теста, 2 проверки комплекта и Clippy. Воспроизведение звука не измерялось. Дальше сверка направления взгляда на двух сетках.
- **[INT035](reports/2026-12-16-integration-35.json) на `258aaa5e`.** Приняты PR71 и PR70. Подтверждены расчёты 15 сценариев звукового таймера и 8 тестов поворота корпуса и головы. Быстрая смена жестов в SDK допускает немедленную замену. Взгляд пока проверен отдельно, без подключения к модели. Далее замер фаз шага в клиенте, CONTENT-036 и GPU-037.
- **[INT034 и жесты поверх движения](reports/2026-12-16-integration-34.json)**. Приняты PR68 и PR69 на `f680d9aa`. В клиенте `4f511354` G запускает приветствие, J отдаёт честь, K отменяет жест. Обе сетки сохраняют походку за пределами выбранных ветвей. При замене на пике взмаха рука скачет до 1,60 м. На 129-м такте кадр совпал с ходьбой без жестов. Прошли 52 целевых теста, отдельная проверка движения, Clippy и два запуска в 3440×1440 по 134 кадра. Для проверки есть отдельный локальный выпуск `gestures-4f511354/play.cmd`. Ярлык пользователя сохранён. Далее проверить фазу шага, движение головы и поведение прерывания в источнике.
- **[INT033](reports/2026-12-16-integration-33.json) на `c7ad7ed0`.** PR66 и PR67 приняты. В клиенте на Tutorial получен кадр приветствия из материалов пользователя. На такте 30 вычислены обе сетки, отрисована основная. Это отдельное движение всего тела. Выбор плеч и головы пока проверен изолированно. Совместно с измерением стоп прошли 26 целевых тестов и отдельный повтор 14 измерений. Далее подключить жест поверх шага, проверить выключение, замену и неподвижность нижних ветвей относительно исходного движения. Запуск на рабочем столе сохранён.
- **[Опора стоп в клиенте](reports/2026-12-16-ground-contact.json) на `820e3471`.** Сверены две сетки и семь движений при 60 Гц. Все 16 интервалов пересечения плоскости при ходьбе и беге согласуются с отдельным расчётом по FBX, половина приходится на перенос ноги. В приседе на ходу минимум основной сетки достигает −22,4 см на такте 16. Измерение только в тестовой сборке. Высоту модели и звук не меняли. Дальше сверить с таймером шага и проверить независимое проигрывание жеста.
- **[INT032](reports/2026-12-16-integration-32.json) на `083f7a7b`.** Приняты PR64 и PR65. Лицо можно накладывать под одежду. Камера скрывает тело ближе 62 см и возвращается за плечо с 65 см. В проверке колебаний у стены произошло одно переключение за две секунды вместо восьми. Прошли 16 проверок атласа, 38 проверок камеры и связей клиента, 64 кадра Tutorial в 3440×1440 без ошибок и предупреждений Vulkan. Пользовательский запуск остаётся на `455fc158`. Далее замер высоты стоп, подготовка приветствия и выбор ветвей скелета.
- **[Камера за плечом](reports/2026-12-16-integration-31.json) на `455fc158`.** Проверены запуск с рабочего стола в 3440×1440, сценарные H, Q и E, низкие стойки и возврат камеры после препятствия. На Tutorial зафиксированы 1,41 м у стены и 2 м на открытом месте. Прошли 39 адресных тестов и Clippy. Валидация Vulkan в отдельном прогоне на RTX 5060 Ti без ошибок и предупреждений. Архив предыдущего запуска в каталоге выпуска. Далее проверить углы, колебания у порога и опору стоп.
- **Семь движений на `b365d490`.** На материале SDK от пользователя собран отдельный локальный комплект Third. Две сетки, один атлас, лицо №0, временная одежда. На Tutorial проверены семь конечных поз и переходы по состоянию игрока. Прошли 69 адресных тестов и Clippy. В приседе стопа местами опускается ниже пола. Точное совпадение звука с касанием не установлено.
- **[INT031](reports/2026-12-16-integration-31.json) на `f250491c`.** Приняты PR63 и PR62. На совместном дереве прошли 13 проверок сборки общей текстуры и 26 проверок движений и размещения. Дальше CONTENT-032 и GPU-033.
- **[INT030](reports/2026-12-15-integration-30.json) на `4075e84d`.** Приняты PR60 и PR61. Прошли 39 целевых проверок. На `381b489e` включается свет в предпросмотре, прошли ещё 18 проверок. Авторские слои и свет проверены на RTX и SwiftShader без ошибок валидации. Отдельно прочитаны обе сетки сохранённой модели. Статический кадр первой совпал с контрольным от 13 декабря. Для этого поколения полного комплекта UV, текстур и клипов нет. Пользовательская сборка без изменений. Дальше проверка комплектности, общая текстура двух сеток и смена стоек.
- **[Раздельные ходьба и бег](reports/2026-12-15-sprint.json) на `39eff303`.** Тестовая модель меняет движение за 15 тактов при 60 Гц. На Tutorial со звуком первый шаг и метка опоры совпали на такте 28 после приземления. Прошли 54 целевых теста. Опора проверена на авторских кривых ровного прямого бега. У ходьбы остаётся скольжение. [INT011](reports/2026-12-11-integration-11.json) проверял чтение 832 ключей стойки и ходьбы отдельно от этого предпросмотра. Дальше проверка PR60/61 и слои движения.
- **[INT029](reports/2026-12-15-integration-29.json) на `092ae820`.** Приняты PR59 и PR58. На общем дереве прошли 27 целевых проверок. Слои одежды смешиваются в памяти, расчёт освещения проверен на процессоре. На `064ec12a` шейдер собран в SPIR-V. Отрисовка с ним пока не проверена. Далее подготовка файла текстуры и проверка света на устройствах. В клиенте предстоит отдельная анимация бега с сохранением ритма шагов.
- **[Ритм шагов](reports/2026-12-15-step-sync.json) на `200403bc`.** Тестовый цикл ставит ноги по таймеру запросов звука. На Tutorial после приземления первая постановка совпала с запросом шага на такте 28. В прогоне с обычными часами устройства завершились два шага и два приземления. Прошли 37 целевых тестов. У тестовой модели остаётся скольжение. Далее нужны раздельные движения ходьбы и бега, проверка опоры и задержки звука. Штатный запуск не менялся.
- **[Живой предпросмотр](contracts/CHARACTER_WORLD_PREVIEW_V1.md#live-view) на `7c81966b`.** Клиент может рисовать анимированную модель до закрытия окна без записи PNG. [Проверены](reports/2026-12-15-live-character.json) 18 кадров в 3440×1440 и 40 в 640×360 со сценарным вводом. Отдельный захват совпал с прежним. Камера фиксированная, модель тестовая. Ручное управление в этом режиме не проверяли. Следом подключение слоёв и света, проверка движений, затем CAMERA-001.
- **[INT028](reports/2026-12-15-integration-28.json) на `1b1ffe48`.** PR56 сохраняет проверенные поверхности. PR57 проверяет замену и три отказа в живом Renderer. На двух устройствах все 16 кадров прошли без ошибок и предупреждений Vulkan. Далее слои одежды, освещение и отрисовка без обязательного захвата PNG. Игровая сборка и камера прежние.
- **[Описание предпросмотра](contracts/CHARACTER_WORLD_PREVIEW_V1.md#pinned-preview-selection) на `72a600f9`.** Один проверенный JSON связывает модель, выбранную сетку, текстуру и клипы. 24 целевые проверки, Clippy и сборка клиента прошли. Четыре захвата на своих данных совпали с INT027, включая переход от покоя к ходьбе. Точность игровой внешности не проверялась.
- **[INT027](reports/2026-12-15-integration-27.json) на `73138bc5`.** PR54 и PR55 приняты. [Предпросмотр](contracts/CHARACTER_WORLD_PREVIEW_V1.md#opaque-surface) рисует одну анимированную сетку с текстурой. На RTX и SwiftShader совпали цвета в 24 356 контрольных точках восьми кадров. Отдельно проверены ходьба и запуск без текстуры. Пройдена 31 целевая проверка. Входы собственные, игровой облик и камера ещё не проверены. Далее запись цвета, замена текстуры и единое описание модели.
- **Проверка UV в клиенте на `393554a1`.** Режим CPU сверяет [координаты текстуры](contracts/UV_PAIR_STREAM_V1.md#cpu-client-validation) с версией модели до расчёта позы. Пройдены четыре целевые проверки CLI и строгий Clippy. В двух запусках с собственными данными совпали 9 + 8 вершин и 752 вершины. Видеокарту и изображение не проверяли. Следом приёмка CONTENT-027 и GPU-028, подключение цвета.
- **Смещение и масштаб XYZ на `17604dd3`, INT026 на `9201278f`.** Клиент воспроизводит [группы XYZ](contracts/NATIVE_JOINT_CLIP_V1.md#native-displacement-and-scale-groups-schema-3) и смешивает их с поворотами. При нулевом размере кости между ключами обе сетки сохранили прежнюю позу, затем продолжили движение. PR52 готовит ключи, PR53 проверяет обе сетки при полном обороте. Локально прошли 72 связанные проверки и сборка клиента. [Отчёт](reports/2026-12-14-integration-26.json). Проверяли свои данные на CPU. Для следующего этапа [генератор проверочных данных](../tools/qa/surface_fixture.py) создаёт изображения и UV для одной или двух сеток. Дальше их чтение и передача в Vulkan. Обычная игровая сборка и камера не менялись.
- **Повороты XYZW на `f761431a`, INT025 на `b1e8ef52`.** Клиент воспроизводит [дорожку вращения](contracts/NATIVE_JOINT_CLIP_V1.md#native-xyzw-rotation-tracks-schema-2) и смешивает её со скалярной позой. На итоговой версии прошли 50 проверок движка и клиента. PR51 проверяет группы узлов, PR50 сверяет многоосевую позу. В общей копии прошли 6 + 2 целевых теста и повторная проверка пяти сценариев XYZW. [Отчёт](reports/2026-12-14-integration-25.json). Привязка по полным идентификаторам сустава и родителя проверена на `b1e8ef52`. Далее перенос и масштаб XYZ. Внешние клипы, материалы и обычная игровая сборка не менялись.
- **INT024 принят на `09ad2216`.** PR49 готовит ключи поворота XYZW с согласованными знаками производных. PR48 проверяет позу и опору при ручной смене двух сеток. Прошли 14 целевых проверок на CPU. [Отчёт и CI](reports/2026-12-14-integration-24.json). Следом воспроизведение XYZW, [привязка групп](assignments/CONTENT-025.md) и [смешивание поз](assignments/GPU-026.md). Внешние клипы и автоматический выбор детализации остаются открыты.
- **Переход между стойкой и ходьбой на `fdaed283`.** В [режиме проверки](contracts/NATIVE_JOINT_CLIP_V1.md#optional-idle-and-walk-pair) переключение занимает 15 шагов при 60 Гц. Десять кадров на RTX и SwiftShader совпали с расчётом границ силуэта. Проверяли авторский манекен. Движение стоп по горизонтали не согласовано со скоростью игрока. Игровую камеру и обычную сборку не меняли. Дальше ключи поворота XYZW и проверка опоры двух уровней детализации.
- **INT023 принят на `cf05b8fe`.** PR46 проверяет идентичность узлов и родителей. PR47 проверяет одновременное движение двух тестовых сеток. Совпало 720 из 720 контрольных пикселей. [Отчёт и CI](reports/2026-12-14-integration-23.json). Внешние клипы к игровой модели ещё не подключены.
- **INT022 принят на `ef537eeb`.** PR44 связывает сетки с проверенными текстурами в памяти. PR45 проверяет видимость движущейся фигуры с двух сторон. Совпали 378 из 378 контрольных пикселей на RTX и SwiftShader. При приёмке прошли 1525 запусков тестов, 66 пропущены. [Отчёт](reports/2026-12-13-integration-22.json). Далее [привязка дорожек](assignments/CONTENT-023.md) и [проверка движения двух сеток](assignments/GPU-024.md). Игровая модель с анимациями ещё не проверена. Сразу после неё — третье лицо. На этапе разработки запускаем только связанные проверки.
- **Порядок работ после INT021.** На проверенной базе `e7d1a292` оба агента приступили к [CONTENT-022](assignments/CONTENT-022.md) и [GPU-023](assignments/GPU-023.md). Ведущий продолжает работу над позой и привязкой анимаций модели. Пример быстрой плавной смены плеча сохранён в [очереди](BACKLOG.md) для CAMERA-001. Код камеры и запуск с рабочего стола не менялись.
- **INT021 принят на `3aa4835d`.** PR42 проверяет принадлежность и порядок вершин до записи UV. PR43 проверяет, как две движущиеся сетки перекрывают друг друга. На RTX и SwiftShader совпали все 270 контрольных точек. В общей сборке 1509 успешных запусков тестов, 62 пропуска, ошибок нет. Цикл в тесте позы исправлен для Clippy 1.100 на `d3993c9e`. [Результаты и CI](reports/2026-12-13-integration-21.json). Далее следящая камера, [CONTENT-022](assignments/CONTENT-022.md) и [GPU-023](assignments/GPU-023.md). Проверки с собственными фигурами ещё не подтверждают движение и текстуры игровой модели.
- **Кривые движения на `0db331da`, изоляция ввода на `88020335`.** Клиент связывает дорожки с узлами скелета и вычисляет одну позу для обеих сеток. На RTX и SwiftShader сверили 14 кадров с независимым расчётом. После полного цикла изображение и состояние игрока совпали с неподвижным контролем на каждом устройстве. После обнаруженного приседания в автоматическом сценарии исключили влияние игровых клавиш и мыши и повторили проверку. В двух полных прогонах по 1494 успешных запуска тестов без ошибок, в каждом пропущен 61 тест. Прошли fmt, Clippy, сборка release и 824 проверки прав. Проверяли собственные фигуры, без игровой камеры, материалов и анимаций из внешнего источника. [Отчёт](reports/2026-12-13-joint-clip.json) и [формат клипа](contracts/NATIVE_JOINT_CLIP_V1.md). Следом проверка камеры при движении игрока.
- **Два связанных сустава на `a0926ad0`.** Клиент вычисляет оба локальных поворота на один момент времени и публикует одну общую позу. При отказе на втором меше обе матрицы и обе сетки сохранили прежние значения. На RTX и SwiftShader перестановка дорожек и полный возврат дали побайтное совпадение с контрольными кадрами на каждом устройстве. Прошли 1482 запуска тестов, fmt, Clippy, release и 824 проверки прав. Проверяли авторскую геометрию, без воспроизведения клипов. [Отчёт](reports/2026-12-13-joint-pair.json). Следом [CONTENT-021](assignments/CONTENT-021.md) и [GPU-022](assignments/GPU-022.md) после CI общей базы. Ведущий проверяет привязку нескольких кривых.
- **Проверка трёх осей на `9aa357a8`.** Проверяющий скрипт рассчитывает глубину каждой вершины при поворотах вокруг X и Y. На RTX и SwiftShader прошли восемь проверок при ±55°. Во всех 16 случаях с подменой оси или знака проверка обнаружила неверный силуэт даже при согласованных метаданных. [Методика](contracts/CHARACTER_WORLD_PREVIEW_V1.md#checking-rotation-in-depth) и [результаты](reports/2026-12-13-integration-20.json). Это проверка тестовой геометрии, код клиента остался прежним.
- **INT020 принят на `82eecfeb`.** PR40 добавил отдельное хранение текстурных координат. В PR41 после ошибки на втором меше тест повторно показал предыдущую позу целиком. В общей сборке прошли 1478 запусков тестов и 806 проверок прав. На RTX и SwiftShader совпали все шесть пар кадров с заданным углом, включая момент прыжка. Проверка при 860×360 охватывает пропорции широкого экрана. Текстуры и воспроизведение клипов ещё не подключены. [Отчёт и CI](reports/2026-12-13-integration-20.json). Дальше синхронное движение родительского и дочернего узлов.
- **Обновление позы в цикле клиента на `7acd68db`.** В диагностической сцене флаг `--character-pose-swing` задаёт плавный поворот одного узла. Поза и положение стоп используют один момент времени. Оба меша рассчитываются вместе, выбранный передаётся в Vulkan. Прошли 1464 запуска тестов, fmt, Clippy, release и проверки на RTX и SwiftShader. При возвращении в исходную позу снимок совпал с неподвижным контрольным кадром на каждом устройстве. Проверка проведена на авторской геометрии, воспроизведение клипов и игровая камера ещё не подключены. [Отчёт](reports/2026-12-13-world-pose.json) и [запуск](contracts/CHARACTER_WORLD_PREVIEW_V1.md#optional-pose-update-in-the-world-loop). Дальше отдельная приёмка CONTENT-020 и GPU-021 и проверка нескольких связанных каналов движения.
- **Обновление позы на `f8f40a0d`.** Движок публикует позу и вершины обоих мешей вместе. При отказе сохраняются предыдущие данные и номер версии позы. Клиент использует выбранные узлы новой позы без повторного обхода скелета. На `9a190ac2` прошли 1459 запусков тестов, fmt, Clippy, release и 806 проверок прав. Кадры со статической тестовой геометрией совпали с предыдущими на каждом из двух устройств. Это проверка данных и регрессии, воспроизведение анимации ещё не подключено. [Отчёт](reports/2026-12-13-skinned-update.json) и [контракт](contracts/SKINNED_UPDATE_V1.md). Следом [CONTENT-020](assignments/CONTENT-020.md) и [GPU-021](assignments/GPU-021.md) после CI общей базы.
- **INT019 принят на `1f214a58`.** PR №38 и №39 объединены последовательно. Дерево совпало с проверенным кандидатом. Девять тестов UV прошли без стандартных возможностей импорта. На RTX и SwiftShader совпали все 189 контрольных пикселей на каждом устройстве. Ошибок и предупреждений Vulkan нет. [Проверки INT019](reports/2026-12-13-integration-19.json) и [CI 4/4](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/49080480285). Порядок внутри массива UV задаёт поставщик данных.
- **Проверка запуска с рабочего стола.** В 3440×1440 ускорение от замены клиента не обнаружено. Заявленные 1300–1600 FPS как средняя скорость в стартовой точке не воспроизведены. CMD и сборка `terrain-grid-262d75e` сохранены. [Замеры](reports/2026-12-13-desktop-fps.json).
- **B2B2E принят на `2e06bb6a`.** Клиент по отдельному флагу размещает один меш в общем проходе сцены. Опора совпадает с интерполированным положением стоп. В контрольном прогоне 20 тактов поведение игрока и контрольная сумма мира совпали с запуском без меша. На статическом снимке из локального кэша границы силуэта совпали с расчётом. На RTX различались два пикселя края, на SwiftShader семь. Vulkan без ошибок и предупреждений, 1441 локальный тест, fmt, Clippy, release и [CI PR 4/4](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/49076609946). [Отчёт B2B2E](reports/2026-12-13-character-world.json) и [запуск](contracts/CHARACTER_WORLD_PREVIEW_V1.md). Наблюдатель фиксирован, поза статическая, цвет диагностический. Открыты поза, привязка поверхности, ориентация в игре, игровая камера и анимация. Выданы CONTENT-019 и GPU-020 от этой же проверенной базы.
- **INT018 принят на `03332c5c`.** PR №36 и №37 объединены последовательно. Дерево совпало с проверенным кандидатом. Две сверки метаданных совпали с отчётом №2, серия A → B → C → A на RTX и SwiftShader прошла с нулевой ошибкой в контрольных точках. №3 ограничил время всего дочернего теста. [Проверки и ограничения INT018](reports/2026-12-13-integration-18.json).
- **B2B2D принят на `951a5abe`.** Обычный клиент дважды вывел одинаковый PNG 512×384
  из UPOSCHR1 на RTX 5060 Ti. Выбран ordinal 0, узлы 0,0, 464 вершины и 488 треугольников.
  Из 181 537 уверенно классифицированных пикселей совпали все. От номинальной маски
  на краях отличались 2 пикселя на RTX и 12 на SwiftShader. Ошибок и предупреждений
  Vulkan и потерь при очистке нет. 1430 локальных тестов, fmt, Clippy, release,
  [CI PR 4/4](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/49073169865).
  Далее проверить привязку к игроку и координаты. Игровая поза, LOD и материалы открыты.
  [Отчёт B2B2D](reports/2026-12-13-character-frame.json).
- **B2B2C принят, реализация `f1e48df3`.** Обычный клиент дважды прочитал ранее экспортированный кэш
  персонажа с диагностическими узлами `0,0` и вычислил 464 и 188 позиций. Оба JSON совпали побайтно
  (2008 байт). Исходную установку Steam повторно не читали. Прошли 1409 локальных запусков тестов,
  в том числе 15 новых CPU-тестов и 6 тестов CLI. CI исходного коммита прошёл 4/4 на PR и 3/3 Rust
  на push. Продолжение — B2B2D выше.
  [Отчёт B2B2C](reports/2026-12-13-character-cpu.json).
- **INT016 принят.** В `codex/native-foundation` вошли GPU-017 (PR32, нативная кривая Эрмита)
  и CONTENT-016 (PR33, чтение текстуры лица 0). Дерево результата `bbf5a09f` совпало с
  проверенным кандидатом `945856f2`. Локально прошли 1388 запусков тестов и отдельная
  проверка исходной текстуры. Итоговый CI прошёл 4/4 проверок.
  [Отчёт INT016](reports/2026-12-13-integration-16.json).
- **INT017 принят.** На базе `7a7a11ca` последовательно объединены GPU-018 (PR35 → `db069e41`) и CONTENT-017 (PR34 → `29179bf5`). Дерево совпало с проверенным `6853dc59`. Локально 1424 теста, Clippy, fmt и release прошли. Итоговый [CI 4/4](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/49072210538). Дважды сверены 4888 байт SDK-отчёта и синтетический кадр на RTX 5060 Ti, по 54/54 контрольных пикселя. Пустые переменные выбора драйвера воспроизвели отказ Vulkan. Удаление их из окружения процесса восстановило запуск. Следующий этап B2B2D. [Отчёт](reports/2026-12-13-integration-17.json).

- INT015: CONTENT015/PR31→da9a6767 и GPU016/PR30→2ce55a31 приняты и merged;
  sourceda9a6767/tree73001f62 равен testedcandidateb437e484. Worker+ready CI4/4
  SUCCESS; exact merged-source PRCI48990310075 SUCCESS4/4.
  1349ordinary/1203unique/146reused/52ignored, fmt/Clippy33.70s/release145s wall PASS.
  Root C015 два fresh5316B/SHA2f67159a reports58.95s: Texture class28/pathID
  -4814103724627405627/1488B unique; EmissionMissing/closurefalse не Unity null.
  G016 HW14phases/0newcaptures/validation0 и9affected+legacy PASS; independent
  audit14saved=query/14lifecycle/14oldcount,30summaries/180usage PASS.
  Material resident bytes HW unlit2256/Lambert2672, savedSW1232/1616; не physical
  VRAM/FPS/driver-fault proof. [Receipt INT15](reports/2026-12-13-integration-15.json).
- CHAR-RIG001B2B2B принят: sourced154d6bc/treed8a2a8bf; same-live source pair→
  bounded neutral binary cache/exporter и atomic create-new publication готовы.
  49newunique/1291ordinary/1153unique/138reused/49ignored,194no-default/fmt/
  Clippy25.79s/release139.02s wall PASS; exact PRCI48984271836 SUCCESS4/4.
  Original2fresh157.65s: metadata1469B/SHAe6971188, cache37304B/SHAaac272d1,
  generation434c9f2b;30nodes/2skins/652V/1830I/1680pairs,4sources/C010/C012 unchanged.
  Review P2 harness write-path исправлен до original run, открытых P1/P2 нет.
  [Receipt B2B2B](reports/2026-12-13-character-export.json). Следующий root этап:
  B2B2C normal-client CPU bridge; native basis/pose/GPU draw ещё не подключены.
- INT014 принят: source dc38f612/tree d8c55d92 равен tested candidate b5ad4a26.
  G015/PR28 headbd6db117→merge3894789f, C014/PR29 head48bb4928→mergedc38f612;
  independent code/source/replay reviews без открытых P1/P2. Worker/ready CI4/4
  SUCCESS; exact merged-source PR CI48954490259 —4/4SUCCESS.
  1242ordinary/1104unique/138reused/48ignored, fmt/Clippy23.82s/release19.54s,
  root G015 hardware1.06s +8affected/1legacy GPU PASS, validation0errors/0warnings.
  Independent root/SW replay:8PNG/432pixels/16guarddigests/backend, maxRGB0/1
  при fixed2. Только4exported summaries независимы; остальные live snapshots,
  world before/after и old-install totals — producer assertions. C014 source-only
  9writes/6null/2requestedfacekeys/11dirtygroups не доказывают runtime appearance.
  [Receipt INT14](reports/2026-12-12-integration-14.json). Тогда C015/G016 переданы
  existing чатам №2/№3 при345policy PASS; теперь приняты через INT015 выше.
- CHAR-RIG001B2B2A принят: source937f0bdd/treec5c0cef4, отдельный immutable
  position-only cache/model/codec без engine/Unity decoder в normal dependencies.
  Новый canonical binary format UPOSCHR1/version1 с48B header и SHA256; старые
  scene/material/audio/surface schemas неизменны. Counts/remaining bytes/общие
  numeric/string/actual capacity budgets проверяются до вложенных reservations;
  full identities/graph/rootBone/all slots/submeshes/finite raw bits проверяются.
  41new tests,1230ordinary/1098unique/132reused/46ignored,190no-default lib,
  standalone no-default check/tree/fmt/Clippy20.29s/release2m14s PASS.
  Independent golden1197payload/1245file/SHA b9709e84 совпал; maximum numeric
  payload5646656B, full numeric/count/string-budget wire5742034B<8MiB.
  Retained explicit capacities<=10MiB и strings<=64KiB; allocator/RSS отдельно.
  Source hashes/generations — declared provenance, self-hash не source proof.
  Независимое review безP1/P2; exact sourceCI48940403209 SUCCESS (3Rustjobs,
  ownership skipped on push). [Receipt](reports/2026-12-12-character-cache.json).
  На этапе B2B2A exporter/file publication ещё не были реализованы; B2B2B выше
  закрывает producer, client/native pose/draw остаются далее;
  original decode/GPU/gameplay локально не повторялись без изменения этих путей.
  C014/PR29 и G015/PR28 после этого приняты через INT014 выше; не повторять.
- INT013 принят: source761f8ecd/tree6f718862 equals tested candidate1a0c8d5b;
  C013/PR27head88bb4115→merge761f8ecd и G014/PR26head4ede1d5→merge5efb4e2b.
  1189ordinary/1057unique/132reused/46ignored (56newunique/67invocations),fmt/
  Clippy54.02s/release3m23s/132policy PASS; worker+ready CI4/4SUCCESS, exact
  sourceCI48919323608 Windows/Ubuntu-software-Vulkan/MSRV1.88 SUCCESS.
  C013 root2fresh23626B/SHA35d0936a in206.78s: same authored1Material/3Texture
  object identities/1Shader/9texenv/6null; oldC008..C012 and4sourcehashes unchanged.
  G014 root existingRenderer1.99s:11captures/17snapshots/9frames/18indexed draws,
  same GPU resources/indices, rejected inputs/replacement/recovery/resize PASS;
  validation0errors0warnings/syncON. Independent11PNG/486pixels/40guarddigests/
  10exported summaries/f64 PASS, maxRGB0 vsfixed2;7remaining live snapshots not
  independently reconstructed.7affected GPU tests14.02s +legacy capture2.13s PASS.
  Physical noncoherent/real driver faults NOT RUN; original frame/pose/evaluator/
  effective clothing/normal-tangent/parity/cache/client consumption впереди.
  Desktop/entrypoint/audio publication прежняя. [Receipt INT13](reports/2026-12-12-integration-13.json).
  Следующие C014 source-only HumanClothes witness и G015 additive material-profile
  composition;257policy cases PASS, independent assignment review безP1/P2.
  Assignment/policycf3ce660 exact pushCI48924466957 и PRCI48924472709 SUCCESS;
  257local policy cases PASS. C014/G015 переданы существующим чатам №2/№3 от
  exactcf3ce660121107ba3b3d8a778cb99e99d98b4cdc9e920f9ddbcf5c3b6a92b04a,
  оба новых turn подтверждены active; model/settings/чужие checkouts не менялись.
- CHAR-RIG001B2B1 принят: sourcef98ee465/treea0efa3f1, immutable SourceRig и
  C012 geometry возвращаются одной парой из одного live C010 snapshot; sealed
  layout proof/pins прежние.1122ordinary/1001unique/121reused/43ignored,
  149no-default/fmt/Clippy43.61s/release2m14s PASS. Новый original opt-in151.23s:
  два свежих paired reads,30nodes/2meshes/652V/1830I/1680authored pairs;
  typed C010/C012 bytes и4source hashes unchanged. Metadata1941B/SHA4df4b84e,
  без original numeric exports. Independent review без открытыхP1/P2; exact
  pushCI48897967539 Windows/Ubuntu-software-Vulkan/MSRV1.88 SUCCESS.
  Native conversion/cache/client/frame/evaluator ещё впереди; Desktop прежний.
  [Receipt B2B1](reports/2026-12-12-source-pair.json).
  На момент B2B1 C013/G014 были готовы к интеграции; позднее приняты через INT013
  выше. Выполненные Task IDs не повторять.
- INT012 принят: CONTENT012/PR24head7c48c425→mergec0b41d5d и GPU013/PR25head9a3a53ca
  →merge4b9f3a1b; independent content/Vulkan/f64 reviews безP1/P2. Sourcec0b41d5d/
  treebb77cd06 equals testedcandidatea5449f9c;1122ordinary/1001unique/121reused,
  55new unique/64invocations,fmt/Clippy40.00s/clientcheck/release2m12s/117policy/
  exact scopes18+22 PASS. Worker+readyCI4/4SUCCESS; exact mergedCI48836004374
  Windows/Ubuntu-software-Vulkan/MSRV1.88 SUCCESS; ownership skipped on push.
  C012: immutable2Mesh652V/1830I/1680authored influence pairs, N2 padding excluded;
  raw54764B/retainedlogical62744B.2new callbacks+2legacy Mesh reads, source/default
  coordinates/attribute presence/bits/order сохранены. Fresh original test111.73s:
  два41412B/SHAe5fd9483; C008..C011/pins/oldgeometry/4source hashes unchanged.
  G013 root hardware наcombinedcandidate11.54s:16dispatch/48indexedDraws/16frames,
  36864raster+574464exact+19260×3skin/direct/128guard-input checks PASS;validation
  0errors/0warnings/syncON, whole repeats and40HOSTfaults. Independent Node audit
  PASS, frozen76212f64words exact/modelworst0.1731gate; oldGPU012 root0.90s PASS.
  Physical noncoherent NOT RUN; host errors rejected, warnings recorded (actual0),
  separate warning-as-error implementation не заявлена. GPU/engine sources in
  actual tree equal tested candidate; old worker rig.rs differs by accepted B2A
  exports/module, не выдаётся за whole-file unchanged. [Receipt INT12](reports/2026-12-12-integration-12.json).
  Original frame/pose/evaluator/normal-tangent/material/runtime draw ещё впереди;
  Desktop/scene/audio/entrypoint publication прежняя. Новые назначения CONTENT013
  authored appearance joins и GPU014 reusable native position/tint draw; scope132
  regressions PASS. Предварительный review исправил replacement peak8buffers/64MiB
  и public-reader transient512 vs post-reader texture-env32 boundary до активации.
  Assignment/policy07c490d3 exactCI48874125210 Windows/Ubuntu-software-Vulkan/
  MSRV1.88 SUCCESS;132local cases PASS; ownership skipped on push.
  Ведущий далее source/native geometry/cache/frame bridge; worker checkouts/STATUS
  не переписаны. Автокоординация использует существующие чаты №2/№3.
- CHAR-RIG001B2A принят: source109f2513/treef3c5d746, native RigInstance с
  published/pending pose+всеми ordered renderer palettes. Count/Arc/revision guards,
  explicit caller instance/renderer world frames, readonly borrowed frame views;
  whole-state swap только после полного успеха. Прежняя Affine/Pose/SkinPalette/
  skinning math неизменна, assets/client/worker paths и dependencies прежние.
  10new unique tests (8integration+2private),1058ordinary/946unique/112reused,
  old20rig math/fmt/Clippy40.14s/release2m07s/117policy PASS; независимое review
  без P1/P2. Late-last-palette overflow сохраняет все published pose/palette/frame
  bits/revision; проверены recovery, first failure, reload Binding Arc guards,
  independent instances/repeats,96updates с прежними owned buffer addresses/caps.
  Exact push CI48797127375 Windows/Ubuntu-software-Vulkan/MSRV1.88 SUCCESS;
  ownership skipped on push. Cap16renderers/max2099200B explicit matrix payload
  двух внешних states+внутренних scratch; shared immutable/allocator/RSS отдельно.
  Original source/geometry/clip/frame/native conversion не выполнялись, GPU/gameplay/
  audio/performance локально не повторялись; runtime publication прежняя.
  B2 целиком открыт: geometry admission зависит от CONTENT012, original frame/pose
  и client/draw отдельно. [Receipt](reports/2026-12-12-rig-instance.json),
  [контракт](contracts/RIG_INSTANCE_V1.md). Пользователь подтвердил отправку
  CONTENT012/GPU013; оба назначения в работе, checkouts/STATUS не переписаны.
- INT011 принят: CONTENT011/PR23 head41b1c826→mergef2323e9e и GPU012/PR22
  headef173349→merge2872e0d0; independent review без P1/P2. Sourcee0c2abee/
  treea4262aee побайтно равен testedcandidatebe7e5786. Lead correction касается
  только read-only пути replay verifier: Agent1 разрешён, Agent3 writer прежний.
  1048ordinary/936unique/112reused (71new unique/79invocations), fmt/Clippy32.26s/
  client check/release2m39s/62policy/exact scopes20+18 PASS.
  CONTENT011: sealed529-node class74,102curves/832authored keys/102exact bindings;
  два fresh239365B/SHA610ade2c reports, original opt-in118.16s. Raw bits/options/
  modes/order и C008/C009/C010/pins/geometry/source hashes сохранены.
  GPU012:10fixtures/1801vertices, independent frozen f64/CPU/direct readback,
  guards/repeat/faults PASS; root hardware0.89s на8aa48a60, validation0errors/
  0warnings/syncON. GPU/engine/fixtures в combined code побайтно прежние;
  hardware test на final head повторно не запускался. Physical noncoherent NOT RUN.
  Worker+readyCI4/4SUCCESS; exact merged-source f2323e9e CI48760341732
  Windows/Ubuntu-software-Vulkan/MSRV1.88 SUCCESS. e0helper-only push игнорируется
  docs paths workflow; не выдаётся за свежий CI. Historical NVIDIA collector helper
  hash отличается от опубликованного; numeric source/SPV/fixtures verified,
  provenance caveat сохранён в [receipt INT11](reports/2026-12-11-integration-11.json).
  Clip evaluator/original runtime frame/normal-tangent/draw consumption не готовы.
  Desktop/scene/audio/entrypoint сохранены; новой runtime публикации не было.
  Следующие назначения: CONTENT012 immutable geometry/attributes/authored N2/N4;
  GPU013 same compute-buffer→indexed graphics по GPU_SKIN_DRAW_V1. Старые assignments
  архивированы, новая policy117cases PASS; worker checkouts/STATUS не переписаны.
  Final assignment/policy head7d5a3c86, exact push CI48773456516 Windows/Ubuntu-
  software-Vulkan/MSRV1.88 SUCCESS; ownership skipped on push,117local cases PASS.
  №1 далее B2 explicit instance/source bridge после geometry admission.
- Original visual references:24PNG3440×1440, user Ultra/SMAA; настройки, SHA/пути
  и ограничения сохранены в [каталоге](reports/2026-12-11-ultra-smaa-reference.md).
  Снег/трава/день/ночь/помещения достаточны для первого ориентира. Парного
  SMAA/FXAA/performance/temporal сравнения нет; lighting scope автоматически
  не меняется. Source PNG read-only, не копировались и не добавлялись в Git.
- CHAR-RIG001B1 проверен: source6e4b4dcc/tree330dd971, immutable SourceRig
  без Deserialize и runtime assets→engine dependency; fresh source reader,
  sealed class43 row-major proof, exact C010/preflight joins и generation с
  bind/palette/mesh bits. 17new unique tests (13source+4layout),969ordinary/
  865unique/104reused,149no-default/fmt/Clippy41.03s/client check/release2m23s/
  62policy PASS. Normal no-default graph исключает engine/Unity decoder/lzma/glam;
  engine только dev-dependency для interoperability tests, versions прежние.
  Final-source original opt-in104.50s: два fresh imports/30nodes/2bindings/
  32authored binds, C010390961bytes/SHA7450b1d5 и C008/C009/pins/geometry прежние.
  Content generation2c5350c1 стабилен; corrupted joins rejected/retained snapshot
  immutable. Source reference scratch освобождается до повторного character audit.
  Exact push CI48739951305 Windows/Ubuntu-Vulkan/MSRV1.88 SUCCESS; ownership
  skipped on push,62local cases PASS; independent review без P1/P2.
  Intermediate cf80 CI48739395868 отклонён новым Clippy chunks_exact lint;
  исправлен fixed-size as_chunks без waiver, итоговые проверки зелёные.
  Original PreparedSkin/clip/client loading не подключены: positions отсутствуют,
  padded decoded influences не разрешены, frame только caller-selected diagnostic.
  New local GPU/performance run не требовался; Desktop/scene/audio/entry unchanged.
  [Receipt](reports/2026-12-11-source-rig.json), [контракт](contracts/SOURCE_RIG_V1.md).
  Далее B2 explicit runtime/source instance и geometry admission; CONTENT011/GPU012
  позднее приняты через INT011 выше, новые назначения CONTENT012/GPU013.
- INT010 принят: CONTENT010/PR21 и GPU011/PR20, independent review без P1/P2.
  Source59415a2e/tree978303f9 совпадает с testedcandidatef43e2455; root correction
  разрешает original opt-in честно запускаться агенту1 или2, assertions прежние.
  952ordinary/848unique/104reused (37new unique/44invocations),149no-default,
  fmt/Clippy37.31s/release2m50s/52policy/11+18scope PASS.
  Fresh original repeat60.23s: два390961bytes/SHA7450b1d5, exact class137
  rootBone2805→Transform/node9 доказан; C008/C009/mesh pins/geometry сохранены.
  Root Vulkan compute+raster2tests/2.32s,6raster fixtures/923interior samples,
  independent recorded-bit verifier PASS, validation0errors/0warnings/syncON.
  Exact push CI48732207228 Windows/Ubuntu-Vulkan/MSRV1.88 SUCCESS; ownership
  skipped on push, worker readyCI4/4 и local exact scopes PASS.
  Original shader/animation/bind-pose/frame parity и runtime publication не заявлены.
  Desktop terrain-grid-262d75e/scene/audio/entrypoint fingerprints прежние.
  Следующие задачи: CONTENT011 legacy TRS key capture/path joins и GPU012
  controlled position skinning; ведущий CHAR-RIG001B source/generation adapter.
  [Receipt INT10](reports/2026-12-11-integration-10.json).
- Назначения после INT010 подготовлены: CONTENT011/GPU012, отдельные draft PR,
  новые scopes и root GPU_SKIN_POSITIONS_V1. Старые CONTENT010/GPU011 assignments
  архивированы; worker STATUS/checkout не переписаны. 62ownership cases PASS
  (10новых отказов/разрешений), git diff--check PASS. Новых Rust/runtime изменений
  в этом checkpoint нет; full local Cargo/GPU повторно не запускались.
  CONTENT011 сначала доказывает class74 layout; GPU012 сам реализует private
  test-only codec/f64 oracle по контракту, готового shared API не предполагает.
  Новый exact assigned base — опубликованный foundation SHA с этими файлами,
  фиксируется агентом до изменений. №1 продолжает source/generation/pose adapter,
  normal/tangent и runtime clip evaluation остаются отдельными этапами.
- CHAR-RIG001A проверен: sourceb325375d/treed5f20d68, native CPU pose/bind
  palette и position-only SoA skinning, explicit renderer frame/Arc guards/
  reusable transactional buffers/caller-owned Rayon pool128chunks.
  20rig+2layout новых unique tests;908ordinary/811unique/97reused,
  149no-default/fmt/Clippy1m42s/release2m39s/52policy PASS. ExactPR CI48715685793
  Windows/Ubuntu-Vulkan/MSRV1.88/ownership —4/4SUCCESS.
  Original metadata opt-in48.33s:16namedfloat32 e00..e33/64bytes row-major,
  source SHA до/после неизменен, numeric Mesh decoder не вызывался.
  Original default TRS replay не доказывает bind pose; source runtime init/frame/
  animation остаются prerequisites. Normals/clip evaluator/client integration
  не реализованы. Locked glam0.30.10 reused, без новых versions.
  CONTENT010/GPU011 приняты позднее через INT010 выше.
  Desktop terrain-grid-262d75e/scene/audio сохранены, новая runtime публикация
  для ещё не подключённого kernel не делалась. Следующий001B — source adapter
  после acceptedCONTENT010 и подтверждения frame/pose, не guessed correction.
  [Receipt](reports/2026-12-11-native-rig.json), [контракт](contracts/NATIVE_RIG_V1.md).
- INT009: CONTENT009/PR19 и GPU010/PR18 приняты после independent review безP1/P2.
  Actualmerge67740af2/treeeb649294 равен testedcandidatef9dea468;886ordinary/
  789unique/97reused,149no-default/fmt/Clippy44.18s/release2m04s PASS.
  Root original repeat9.80s:352704bytes/SHA d4d97200, C008/geometry неизменны.
  Root Vulkan compute1/28/64cases PASS,952terms byte-equal worker NVIDIA,
  guards/repeat/faults/validation0/syncON. Exact merged CI48710642766 SUCCESS (Windows/Ubuntu-Vulkan/MSRV1.88).
  После INT009 были назначены CONTENT010/GPU011, теперь приняты через INT010.
  Desktop terrain-grid-262d75e/scene/audio сохранены, runtime animation не готова.
  Ведущий далее готовит CHAR-RIG001 native pose/bind-space контракт; original proof
  зависит от CONTENT010, runtime animation не обещается одним этим шагом.
  [Receipt INT9](reports/2026-12-11-integration-9.json).
  Ранее:
  Ведущий завершил TERRAIN-QA001A: source/grid audit и canonical coordinates
  cache/preview↔engine. Source262d75e/tree428f8f45:846ordinary/752unique/94reused,
  149no-default, original4225heights/1028edges/24576vertices, fmt/Clippy/release
  и exact CI48692604641(4/4) PASS. Current Tutorial4m/frozen PNG не меняются.
  D entrypoint теперь запускает releases/terrain-grid-262d75e; IMMEDIATE/366clips
  startup PASS. Visual shader/sampler и Unity interpolation parity остаются открытыми.
  [Receipt terrain](reports/2026-12-11-terrain-grid.json); [контракт](TERRAIN.md).
- Текущий INT008: приняты CONTENT008/PR17 и GPU009/PR16; sourcec26a2fd1,
  treea039d72b равен testedcandidate7fe2a4c.819ordinary/735unique/84reused/
  fmt/Clippy/release2m09s/freshcharacterrepeat7.47s PASS, exactmergedCI48685147504
  Windows/Ubuntu-Vulkan/MSRV1.88 SUCCESS. Raw/rootBone/animation blockers6
  сохраняются; playable animated character не заявлен.
- Root BRDF-PROBE001: test-only bounded compute ABI,10new unique tests×2targets;
  839ordinary/745unique/94reused/fmt/Clippy PASS, independent review безP1/P2.
  Shader/GPU execution ещё впереди в GPU010. [Receipt INT8](reports/2026-12-11-integration-8.json).
- Повторная выдача CONTENT008/GPU009 была ошибкой координации. Assignment8/9
  архивированы как выполненные; новые CONTENT009/GPU010 имеют отдельные файлы
  и scopes.46policy cases отклоняют reuse8/9. Перед каждым поручением сверять
  STATUS/heads/фактические PR. Worker checkouts root не менял.
- Текущий AUDIOC4: source `d4dad7ef`, tree `922b91d6`;765ordinary/689unique/
  76reused, fmt/Clippy/release/11GPU functions+4children/standalone client PASS.
  PR CI48675691220 —4/4SUCCESS. Автоматический Tile_Static route в original
  Tutorial:2шага+2приземления,4scheduled/4completed,51656non-silent output
  frames, ошибки звука/contacts/Vulkan0. Desktop обновлён на
  `releases/audio-contacts-d4dad7e`, банк и3companions на D; entry smoke PASS.
  Frozen640 PNG побайтно прежний0e41e558. Полный audio parity не заявлен.
  [Receipt C4](reports/2026-12-11-audio-contacts.json).
- Последующие сообщения о W/лестнице/камере проверены по SDK и тремя новыми
  regressions:768ordinary/692unique/76reused/fmt/Clippy PASS. Production и
  опубликованная сборка не менялись. [Проверка](reports/2026-12-11-audio-observations.md).
- Ниже предыдущие checkpoints; указанные там следующие шаги относятся к
  моменту записи. Текущие задачи агентов: CONTENT011 и GPU012.
- INT007/C3: приняты CONTENT007 PR15 и GPU008 PR14; source45d7b869,
  treed7f575df равен testedcandidate8ff1b8e.730ordinary/76reused/38scope/fmt/
  Clippy/release/originalwitness/standaloneclientgraph PASS; CI48579246713
  Windows/Ubuntu-Vulkan/MSRV1.88 SUCCESS.
  C3phasehelper13unit+4integration был подготовлен отдельно; C4 подключил его.
  [Receipt INT7](reports/2026-12-11-integration-7-ground-phase.json).
- AUDIO-001B2C2: реализован scene-bound cooked terrain companion для явного
  normal/no-holiday/no-editor context.683ordinary/76reused,22new/fmt/Clippy,
  original4tiles/262144centres/release/14targeted no-default PASS;
  source74c78f29/treecb1eade8, CI48568815375 Windows/Ubuntu-Vulkan/MSRV1.88 SUCCESS.
  [Receipt C2](reports/2026-12-11-terrain-surfaces.json).
  Материалы/XZ не доказывают высоты, Ground
  eligibility или обычный звук сами по себе; последующее подключение — C4.
- Предыдущий проверенный код: INT-006/AUDIO-001B2C1 `a9a7b77`, tree5ba12dbe,
  CI48558305336 Windows/Linux-Vulkan/MSRV1.88 PASS;661ordinary/76reused,
  fmt/Clippy/release/37scope/sourceauthored49 PASS.
  [Receipt](reports/2026-12-10-integration-6-authored-surfaces.json).
  PR12/13 приняты: CONTENT006/GPU007, actualmerge80e8f8f/tree1eb99aa9 равен
  проверенномуcandidate;654ordinary/11GPUfunctions+4children/originalquery/
  frozenTutorial иCI48554113796 PASS. Authoredfacts неruntimeeligibility;
  terrain/source runtime context/phase/gameplay audio следующий.
- Предыдущий AUDIO-001B2B `6c06c3f`, tree272c3774,
  CI48543420691 Windows/Linux-Vulkan/MSRV1.88 PASS;601ordinary/60reused,
  9no-default targeted/fmt/Clippy/release/originalcollisionreplay/frozenTutorial PASS.
  [Receipt](reports/2026-12-10-collision-surfaces.json).49placedcolliders/
  23boxes/1664triangles/5materials связаны с exact scene snapshot; query facts
  Pending до CONTENT006, terrain/phase/normal game audio ещё впереди.
- Предыдущий INT-005/AUDIO-001B2A `efd1f70`, treec9486144,
  CI48534446768 Windows/Linux-Vulkan/MSRV1.88 PASS;572ordinary/100no-default,
  fmt/Clippy/release/10GPUfunctions+3isolatedchildren/sourceaudit/frozenTutorial PASS.
  [Receipt](reports/2026-12-10-integration-5-ground.json). Ground geometry probe
  готов отдельно от движения; automatic source ground sound mapping ещё впереди.
  AUDIO-001B1 `1439491`: original366clip import/nativeoutput/gameplaydiagnostic PASS,
  [предыдущий receipt](reports/2026-12-10-original-audio-bank.json).
- Ранее приняты CONTENT-004/GPU-004 через PR9/8: combined INT-004 `50dc44d`,
  tree83682d5d совпал с premerge candidate; независимое review без blockers,
  exact worker CI4/4 PASS. Локально477ordinary/fmt/Clippy/release/GPU9/original
  audit/frozenTutorial PASS; exact0627d73 CI48519087375 Windows/Linux-Vulkan/MSRV PASS.
  Ранее AUDIO-001A/FPS-001 `54e247b`:415local tests/Clippy/release/native audio/
  IMMEDIATE и exact CI48513361224 PASS — [receipt](reports/2026-12-10-audio-fps.json).
  Прежняя пользовательская сборка `releases/fps-audio-54e247b` сохранена отдельно.
- CONTENT007/GPU008 приняты; CONTENT008/GPU009 также приняты через INT008.
  AUDIOC4 подключён к обычному запуску; ведущий принимает следующие общие
  contracts материалов/освещения по roadmap, не меняет файлы заданий агентов.
  История принятых CONTENT005/GPU006 — INT005; CONTENT006/GPU007 — INT006.
  GPU005 original shader implementation ждёт подтверждённых inputs GPU008.
- Полный перенос не завершён. Оригинальные ресурсы и большинство механик отсутствуют.
- Цель пользователя: 60 FPS, 1080p, низкие настройки, старая дискретная видеокарта;
  конкретный минимальный ПК ещё не определён и не проверен.

## Этап 1 — запускаемый фундамент Rust/Vulkan

**Результат.** Cargo workspace: `native-engine`, `native-client`, `native-launcher`.
Математика регионов по SDK, параллельная фиксированная симуляция, гравитация,
пол/статические AABB, JSON-сохранения прототипа, Vulkan-сцена, свободная камера,
PNG с GPU, uncapped-режим и отчёты времени кадров. Лаунчер пока консольный.

**Коммиты в GitHub.** Реализация `37b9685`; уточнение замера `eccee88`.
SDK: `c8f74c43e229e0510f246b17c0650c050ae0d203`. Лицензия и уведомления сохранены
без изменения байтов. В SDK инвентаризированы 1959 файлов C#, но полностью
изученной или перенесённой вся кодовая база не считается.

**Проверки.** Локально Windows/Rust 1.99.1: fmt, Clippy -D warnings,
32 обычных теста, отдельный автоматический GPU-тест PNG, release-сборка — PASS.
RTX 5060 Ti: 300 кадров 1920×1080 с validation layer, ошибок 0; запрошена
sync validation. PNG просмотрен. Лаунчер doctor/smoke/play — PASS.
Тестовая сцена 64 куба: 100000 кадров uncapped около 30 секунд; этот замер
не подтверждает FPS полной игры или слабого ПК. Подробности: [VALIDATION.md](VALIDATION.md).

**Удалённые проверки.** Для `6e5116b` Linux прошёл fmt/Clippy/тесты/сборку/
headless/launcher. Графический тест обнаружил недостающую системную библиотеку
`libxkbcommon-x11.so`; `libxkbcommon-x11-dev` добавлен в зависимости CI.
Повторный [run 47806286056](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/47806286056)
для `624b0fb3b7d58725ad0e33f816128cdc963e687f08c8996823fc569a8d91f503`
полностью прошёл: Windows — PASS, Linux — PASS, включая Mesa/Xvfb PNG и
валидацию Vulkan, ошибок 0. Этап 1 завершён.

**Исправленные проблемы.** Подсчёт кадров при SUBOPTIMAL; невидимые статические
препятствия; захват кадра заменён чтением swapchain вместо захвата Windows-окна.
Для capture отключён clipped, чтобы перекрытие окна не портило изображение.
В CI исключены повторные прогоны из-за checkpoint-only push; проверки кода
выполняются на push, первичное открытие и повторное открытие PR.

**Ограничения.** Нет переноса игровых карт, оригинальных материалов, персонажа,
инвентаря, AI, транспорта, сети. Тела не сталкиваются друг с другом, начальное
проникновение в препятствия не разрешается. Resize/minimize реализованы,
но отдельного автоматического сценария событий пока нет.

## Следующий этап

**Новый приоритет пользователя:** первая версия, где можно побегать персонажем.
Основная целевая версия — Windows; Linux используется для CI,
отдельного готового Linux-релиза пока нет.

## Этап 2 — первая управляемая сцена

**Реализация в GitHub:** `0d58d5502a001cd80d84f614f46bd4c32f981cfd720c710e42c3535e9db4da52`.
Контроллер в `engine/src/player.rs`, ввод и камера в клиенте; WASD, мышь,
бег, прыжок, гравитация, стены и платформы. Базовые параметры сверены с SDK,
AABB остаётся упрощением оригинальной капсулы. Подробности: [PLAYER.md](PLAYER.md).
Launcher без аргументов запускает игру.

**Локальная проверка:** fmt/Clippy, 40 обычных тестов и release — PASS.
Отдельный GPU-тест 90 кадров сценария — PASS. Release 120 кадров при 1080p
с validation layer: 10,500 м пути, 1 прыжок, максимум ног 0,892 м,
в конце опора на землю, камера 1,75 м над ногами, ошибок Vulkan 0.
Кадр из первого лица просмотрен. Физические клавиатура и мышь вручную
не проверены; автоматический сценарий использует тот же контроллер.

**Удалённая проверка:** [run 47808027578](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/47808027578)
для точной реализации `0d58d55` полностью прошёл Windows и Linux.
Linux Mesa/Xvfb: 90 кадров сценария, 10,500 м пути, 1 прыжок,
максимум ног 0,892 м, PNG с 18 цветами, ошибок Vulkan 0.
На 90-м кадре персонаж ещё падает с платформы; приземление подтверждено
отдельным локальным прогоном 120 кадров. Этап 2 завершён в указанном объёме.

**Запуск на текущем ПК:** собранные exe находятся в `target/release`.
По просьбе пользователя на рабочем столе создан `Запустить прототип.cmd`,
который вызывает Rust-лаунчер из текущей рабочей копии. Это локальный файл
запуска, не переносимый установочный пакет. Копия есть в outputs текущего чата.

**Постоянные требования пользователя:** после этапов вести эти записи,
сохранять оптимизацию и структуру до конца полного переноса.
Правила модулей и оптимизации: [ARCHITECTURE.md](ARCHITECTURE.md).

## Дальнейший план

После первого игрового среза:

1. Читать конкретные исходники `UnturnedDat/DatTokenizer.cs`, `DatParser.cs`
   и SDK-тесты; перенести текстовый формат `.dat` с контрольными примерами.
2. Сделать чтение и инвентаризацию выбранных ресурсов/метаданных карты
   с происхождением данных. Двоичные `.dat` требуют отдельных читателей.
3. Переносить механики по матрице [SDK_AUDIT.md](SDK_AUDIT.md), проверяя
   поведение оригинала. Путь полного переноса: [ROADMAP.md](ROADMAP.md).

## Как продолжать

Прочитать этот файл и `AGENTS.md`; проверить Git status/remote HEAD/PR Checks.
Команды сборки и запуска — в README. Не нужен Unity или CLR. Сначала
использовать CLI и автотесты; PNG захватывается `native-client --capture PATH.png`.
По завершении этапа дописать сюда компактную контрольную запись.

## Уточнение ТЗ — 7 декабря 2026

Проведён обзор ROADMAP, ARCHITECTURE, SDK_AUDIT, PROVENANCE, PERFORMANCE
и ключевых участков текущего кода (база `4fd6e151`). Добавлены только
недостающие условия приёмки и архитектурные ограничения:
ранняя проверка импорта оригинальных ресурсов; единая симуляция и
контракты потоков; пространственный поиск вместо полного перебора;
ограничение очередей и памяти; безопасные загрузчики/сохранения;
проверяемое покрытие SDK и измеримые требования производительности.
Открытые вопросы совместимости и минимального ПК оставлены для
согласования, не превращены в новые обязательства. Изменения только
документации, код и результаты предыдущих тестов не изменены.
Следующий практический этап остаётся прежним: текстовый .dat и
инвентаризация ресурсов, затем контрольный импорт.

## Уточнение ТЗ: Steam Workshop — 7 декабря 2026

Пользователь утвердил поддержку существующих контентных модов Workshop как
обязательную цель полного порта. Обновлены ROADMAP, ARCHITECTURE, SDK_AUDIT,
PROVENANCE и AGENTS: обнаружение подписок, форматы ресурсов, ID/GUID,
зависимости, проверки происхождения, инкрементальный импорт, отдельный кэш,
управление через лаунчер, совместимость сохранений и критерии приёмки.
Оригинальные файлы и подписки не изменять. Unity Mod Hooks и плагины C# —
отдельная оценка и нативная адаптация без Unity/CLR в итоговом клиенте.
Это требования, не реализация. Следующий этап остаётся импортом данных:
начать с текстового .dat и инвентаризации, учитывая Workshop с самого начала.

## Уточнение ТЗ: полный контент и плагины — 7 декабря 2026

Пользователь дополнительно утвердил обязательный полный охват оригинального
контента, существующих Workshop-модов и плагинов. Функциональность плагинов
и Mod Hooks должна переноситься нативно на Rust, без Unity/CLR в клиенте
и сервере; прямой запуск C# DLL не гарантируется. ROADMAP, ARCHITECTURE,
SDK_AUDIT, PROVENANCE и AGENTS уточнены: инвентаризация, реестр, проверка
полноты и API, учёт прав и блокеров, критерии приёмки. Не исключать
обязательный контент молча. Код не изменён; всё это цели, не реализованные
функции. Следующий этап по-прежнему форматы данных и контрольный импорт.

## Командная разработка — 9 декабря 2026

Добавлены CONTRIBUTING.md и шаблон PR; AGENTS.md дополнен едиными
правилами для участников и их агентов. ARCHITECTURE.md описывает фактические
модули, целевые границы, направление зависимостей и потоки данных;
логические подсистемы не объявлены реализованными crates. README связывает
документы. Требования полного переноса, Workshop, плагинов и оптимизации
не изменены. Это документация; код не изменён. Рабочая ветка на момент
проверки — codex/native-foundation, PR #1 открыт, main отстаёт.

## Уточнение ТЗ: графический редактор и моддинг — 9 декабря 2026

Пользователь утвердил отдельный графический редактор в стиле Unity и
инструменты моддинга. Добавлен EDITOR.md, обновлены ROADMAP, ARCHITECTURE,
AGENTS, SDK_AUDIT и README. Редактор использует общее ядро, Vulkan и
форматы/импорт игры; предусматривает авторинг карт и ассетов, сборку модов,
проверку зависимостей, тестовый запуск и защиту исходных данных. Этапы
привязаны к готовности общих подсистем. Это документация; редактор и
инструментарий ещё не реализованы, игровые исходники не менялись.

## Контрольная запись — 9 декабря 2026, этап 3

Подтянуты правки плана до `c432440`: полный оригинальный контент, Workshop
и функциональность плагинов обязательны; Unity/CLR в сборке отсутствуют.
Локальная незавершённая работа сохранена при fast-forward.

**Проверенный подэтап:** `native-dat` читает текст SDK v1/v2 с ASCII-ключами,
восстановлением ошибок и лимитами; 25 тестов, включая реальные строки SDK.
`native-assets`: 14 тестов, чтение без изменения источника, SHA-256,
явное происхождение/Workshop ID, GUID и конфликты, распознавание неподдерживаемых
контейнеров/DLL. Это ещё не импорт моделей/карт, не проверка подписок Steam,
не разрешитель зависимостей и не нативный API плагинов.

Кэш статической геометрии: изображение не изменилось, статическая загрузка
1 раз вместо каждого кадра; 5 570 784 записанных байта за 90 кадров вместо
58 449 600. CPU-геометрия 62,34 → 4,54 мкс в отдельном release-бенче.
Простой тестовый мир не подтверждает 60 FPS полной игры на слабом ПК.
Общая локальная проверка: fmt, Clippy, 83 обычных теста и release — PASS;
отдельный GPU-тест 90 кадров с пересозданием swapchain — PASS, ошибок 0.

**Открытый баг пользователя:** серые стены пропускают персонажа с одной стороны.
Это не закрыто: идёт воспроизведение и исправление в `engine/src/player.rs`.
Следующий исполнитель должен сначала проверить состояние этого исправления,
добавить/запустить регрессионные тесты, затем повторить интеграцию и CI.
Не считать успешную проверку парсера/рендерера исправлением столкновений.

## Контрольная запись — 9 декабря 2026, сохранённый результат

Код данных/кэша: `e650c14`; новые планы команды/редактора сохранены merge
`ecf8dcf`, без перезаписи чужой истории. Ошибка серой стены исправлена
отдельно в `d5d092d`: воспроизведено проникновение с западной стороны на
41-м тике, устранено округлением контактов наружу; 3 регрессионных теста.
Нулевой GUID отклоняется согласно SDK (`af0e12b`), платформенная проверка
ссылок исправлена в `1dd7cd2` после Linux Clippy. Общая локальная проверка:
87 тестов, fmt/Clippy, release — PASS; GPU 90 кадров с recreation — PASS.

Удалённый [CI 48302474397](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48302474397)
для точной кодовой ревизии `1dd7cd2801efab6a3da0a75c90565c60132664b962753aa4a271c840c184a884`
полностью прошёл Windows и Linux, включая Mesa/validation: ошибок 0,
статическая загрузка 1, динамических 90, swapchain пересоздан.
Границы/доказательства: DAT.md, CONTENT_PIPELINE.md, MESH_CACHE.md.
Общее устранение начального пересечения геометрии ещё не реализовано.

**Хранение:** весь рабочий проект и сборки теперь на `D:\UnturnedRust\repo`.
SDK, QA и outputs — `D:\UnturnedRust\session`, cache/temp — соседние каталоги
на D. Проверено 12099 исходных файлов, SHA-256 копий совпали. Git worktree
repair, launcher doctor/smoke и offline Cargo check из D прошли.
Копия под `C:\Users\User\.codex\worktrees\unturned-native\unturned-rust`
удалена переносом в резервную папку D; под `.codex` новая копия не создавалась.
Старый путь материалов чата — junction на D, без хранения данных на C.
Файл запуска на рабочем столе направлен на D. Резервные копии переноса
в `D:\UnturnedRust\migration` оставлены: удаление заблокировала автоматическая
проверка разрешений (`blocked by policy`). Подтверждение сверки сохранено там же.

**Оригинальная установка:** пользователь указал
`D:\SteamLibrary\steamapps\common\Unturned` и разрешил чтение этой папки.
Проверены Food (238 текстовых записей, 119 Type/ID/GUID, без диагностик и
конфликтов), Tutorial (1 текстовый, 29 двоичных .dat, 5 контейнеров) и
core.masterbundle (117317144 байта, UnityFS, пока неподдерживаемый контейнер).
Отчёты только в локальном outputs; оригинальные файлы и ресурсы в GitHub
не копировались. Точная игровая версия и совпадение с SDK ещё не подтверждены;
версия 2022.3.62f3 у EXE — версия Unity, не номер Unturned.

**Продолжить:** доказать контрольный импорт разрешённых оригинальных ресурсов
по ROADMAP: заголовок/сжатие/таблица объектов контейнера, стабильный реестр и
зависимости, mesh/texture/material/transform/коллизия, отдельный кэш. Учесть
Workshop/редактор, но не заявлять их поддержку по наличию текстового читателя.

## Контрольная запись — 9 декабря 2026, рельеф первого участка

Завершён независимый подэтап физики: bounded HeightField с общей
триангуляцией для контроллера и будущего рендера; движение по склонам,
прыжок/падение, отсутствие бесконечного пола Y=0, граница участка.
Существующие AABB и исправление серых стен сохранены. 35 engine-тестов
и Clippy прошли; полное совпадение с Unity TerrainCollider не утверждается.

Параллельный импорт прочитал оригинальный Tutorial: 4 heightmap 257×257,
швы совпали, участок 256×256м содержит 65×65 высот. Прочитаны оригинальный
spawn и 53 размещения (47 центров в выбранном участке). Эти данные ещё
не объявлены готовой играбельной картой: связывание мешей/материалов и
проверка объектов со столкновениями продолжаются. Файлы Steam только читаются;
все входные отчёты, временная распаковка и сборки на D.

## Контрольная запись — 9 декабря 2026, импорт до проверки игрового участка

Рельеф/контроллер сохранены в `15fba1c`. По просьбе пользователя добавлен
DEPENDENCIES.md: библиотеки и версии lock, связи модулей, данные SDK,
пути на D, команды проверок и ограничения; сохранены лицензии импортера.

В рабочем коде контрольный импорт собрал 47 объектов Tutorial, 101298
render-вершин, 7 texture layers, 23 box +1664 triangle colliders; кэш только
`D:\UnturnedRust\cache\tutorial-preview-v1.json`. UnityFS/LZMA распаковывается
потоком во временный файл D. Это промежуточный кэш, **не готовая карта**.
CPU-проверка выявила неверное положение здания: родительские position/rotation
префаба ошибочно применялись вместе с placement. SDK LevelObject.Instantiate
их заменяет; исправление адаптера выполняется перед следующим импортом.
SDK Provider.loadPlayerSpawn подтверждает offset +0.5м для нового персонажа.

На текущем подэтапе: 46 engine-тестов со двусторонними mesh-стенами,
floor/ceiling/platform edge и BVH против brute force — PASS; Clippy workspace
после фикса `zip 9.2.2` — PASS. Новые GPU texture/cache тесты пока не запускались.
Следующий исполнитель: завершить root-transform fix, создать новый кэш,
повторить фактический CPU-маршрут, затем Vulkan/PNG. Не переключать desktop
launcher на старый неправильный preview-v1. Временные ассеты не коммитить.

## Контрольная запись — 9 декабря 2026, первый original Tutorial preview

Root-transform исправлен по SDK LevelObject.Instantiate и ObjectAsset.useScale;
spawn получает исходный +0.5м по Provider. Свежие Rubble Camera/Poster показывают
Alive, без одновременного Dead. Финальный кэш только на D:
`D:\UnturnedRust\cache\tutorial-current.native-scene.json`, SHA-256
`e40274183b949bf37c215b0740fbeb39e35b658b92e3a5c10993ced3ed5ef6d8`.
47 instances, 98658 visual vertices, 7 textures, 23 box +1664 triangle colliders.
Core распакован потоком на D; исходные ресурсы не менялись и не включены в Git.

**Проверено:** 132 обычных теста workspace, fmt, Clippy -D warnings, release —
PASS. Два отдельных GPU-теста — PASS: прежняя сцена и synthetic native-cache
с двумя настоящими texture-array слоями/цветами пикселей и recreation.
Actual Tutorial current: 120 кадров с validation/PNG/recreation, ошибок 0,
персонаж проходит10.5м, прыгает1раз и стоит на исходном полу Y33.82535.
Пять actual CPU-маршрутов проверяли strict triangle overlap после каждого
шага: проникновений нет, длинные маршруты останавливаются у стен.
Статическая передача 1×3551688байт, динамических передач 0; textures7340032байта.
Документы/границы: TUTORIAL_PREVIEW.md, DEPENDENCIES.md, CONTENT_PIPELINE.md.

**Не завершено:** исходные шейдеры/освещение и визуальный паритет; terrain
пока diffuse/splat bake512px; руки/анимации/весь gameplay, mesh-ступени/лестницы,
streaming соседей, Workshop, плагины, editor. Collider — standing AABB, не
полный Unity capsule. Точная игровая версия и 60FPS на старом GPU не подтверждены.
Не называть этот подэтап полной приёмкой импорта/всей карты.

Следующий шаг: сверить изображение/материалы и начальные состояния с эталоном
оригинала, продолжить terrain shader/нормали/эффекты и mesh-лестницы/ступени,
затем ограниченную загрузку соседнего региона и анимированную модель.

Коммит реализации этого подэтапа — `4f21d5e`. Файл запуска на desktop теперь
вызывает `D:\UnturnedRust\play-tutorial.cmd`; проверена цепочка cmd → launcher
→ текущий Tutorial на 3 кадрах. Проект/сборки/кэш/temp остаются на D,
на desktop только маленький entrypoint. CMD проверен с CRLF/ASCII, чтобы
кодировка команд не ломала запуск.

Сводка с SHA кэша, пятью CPU-маршрутами, actual Vulkan и отдельным коротким
1080p замером: `docs/reports/2026-12-09-tutorial.json`. Исходные ассеты и PNG
не входят в Git. Замер RTX5060Ti не подтверждает 60FPS полной игры на старом GPU.
CI `48314524010` проверяет точный `4f21d5e`: MSRV1.88 PASS, Windows/Linux
на момент этой записи ещё выполняются. Не переносить предыдущий green CI
на новый коммит; финальный результат нужно дописать после завершения.

## Обратная связь с первого запуска — в работе

Пользователь не перепрыгивает низкую оранжевую стенку, хотя прыжок и
приземление работают; также движение ощущается несогласованным с герцовкой.
Actual barrier native X15.189..23.189, Z−2.218..−1.218, topY34.82534 над
floor33.82534: высота1м. SDK PlayerInput.RATE=.08 и первая jump-фаза без gravity
дают reference Y .56/.931648/1.114944/1.109888 на .08/.16/.24/.32сек; прежний
60HzEuler дал лишь.8916м. Engine-правка сохраняет jump7 и воспроизводит эту
piecewiseSDKтраекторию с60Hzcollision queries; actualorangeQA продолжается.
49engine-тестов ужеPASS, включая0.2..1.1м препятствия с обеих сторон.

Монитор локально подтверждён1920×1080/144Hz. Camera прежде напрямую использовала
60Hzphysicsposition. Добавлена interpolation previous/current для обычного
рендера, без изменения simulation и rawmouseyaw; тесты144/240Hz PASS.
Scripted one-tick-per-frame GPU probes сохраняют точные позы, отдельный
realtime-player-smoke проверяет обычный clock. Эти правки пока не опубликованы
как готовый фикс; перед обновлением сборки проверить actualledge, GPU и CI.

## Проверенный фикс обратной связи

Прыжок через реальный1мorangebarrier: доисправления0/12, после12/12валидных
маршрутов, strictmesh-overlap0 послекаждоготика. Sourceскорость7 иgravity29.43
неизменны; сохранена исходная0.08SDKjumpcurve внутри60Hzcollisionшага,
включаясубтиковыйпикприпроверкепотолка. 51engine-тестPASS, старые46сохранены.
ПятьобщихactualTutorialмаршрутовповторены—PASS.

Камера: presentation-onlyинтерполяция,2регрессиитестируют144/240Hzбез60Hzплато
иэкстраполяции. Real-timeGPU300frames/FIFO/144Hz,validation0,interpolation=true.
Сборкаreleaseобновлена, desktopentrypointостаётсянаTutorial. ДеталиPLAYER_MOTION.md.
ПервоначальныйCI48314524010для4f21d5eполностьюPASS: Windows/Linux/MSRV1.88.
Этотрезультатнепереноситьнаследующийsourcefixcommit—нуженновыйCI.

Локальная итоговая проверка исправлений (10 декабря):139 обычных тестов,
два отдельныхGPU-теста, fmt/Clippy/release PASS. Предыдущий циклCI зелёный
для4f21d5e; на новыйfixcommitзапускаетсясобственныйCI. Кэшschema1неизменён,
повторныйимпортне требуется. DesktopповторнозапускаетобновлённыйexeнаD.

Исправления опубликованы в `4cd3cc0` (10 декабря). Итог139CPU/process tests,
2GPU-tests, release/fmt/Clippy PASS. Реальныйrealtime300-frameпрогонподтвердил
144Hz/FIFO/interpolation,60Hzsimulation,validation0. Сводкадо/послеиSHAкэша:
`docs/reports/2026-12-10-player-motion.json`. CIточного4cd3cc0:
https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48318772905
— пока выполняется, результат ещё не объявлен зелёным.

## Завершённая проверка — 10 декабря 2026

Исправления управления: `4cd3cc0908d83c662f3ff338f338f6c08d7549e43864d36be17e7560604f8700`.
[CI 48318772905](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48318772905)
полностью прошёл Windows, Ubuntu (включая оба Vulkan-теста) и MSRV Rust 1.88.
Это результат точного кода исправлений; последующие изменения только документов.
Локально: 139 обычных тестов, 2 GPU-теста, fmt/Clippy/release — PASS.

В актуальном release клиенте подтверждены FIFO, монитор 144 Гц, физика 60 Гц
и включённая интерполяция камеры; 300 кадров с recreation/validation — 0 ошибок.
SHA-256 native-client.exe:
`a0655121c0c342fe401fe3eab87168e90f63f8dc301cec073ade3ad4c73de100`.
Кэш исходного Tutorial не менялся, повторный импорт не нужен. Пользователю
сообщено перезапустить прежний desktop-файл для загрузки обновлённого exe.

Оставшиеся границы: полный shader/visual parity, тело/руки и анимации,
автоподъём по ступеням/лестницам, streaming, gameplay, Workshop/plugins/editor.
После новых отзывов сначала воспроизводить конкретный маршрут и сохранять
регрессию; высокий FPS и свободный прыжок не заменяют такую проверку.

## Ступени и лестницы — 10 декабря 2026, проверенный подэтап ступеней

Grounded step-up использует исходный предел 0,4 м и непрерывные проверки
подъёма, горизонтального перемещения и спуска до настоящей опоры. Проверяется
место над головой, отсутствие пересечения и реальный выигрыш перед wall slide.
Спуск по небольшим ступеням удерживает контакт в пределах 0,4+0,1 м; прыжок
и падение с большого края не получают искусственного притягивания.
54 engine-теста, fmt и Clippy прошли; старые 51 проверки сохранены.
Проверены mesh/AABB, обе оси/стороны, walk/sprint, марш из четырёх ступеней,
низкий потолок, воздушный подход и отказ на препятствиях выше 0,4 м.

Это ещё не завершённый этап лестниц: оригинальные Ladder-триггеры и правила
CLIMB переносятся отдельно. Новый scene cache schema 2 готовится в рабочем
коде; активный пользовательский cache schema 1 пока не заменён. Реальные
маршруты Tutorial, общий workspace и GPU будут проверены после интеграции.

Идея DLSS 4.5 Frame Generation по запросу пользователя сохранена в ROADMAP
и BACKLOG с зависимостями/критериями. Официальный DLSS-G guide просмотрен;
никакая интеграция, загрузка SDK или смена графического API не выполнялась.
Текущий этап движения продолжается в прежнем приоритете.

## Проверенный подэтап лестниц — 10 декабря 2026

Engine-интеграция завершена:66 тестов, прежние51 регрессия сохранены.
Новый schema2 кэш наD: tutorial-locomotion.native-scene.json, SHA-256
ab1cd022121f6c152ad8652908df000683af3cdf371940e5bf829d61e3964a1c.
10 исходных Ladder volumes,33 source fingerprints; geometry98658 vertices,
23boxes/1664triangles не изменились. Native-кэш/PNG/original assets внеGit.

Локально:158 обычных тестов,3GPU-теста,fmt/Clippy/release PASS.
Реальный Vulkan-маршрут по #7:240frames,recreation,validation0,141climb ticks,
1attach/1exit,финальный исходный полY33.82535,grounded. ОтдельныйQA-cache
меняеттольконачальнуюточкудляавтопроверки;desktopиспользуеторигинальныйspawn.
Desktop→launcher→cache2 проверенна3frames. ПолныйoriginalCPUQA covers
подъём/связанные секции/удержание/спуск/поворот/потолок безпересечений.

Обычногоstairs-flightвTutorialнет(провереныrender/collider),поэтомуstep-up
march тестируетсясинтетически,аoriginalmap—налестницахиtoplip. Ограничения
иsourceконтракты:STAIRS_AND_LADDERS.md. ПредстоитудалённыйCIточногоновогокода;
результатstage1 eba4c9bнезаменяетполнуюинтеграцию.

## Завершённый этап — 10 декабря 2026

Код ступеней и лестниц: `cecbbab5e364f3e3ebc8dc44ad8f21348caf0a37afdc223230c99b10116c8a92`.
[CI 48446062637](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48446062637)
полностью прошёл Windows, Ubuntu с тремя GPU-тестами и MSRV Rust 1.88.
Локальные fmt/Clippy/release, 158 обычных тестов и 3 GPU-теста — PASS.
Сводка с SHA кэша и точным коммитом: `docs/reports/2026-12-10-stairs-ladders.json`.
В ней только метрики и результаты QA, без моделей, текстур или полного кэша.

Desktop запускает новый schema2-кэш; импорт уже выполнен на D, пользователю
не нужно делать его вручную. Исходная установка и SDK notices неизменны.
Старый schema1 сохранён на D как предыдущий проверенный образец, но текущий
клиент намеренно требует schema2 с семантическими лестницами.

Следующий этап выбирать по ROADMAP/BACKLOG: дальнейшие режимы персонажа,
валидация поверхностей и графического среза. Звук и DLSS4.5 записаны с
зависимостями; новые идеи не прерывают текущий проверяемый этап. Полный
capsule/slope-паритет, анимации, игровой контент и остальные обязательные
подсистемы этим этапом не объявлены готовыми.

Следующий приоритет блока персонажа записан в BACKLOG: STAND/CROUCH/PRONE,
изменение collision shape и камеры с проверкой места для вставания. Новые
режимы пока не реализованы; завершённый этап лестниц остаётся проверенным
результатом этого коммита. Анимации тела, звук и DLSS учитываются отдельно.

## Приседание и ползание — 10 декабря 2026, локальная интеграция

STAND/CROUCH/PRONE перенесены по тому же SDK: размеры 2/1,2/0,8 м,
скорости 4,5/2,5/1,5 м/с, камера 1,75/1,2/0,35 м и Lerp4dt. X/Z Toggle,
O tap/hold, held Space, headroom и строгий ростовой gate >0,5 с. Запрос
хранится отдельно от фактической формы; engine сохраняет source порядок
ladder→stance→movement. Ноги при смене формы не перемещаются.

Обнаружены и исправлены подъём под низким потолком (нужен фактический
подъём, а не обязательные 0,4 м), приоритет одновременного attach/X/Z,
повторный prone на отпускании долгого O и синтетические toggle при focusgain.
Сохранены старые 66 engine tests; тесты вынесены в player/tests.rs без потерь.
Структура и границы приближений: [STANCES.md](STANCES.md).

Локально: fmt/Clippy/release PASS, 181 обычный тест, 4 GPU-теста PASS.
Новый GPU-test выполняет два низких прохода: crouch/prone, blocked Stand,
выход, возврат STAND и camera clearance; validation0, resident upload1.
Прежние проверки прыжка, текстур и ladder topout сохранены. Первый прогон
нового fixture не задействовал camera clamp в медленном prone; входная точка
исправлена, проверка clamp сохранена и полный GPU-набор прошёл повторно.

На неизменном original schema2 cache SHA ab1cd022…4a1c CPU QA:12 сценариев,
6 проходов и 6 ожидаемых блокировок, strict overlap0. Два реальных Vulkan
маршрута: CROUCH7,5 м и PRONE5 м; восстановление STAND, grounded, две смены
формы, блокировка вставания, near-view overlap0, validation0, recreation.
98658 вершин/3551688 байт загружены один раз, dynamic uploads0.
QA spawn/yaw изменены только в отдельных копиях; desktop использует
оригинальную точку. Desktop→launcher→release проверен на3frames.

SDK notices и source cache проверены неизменными. Никаких новых зависимостей,
изменений schema или записи в Steam. Исходники/кэши/логи/сборки находятся на D.
Сводка без оригинальных ассетов: reports/2026-12-10-stances.json.
Удалённый CI этого изменения ещё ожидается; коммит и результат записать
следующей контрольной записью. Анимации тела, capsule/slope-паритет,
camera masks, stamina, звук и остальной игровой контент остаются впереди.

## Завершённый этап стоек — 10 декабря 2026

Реализация: `b4b541554b22ab7bac066bd51476f01d850441716c823d0cf92828aea9b62e96`.
[CI48450622936](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48450622936)
для этого точного коммита полностью прошёл: Windows, Ubuntu с4 GPU-тестами
и MSRV Rust1.88. Локальные181 обычный тест/4GPU/fmt/Clippy/release PASS.
Повторная original ladder#7 regression на новом коде:240frames,
141climb ticks,1attach/1exit,grounded,validation0. Сводка обновлена точным
коммитом, CI-job IDs и fingerprint проверенного release exe.

Desktop entrypoint использует новый release и прежний original schema2-cache.
Следующий приоритет: source capsule/slope-поведение на наклонных поверхностях
и краях, с эталонными тестами до замены AABB. Это известное оставшееся
отличие контроллера; анимации, звук и графические идеи сохраняются в BACKLOG.
Полный перенос персонажа или игры этим этапом не объявлен завершённым.

## Исправление прыжка на стол — 10 декабря 2026

Дефект пользователя воспроизведён: Table_Wood_0 top1.187496м надполом,
доисправления0/726подходов. ПовторныйSDKаудит подтвердил прежний свободный
apex1.114944м и отсутствие потери vY при боковом упоре. Причина — прежний
grounded-only step: исходный CCT сохраняет stepOffset при снижении.
Добавлена ограниченная посадка своего прыжка через реальные UP→XZ→DOWN,
потолок/реальную верхнюю грань и бюджет takeoff+sourceapex+.4. JUMP7 и
свободная кривая не меняются; посадка сбрасывает фазу и vY, цепочки буста нет.

Engine86 tests PASS, independent review PASS. Старый отрицательный1.2м
переосмыслен по CCT; отрицательный предел1.6м, потолки/нетопоры/ordinaryfall/
повторная коррекция проверены. [Подробности](TABLE_JUMP.md).
Общий локальный код также прошёл190 обычных и5GPU-тестов, fmt/Clippy/release;
GPU-набор включает новыйtablefixture и optionaltimestamps. OriginalVulkan
Table#6:110frames,1jump,grounded наY35.012848,validation0,recreation,
staticupload1/dynamic0. Полный matrix/result/sourcecommit/CI записать
следующимcheckpoint; GPU-профилирование по отдельному вопросу пользователя
ведётся отдельно от механики прыжка.

## Завершённая проверка прыжка и GPU — 10 декабря 2026

Enginefix `50f91d7b9f1becdf324ce5594e24ed512e762f665ecad35f6f25efce5b158642`;
GPUinstrumentation/integration `4e5775b033edc66302df674df0e5548d706cfe6fbac6fe495194c7c6930f7564`.
[CI48454236885](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48454236885)
точного4e5775b прошёл Windows,Ubuntu/Vulkan,MSRV1.88. Локально190обычных
и5GPUtests(6fixtureзапусков),fmt/Clippy/release PASS.

Exactbefore/aftermatrix: одинаковые726входов,0→726center-inside tabletop
landings,strictOverlap0,freejumppeakнеизменён. Extended13tables:3058valid
footprint landings,3045строгихcenter landings;13позднихдиагоналей уходят
с поддержанного края при продолжающемсявводе и сохранены отдельно.69invalid
начальныхподходов исключены. Повторныеoriginalladder/crouch/proneGPUмаршруты
PASS:141climb ticks,grounded,validation0,headroom иnear-viewchecks сохранены.
Desktop→launcher→новыйrelease PASS3frames. Кэш/SDKnotices неизменны.

По вопросуGPU30% добавлен opt-in `--gpu-timing`; обычный путь не меняется.
При1080p/FIFO144 статический1440frameprofile:144.01FPS,GPUmean0.3388мс,
p990.3626мс,1410samples. Profile использует TOP acquirewait для честного
исключения ожидания image, что может менять vertex scheduling; capture/present
не входят. Устойчивые30% скриншота не воспроизведены и причина того момента
не установлена; WMI/NVIDIA samples и ограничения описаны в PERFORMANCE.
Не заявлены GPU-оптимизация по проценту или минимальные60FPS слабогоПК.

Сводка с точнымкодом/CI/fingerprints: reports/2026-12-10-jump-gpu.json.
Дальше продолжать capsule/slope-план; boundeddescendingstep не заменяет весь
CharacterController. Звуки/графика/другиеидеи остаются вBACKLOG по зависимостям.

## Задержка у кромки — 10 декабря 2026, воспроизведено

Пользователь заметил паузу перед выходом наверх после предыдущего фикса.
Frozenbaseline d1d79b8 на том же originalTable#6: первый контактtick40,
полная остановкаXZ41–44, tabletop/возобновление45. Это4нулевых тика66,7мс
и83,3мс от контакта до выхода; потеря заданного продвижения0,550012м.
Свободная Yтраектория продолжается, значит причина в ожидании descending
gate, а не renderer/camera. До этого тесты проверяли приземление, но не паузу.

План реализации: настоящая upright capsule и непрерывные capsule queries
для статических mesh/AABB, contact-normal slide по оставшемуся вектору.
Округлый низ сможет проходить кромку на подъёме без включения risingstepOffset,
нового импульса или маскировки камерой. Kernel/BVH, Player и независимый QA
разделены по владельцам. Heightfield-support пока остаётся консервативным;
полная slope/skin/air-control эквивалентность требует отдельной приёмки.

Before726/3058 и новый frozenQAexe находятся наD, старые before-артефакты
не перезаписывались. Main готовит scripted stall metrics; новый physics-код
ещё в работе и не считается проверенным. Следующийcheckpoint — kernel и
controller tests, затем before/after по форме Capsule, GPU/release/CI.
Уточнены номера строк pinnedPhysX:1679–1734,1810–1862; прежние номера были
из закэшированного branch-снимка, commit/hash и алгоритм оставались верными.

## Капсульная геометрия — 10 декабря 2026, проверенный подэтап

Добавлен collision/capsule.rs: вертикальный отрезок+радиус, prone-сфера,
непрерывные запросы к AABB и прежнему triangle BVH. Contact radial normal
отделена от нормали исходной грани. Никаких heap allocation/locks в запросе;
стек64 и максимум64 итерации продвижения. Исчерпание бюджета останавливает
движение консервативно. Spawn/resize проверяют strict overlap отдельно.

9 новых геометрических тестов PASS, повторены root; Clippy engine all-targets
PASS. Аналитические плоскости/углы, 200м sweep через тонкую стену, prone,
начальное касание, segment/face и BVH/bruteforce150queries проверены.
Контроллер пока интегрируется: это не результат устранения паузы и не
подтверждение всех старых movement tests. Следующий шаг — тесты Player,
независимая before/after timeline QA и CPU-профиль, затем общийGPU/release/CI.

## Капсульный контроллер — 10 декабря 2026, локальная интеграция

UP→SIDE radial-contact slide→DOWN заменяет ожидание descendingphase у края.
Все static shape/resize/support/step/ladder queries Player используют Capsule;
public collision_capsule возвращаетResult. PRONE — сфера, spawn проверяется
тойжеформой. Движение вынесено вplayer/motion.rs; world/demo bodies не меняли.
JUMP/source freecurve прежние; terrain rectangle, skin иairfeedback остаются
явными границами. Прямоугольные bounds сохранены только как bounds/terrain.

204обычных теста (100engine/50player/10capsule),fmt/Clippy/release PASS.
5GPUтестов/6fixture runs PASS. ПервыйGPUпрогон выявил87µm partial-foot stall
послевыходаслестницы: разрешено закончить контакт только на тойжеопоре
в пределах прежнегоCONTACT_EPSILON; отрицательные.401/.5/highliptests
сохранены. Точный90tickCPUfixture и8направлений/геометрий проверены.

FinaloriginalCPU: canonical4→0stalls,0.550012→0.098167м lostprogress;
726/726 и3058/3058 центровых приземлений, strictcapsule overlap0. Нули
уже достижимой округлым низом кромки5976/21662→0/0; ранние слишкомнизкие
контакты классифицированыотдельно. #7/#8 actualladders400ticks PASS.
OriginalVulkan table110,ladder240,crouch360,prone380 PASS,validation0,
recreation,upload1/dynamic0; desktop3frames PASS. Исходныйcache неизменён.

CPUquerybench3,2млнзапросов:0alloc/0realloc, medianCapsuleSweep0,618..3,017µs;
часть запросов дорожеbox, полныйQA~3x сдополнительнымoracle (~17,7µs/tick),
это не FPS. Evidence:CAPSULE_MOVEMENT/PERFORMANCE иreports/2026-12-10-capsule.json.
УдалённыйCI точнойинтеграции ещё ожидается, код/результат записатьследом.

Предложения пользователяSoA/ReadOnly+Apply/чанки/пулы/Tracy внесены в
ARCHITECTURE/BACKLOG сbenchacceptance ипроверяемымдетерминизмом. ТекущийBody24B,
dedicatedsimulationpool ужеесть, hotMutexнет. SoA/командныйApply/runtimeBGpool/
Tracy пока не внедрены; следующиеархитектурныеподэтапы до массовыхAI/streaming.

## Завершённая проверка капсулы — 10 декабря 2026

Кодинтеграции `faed47ee345023522a44713f04eb7091416df4628dae157af15063cb404121c8`,
первыйkernelcheckpoint `34808f7`. [CI48460363121](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48460363121)
дляточногоfaed47e полностью PASS:Windows,Ubuntu с5GPUтестами,MSRV1.88.
Локально204обычных/5GPU/fmt/Clippy/release и4originalVulkanмаршрута PASS;
desktopentrypoint используетобновлённыйrelease. Receipt обновлёнточнымкодом,
CI-jobIDs иreleaseSHA; originalcache/SDKnotices сохранены.

Текущий баг паузы закрыт в указанномсценарии:4→0stalls,0.55→0.098мпотери,
726/726+3058/3058,strictcapsule0. Новыеfieldmetrics иGPUassertнепозволяют
засчитатьоднофинальноеприземление при задержке. Остаточныеограничения
terrain/skin/airfeedback описаны явно, полногоCCTпаритета не заявлено.

Далее: опциональнаяCPUтрассировка иbaselineмасштабирования по принятому
плану ARCHITECTURE, затем измеряемыеlayout/chunk/Apply/streamingподэтапы
по зависимостям. Нерешённыйterrain/slopeконтракт сохраняется вочереди;
не расширять массовуюсимуляцию/карту без этихпроверок. Пользовательские
идеи и техническиеуточнения сохранятьвBACKLOG, не прерывая текущийэтап.

## Поверхности Tutorial и зависание на баке — 10 декабря 2026

Устранено зависание на крутой грани Tank_Fuel_0: DOWN больше не обнуляет
скорость без ходячей опоры, остаток падения скользит без нового подъёмного
импульса. Исходный CLIP сохранён. Валидный 120-tick сценарий падает на пол
к tick20, airborne stationary ticks0, strict capsule overlap0. Полный
friction/slide16/air-feedback SDK этим исправлением не переносится.

Точная округлая terrain-опора вместо квадратного максимума убрала ложное
завышение на 11,4 см в нижней комнате: feet17,8253498 на настоящем mesh-полу
вместо17,9393082. Исходный ландшафт не выравнивался. Heightmap и активный
Landscape не выявили ошибки высот или скрытой hole-маски; вид в запущенном
оригинальном Unturned в той же точке ещё не сравнивался.

Renderer: полные mip-цепочки с RGB в линейном свете, trilinear, AF до8× при
поддержке GPU; исходные vertex normals при импорте; Back culling и LEqual
как у проверенных исходных shader passes. Новый schema2-cache a7232e7e:
все non-color поля равны прежнему, включая positions/UV/terrain/colliders/
sources/textures/ladders. Изменились цвета17837вершин; terraincolors прежние.
Старый cache сохранён, файлы Steam только читались.

Локально218обычных тестов,6GPU test functions/7fixture runs,fmt/Clippy/release
PASS. Image-test: minified checker около gray188 и отсутствие backface;
frozen baseline даёт муар и951синий пиксель, новый кадр — 0 синих и100% gray.
Actual Tutorial seam before/after PNG просмотрены: полосы фильтруются ровнее.
Static capture не доказывает отсутствие всех temporal artifacts.
Original Vulkan table/ladder/crouch/prone PASS:0stalls,141climb ticks,
grounded,validation0,10mips. Независимый CPU726/726+3058/3058,strict overlap0.

420000 terrain queries:0alloc/0realloc, median0,967/1,681/8,304мкс по трём
сценариям. Mips7×512²:10levels,9786700logical bytes (+2446668), CPU build
83,77мс разово. 1080p/FIFO720frames: GPUmean0,334→0,291мс, p99frame7,847→
8,326мс. Это короткий общий профиль изменений, не доказательство ускорения
каждой функции или60FPS старогоПК. Источники и пределы:
[SURFACE_CONTACT](SURFACE_CONTACT.md), [PERFORMANCE](PERFORMANCE.md).

Следующий контроль: точный source commit и удалённый CI, receipt с профилем
и fingerprints, desktop launcher на новый проверенный cache. Оригинальные
lighting/shaders/terrain normals, terrain CCD/Unity diagonal/полный CCT
parity остаются открытыми.

## Поверхности: результат сохранён и проверен в GitHub

Реализация `cd479e8f04910e57eeb2db65f46d7659bd2b27de967b296c9f44820f2e68af2e`.
[CI 48465936544](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48465936544)
точного commit полностью PASS: Windows, Ubuntu с Vulkan и Rust MSRV1.88.
Локальные218обычных/6GPU tests, release/fmt/Clippy PASS. Дополнительные
120-frame idle Vulkan прогоны подтверждают grounded на баке и ровном полу
комнаты: Y33,82535 /17,82535, validation0.

Desktop entrypoint теперь запускает `tutorial-surface-fixes-v1.native-scene.json`
(SHA a7232e7e); реальный Desktop→Rust launcher→release smoke3frames PASS.
Все проектные исходники, cache, build, temp и отчёты находятся на D.
Короткий receipt с точными hashes, независимым QA, pixel oracle и пределами:
[reports/2026-12-10-surfaces.json](reports/2026-12-10-surfaces.json).

Сообщённые hover/ложная опора и видимый static texture moire исправлены в
проверенных сценариях. Серый Landscape оставлен по источнику; runtime-вида
оригинала в той же точке нет. Оставшиеся slope/terrain CCD/CCT и shader
различия не закрыты этим checkpoint. Далее вернуться к принятому плану
CPU profiling/масштабирования перед массовыми AI и streaming; графические
эффекты и полный terrain material pipeline переносить по ROADMAP.

## Подготовка трёх независимых агентов — 10 декабря 2026

Общая база0af0801, действующий игровой code cd479e8 с зелёным CI48465936544.
Добавлены docs/TASKS, роли/границы AGENTS, D-only tools/dev.ps1 с отдельными
Cargo/target/temp/cache/outputs и межпроцессным GPU lock. PR scope guard
проверяет назначенный Task ID и все пути, включая source переименования;
19 positive/negative policy cases PASS. CI принимает worker PR synchronize,
проверяет ownership перед Windows/Linux/MSRV/Vulkan; main не переносится.

№2 назначена CONTENT-001 (read-only material/content dependencies), №3 —
GPU-001 (conservative camera-frustum culling без cache-schema изменений).
Worktrees/ветки и draft handoff PR создаются от следующего bootstrap commit;
проверку реальных EnvironmentProbe/metadata и CI записать после создания.
№1 параллельно готовит CPU-001 serial/1/2/4/8 baseline в своём engine scope.

## Три агента готовы к подключению

Bootstrap77814ad проверен CI48468001465. Worktrees №2/№3 созданы на D от
одной базы, отдельные Cargo/target/temp/cache/outputs подтверждены реальными
EnvironmentProbe и offline locked Cargo metadata. Credentials/config и
скомпилированные файлы в новые Cargo homes не копировались.

[Draft PR2](https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/2),
CONTENT-001, head d16048a: CI48468294935 полностью PASS.
[Draft PR3](https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/3),
GPU-001, head7e74be2: CI48468296405 полностью PASS. Оба — handoff с личным
STATUS.md, а не реализация задач; внешние агенты ещё не запущены. Права GitHub,
main, пользовательские client/cache не менялись. Политика19cases PASS.
Точные пути/границы/зависимости/приёмка: TASKS и agent-coordination receipt.

№1 продолжает CPU-001: общий arithmetic kernel и настоящий serial reference,
benchmark CLI для64/4096/65536 и1/2/4/8workers, нетаймируемый побитовый oracle
каждого тика. Targeted105+8tests/fmt/Clippy и tiny release smoke PASS;
полная workspace-проверка/изолированная сборка и измерения ещё выполняются.
Новых deps и изменений формата cache/физики Player нет.

## CPU-инструмент проверен; оба внешних агента работают

CPU-001 code a53c358: fmt/Clippy all-targets,226 обычных тестов, workspace
release bins и example в отдельном runtime агента1 — PASS. Локальный GPU demo
через общий exclusive lock тоже PASS, validation0. CI48468921224 точного
commit полностью PASS: Windows, Ubuntu/Vulkan, MSRV1.88.

Пользователь подтвердил запуск агентов2/3 в отдельных чатах. Проверены их
реальные worktrees/ветки и текущие изменения: №2 только assets, №3 только
renderer/scene/GPU tests. Общий root clean, конфликтов с a53c358 нет
(read-only merge-tree обоих handoff branches, без слияния в worktree/main).
TASKS переведены в работу; личные файлы и процессы других агентов не менялись.

Полный CPU performance run намеренно остановлен только у агента1 после
сообщения о параллельной работе: чужие сборки делают isolated baseline
недостоверным. Итоговый JSON замера не создан, timings не приняты. Это не
падение физики/теста; инструмент и correctness checks проверены, чистый
performance baseline остаётся открытым до согласованного свободного окна.
Receipt: reports/2026-12-10-cpu-baseline.json. До него не делать выводы
о SoA/chunk/worker speedup. CPU-002 по-прежнему зависит от измеренного baseline.

## INT-001: результаты агентов приняты — 10 декабря 2026

CONTENT-001 exact024963d (PR2) принят merge9252c8a после независимого/lead
review иCI48471658306. Generated merge tree совпал с локальным candidate.
Повторные assets tests и no-default-features library PASS. Integrated real
six-type audit даёт прежний049f5c15 SHA:98nodes/103refs/19selected sources.

GPU-001 exacta06fa4d (PR3) принят merge1bc11ca после review иCI48471950256.
Объединённое деревоa25bc9fe проверено ДО remote merge: fmt/Clippy/release,
264 обычных test invocations (19 повторных imported module tests),7GPUfunctions
и дополнительный ignoredCPUgeometryprofile PASS.16 точных RGBA comparisons,
Tutorial/front/rear/recreate/portrait,validation0/residency PASS. GitHub merge
совпадает с проверенным tree. CI48474301493 общего1bc11ca полностью PASS:
Windows,Ubuntu/Vulkan,MSRV1.88. SOURCE/SDK notices/cache2 сохранены.

Original table/ladder/crouch/prone Vulkan повторены на общей release:grounded,
0stalls,141climb ticks,validation0,staticupload1/dynamic0. Версионные бинарники
D:\UnturnedRust\releases\int-001-1bc11ca; D launcher переключён, Desktop smoke
3frames PASS. Старые бинарники/cache сохранены. Main не сливался.
Сводка и exact hashes: reports/2026-12-10-integration.json.

CPU-001 quiet matrix завершена после остановки агентов: clean94f9b5a,
3s project-process gate до/пусто после;15 cases/modes,7repeats,720lockstepticks,
побитовое совпадение. P50 для64:serial0,3мкс противRayon0,8..4,1;
для4096 serial17,6мкс,2workers14,9; для65536 serial296,3мкс,4workers86,0,
8workers81,1. Timer overhead не вычитался; Windows/frequencies не изолированы.
Это AoS24/demo/floor scheduling baseline, неAI/FPS/проверка слабогоGPU.
Полные per-repeat данные добавлены в cpu-baseline receipt; отменённая ранняя
попытка сохранена как rejected, её timings не использовались.

Следующие назначения: №2 CONTENT-002 Workshop inventory/resolution, №3 GPU-002
source material requirements + synthetic references. DATA-001 проектируется
ведущим в MATERIAL_CONTRACT; production material/lighting slice — GPU-003 после
его реализации. Общие schema/контракты не меняются рабочими агентами.
Политика active tasks обновлена,19 scope tests PASS. Новые задачи — новые PR
после разрешённой fast-forward синхронизации своей чистой ветки.

## DATA-001A: идентичность материалов и texture bindings — 10 декабря 2026

Ведущий реализовал независимую часть DATA-001: cache::materials. Валидируемые
source identity с canonical i64/u64 строками, container SHA/logical file,
Original/Workshop/editor namespace, UV, Null/Pending/Resolved references.
Pending без известного container допускает None; фиктивный hash не создаётся.
Авторские duplicate property names сохраняются через source_slot; duplicate
ordinal отвергается. Canonical JSON сортирует slots, finite UV нормализует
signed zero. Это не shader interpreter и не scene schema3.

Вход1MiB доserde, выход bounded writer;256bindings/4096texture identities.
Приватные поля/wire и проверка registry при построении/парсинге; прямого
Deserialize MaterialBindings нет. Обычный Serialize не является bounded
persistence API. Source/asset-kind/GPU readiness остаются ответственностью
адаптера. Нет FS/bundle/GPU/новых deps в модуле; works without import-bundles.

12новых tests PASS. Первый негативный тест поймал Serde tagged unit variant,
принимавший extra fields: private Original{}/Null{} устраняют обход. Общие
fmt/Clippy-Dwarnings/release и276test invocations PASS (19 repeated modules),
assets no-default30PASS. Независимое staticreview SHA326fef70: blockersнет.
Защищён весь cache/ namespace ведущего, scopepolicy21cases PASS.

Изменение cache.rs — только pubmod; RenderVertex/SceneCache/schema2 прежние.
Published client SHA4fba6ae3 и cacheSHAa7232e7e сохранены, notices неизменны.
Локальные GPU не повторялись: runtime/renderer не затронуты. Удалённый CI
точного source commit проверяется после push; receipt сохранить следом.

GPU-002 содержит рабочий draft требований в своём worktree (ещё не принят):
этот input использован для ограничений, без копирования его файлов. DATA-001B
(семантика каналов/shader/pass/vertex и migration) остаётся открытой до его
приёмки. Не выдавать neutral envelope за полный материал или shader parity.

## DATA-001A: зелёный exact CI и checkpoint

Source `7f8af3bacbf71aebb97283acee58f44cb307c7bda0ee3a3972d741a8b0e90f5b`.
[CI48484442452](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48484442452)
полностью PASS:Windows,Ubuntu с inheritedVulkan fixtures,MSRV1.88.
Локальные276test invocations/30no-default/21scope,fmt/Clippy/release PASS.
12новых material tests и независимый review без blockers. Receipt с exact
hash/границами: reports/2026-12-10-material-inputs.json.

Принятый общий API: native_assets::cache::materials. Это завершённый подэтап
identity/bindings, не весь DATA-001: shader/channel/vertex semantics и scene
migration остаются DATA-001B до принятого GPU-002. Общий cache/ namespace
защищён от изменений №2/№3. Published client/cache сохранены побайтно;
в пользовательский launcher новый неиспользуемый API не публиковался.

## INT-002: Workshop и требования материалов приняты — 10 декабря 2026

PR №4 exactb06549f принят mergea15bff6:11 SDK/Rust source hashes и8 synthetic
CPU references сверены ведущим, независимое review без blockers. Это требования
и эталоны; production shader/material pipeline прежний. UnityStandard includes
и original runtime golden остаются недоступны, BRDF/normal packing не угаданы.

PR №5 exact01a8a7c принят merge527dba5 после review и зелёного exact worker CI.
Локальный premerge tree74408bb4 совпал с GitHub merge tree. fmt/Clippy/release,
309 workspace test invocations (19 повторяют модули),53 no-default lib +8
Workshop CLI/library tests,8 material references PASS. Общий
[CI48489522019](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48489522019)
точного527dba5:Windows,Ubuntu/Vulkan,MSRV1.88 PASS; PR-only ownership job ожидаемо
skipped. Новая scope policy CONTENT-003/GPU-003 локально21cases PASS.

Integrated release CLI повторил synthetic Workshop report byte-identically:
SHAe9b6fa07,6packages/15files/22nodes/1GUIDconflict/1cycle/missing999. Реального
Workshop root304930 нет; CLI сообщил not_found и не создал папку. Наличие
offline inventory не означает Steam ownership или runtime mod compatibility.
Полный sanitised receipt: reports/2026-12-10-integration-2.json; сырые ассеты
и отчёты с оригинальным payload в Git не добавлялись.

Published int-001 client/cache и SDK notices сохранены побайтно. Новые binaries
в desktop launcher не публиковались: текущая волна не меняла игровую графику.
Main не сливался. DEPENDENCIES повторно сверяет Cargo.lock, пути runtime на D
и запуск; новых библиотек нет. Агентские worktrees не переключались ведущим.

Следующий шаг: №1 DATA-001B общий material/channel/vertex контракт; №2
CONTENT-003 authored tangent/UV1/color presence/dimension; №3 GPU-003 backend
SRGB/linear calibration. Назначения, границы и acceptance — TASKS/AGENTS.
GPU-004 после этой подготовки. Звук CONTENT-004/AUDIO-001 — следующая отдельная
волна, сначала шаги/прыжок/приземление; полного shader parity не ждёт.

## DATA-001B: общий материал и authored vertex inputs — 10 декабря 2026

Реализован material companion format1 в cache::materials::{scene,semantics,
resources,vertices}. SceneInput становится неизменяемым MaterialScene после
проверки typed registries, ordinal/primitive IDs, UV-ссылок, finite/collection/
aggregate payload budgets. Shader/template/evidence, исходные scalar/colorRGBA,
raw shader pass states и effective Pending/Resolved отделены. Textures сохраняют
raw format/color-space/sampler отдельно от decode/интерпретации; UV orientation
явно применяется после authored slot transform. Нет автоматического inference.

Позиции/normal/tangent sign, RGB/RGBA, UV0..7 размерности1..4 сохраняются;
SourceLocal/NativeWorld различаются. Геометрия не трансформируется форматом.
Сохраняются topology/draw order и degenerate triangles; отсутствующие каналы
не подставляются. Структурный evidence не доказывает source parity/GPU readiness.
JSON64MiB, geometry64MiB, decodedRGBA32MiB,220000vertices/660000indices;
коллекции ограничены во время decode, output — writer, new — counting writer.

Независимое review поймало roundtrip bug: geometric Vec growth после JSON
увеличивал retained capacity сверх бюджета. RGBA и geometry compact-ятся перед
aggregate check; регрессии3×1536² textures и3×65537 all-channel vertices PASS.
Добавлены32tests:341workspace invocations (19 reused modules),85no-default lib,
fmt/Clippy-Dwarnings/21scope cases PASS. Clippy отдельно поймал большой template
enum: evidence вынесен в Box без изменения JSON. Review после исправлений —
без blockers. Release и удалённый exact CI фиксируются следующим receipt.

Новых зависимостей/FS/GPU в контракте нет. Legacy SceneCache2 и published
int-001 client/cache/notices сохраняют прежние SHA; from_json нового формата
требует reimport legacy baked data. Source adapter и production renderer пока
не подключены; полный shader/lighting parity не заявлен. Общие cache/контракты
остаются у ведущего; CONTENT-003/GPU-003 можно продолжать независимо.

## DATA-001B: release и exact CI завершены

Source9ded7c16ddca5c17eb9c9a481c79bfa71b9ed092a24c5f03ecc2468dc8a80dde.
[CI48496011038](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48496011038):
Windows,Ubuntu с inherited Vulkan fixtures,MSRV1.88 PASS. Локально release
workspace,341test invocations/85no-default/21scope,fmt/Clippy PASS.32новых tests;
независимое review без blockers после обеих capacity regressions и UV orientation.
Exact hashes/limits/лог-SHA и границы: reports/2026-12-10-material-scene.json.

DATA-001B закрывает общий формат и legacy policy; source adapter и production
material renderer не реализованы этим commit. Следующий integration slice —
принять CONTENT-003/GPU-003 и подключить DTO в GPU-004 с synthetic calibration,
затем подтверждёнными source shader/pass входами. Current desktop/cache2 прежние.

## INT-003: authored channels и backend encodings приняты — 10 декабря 2026

PR7 exactdaaee16 принят merge5eecccb; PR6 exacta87c12c принят merged5694d4.
Независимые code reviews без blockers; worker exact CI4/4 PASS для каждого.
Combined premerge tree3b83f437 совпал с GitHub tree. Ведущий повторил fmt,
Clippy-Dwarnings,release,370ordinary test invocations (24 reused modules),8GPU
functions плюс дополнительный ignoredCPUgeometryprofile и isolated child.
CPUprofile timings не принимаются как performance baseline. GPU validation0;
12encoding phases/24samples,actual targetSRGB,RGB128/188,texture transfer1,
staticupload1/dynamic0;16 legacy RGBA comparisons PASS.

Lead original-source IR check:6types/7primitives,shared authored arrays,
UV0/tangent present и UV1/color absent; metadata SHA98aa95e2 совпал с worker.
Core до/после прежний. Worker fresh schema2 cache повторно захеширован ведущим
и побайтно совпал с baseline SHAa7232e7e. Unknown layouts остаются явным отказом.
Raw tangentW/color dimensions не полностью совпадают с ограничениями нового
DTO: adapter не вправе молча coercе/pad/drop; ограничение записано в контракте.

[CI48501668033](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48501668033)
точногоd5694d4:Windows,Ubuntu/Vulkan,MSRV1.88 PASS. Exact hashes/границы/логи:
reports/2026-12-10-integration-3.json. Новых dependencies нет; notices,
published int-001 client/cache сохранены. Main не сливался, user binaries не
переключались. Worktrees других агентов не менялись ведущим.

Новые назначения: №2 CONTENT-004 AudioClip/source codecs; №3 GPU-004 отдельный
production opaque-unlit/base-color путь по MaterialScene с calibration, без
original parity claims. №1 AUDIO-001 events/backend и последующий adapter.
Разрешён client/build.rs только агенту3 под новый renderer WGSL; Cargo/main/CI/
cache по-прежнему у ведущего. Новая scope policy26cases PASS, новые задачи —
новые draft PR после ff-only своей чистой ветки. Подробности в TASKS/AGENTS.

Checkpoint35d299e с назначениями CONTENT-004/GPU-004 и build.rs scope прошёл
[CI48503309047](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48503309047):
Windows,Ubuntu/Vulkan,MSRV1.88 PASS, включая26ownership regressions. Источники
обоих агентов приняты, новые поручения можно начинать от общей чистой базы.

## AUDIO-001A и FPS-001: локальная реализация — 10 декабря 2026

Пользователь подтвердил работу внешних CONTENT-004/GPU-004; их worktrees не
менялись. Ведущий добавил source cadence/landing observer, native per-tick
descending contact diagnostic без смены physics math, bounded PCM mixer32voices,
SPSC128 и CPAL output. Отдельный --audio-self-test использует quiet synthetic
tones до Vulkan; в игровом пути source bindings пока отсутствуют. SDK movement
jump branch не содержит прямого audio call, вымышленный cue не добавлен.
Source witnesses/точный охват/limits — AUDIO.md; source routing/3D — AUDIO-001B.

Параллельное review поймало лишний output frame при pitch0.75 и8000→11025Hz:
endpoint теперь exactu128 dyadic ceil; регрессия14700frames PASS. Bank удерживается
до join callback, voice end не освобождает PCM. Mono cancellation/quantization
diagnostic исправлен и проверен. Не заявлять CPAL error path lock-free или
трёхсекундный deadline для всего shutdown. Новые cpal0.18.2/rtrb0.4.0 закреплены,
лицензии отдельно, Linux CI получает ALSA headers. SDK notices прежние.

Запрос maximumFPS: существующий uncapped main loop уже Poll без frame sleep.
F3 включает/выключает FPS/frame ms в title (defaultON), 250ms window/presented
intervals; минимизация сбрасывает измерение и ждёт события. Physics60Hz прежняя.
Подробная frame history теперь opt-in и≤1M samples, обычная игра не растит Vec.
Первый implementation checkpoint33e1c6b прошёл6targetedtests; финально8FPS tests.

Локально fmt/Clippy-Dwarnings/415ordinary invocations PASS (24 reused modules),
независимое review без blockers после fixes. tools/dev.ps1 исправлен для одного
Cargo argument: typed string[]; реальный single-arg fetch PASS. Release/native
audio и uncapped original-scene smoke, exact CI и versioned desktop promotion
сохраняются в следующем receipt. На этой промежуточной записи D launcher ещё старый.

## FPS-001 опубликован; native audio callback проверен

Source54e247b50181555bfbd2cd67462816ebee3c3e58264114ee0660da873a74e938,
local415tests/24reused/45new,Clippy/fmt/release PASS. Native diagnostic48kHz,
stereoF32:9callbacks/4896frames,4798non-silent,2completed,errors0. Это проверка
PCM delivery, не физической слышимости или source assets. Game bindings pending.

Original Tutorial executable smoke1500frames1920×1080:actualIMMEDIATE,
validation0,motion_sound_errors0. Это correctness smoke при работающих других
агентах, не performance baseline. Versioned release fps-audio-54e247b проверена
через launcher3frames, затем D play-tutorial.cmd переключён на неё с --uncapped;
реальный desktop-entry smoke3frames PASS. Маленький wrapper на C не менялся,
старая int-001 release и предыдущий D script сохранены. Уже запущенный старый
процесс сам не обновляется: нужен новый запуск.

Hashes, исходный текст локального D script, limits и точный CI48513361224 —
reports/2026-12-10-audio-fps.json. Ни renderer/cache/Steam, ни worktrees агентов
ведущий не менял. Следующий звук — AUDIO-001B после source CONTENT-004.

Exact source54e247b прошёл [CI48513361224](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48513361224):
Windows,Ubuntu/Vulkan,MSRV1.88 PASS.415ordinary invocations/45new/24reused,
native callback и real desktop path подтверждены. FPS-001 и AUDIO-001A закрыты;
AUDIO-001B original binding/3D по-прежнему открыт, работа агентов4-й волны идёт.
Пользователь подтвердил видимый counter2100..3000FPS в текущем срезе; это не
benchmark полной игры/слабогоGPU. Full60FPS goal остаётся неподтверждённым.

## INT-004: приняты importer audio и production material API

PR8 exacta22ce4a принят merge884d66b; PR9 exact1b8c15f принят merge50dc44d.
Worker CI4/4 PASS для каждого, независимые read-only code reviews без blockers.
Premerge candidate tree83682d5d совпал с GitHub combined tree; main не сливался.
Ведущий получил477ordinary test invocations PASS (40 reused modules), fmt и
Clippy-Dwarnings PASS. GPU/release/original audit ещё выполняются на этой записи.

CONTENT-004:24surfaces/72bindings/29definitions/367clips, один grasswalk PCM
decode. Это metadata/decode audit, не игровой звук; movement catalogue366clips
больше cap256 текущего playback bank. AUDIO-001B требует явного complete closure
фактически используемых surfaces либо обоснованного нового бюджета без truncation.
GPU-004: отдельный synthetic MaterialScene→GPU API, не original Standard parity.
FPS-001 user release54e247b и cache schema2 остаются текущими.

Следующая волна записана в TASKS: №2 CONTENT-005 source physics surfaces,
№3 GPU-006 rectangular RGBA8/explicit samplers; №1 AUDIO-001B PCM bridge/cache/
selection/3D. Policy32cases PASS, старые задачи4 закрыты для новых PR; audio
import modules временно зарезервированы ведущему, surfaces — отдельные модули.
FSB Vorbis MIT notice скопирован отдельно из pinned unity-rs-core0.6.3;
Cargo.lock/исходные SDK notices сохранены. Итоговый INT-004 receipt будет дополнен.

INT-004 локальная приёмка завершена:477ordinary/40reused,fmt/Clippy/release PASS.
9GPU functions,2isolated child invocations и дополнительный ignoredCPU geometry
profile прошли; его timings не принимаются как performance baseline. GPU4:
4phases/80samples,24draws,2resources/80texturebytes,geometryupload1/каждыйtexture
transfer1,validation0; GPU3:12phases/24samples,16legacyRGBA comparisons PASS.
Original audio strict audit ведущего совпал с worker SHA d68d73e5 и count27/24/
72/29/367,0blockers, source unchanged; original grasswalk decode SHA9d4c3be6.
Frozen original Tutorial release кадр SHA0e41e558 побайтно прежний,validation0/
staticupload1/dynamic0. Desktop release54e247b/cache/SDK notices/lock неизменны.
Coordination review выявил общий assets/main.rs как будущую точку пересечения:
он зарезервирован ведущему, surfaces report запускается opt-in harness; exports
assets/lib.rs/bundle.rs остаются Agent2 на время CONTENT-005. Policy33cases PASS.
На этой промежуточной записи final combined CI ещё ожидался; нового игрового
playback этим этапом нет.

INT-004 закрыт: [CI48519087375](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48519087375)
на exact0627d735f5f76a083580584b5d2294db0926fb2185221a47cd6909ff10de7552
завершён success:Windows,Ubuntu/Vulkan,MSRV1.88. Policy guard PR-only job skipped
по условию push;33regressions выполняются в ordinary jobs, оба worker ownership
job PASS на exact heads. Независимое receipt review проверило hashes/counts/
границы без blockers. Итог: reports/2026-12-10-integration-4.json.
CONTENT-005/GPU-006 можно начинать после ff-only своих чистых веток; main и
пользовательская release54e247b не менялись. Ведущий следующий AUDIO-001B.

## AUDIO-001B1: импорт и native original output — 10 декабря 2026

Пользователь подтвердил продолжение звука и запуск внешних CONTENT-005/GPU-006;
их worktrees не менялись. Typed PCM bridge, independent native bank, source
selection/RNG/nullslots/ACK и opt-in client/launcher wiring реализованы.
Movement closure366clips/366slots/29definitions/24surfaces:28994260f32bytes;
cap256→512 с прежним32MiB/32voices/SPSC128. Bones отдельно.

Первый run поймал Windows trailingdot normalization в output guard; raw spelling
проверяется доabsolute. Повторный509ordinary/40reused PASS. Три independent
source/code reviews без blockers; fake fresh objecthash comparison удалён:
encoded range hash свежий, object bytes покрыты финальным container fingerprint.
Original full import PASS/source unchanged; bankSHA61f850ce,29183175bytes.
Native Tile walk/run/landing3scheduled/3completed,49callbacks/24096frames,
23986non-silent,errors0. Bank/rawPCM толькоlocalD; .gitignore защищает extension.

Ground unknown до CONTENT-005, source-confirmed Tile толькоladder; explicit hidden
surface override лишь diagnostic, виден в report. Desktop release54e247b прежняя.
Movingattached3D/UnityDSP не заявлены; onsetdistance/centredpan описаны в AUDIO.
Clippy-Dwarnings PASS после перехода наas_chunks и docparagraph fix. Release/CI
и Vulkan gameplay smoke ещё выполнялись на этой промежуточной записи;
повторялись только9cache tests для chunk loops, общий509test run уже прошёл.

Source14394914dcd34fe446dc0a8543bf96e192c20184ca49a874ec27d5ea591bc1a4
tree42b86b83:fmt/Clippy/release/509ordinary/40reused,94no-default library и9targeted
cache PASS. Exact CI48525530146:Windows,Ubuntu/Vulkan,MSRV1.88 PASS.
Release original Tutorial240frame с explicit diagnostic Tile override:2footsteps/
2landings/4logicalACK/4scheduled/4completed,backenderrors0/validation0,
staticupload1/dynamic0. FrozenPNG0e41e558 побайтно прежний. Не proofреального
surface mapping: CONTENT-005 всё ещё в работе. Desktop54e247b/cache/SDKnotices/
Cargo.lock прежние; main не сливался. Receipt: reports/2026-12-10-original-audio-bank.json.
B1 закрыт; B2 ждёт surface intermediate и отдельный source ground query/adapter,
initial-touch/backface/layer/tag/finite terrain детали записаны в AUDIO.

## INT-005: промежуточный checkpoint приёмки — 10 декабря 2026

Принят GPU-006 PR10 exactff2ed998 → merge7f9eb166; затем CONTENT-005 PR11
exact8d3a8a3c → merge729ada70. Оба independent read-only review без blockers;
exact worker CI4/4 PASS:48524914018/48528365286. Ownership33policy/finalpaths
проверены, common candidate tree7ae1d09f совпал с GitHub merge tree.
Combined local tests/release/GPU ещё не запускались на этой записи.

Сохранён результат контента: source report3e47da25/3514424bytes,28sources,
6prefabs/47instances/7colliders/8terrain materials/4225points,0blockers.
Source prefab ranges ещё не world contacts; layer/tag отсутствуют, terrain
context unredirected. Не объявлять automatic ground sound mapping готовым.
GPU6: v2 rectangular textures/explicit sampler, legacy/v1 прежние; worker
34patches×4phases/validation0/residency PASS, root повторит combined GPU suite.

Ведущий параллельно делает AUDIO-001B2A: read-only bounded sphere ground probe
boxes/mesh/finite terrain, не меняет движение. Source query semantics и caveats
сохранены в AUDIO. Для дальнейшего lighting calibration готовится отдельный
SyntheticLambert workflow prerequisite; GPU-005 original Standard parity не закрыт.
Следующие поручения назначаются после общей приёмки; worker checkouts не менялись.

AUDIO-001B2A реализован: short sphere probe без изменения движения, boxes/mesh/
finite terrain, stable indices/native ties и явные input/work budgets.10новых
tests PASS; independent review без blockers. Combined572ordinary/60reused,
fmt/Clippy PASS. Nativef64 centre/sourcef32 addition и positive-box contract
зафиксированы как границы, не Unity parity. Добавлен shared SyntheticLambert
variant для GPU007, lighting renderer ещё не реализован. Новые назначения
CONTENT006/GPU007 и boundaries сохранены в TASKS/AGENTS, scope35cases PASS.
Следующий checkpoint содержит exact source code/CI и оставшиеся GPU/source checks.

INT-005/AUDIO-001B2A закрыты в указанном объёме: exact source
`efd1f70fa1d696ea44b51e98e820a976848eec2756e278c8d6ca299b5c6b7e52`,
treec9486144; [CI48534446768](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48534446768)
Windows,Ubuntu/Vulkan,MSRV1.88 SUCCESS. Локально572ordinary/60reused,
100no-default lib/fmt/Clippy/release/35scope cases PASS.10GPU functions и
3isolatedchildinvocations PASS; CPU geometry profile в этой приёмке не запускался.
GPU6:34patches×4phases/28resources/1288logicaltexturebytes/transfer1,
validation0; прежниеv1/encoding/12syntheticlegacyRGBA comparisons PASS.
Optional original culling comparison не запускался; frozen original кадр
проверялся отдельно. Original surface
harness ведущего повторил worker report3e47da25 побайтно; source unchanged.
Свежий legacy reimport выполнял worker, ведущий только перепроверил его SHA;
отдельного fresh legacy import ведущего в этой приёмке не было. Frozen release
Tutorial PNG0e41e558 побайтно прежний,validation0/staticupload1/dynamic0.
Новых dependencies/lock/SDKnotice изменений нет. Desktop release54e247b прежняя,
main не сливался. Полные hashes/границы: reports/2026-12-10-integration-5-ground.json.
Независимая сверка receipt подтвердила9hashes/counts/trees/CI и ownership без
blockers. Исправлен счётчик текущих syntheticRGBAcomparisons:12, optionaloriginal
case не запускался; исторические16 старых этапов сохранены. DraftPR1 обновлён
под итоговую реализацию/проверки/новые назначения.
CONTENT006/GPU007 можно начинать после ff-only своих чистых веток от актуальной
codex/native-foundation, содержащейefd1f70. Ведущий продолжает B2 adapter;
готовность normal ground sounds или original Standard этим не заявлена.

## AUDIO-001B2B: текущая разработка collision companion

Продолжение от clean663a5b6; remote foundation совпал, новых worker PR на старте
нет. Ведущий не меняет Agent2 lib/bundle/surface/preview или Agent3 renderer.
Добавлены native collision-only companion с exact scene-byte binding и полным
покрытием geometry indices, offline placement replay и BVH query policies.
Cache9targeted tests и ground17tests (7новых) PASS; combined tests/release/CI и
original replay пока не проводились на этой записи. Точный контракт/границы:
COLLISION_SURFACES.md. Query metadata остаётся Pending до CONTENT006; terrain/
pre-post phase/runtime audio и Desktop promotion не готовы. Исходная сцена,
банк, SDK notices и пользовательский release не изменялись.

B2B checkpoint перед original replay: fmt/Clippy workspace-all-targets -Dwarnings
PASS, cache9 и ground17 targeted PASS; mapper12synthetic tests включены в текущий
workspace run, результат ещё ожидается. Independent read-only cache/I/O review
и secondary mapper review без blockers. Код публикуется для восстановления
контекста, а не как завершённый игровой звук; все runtime файлы на Agent1 D.

Source6c06c3f/tree272c3774: exactCI48543420691 Windows/Ubuntu-Vulkan/MSRV1.88
SUCCESS. Original collision replay PASS:49placed colliders/23boxes/1664triangles,
5source PhysicMaterial names, всяcollisiongeometryf32bits совпала с существующей
сценой. Source fingerprints сверены до/после; дваpure replay byte-identical.
Create-new/overwrite refusal/source-root refusal PASS. Companion60217bytes,
SHA53c617ab, толькоAgent1outputs на D. Query factsPending/terrainmappingfalse.
Локальный workspace run ещё собирался на этой записи, release/frozen smoke далее.
Receipt: reports/2026-12-10-collision-surfaces.json.

B2B закрыт в указанном collision-only объёме. Локально601ordinary invocations,
60reused/29newordinary functions,fmt/Clippy/release PASS.9no-default targeted
проверили новый cache contract без import features; остальные100no-default tests
на этом этапе повторно не запускались. Original opt-in harness157.32s PASS.
Release3frames640×360 frozenTutorial:PNG0e41e558 побайтно прежний,validation0/
staticupload1/dynamic0. Полный local GPU suite не повторялся: renderer не менялся,
Vulkan CI exact6c06c3f SUCCESS и новый local frozen smoke PASS. Performance
baseline не заявлен. Root Dense-index companion опубликован только вAgent1outputs;
original cache/bank/Desktop54e247b/SDKnotices/Cargo.lock сохранены, main не сливался.
Явное поручение уточнить необязательность кодинга ПОСЛЕ звука записано как
EDITOR-REQ-001 в BACKLOG/TASKS; до условия возврата EDITOR.md не меняется.
Новый внешний PR12 CONTENT006 checkpoint9a59af3f находится вdraft/WIP;
final worker checks/original receipt ещё ожидались. Предварительный readonly
terrain/SDK review без P1/P2 blockers; не интегрирован. После него адаптировать
root B2B synthetic fixtures к новому ColliderSurface.query и проверить combined
tree; source flags/terrain effectivecontext/source framephase — следующий B2C.
Agent3GPU007 остаётся назначенным, новых renderer PR на этой записи нет.
При B2C rawqueryfacts не равны runtimeflags: SDK rubble/tag-layer repairs и
Rigidbody RaycastHit.transform проверять отдельно. Для defaultGreen/redirect
targets внеlegacy scene.sources нужна отдельная verified dependency policy
semantic companion; collision-only B2B subset policy не расширяет этот контракт.
Финальная независимая сверка receipt подтвердила16distinct files size/SHA,
601ordinary/60reused/29new/no-default9+100filtered, original/frame/release/CI
counts без blockers. DraftPR1 обновлён подB2B; finaldocs checkpoint не меняетRust.

## INT-006: CONTENT-006 и GPU-007 приняты — 10 декабря 2026

Finalworkerheads: CONTENT006 PR12 exact5599b6a0 и GPU007 PR13 exactdaa313cb.
Независимые readonly reviews без P1/P2 blockers, ownership15/11files PASS,
обаexactworker CI4/4 SUCCESS:48549734042/48547007757. CONTENT006 сохранил старый
ColliderSurface3fields, queries вынесены в отдельный ImportedPrefab companion;
прежняя заметка о необходимости менять rootfixture устарела, исправления не нужны.

Временная local branch codex/integration-006-review, candidate4f17b32c:
tree1eb99aa9. Локальноfmt/Clippy-Dwarnings/654ordinary invocations/release PASS.
Полный GPU suite11functions/4isolatedchildren PASS; CPU geometry profile skipped.
Lambert6scenes/24phases/164patches, UBO288/upload1/stableresidency/validation0;
прежниеunlit/encoding/samplers и16legacyRGBAcomparisons включаяoriginal PASS.
Rootoriginalqueryharness PASS48.63s: report3579508bytes/SHA b87e7d04 побайтно
совпалсworker. Sourcebefore/after/7querylinks/32effective normal slots/0blockers.
Свежийlegacyreimport выполнялworker, rootтолькоиспользовалпрежнийкэш.
Releasefrozen3frames640×360PNG0e41e558 побайтно прежний,validation0.

PR13 принят merge88a6f059, затемPR12 merge80e8f8f. Actual merged tree1eb99aa9
совпал с провереннымcandidate; rootвернулсянаcodex/native-foundation черезff-only.
Main/Desktop54e247b/SceneCache2/Cargo.lock/SDKnotices не менялись. ExactmergedCI
ещё выполнялся на этой записи. Новых dependencies нет. GPU007 — controlled
Lambert calibration, неoriginalStandard. Queryfacts authored, неruntimeeligibility.
Общий movement bank уже содержит aliasesвсех7source материалов Tutorial с
walk/run/land bindings; повторныеручныепривязкиподкаждуюкарту не нужны.

ДалееAUDIOB2C1: сохранить проверенные authored flags/tag/activity в native
collision companion через exactqueryjoin+verifiedTagCatalog. Не использоватьих
какготовыеruntimeflags: SDKrepairs/rubble/regionactivation/Rigidbodyhittransform
требуют дополнительногоsourcewitness. Обычныйgroundaudio/terrain/phaseещё впереди.

AUDIOB2C1 реализован: SourceQuery companion join проверяет полный count/identity/
range/order; missingmetadata остаётсяPending. Converter проверяет owner/PPTR/
class/hash, bounded parentchain/ANDactivity, typed/rawscalar agreement иcatalog
tagName. Falseflags сохраняются, материал на eligibility не влияет. RootI/O
binds installedTagCatalog после проверенногоsourcefingerprint; sourcebefore/after
по-прежнему проверены. Constructor/Schema1SceneBinding/geometry не менялись.
Первый compile поймал неверный namespace validate_query_links в rootwiring;
исправлен одинpath, до запускаtests. Затемfmt/Clippy/661ordinary invocations/
release PASS,7новых tests (6converter+1join). Original opt-in42.27s PASS:
все49records теперьResolved AUTHOREDfacts,23boxes/1664triangles/5materials прежние.
Это неeffective runtimeeligibility, неterrainmapping и неordinarygameaudio.
SourceCPUhelperreview и независимыйsecondaryreadonlyreview безblockers.
Scope назначений CONTENT007/GPU008 и37ownershipregressions PASS; C1 exactCI
будет проверен послеcodepush. ВсёD, Desktop54e247b/main/sourcebank/scene прежние.

Finalsourcea9a7b77ad363f22684b89fa287d6adbcb7d0dbdd2405ee7258429d8cca647337,
tree5ba12dbe: exactCI48558305336 Windows/Ubuntu-Vulkan/MSRV1.88 SUCCESS.
Integration80e8f8f exactCI48554113796 такжеSUCCESS. OwnershipPR-only наpush
skipped;37regressions выполняютсяordinaryjobs илокальноPASS. C1legacyNoDefault
иполныйGPU suite повторно не запускались: новыйкодтолькоofflineauthoredmapping,
renderer/gameplay path неизменён; ранеепроверенныйINT006GPU/frozenproof отделён.
Receipt: reports/2026-12-10-integration-6-authored-surfaces.json.
Зависимости/AGENTS/TASKS обновлены; C7/G8 назначены, старые задачи6/7 закрыты
дляновыхPR. Пользовательские вопросы сами по себе не меняют текущийэтап.
Финальная readonlyсверка receipt проверила17artifacts size/SHA,actualcounts/
trees/CI/scope37 безblockers. Историческийrootnamespacecompilefail сохранён;
последующиепроверкиисправленногоa9PASS. НовыхRustправокпослеa9не было.

## AUDIO-001B2C2 — материалы земли, 11 декабря 2026

Добавлен immutable runtime DTO `cache::surfaces::terrain`, format
native-terrain-surfaces/schema1. Общий SceneBinding и отдельный provenance
manifest; максимум64tiles×256²cell IDs/128palette entries/32MiB JSON.
Normal/no-holiday/no-editor — явный единственный контекст первой схемы.
Lookup по native XZ отражает Z один раз, повторяет source f32 floor/clamp,
возвращает borrowed Resolved/Pending или отсутствие tile, без I/O/locks/alloc.

Pure compiler выбирает strict > победителя восьми весов, tie/allzero→slot0,
разрешает redirects один раз на slot, не подставляет второй слой или Grass.
I/O producer связывает parsed bytes с hash и сценой, перепроверяет source до/
после; дополнительные semantic definitions только для запрошенных GUID.
Публикация compact JSON create-new через temp в том же каталоге, без записи
в Steam и перезаписи. Два независимых readonly review: no P1/P2 blockers.
Открыта только внутренняя видимость shared C006 redirect parser/API, bodies
не менялись; effective.rs reserved ведущему, scope regression добавлена.

Локально fmt/Clippy-Dwarnings/683ordinary invocations PASS:607unique names,
76reused,22new (14cache+6compiler+2I/O). Original opt-in PASS53.36s:
4tiles/262144 cooked cell centres совпали с source resolver по physical name,
effective GUID и native XZ.3palette GUID/Gravel+Foliage/20dependencies,
528764bytes/SHA64522416b787f2e6be00b0b04f8c0978dd76d20d8eec7edd15782398afb55eb0.
Codec roundtrip и отказ от overwrite/source-root publication PASS.
Полноту tile обеспечивает compiler+original count4; отдельного input tile-set
oracle нет. Высоты/triangulation и runtime contact path этим не проверяются.

Release workspace PASS2m41s;14 targeted no-default cache tests PASS (120filtered),
финальный fmt--check PASS.38scope regressions PASS. Exact CI после code push.
Renderer/engine/main/launcher не менялись, полный локальный GPU
suite не повторяется; прежняя интеграционная GPU-проверка остаётся отдельной.
Обычный звук/Desktop promotion впереди: source runtime eligibility/witness
CONTENT007 и pre/post move/contact adapter. EDITOR-REQ001 по-прежнему после
завершения звука. №3 открыл GPU008 PR14 exact773d53a1, назначено readonly review;
production shaders/shared DTO не менялись, принятие ещё не выполнено.

Source74c78f29f025de5ba6ed94f5ed96f4335991e5cc6b3d7e01603702c625c2f277,
treecb1eade8: exact CI48568815375 Windows/Ubuntu-Vulkan/MSRV1.88 SUCCESS.
PR-only ownership skipped наpush;38policy regressions выполнялись Rust jobs.
Независимая сверка receipt подтвердила8artifacts/7preserved hashes/counts/tree,
безblockers. Source/scene/bank/Desktop54e247b/Cargo.lock/notices прежние;
raw payload остаётся толькоD. НовыхRustправок после74c78f29 нет.
GPU008 exact773d53a1 прошёл два readonlyreview и CI48565188229 4/4 SUCCESS.
Root повторил29numeric/20archive hashes/19source hashes/2normalizedwrappers;
metadata47344bytes/SHA2b285d41 совпала. Доступность exact includes подтверждена,
compiled/runtime/golden parity не доказаны; принятие PR14 следующий шаг.

## GPU-008 принят — 11 декабря 2026

PR14 exact773d53a1 принят mergef26f0cdc, treef894faa2 совпал с локальным
merge-tree candidate. Изменены только14 audit docs/helpers/metadata/notice;
production crates/tools/Cargo/CI побайтно совпадают с проверенным C2.
Worker exactCI48565188229 4/4 PASS; два readonly review без P1/P2.
Root reference/source/metadata/wrapper проверки выполнены в предыдущем C2
приёме и не повторялись без новых изменений. Receipt с точными hashes:
reports/2026-12-11-gpu008-acceptance.json. Полный Cargo/GPU suite для docs-only
merge не повторялся; code CI48568815375 указан как reused, не свежий merge run.
Matching sources найдены; production Standard/compiled/runtime/golden parity
остаётся открытой. Исторический SDK lazy-fetch deviation worker сохранён.
Agent2 CONTENT007 работает; Agent3 новая задача пока не назначена. Ведущий
делает source pre/post move query phase C3, не ожидая завершения C7.

## AUDIO-001B2C3 — source query phase, 11 декабря 2026

Добавлен pure engine helper с отдельным cached source ground state (initialfalse),
snapshot до precheck и conditional postcheck. Retained material/query feet и
landing candidate разделены. LoadingUI-blocked branch сохраняетpre; disabled
controller/нулевое displacement не отменяютpost. Native Player/movement/backend
не менялись, обычный клиент ещё не подключён к этому observer.

Source audit pinned PlayerMovement подтвердил1176/1177/1347–1359 и отдельные
mode/remote branches. В review исправлен неверный generic invariant: underwater
может дать Water при grounded=false; dry from_cast по-прежнему запрещает
материал без hit. Добавлена отдельная regression. Fresh targeted13unit+4real
geometry→phase→MotionSoundTracker tests PASS; fmtPASS. Первый широкий targeted
filter запустил40lib tests и отфильтровал4integration, поэтому final integration
запущен отдельно без filter; в final counts учитывается фактический запуск4/4.
Full Clippy/workspace/release/CI ещё впереди в combined CONTENT007 candidate.
Agent2 finalhead213f3a04 содержит только docs поверх reviewed0b4d972; STATUS
готов к lead acceptance. Final readonly review и exact head CI проверяются.

## INT-007/C3 — объединённая проверка, 11 декабря 2026

CONTENT007 final213f3a04: independent review без P1/P2;5worker artifacts и
12C006 field joins совпали; exactworkerCI48574203276 и readyCI48577176477
оба4/4 SUCCESS. RootsourceC3dbb6ac4 объединён с213 в localcandidate8ff1b8e,
treed7f575df. Fmt/Clippy-Dwarnings/730ordinary(654unique/76reused)/release1m52s/
38scope/14ownershippaths PASS.17newC3 tests (13unit+4crossmodule),30newC7tests.
Rootoriginalharness25.38s PASS:239126bytes/SHA2d330ce4 совпал с worker,20sources
до/после,6prefabs/47placements/7bindings/18nodes/49components/0blockers.
Весь18source inventories полный иRBAbsent; внешнийruntimeparent этим не доказан.
Fresh C006/legacy import выполнялworker, root повторял только новыйwitness.
Standaloneclient check16.26s и normal dependency graph безunity-rs decoder PASS.

C3 source auditor review noP1/P2 послеWaterfix. RuntimeSurface eligibility,
signed source Move velocity/role/mode/water evaluator и client wiring ещё
впереди. Не использовать native descending landing getter как полную source
phase parity. Physics/renderer/backend/clientmain/launcher не менялись;
новый localGPU/frozen/performance/no-default suite не запускался. Семь preserved
hashes (Cargo.lock/notices/scene/bank/publishedclient/entrypoint) прежние.

Root C3 pushed, затем PR15 принят merge45d7b869. Actualtree d7f575df совпал с
локально провереннымcandidate; root вернулся наcodex/native-foundation через
ff-only. ExactmergedCI48579246713 ещё pending/inprogress на этом checkpoint.
Main/Desktop54e247b и EDITOR-REQ001 прежние. Receipt:
reports/2026-12-11-integration-7-ground-phase.json. СледующийC4 explicit settled
native-static context; agents2/3 закрыли текущие задачи, новых ещё нет.

Final INT007/C3 source45d7b8696d759d8edc9bd41970bf09d8afcee8891d5b5639c0150f0474018266,
treed7f575df: exactCI48579246713 Windows/Ubuntu-Vulkan/MSRV1.88 SUCCESS.
PR-only ownership наpush skipped;38policy regressions выполнены Rust jobs.
Независимая сверка receipt подтвердила13root artifacts,7preserved hashes,
actual730/654/76 counts,17C3tests иoriginalwitness/tree/release/standalonegraph.
На момент независимого audit CI ещё шёл; finalSUCCESS проверен ведущим отдельно.
После45 менялись только docs/AGENTS. Новых тестовых прогонов без новых Rust
изменений не запускалось. Аудио ordinarygame/Desktop остаются следующим C4/wiring.

C4 readonly preparation сохранена в COLLISION_SURFACES: из7sourcecolliders
6eligible/Camera17excluded в явноsettled staticcontext. PosterCollider подAlive,
TankBlock21/Clip неrepaint, rawactive неintact;18prefab RBabsence неexternalparent.
Объекты фактическиактивированы/conditionsSatisfied/intact255+positivehealth/
noexternalRB/nomutations — отдельныеcallerfacts, неследствиеallregionsloaded.
Conditions/Gore/Holiday не входятвC7typedDTO; дляcurrent6databsence перепроверена
сSHA, generalnewcontentUnsupported доverifiedinput. Terraincollidercontext и
sourcevelocity/clientphasewiring требуютотдельнойпроверки. Это предложениеC4,
неimplementedruntimecache. Новые задачиагентам2/3доегоутвержденияненазначены.

## Новые задания и CI environment — 11 декабря 2026

Назначены CONTENT008: bounded original character rig/skin/animation audit/import,
GPU009: test-only source-confirmed BRDF1 reference oracle. Полные тексты в
 docs/assignments/CONTENT-008.md и GPU-009.md; worktree/ветки и D runtime прежние.
Root делает AUDIOC4 runtime cache/compiler/client wiring, не трогает assets
lib/bundle exports и renderer-reference файлы агентов. Policy active IDs8/9,
GPU009 allowedpaths сужены до reference/thin cfg(test) export;40scope cases PASS.

По вопросу пользователя проверен красный PR1 head934e69f: run48581587435,
MSRVjob149281635011 упал ДО cargo на установке Linux headers. Ubuntu26 image
apt видел только Microsoft repository;8dev packages не найдены. Windows/Linux
и ownership jobs SUCCESS. Это не опровергает source45 exactCI48579246713.
Linux workflow labels закреплены ubuntu-24.04 по официальному runner catalog,
все Rust/MSRV/Vulkan checks и команды сохранены. Новый CI после push ожидается.
Receipt: reports/2026-12-11-ci-environment.json. Root ordinary audio ещё в работе.

## AUDIOC4 — подключение native surfaces, 11 декабря 2026

Реализован отдельный immutable effective companion schema1, exact C1 bytes/scene/
witness bindings, explicit settled-static-intact context. Изменять authored C1
query meaning не пришлось. Native codec15no-default tests PASS. Private compiler
поддерживает audited6 Tutorial GUID profiles, полный witness/owner/definition
joins и source fingerprints;8compiler+1IO tests PASS. Fresh original cook PASS:
49records/29included/20layer17excluded, terrain20/Ground enabled вявномnative
контексте; witnessSHA2d330ce4 и collisionSHA996ca280 прежние. Source before/after
и fresh C1 placement replay проверены. Effectiveoutput26770bytes толькоD.

Client adapter подключён кsourcephase иnativebank безdiagnostic surfaceoverride;
плотные flags/token IDs создаютсянаstartup, successfulquery безIO/alloc/locks.
8synthetic contact tests PASS (unknownocclusion,17mask,Groundqueryfeet/nativeZ,
CCTmiss/bindings/ladder). Source loading-timeprecheck priming не inventsflag.
Player.move_vertical_velocity сохраняетworkingvelocity доcollisionzero, не
толькоnative descending edge; mathmovement unchanged. Launcher forwards3cache
paths, strict CLI triples; nativeScene теперьпарситсяизтехжебайтовдляbinding.
Source auditor/cache+producer review и independentclientreview noP1/P2.
Fixed60observer/finite terrain/wholeUnityruntimeparity по-прежнемуограничения.

Fmt/Clippyworkspace-Dwarnings PASS27.78s. Полныйworkspace/release/original
scriptedgameplay/nativeoutput/validation иCI ещё впереди. Desktopнеобновлён.
Предыдущий CI environment coordination58f7bf7 source CI48670780967 SUCCESS;
ошибкаPR934e69f быладоcargoнаUbuntu26apt repo, неsource regression. Новые задачи
агентов CONTENT008/GPU009 опубликованы; их exports/rendererreference rootнеправит.

## AUDIOC4 — ordinary output и Desktop, 11 декабря 2026

Implementation `d4dad7efc5658cc28c75d5e60b3ff98052e1dc95565ca42a891c43f63c259da7`,
tree922b91d652fcc57e845d8c0ebe322e5e03f01cfb12052b2a9544acc250a864c6.
765ordinary/689unique/76reused/fmt/Clippy PASS;35новых tests, втомчисле15cache,
9compiler/IO и8contact; release workspace3m01s и standaloneclient32.86s PASS.
Normal dependency graph без Unity-format decoder. Source motion/collision math
не менялась; source-phase использует рабочую скорость до contact zeroing.
Полный GPU suite:11GPU functions/4isolatedchildren PASS,validation0. Incidental
CPU geometry benchmark шёл одновременно сrelease build, цифры не использованы.

Actual original Tutorial release:1200frames/374ticks,335Tile_Static query selections,
2footsteps+2landings/4logicalACK/4scheduled/4completed/51656non-silent output
frames; contact/motion/backend/Vulkan errors0, unknown surfaces0. OverrideNone.
Это output proof, не физическая слышимость/полный audio parity. Original terrain
field ранее проверен на262144centres; gameplay trace здесь толькоTile floor,
не все original поверхности. Debug1200frame probe также PASS.

Matching frozen640×360/240ticks PNG0e41e558 побайтно прежний. Первоначальный
1280×720 capture был несопоставим поразмеру; причина проверена независимо,
последующий matching640 run — authoritative. Scene/bank/C1/C2/lock/notices SHA
сохранены. Exact source pushCI48675685543 и PRCI48675691220 —SUCCESS, PR4/4.

Новый release D:\UnturnedRust\releases\audio-contacts-d4dad7e, bank/3companions
D:\UnturnedRust\cache\movement-contacts-d4dad7e. D:\UnturnedRust\play-tutorial.cmd
обновлён; Desktop C stub не менялся. Entry3frames:IMMEDIATE/366clips/nooverride/
backendstartup PASS. Idle entry невыдаётsounds и не заменяет movement trace.
Старый release и предыдущий D script сохранены. BUILD.json и recipe в
tools/local-launch/play-tutorial-d4dad7e.cmd; полный receipt:
reports/2026-12-11-audio-contacts.json. Mainнеmerged, PR1draft.

После audio+entry proof выполнен EDITOR-REQ001: требования к обычному GUI
авторингу без обязательного кода/конфигов, с доступной ручной правкой.
UI ещё не реализован. CONTENT008/GPU009 готовы как следующие поручения
вdocs/assignments; текущие авторские scope/exports ведущий не меняет.

Новые user observations сохранены: TERRAIN-QA001 — preview рельеф/смешивание
слоёв, screenshot+hash наD/BACKLOG; вернуться на графическом этапе. Короткие W,
Tile приCLIMB и silence наCamera17 проверяются отдельно по SDK+regressions;
менять source правила только ради звука на каждое нажатие нельзя. На момент
этой записи production не менялся, новые regression tests ещё выполняются.

## Audio user observations — 11 декабря 2026

Source audit и три meaningful regressions завершены:768ordinary/692unique/
76reused, fmt и Clippy workspace/all-targets/locked/-Dwarnings PASS10.58s.
Независимый test/source review без P1/P2; исправлена точность одного комментария
о camera positive control, без изменения операций теста. Rust production после
d4dad7ef не менялся: повторять release/GPU/банковый output не требовалось.

Короткие W: realPlayer+raisedAABB+probe+phase+tracker,8acceptedticks≈0.6м,
due4/request0 еслиdeadlineвidle; такиеже8ticksсdeadline=>4Walk. Затем удержание
даётWalkна140. Возможность тишины следует SDKtimestamp-before-gates, не
доказательство точной клавиатурной последовательности пользователя.
CLIMB: SDK явноTile, а неWood_Static геометрии; неизменныйbankTilealiases
ведётвoriginalWalkdefinition10/22nonnullclips. CameraSmall17 исключенаизmask:
miss+CCTgrounded=>materialNone; positive layer16 control возвращаетMetal.
Соседняяeligibleстена/пол можетдатьдругойзвук; always-silentнеобещается.

Подробные source anchors и границы:
reports/2026-12-11-audio-observations.md. Логи:
Agent1 outputs/audio-c4-observations-tests.log и -clippy.log.
Actual user key trace/Unity run на этойпозе не выполнялся. Не добавлен
искусственный звук на каждоеW и не заменён sourceTile приCLIMB. Exact-head
CI запускается этим checkpoint автоматически; проверить свежий HEAD/run при
продолжении. C4 source PR48675691220 уже4/4SUCCESS, new tests не ослаблены.

## INT008 и исправление повторных поручений — 11 декабря 2026

Проверены exact CONTENT008 headb0f7fa1d и GPU009 heada5bfec4b отbase58f7bf7.
Оба независимых code reviews безP1/P2; content secondary/scope/metadata audit
совпали. WorkerCI48680625166/48678562245 иreadyCI48684629470/48684282223 —4/4SUCCESS.
PR16 mergedcf66a329, затемPR17 mergedc26a2fd1. Actualtreea039d72b побайтно равен
локальному candidate7fe2a4c после root903770b; чужие worktrees не переключались.

Candidate:819ordinary/735unique/84reused, fmt/Clippy23.20s/release2m09s PASS.
Root fresh original_character opt-in PASS7.47s, два импорта307170bytes,
SHAfb40732b0ee7ae430a26100608036acd679bbee2f0fe3475c0e0a8b2cf52e47e совпалworker.
30nodes/2meshes652vertices/16palette+bindposes/2clips30Hz1s/6explicit blockers;
sources до/после неизменны. General packed decode всё ещё требует raw preflight,
installed rootBone и animation evaluator не восстановлены. GPU009 Decimal
recalculation28cases/952terms/error0,5source и8manifest hashes PASS; f64 Rust
error4.54747350886464119e-13 относится кauthor/unit traces, неGPUreadback.
MergedCI48685147504 Windows/Ubuntu-Vulkan/MSRV1.88 SUCCESS; PR-only ownership
skipped наpush,40scope regressions и21changed-path guard проверены отдельно.

Ведущий продолжил BRDF-PROBE001: bounded manualLE test-only ABI с f64 validation
доallocation, f32 quantization безclamps/renormalize, exact/finite/padding output
доallocation.10unique tests×2targets, combined839/745unique/94reused PASS.
Clippy3.59s/fmt PASS после замены2chunks_exact наas_chunks (MSRV1.88 API),
без ослабления warnings; independent codec review безP1/P2. GPUshader/dispatch/
tolerance ещё не реализованы. Source runtime после INT008 не менялся, новый
release/GPU/performance run для test-only wire stage не выполнялся.

Ошибка: в предыдущем ответе повторно отправлены уже завершённые8/9. Исправление:
архивные assignment headers, актуальные TASKS/AGENTS/DEPENDENCIES, новые отдельные
CONTENT009/GPU010 и46policy cases. Закрытые IDs отклоняются даже при собственных
notes paths. Новые задачи: bounded raw Mesh preflight до core decoder и controlled
Vulkan BRDF1 compute/readback поroot ABI. Не переиспользовать PR16/17.

Desktop audio-contacts-d4dad7e/scene/bank/lock/notices сохранены; main/PR1draft
прежние. Полный receipt reports/2026-12-11-integration-8.json. Root protocol
commit/checks после push сверять по текущему HEAD; исходный mergedCI выше точный.

Final root BRDF-PROBE001 code40b5cb19de211301a79f7325bec31db36adb0a9fde892fa2242638f22c3df553,
treed06fbdcd: pushCI48687095964 и PRCI48687102060 SUCCESS; PR4/4 включает
46policy cases, Windows/Ubuntu-Vulkan иMSRV1.88. Metadata audit сверил11log
artifacts иpublishedrelease/entrypoint hashes. Выявлен и исправлен старый широкий
раздел TASKS «Владение файлами»: теперь он повторяет точные character/probe
whitelists9/10, прежнее разрешение GPU007/build.rs не используется. После code40
менялись только docs/receipt/notes; новые Rust/GPU проверки не повторялись.

## TERRAIN-QA-001A: исходная сетка и точные координаты — 11 декабря 2026

Проверен SDK c8f74c43: Tutorial использует исходный шаг4м; native65×65 —
участок256×256м, а не уменьшенный целый tile. Четыре heightmap по132098байт:
1028общих edge-pairs,4225heights/4356source references и24576render-prefix
vertices совпали; source hashes до/после неизменны. Unity TerrainCollider
interpolation между samples этим не доказана.

Найден generic rounding mismatch: origin2999.7/spacing1.3/index197 давал
3255.7998046875 в preview и3255.800048828125 в engine. Source262d75e,
tree428f8f454e58d11978973c5b237c40eb3ce63bbbecdcab9d81323fc73230b559:
Terrain.validate/vertex и fallible bounded assembler теперь используют общую
native f64→f32 формулу. Старый несовпадающий fractional prefix требует reimport;
schema2 fields прежние. Tutorial4m/текстуры/физические поверхности/аудио/solver
не менялись, новой работы в fixed tick нет. Independent review безP1/P2.

846ordinary/752unique/94reused (7новых),149no-default, original opt-in1.92s,
fmt/Clippy48.51s/release2m01s PASS. ExactPR CI48692604641 —4/4SUCCESS:
ownership, Windows, Ubuntu24.04/Vulkan, MSRV1.88. Real Vulkan startup3frames
640×360/validation errors0, motion/contact errors0; frozen PNG побайтно прежний
0e41e558…. Это startup/frozen proof; полный GPU suite/звук движения/FPS здесь
не измерялись повторно. Прежняя C4 playback проверка имеет свой receipt.

Опубликован отдельный D release terrain-grid-262d75e, старый сохранён.
Обычный play-tutorial.cmd entry3frames/IMMEDIATE/366clips/startup PASS;
F3/uncapped сохранены, Desktop stub на C не записывался. Scene/bank/C1/effective/C2,
Cargo.lock/SDK notices hashes прежние, original assets в Git не добавлены.

Source audit установил custom landscape material→shader и raw control UV;
height/Fade blend отличается от baked preview. Runtime variant/sampler/mips,
matching original pose и visual parity ещё открыты. TERRAIN-QA001 целиком
не закрыт. Контракт TERRAIN.md, audit reports/2026-12-11-landscape-source.md,
точные артефакты и границы reports/2026-12-11-terrain-grid.json. CONTENT009/GPU010
продолжаются в других чатах; их файлы не менялись, main/PR1draft не объединены.

## INT009: raw Mesh preflight и реальный Vulkan BRDF — 11 декабря 2026

Проверены exact heads CONTENT009/PR19 0ddd7327 и GPU010/PR18 188af667
от назначенной базы40b5cb19. WorkerCI48694462170/48694147267 и новые readyCI
48709475880/48709473756 —4/4SUCCESS каждый. Независимые content/Vulkan/numeric
reviews безP1/P2;27worker paths/46policy cases PASS. Чужие checkouts не менялись.

Сначала проверен combined candidatef9dea468 от rootc31308c. Затем PR18 merged
b383b4a6, PR19 merged67740af2. Actualtreeeb649294188efdd0a00dae7d1874b812a266196f1039cd1274f6df752146aa27
побайтно равен candidate.886ordinary/789unique/97reused (37новых unique,
40invocations),149no-default/fmt/Clippy44.18s/release2m04s PASS.

Root original_character_preflight PASS9.80s: два fresh reports352704bytes,
SHAd4d972009933ae26ceee7eecaaaebaa47bed67ded47cde705634bac841f15b4e равныworker.
C008 compatibility307170bytes/SHAfb40732b и обе geometry digests прежние.
Raw skin2/4components доказаны отдельно от padding; sources до/после неизменны.
Private immutable Source(Vec) связывает metadata/hash/preflight/decoder;128MiB
aggregate проверяется до allocation. Сохранены два exact pins, Unsupported для
неподтверждённых layouts/packed/compression/streaming. RootBone/native bind-space/
animation evaluator этим этапом не реализованы.

Root real NVIDIA Vulkan compute на candidate: batches1/28/64=34/952/2176terms,
wrongmath0, guards/tail/input/repeat/faults PASS, validation0errors/0warnings,
syncON через teardown.952f32trace words побайтно равны worker NVIDIA.
Maxabs0.000256460931723268 grazing-both/visibility; worstcriterionfraction
0.01088456362891202 near-opposite-safe-half-clamp/lh. Pre-GPU criterion и
independent expected не менялись. Root wire/oracle/source fixtures прежние.
Process-only implicit overlay isolation на D, explicit Khronos validation
сохранена, registry/systemfiles не менялись. Noncoherent hardware branch,
original runtime/golden, performance и production Standard остаются NOTRUN.
Full local legacy GPU suite не повторялся; CI запускает его отдельно.

Exact mergedCI48710642766 SUCCESS: Windows/Ubuntu-Vulkan/MSRV1.88; PR-only ownership skipped на push,27path guard/46policy проверены отдельно.
Сохранены Desktop terrain-grid-262d75e/scene/bank/C1/effective/C2/Cargo.lock/
SDK notices. Новая публикация runtime не нужна для offline/test-only изменений.
Receipt reports/2026-12-11-integration-9.json содержит точные fingerprints.

Новые CONTENT010 и GPU011 имеют отдельные assignments и whitelists; старые
файлы9/10 архивированы.52policy cases отклоняют закрытые IDs даже для own notes.
CONTENT010 — matching source renderer rootBone/tail+Transform join без guess.
GPU011 — controlled raster BRDF по root BRDF_RASTER_V1 с independent pixel
oracle, perspective/fragment N/V и четырьмя float passes; source math reused
с compute, не второй scene DTO. Root contract прошёл независимый sanity review.
Ведущий далее готовит CHAR-RIG001 pose/bind-space контракт; original proof
требует CONTENT010. Main/PR1draft не объединены, raw original assets не в Git.

## CHAR-RIG001A: native skeleton math — 11 декабря 2026

Codeb325375d2256428efe762fe2fc93c3e7da7b199a0e11853b0255b5cca3c21bd6,
Tree d5f20d68dc75f1e90de96e3e47f4877cf183947d0fd2bf9280c94b5c36eb00cf.
Engine::rig: full affine hierarchy/explicit renderer-relative ordered palette,
position-only SoA skinning, retained transactional snapshots и exact Arc joins.
Caller-owned Rayon pool/128vertex chunks, serial и1/2/4/8workers bit-identical;
минимальный failing vertex стабилен. No locks/IO в kernel, result buffers reuse.

20rig tests с independent hand/f64 oracles и2unique metadata-layout tests PASS.
Full908ordinary/811unique/97reused;22new unique/22invocations (layout module
только один normal entrypoint),149no-default/fmt/Clippy1m42s/release2m39s/
52policy PASS. ExactPR CI48715685793 Windows/Ubuntu-Vulkan/MSRV1.88/ownership
4/4SUCCESS. Independent production/source/helper reviews безP1/P2.

Original layout opt-in48.33s PASS:117317144B corebundle/sourceSHA a3c7fc77…,
239nodes/hash b6dd59db…/type c18fd529…/2022.3.62f3/format22/LE/platform19;
16float32 e00..e33/64B row-major, hashes до/после неизменны, no numeric Mesh
reader. Следующий adapter проверяет эти exact pins/context, не general flat.
Historical C009 diagnostic32finite/invertible binds/128exactaffine bottom entries,
но default TRS не даёт identity palette и не доказана bindpose. Это diagnostic,
не original failure; mesh-local units не метры. SDK init/clip/mixing/procedural
phase/frame evidence сохранены в rig-init-source report. Authored binds не fitted.

Исправлены intermediate e87 Cargo inheritance и stable1.100 Clippy loop issue
из3a3, без waivers. Старый incomplete local run не считается PASS; все итоговые
проверки выше относятся к исправленному sourceb325. Existing locked glam0.30.10
reused в engine, lock graph delta только новая прямая engine→glam dependency.
SDK notices/scene/audio/published Desktop прежние; C не записывался.
Нового local GPU/performance/frozen run нет: client пока не вызывает rig math.
Original actor/normal-tangent/clip evaluator/animation/GPU skinning не объявлены.

Receipt reports/2026-12-11-native-rig.json; metadata reports rig-layout,
rig-default-pose и rig-init-source; общий контракт contracts/NATIVE_RIG_V1.md.
Далее001B source/generation/pose adapter после принятого CONTENT010. Внешние
агенты выполняют CONTENT010/GPU011; новых IDs/дублирования не выдавалось.
Main/PR1draft не объединены. Всё локально на D, original numeric assets не в Git.

## CAMERA001: третье лицо и выбор плеча — 11 декабря 2026

Запрос добавлен в ROADMAP/BACKLOG/TASKS, владелец№1, очередь после видимой
original model/minimal pose/source adapter. Подтверждены pinned SDK H/Q/E,
HOLD short/long distinction, smoothing/gating/handedness и sphere obstruction;
точные anchors и ограничения в BACKLOG CAMERA001. Runtime пока first person,
Rust implementation/testing этого пункта не выполнялись; правились только docs.
Текущие CONTENT010/GPU011 и CHAR-RIG001B не переназначаются. git diff--check PASS,
повторных Rust/build/GPU прогонов для плановой записи нет. Всё на D.

## CHAR-RIG001B2B1: paired source rig/geometry — 12 декабря 2026

`read_original_with_geometry` использует sealed layout proof и единственный
live C012 import, проецируя SourceRig из сохранённого им C010. Shared getters
private-field CharacterSourcePair сохраняют полный identity/palette/bind join;
нового decoder, geometry clone, cache schema или engine dependency нет.
Новый opt-in проверил две свежие пары и неизменность первой после второй,
все source TRS/bind/attribute/index/influence bits и accepted typed canonical
pretty+LF C010390961B/7450b1d5/C01241412B/e5fd9483. Source4hashes прежние.
Sourcef98ee465/treea0efa3f1:1122ordinary/149no-default/fmt/Clippy/release PASS,
original151.23s, exactCI48897967539 SUCCESS. Проверены только source admission
и старые регрессии; cache/native PreparedSkin/client draw/animation ещё не
подключены. GPU/gameplay/audio локально не повторялись без изменения этих путей.
Следующий root этап — проверенная интеграция готовых C013/G014, затем отдельный
bounded cache/normal-client bridge. [Receipt](reports/2026-12-12-source-pair.json).

## INT014: material-world/character и source body inputs — 12 декабря 2026

Source dc38f6123553b1c4abb26d3972d2f8f7f25cac6524c3b8d3535f41e49317bb84,
tree d8c55d9299e40afdf928fb7e45aa31a9b6b3c5b194204f2aa71c65308a695c70
равен candidate b5ad4a26828a1a857d924e718ed35f45fecf529801b9ed609ecd04d3e46b32e1.
G015/PR28→3894789f и C014/PR29→dc38f612 приняты последовательно; main/PR1draft
не объединены.1242ordinary/1104unique/138reused/48ignored/fmt/Clippy/release,
root fresh hardware/newchild+8affected+legacy и independent replay PASS.
Exact worker+ready CI4/4SUCCESS; source PRCI48954490259 fourjobs SUCCESS.
C014 inspected helper дважды дал4097B/SHA5dd288b3;8pinnedfiles239779B/17anchors/
10keys/28calls/9bodywrites(6null+2requestedfacekeys+skincolor)/11dirtygroups/9negatives.
Это controlled explicitfullapply recipe: initializer remoteThird/isServer=false
сам apply не вызывает. Actual texture/defaulttexel/runtime completion не доказаны.
G015 сохраняет oldV1refusal, shared camera/depth/pass/fence и full device count.
Root8PNG/432pixels/16digests/fixedRGB2 PASS(max0), savedSW replay max1. Только
4exported summaries независимы; unexported live/world/oldinstall totals отдельно.
Character668logical/672allocatedB HW; material actual allocation bytes пока unavailable.
Physicalnoncoherent/realdriverfaults/originalframe/pose/evaluator/effectiveclothing/
normal-tangent/parity open. B2B2A binarycache сохранён; exporter/client далее.
Receipt reports/2026-12-12-integration-14.json. Следующие C015/G016 contracts/scopes
опубликованы,345policyPASS; dispatch после exactCI. Root продолжает B2B2B.

INT014 assignment/policy f6d29398357fc6740da7d2fb87afcd9d959f7c8906968a43fc72b07bfdaaa7ca
прошёл exactPRCI48960339187 fourjobs SUCCESS и pushCI48960335907 Rust3SUCCESS
(ownership skipped);345local scope cases PASS. C015/G016 переданы один раз в
existing чаты №2/№3, оба новых turns active подтверждены. Модель/настройки и
чужие checkouts ведущий не менял. Root независимо подготовил actual B2B2B
export mapping/preflight/capacity/publication plan (own D B2B2B-live-export-plan.md,
16359B/SHA cb15cff7): public getters достаточны; четвёртый source — C010 layout;
resolved C010 rootBone и C012 authored N2/N4; raw source count отдельно от
flattened submeshes. Реализация exporter ещё не начата. Binary UPOSCHR1 frozen;
сначала exporter с полными joins BEFOREcopy, потом used normal-client CPU bridge.

## CHAR-RIG001B2B2B: same-live binary exporter — 13 декабря 2026

Source `d154d6bc4602df6094305469465558c98600a036e3d88c1a82168ca4906bd540`,
tree `d8a2a8bfff849d4ae6cd64a42fab4307992cc46dd57e04ab3dbf795136cfe714`.
Producer проверяет полные source/geometry/graph/identity joins до копирования,
сохраняет authored N2/N4 и публикует bounded UPOSCHR1 binary create-new вне Steam.
Generic source_io binary publication сохраняет прежний JSON pretty+LF output;
original output filename проверяется до absolute normalization. Review P2 harness,
допускавший write inside installation, исправлен ДО original run; открытых P1/P2 нет.

49newunique (38core+4sourceIO+2wrapper+5guard),1291ordinary/1153unique/138reused/
49ignored,194no-default/fmt/Clippy25.79s/release139.02s wall PASS. Original2fresh
157.65s test/165.40s wall:30nodes/2skins/652vertices/1830indices/1680authored pairs;
full manifest4sources и C010/C012 bits unchanged. Metadata1469B/SHA
`e6971188f584cbc8d1170863f035c98c97c1dcb4ee83e31ccd56e51d9f8acbe2`;
cache37304B/SHA `aac272d1c4bc62186a4f5e8eaee85837503dcb07835d1fbabd17773fcfb81145`,
generation `434c9f2be676f405c4076322235afb85b6888af95b5e47551569183bd74f8239`.
Exact pushCI48984267346 Rust3SUCCESS/ownership skipped; PRCI48984271836 fourjobsSUCCESS.
[Receipt B2B2B](reports/2026-12-13-character-export.json). Binary cache/source producer
готовы; normal-client/native basis/pose/GPU draw ещё не подключены. Далее B2B2C CPU bridge.
Persisted self-hash не fresh-source/frame/appearance proof. PR1 не объединён в main;
Desktop прежний, всё D.

## INT015: face0 identities и material bytes — 13 декабря 2026

Состояние следующих заданий в этом разделе зафиксировано на момент первичного ревью. Итоги приведены в INT016.

C015/PR31 head9c07dd9f→mergeda9a6767, G016/PR30 head651bc420→merge2ce55a31:
приняты, закрыты, не переназначать. Actual source
`da9a67679a931dc5623c367826140444f42c79309e6c97f4335b90d0c05d0106`,
tree `73001f622d46e4cc817ab772b6280d421221488a5e8aa831b03120040937f8f5`
побайтно равен testedcandidateb437e484. Exact worker+readyCI4/4SUCCESS;
merged-source PRCI48990310075 SUCCESS4/4. Combined1349ordinary/1203unique/
146reused/52ignored/fmt/Clippy33.70s/release145s wall PASS.

Root C015 fresh2reports5316B/SHA2f67159a в58.95s test: Texture unique class28/
pathID-4814103724627405627/1488B; EmissionMissing/closurefalse сохранены. Это source
identity, не Unity null/default emission/pixels/runtime appearance. G016 rootHW14phases/
0newcaptures/validation0 и9affected+legacy PASS. Independent numeric audit:
14saved=query/14lifecycle/14oldcount,30summaries/180usage; resident material bytes
HWunlit2256/Lambert2672, savedSW1232/1616. Successful requested allocation bytes
не physical VRAM/residency/FPS/driver-fault proof. [Receipt INT15](reports/2026-12-13-integration-15.json).

База выдачи заданий №2 и №3 — `dfa40aa8`. Проверки публикации прошли
в [PR (4/4)](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48995255165)
и [push (3/3 Rust)](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48995250765).
Отдельно проверены 533 случая разграничения прав.

После выдачи агенты представили две реализации. У CONTENT-016, PR33 `a79096d4`,
[CI 4/4](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/49014743493).
Ревью подтвердило P2 в `texture0/metadata.rs:160`: поле `m_MipsStripped`
помечено необязательным. Исправление передано №2. У GPU-017, PR32 `dca5854f`,
[CI 4/4](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/49010795270).
Ревью CPU-кривой завершено без P1/P2. Совместная интеграция ожидает исправления №2 и повторной проверки.

Следующий этап ведущего — чтение позиционного кэша персонажа обычным клиентом на CPU.
[Локальный план B2B2C](../../agents/agent-1/outputs/B2B2C-client-cpu-plan.md), 16 348 байт,
SHA-256 `f8dac0eb357e6e45cdba07705ba13ccaf4b1eb5a1b7e8a187c1e3b0939d76fbd`.
PR1 не объединён в main, Desktop прежний; original
frame/pose/evaluator/effective clothing/normal-tangent/parity остаются открытыми.

## INT016 — исходная текстура лица 0 и нативная кривая Эрмита, 13 декабря 2026

Ведущий последовательно принял PR32 (`dca5854f` → `8ec15580`) и PR33
(`f3787fcd` → `bbf5a09f`). P2 по `m_MipsStripped` закрыт. Восемь проверок
отсутствующих обязательных полей завершились до динамического чтения, чтения Texture2D и декодирования.
Дерево `fb53eb19` совпало с проверенным кандидатом. Прошли fmt, Clippy, release
и 1388 запусков тестов (1242 уникальных имени, 146 повторов, 55 пропущено).
[Итоговый CI, 4/4](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/49036284564).

Ведущий дважды прочитал исходную текстуру 16×16 RGBA32. Оба отчёта по 16 811 байт,
метаданные (14 199 байт) и mip0 (1024 байта) побайтно совпали с результатами №2.
Проверены байты текстуры и математика нативной кривой. Воспроизведение исходной
анимации и внешний вид персонажа в кадре остаются отдельными этапами. Далее B2B2C —
чтение позиционного кэша обычным клиентом до запуска Vulkan.
[Отчёт INT016](reports/2026-12-13-integration-16.json).
