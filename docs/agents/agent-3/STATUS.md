# Агент №3 — GPU-046

Task: GPU-046

База после fast-forward в `codex/agent-3-renderer` — `b7a1e100afa16e805d0a56fef133aad1440b4b5680509f341122f44e7c3ef265`.
[Матрица и отличия от Rust](GPU-046.md) · [Проверки, источники и хеши](gpu046/checks.json).
Точный head, ссылка и результаты CI записываются в черновике PR для этого коммита.

По SDK перенос звучит при захвате, повороте и завершении, в том числе отмене.
Ручной выброс звучит при создании, подбор — при удалении зарегистрированной модели.
Контакт с опорой, обычная кнопка и загрузка региона без отдельного звука.
Проверены 19 определений, 39 префабов и 1389 ссылок по PathID и имени в архиве.
Поправка после ревью №92 — при первом выборе у рюкзака №1185 размер ещё 0×0.
Выбран LightMetalEquipment. В обоих сравниваемых наборах по 8 позиций.
Сумма по 9 определениям осталась 78, у остальных 18 вещей изменений нет.
Согласованы 87 последовательностей, 70 граничных примеров и 352 комбинации условий.
Результаты статической сверки и модели на CPU не подтверждают фактический микс.

P1 до интеграции у №1 — проверить адресное прерывание, повтор после отказа,
согласованное движение модели, цели и Nearby. Только три документа.
Без сборок, игр, GPU и звукового устройства. Банк отдельно у №2.

## GPU-045 — предыдущее назначение

Task: GPU-045

База `codex/native-foundation` после fast-forward
`276d39b3a95fc5028c9ce2dc1a229fa8dc6a58fc06e44424db3b062b62dae73f`.
Ветка `codex/agent-3-renderer`. Точный head и CI в черновике PR.

[Отчёт и матрица](GPU-045.md) · [Сводка и контрольные суммы](gpu045/checks.json).
Использована прежняя сверка 13 файлов SDK с `c8f74c43`. Для 44 условий
по коду сходятся ожидаемые решения и расчёт по логическим признакам.
В 16 случаях есть зелёное выделение без вызова подсказки. Взаимодействие
проверяет цель при отпускании клавиши. В 13 случаях вызов `use()`
завершается без запроса подъёма.

P1 при интеграции у №1 — проверить смену цели и позы при удержании,
курсор и число запросов. P2 до визуальной приёмки — сравнить обводку
с полной игрой. Параметры её эффекта в открытом SDK не установлены.
Только три документа. Клиент, ресурсы и выпуск без правок. Без локальных
сборок и запусков игры или GPU.

## GPU-044 — принято через PR №87 и INT043

Task: GPU-044

База `codex/native-foundation` после fast-forward
`d171f2696cf359511e5a87dd14ea73260f47885490678c0d0039a1e560e4daa2`.
Ветка `codex/agent-3-renderer`. Точный head и проверки GitHub в черновике PR.

Два прогона на CPU по 17 604 состояния совпали. Время позы и смещение
корня согласованы при 30, 60 и 144 Гц. Максимальная разница 0,00003052
такта при допуске 0,0001. На 1 056 стыках совпали обе границы.
Все 2 072 сдвига позы на ±1 такт обнаружены. При паузе в шесть тактов
кадр перешёл с позы 151 на 157. Приземление 154 внутри этого интервала.

Прошли пять адресных тестов клиента и два теста движка.
[Отчёт](GPU-044.md) и [проверки](gpu044/checks.json).
Только три документа. Окно, GPU и звук не запускались. Замеров подошв,
таймера и физической задержки вывода нет. P1 у №1 до настройки шага —
свести запрос с группой тактов кадра и очередью вывода.

## GPU-043 — принято через PR №84 и INT042

Task: GPU-043

База `codex/native-foundation` после fast-forward
`47f3ed448e07ea5f7e2f21ac01e75e75288c4e9348ff2e4cf4f2cd2b2f460b9a`.
Ветка `codex/agent-3-renderer`. Итоговый SHA и CI в черновике PR.

Два запуска по 10 080 выборок совпали побайтно. В 5 040 парах
переход у преграды и нажатие H выбрали одинаковое время, позу и
единственное представление. Без модели рук в первом лице запрос
пуст, действие продолжается. Проверены оба плеча, два формата,
прерывание и соседние интервалы. Эталон выявил 10 видов подмен.
Девять адресных тестов клиента прошли.

[Методика](GPU-043.md) и [результаты](gpu043/checks.json).
Только CPU, в Git три документа. VM-02, P2 до расширения камеры —
проверить на кадрах Vulkan перекрытие рук и отсутствие второго
силуэта у стены. ANI-03, P2 до предметов — отдельно проверить
однократность событий симуляции. Клиент и выпуск не менялись.

## GPU-042 — принято через PR №83 и INT041

Task: GPU-042

База `codex/native-foundation` после fast-forward
`2bc85482c90e5f8a9c2c3e37f2cdb175db93a148342a2bcdd92d48e2b278af77`.
Ветка `codex/agent-3-renderer`. Точный head и CI указаны в черновике PR.

Две установленные версии камеры рук согласуются с SDK. В нейтрали
достаточно текущей Skull, вертикального угла 60° и плоскостей 0,01…256.
В осях модели Rust в покое вперёд +Y, вверх +Z. На лестнице поворот
зависит от текущего угла обзора мира и предыдущего кадра.

Локально прошли две серии по 924 сравнения на CPU, 20 проверок глубины
и 22 отрицательных примера. Наибольшее отклонение оси менее 0,003 пикселя.
Повторы совпали. [Методика и ограничения](GPU-042.md) и
[проверки](gpu042/checks.json). В Git только три документа.

P1 до приёмки рук — №1 сверяет позу и проекцию в клиенте на обоих
форматах, жесты с движением головы, лестницу и смену вида. P2 до
расширения режимов — отражение, транспорт и настройки. Локально
без сборок Rust, игры, GPU и выгрузки материалов.

## GPU-041 — принято через PR №80 и INT040

Task: GPU-041

База `codex/native-foundation` после fast-forward
`b25ddf7b85fd26a3c866091b58adb395820e8879e8f9a22ddd04f7c88925a896`.
Ветка `codex/agent-3-renderer`. Итоговый SHA и CI в черновике PR.

Подготовлена локальная тёмная тема. Две сборки совпали, проверены
58 областей, 21 маска подписи, 66 русских букв в трёх размерах и
29 отказов. На масштабах 1 и 1,5 все семь английских подписей
помещаются. В Git только три документа. [Отчёт](GPU-041.md) и
[хеши, команды и измерения](gpu041/checks.json).

P1 до приёмки меню — №1 сверяет отрисовку, наведение и курсор в клиенте.
P2 до новой локали или смены ресурсов — повторить проверку шрифта,
размеров и входных данных. Локально без игры, GPU и сборок Rust.

## GPU-040 — принято через PR №78 и INT039

Task: GPU-040

База `codex/native-foundation` после fast-forward
`8b3d5157aaaa58017fc87ff453294e536c1aea44528bd822fabb3e03339419ef`.
Модуль и тесты в `69b7fab1a2e6d5ff8b8e7eb97d8070a74d9323848a4e843a91afc3a754b7318c`.
Итоговая ревизия с заметками и общий CI в черновике PR.

Общая геометрия рисования и выбора по физическому курсору готова.
Сверены семь мест и 32 центра лиц по SDK c8f74c43. Проверены пропуски,
перестановки, 32 жеста вместе с 32 лицами, изменение размера и промахи.
На Windows прошли 8 из 8 тестов `gesture_layout`, форматирование пакета
и Clippy цели с `-D warnings`. Локально только CPU, без запуска игры,
Vulkan и общего набора проверок.

P1 до приёмки — №1 подключает ввод и рисование, сверяет пиксели и выбор
при смене DPI и потере фокуса. P2 до расширения профиля — проверить шрифт,
малые окна и другие наборы лиц. [Методика и ограничения](GPU-040.md),
[команды, результаты и хэши](gpu040/checks.json).

## GPU-039 — принято через PR №76 и INT038

Task: GPU-039

Ветка `codex/agent-3-renderer` обновлена fast-forward до
`be994eb9c082a1792d9b8e3aecea057ac925e8de341aa2f3c1ae86b446ee2250`.
На этой ревизии сверены подготовка поверхности, свет и шейдер. В Git
только три документа. Итоговый SHA и CI в черновике PR.

На синтетической согнутой грани с постоянным цветом две диагонали
дали разницу 17 и 14 уровней из 255 при нулевом повороте. На плоскости
освещение равномерно, тёмная полоса остаётся. Общая нормаль явно
размеченной грани убрала перепад в расчёте и сохранила отдельное
жёсткое ребро. Два запуска по четыре теста, 204 выборки, 171 вариант
упаковки, форматирование и адресный Clippy прошли.

P1 до приёмки одежды — проверить конкретный кадр в одинаковой позе
с разными текстурами и светом. P2 до внедрения — проверить группы,
швы и стоимость на GPU. Локально только CPU, без игровых ресурсов,
профилирования и изменений запуска. [Методика и ограничения](GPU-039.md),
[данные, хэши и команды](gpu039/checks.json).

## GPU-038 — принято через PR №75 и INT037

Task: GPU-038

База `codex/native-foundation` после fast-forward
`372ac82f14f804b6d8337d2dcaffde4e350b37925fa6eec3d6d55700f96fcc1d`.
Тесты в `bf4c54683271d005f660fb28ece303d7b271486363e56f55e0a214ccb845dbf4`.

**Дефект первого лица открыт.** В приседе на 3440×1440 угол кадра
выходит за тонкий выступ на 3,544 мм, центр крайнего пикселя на 3,462 мм.
Повторяется при ручном и автоматическом виде из глаз на 30, 60 и 144 Гц.
На 1920×1080 в этой позе зазор 43,584 мм. Для ведущего подготовлены
[точный пример и предложение правки](GPU-038.md).

В 6 552 проверках движения у стен, в углу и под широкими потолками
пересечений нет. На маршруте за плечом минимум 153,698 мм.
Пройдены 10 тестов, включая воспроизведение отдельного дефекта,
форматирование и адресный Clippy. [Протокол](gpu038/checks.json).
Только синтетика и CPU. Рабочая камера, рендерер и сборка без изменений.
Итоговый SHA и CI в черновике PR.

## GPU-037 — принято через PR №72 и INT036

Task: GPU-037

Чистая `codex/agent-3-renderer` обновлена fast-forward до
`c4efde4792c8094cda3deca5b340531919ade4787e46aa128a6677191d44a649`.
Код и тесты в `97eda42f39457456199a809c9d5a64aa229b1a6997444f31b21219efb0b9d0fe`.

Для Wave и Salute оба плеча и Spine_Hook следуют за головой после
смешивания с ходьбой. При остановке жеста сразу возвращается GPU-036.
Сверены три файла SDK. На CPU прошли 14 тестов, форматирование и адресный
Clippy. Для 32 поз наибольшее расхождение положения с расчётом f64
составило 1,68e−7 м или меньше при допуске 5e−6 м.

Только `cfg(test)`, синтетика и положительные равномерные масштабы.
У полюсов X активная ветвь отказывает. Ведущий подключает к клиенту.
Рывок при замене жестов и пользовательский запуск не менялись.
[Порядок применения](GPU-037.md) и [результаты](gpu037/checks.json).
Итоговый SHA и CI в черновике PR.

## GPU-036 — принято через PR №70 и INT035

Task: GPU-036

Ветка `codex/agent-3-renderer` обновлена fast-forward до
`8ac54bedad6d1b9410041c359c49008f7e800957becc696d7d2ab09de5e1287a`.
Код и тесты в `dd8fdd5c227c66be3d3fc5bc9db74aa5fa9ebe70749ef7e153b3d25828e5981e`.

Сверены четыре файла SDK. Готов расчёт поворотов позвоночника и головы
для трёх стоек без активного жеста. Повороты сглаживаются, сдвиг головы
берётся сразу из стойки. Восемь тестов, форматирование и адресный Clippy
прошли. На 468 обновлениях при 30, 60 и 144 Гц максимальная ошибка
направления 3,18e−7 или меньше, сдвига менее 7,21e−8 м.

Только CPU, собственные данные и `cfg(test)`. Игровой запуск, камера,
жесты и сборка без изменений. Ведущий подключает расчёт к текущей анимации.
Ветвь с активным жестом и рывок при его замене остаются отдельно.
Итоговый SHA и CI в черновике PR. [Интерфейс](GPU-036.md)
и [результаты](gpu036/checks.json).

## GPU-035 — принято через PR №69 и INT034

Task: GPU-035

Ветка `codex/agent-3-renderer` обновлена fast-forward до
`bef24d7c3c86aa44d238a1d9a3ac4640c9d39ccfd1929561730ab1a02d41f311`.
Код и тесты в `d92851e0405eb52485dc9c71477c376da6ec5f29d07a5c88d8cbb8f205b1b1ad`.

Сверены два файла SDK. Реализованы однократный жест, замена, повтор,
остановка по ID и сброс. Два представления границы дают одинаковое время.
После конца слой исчезает и при пропуске последнего кадра. На 30, 60 и
144 Гц проверен `BoundClip`, при прерывании сохранена фаза отдельного цикла.
Прошли 10 тестов, форматирование и адресный Clippy.

Только CPU и собственные данные. Модуль включён под `cfg(test)`.
Смешивание и подключение к игровой модели выполняет ведущий. Камера,
маска жеста и запуск с рабочего стола без изменений. Итоговый SHA и CI
в черновике PR. [Интерфейс](GPU-035.md) и [результаты](gpu035/checks.json).

## GPU-034 — принято через PR №66 и INT033

Task: GPU-034

Ветка `codex/agent-3-renderer` обновлена fast-forward до
`a0538b6a9c67c15d6ac03b41d73019b7b3586465af78516c708bbab52e7461a2`.
Код и тесты в `c2a1943d6927b14c330341ac11fae0e2853f57b14d84a0e10a332e41e0808866`.

Сверены три файла SDK. Маска приветствия включает обе ветви плеч и голову,
маска отдачи чести — правую ветвь. Выбор сохраняет статических потомков.
На собственном примере позвоночник, таз и ноги остались вне жеста.
Результат занимает 32 байта. Проверены все 256 индексов, некорректные
деревья и границы. Прошли 10 тестов, форматирование и адресный Clippy.

Модуль включён только в тестах. Смешивание и подключение к игровой модели
выполняет ведущий. Камеру, сборку и запуск с рабочего стола не менял.
Итоговый SHA и общие проверки — в черновике PR. [Интерфейс](GPU-034.md)
и [результаты](gpu034/checks.json).

## GPU-033 — принято через PR №65 и INT032

Task: GPU-033

Ветка `codex/agent-3-renderer` обновлена fast-forward до
`c002e8af98785358a05a7e9efd7356eda6b422a7d1548df642980fcb28ad688f`.
Воспроизведение в `604e76ad5cac815cbf9bf403567b8d5a1a849acaeda0d875b2ad7f1e792bfa09`.
Правка и тесты в `739e08cf4ab80e97773c0edc373e3552fac91ca2938dac85cad9e571f3da2746`.

На 30, 60 и 144 Гц при колебаниях около 62 см за две секунды вид менялся
8 раз, теперь один раз. Камера сразу переходит к виду из глаз ниже 62 см
и возвращается за плечо при 65 см. Оба порога выбраны для клиента.
На стене, в углу со сменой плеча, под потолком и на склоне зазоры сохранены.
Все 17 тестов камеры и препятствий, форматирование и адресный Clippy прошли.

Только CPU. Игру и Vulkan не запускал, сборку с рабочего стола не менял.
Итоговый SHA и общие проверки — в черновике PR. [Отчёт](GPU-033.md)
и [результаты по частотам](gpu033/checks.json).

## GPU-032 — принято через PR №62 и INT031

Task: GPU-032

Ветка `codex/agent-3-renderer` обновлена fast-forward до
`f20ee76b9096d3161e89827abc67dc229c4f6aa1fbee69db5094c59b8fb0bc5a`.
Расчёт и тесты в `6c7c8b1e97fff435fde75deb057bafc765bed9d1b2455ad3a3d4d61ad88739da`.

Сверены четыре файла закреплённого SDK. Готов выбор семи движений и
переход за 15 тактов из текущей смеси. Все 9 тестов, форматирование
клиента и строгий Clippy прошли. Проверены 49 пар движений, прерывание,
стена, воздух, ползание и отказ встать из приседа и положения лёжа.
Полный набор оставлен CI. Итоговый SHA и CI записываются в черновике PR.

Видимое движение ещё не подключено. Ведущий подключает выбор клипов
и фазу в клиенте. Модели и GPU не использовались. Управление звуком
осталось у вызывающего кода. [Отчёт](GPU-032.md) и [квитанция](gpu032/checks.json).

## Предыдущий GPU-031 — принят через PR61 / INT030

Task: GPU-031

Ветка `codex/agent-3-renderer` обновлена fast-forward до
`9e839240b4d6d064d40e38e3f4f2b4143ea4ef98a4a35906d1a09746ae57330c`.
Код и тесты в `8c314064107e661a02e938bdbfcc30004b36efe8144cfe449fc3aff2f8f64773`.

Одна текстурированная сетка получает плоский свет при явном выборе
`CharacterPlan::new_lit_surface` и `frame.with_surface_light`.
Обычная сборка, форматирование клиента, Clippy и 27 целевых тестов прошли.
На RTX 5060 Ti и SwiftShader проверено по 13 кадров нового режима и
контроля без света, затем по 8 кадров GPU-029. Максимальная ошибка
контрольных RGB составила 1 и 0 соответственно. После отказа и пересоздания
вывод восстановился. Ошибок, предупреждений и потерь устройства нет.

Внешний выбор в клиенте, yaw и источник света остаются ведущему.
Игровые ресурсы, отбрасываемые тени и FPS не проверялись.
Полный набор оставлен CI. Итоговый SHA и CI записываются в черновике PR.
[Отчёт](GPU-031.md) и [квитанция](gpu031/checks.json).

## Предыдущий GPU-030 — принят через PR58 / INT029

Task: GPU-030

База `39d93af303a26a8c9f48a20d4f8ee9c64e0daa2d3e716740a13bfd93aedb0c49`, ветка `codex/agent-3-renderer`.
Рабочая копия проверена и обновлена fast-forward. Код и тесты
в `6507ab6e23018d041da1264369d8ef352ba1f8931ca8968d6b8ed354b0f0bca8`.

Готов отдельный WGSL для плоского света по деформированной поверхности.
`SurfaceLight::new` проверяет направление в мире и долю фона,
`for_yaw` возвращает четыре f32 для поворота модели. Семь целевых
тестов прошли. На CPU совпали с эталоном 594 значения RGB для 11 условий
по 6 перестановок вершин и 9 точек. Входы и ожидаемые байты записаны
в [отчёте](GPU-030.md) и [квитанции](gpu030/checks.json).

В WGSL проверены исходные объявления. Компиляция через Naga, новый
вариант в Renderer и проверка изображения на Vulkan остаются ведущему.
Передавать параметры в последние 16 байт блока отдельно от tint.
Обычная сборка и поведение без света не изменены.
Перед сдачей по одному разу прошли форматирование, строгий Clippy,
1640 тестов workspace и сборка release. 72 теста отмечены ignored.
Точный итоговый SHA и CI записываются в черновике PR.

## Предыдущий GPU-029 — принят через PR57 / INT028

Task: GPU-029

База `35b01fc8067c48cebeab9e30909fcfb71be6530a0cb1d57703aaf9733aaea77f`, ветка `codex/agent-3-renderer`.
Рабочая копия проверена и обновлена fast-forward. Код и критерии до
прогона Vulkan зафиксированы в `a68da668391e28ff2972d4087a8e91f8aa875f8b88fa2ec363cbb583aaa3cf82`.

Оба CPU-теста прошли. На RTX 5060 Ti и SwiftShader на каждом устройстве
один Renderer показал восемь кадров. Проверены три отклонённые замены,
смена текстуры и UV, два пересоздания цепочки вывода и возврат к цвету.
Прежняя картинка после каждого отказа сохранилась полностью.
В каждом запуске проверены 504 пикселя с максимальной ошибкой RGB 0.
Ошибок и предупреждений Vulkan и потерь при очистке не было.
Статические данные переданы по одному разу за установку.
После удаления ресурсы персонажа освобождены. Рабочий код не менялся.

Проверки перед сдачей прошли один раз. Форматирование, строгий Clippy,
1624 обычных теста workspace и сборка release успешны. В обычном запуске
71 тест помечен ignored, новый тест Vulkan запущен отдельно на каждом устройстве.
Итоговый SHA и CI указываются в отдельном черновике PR.
[Отчёт](GPU-029.md) и [квитанция](gpu029/checks.json).
Следующий этап определяет ведущий после приёмки. Игровые ресурсы,
производительность и отказы драйвера здесь не проверялись.

## Предыдущий GPU-028 — принят через PR55 / INT027

Task: GPU-028

База `d6500721254cfca3adac4c8ba7c976796aab1f201fcbc3f1f8f599a4fdcf3b95`, ветка `codex/agent-3-renderer`.
Чистая рабочая копия проверена и обновлена fast-forward к переданному SHA.

Подготовка сверяет принадлежность текстуры выбранной сетке и
независимый ключ изображения до выделения. Владелец хранит точные
UV и пиксели в одном буфере и выдаёт заимствованные срезы. Два уровня
имеют одинаковое число вершин, разные идентификаторы и текстуры.
Все четыре целевых теста прошли. Каждый уровень занял 56 байт
в одном буфере, все 20 подмен отклонены до резервирования. Чтение
после освобождения входов вернуло те же адреса и байты.
Проверенный исходный коммит `352cc6a445eaee1e03e2066c64a0ae68622f4e68eb0df822e849c940b1e40dfe`.
Прошли форматирование, строгий Clippy, сборка release, 1608 обычных тестов
и 941 проверка владения файлами. 69 проверок workspace отмечены `ignored`.
Итоговый SHA и результат GitHub Actions записываются в черновике PR.
[Подробности](GPU-028.md) и [квитанция](gpu028/checks.json).

## Предыдущий GPU-027 — принят через PR53 / INT026

Task: GPU-027

База `f9a845f12bb3244942137a73a7df6a4232dbf36313aeb1e55ba2b0333cfb9e58`, ветка `codex/agent-3-renderer`.
Чистая рабочая копия проверена и обновлена fast-forward к переданному SHA.

Дорожка XYZW поворачивает общего предка двух сеток. Эталон f64
сверяет вершины в середине, на дробных тиках и при возврате после
оборота. Проверяются разный порядок палитр и отрицательный масштаб
одной оси. Все три целевых теста прошли. Ошибка мировых координат
до 7,16×10⁻⁷ при допуске 3×10⁻⁵. Обе сетки сохраняются после
ошибки выборки и обновляются после удачной повторной выборки.
Проверенный исходный коммит `83976177d71706533d80a965781a5a9f1658786fbcc459bb1d2e354fd7e82dc6`.
Прошли форматирование, строгий Clippy, сборка release, 1585 обычных тестов
и 918 проверок владения файлами. 69 проверок workspace отмечены `ignored`.
Итоговый SHA и результат GitHub Actions записываются в черновике PR.
[Подробности](GPU-027.md) и [квитанция](gpu027/checks.json).

## Предыдущий GPU-026 — принят через PR50 / INT025

Task: GPU-026

База `5c53570ee7c4f66682c62aa5e06a24c3c625c00f679e6b71966a22b7d257dd93`, ветка `codex/agent-3-renderer`.
Чистая рабочая копия проверена и обновлена fast-forward к переданному SHA.

Две многоосевые позы и четыре авторские вершины проверяются на CPU.
Эталон f64 сверяет пять весов в обоих направлениях, положение двух
суставов и длину жёсткого участка. Оба целевых теста прошли. Ошибка
вершин до 9,20×10⁻⁷ при допуске 3×10⁻⁵. Обнаружены неверный порядок
осей, смешивание углов, длинная дуга и смешивание готовых вершин.
Проверенный исходный коммит `2107ee73c51ff91f23921922eabcd895103511173532bc76498ad5ce8be1a5aa`.
Прошли форматирование, строгий Clippy, сборка release, 1564 обычных теста
и 900 проверок владения файлами. 69 проверок workspace отмечены `ignored`.
Итоговый SHA и результат GitHub Actions записываются в черновике PR.
[Подробности](GPU-026.md) и [квитанция](gpu026/checks.json).

## Предыдущий GPU-025 — принят через PR48 / INT024

Task: GPU-025

База `ac86f990013703830d58724de6a8b633368d27adb3d526249bb99baeacd985f4`, ветка `codex/agent-3-renderer`.
Чистая рабочая копия проверена и обновлена fast-forward к переданному SHA.

Две авторские сетки с разным числом вершин и порядком костей
используют общую позу. В трёх фазах A → B → A сохраняет время,
ревизию, контрольные точки и топологию выбранного уровня. Просвет
опорной стопы равен нулю, вторая поднимается на 0,168 и 0,634 единицы
в двух фазах шага. Максимальная ошибка 5,35×10⁻⁷ при допуске 2×10⁻⁵.

Все три целевых CPU-теста прошли. Перепутанная палитра и устаревшие
вершины обнаружены. Vulkan и окна локально не запускались.
Проверенный исходный коммит `22986043f420764f84ec8e1f3a2a1e7dc653ea00eb12b7744a058c464bd3b803`.
Из тестов workspace прошёл 1551, 69 отмечены `ignored`.
Форматирование, строгий Clippy, сборка release и 882 проверки политики
владения прошли.
Итоговый SHA и результат GitHub Actions записываются в черновике PR.
[Подробности](GPU-025.md) и [квитанция](gpu025/checks.json).

## Предыдущий GPU-024 — принят через PR47 / INT023

Task: GPU-024

База `5c515444481ec17d6d0fc60f056bba01ba4ac80b4834835c9edc05d82767ee84`, ветка `codex/agent-3-renderer`.
Рабочая копия проверена и обновлена fast-forward к переданному SHA.
Исходник теста и критерии зафиксированы в `2fec86aefd8a54c8da4753d08d5bb7f5e2fcdc8d15a246986c7999ed8039f0ce`.

Один нативный клип приводит в движение две авторские цветные сетки
с неподвижной камерой. Проверяются фазы 0, 1, 1,5, 3 и точное замыкание.
Независимый эталон отличает пропуск одной сетки, неверный порядок
преобразований, потерю дробного времени и ошибку весов. На замыкании
сравниваются и время клипа, и исходная поза.

RTX 5060 Ti и SwiftShader дали по `1 passed`. Все 360 контрольных
пикселей на каждом устройстве совпали. Время вернулось к нулю, кадр
совпал побайтно. Ошибок, предупреждений и потерь при очистке 0 / 0 / 0.
Индексы загружены только при установке, все пять кадров завершены.

Форматирование, строгий Clippy, сборка release и 862 проверки правил
владения файлами прошли. Из тестов workspace прошли 1529, ещё 69 отмечены `ignored`.
Итоговый SHA и результат GitHub Actions записываются в черновике PR.

Детали и ограничения приведены в [GPU-024](GPU-024.md).
Команды и хэши сохранены в [checks.json](gpu024/checks.json).

## Предыдущий GPU-023 — принят через PR45 / INT022

Task: GPU-023

База `e7d1a292ea78e3b9735ccc21b301daed437e3cb9072998210b910f8c1fc9b466`, ветка `codex/agent-3-renderer`.
Рабочая копия проверена и обновлена fast-forward к переданному SHA.
Критерии теста зафиксированы в `e992873b0b0f6c938c71d40b2aeb638fcff02977397f4c09b896cf36047d6567`.
Проверенный исходный коммит `65c6eee75b0dff15abdebc8d0ff604cf44510d9c05e92397aa271ebf36782ac1`.

Одна авторская двухцветная фигура на 860×360 проверяется справа,
слева и снова справа. Вместе с камерой меняется положение фигуры.
Синий элемент движется отдельно. Эталон f64 ловит перепутанное плечо,
застывшую камеру, устаревшие координаты и неверное соотношение сторон.

RTX 5060 Ti и SwiftShader дали по `1 passed`. Все 189 контрольных
пикселей на каждом устройстве совпали. Повторный правый кадр совпал
побайтно. Ошибок, предупреждений и потерь при очистке Vulkan 0 / 0 / 0.
Индексы загружены только при установке, все три кадра завершены.

Прошли пять целевых CPU-тестов, 1514 обычных тестовых запусков, fmt,
Clippy с запретом предупреждений, release build и 846 проверок владения.

Детали и ограничения приведены в [GPU-023](GPU-023.md).
Команды и хэши сохранены в [checks.json](gpu023/checks.json).
Итоговый head и его CI записываются в описании draft PR.

## Предыдущий GPU-022 — принят через PR43 / INT021

Task: GPU-022

База `ffb8827604220590b740c8175f98535131d8c1fb100d352de5dd80798ea12c43`, ветка `codex/agent-3-renderer`.
Рабочая копия проверена и обновлена fast-forward к переданному SHA.
Исходник теста и критерии зафиксированы в `e7167da576424c47418b8dc7a18bc9c7baf2eb632ac9af23829dacc33c3266c7`.

Сценарий A → B → A использует одну установку двух синтетических
треугольников, постоянную камеру и фиксированный порядок отрисовки.
Изменение только Z меняет ближайшую поверхность на двух общих участках
в противоположных направлениях. Независимый f64 расчёт пересекает лучи
с заданными треугольниками. Контроли ловят застывшую позу и выбор только
по порядку отрисовки.

RTX 5060 Ti и SwiftShader дали по `1 passed`. Все 135 контрольных
пикселей на каждом устройстве совпали. Повторный A совпал побайтно.
Ошибок, предупреждений и потерь при очистке Vulkan 0 / 0 / 0.
Три кадра, шесть отрисовок, индексы загружены только при установке.

Прошли три целевых CPU-теста, 1485 обычных тестовых запусков, fmt,
Clippy с запретом предупреждений, release build и 824 проверки владения.

Детали и ограничения приведены в [GPU-022](GPU-022.md).
Команды и хэши сохранены в [checks.json](gpu022/checks.json).
Итоговый head и его CI записываются в описании draft PR.

## Предыдущий GPU-021 — принят через PR41 / INT020

Task: GPU-021

База `360c88ebfab067d5e6ffc2d1915a87d84e8e7fa456804ee91334c89b06318578`, ветка `codex/agent-3-renderer`.
Рабочая копия проверена и обновлена fast-forward к переданному SHA.
Исходник теста и критерии зафиксированы в `acfc7053eab8456cb05141a2f167cb73ddd5c9fef000bfa0ec9e9cb4f623daed`.

Проверяем обновление двух деформируемых мешей через обычный Renderer.
Сценарий A → B → отказ во втором меше → повтор B → восстановление A
использует одну установку CharacterPlan и неизменную камеру.
Независимые контрольные области ловят частичную публикацию первого меша.
Весь Vulkan-прогон ограничен дочерним процессом сроком 120 секунд.

RTX 5060 Ti и SwiftShader дали по `1 passed`. Номер ревизии сохранился
при отказе во втором меше, а обе пары кадров совпали побайтно внутри
каждой серии. На каждом устройстве совпали 252 контрольных пикселя.
Ошибок, предупреждений и потерь при очистке Vulkan 0 / 0 / 0.
Индексы загружены только при установке, четыре кадра завершены.

Прошли четыре целевых CPU-теста, 1463 обычных тестовых запуска, fmt,
Clippy с запретом предупреждений, release build и 806 проверок владения.

Детали и ограничения приведены в [GPU-021](GPU-021.md).
Команды и хэши сохранены в [checks.json](gpu021/checks.json).
Итоговый head и его CI записываются в описании draft PR.

## Предыдущий GPU-020 — принят через PR38 / INT019

Task: GPU-020

База `2e06bb6ab828e65064d21bbe998abce4958971be9d1ed97102078c132fe2183e`, ветка `codex/agent-3-renderer`.
Рабочая копия проверена и обновлена fast-forward к переданному SHA.
Критерии теста зафиксированы в `2e5efbce7455e1ff3812101de069367a3a0ffb39077d3d6d48cf2e158f9f08d8`.
Проверенный исходный коммит `ecf511dce4dfdd96e6123e0a82e7d4ded974b6dd837e4319d8ec61b1cace4bbc`.

Проверяем перспективную интерполяцию UV на одной синтетической сцене
MaterialScene. Использованы два ракурса и возврат в первый, прямоугольная
текстура 6×4 и семь общих опорных участков. Независимый f64 расчёт
отличает ошибки перспективной поправки, отражения V, перестановки U/V
и старой камеры. Весь Vulkan-прогон ограничен дочерним процессом
с таймаутом 120 секунд.

RTX 5060 Ti и SwiftShader дали по `1 passed`. На каждом устройстве
189 контрольных пикселей совпали с расчётом. Повторный A совпал побайтно.
Ошибок, предупреждений и потерь при очистке Vulkan 0 / 0 / 0. Геометрия
и текстура загружены по одному разу за три кадра.

Прошли четыре целевых CPU-теста, 1445 обычных тестовых запусков, fmt,
Clippy с запретом предупреждений, release build и 788 проверок владения.

Детали и ограничения приведены в [GPU-020](GPU-020.md).
Команды и хэши сохранены в [checks.json](gpu020/checks.json).
Итоговый head и его CI записываются в описании draft PR.

## Предыдущий GPU-019 — принят через PR37 / INT018

Task: GPU-019

База `951a5abe9312ff9749113a00c759bcb6753633be177b5e88395c7804abf34c4e`, ветка `codex/agent-3-renderer`.
Рабочая копия проверена и обновлена fast-forward к переданному SHA.
Критерии захвата зафиксированы в `bcdce1d855644db90ac1ede3a420153d4a4ef82fec8179aca3c4b6d3244d5273`.
Исправление повторной приёмки `385cb659906538b64cd400fa495602982d6fdbf81a41e44ca976b3f6300c87c1`.

Один установленный синтетический меш прошёл A → B → C → A на RTX 5060 Ti
и SwiftShader. Камера изменилась в B, матрица изменилась в C. Общая глубина
показала смену перекрытия с неподвижным объектом. На каждом устройстве
252 контрольных пикселя совпали с расчётом, а повторный A совпал побайтно.
Ошибки, предупреждения и потери при очистке: 0 / 0 / 0. Одна загрузка индексов
и одна загрузка сцены. Четыре загрузки позиций и четыре завершённых кадра.

Тест выполняет Vulkan-часть в дочернем процессе с ограничением 120 секунд,
включая освобождение рендерера. При таймауте родитель останавливает ребёнка
и дожидается выхода. Отдельная CPU-проверка покрывает ошибку и таймаут.
Оба графических бэкенда повторно дали по `1 passed` с теми же хэшами кадров.
Прошли пять целевых CPU-тестов, 1435 обычных тестовых запусков, fmt, Clippy
с запретом предупреждений и release build. Проверены 764 случая политики.

Детали и ограничения приведены в [GPU-019](GPU-019.md). Команды и хэши
сохранены в [checks.json](gpu019/checks.json). Итоговый head и его CI
записываются в описании draft PR. Приёмка интеграции остаётся у ведущего.

## Предыдущий GPU-018 — принят через PR35 / INT017

Task: GPU-018

База `4d926a74638d44443a3dbe289b30f03d29294bf82009470e032f5f69ba41fdb8`, ветка `codex/agent-3-renderer`.
CPU-камера принимает позиции в системе координат меша, размеры окна и одну
явную матрицу на меш. Цель находится в центре общих мировых границ.
За три прохода с постоянной дополнительной памятью функция находит границы,
подбирает расстояние с учётом глубины каждой точки и проверяет результат через
фактическую f32-матрицу `(VP * model) * local`. До первого вызова из обычного
клиента включение модуля ограничено `#[cfg(test)]`.

Критерии захвата зафиксированы в `bb272a2261ed21357f69fa6460c673c85a5da3c5d1884c409cdb85bd66f2c61f`.
Подробности проверки и ограничения приведены в [GPU-018](GPU-018.md).

Повторная приёмка [PR35](https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/35).
Проверенный исходный коммит `b59d931fb6d6de81ebbfa614a59266a0b91e179e79f5312d9263c5fe3053457f`.
На нём прошли 15 целевых CPU-проверок, форматирование, Clippy с запретом
предупреждений, 1403 запуска обычных тестов и сборка релизной версии.
Локальная политика владения файлами прошла 758 проверок.
Отдельный ignored-тест дал `1 passed` на RTX 5060 Ti и ещё `1 passed` на
SwiftShader. В обоих кадрах 160×120 ошибка RGB на 54 пикселях равна 0,
alpha равна 255. После уничтожения Renderer потерь устройства, ошибок и
предупреждений 0. Кадры записаны в собственный каталог Agent3. Windows junction,
ведущая за пределы активного корня, получила отказ до записи. Для независимого
запуска Agent1 в [отчёте](GPU-018.md) приведена команда ведущего.
Параметры, хэши и команды приведены в [checks.json](gpu018/checks.json).
После проверенного исходного коммита меняются только заметки. Точный итоговый
head и результат серверного CI записываются в описании draft PR GPU-018.
Проверка интеграции и подключение к обычному клиенту остаются у ведущего.

## Предыдущий GPU-017 — принят через PR32 / INT016

Task: GPU-017
Owner: Agent3
Status: ready for root review; new draft PR32, no self merge or Desktop promotion
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
Assigned/local base: dfa40aa8eb27681a26316360c2ed96c704ccda53635e5d6c047b9f016e7e2624

Clean exact651bc420, supplied object present, ff-only sync succeeded.
No fetch/lazy-fetch/prune/gc/reset/rebase/force/model/settings/foreign checkout changes.
EnvironmentProbe PASS own Agent3 D; PR30 verified closed/merged through INT015.
GPU016 not repeated. Root published narrow engine exception: real native scalar
Hermite module and thin lib export only; all other engine/renderer/source/cache
paths closed. Contract NATIVE_SCALAR_HERMITE_V1 read before implementation.
Source/test head: 1b9b321ce755f3ec8eac4013b105afd6d4159a146ae502b8e7d76e1d8531dd8f
Earlier implementation head: c21ccb83d5a749ac4d52c12e2a6538265e01ad8f0b15b05d3a941a80f75ac1fd
Draft: https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/32
Later delivery commits are notes only; exact final head/checks in PR32.

One private immutable Vec/no curveClone/no intervalVec; finite fields abs<=1e6,
count1..1024, full deterministic validation before reserve/copy, actual retained
capacity<=16KiB before fill. Copy typed errors. Closed range/no clamp/wrap;
exact authored knot/end/singleton bits incl-0. Written f64 dt/basis/dt*derivative/
fixedsumassociation, one checked f32cast; no sample allocation/I/O/locks/pool.
lib.rs exact one pub mod animation_curve line; all other engine/renderer/source/
cache/main/Cargo/CI paths and prior notes untouched. Independent review no blockers.

PASS:11new tests,1360ordinary workspace executions/52ignored, normal enginecheck,
fmt, Clippy workspace/all-targets/locked/-Dwarnings, releaseworkspace,533policy
cases/exact path scope/diff. FirstClippy unused caller-mutation assignment in a
test fixed by reading changed caller input; no suppression/math/tolerance change.
Source CI49009934950 SUCCESS4/4: Windows/Ubuntu/MSRV1.88/ownership; unchanged
software graphics regressions included. No local graphics invocation required.

Independent733polynomial value comparisons: fixedgate2e-6+2e-6*abs(expected),
maxabs9.713349768958324e-8 asymmetricq0.5; worstgatefraction0.015015008293732
asymmetricq0.9375. Maxima describe that sweep, not separate5e11overshoot controls.
Exactcancellation7812.4921875bitsPASS (premature f32 staging8192). Fixedh1/256
finite differences local4/globalend2 maxerror1.52587890625e-5 under1e-4/1e-3;
C1 conditional/equalderivatives and explicit kink. Gates pinned before execution.
Actual capacity1024/16384B/one reserve/1024copies; invalidlastkey across4fields
and duplicate:1023validated then reserve/copy0. Actual1025-key overreserve rejected
by unchanged16KiBcap beforecopy. Controlled reserve refusal attempt1/allocator0,
not physical OOM.4094samebodysearch queries max11, retainedpointer/length/capacity/
bits stable. Sourceinspection confirms no temporary sampling allocations;
no globalallocator/RSS measurement. Detailedcommands/results in GPU-017.md/gpu017/.

LF SHA256 kernel3393553dd77ad1723b8f6ae89acbd0e2c9fceb5f87b1008b1f10ae705d10960c;
tests9a65af481ae6ca51d1dcc12737bb91eb8281ad2aee10360e141fd2deff72bfb0.
Finalunitrawlog SHAbee85ad0dba5e837749482ae29968b5616c6e72943dd9ced36d1ed7dec5819e5.

NOT RUN: localGPU/originaldecode/Unity/FPS (not needed), physical allocatorOOM,
RSS/allocatoroverhead/globalheapinstrumentation. C011 rawmode0 is not unweighted
source proof. Unity weighted/wrap/step/quaternion/TRS/sourceadapter/evaluator/
rig/playback/original animation completion remain open; GPU005 stays open.
Next root input: explicit verified source→native time/value/derivative and
supported-semantics admission. Root B2B2C/client/cache/native-rig stays separate.

## Предыдущий GPU-016 — принят PR30 / INT015

Historical checkpoint below; active task GPU017.

# Агент №3: GPU-016

Task: GPU-016
Owner: Agent3
Status: ready for root review; new draft PR30, no self merge or Desktop promotion
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
Assigned/local base: f6d29398357fc6740da7d2fb87afcd9d959f7c8906968a43fc72b07bfdaaa7ca

Started clean exactbd6db117, supplied object present, ff-only sync succeeded.
NO fetch/lazy-fetch/prune/gc/reset/rebase/force/model/settings/othercheckout edits.
EnvironmentProbe PASS own Agent3 D. PR28 merged/INT014 verified; G015 not reused.
Read root instructions/contracts/assignment. StrategyB material successful requested
allocation bytes only; excludedRenderer/main/depth/readback/legacy/character.
Source/test head: 6a60cedc980751d24747b23562e50545c1151de678f0a9552fbb7c4d62eb1ec9
Draft: https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/30
Later delivery commit is notes/evidence only; exact final head is reported in PR30.
Retain successful requested bytes immediately after four owner allocations;
five actual free paths reset handle/size after free. Checked Copy typed summary
has geometry/images/light/staging/resident/tracked, no heap allocation/Vulkan
query/wait/lock/mutation. Excludes main/depth/readback/legacy texture/character.
No old install/draw/count/recreate/failure body, budget or shader change.

PASS: normal check, eight new CPU tests, workspace1258ordinary/50ignored, fmt,
Clippy workspace/all-targets/locked/-Dwarnings, release workspace,345policy cases,
exact assigned-path scope/diff. Independent full owner/wrapper audit noP1/P2.
HW RTX5060Ti rawdriver2605318144(621.40.0.0)/physical1.4.357 and SWllvmpipe
LLVM20.1.2/256bits/rawdriver104865800/physical1.4.318: request1.0/GRAPHICS/queue0/
B8G8R8A8_SRGB. Both new tiny testPASS/14lifecycle saved=freshquery matches,
zero captures/PNG; final errors0/warnings0/cleanup0, Khronos+syncvalidation.
HW resident unlit2256B/3allocs; Lambert2672B/4. SW1232B/3;1616B/4.
Staging0, all summaries/material uploads/residency unchanged through host refusal,
retry/draw/resize/finish/remove/material-only. LegacyNone. Driver bytes retained,
not relabeled logical payload/physical residency/VRAM/RSS/total GPU footprint.

Independent audit/backend:30summary/180usage records,14query/14lifecycle/
14oldcount matches PASS. Hardware receipt23559B SHAa8aee4e9d8dc9e07212a735c47bd7dfc8a235cb60046bc2247c83f3e458a3409;
software raw23509B inclCRLF SHA733ec9af23d3ee95ecc72a35d3b25cbc34ffc878aab3099d6fd42a1f81bb7a5d;
committed exact23507B JSONpayload SHA2b42789bf734f87e70c7d9c6042338260deedf91ece3aab91788843e6c74318e.
Each<64KiB. Runtime software head:null preserved/externalbinding.
Source CI48963013217 SUCCESS4/4; Ubuntu150596403216 actualmergecheckout
88318e5f435698b4cca687cdb6df88121d6588e46088a8de989ce4e9eb4ab9b6.
Full unchanged software imported suite18+legacy1 PASS. Local affected imported9+
legacy1 PASS, frozen G014/G015 receipts untouched. Raw logs only ownD.
Detailed exact commands/layer+shader hashes and receipts in GPU-016.md/gpu016/.

NOT RUN: real material driver OOM/allocate/bind/map failure, device-loss/unknown
idle, explicitly proven physical noncoherent execution, original appearance/
frame/payload and FPS. Character BeforeAllocation is host refusal, not material
driver rollback proof. Old ignored idle-error policy unchanged/not certified.
Next root input: optional typed readonly allocation summary; no source/cache/
client bridge needed from root to complete G016. GPU005 stays open.
No budget/allocator/device/shader/synchronization/render behavior change.

## Предыдущий GPU-015 — принят PR28 / INT014

Historical checkpoint below; active task GPU016.

# Агент №3: GPU-015

Task: GPU-015
Owner: Agent3
Status: ready for root review; new draft PR28, no self merge or Desktop promotion
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
Assigned/local base: cf3ce660121107ba3b3d8a778cb99e99d98b4cdc9e920f9ddbcf5c3b6a92b04a
Frozen production/test source: 3e7a2ae6dc3636cf126d01c8070c4bd293055184b3a114c801f5e23c083eec05
Pre-GPU independent-helper/hardware head: 28a5d5078d4dcdc845a2350e5349261518f959f77fba5071ba991685d5165c86
Draft: https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/28
Later delivery head is notes only; exact final head/checks are on PR28.

Clean4ede1d5 ff-only synced to exact supplied commit; no fetch/lazy-fetch/prune/gc/
reset/rebase/force, no model/settings/other checkout edits. PR26 verified merged,
GPU014 accepted INT013, not repeated. EnvironmentProbe PASS own Agent3 D.

New install_material_character/draw_material_with_character explicit typed profile,
one shared install/draw path. OldV1 material rejection including diagnostic retained;
draw_material stays material-only. Plan/Handle/Frame ABI/backend/shaders/frozenG014
tests/notes unchanged. Actual owner allocation getters count geometry/every image/
optional light plusRenderer; check full remaining allowance before each character/
depth/readback allocation even with nocharacter. No new resource/upload/submit path.

PASS: normalcheck22.09s,6CPU/1GPUignored,workspace1201ordinary/48ignored,fmt,
Clippy workspace/alltargets/locked-Dwarnings4.13s,releaseworkspace36.57s,
257policycases/path/diff. Initial metadata type+Clippyloop fixes beforeGPU.
Independent source reviews noP1/P2. Frozen criteria beforeGPU:8capture requests
total/both templates/no retries,<=40snapshots668B,PNG<=4096/image,bound452704B<4MiB;
RGB<=2,alpha255,clear[162,203,230,255] exact,center>=3px.

HW RTX5060Ti/driver raw2605318144(621.40.0.0)/Vulkan1.4.357 and SWllvmpipe
LLVM20.1.2/256bits/rawdriver104865800/Vulkan1.4.318 request1.0/GRAPHICS/queue0/
B8G8R8A8_SRGB. Both:8captures/24snapshots/240324B evidence
(221184RGBA+24*668+3108PNG),zeroerrors/warnings/cleanupDeviceLoss,syncON.
NativeCPU4/5vertex meshes +3worldresources for unlit-v2/Lambert:depth/interleave/
A/B/A-repeat/V1/reverse/foreign/stale/removed/invalidlast/camera/fault-notconsumed/
failedreplacement→retry/128noncapture→96repeat/finish/remove/drop PASS.
8affected imported/G014 +1legacy capture PASS; no redundant localoldcompute replay.

Independentaudit/backend:8PNGCRC/decode/SHA/4323x3pixels/1296RGB/432alpha/
288clear comparisons PASS; maxRGB HW0/SW1 (unlitA[47,27].B,188→187) underfixed2.
A-repeat fullbytes/hashes exact; center>=3px, actualpatchmin1.8959229110793578px.
4retainedsummaries/16guarddigests reconstructed; all24live snapshots checked by
producer. Old-install whole-run aggregates/world-before-after raw not exported,
not claimed as independently reconstructed. Current newset uploads/submits/
completions2→4, position216→432B/draws4→8, generation2→3,indexuploads2/48B stable.

Actual livecounts:Renderer2+material4unlit/5Lambert+character4=10/11,removed6/7,
prospectiveold+candidate14/15. Character668logical/allocated672HW/668SW.
Failedallocation4:8bufferobjects/1336logical,7backed allocations/1192HW/1184SW,
prospective8allocs/1344HW/1336SW. Same4/32MiBsteady and8/64MiBpeak caps.
Material logical unlitV240/I72/tex40B;LambertV384/I72/tex40/light288B, geometry1/
texture3/light1 uploads retained. Actualmaterial driverallocation bytes unavailable,
not relabeled payload/RSS. Driver internals/metadata excluded.

CI48928145558 source3e7a2ae SUCCESS4/4:Windows/Linux/MSRV1.88/ownership.
Ubuntu job150483687157 actualmerge16d814541fffd5036677f4e65aa51bdb4621d12a5eadcf934011849d8af5246f;
runtimehead:null preserved/externalbinding. Full softwarePNG audit PASS.
Unchanged existing CI imported suite17ignored +legacy1 PASS. Source28a hardware
crates identical3e; later notes-only head checked via PR. Six SPV/threeWGSL hashes
in hardware/software receipts match priorG014 manifest; all closed sources intact.

Exactcommands/log hashes/heads/budgets/PASS/NOTRUN in GPU-015.md,gpu015/COMMANDS.md,
checks.json,workflow-binding.json,receipts/audits/manifests. FullPNGhex/rawlogs/full
receipts only ownD; Git compactmetadata+hash/path. Physicalnoncoherent, realdriver
OOM/device-loss/unknown-idle injection NOTRUN; controlledhostfault/CPUpolicy not
driverfailureproof. Source/currentinstance/basis joins, originalframe/pose/effective
HumanClothes/material/normals/tangents/animation/FPS/clientpublication remain root
work; GPU005 stays open.

## Предыдущий GPU-014 — принят PR26 / INT013

Historical checkpoint below; active task GPU015.

# Агент №3: GPU-014

Task: GPU-014
Owner: Agent3
Status: ready for root review; new draft PR26, no self merge or Desktop promotion
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
Assigned/local base: b3adff19b86dd91468d451a2975d70b17693cc68a3af60e67eda6192923fb6df
Draft PR: https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/26
Production/tested implementation head: 491d0977008801b79f3a2aacfdfa37e2d495f38d6cd5e411fbd6478e88f5e9a9
Final test/evidence head: 64f17038fbdbfae20883784bd9bc1e8cd3faaf27ec7d0e306bc46e408314bc0f
Later delivery commit is notes/audit metadata only; exact final head is PR26 head.

Clean9a3a53ca ff-only synced to exact assigned base; NO fetch/prune/gc/reset/rebase/
force. EnvironmentProbe PASS; mutable files/build/cache/temp/output only Agent3 D.
Read current instructions/contracts. Original assets/Steam/SDK not modified.

Concrete normal-compiled CharacterPlan/Handle/borrowed Frame +install/draw/finish/
remove/stats API uses EXISTING Renderer/device/swapchain/pass, native CPU SkinOutput
positions and explicit indices/Affine/camera/opaque linear tint. GRAPHICS+present/
Vulkan1.0 selection unchanged. Full plan validation before copies/allocations, full
frame validation before acquire/writes; old-resource retention on invalid last
mesh and failed last-candidate allocation; shared poison/cleanup/lifecycle guards.
Legacy+character share the same camera/pass; MaterialScene mixing rejected.

PASS local:11new CPU/1GPUignored, workspace1144ordinary/44ignored (build4m08s);
fmt, Clippy workspace/alltargets/locked-Dwarnings, releaseworkspace2m05s,
132ownership policy cases/path checks/diff. Source64Clippy15.04s PASS. Initial
CPU fixture lacked safe overlap; corrected BEFORE GPU with unchanged criteria.
Review P1 shared-semaphore reuse after GPU error fixed before GPU and re-reviewed.
Old source/math/shader/oracles/frozen evidence unchanged; prior SPIR-V hashes match.

Hardware RTX5060Ti/driver raw2605318144(621.40.0.0)/physical Vulkan1.4.357;
software llvmpipe LLVM20.1.2/256bits/rawdriver104865800/Vulkan1.4.318. Both request
1.0/queue0/B8G8R8A8_SRGB. Each:11captures/17snapshots/9character frames/18draws,
2successful installs,7344position upload bytes; indexuploads2/24B per installed
set,4/48B across successful sets. A/B/A/B hashes repeat; last-input/failure retention,
retry/reinstall stale-handle rejection,resize/legacy overlay/remove/finish/drop PASS.
Validation0errors/0warnings/0cleanupDeviceLoss through context teardown, syncON.
Steady4buffers/1352logicalB, actual1368hardware/1352softwareB. Replacement8buffers/
8allocs/2704logicalB, actual2736/2704B. Failedcandidate peak8objects/7allocs:
2704bufferlogical vs2564allocation-backed logical, actual2596/2564B.
32MiBsteady/64MiBpeak/each8MiB/remainingallocation limits enforced before allocation;
maintenance3query unavailable under preserved1.0, explicitly null.

Independent replay per backend:11PNG/486control pixels/1458RGBcomponents +
486alpha/828clear exact components; both ordinary images51456pixels clear exact.
40guard digests/10exported resource summaries reconstructed independently; all17
snapshots checked internally. Fixed RGB<=2,alpha255,clear[162,203,230,255],4pxcenter
margin. HWmaxRGB0; SWmax1 at pose0/far-only[90,52].G,expected188→187. No gate tuning.
HWv1/v2 and SWv1/v2 each retain all11PNG/RGBA hashes. CI heap capacity may differ.
Rawcapture+snapshot charge1024456B/device; encodedPNG6921/6925B; total1031377/
1031381B <3081920 <4MiB. Hex/full receipts/raw logs only D; Git metadata+hashes.

CI48884164644 source491d097 and CI48886104439 source64f1703 SUCCESS4/4:
Windows/Linux/MSRV1.88/ownership. Second Ubuntu job150340440557 actualmerge
7321a252e4d4907c5056427f66bdfe60bd45e20fc7810c87592c6246fd0337b0;
runtimehead:null preserved/externalbinding. Full software PNG audit PASS. Existing
CI16ignored imported +legacy1 PASS; local7affected imported +legacy1 PASS. No
redundant local old compute replay or workflow edits. Final notes-head CI is tracked
on PR26; production and GPU test source remain exactly the tested heads above.

WGSL SHA01d1761d0790847d514d7252de64df0d9939b82d2fadff2ff0f3a1125de12dcd;
VS7ec723228300997fc19ed3b8fe85fb53c5d4033531a7fb7adf4609fb31019874;
FS1f2f9ebd71588d1a772ce757c130e2080f85d8fd25df5f77bb2e7d8d6b9e91ed.
Exact manifests/commands/receipts/audits: GPU-014.md and gpu014/. Pre-GPU freeze
8255efd then491d097; evidence-only follow-up64f1703 preserves all numerical inputs.

NOT RUN: physical noncoherent (coherent4 on both devices), actual driver OOM/device
loss/unknown-idle injection, original source/frame/pose/material/normal/tangent
parity, performance/FPS. CPU classification tests are not driver-fault execution.
GPU005 remains open. Next root supplies admitted original arrays, source/Mesh/
renderer/Binding/RigFrame associations, explicit model/camera/tints and generation;
renderer counts/hash/revision do not authenticate those source/instance joins.

## Предыдущий GPU-013 — принят PR25 / INT012

Ниже historical checkpoint; active task GPU014.

Task: GPU-013
Owner: Agent3
Status: CPU/hardware/software PASS; draft PR25 for leading review
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
Assigned/local base: 5d737d4d5c8b2235036d9b1ad5caf7e64eef1fa3ae89ad8a5e8d2363fd1f7a25
PR: https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/25 (new draft, Task: GPU-013)

GPU012/PR22 принят через INT011; не повторяется как новая задача. Clean branch
ef173349 обновлена fetch + merge --ff-only до назначенной exact базы 5d737d4d.
Прочитаны updated AGENTS/TASKS/assignment GPU013/GPU_SKIN_DRAW_V1 и связанные
архитектурные/native-rig/позиционные контракты. EnvironmentProbe PASS: own Agent3 D.
Работа: test-only same compute output buffer -> actual indexed graphics;
GPU012 arithmetic/codec/oracle/fixtures/gates остаются прежними. До первого GPU013
run будет отдельный freeze commit независимых CPU expected/upload/mask/model/gates.
Production/original assets/normal-tangent/animation/performance вне scope.

Pre-GPU CPU evidence: new9tests PASS/1GPUignored, fmt/Clippy workspace all-targets
locked-Dwarnings PASS24.25s; ownership policy117cases PASS. Independent Node
recomputed76212f64words exactly,41568uploadwords,2048samples/23424clearpixels,
1048576modelcorners and14wrongmodels. Frozen SHAa2872e908587df6bb4c54dcb79146f22007be08bf64e8ef0db117b89bc4a5597.
Worst predicted fraction0.17313457763825876 <=0.5; fixed gates unchanged. Raw plan
16dispatches/48indexedDraws/3407872B including repeats; all bounds beforeinstance.
Pre-GPU freeze/tested implementation: 33b7a1c3d6a80b5db20b441221e38dbe1be334dc1ee6eb5be1fb9d4e269d0d11.
Full workspace1066ordinary/41ignored PASS, release2m53s PASS. Hardware new+oldGPU012
2tests PASS14.69s walltime (notGPUbusy/loadmeasurement). RTX5060Ti/621.40.0.0/Vulkan1.4.357:
16dispatches/48indexedDraws,36864raster/574464exact/19260GPU+19260engine+19260direct
checks PASS;validation0errors/0warnings,syncON,teardownPASS. Worst3/A[48,44]/world.x
abs5.1296972129688534e-5,gatefraction0.04771066757349417. 128reconstructedguard/input
hashes,allA/Bfullrepeats/sameVkBuffer+offset64 PASS;40recordedhostfaults rejected.
Raw3,407,872B,hostinspected4,018,944B;uniqueactual1,703,936B onlyD. Compact receipt
gpu013/nvidia-receipt.json retains exactu64tokens,fullDreceipt/hash references;
actualCPUxyzwords/image/position payloads notinGit. OldGPU012traces byteequalafter
ONLYruntimehead replacement;oldcompute/oracle/fixtures/gates/SPVunchanged.
After freeze onlynotes/metadatahelpers/receipts change. SoftwareCI48789491560
SUCCESS4/4 sourcehead524ec29dd79a2857a5687f35af85713a7f8511139e2dc7de703c1d5cc61caf8b;
actualmergecheckout73544fcb207b9d557b447ca8ee260daf84c6b69c3ed237165870d81febe001b9.
llvmpipeLLVM20.1.2/Vulkan1.4.318/rawdriver104865800:allcounts/gates/guards/repeatsPASS,
validation0/warnings0/syncON;softwareworstabs3.57475456791434e-7;worstfraction
0.000334310143432108(3/A[44,41]/world.x). Rawheadnullpreservedwithworkflowbinding.
Softwarecompactreceiptgpu013/software-receipt.json; fullrawlog/binaries/comparisons
onlyD. OldGPU012/GPU011softwareentiretracesbyte-identicaltoacceptedbaselines,
GPU010batches/legacy/unlit/Lambertandfull15ignoredsuitePASS. Finalnoteshead/exactCI
recordedinPR25 afterthiscommit. PhysicalnoncoherentNOTRUN;original/performance notclaimed.

## Предыдущий GPU-012 — принят PR22 / INT011

Ниже исторический checkpoint, активная задача GPU013.

Task: GPU-012
Owner: Agent3
Status: CPU/hardware/software PASS; draft PR22 на review
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
Assigned base: b634ab4417729dc8ed8decbf9aee72819742cfd6a189a76e27febf9eb11526fb
Pre-GPU freeze: c85d7cb3e9b058ebc38f7c4d8f22d9aedaa311a869b31fe4de5f7308e7451562
Tested implementation: 937f666ebf1010180d13d67d6d56742125b0944d060c4f0d3bb061aee38fd9ea
PR: https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/22 (новый draft, Task: GPU-012)
Поздние commits — notes/receipts/helpers; exact final notes head и CI в PR22.
Verified report/CI head: cc023b137d9450dda5184da11822ef8f770d321c4bd2b8ab675c743f407dc2d2

Чистый2570e49 обновлён git fetch origin + merge --ff-only доb634ab4;
назначениеb634ab4 присутствует, branch/checkout совпали. EnvironmentProbe PASS,
TEMP/cache/outputs/Cargo только Agent3 D. Прочитаны AGENTS/TASKS/ARCHITECTURE,
GPU012 assignment/GPU_SKIN_POSITIONS_V1/NATIVE_RIG_V1, engine rig API и GPU011.
Новый private test-only LE codec, независимый scalar f64 expected/S/T и engine
CPU crosscheck созданы без изменения engine API. Root T/domain не подбираются.
Первый skinning GPU run/readback — только после отдельного freeze commit.
CPU targeted8PASS/1GPUignored, hand anchors/discrimination/domain PASS.
Clippy workspace/all-targets/locked/-Dwarnings PASS6.16s; workspace968ordinary/36ignored
иrelease3m57s PASS. 62ownership policycases PASS. NVIDIAhardware PASS20dispatches,
5403GPU T+5403engineT+5403direct2T;1801exactpadding/30upload/20capacityguardhashes.
RTX5060Ti/driver621.40.0.0/Vulkan1.4.357:validation0/warnings0/syncON throughteardown.
GPUmaxabs2.384185791015625e-7/fraction0.009580260506524843(weightminus/v14/x),
engine3.2782554626464844e-7/.014883818112296065; direct2Tmaxfraction.010824594990760774.
Input/repeat/tail/guards PASS. 32GPUCPUwords differ withinrootgates, noexactequalityclaim.
Full rawbits/comparisons толькоAgent3D; [GPU-012.md](GPU-012.md),
[receipt](gpu012/nvidia-receipt.json) содержат source/SPV/codec/oracle/fixture hashes,
байты/counters/caps/commands/limits/not-run; rawu64MAX token preservedexactly.
Fulllegacyimported14functions+frameGPU1 PASS; acceptedBRDF952compute/154992rasterwords
и784computeinputs совпалиbitwise. ПервыйCI48739755372 blockedrootassetsfrom_audit.rs43,
softwareGPU NOTRUN; ведущийисправил6e4b4d/rootCI48739951305SUCCESS. Новыйnotescommit
повторяетPRCI. ПовторныйCI48742305156 наcc023b1 SUCCESS4/4, softwarellvmpipeLLVM20.1.2/
Vulkan1.4.318/rawdriver104865800:20dispatches/5403GPU+5403engine+5403direct/1801pad PASS,
validation0/warnings0/syncON. SoftwareGPUmax3.2782554626464844e-7/frac.014883818112296065
weightminus/v6/z; directGPUengineall5403exact0 (критерий2T). [Software receipt](gpu012/software-receipt.json)
содержитworkflowbinding/rawheadnull/source/SPV/bytes/hashes. Fullactual142205B SHA4b76ecb0…f5fe
иfullcomparisons4789311B толькоD. FinalnotesheadCI в PR22. PhysicalnoncoherentNOTRUN(coherentchosen).
10fixtures/1801vertices/5403coords;327680full-capacityreadbackbytes с повторами.
Root T=2e-6+gamma64*S (u2^-24) и domain неизменны. Frozen fixture960535B/SHA
ecf5d4c689ced90608dfb621f9f44c6bdcd0973816ea8f8c79b0baa2e2539437.
Независимый Node audit восстановил16209xyz/S/Tf64words ТОЧНО из27684uploadwords.
Во время CPU-подготовки исправлены переполнение macrorecursion metadatajson
(разделениеобъекта, безcrateattribute) и Clippycollapsible_if — ДО первогоGPU.
Новый draft Task: GPU-012, PR20 не переиспользовать, не сливать самостоятельно.
Original source/bind/pose/animation, normals/tangents, draw consumption,
visual parity/performance/FPS вне приёмки.

## Предыдущий GPU-011 — принят PR20 / INT010

Ниже исторический checkpoint, активная задача GPU012.

Task: GPU-011
Owner: Agent3
Status: hardware/software/CPU PASS; draft PR20 на review
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
Base: 93bd0bd48466f07117c967902ac4d1e060051df25360f51bdc296d330e47bd44
Pre-GPU freeze head: 097009459588c07c4ac177e4f05a3858c43fc5be8246d21ca84c6ded02b40c15
Tested implementation: 4105f04bcc35b1ba80f9d11686bc8f5d0e890e6427216cad2722fbe9718b8515
PR: https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/20 (новый draft, Task: GPU-011)
Поздние commits — notes/receipts; exact final head и CI фиксируются в PR20.
Verified report/CI head: 054d785b4fe140c5c3dab5b700b4d975f8c060444f14bee1aa6af423ac6a423f

Чистая ветка188af66 обновлена fetch+ff-only до93bd0bd с INT009/GPU011.
Прочитаны актуальные AGENTS/TASKS/MATERIAL_CONTRACT, assignment и BRDF_RASTER_V1,
GPU009 source manifest и принятый GPU010. EnvironmentProbe PASS: только Agent3 D.
Разделены общий WGSL kernel, offscreen RGBA32F harness и независимый pixel oracle.
Существующие production paths/DTO/Cargo/CI/root oracle не меняются.

PASS: release workspace/Naga/SPIR-V (tools/dev.ps1 -Agent3, 2m26s), Clippy workspace/
all-targets/locked/-Dwarnings (33.55s). Criterion/fixtures/oracle закреплены отдельным
commit ДО GPU: RGB5e-4+2e-3|expected|, P/N/V1e-3+1e-4|expected|; alpha/clear exact.
6fixtures48x40,923interior/8764clear; bytes737280, с повторами1474560 доallocations.
CPU84models/930384terms: maxfraction0.41122164221505547; matrices/light f32 bits pinned.
Первоначальный CPU diagnostic gate2e-4 не прошёл model; исправлен ДО GPU.
Workspace900ordinary invocations/31ignored PASS,7newCPUfunctions×2 included.
NVIDIA RTX5060Ti/driver621.40.0.0/Vulkan1.4.357:11076numeric+143916exact checks
PASS,923samples/8764clear,12renders/guards/repeat/input PASS; validation0/warnings0/syncON.
Maxabs0.00011484696265851024/fraction0.10781095315823833 worldP.x,[16,23],
specular0-oblique-smooth(tie rough). Maxrelative0.0359775 nearzero worldP.y.
Fulltrace3MB только Agent3outputs; metadata/source/fixture/SPV hashes и commands:
[GPU-011.md](GPU-011.md),[receipt](gpu011/nvidia-receipt.json). Node+independent review PASS.
Importedignored13functions иframeGPU1 PASS; acceptedcompute952bits/784inputs unchanged.
Ownership52policycases PASS. FirstCI48715323624 blockedrootengine/rig/skin.rs103
Clippy1.100; первыеsoftwareGPUsteps NOT RUN. Ведущийисправилb325375.
Повторный CI48718256119 на054d785 SUCCESS4/4: softwarellvmpipeLLVM20.1.2,
Vulkan1.4.318/driverraw104865800/subpixel8,11076numeric+143916exact PASS,
12renders/repeat/guards/input/validation0/warnings0/syncON. Softwaremaxabs
0.000011148996808429956/fraction0.003819356504607202 obliqueRGB.x,[27,20].
Rawactualtrace3082100B только D; [software receipt](gpu011/software-receipt.json)
содержитCIhead/job/source/SPVhashes/independentaudit. FinalnotesheadCI в PR20.
Rust/WGSL/fixtures/criterion после4105f04 не менялись. PR18 не переиспользован.
Original runtime/golden/performance/Standard/terrain parity и GPU005 не закрыты.

## Предыдущий GPU-010 — принят через PR18 / INT009

Ниже сохранён исторический checkpoint; его PR уже принят. Актуальная задача — GPU011.

Task: GPU-010
Owner: Agent3
Status: PR/review — hardware/software Vulkan calibration и локальные checks завершены
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
Base: 40b5cb19de211301a79f7325bec31db36adb0a9fde892fa2242638f22c3df553
Head (tested implementation): 5db6f100aa830c589b2f40ef77b04991406d1fd9c0c210e58a8e8830e6f12485
Pre-GPU criterion: 84054c401c727639de633d894e033065323716c9d3016a78453a3084b9b0d686
Report/CI head: 6ed148793cdaf9919e1923972253cdd818c800bda1da38f6159f394876e9baff
PR: https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/18 (draft, Task: GPU-010)
Поздние commits — только receipts/notes; final exact head/CI фиксируется в PR18.

## Результат — 11 декабря 2026

Чистая a5bfec4 обновлена fetch+ff-only до40b5cb1 с INT008/BRDF-PROBE001.
Обновлённые инструкции/контракты прочитаны, EnvironmentProbe PASS Agent3D.
Root codec/oracle неизменны. Только test-only compute/harness и тонкая
build registration с прежними3shaderpaths; production renderer не вызываетprobe.
[GPU-010.md](GPU-010.md), [GPU-010.json](GPU-010.json),
[gpu010/nvidia-receipt.json](gpu010/nvidia-receipt.json) содержат source/fixture/
SPV hashes, all952errors и784quantizedinputwords; independentpreflightсохранён.

OwnGPU NVIDIA RTX5060Ti, driver621.40.0.0/raw2605318144, Vulkan1.4.357,
Khronos1.4.370: validation0errors/0warnings, syncvalidationON, teardownchecked.
Batches1/28/64=34/952/2176terms:wrongmath0; tail20160/11520/0 untouched,
prefix/suffix64,inputunchanged. Repeat28bitidentical,faultinjectionsPASS.
Criterion frozen BEFOREGPU: abs_error<=2e-5+3e-4*abs(independent_f64), notGPU009tol.
Maxactualabs0.000256460931723268 grazing-both/visibility; worstcriterionfraction
0.01088456362891202 near-opposite-safe-half-clamp/lh (tiehalf_direction.z).
Independentreview reproduced952errors/784words/8hashes; allNVIDIAvaluesinside6model
samples (not universaldriver/FMAproof). Expectedparser44values differ<=1f64ULP,
max2.842170943040401e-14, no criterion/outcome/expectedchanges.

PASS: Naga/SPIRV/releaseworkspace, fmt, Clippyalltargets-Dwarnings,
probeCPU13functions×2entrypoints(26invocations), importedignored12functions
(11GPU+oldCPUgeometrydiagnostic), separateframeGPU1; ownership46policycases.
Fullordinary workspace PASS845invocations/26ignored. SoftwareVulkanCI48692536164
head6ed1487 SUCCESS4/4, llvmpipeLLVM20.1.2/Vulkan1.4.318/driverraw104865800,
952terms/wrongmath0/validation0/syncON/guardsPASS, maxabs0.000256460931723268,
maxcriterionfraction0.010878877719377414. Fullsoftware-receipt.json сохранён.
46policy/15pathguard PASS. CI48693474845 на head3bc7827 — SUCCESS4/4;
последующий notes-only head и его final CI фиксируются в PR18.
Software review: все952errors/784words пересчитаны точно. Между backends
отличаются85activewords, maxabs2.384185791015625e-7 front-dielectric/specular_term.
10softwarevalues выходят за6sampled model envelopes, maxexcess1.4901161193847656e-8
front-smoothness0/specular_term (1f32ULP). Это не failure frozen criterion:
fractionтам6.845584812124581e-5. Samples не являются формальными hardware bounds.
Geometrydiagnostic timings not used forperformanceclaims. No benchmarksclaimed.

ПервыйGPUattemptFAILbeforedispatch:2missingOverwolfimplicitJSONloadererrors.
ПроцессныеVK_IMPLICIT_LAYER_PATH=ownemptyDdir иVK_LOADER_LAYERS_DISABLE=~implicit~
изолировалиautomaticoverlays, explicitKhronosvalidationсохранена. Envrestored,
registry/systemfiles не менялись. Initialfailurelogged, notpresentedasPASS.
Reviewfixes: detachedpNext; idleunknownerrorabortbeforefrees, devicelossstickyFAIL.
Clippychunks_exact→as_chunks fixedwithoutwaivers. Collector0xprefixnormalization
не меняла биты. GPUarithmetic/expected/criterion послеreadbackнеподгонялись.

NOTRUN: originalUnity/runtime/golden, half/f16, shaderperformance, production
material/terrain/SH/shadow/probes; noncoherenthardwarebranch на выбранной
coherent memory notexecuted. Codehandleswholeallocationflush/invalidate; reviewPASS.
Нужны последующий root GPU005/sourcevariant/defaults/sampling/color/runtime
lighting/golden contracts. НовыйdraftTask:GPU-010, неPR16, самостоятельнонесливать.
