# Параллельная разработка

Обновлено 18 декабря 2026. Единственный редактор этого распределения — агент №1.
Цель — полный личный некоммерческий Rust/Vulkan-порт по ROADMAP; этот список
задаёт ближайшие зависимости и не исключает остальные обязательные системы.

## 18 декабря · подбор предметов

№1 подключил [подбор с карты и возврат на землю](reports/2026-12-18-world-pickup.md) в `pickup-b80bbd5`. Общие правила действуют для 19 определений, проверен отдельный двадцатый вариант. Дальше по дорожной карте идут взаимодействия с предметами. Конкретный порядок внутри этапа пока не закреплён. Графический этап отложен.

## 17 декабря · предметы в руках

№1 завершил [общую отрисовку названий и временные сообщения](SDK_AUDIT.md#названия-предметов-и-время-сообщений--17-декабря). Выпуск `tooltip-6aa0a26` сохранён. 18 декабря владелец возобновил работу над подбором.

№1 обновил запуск на `hands-88cc542`. Проверены занятые руки, автоматический выбор оружия из Nearby, подсказки и смена направления бега. При расширении любой группы систем применять [единое правило и проверку новым вариантом](ARCHITECTURE.md#общие-расширяемые-системы). Подбор с карты должен передавать существующий экземпляр через те же правила размещения и выбора.

№1 проверил [текстуры с разметкой UV и покачивание рук](reports/2026-12-17-equipment-uv.md). Исходные данные и прежний выпуск сохранены. Дальнейшая сверка пружин камеры записана в реестр долга.

№1 выпустил [fa686ff](reports/2026-12-17-equipment.md). Проверены нижняя панель, оружейные места и переключение предметов. В локальном комплекте использованы данные CONTENT-048 из переданного владельцем архива. CONTENT-046 и CONTENT-047 сохранены отдельно. Следующая задача №1 — общий подбор с карты. Сохранить идентичность экземпляра при переходе в Nearby, подборе, отказе и выбросе. Состояние при выдаче равно 100%, для генерации в мире оно задаётся отдельно. Выбор набора навыков остаётся в кастомизации. Назначения в других деревьях и черновой статус PR №1 сохранены.

## 17 декабря · управление принято

№1 завершил [центрирование подсказок](reports/2026-12-17-prompt-center.md). Начат этап функционального инвентаря. №2 передал на проверку [CONTENT-045](assignments/CONTENT-045.md) от базы 175ae054406a88f0e6c6fbb6c3f36d3bda53c049ef2d45ad34c75db020c51aaf. [Проверка PR](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/49818893621) 4/4. [Push](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/49818875700) отмечен cancelled после следующей публикации, все три платформы success. Результаты №2 в [черновике №90](https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/90) не вошли в выпуски с подсказками и инвентарём. №3 без задания. Оба прежних ID закрыты, PR №1 остаётся черновиком.

[Первая версия](reports/2026-12-17-inventory-chat.md) добавила Tab, Enter, выдачу по ID и анимацию панели. В [7df9d1a](reports/2026-12-17-inventory-outfit.md) подключены 3D-осмотр, перенос одежды на персонажа, отображение в мире и иконки из моделей. В [6f0335d](reports/2026-12-17-inventory-items.md) проверены шрифт, карточка, привязки 3–9 и 0, Ctrl + ЛКМ и предупреждение о нехватке места. В [005306d](reports/2026-12-17-inventory-nearby.md) добавлены вертикальная прокрутка, исправление иконок и автоматическое закрытие карточки после назначения клавиши. Команда `/i <ID> [количество]` отправляет остаток выдачи в Nearby. В [1a79375](reports/2026-12-17-inventory-16k.md) общий лимит увеличен до 16 384 вещей. В [1d50d2c](reports/2026-12-17-inventory-feedback.md) убрана зелёная заливка при переносе и обновлено поле чата. В [87494ec](reports/2026-12-17-inventory-drag.md) введено общее отображение исходного положения и полупрозрачных значков при переносе. Жесты остаются на колесе C. Следующим шагом после проверки инвентаря владелец назначил удержание предмета и размещение в слотах 1 и 2. После слотов идёт подбор предметов в мире, затем остальные взаимодействия. Выбор набора навыков отложен до кастомизации. Работы №2 и №3 с выпуском не смешивать.

## После INT044 · пауза для передачи

[Передача новому №1](reports/2026-12-17-lead-handoff-after-ladders.md) и [приёмка веток](reports/2026-12-16-integration-44.json). Новые назначения не выдавались. Поле `active_tasks` в tools/agent-scopes.json ещё описывает последние разрешённые наборы файлов для проверки принятых PR. Это не очередь незаконченных работ. Перед выдачей следующего задания новый №1 меняет список, закрывает старые пути и проверяет отказ повторного использования ID.

| Агент | Последняя работа | Состояние |
|---|---|---|
| №1 | [Лестницы Tutorial](STAIRS_AND_LADDERS.md) и INT044 | Клиент 9702059 с обводкой Ultra установлен отдельным выпуском. Предыдущий запуск сохранён. Разработка в этом чате завершена. |
| №2 | [CONTENT-044](agents/agent-2/CONTENT-044.md) | №88 влит. 12 базовых клипов и каталог остаются локально. Ждёт в существующем чате. |
| №3 | [GPU-045](agents/agent-3/GPU-045.md) | №89 влит. 44 сценария и границы доступного эффекта. Ждёт в существующем чате. |

Только новый №1 после принятия управления продолжает по [порядку владельца](BACKLOG.md). Сначала функциональный инвентарь с реальными операциями и отказом без потерь. Затем удержание предметов и взаимодействия. Графический этап отложен. Право ведущего вливать проверенные PR исполнителей без повторного согласования действует в `codex/native-foundation`. PR №1 в main остаётся черновиком.

Владелец отдельно попросил №2 подготовить 717 записей предметов, животных и окружения после согласования с №1. На этапе передачи №2 ограничился счётом метаданных. Новое задание, пути и SHA не выданы. Новому №1 согласовать объём с тем же №2 до начала подготовки. Это отдельная работа с контентом, порядок игровых механик не меняется.

## История назначения перед INT044

Ведущий проверяет лестницы. После лестниц по [порядку владельца](BACKLOG.md) идёт функциональный инвентарь, затем удержание предметов и взаимодействия. Освещение и настройки графики сохраняем.

| Исполнитель | Назначение | Результат для приёмки |
| --- | --- | --- |
| №1 | Лестницы Tutorial | Проверить подъём, паузу, спуск, стык и выход в обеих перспективах. Добавить выделение при наведении и вход по клавише. |
| №2 | [CONTENT-044](assignments/CONTENT-044.md) | Продолжить подготовку оставшихся базовых анимаций по поручению владельца. Ресурсы остаются локальными. |
| №3 | [GPU-045](assignments/GPU-045.md) | Зафиксировать условия подсветки и действия с лестницей по проверенному SDK. |

№2 и №3 работают по сообщению ведущего с полным проверенным SHA. Владелец поручил №1 после приёмки вливать проверенные работы агентов в codex/native-foundation без повторного запроса. Для main это поручение не действует.

## История после INT043

[Приёмка №86 и №87](reports/2026-12-16-integration-43.json) завершена. [Шаги в Tutorial](reports/2026-12-16-ground-sync.json), [начало звука](agents/agent-2/CONTENT-043.md) и [фаза позы](agents/agent-3/GPU-044.md) проверены отдельно. Таймер оставлен прежним.

## История после INT042

[Приёмка INT042](reports/2026-12-16-integration-42.json) закрыла №84 и №85. [Смена темпа и приземление](reports/2026-12-16-ground-stride.json) проверены на ровном полу. №2 принял прежнюю роль в новом чате. [Время действия](agents/agent-2/CONTENT-042.md) проверено на модели. [Автоматическая смена вида](agents/agent-3/GPU-043.md) относится к `47f3ed4`. Проверка текущего клиента сохраняет вид у стены и меняет его по H.

## История после INT041

[Приёмка INT041](reports/2026-12-16-integration-41.json) закрыла №82 и №83. Выпущены [руки](reports/2026-12-16-first-person-arms.md) и [действия вне меню](reports/2026-12-16-pose-actions.md). Выпуск [menu-50368ad](reports/2026-12-16-face-ring-blur.md) сохраняет семь жестов по C и масштаб 1,000. Лёжа доступны только лица. Устранена сетка в размытии фона, стоимость учтена в UI-02. Изменение масштаба остаётся в плане меню Esc. [Выпуск motion-19d9fbc](reports/2026-12-16-air-lean.md) добавляет инерцию прыжка, наклон по удержанию и крен камеры первого лица. [Выпуск camera-43e748e](reports/2026-12-16-vertical-look.md) добавляет вертикальное следование головы и корпуса. При препятствии камера остаётся в выбранном виде. С рабочего стола запускается тот же клиент с профилем `skin-43e748e` без одежды.

## История после INT040

[Меню с масштабом 1,000](reports/2026-12-16-gesture-menu.md) опубликовано локально. В [INT040](reports/2026-12-16-integration-40.json) приняты №80 и №81. Сверка геометрии, весов и поз в [CONTENT-041](agents/agent-2/CONTENT-041.md), камеры в [GPU-042](agents/agent-3/GPU-042.md). Обе задачи от базы `2bc8548` завершены.

## История после INT039

В [INT039](reports/2026-12-16-integration-39.json) приняты №79 и №78. Сохраняем единый этап меню C. Прежние назначения закрыты. Следующую пару начинать после прямого сообщения с проверенным SHA. Обязательны AGENTS и TECHNICAL_DEBT.

| Исполнитель | Назначение | Результат |
| --- | --- | --- |
| №1 | Управление и интеграция меню | Удержание C, выбор, отмена, восстановление захвата, состояния кнопок, подмена лица, управление позами, размытие, проверка масштабов 1 и 1,5. |
| №2 | [CONTENT-040](assignments/CONTENT-040.md) | Длительные состояния Surrender, Rest, T-Pose, условия и источники. |
| №3 | [GPU-041](assignments/GPU-041.md) | Ресурсы тёмной темы, подписи и контроль разметки локального атласа. |

Далее по порядку из BACKLOG наклон вслед за камерой, после него руки на лестнице.

## История после INT038

В [INT038](reports/2026-12-16-integration-38.json) приняты CONTENT-038 (№77) и GPU-039 (№76). Владелец просит вести одну задачу до приёмки. Новые снимки фиксировать в очереди, переключаться по явному поручению. Следующий общий результат — меню по удержанию C и выбору курсором. Ведущий сообщает проверенный SHA в двух существующих чатах. Действуют AGENTS и [реестр](TECHNICAL_DEBT.md).

| Исполнитель | Назначение | Результат |
| --- | --- | --- |
| №1 | Управление и интеграция меню | Удержание C, щелчок, отмена, восстановление захвата мыши, вывод Vulkan, привязка действий по ID. Проверить старый и новый комплекты. |
| №2 | [CONTENT-039](assignments/CONTENT-039.md) | Происхождение, ветви скелета и проверка двух дополнительных разовых клипов. |
| №3 | [GPU-040](assignments/GPU-040.md) | Общая геометрия рисования и попадания физического курсора, тесты. |

[Порядок владельца](BACKLOG.md) после меню — наклон верхней части тела за камерой, затем руки при подъёме от первого лица. Не терять ранние задачи боковых наклонов, штанов и интерактивной лестницы. Не считать проверку геометрии и клипов готовым интерфейсом.

## История после INT037

Работа возобновлена владельцем. [Приёмка](reports/2026-12-16-integration-37.json) на `529ca8ae` завершена. Закрыты CONTENT-037 (№74, `ce366732`) и GPU-038 (№75, `1c5b8932`). Повторно не выдавать. После приёмки №1 исправил камеру и подключил циклы. №2 и №3 приступили к заданиям от проверенного `be994eb`.

| Исполнитель | Назначение | Условие сдачи |
| --- | --- | --- |
| №1 | [Аудит и исправления](TECHNICAL_DEBT.md) | Готовы общий снимок, камера, лестница и [настройка клипов](reports/2026-12-16-animation-set.md). Далее сверить обе поставки, правила жестов и поворот корпуса за камерой. Проверенный запуск сохранить. |
| №2 | [CONTENT-038](assignments/CONTENT-038.md) | Совместимость жестов с лестницей и направление взгляда, сверка по источникам. |
| №3 | [GPU-039](assignments/GPU-039.md) | Разделить вклад цвета и освещения в полосы на одежде на синтетической геометрии. |

Следующую пару запускать только после сообщения ведущего с полным проверенным SHA. Оба задания независимы. В Git только собственные отчёты. Правила из AGENTS и [реестра](TECHNICAL_DEBT.md) действуют для обоих.

Ниже приведена история. Прежние назначения, примеры сборок и базы не заменяют эту очередь.

## История после INT035

[INT035](reports/2026-12-16-integration-35.json) принят на `258aaa5e`. CONTENT-035 и GPU-036 закрыты. Ведущий сообщает точный SHA после CI.

| Исполнитель | Назначение | Результат |
| --- | --- | --- |
| №2 | [CONTENT-036](assignments/CONTENT-036.md) | Независимые контрольные числа для положения головы и корпуса при семи движениях |
| №3 | [GPU-037](assignments/GPU-037.md) | Расчёт позы плеч при активном жесте и повороте головы |
| №1 | Шаги и направление взгляда | Измерить фазы запросов шагов в клиенте и подготовить применение поворотов к текущей позе |

## История после INT034

[INT034](reports/2026-12-16-integration-34.json) принят на `f680d9aa`. CONTENT-034 и GPU-035 закрыты. Ведущий сообщает точный SHA после CI.

| Исполнитель | Назначение | Результат |
| --- | --- | --- |
| №2 | [CONTENT-035](assignments/CONTENT-035.md) | Сопоставление времени шага и частоты движений в исходниках и клиенте |
| №3 | [GPU-036](assignments/GPU-036.md) | Поворот верхней части тела и положение головы относительно текущей позы |
| №1 | Фаза движения и опора | Сопоставить последовательность запросов звука с фазой ног в клиенте и проверить ограничения смены жеста |

## История после INT033

[INT033](reports/2026-12-16-integration-33.json) принят на `c7ad7ed0`. CONTENT-033 и GPU-034 закрыты. Ведущий сообщает точный SHA после CI.

| Исполнитель | Назначение | Результат |
| --- | --- | --- |
| №2 | [CONTENT-034](assignments/CONTENT-034.md) | Контрольное движение правой руки и сверка прерывания приветствия |
| №3 | [GPU-035](assignments/GPU-035.md) | Время однократного жеста поверх непрерывного базового движения |
| №1 | Слой жеста в клиенте | Объединить выбранные ветви с текущей позой до деформации, проверить ноги и фазу шага |

## История после INT032

[INT032](reports/2026-12-16-integration-32.json) принят на `083f7a7b`. CONTENT-032 и GPU-033 закрыты. Ведущий сообщает точный SHA после CI.

| Исполнитель | Назначение | Результат |
| --- | --- | --- |
| №2 | [CONTENT-033](assignments/CONTENT-033.md) | Проверенный локальный клип приветствия и привязки для модели пользователя |
| №3 | [GPU-034](assignments/GPU-034.md) | Независимый выбор ветвей скелета для жестов |
| №1 | Опора и слои движения | Проверить высоту в клиенте и согласовать проигрывание жеста без изменения ходьбы |

## История после INT031

[INT031](reports/2026-12-16-integration-31.json) принят на `f250491c`. CONTENT-031 и GPU-032 закрыты. На `455fc158` доступны семь движений и управление камерой за плечом. Ведущий сообщает точный SHA после CI.

| Исполнитель | Назначение | Результат |
| --- | --- | --- |
| №2 | [CONTENT-032](assignments/CONTENT-032.md) | Явный слой лица поверх кожи до одежды, проверка ориентации |
| №3 | [GPU-033](assignments/GPU-033.md) | Устойчивость камеры при движении рядом с препятствиями и смене плеча |
| №1 | Опора и слои движения | Сверить высоту стоп в приседе и фазу шага, подготовить независимую проверку жеста при ходьбе |

## История после INT030

[INT030](reports/2026-12-15-integration-30.json) принят на `4075e84d`. CONTENT-030 и GPU-031 закрыты. Свет подключён к предпросмотру на `381b489e`.

| Исполнитель | Назначение | Результат |
| --- | --- | --- |
| №2 | [CONTENT-031](assignments/CONTENT-031.md) | Общая текстура двух сеток по явному указанию автора |
| №3 | [GPU-032](assignments/GPU-032.md) | Выбор семи движений с учётом приседа и ползания, плавные переходы |
| №1 | Проверка комплекта и клиент | Выявлять недостающие данные перед запуском. Проверить обе сетки и подключить смену стоек на совместимых данных |

Ведущий сообщит точный SHA после CI. Далее нужны слои движения. Камера третьего лица следует за персонажем и анимациями.

## История после INT029

[INT029](reports/2026-12-15-integration-29.json) принят на `092ae820`. Работа CONTENT-029 и GPU-030 завершена. Сборка шейдера подключена на `064ec12a`.

| Исполнитель | Назначение | Результат |
| --- | --- | --- |
| №2 | [CONTENT-030](assignments/CONTENT-030.md) | Собрать из слоёв файл поверхности, пригодный для запуска клиента |
| №3 | [GPU-031](assignments/GPU-031.md) | Подключить освещение к существующему Vulkan-рендереру и проверить цвета на устройствах |
| №1 | Движение и клиент | Отделить бег от ходьбы с сохранением ритма. Проверить опору стоп. После приёмки подключить слои и свет к предпросмотру |

Начало заданий по сообщению ведущего с полным SHA после CI. Камера третьего лица следует за персонажем и движениями.

## История после INT028

[INT028](reports/2026-12-15-integration-28.json) принят на `1b1ffe48`. CONTENT-028 и GPU-029 закрыты.

| Исполнитель | Назначение | Результат |
| --- | --- | --- |
| №2 | [CONTENT-029](assignments/CONTENT-029.md) | Собрать поверхность из основы и слоёв одежды в памяти |
| №3 | [GPU-030](assignments/GPU-030.md) | Подготовить направленное освещение движущейся модели |
| №1 | Клиент | Отделить отрисовку персонажа от обязательного сохранения кадра, затем подключить слои и свет |

Назначения начинаются по сообщению ведущего с полным проверенным SHA. Дальше проверка игровой модели и анимаций, затем CAMERA-001. Материалы берега и воды остаются на этапе мира.

## История после INT027

[INT027](reports/2026-12-15-integration-27.json) принят на `73138bc5`. CONTENT-027 и GPU-028 закрыты.

| Исполнитель | Назначение | Результат |
| --- | --- | --- |
| №2 | [CONTENT-028](assignments/CONTENT-028.md) | Сохранить проверенные текстуры и ключи из памяти без потери привязки к UV |
| №3 | [GPU-029](assignments/GPU-029.md) | Проверить смену текстуры и сохранение действующей модели при отказе замены |
| №1 | Клиент | Свести выбор сетки, координат, текстуры и анимаций в одно проверяемое описание для запуска предпросмотра |

Оба задания начинаются после подтверждения полного SHA ведущим. Во время разработки проверяем затронутую систему и связи. Третье лицо следует за работой над персонажем и анимациями.

## История после INT026

[INT026](reports/2026-12-14-integration-26.json) принят на `9201278f`. CONTENT-026 и GPU-027 закрыты.

| Исполнитель | Назначение | Результат |
| --- | --- | --- |
| №2 | [CONTENT-027](assignments/CONTENT-027.md) | Проверить и прочитать цветовые текстуры обеих сеток из памяти |
| №3 | [GPU-028](assignments/GPU-028.md) | Подготовить координаты UV и изображение выбранной сетки для установки |
| №1 | Клиент | Связать файлы текстур и UV с выбранной анимированной моделью и подготовить подключение в Vulkan |

Оба задания начинаются после подтверждения полного SHA ведущим. Во время разработки проверяем затронутую систему и связи. Третье лицо следует за работой над персонажем и анимациями.

## История после INT025

[INT025](reports/2026-12-14-integration-25.json) принят на `b1e8ef52`. CONTENT-025 и GPU-026 закрыты.

| Исполнитель | Назначение | Результат |
| --- | --- | --- |
| №2 | [CONTENT-026](assignments/CONTENT-026.md) | Подготовить ключи XYZ для смещения и относительного масштаба |
| №3 | [GPU-027](assignments/GPU-027.md) | Сверить деформацию двух сеток при вращении XYZW с независимым расчётом |
| №1 | Проигрыватель | Проверить приём дорожек со смещением XYZ и безопасно применять масштаб к исходным осям |

Оба задания начинаются после подтверждения полного SHA ведущим. Во время разработки проверяем затронутую систему и связи. Третье лицо следует за работой над персонажем и анимациями.

## История после INT024

[INT024](reports/2026-12-14-integration-24.json) принят на `09ad2216`. CONTENT-024 и GPU-025 закрыты.

| Исполнитель | Назначение | Результат |
| --- | --- | --- |
| №2 | [CONTENT-025](assignments/CONTENT-025.md) | Связать группы дорожек с точными идентификаторами узлов и исходными локальными преобразованиями |
| №3 | [GPU-026](assignments/GPU-026.md) | Сверить смешивание двух многоосевых поз и положение вершин независимым расчётом без окон |
| №1 | Проигрыватель | Добавить нативную дорожку XYZW, проверить вырожденный поворот, возврат цикла и сохранение позы |

Оба задания начинаются после подтверждения полного SHA ведущим. Во время разработки проверяем затронутую систему и связи. Третье лицо следует за работой над персонажем и анимациями.

## История после INT023

[INT023](reports/2026-12-14-integration-23.json) принят на `cf05b8fe`. CONTENT-023 и GPU-024 закрыты. Ведущий проверил переход между двумя нативными клипами на `fdaed283`. Тестовый манекен существует только в tools/qa. На рабочем столе сборка не менялась.

| Исполнитель | Назначение | Результат |
| --- | --- | --- |
| №2 | [CONTENT-024](assignments/CONTENT-024.md) | Проверять ключи поворота костей, сохранять согласованные знаки поворотов и производных |
| №3 | [GPU-025](assignments/GPU-025.md) | Проверить без окон положение ног и общую позу при смене детализации сетки |
| №1 | Анимации | Поддержать нативные дорожки вращения в формате XYZW и связать их с точными идентификаторами узлов |

Новые назначения начинаются по сообщению ведущего с полным SHA. Только связанные проверки во время разработки. После персонажа и анимаций сразу переходим к [третьему лицу](BACKLOG.md#camera-001-третье-лицо-и-выбор-плеча--11-декабря-2026).

## История после INT022

[INT022](reports/2026-12-13-integration-22.json) принят на `ef537eeb`. CONTENT-022 и GPU-023 закрыты. Новые задания выполняются параллельно после сообщения ведущего с полным проверенным SHA.

| Исполнитель | Назначение | Результат |
| --- | --- | --- |
| №2 | [CONTENT-023](assignments/CONTENT-023.md) | Связать дорожки анимации с узлами скелета по точным идентификаторам и родству |
| №3 | [GPU-024](assignments/GPU-024.md) | Проверить согласованное движение двух сеток в одном цикле при неподвижной камере |
| №1 | Персонаж и анимации | Сверить исходную позу и преобразования костей, затем проверить стойку и ходьбу в клиенте |

Сразу после персонажа и анимаций ведущий переходит к [третьему лицу и смене плеча](BACKLOG.md#camera-001-третье-лицо-и-выбор-плеча--11-декабря-2026). Пока камера и обычный запуск остаются прежними. Во время разработки каждый запускает только связанные с изменением тесты. Границы работ заданы в [политике](../tools/agent-scopes.json).

## История после INT021

[INT021](reports/2026-12-13-integration-21.json) принят на `3aa4835d`. PR42 проверяет порядок вершин перед записью текстурных координат. PR43 подтвердил, что в перекрытии двух движущихся сеток видна ближняя поверхность. CONTENT-021 и GPU-022 закрыты. Рабочий запуск с рабочего стола остался прежним.

| Исполнитель | Назначение | Результат |
| --- | --- | --- |
| №2 | [CONTENT-022](assignments/CONTENT-022.md) | Связать каждую сетку и её UV с проверенным изображением в памяти |
| №3 | [GPU-023](assignments/GPU-023.md) | Проверить видимость и смену стороны наблюдения на подвижной геометрии при 860×360 |
| №1 | Персонаж и анимация | Проверить соответствие дорожек костям и исходную позу модели до проверки стойки и ходьбы |

Агенты №2 и №3 начали работу от проверенной базы `e7d1a292`. GPU-023 остаётся отдельной проверкой отрисовки. Игровая камера [CAMERA-001](BACKLOG.md#camera-001-третье-лицо-и-выбор-плеча--11-декабря-2026) остаётся в очереди до видимой модели и базовых поз. Общие файлы и рабочий Renderer остаются у ведущего. Строки подключения новых модулей проверяются отдельно. Ограничения на пути заданы в [политике](../tools/agent-scopes.json).

## История после INT020

Ведущий принял [INT020](reports/2026-12-13-integration-20.json) на `82eecfeb`. Проверены общая сборка и совместимость с [движением одного узла](reports/2026-12-13-world-pose.json) на `7acd68db`. Пользовательская сборка и способ запуска не менялись.

| Закрыто | Подтверждено | Что осталось проверить |
| --- | --- | --- |
| [№2 · CONTENT-020](assignments/CONTENT-020.md) · PR40 | Запись и чтение [отдельного потока UV0](contracts/UV_PAIR_STREAM_V1.md) | Связь с порядком вершин у производителя и вывод материала |
| [№3 · GPU-021](assignments/GPU-021.md) · PR41 | На двух тестовых мешах можно повторно показать последнюю целую позу после отказа CPU | Восстановление после сбоя отправки команд на GPU в эту проверку не входит |

[Обновление двух суставов](reports/2026-12-13-joint-pair.json) проверено на `a0926ad0`. Новые задачи независимы. Ведущий передаёт каждому агенту полный SHA после проверок GitHub и сверяет изменения родительских модулей построчно. Действуют [точные пути](../tools/agent-scopes.json).

| Новое задание | Результат | Ограничение |
| --- | --- | --- |
| [№2 · CONTENT-021](assignments/CONTENT-021.md) | Проверка порядка и принадлежности вершин при выпуске UVPAIR01 | Только входные массивы в памяти, без изменения формата или прошлых модулей |
| [№3 · GPU-022](assignments/GPU-022.md) | Проверка выбора ближайшего из двух перекрывающихся движущихся треугольников | Авторская геометрия, без изменений рабочего рендера |

Ведущий проверил [привязку кривых к костям](reports/2026-12-13-joint-clip.json) и совместный расчёт позы на собственной контрольной геометрии. Следующий шаг к видимому персонажу — проверить, как камера следует за игроком при движении и повороте. Отдельно проверить, остаётся ли модель в кадре на широком экране 3440×1440. Обычная пользовательская сборка пока без изменений.

## История после INT019

GPU-020 (PR38) и CONTENT-019 (PR39) вошли в ветку разработки на `1f214a58`. Ведущий добавил [согласованное обновление позы и вершин](contracts/SKINNED_UPDATE_V1.md) на `f8f40a0d`.

## История после INT018

Приняты [INT018](reports/2026-12-13-integration-18.json) и [B2B2E](reports/2026-12-13-character-world.json). CONTENT-019 и GPU-020 выполнялись от `2e06bb6a`. Проверены соответствие координат текстуры записям кэша и перспективная проекция на тестовом треугольнике.

## История после INT017

Ведущий принял PR35 и PR34 на `29179bf5`. [Проверки, ограничения и точные коммиты](reports/2026-12-13-integration-17.json). CONTENT-017 и GPU-018 закрыты. Статический кадр проверен в [B2B2D](reports/2026-12-13-character-frame.json).

CONTENT-018 и GPU-019 переданы в существующие чаты №2 и №3 от `951a5abe9312ff9749113a00c759bcb6753633be177b5e88395c7804abf34c4e` после CI. Задания независимы. Права ограничены [конкретными файлами](../tools/agent-scopes.json).

| Задание | Что подготовить | Граница |
| --- | --- | --- |
| [№2 · CONTENT-018](assignments/CONTENT-018.md) | Связать семь уже принятых отчётов от CPU ordinal до иерархии Third. | Только метаданные Git. Отделить структурное соответствие от тождества идентификаторов и выбора LOD игрой. |
| [№3 · GPU-019](assignments/GPU-019.md) | Проверить один установленный меш при изменении вида камеры и матрицы размещения относительно неподвижного объекта. | Синтетические проверки Vulkan, без правок рабочего рендерера и игровой камеры. |

Ведущий отдельно проверяет узел привязки и систему координат до подключения к миру. CAMERA-001 и анимация зависят от этих результатов.

## Проверенная база на этапе INT016

INT016 принят. Ведущий объединил GPU-017 (PR32) и CONTENT-016 (PR33).
Дерево `bbf5a09f` совпало с локально проверенным кандидатом, итоговый CI прошёл 4/4.
[Отчёт INT016](reports/2026-12-13-integration-16.json).

B2B2C принят на `f1e48df3`. Два запуска обычного клиента обработали оба меша кэша, по 464 и 188 позиций.
[Отчёт B2B2C](reports/2026-12-13-character-cpu.json). В B2B2D выбран только первый меш. [Команды воспроизведения](contracts/CHARACTER_STATIC_CAPTURE_V1.md).

При подготовке этих задач использовалась следующая база.

INT015: C015/PR31→mergeda9a6767 и G016/PR30→merge2ce55a31 приняты и закрыты.
Source da9a67679a931dc5623c367826140444f42c79309e6c97f4335b90d0c05d0106,
tree73001f622d46e4cc817ab772b6280d421221488a5e8aa831b03120040937f8f5
равен testedcandidateb437e484. Worker+readyCI4/4SUCCESS; exact source PRCI48990310075 SUCCESS4/4.
1349ordinary/1203unique/146reused/52ignored/fmt/Clippy/release/rootC015/HW/independent
audit PASS. [Receipt INT15](reports/2026-12-13-integration-15.json).
B2B2B exporter sourced154d6bc/treed8a2a8bf принят:1291ordinary/194no-default,
2fresh original/C010C012/source4 unchanged, exactPRCI48984271836 SUCCESS4/4.
[Receipt B2B2B](reports/2026-12-13-character-export.json). Root далее B2B2C CPU bridge.
CONTENT-016 и GPU-017 выданы от `dfa40aa8` после CI публикации
(PR 48995255165 — 4/4, push 48995250765 — 3/3 Rust). Проверены 533 случая разграничения прав.
На первичном ревью PR33 выявлен P2 по `m_MipsStripped`. Исправление принято в INT016.

Предыдущая контрольная точка:
INT014 принят: source dc38f612/tree d8c55d92 equals tested candidate b5ad4a26.
G015/PR28→merge3894789f; C014/PR29→mergedc38f612; worker+ready CI4/4SUCCESS,
exact sourceCI48954490259 SUCCESS4/4.1242ordinary/1104unique/138reused/48ignored,
fmt/Clippy/release/root hardware/8affected+legacy/independent replay PASS.
[Receipt INT14](reports/2026-12-12-integration-14.json). Тогда CONTENT015/GPU016
переданы после exact publication CI/345scope PASS; теперь приняты через INT015.

CHAR-RIG001B2B2A source937f0bdd/treec5c0cef4 принят: neutral canonical binary
position cache/model/codec,41new/1230ordinary/190no-default/fmt/Clippy/release PASS,
sourceCI48940403209 SUCCESS. [Receipt](reports/2026-12-12-character-cache.json).
C014/PR29head48bb4928 и G015/PR28headbd6db117 приняты через INT014 выше.
Не повторять назначения. B2B2B exporter теперь принят; B2B2C normal-client CPU
bridge следующий, source/native/frame/evaluator отдельно.

INT013 принят: source761f8ecd/tree6f718862 равен tested candidate1a0c8d5b.
C013/PR27head88bb4115→merge761f8ecd; G014/PR26head4ede1d5→merge5efb4e2b.
1189ordinary/1057unique/132reused/46ignored, fmt/Clippy54.02s/release3m23s,
fresh original206.78s и root GPU0141.99s +7affected/1legacy PASS. Worker/ready
CI4/4SUCCESS; exact sourceCI48919323608 Windows/Ubuntu-software-Vulkan/MSRV1.88
SUCCESS, push ownership skipped. Independent source/Vulkan/oracle reviews безP1/P2.
[Receipt INT13](reports/2026-12-12-integration-13.json). Следующие C014 source-only
HumanClothes body-input witness и G015 additive material+character composition;
Exact start commitcf3ce660121107ba3b3d8a778cb99e99d98b4cdc9e920f9ddbcf5c3b6a92b04a
передан existing чатам №2/№3; теперь C014/G015 приняты через INT014. Assignment pushCI48924466957 и
PRCI48924472709 SUCCESS,257local cases PASS. Root B2 cache/native/client отдельно.

CHAR-RIG001B2B1 sourcef98ee465/treea0efa3f1 принят: fresh paired SourceRig/C012,
1122ordinary/149no-default/fmt/Clippy/release/original151.23s PASS;
exactCI48897967539 SUCCESS. [Receipt](reports/2026-12-12-source-pair.json).
На момент B2B1 C013/PR27 и G014/PR26 были готовы; позднее приняты через INT013 выше.

INT012 sourcec0b41d5d/treebb77cd06 equals testedcandidatea5449f9c. CONTENT012/PR24
и GPU013/PR25 приняты после independent source/Vulkan/numeric review безP1/P2.
1122ordinary/1001unique/121reused (55newunique/64invocations),fmt/Clippy40.00s/
release2m12s/117policy/exactscope18+22 PASS. Fresh original2reports41412B/e5fd9483,
111.73s test; C008..C011/pins/geometry/source hashes сохранены. Root hardware
GPU01311.54s +GPU0120.90s:16dispatch/48draw16frames/validation0errors0warnings/syncON,
independent readback audit PASS. Exact mergedCI48836004374 SUCCESS.
[Receipt INT12](reports/2026-12-12-integration-12.json). Assignment/policy07c490d3
exactCI48874125210 SUCCESS/132local cases PASS. Новые назначения C013/G014;
root B2 native source/geometry/cache/frame bridge далее. Desktop прежний.

CHAR-RIG001B2A source109f2513/treef3c5d746: native whole pose/palettes publication,
10new tests/1058ordinary/946unique/112reused/fmt/Clippy40.14s/release2m07s/
117policy PASS. Exact CI48797127375 SUCCESS, без local GPU/source decode.
[Receipt B2A](reports/2026-12-12-rig-instance.json). B2 original geometry/frame/
evaluator/client ещё не закрыт; на момент B2A CONTENT012/GPU013 были отправлены,
позднее обе задачи приняты через INT012 выше.

INT011: приняты CONTENT011/PR23 и GPU012/PR22. Sourcee0c2abee/treea4262aee
равен testedcandidatebe7e5786;1048ordinary/936unique/112reused,
fmt/Clippy32.26s/release2m39s/originalrepeat118.16s PASS. Ready CI обоих4/4SUCCESS;
merged-source CI48760341732 Windows/Ubuntu-Vulkan/MSRV1.88 SUCCESS.
Root hardware GPU0120.89s/validation0errors0warnings/syncON выполнен на8aa48a60;
GPU/engine/fixtures в combined source побайтно прежние, повторный hardware run
не заявляется. Assignment/policy7d5a3c86, exactCI48773456516 SUCCESS,
117local ownership cases PASS. [Receipt INT11](reports/2026-12-11-integration-11.json).
На момент INT011 следовали CONTENT012/GPU013; теперь приняты через INT012.
Выполненные IDs не повторять; C014/G015 позднее приняты через INT014.
CHAR-RIG001A/B1 приняты; №1 продолжает B2 instance/source bridge после geometry
admission, без guessed bind pose/frame. Evaluator оригинальных clips остаётся далее.
Desktop terrain-grid-262d75e/scene/audio/entrypoint fingerprints сохранены.

История: INT009 принял CONTENT009/PR19 и GPU010/PR18. Source67740af2/treeeb649294
побайтно равен candidatef9dea468;886ordinary/789unique/97reused/149no-default,
fmt/Clippy/release2m04s/root original9.80s/real Vulkan compute PASS.
На момент INT009 были назначены CONTENT010/GPU011, теперь приняты через INT010.
Пользовательская сборка terrain-grid-262d75e сохранена; новые изменения
касаются offline importer/test-only calibration. Receipt INT9 — authoritative.

Интеграция: `codex/native-foundation`, draft [PR №1](https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/1).
INT008: CONTENT008/PR17 и GPU009/PR16 приняты. Source `c26a2fd1`, treea039d72b
побайтно равен local candidate7fe2a4c;819ordinary/735unique/84reused/fmt/Clippy/
release PASS. Fresh original character repeat7.47s:307170bytes/SHAfb40732b,
30nodes/2meshes/2metadata clips/6explicit blockers; runtime animation не готова.
Старые задания008/009 не повторять. На момент INT008 следовали CONTENT009/GPU010,
assignments/scopes; перед выдачей всегда сверять worker STATUS и фактические PR.
AUDIOC4 source `d4dad7ef`/tree `922b91d6`:765ordinary/689unique/76reused,
fmt/Clippy/release/11GPU functions+4children/original automatic Tile audio PASS;
PR CI48675691220 4/4SUCCESS. Desktop `audio-contacts-d4dad7e` с банком и полным
набором companions; native callback output подтверждён без override.
Границы и точные evidence: [receipt C4](reports/2026-12-11-audio-contacts.json).
Приняты CONTENT-001..006/GPU-001..004/GPU-006..007 (PR №2..№13), DATA-001A/B.
INT007/C3: CONTENT007 принят через PR15 exact213f3a04→merge45d7b869;
GPU008 принят через PR14. C3 codedbb6ac4; actualtreed7f575df равен tested
candidate8ff1b8e.730ordinary/76reused/13phase+4integration/38scope/fmt/Clippy/
release/originalwitness/standaloneclientgraph PASS; mergedCI48579246713
Windows/Ubuntu-Vulkan/MSRV1.88 SUCCESS.
[Receipt INT7](reports/2026-12-11-integration-7-ground-phase.json).
Предыдущий проверенный code C2 `74c78f29`/treecb1eade8:683ordinary/76reused,
14targeted no-default/38scope/fmt/Clippy/release/original4tiles262144centres PASS;
CI48568815375 Windows/Linux-Vulkan/MSRV1.88 SUCCESS.
[Receipt C2](reports/2026-12-11-terrain-surfaces.json).
Предыдущий INT006/C1a9a7b77/tree5ba12dbe:661ordinary/76reused,
fmt/Clippy/release/37scope/original49authoredfacts PASS; CI48558305336
Windows/Linux-Vulkan/MSRV1.88 SUCCESS. INT006 actualmerge80e8f8f/tree1eb99aa9
равенcandidate;654ordinary/11GPUfunctions+4children/sourcequery/frozen/CI PASS.
Authoredfacts неruntimeeligibility; terrain/phase/audio adapter следующий.
Receipt: reports/2026-12-10-integration-6-authored-surfaces.json.
INT-005 merge729ada70/tree7ae1d09f: оба worker exactCI4/4/review без blockers.
Итоговый sourceefd1f70/treec9486144:572ordinary/60reused/100no-default,
fmt/Clippy/release/10GPUfunctions+3children/source audit/frozenTutorial PASS;
CI48534446768 Windows/Linux-Vulkan/MSRV1.88 SUCCESS,35scope cases PASS.
[Receipt](reports/2026-12-10-integration-5-ground.json).
Root AUDIO-001B2A добавляет bounded native ground geometry probe;
source layers/tags/backfaces/effective terrain и world cache adapter остаются далее.
Предыдущий объединённый код INT-004 — `50dc44d`, tree `83682d5d`;
независимое review и exact worker CI4/4 PASS для обоих PR. Локально477ordinary,
fmt/Clippy/release/9GPU functions/original audit и frozen Tutorial PASS;
итоговый [CI48519087375](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48519087375)
точного0627d73:Windows/Linux-Vulkan/MSRV1.88 PASS.
[Receipt](reports/2026-12-10-integration-4.json).
Пользовательская сборка на тот момент — `releases/terrain-grid-262d75e` с --uncapped/F3
и автоматическим выбором звука поверхности.
Предыдущий INT-003 — `d5694d4`, проверенное combined tree `3b83f437`.
[CI 48501668033](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/48501668033):
Windows, Linux/Vulkan, MSRV1.88 — PASS. INT-003 локально:370 обычных test
invocations (24 повторяют переиспользованные модули),8 GPU functions плюс
ignored CPU geometry profile, original Tutorial channel check. Encoding probe:
12phases/24samples,validation0/texture transfer1;16 legacy RGBA comparisons PASS.
Tutorial:47 объектов,98658 вершин,7 текстур512²,23 box/1664 triangle collider,
10 лестниц; schema2. Исправлены capsule edge pause, steep-contact hover,
ложная terrain-опора, mips/AF/culling и импорт исходных normals.
Не заявлены полный shader/CCT/terrain/Workshop-паритет или60FPS слабогоПК.

## Исполнители и рабочие копии

| Агент | Рабочая копия | Ветка | Ответственность |
| --- | --- | --- | --- |
| №1 — ведущий | `D:\UnturnedRust\repo` | `codex/native-foundation` | Архитектура, engine/physics/CPU, интеграция, общие контракты, CI/документация, launcher/client orchestration |
| №2 — контент | `D:\UnturnedRust\worktrees\agent-2-content\unturned-rust` | `codex/agent-2-content` | Assets/dat, чтение оригинальных данных, реестр, зависимости контента, Workshop |
| №3 — графика | `D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust` | `codex/agent-3-renderer` | Renderer и scene geometry, Vulkan, shaders/materials/lighting, GPU |

Обе ветки созданы от bootstrap `77814ad9eff02bcfc8e548cc9dccd83d87e40e55abcfea9c9673ffd5c0d55d22`.
№2: [draft PR №2](https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/2),
№3: [draft PR №3](https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/3).
Оба PR завершены и приняты ведущим: №2 head024963d → merge9252c8a;
№3 heada06fa4d → merge1bc11ca. CI точных heads и объединённого кода PASS.
Проверенное local candidate tree совпало с реальным GitHub merge tree.
Для следующей задачи использовать новый PR после синхронизации своей базы.
Offline locked Cargo metadata и EnvironmentProbe подтвердили разные каталоги.
STATUS.md фиксирует bootstrap; дальнейший exact base/head хранится в каждом PR.
Рабочие копии не запускали агентов автоматически; запуск в отдельных чатах
подтверждён пользователем. Их процессы и файлы ведущий не перезаписывает.

### Владение файлами

При выдаче CONTENT-016/GPU-017 от `dfa40aa8` действовали следующие границы.

№2/CONTENT016: NEW face_resources/texture0.rs и texture0/**; в parent face_resources.rs
только pub mod texture0. Own STATUS/CONTENT-016/content016. SAME immutable collection /
raw C015 chain gates / public TypeTree+Texture readers; raw metadata и bounded inline mip0.
В PR33 для исходного объекта отчёт №2 показывает inline RGBA32, 16×16, пять mip-уровней.
Для неподдерживаемого профиля предусмотрен явный отказ.
EmissionMissing/closurefalse не Unity null/default texel. Old source/config/tests/receipts,
character.rs/source_io/frozen_source/cache/CLI/Cargo/CI/engine/renderer закрыты.
№3/GPU017: только NEW crates/engine/src/animation_curve.rs и animation_curve/**;
в crates/engine/src/lib.rs только pub mod animation_curve; real module/export вместе, no root stub.
Это точечное engine exception роли renderer, не право на другие engine/rig paths.
Native finite scalar Hermite/f64 dt*slope, no Unity/source/weighted/wrap/quaternion adapter.
ВСЕ renderer paths, включая formerG016 bookkeeping/memory tests/receipts, закрыты.
Own STATUS/GPU-017/gpu017. Frozen prior evidence/backend/ABI/shaders/shared DTO/cache/main/
Cargo/CI остаются закрыты; thin-parent body проверяется exact diff отдельно от path guard.
Full contracts/acceptance: assignments/CONTENT-016.md, GPU-017.md и
contracts/FACE0_TEXTURE0_SOURCE_V1.md, NATIVE_SCALAR_HERMITE_V1.md.
SDK/Steam readonly; missing shader не подменять.
Границы из `tools/agent-scopes.json` проверяются на полном diff PR, включая
удалённую сторону переименования. Неизвестная ветка или чужой файл — ошибка.
Ведущий делает предварительные изменения shared DTO/schema/manifests/main,
затем сообщает обоим новый контракт и базовый commit. Не дублировать типы.

## История задач и критерии приёмки

| ID | Исполнитель / статус | Зависимости | Результат и критерий приёмки |
| --- | --- | --- | --- |
| INFRA-001 | №1 / проверено | Проверенный0af0801 | TASKS/AGENTS,2 worktree на D, отдельные runtime, scope guard:19 cases PASS; draft PR №2/№3, EnvironmentProbe/offline Cargo metadata/CI bootstrap и обоих PR PASS. Receipt: reports/2026-12-10-agent-coordination.json. |
| CPU-001 | №1 / проверено | INFRA-001 | Полный quiet release run на clean94f9b5a:15 modes/cases,7 repeats,720 lockstep ticks, все состояния побитово совпали. На65536 bodies p50 serial296,3мкс,4workers86,0мкс,8workers81,1мкс. На64 serial быстрее. Не AI/FPS; подробности в cpu-baseline receipt. |
| CONTENT-001 | №2 / принято | INFRA-001 | PR №2 merge9252c8a;98nodes/103refs/19sources, workers1/2/4 byte identity. Integrated real audit даёт тот же SHA049f5c15. Cache/schema/runtime прежние. |
| GPU-001 | №3 / принято | INFRA-001 | PR №3 merge1bc11ca; conservative frustum/range fallback,16 RGBA comparisons/validation0/residency PASS. Terrain полный, source order/cache/physics прежние. |
| INT-001 | №1 / проверено | CONTENT-001, GPU-001 | Независимое review без blockers, последовательные merges,264tests/fmt/Clippy/release/7GPU/actual routes/CI PASS. Версионная сборка releases/int-001-1bc11ca, Desktop smoke3frames. |
| DATA-001 | №1 / контракты реализованы, подключение впереди | CONTENT-001, требования GPU-002 | DATA-001A identity/bindings и DATA-001B material companion реализованы. Source adapter и production renderer ещё не подключены; оригинальные shaders/lighting этим не объявляются готовыми. |
| DATA-001A | №1 / проверено | CONTENT-001 | Code7f8af3b, CI48484442452 Windows/Linux-Vulkan/MSRV1.88 PASS;276local/30no-default/21scope tests,fmt/Clippy/release PASS. cache::materials identity/bindings, schema2/published renderer прежние. Receipt: reports/2026-12-10-material-inputs.json. |
| DATA-001B | №1 / проверено | DATA-001A, принятый GPU-002 | Code9ded7c1, CI48496011038 Windows/Linux-Vulkan/MSRV1.88 PASS;32новых tests,341workspace/85no-default lib/fmt/Clippy/release/21scope PASS, review без blockers после capacity fixes. MaterialScene companion format1; legacy2 требует reimport. Source adapter/production renderer ещё впереди. Receipt: reports/2026-12-10-material-scene.json. |
| CONTENT-002 | №2 / принято | CONTENT-001, INT-001 | PR5 exact01a8a7c → merge527dba5. Workshop inventory/resolution; integrated synthetic report byte-identical; absent real root не создавался. Runtime/Steam ownership/mod parity не заявлены. |
| GPU-002 | №3 / принято | CONTENT-001, INT-001 | PR4 exactb06549f → mergea15bff6.11source hashes/8synthetic references проверены; SDK/AUDIT/REQ/PENDING разделены, production pipeline прежний. |
| INT-002 | №1 / проверено | CONTENT-002, GPU-002, DATA-001A | Tree74408bb4 совпал с GitHub527dba5;309tests/53no-default lib+8Workshop CLI/fmt/Clippy/release/8material references PASS. CI48489522019 Windows/Linux-Vulkan/MSRV PASS. Receipt: reports/2026-12-10-integration-2.json. |
| CONTENT-003 | №2 / принято | INT-002 | PR6 exacta87c12c → merged5694d4; независимое review без blockers, original channel check ведущего PASS:6types/7primitives/SHA98aa95e2. Worker reimport cache побайтно прежний. Typed source adapter ещё нужен. |
| GPU-003 | №3 / принято | INT-002 | PR7 exactdaaee16 → merge5eecccb; explicit SRGB/linear backend. Lead GPU:12phases/24samples,RGB128/188,validation0/texture transfer1; legacy RGBA comparisons PASS. |
| INT-003 | №1 / проверено | DATA-001B, CONTENT-003, GPU-003 | Combined tree3b83f437 совпал с GitHubd5694d4. fmt/Clippy/release/370test invocations/8GPUfunctions+extraCPUprofile/original IR PASS. CI48501668033 Windows/Linux-Vulkan/MSRV PASS. Receipt: reports/2026-12-10-integration-3.json. |
| GPU-004 | №3 / принято | DATA-001B, CONTENT-003, GPU-003, INT-003 | PR8 exacta22ce4a → merge884d66b; worker CI48508338275 4/4 PASS, независимое review без blockers. Production MaterialScene→Vulkan synthetic opaque-unlit calibration; source adapter/Standard parity ещё нет. |
| GPU-005 | №3 / очередь | GPU-004, подтверждённые source shader/pass inputs, source adapter | Исходный shader/pass/lighting slice по конкретной версии и evidence; недоступные includes/defaults/packing не подменять догадками. |
| CONTENT-004 | №2 / принято | CONTENT-003, INT-003 | PR9 exact1b8c15f → merge50dc44d; worker CI48512478406 4/4 PASS, review без blockers.24surfaces/72bindings/29definitions/367clips, один bounded original grasswalk decode; playback этим не подключён. |
| INT-004 | №1 / проверено | GPU-004, CONTENT-004, AUDIO-001A, FPS-001 | Последовательная PR интеграция,477ordinary/40reused,fmt/Clippy/release/9GPUfunctions/33scope PASS; CI48519087375 точного0627d73 Windows/Linux-Vulkan/MSRV PASS. Original audio reportd68d73e5 и frozenTutorialPNG0e41e558 совпали с worker/baseline. Общий tree83682d5d; cache/desktop сохраняются. |
| CONTENT-005 | №2 / принято | CONTENT-004, INT-004 | PR11 exact8d3a8a3c→merge729ada70,CI48528365286 4/4/review PASS.28sources/6prefabs/47placements/7colliders/4225terrainpoints/0blockers; report3e47da25. Prefab-local ranges/unredirected context, layer/tag ещё нет. |
| GPU-006 | №3 / принято | GPU-004, INT-004 | PR10 exactff2ed998→merge7f9eb166,CI48524914018 4/4/review PASS. Rectangular RGBA8/sampler v2, exact NPOT mips/budgets/residency; source Standard parity не заявлена. |
| INT-005 | №1 / проверено | CONTENT-005, GPU-006, AUDIO-001B1 | Combined tree7ae1d09f совпал с GitHub. Sourceefd1f70/CI48534446768 Windows/Linux-Vulkan/MSRV PASS;572ordinary/60reused/100no-default/fmt/Clippy/release/10GPUfunctions+3children/source metadata/frozenTutorial/35scope PASS. Receipt: reports/2026-12-10-integration-5-ground.json. |
| AUDIO-001B2A | №1 / проверено | AUDIO-001B1, native capsule/terrain | Read-only bounded sphere probe boxes/mesh/finite terrain, stable indices/native ties,10tests, independent review/combinedCI PASS. Без изменения movement и без source mask/tag/backface/PhysX parity claims. |
| AUDIO-001B2B | №1 / проверено | AUDIO-001B2A, CONTENT-005, scene schema2 | Source6c06c3f/CI48543420691 Windows/Linux-Vulkan/MSRV PASS;601ordinary/60reused/9no-default targeted/fmt/Clippy/release PASS. Original49colliders→23boxes/1664triangles/5materials, source/replay/create-new/frozenPNG/validation0 PASS. Query facts Pending до CONTENT006; terrain/phase/gameplay wiring далее. Receipt: reports/2026-12-10-collision-surfaces.json. |
| AUDIO-001B2C | №1 / следующий | AUDIO-001B2B, принятый CONTENT-006 | Verified runtime eligibility из sourcefacts/SDK repairs, scene-bound effective terrain данные, pre/post move contact routing. Original footsteps/landing на объектных и terrain surfaces без diagnostic override, отсутствие ложных fallback/through-object sounds; native backend/physics/frozen regressions. Desktop promotion только после этого proof. |
| CONTENT-006 | №2 / принято | CONTENT-005, INT-005 | PR12 exact5599b6a0→merge80e8f8f,workerCI48549734042 4/4/review PASS. Rootreport b87e7d04 совпал:28sources/7querylinks/32effective slots/0blockers. Authoredfacts неruntimeeligibility. |
| GPU-007 | №3 / принято | GPU-006, SyntheticLambert shared prerequisite | PR13 exactdaa313cb→merge88a6f059,workerCI48547007757 4/4/review PASS. RootLambert6scenes/24phases/164patches,UBO288/upload1/residency/validation0. Standardparity отдельноGPU005. |
| INT-006 | №1 / проверено | CONTENT-006, GPU-007, AUDIO-001B2B | Actual80e8f8f/tree1eb99aa9 равенcandidate.654ordinary/fmt/Clippy/release/11GPUfunctions+4children/originalquery/frozenTutorial PASS; exactCI48554113796 Windows/Linux-Vulkan/MSRV SUCCESS. |
| AUDIO-001B2C1 | №1 / проверено | AUDIO-001B2B, CONTENT-006 | Sourcea9a7b77/CI48558305336 PASS,661ordinary/7new/37scope/fmt/Clippy/release/original49authoredrecords PASS. Exactqueryjoin→native authored QueryFacts сverifiedTagCatalog, missing→Pending. Неruntimeeligibility/groundaudio; main/physics прежние. |
| AUDIO-001B2C2 | №1 / проверено | C1, CONTENT-006 effective terrain | Source74c78f29/CI48568815375 Windows/Linux-Vulkan/MSRV1.88 SUCCESS. Immutable scene-bound native field normal/no-holiday/no-editor;683ordinary/76reused/22new,14targeted no-default/38scope/fmt/Clippy/release PASS. Original4tiles/262144centres/3palette/20deps, codec/create-new/source fingerprints PASS. Материалы/XZ; не height/eligibility/gameplay audio. |
| CONTENT-007 | №2 / принято | CONTENT-006, B2C SDK audit | PR15 exact213f3a04→merge45d7b869; workerCI48574203276/48577176477 4/4 SUCCESS, independent review PASS. Root original239126bytes/SHA2d330ce4 совпал:6prefabs/7colliders/18nodes/49components/20sources/0blockers. Authored witness, не runtime eligibility. |
| GPU-008 | №3 / принято | GPU-007, pending GPU-005 inputs | PR14 exact773d53a1→mergef26f0cdc/treef894faa2, CI48565188229 4/4 SUCCESS; два readonly review без blockers. Root29numeric/20archive hashes/19source hashes/2normalized wrapper comparisons совпали. Merge tree равен candidate; production paths побайтно прежний C2. Original Standard parity остаётся открытой. |
| AUDIO-001B2C3 | №1 / проверено | C2, SDK phase audit; CONTENT007 нужен для дальнейшего runtime eligibility | Source dbb6ac4, merged45d7b869,CI48579246713 Windows/Ubuntu-Vulkan/MSRV1.88 SUCCESS.13unit+4geometry→phase→sound tests, independent source review, combined730/fmt/Clippy/release PASS. Cached source snapshot доprecheck, requiredpost/reset/queryfeet/CCTmiss/loading/specialmode retention; helper ещё не подключён кmain. |
| AUDIO-001B2C4 | №1 / проверен ограниченный Tutorial срез | C3, принятый CONTENT007 | Source d4dad7ef/PR CI48675691220 4/4SUCCESS;49effective records/29included, точные scene/C1/witness bindings, static-intact context. Contact/phase→playback, original Tile footsteps/landing output без override,765ordinary/GPU/regressions PASS; Desktop promoted. Полная runtime/PhysX/DSP parity и original gameplay traces других поверхностей остаются далее. |
| CONTENT-008 | №2 / принято, не повторять | C007, source player SDK | PR17 exactb0f7fa1d→mergec26a2fd1.35new synthetic tests, root fresh original repeat/source unchanged307170/SHAfb40732b.30nodes/652vertices/16bones/2clips metadata;6explicit raw-skin/rootBone/animation blockers сохраняются. |
| GPU-009 | №3 / принято, не повторять | G008 exact includes/reference | PR16 exacta5bfec4b→mergecf66a329.8unique tests×2entrypoints,28independentcases/952terms, Decimal source/hash review PASS. Только test-only full chosen BRDF1 oracle; production shader/parity не реализованы. |
| INT-008 | №1 / проверено и интегрировано | CONTENT008, GPU009, root903770b | Actualtreea039d72b равен candidate;819ordinary/735unique/84reused/fmt/Clippy/release2m09s/freshcharacterrepeat PASS; оба worker readyCI4/4SUCCESS, scope21paths/40policy PASS. Новых local GPU/performance прогонов не было. |
| BRDF-PROBE-001 | №1 / реализован и проверен | GPU009 | Test-only bounded numeric GPU protocol VERSION1: header16/input112/output320,1..64cases/34named outputs;10unique tests×2entrypoints,839ordinary/745unique/94reused/fmt/Clippy PASS.46scope cases защищают новые9/10 и запрещают reuse8/9. Контракт contracts/BRDF_PROBE_V1.md; не sceneDTO/shader/численный GPU proof. |
| CONTENT-009 | №2 / принято | Принятый CONTENT008 | PR19 head0ddd7327→merge67740af2,34новых tests/raw preflight+exact pins+immutable source. Root repeat9.80s/SHAd4d97200; raw weights2/4components отдельно от padding, C008/geometry прежние. Worker/readyCI4/4SUCCESS, independent review PASS. |
| GPU-010 | №3 / принято | Принятый GPU009 и root BRDF-PROBE001 | PR18 head188af667→mergeb383b4a6;3новых unique CPUtests×2targets, real compute28cases/952terms. Hardware/software/frozen criterion/guards/sync/teardown PASS; root combined1/28/64/validation0,952f32words bit-exact. Worker/readyCI4/4SUCCESS, independent Vulkan/numeric review PASS. |
| INT-009 | №1 / проверено и интегрировано | CONTENT009, GPU010, terrain262d75e | Source67740af2/treeeb649294 равен testedcandidatef9dea468.886ordinary/789unique/97reused/149no-default/fmt/Clippy/release2m04s/originalrepeat9.80s/realGPU PASS. Exact mergedCI48710642766 SUCCESS (Windows/Ubuntu-Vulkan/MSRV1.88; ownership skipped on push); receipt reports/2026-12-11-integration-9.json. |
| CONTENT-010 | №2 / принято, не повторять | CONTENT009/INT009 | PR21 head3d3ffab8→merge2223367e;30new tests, class137/rootBone2805→Transform/node9 exact join, C008/C009/pins/geometry unchanged. Root original2reports390961B/SHA7450b1d5, worker/readyCI4/4, no P1/P2. |
| GPU-011 | №3 / принято, не повторять | GPU010/BRDF_RASTER_V1 | PR20 head2570e490→mergeb1c65f33;7new CPUtests×2targets,6raster fixtures/923samples/11076numeric+143916exact checks. Hardware/software traces+validation/sync PASS, root2tests2.32s, no P1/P2. Test-only. |
| INT-010 | №1 / проверено и интегрировано | CONTENT010, GPU011, CHAR-RIG001A | Source59415a2e/tree978303f9 equals testedcandidatef43e2455;952ordinary/848unique/104reused/149no-default/fmt/Clippy/release/originalrepeat/realGPU PASS. ExactCI48732207228 SUCCESS; receipt reports/2026-12-11-integration-10.json. |
| CONTENT-011 | №2 / принято, не повторять | INT010 | PR23 head41b1c826→mergef2323e9e;529-node sealed class74,102curves/832authored keys/102exact bindings; fresh239365B/SHA610ade2c repeat118.16s, C008..C010 byte-equal.63new tests, readyCI4/4/review PASS; evaluator не реализован. |
| GPU-012 | №3 / принято, не повторять | Native rig001A/B1, GPU_SKIN_POSITIONS_V1 | PR22 headef173349→merge2872e0d0;10fixtures/1801vertices/frozen independent f64/CPU interop, guards/repeat/validation/sync PASS.8unique tests×2targets, readyCI4/4/review PASS. Position compute only, без production draw/normal/original pose. |
| INT-011 | №1 / проверено и интегрировано | CONTENT011, GPU012, CHAR-RIG001B1 | Sourcee0c2abee/treea4262aee equals testedcandidatebe7e5786;1048ordinary/936unique/112reused/fmt/Clippy/release/original/source-scopes PASS. Merged-source CI48760341732 SUCCESS; отчёт reports/2026-12-11-integration-11.json. |
| CONTENT-012 | №2 / принято, не повторять | INT011 | PR24head7c48c425→mergec0b41d5d;46newtests, immutable2Mesh652V/1830I/1680authoredpairs/raw54764B/retained62744B,2fresh41412B/e5fd9483, C008..C011 unchanged. Worker+readyCI4/4/review PASS; source-only. |
| GPU-013 | №3 / принято, не повторять | INT011/GPU_SKIN_DRAW_V1 | PR25head9a3a53ca→merge4b9f3a1b;9CPUtests×2targets, samecomputeVkBuffer/offset→48indexed draws/16frames; frozenf64/software+hardware/readback/guards/repeat/validation+sync PASS. Production/original parity отдельно. |
| INT-012 | №1 / принято и проверено | CONTENT012,GPU013,B2A | Sourcec0b41d5d/treebb77cd06 equals testedcandidatea5449f9c,1122ordinary/fmt/Clippy/release/original/HW/independent audits PASS; exactCI48836004374 SUCCESS. reports/2026-12-12-integration-12.json. |
| CONTENT-013 | №2 / принято, не повторять | INT012 | PR27head88bb4115→merge761f8ecd;45new tests, immutable authored slots/Material/Texture-object joins,2fresh23626B/35d0936a, oldC008..C012/source4hashes unchanged. RuntimeHumanClothesOverridePending preserved. |
| GPU-014 | №3 / принято, не повторять | INT012, CHARACTER_DRAW_V1 | PR26head4ede1d5→merge5efb4e2b;11newCPUtests×2targets, existingRenderer CPU position/tint indexed draw;root11captures/486pixels/17snapshots/9frames/18draws/validation0 PASS. Original frame/appearance/GPUskinning отдельно. |
| INT-013 | №1 / принято и проверено | C013,G014,B2B1 | Source761f8ecd/tree6f718862 equals candidate1a0c8d5b;1189ordinary/fmt/Clippy/release/original/rootHW/regressions/independent audits PASS; exactCI48919323608 SUCCESS. reports/2026-12-12-integration-13.json. |
| CONTENT-014 | №2 / принято, не повторять | INT013 | PR29 head48bb4928→mergedc38f612; source-only9writes/6null/2facekeys/11dirtygroups/28applysites, independent2RAM source reports4097B/5dd288b3. Runtime appearance отдельно. |
| GPU-015 | №3 / принято, не повторять | INT013, CHARACTER_MATERIAL_DRAW_V1 | PR28 headbd6db117→merge3894789f;6CPU×2targets, shared material+character pass and complete allocation counts, root hardware/independentPNG+guards/CI PASS. OldV1/frozen evidence unchanged. |
| INT-014 | №1 / принято и проверено | C014,G015,B2B2A | Sourcedc38f612/treed8c55d92 equals testedcandidateb5ad4a26;1242ordinary/fmt/Clippy/release/rootHW/8affected+legacy/independent audits PASS; exactCI48954490259 SUCCESS4/4. Receipt integration-14. |
| CONTENT-015 | №2 / принято, PR31 closed/merged, не повторять | INT014, FACE0_RESOURCE_IDENTITIES_V1 | Merge da9a6767; fresh2×5316B/SHA2f67159a, unique Texture28/path-4814103724627405627/1488B; EmissionMissing/closurefalse не runtime null. Source identities only; receipt integration-15. |
| GPU-016 | №3 / принято, PR30 closed/merged, не повторять | INT014, MATERIAL_ALLOCATION_BYTES_V1 | Merge2ce55a31; successful material allocation bytes,14query/lifecycle/count equalities/backend, HW2256/2672B and savedSW1232/1616B. Zero new PNG; не physical VRAM/FPS/driverfault proof. |
| INT-015 | №1 / merged и локально проверено; source CI48990310075 SUCCESS4/4 | C015,G016,B2B2B | Source da9a6767/tree73001f62 equals testedcandidateb437e484;1349ordinary/fmt/Clippy/release/rootoriginal/HW/independent audits PASS. reports/2026-12-13-integration-15.json. |
| CONTENT-016 | №2 / принято, PR33 `f3787fcd` → `bbf5a09f` | INT015, FACE0_TEXTURE0_SOURCE_V1 | P2 по `m_MipsStripped` закрыт. Проверены восемь отказов на неполной схеме и два чтения исходной текстуры. [Задание](assignments/CONTENT-016.md). |
| GPU-017 | №3 / принято, PR32 `dca5854f` → `8ec15580` | INT015, NATIVE_SCALAR_HERMITE_V1 | Нативная скалярная кривая Эрмита, 11 тестов. Ревью завершено без P1/P2. [Задание](assignments/GPU-017.md). |
| INT-016 | №1 / принято и проверено | GPU-017, CONTENT-016 | Дерево `fb53eb19` совпало с проверенным кандидатом. 1388 тестовых запусков, исходная текстура, fmt, Clippy и release прошли. Итоговый CI 49036284564 прошёл 4/4. [Отчёт](reports/2026-12-13-integration-16.json). |
| CHAR-RIG-001 | №1 / math001A и source001B1 проверены; runtime впереди | Принятый CONTENT010; runtime frame/pose для original proof | CPU kernel и immutable source descriptor+generation готовы; default prefab TRS не подменяет bind pose. Geometry/normal-tangent/clip/client отдельно. contracts/NATIVE_RIG_V1.md и SOURCE_RIG_V1.md. |
| CHAR-RIG-001A | №1 / проверено | NATIVE_RIG_V1, independent math/source reviews | Sourceb325375d/treed5f20d68,908ordinary/811unique/97reused,22new unique/149no-default/fmt/Clippy/release2m39s/52policy PASS. Original metadata-only field-order proof48.33s; exactCI48715685793 4/4SUCCESS. SoA128chunks/1,2,4,8workers bit equality; positions only, никакой original animation claim. Receipt reports/2026-12-11-native-rig.json. |
| CHAR-RIG-001B | №1 / source admission B1 проверен; runtime B2 следующий | Принятый CONTENT010, runtime frame/pose evidence,001A; C011 keys для evaluator далее | Source descriptor/generation не является runtime loader или original deformation. Authored binds сохранять; не менять принятые immutable C012 geometry/G013 draw paths. |
| CHAR-RIG-001B1 | №1 / проверено | SOURCE_RIG_V1, class43 full-layout proof, CONTENT010 | Source6e4b4dcc/tree330dd971,17new/969ordinary/865unique/104reused/149no-default/fmt/Clippy/release/62policy PASS;2fresh original imports104.50s/C010 unchanged; exactCI48739951305 SUCCESS, receipt reports/2026-12-11-source-rig.json. In-memory raw source, no new cache/item format. |
| CHAR-RIG-001B2 | №1 / B2A…B2B2D приняты | B1/C012, позиционный кэш | Экспорт, диагностика CPU и статический кадр готовы. Далее привязка. |
| CHAR-RIG-001B2B2A | №1 / pure codec проверен | B2B1,C012,POSITION_ONLY_CHARACTER_CACHE_V1 | Source937f0bdd/CI48940403209; immutable neutral binary cache/model/codec,41new/1230ordinary/190no-default PASS. Fullshape5742034B<8MiB, shared budgets, no source proof from cache. Exporter/file publication позднее закрыты B2B2B ниже; client/native/GPU ещё нет. |
| CHAR-RIG-001B2B2B | №1 / принято и проверено | B2B1,B2B2A,LIVE_POSITION_CACHE_EXPORT_V1 | Sourced154d6bc/treed8a2a8bf;49newunique/1291ordinary/194no-default/fmt/Clippy/release/original2fresh/CI4/4 PASS. Cache37304B/SHAaac272d1, metadata1469B/e6971188;4sources/C010C012 unchanged. reports/2026-12-13-character-export.json. |
| CHAR-RIG-001B2B2D | №1 / принято, `951a5abe` | B2B2C, INT017 | Кадр и независимая проекция. [Отчёт](reports/2026-12-13-character-frame.json). |
| CHAR-RIG-001B2B2C | №1 / принято, `f1e48df3` | B2B2B, сохранённая поза, явные узлы систем координат | Чтение UPOSCHR1, деформация всех мешей на CPU и ограниченный JSON. [Отчёт](reports/2026-12-13-character-cpu.json). |
| AUDIO-001 | №1 / локальные movement bindings подключены; полный звук впереди | Movement events, CONTENT-004, surface mapping | C4 ordinary footsteps/landing через original bank и physical surfaces. Unity DSP/attached3D/другие системы не закрыты. В проверенной movement jump branch отдельный audio call не найден, cue не выдумывается. |
| AUDIO-001A | №1 / проверено | INT-003, SDK audit | Source54e247b,CI48513361224 Windows/Linux-Vulkan/MSRV PASS.415ordinary invocations/fmt/Clippy/release/native48k stereo callback PASS. Source bindings/3D — AUDIO-001B. Receipt: reports/2026-12-10-audio-fps.json. |
| AUDIO-001B | №1 / в работе | AUDIO-001A, CONTENT-004..007 | B1 bank и B2C4 source-filtered contacts/phase/ordinary footsteps/landing подключены. Далее полное coverage поверхностей/modes/remote и moving attached3D/Unity DSP; AUDIO-001B целиком не закрыт. |
| AUDIO-001B1 | №1 / проверено | AUDIO-001A, CONTENT-004 | Source1439491,CI48525530146 Windows/Linux-Vulkan/MSRV PASS. Полный movement bank366clips/29definitions/24surfaces/28994260PCMbytes,509ordinary/94no-default/9targetedcache,fmt/Clippy/release/native3clip output PASS. Tutorial240frame diagnostic4sounds/validation0; surface override не proofmapping. |
| AUDIO-001B2 | №1 / первый локальный сценарий проверен | AUDIO-001B1, AUDIO-001B2A, CONTENT-005..007 | C4 source-filtered collider/terrain adapter, synthetic routes и original Tile gameplay output; normal Desktop launch обновлён. Unknown не заменяется Grass/Tile. Original terrain field проверен отдельно; gameplay traces каждого original surface ещё не выполнены. |
| FPS-001 | №1 / проверено и опубликовано | Запрос пользователя | F3 FPS/frame ms в title,defaultON,8tests; versioned release fps-audio-54e247b и D launcher --uncapped. Original smoke1500frames1920×1080/IMMEDIATE/validation0,entrypoint3frames PASS. Physics60Hz прежняя. Profile history opt-in≤1M samples. |
| CAMERA-001 | №1 / очередь этапа игрока | Видимая original model/minimal pose, CHAR-RIG source adapter, SDK perspective/input contract | First/third person и левое/правое плечо, smooth switch, camera clearance/near plane, stance/steps/ladders/FPS regressions без изменения капсулы. Настраиваемый ввод и SDK restrictions; дальнейший aiming по оружейному этапу. BACKLOG CAMERA001. |
| CPU-002 | №1 / очередь | CPU-001 | Optional tracing и измеряемое сравнение serial cutoff/chunks64/128/256/SoA. Стабильный порядок команд/RNG и1/2/4/8 workers. Новые runtime pools — по реальной streaming-нагрузке, не заранее. |
| EDITOR-REQ-001 | №1 / требования дополнены | AUDIOC4 ordinary output и проверенный Desktop audio launch | EDITOR.md уточнён: обычный контент через UI без обязательного кода/конфигов, ручные правки доступны; отдельный UI acceptance scenario. Интерфейс пока не реализован; нестандартные алгоритмы/API отдельно. |
| TERRAIN-QA-001 | №1 / частично проверено, visual этап открыт | AUDIOC4 checkpoint, matching landscape/material inputs | Подэтап001A ниже закрыт. Для полной приёмки сверить плавность склонов и смешивание слоёв по screenshot X31.7/Y36.6/Z−95.4: Unity interpolation/normals и splat weights/tiling/filtering/shader. Нужны runtime variant/sampler, matching pose/captures и frame-time regressions; не выходить за текущий scope GPU014 и не объявлять preview эталоном. Подробно BACKLOG. |

| TERRAIN-QA-001A | №1 / выполнено | AUDIOC4, TERRAIN-QA001 source/geometry audit | Source262d75e/tree428f8f45,846ordinary/149no-default/original4225heights/1028edges/24576vertices, exactCI48692604641(4/4), release/startup/frozen/entry PASS. Canonical Terrain.vertex/prefix validation устраняют generic f32 rounding mismatch, fallible bounded assembler. Current Tutorial4m/schema2/content hashes прежние; D release terrain-grid-262d75e. Visual sampler/shader и Unity interpolation parity отдельно. Receipt reports/2026-12-11-terrain-grid.json. |

Статусы: назначена → в работе → PR/review → проверено/интегрировано.
Блокер содержит конкретную отсутствующую зависимость и следующий шаг.
Исполнитель ведёт статус в собственном STATUS.md; общую таблицу обновляет №1.

## CONTENT-001: первое поручение агенту №2

В существующем native-assets оформить повторяемый аудит выбранных Tutorial
definitions: prefab → mesh/material → shader/texture slots. У каждого узла
source/version/fingerprint, стабильный ID и supported/pending/unresolved;
отдельно исходные normal/specular/smoothness/UV/color/alpha/cull/depth сведения,
если доступны. Не угадывать отсутствующие ссылки и не включать raw ассеты.
CLI и модуль аудита принадлежат assets, а не renderer; текущий preview-cache
и его colors/collider остаются прежними. Общий runtime DTO не расширять.

Приёмка: synthetic fixtures с missing/cyclic/duplicate references и бюджетами;
одинаковый отсортированный manifest при1/2/4 workers; ограниченный root,
отказ traversal/перезаписи источника; no raw mesh/RGBA в отчёте. На реальных
6 типах сохранить локальный аудит с source hashes и явными пропусками,
проверить неизменность источников и текущего cache. fmt/Clippy/tests/release,
MSRV/CI; краткая заметка в `docs/agents/agent-2/STATUS.md`.
Дальнейшая генерализация на Workshop — CONTENT-002, не скрытое расширение scope.

## GPU-001: первое поручение агенту №3

Один раз вычислить AABB и draw ranges объектов **по render vertices**,
не по collision proxies. Terrain пока рисовать полностью. Отсекать только
доказанно невидимые instances; использовать Vulkan clip0≤z≤w и настоящий
view-projection. Контакт с плоскостью остаётся видимым; invalid matrix — draw all.
Порядок оставшихся draw сохраняется, static revision/upload не меняются.
Соседние видимые диапазоны объединять, чтобы all-visible не увеличивал число
draw calls. Большой bounds Tutorial_0 ограничивает пользу instance-only culling;
последовательные triangle batches допустимы только без reorder/новой cache-схемы,
с измерением их CPU-цены и консервативной видимости.

Schema2 допускает range gaps/overlap: покрыть их консервативным fallback,
не потерять геометрию у валидного кэша. Не добавлять LOD/occlusion/streaming
и не выдавать CPU frustum culling за GPU-driven rendering. При необходимости
новых report/CLI полей согласовать отдельный main.rs-патч с №1.

Приёмка:6 planes, near/far, rotations/aspect/camera-inside/tangent,
invalid matrix и range fallback tests; GPU culling on/off одинакового кадра,
180° и resize/recreate, validation0/static upload1/dynamic0. Счётчики
submitted/culled objects/vertices/draws и одинаковые before/after CPU/GPU
замеры. До47 draws могут увеличить CPU-цену — показать её, не обещать FPS.
fmt/Clippy/tests/release/CI; заметка в `docs/agents/agent-3/STATUS.md`.

## Изоляция данных и ресурсов

Каждый агент использует `tools/dev.ps1` **из своей рабочей копии**:

```powershell
.\tools\dev.ps1 -Agent 2 -EnvironmentProbe
.\tools\dev.ps1 -Agent 3 -CargoArgs @('test','--locked','-p','native-client','--bin','native-client','--','camera::third::regressions::near_plane::')
.\tools\dev.ps1 -Agent 3 -Gpu -VulkanLayerPath 'D:\UnturnedRust\session\work\validation\nightly-16a0af0' -CargoArgs @('test','-p','native-client','--test','imported_gpu','--locked','--','--ignored','--test-threads=1')
```

ДляN=1/2/3: `D:\UnturnedRust\agents\agent-N\target`, `cargo-home`, `temp`,
`cache`, `outputs`. Compiler jobs по умолчанию2 на агента; для точного CPU
профиля остальные сборки/профили остановить по координации с №1.
`-Gpu` удерживает общий exclusive lock `D:\UnturnedRust\coordination\gpu.lock`
на весь дочерний процесс. Занятый GPU не означает ошибку игры: дождаться окна.
Скрипт проверяет реальный checkout и отклоняет несовпадающий номер агента.

Steam `D:\SteamLibrary\steamapps\common\Unturned`, pinned SDK и проверенный
`D:\UnturnedRust\cache\tutorial-surface-fixes-v1.native-scene.json` — только
чтение. Новые cache/QA — только в своём runtime, отдельное имя/create_new.
Публикацией в пользовательский launcher занимается №1 после приёмки.
Не копировать credentials/config Cargo, не делать общие writable target/temp.

## Pull Request и интеграция

1. Начать с назначенного STATUS и проверить clean checkout, branch/base.
2. Реализация и checkpoints — только своя ветка; globals обновляет №1.
3. Push и draft PR в `codex/native-foundation`, Task ID отдельной строкой.
4. Ownership gate проверяет весь PR; затем Windows/Linux/MSRV и Vulkan.
   Worker push не дублирует PR CI. Изменение base требует нового CI/приёмки.
5. №1 проверяет shared contracts/источники/пределы/точные проверки. После
   последовательной интеграции проверяет объединённый код и пишет PROGRESS.
6. Никто не делает force-push или самостоятельный merge/rebase. Main/релиз
   не обновляются этим handoff. Если требуется разрешение на окончательное
   слияние, сначала подготовить полностью проверенный PR.

CI — проверка, а не административная защита веток: branch protection и
права GitHub не менялись. Приёмка зависит от exact head, а не старого зелёного
статуса или одних записей в журнале. Все цели лицензии/оптимизации/редактора
из AGENTS/ROADMAP сохраняются.

## Следующие поручения после INT-001

CONTENT-002: отдельная CLI/library возможность inventory/resolution локального
Workshop root, переданного явно. Пакеты идентифицируются published item ID,
source-kind/version/hash и asset GUID; зависимости/конфликты/неподдержанное
видимы в детерминированном отчёте. Повторно использовать provenance и bounded
readers; raw assets/бинарный код не исполнять и не публиковать. Начать с synthetic
packages: shared/missing/duplicate GUID, dependencies/cycles, traversal/reparse,
лимиты, workers1/2/4 и unchanged inputs/create-new output. Реальный root, если
существует: `D:\SteamLibrary\steamapps\workshop\content\304930`, только чтение.
Отсутствие папки/пакетов описать явно; не загружать и не менять подписки/Steam.
Runtime mod loading и общая совместимость этим этапом не объявляются готовыми.
Новые notes — docs/agents/agent-2/CONTENT-002.md и STATUS.md; Task: CONTENT-002.

GPU-002: подготовить docs/agents/agent-3/MATERIAL_REQUIREMENTS.md и synthetic
reference fixtures по MATERIAL_CONTRACT.md: shader families/properties/pass
bindings, spaces/channels, linear/sRGB, null/missing cases, alpha/cull/depth,
необходимые данные импортера и expected checks. Для каждого утверждения —
source/hash или явное pending; недоступный original runtime не выдумывать.
Production shader pipeline/cache/vertex DTO не менять до DATA-001.
Подготовка не требует остановки разработки №2. Task: GPU-002, отдельный PR.

Перед началом сохранить свои изменения, проверить clean checkout, выполнить
разрешённый fast-forward своей ветки к origin/codex/native-foundation и прочитать
обновлённые AGENTS/TASKS. Ведущий обновляет общие remote refs; самостоятельный
force/rebase/reset чужих данных запрещён. Новые задачи не добавлять в PR №2/№3/№4/№5/№6/№7.

## Третья волна: завершена в INT-003, историческое поручение

CONTENT-003: сохранить авторские tangent.xyz/w, UV channel1 и color presence/
dimension до preview bake. Отсутствие оставить отсутствием; текущие uv/colors
fallback-поля можно сохранить отдельно для legacy preview. UV1 и color нельзя
молча обрезать до2/3компонентов. Tangent: linear transform, orthogonalization,
determinant sign ровно один раз; space относительно positions/normals явно
описать. Tests: present/absent/RGB/RGBA/extendedUV, mirrored/nonuniform/shear,
malformed count/NaN/Inf/buffers, decoded/retained budgets до размножения submeshes.
Bounded Tutorial reimport сохраняет старые schema2 geometry/colors/colliders/
textures. Новые данные — intermediate; cache.rs/cache/ и renderer не менять.
Новый draft PR: Task: CONTENT-003.

GPU-003: explicit SRGBColor / LinearRGBA8Data — backend sampling encodings,
не raw Unity enums и не normal packing decoder. Legacy new(scene) использует
прежний SRGB default с прежними изображением/alpha policy/AF/mips/residency.
Добавить минимальный backend API и test controls, без main/CLI/scene DTO/schema.
CPU: checker mip SRGB188/linear128, alpha128 для обоих, odd sizes/layers/budgets.
GPU: constantRGB128 через SRGBview→SRGBtarget около128, через linear view→
SRGBtarget около188; явный target/допуск, без double conversion. Проверить
recreation/validation0/residency и прежние Tutorial RGBA comparisons. Общий -Gpu
lock обязателен. Production opaque alpha/shader semantics не менять.
Новый draft PR: Task: GPU-003. Задача независима от ещё не опубликованного DATA-001B.

Ведущий параллельно делает DATA-001B. После этой волны подготовки материалов
начинается GPU-004, а CONTENT-004/AUDIO-001 — ближайший отдельный звуковой срез.
Технические зависимости звука: клипы/события/surface/audio backend; визуальный
материал не подменяет physics material. Это очередь работ, а не зависимость
от полного shader parity. До проверки AudioClip дату в днях не обещать.

## Четвёртая волна: звук и исполняемый материал

CONTENT-004, №2: по pinned SDK найти реальные resource references звуков шагов,
прыжка и приземления и их surface/physics-material selection. Отсутствие звука
для конкретного события в оригинале фиксировать как факт, не создавать замену.
Через ограниченный reader сопоставить AudioClip → container/serialized file/
pathID → external resource offset/length/codec с provenance и hashes. Источник
только `D:\SteamLibrary\steamapps\common\Unturned`, read-only; outputs/scratch
свои на D. Метаданные rate/channels/frames/duration/streaming и неподдержанные
форматы видимы; hash полного container не заменять hash отдельного object.

Сначала deterministic metadata inventory и synthetic tests: missing/duplicate
refs, malformed sizes/offsets/counts, resource traversal/reparse, decode byte/
duration budgets, unchanged sources и create-new output. Затем один минимальный
source clip: bounded PCM decode при доступном кодеке; duration/rate/channels и
finite samples проверены. Если декодер/данные/права недоступны — точный blocker
и предлагаемое решение, без ложного decoded/ready. Новые зависимости предлагает
ведущему в notes с лицензией/MSRV; Cargo/cache schema самостоятельно не менять.
Raw audio/PCM в Git не коммитить. Новый draft PR: Task: CONTENT-004.

GPU-004, №3: добавить production entrypoint из validated MaterialScene к своему
renderer, без копии shared DTO и без расширения legacy schema2. Первый template
строго synthetic opaque-unlit/base-color: точные template id/version и resolved
shader identity, явные required effective states/texture sampling. Pending,
unsupported template/state/UV/encoding дают диагностику, без скрытых defaults.
Это исполняемый калибровочный срез, не признание оригинального shader parity.

Новый WGSL в renderer/ и отдельные outputs через разрешённый client/build.rs;
legacy scene.wgsl, main/CLI, Cargo/CI/cache не менять. Использовать authored
NativeWorld positions/indices, UV0dimension2, slot transform затем explicit
orientation, linear RGBA tint и известное sampling. Остальные source formats
не обрезать молча. Baked RenderVertex.color из cache2 повторно не освещать.
Сохранить draw order. Геометрия/текстуры/descriptor resources имеют владельцев,
budgets проверяются до allocations, кадры/swapchain recreation не перезагружают
статические данные. Разные encodings — отдельные arrays/resources; GPU-003
не поддерживает mixed encoding внутри одного array. Расход считать суммарно.

Приёмка: synthetic typed scene с двумя материалами/слоями и explicit encodings,
UV transform/orientation corner checks, linear tint без double gamma, RGBA alpha0
в opaque без discard, нужные depth/cull/blend/masks. CPU oracle независимо от
shader, явные sRGB target/tolerances, repeated/recreate/resize и validation0,
разовые uploads на ресурс. Negative tests для pending/dangling/unsupported и
budgets; frozen Tutorial и старые GPU comparisons прежние. Общий -Gpu lock.
Новый draft PR: Task: GPU-004. Original Standard/source lighting — GPU-005.

№1 параллельно начинает AUDIO-001: confirmed SDK movement events, очередь и
контракт native playback с тестами; CONTENT-004 поставляет реальные клипы.
Source material adapter и последующая интеграция остаются у ведущего.

## Пятая волна: поверхности для звука и texture sampling

После INT-004 оба исполнителя синхронизируют только свою чистую ветку через
разрешённый ff-only с origin/codex/native-foundation. Точную базу записать в
STATUS и новый draft PR; PR8/9 уже завершены. Не менять checkout друг друга.

CONTENT-005, №2: сохранить source Collider.m_Material → PhysicMaterial identity/
name для каждого принятого BoxCollider/MeshCollider Tutorial. В import intermediate
добавить отдельные records: source collider identity, raw PPtr с null/missing/
unresolved, подтверждённая PhysicMaterial class/name/identity, box ordinal либо
collision triangle range. Не менять порядок/число/координаты существующих
colliders. Визуальный material не определяет звук. Метаданные сохранять без
придуманного fallback; PhysicsTool/PhysicMaterialCustomData runtime делает ведущий.

Для terrain подтвердить pinned Landscape.getSplatmapMaterial и связь GUID слоя
с LandscapeMaterialAsset.physicsMaterialName. Сохранить исходные layer IDs,
weight layout/coordinate conventions и подтверждённый выбор поверхности.
Проверить отрицательные координаты, края тайлов, equal weights и отсутствие
слоя. Если splat data отсутствуют/непонятны, вернуть точный диагностируемый
blocker, не выбирать траву по виду текстуры. Предоставить callable source
intermediate API и metadata-only report из opt-in original integration harness
для фактически выбранного Tutorial slice, пригодные для будущего cache adapter.
Standalone CLI routing и persisted schema ведущий подключит отдельно.

Приёмка: synthetic class/null/missing/duplicate/external refs, ranges/counts,
bounded input/graph/arrays до allocation, источник unchanged/create-new output;
оригинальный повторяемый список surfaces и их collider/terrain provenance.
Повторный legacy import побайтно сохраняет принятый cache SHAa7232e7e.
Разрешены bundle.rs/отдельный bundle surface module, отдельный terrain surface
module, import intermediate и соответствующие assets tests/свои notes. Не менять
main.rs, audio_inventory.rs/audio_inventory/, bundle/audio_audit.rs и audio_audit/ — их
PCM bridge готовит ведущий. Cargo/CI/main/engine/cache остаются у ведущего.
Agent2 может экспортировать свой surface module из assets/lib.rs. Ведущий
до приёмки CONTENT-005 не меняет assets/lib.rs/bundle.rs: Audio bridge строится
в уже существующих audio_inventory/audio_audit модулях и нейтральном cache/.
Новый draft PR с отдельной строкой Task: CONTENT-005.

GPU-006, №3: расширить material renderer новым явно версионированным synthetic
template v2. Version1 native.synthetic.opaque-unlit-base-color сохраняет точную
семантику GPU-004. Добавить rectangular RGBA8, nearest/linear min/mag,
none/nearest/linear mip, Repeat/ClampToEdge/MirroredRepeat, явный finite mip bias
и anisotropy из существующего SamplingDescription. Raw Unity enum не трактовать.
Requested/effective anisotropy и device limits видимы; unsupported не становится
необъявленным default. Выбор hardware fallback допускается лишь с явным
диагностическим контрактом; source parity им не объявлять.

Grouping/dedup учитывает dimensions/encoding/sampler; один source при разных
encoding/sampling не обходит aggregate byte/resource budgets. Для NPOT/1×N
не использовать square-only 4/3 bound как достаточный: exact mip byte sum до
allocations. Static descriptors/images/buffers принадлежат renderer, upload один
раз и отсутствует при recreate. Отдельный WGSL/build outputs при необходимости;
main/CLI/cache/Cargo/CI/legacy scene.wgsl не менять.

Приёмка: asymmetric rectangular fixtures, CPU/GPU wrap и bilinear references,
явные mip-selection checks, sRGB/linear и linear alpha, разные sampler одного
source, negative unsupported/budget cases; actual upload/generation counters,
initial/repeated/recreate/resize и validation0. Version1 и прежние Tutorial RGBA
comparisons сохраняются. AF hardware differences не проверять вымышленным exact
oracle; отдельно фиксировать capability/limits и проверяемые invariants.
Новый draft PR с отдельной строкой Task: GPU-006. GPU-005 Standard/source lighting
ждёт audited shader/pass inputs, includes/packing и original golden evidence.

Ведущий: AUDIO-001B — bounded PCM bridge/cache, source definition-owned shuffle/
pitch, logical handled ACK отдельно от queue/audibility, listener/3D и runtime
surface/contact contract. В inventory366movement clips, bank cap512 и
32MiB: загружать полное closure действительно используемых Tutorial surfaces
либо отдельно обосновать изменение бюджета; молча урезать slots запрещено.
Не дублировать importer/parser в клиенте; Unity/CLR в исполнение не вводить.

## Шестая волна: query metadata и первый diffuse lighting pass

Ближайший порядок после завершения AUDIO-001B2 и проверки Desktop-звука:
материалы/освещение Tutorial по подтверждённым source inputs; затем первый
оригинальный animated model/персонаж с базовыми анимациями; затем предметный
срез pickup→inventory→use. First animated mesh proof обязателен до массового
переноса персонажей/AI. GPU-007 сейчас готовит controlled lighting calibration;
GPU-005 original shader parity ждёт audited inputs и не считается закрытым.
На каждой ступени — correctness/memory/frame-time checks; текущую работу
не прерывать ради преждевременного переноса следующих систем.

Сначала ведущий закрывает INT-005 и публикует checked root code. Исполнители
проверяют clean state, ff-only свою ветку к origin/codex/native-foundation,
записывают exact base и открывают новые draft PR. PR10/11 закрыты. Никаких
reset/rebase/force, самостоятельных merges, изменений main/release.

CONTENT-006, №2: дополнить принятый surface intermediate данными, необходимыми
для source checkGround. Для каждого принятого source Collider сохранить owner
GameObject identity/class/hash, raw layer/tag/trigger/enabled и необходимые
hierarchy activity facts с отдельными missing/malformed/unresolved statuses.
Layer/tag берутся с collider GameObject по source links, не с visual renderer
или guessed parent. Raw tag ID и подтверждённое tag name раздельны; SDK
TagManager version/hash и built-in/custom mapping явно документированы.
Сохранить source kind64/65 и связь с прежним prefab-local box/triangle range.
BLOCK_COLLISION mask0x1c39c000/Ignore triggers и Ground-tag routing подтверждать
по pinned SDK, не менять collision geometry ради фильтра аудио.

Terrain: предоставить отдельный явный effective-context API для подтверждённого
normal runtime/no-holiday/no-editor сценария. Старый unredirected API сохраняет
смысл. Учитывать source constructor default slots, invalid/null semantics и
выбор holiday/editor redirect в зависимости от явных inputs; не угадывать
активный праздник по текущей дате. Неизвестный editor redirect/недоступная цель
получают Pending/diagnostic. Сохранить original GUID и effective selected GUID,
причину/цепочку, provenance. Bounded cycles/missing/duplicate handling до work.
Завершить compound Enum.TryParse compatibility для Physical_Material по SDK
либо точный unsupported result; не подменять composite неизвестной строкой.

Приёмка: synthetic rawflags/class/owner/null/missing/duplicate/external refs,
mask/tag cases, activity hierarchy, explicit context/default/redirect graph и
normalization cases; budgets/source unchanged/create-new. Original Tutorial
повторяемый отчёт с layer/tag/material/context для всех7colliders и8terrain
definitions, no guessed data. Legacy cache побайтно SHAa7232e7e прежний.
Callable API и opt-in metadata harness, не standalone CLI. Cache/schema, main,
audio_inventory/audio_audit, engine/client/Cargo/CI не менять. Lib/bundle/surface
modules и их exports принадлежат Agent2; ведущий параллельно не меняет этифайлы,
делает adapter отдельно под audio_inventory/ и cache/. Новый PR Task: CONTENT-006.

GPU-007, №3: отдельный template native.synthetic.opaque-lambert version1,
Workflow::SyntheticLambert (вариант добавлен ведущим), matching resolved shader
identity. Только Lambert-only MaterialScene; mixed unlit/lit — явный unsupported.
Прежние unlitv1/v2/legacy пути и численные результаты сохраняются. NativeWorld,
DirectionNormalization::UnitLength, normals на каждом vertex, UV0dimension2;
source matrix повторно не применять. Tangent/color/additional UV на этом template
явно unsupported. LightingInput::LinearAmbientDirectional обязателен, Pending/
SyntheticUnlit отвергать. Queue/pass/opaque depth/cull/masks, _BaseMap/_BaseColor
linearRGBA — прежний explicit contract, sampling capabilities наследуют GPU006,
а не условие unlit version1=fixed sampler.

Формула: sampledLinearRGB*tintRGB*(ambient+sum(lightRGB*max(dot(N,L),0))).
L по DTO направлен к свету. N нормализуется после interpolation; zero/near-zero
interpolated N даёт ambient-only, безNaN. Native backend cap RGB0..16 отдельно
для ambient/каждого из≤8lights; выше — diagnostic доallocations. Безtone mapping,
LDR sRGB attachment saturation видима; alpha=sampledAlpha*tintAlpha, безlighting.
Unit normals/directions обрабатывать безопасно; не выдаватьэто заStandardBRDF.

Свет: immutable owned uniform buffer, например set1binding0/288paddedbytes,
отдельный descriptor/layout и litvertex32bytes. Не расширять прежние112byte
push constants сверх Vulkan minimum128. UploadUBOодинраз, не перезаписывать
in-flight; recreate/resize сохраняютlightbuffer/geometry/textures. Нового
динамического light update API без необходимости не вводить. Все bytes/counts/
device features проверять до allocations, учитывать дополнительный vertex stride.

Приёмка: CPU/GPU independent references normal±axes/наклонныйlight/ambient-only/
zero/8lights/back diffuse0/interpolatedzero/HDRcap/saturation/sRGB/alpha. Обязателен
case разных vertex normals, отличающий fragment lighting от vertex lighting.
Negative readiness, normal/lighting/resource budgets, actual UBO upload/generation,
initial/repeated/recreate/resize иvalidation0; прежние GPU/unlit/TutorialRGBA
comparisons. Новый WGSL/build outputs в renderer/ и разрешённом build.rs;
main/CLI/Cargo/CI/sharedDTO/legacy scene.wgsl не менять. Новый PR Task: GPU-007.
Это controlled diffuse calibration; sourceStandard/normalmaps/shadows/исходное
освещение остаются отдельно вGPU005, golden/packing/defaults не выдумывать.

№1: сохранить индексные связи geometry→sourcekind/material черезplacement,
создать validated scene-fingerprint-bound surface companion и source pre/post
movement query phase. ProbeB2A возвращает stable native geometry index; source
mask/tag/backface/effective context не появляются от одного geometryhit.
Полноценный ground audio и desktop promotion — после этих проверок.

## Седьмая волна: доказательства runtime context и original shader inputs

Сначала ff-only чистой своей ветки к актуальной origin/codex/native-foundation,
содержащей80e8f8f и последний checkpoint ведущего. Новые draft PR, не PR12/13.
Ведущий делает cache/source mapping/terrain/contact audio в отдельных
audio_inventory/cache/client модулях; Agent2 lib/bundle exports не трогает.

CONTENT-007, №2: сохранить отдельный prefab runtime-witness companion,
не менять смысл существующих ColliderSurface/ColliderQuery/их bindings.
Для каждого принятого Collider дать проверяемые имена и ordered links owner→root,
root direct children и необходимые Model_0/Decal/Alive/Dead/Sections links.
Каждый node/component имеет source identity/class/object hash; missing, ambiguous,
malformed и unsupported остаются явными. В class inventory всех owner→root nodes
учесть все component PPtrs, не только Transform. Подтверждённое отсутствие class54
Rigidbody допустимо только при полном разрешении списка. Для найденного Rigidbody
сохранить identity/owner/reverse link; external runtime parent не угадывать.
Документировать, что non-editor LevelObject удаляет только root Rigidbody.

Witness должен позволять определить, затронут ли конкретный owner root/Model_0
repair, является ли объект decal, какие source узлы участвуют в intact rubble.
Сохранить связанные .dat type/interactability/rubble/clutter facts и fingerprints.
SDK repair/region/clutter/rubble/effective hit-transform решение остаётся у
ведущего с явным runtime context; source activeSelf не заменяет это решение.
Root runtime parent hierarchy тоже caller input, не содержимое prefab bundle.

Приёмка: synthetic class inventory complete/unknown/broken/external/duplicate,
RB presence/absence/owner mismatch, ordered/name ambiguity и join/range/budget
cases; bounded preflight до размножения данных. Original Tutorial6prefabs/
7colliders повторяемый witness с точными фактами, source unchanged, cache SHAa7232
прежний. Новый callable API/opt-in report без CLI. Новая metadata report schema
или отдельный формат — явные; C006 APIs/report meanings сохраняются.
Не менять audio_inventory/cache/engine/client/Cargo/CI. Task: CONTENT-007.

GPU-008, №3: подготовить проверяемый переход от synthetic calibration к
original opaque Standard/specular slice. Работать с точными shader/material
identities установленного core и Unity version2022.3.62f3. По возможности найти
легально доступные matching built-in shader sources, записать официальный
origin/version/package SHA/license. Unity Editor не устанавливать, игру не
запускать; загрузки/распаковка только Agent3 cache на D. Если matching source
недоступен, разделить точные данные и reference другой версии; не угадыватьincludes.

Для выбранных source materials составить таблицу фактических properties,
keywords/pass/defaults, base/specular/smoothness/normal packing и UV/color-space
inputs; явно показать observed/derived/missing. Отдельно разобрать первый
directional+ambient lighting scenario и чего не хватает для source/golden proof.
Сопоставить со shared MaterialScene/vertex/lighting DTO; предложить минимальный
lead-owned prerequisite без дублирования типов. Источники и raw payload остаются
локальными; в Git только notes, hashes, bounded audit helpers и независимые
числовые references там, где формула подтверждена. Не вносить guessed renderer.
Приёмка: versioned evidence/availability matrix, concrete next implementation
contract и проверяемые references либо точные блокеры отсутствующих inputs.
Production WGSL/pipeline/main/Cargo/shared DTO не менять. Если PR docs-only,
пропуск code CI описать честно; не объявлять неисполненные тесты PASS.
Это prerequisite GPU-005, не его закрытие. Task: GPU-008.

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
