# Цель производительности и порядок измерений

Пользовательская цель: **60 FPS и выше при 1920×1080, низкие настройки,
старая дискретная видеокарта**. Точная минимальная конфигурация CPU/GPU/RAM
ещё не выбрана. До проверки на такой конфигурации это цель проекта,
а не обещание и не установленное системное требование.

60 FPS соответствуют бюджету около 16,7 мс на кадр. Оценивать нужно не только
среднее значение: короткие задержки ухудшают управление даже при высоком
среднем FPS. Отчёт прототипа содержит средний FPS и 99-й перцентиль времени
кадра — время, в которое укладывается 99% измеренных межкадровых интервалов.
Это не минимальный FPS и не измерение только времени работы GPU.

## Текущая контрольная точка — 13 декабря 2026

B2B2B exporter/source producer и C015/G016 приняты. Cache37304B, metadata1469B;
root G016 material resident bytes HWunlit2256/Lambert2672, savedSW1232/1616.
Это bounded source/cache data и successful requested VkDeviceMemory allocation bytes,
не RSS/physical VRAM/driver overhead/полный GPU footprint или FPS. Import/build timings
приведены в checkpoint ниже; normal-client CPU bridge B2B2C следующий, нового игрового
performance run нет. [Exporter](reports/2026-12-13-character-export.json),
[INT15](reports/2026-12-13-integration-15.json); exact INT015 source CI pending.

## Воспроизводимый технический замер

```powershell
cargo build --release --workspace --locked
.\target\release\native-client.exe --width 1920 --height 1080 --frames 1500 --uncapped --workers 4 --report performance.json
```

В отдельном запуске проверить GPU-вызовы с `--validation`. Для измерения
скорости слой валидации выключить: он сам добавляет работу процессору.
PNG-захват кадра выполнять в другом запуске: чтение изображения с GPU и
запись PNG создают дополнительную задержку.

По умолчанию выбран FIFO/VSync, который может ограничить частоту кадров
частотой монитора. `--uncapped` запрашивает доступный режим без такого
ограничения. Фактически выбранный режим и размеры буфера кадра попадают
в отчёт; драйвер и оконный композитор могут накладывать свои ограничения.
Рост FPS не должен ускорять симуляцию: она сохраняет фиксированный шаг.

Первые 30 кадров исключаются из статистики как прогрев. Для содержательного
результата нужен более длительный прогон с одинаковыми сценой и настройками.
Отчёт тестовой сцены из 64 кубов проверяет инструмент измерения, а не
производительность полного порта и не достижение цели на слабом компьютере.

## Когда можно подтвердить минимальную конфигурацию

- Указать конкретные модели CPU и GPU, память, версию ОС и драйвера.
- Зафиксировать карту, маршрут игрока, число активных объектов, AI и игроков.
- Проверить CPU/GPU время, межкадровые задержки, память и потоковую загрузку
  при одинаковом размере окна и разрешении рендера.
- Проверить продолжительный игровой сценарий на минимальной конфигурации;
  отдельно проверить тяжёлые сцены, загрузку регионов и сетевую игру.
- Опубликовать фактические показатели и ограничения. Один замер на более
  мощной видеокарте не подтверждает результат для старой видеокарты.

## Предстоящие способы уменьшения нагрузки

Планируются отсечение невидимых объектов, уровни детализации, пакетная
отрисовка повторяющихся моделей, потоковая загрузка ресурсов, настройка
дальности, теней и разрешения рендера. Эти системы пока не реализованы.
Параллельное исполнение уже проверяется тестами, но само по себе оно
не гарантирует ускорения: стоимость задач и синхронизации нужно измерять.

Лаунчер запускает игру отдельным процессом и ждёт её завершения. Его
показатели — время запуска и расход ресурсов; игровой FPS измеряет клиент.

## Условия приёмки и защита от регрессий

До утверждения минимальных системных требований согласовать с пользователем
конкретный профиль CPU/GPU (включая VRAM и поддерживаемые возможности
Vulkan), RAM и накопителя, разрешение рендера и точный пресет графики.
Зафиксировать измеримый порог p99 времени кадра или эквивалентную метрику
просадок, допустимый расход RAM/VRAM, время загрузки и длительность
прогона. Числа, кроме уже заданных 60 FPS/1080p, пока не утверждены;
не подменять их вымышленными требованиями. Сравнение с оригиналом
проводить на той же конфигурации, карте, маршруте и сопоставимом
качестве изображения, отдельно от целевых 60 FPS.

По мере реализации карты создать воспроизводимые контрольные сцены:
обычный маршрут, плотная застройка, нагрузка AI/физики и пересечение
границ загружаемых регионов. Фиксировать версию кода, настройки, seed,
объём сцены и окружение; повторять замеры до/после существенных изменений.
Измерять время симуляции и GPU, ожидания синхронизации, память процесса
и GPU, задержки загрузки; для параллельных задач сравнивать 1 поток и
несколько потоков с одинаковым входом и результатом. Отдельно проверять
холодный запуск и длительное повторное перемещение по миру.
Не использовать абсолютный FPS виртуального CI как критерий GPU-скорости.
Сначала собрать сопоставимый базовый замер; значимые регрессии расследовать
и документировать до принятия оптимизации. Порог регрессии определить
после оценки разброса повторных измерений.

## Tutorial preview — 9 декабря 2026

Код `4f21d5e`, финальный cache SHA-256
`e40274183b949bf37c215b0740fbeb39e35b658b92e3a5c10993ced3ed5ef6d8`.
Доказательства без исходных ассетов: [2026-12-09-tutorial.json](reports/2026-12-09-tutorial.json).
Участок 256×256м, 47 instances, 98658 visual-вершин, 7 textures, без AI,
foliage, полного освещения и streaming. Resident geometry передана один раз:
3551688 байт; textures 7340032 байта, динамических передач 0.

Один короткий release-прогон: RTX 5060 Ti, 1920×1080, IMMEDIATE, validation
и PNG выключены, 4 workers, 10000 кадров; первые 30 исключены. Scripted
персонаж движется/прыгает первые 90 fixed ticks, затем стоит. Среднее
2550.02 FPS, p99 межкадрового интервала 0.5536мс. Это измерение малого
статического preview и всего цикла приложения, не GPU timestamps, не парный
тест ускорения и не проверка полной игры/слабого ПК. Нельзя переносить цифру
на карты с растительностью, AI, тенями, сетью и streaming.

Отдельный 120-frame прогон с validation/PNG/recreation проверил корректность,
а не скорость. CPU BVH для 1664 triangles строится примерно за 0.378мс;
пять маршрутов с проверкой strict overlap прошли. Точные исходные метрики
и ограничения сохранены в отчёте. Цель 60FPS на старой дискретной видеокарте
по-прежнему требует конкретной конфигурации и полноценного маршрута.

## Приседание и ползание — 10 декабря 2026

Новых зависимостей и GPU-ресурсов нет; постоянное состояние формы/камеры
имеет фиксированный размер. Изменение размеров не перестраивает статическую
сцену. Камерный sweep использует существующий immutable BVH без выделений
в запросе; дополнительный near-view overlap включён только в QA-сценарии.
На двух original Tutorial маршрутах:98658 vertices,3551688 vertex bytes,
1static build/upload,0dynamic upload, те же7 resident textures.

Короткое сравнение release до/после на RTX5060Ti:300кадров,1920×1080,
IMMEDIATE,validation on, одинаковый original cache и scripted маршрут:
1674/1820 средних FPS, p99 межкадрового интервала1,019/0,965мс.
Это очень короткие запуски с заметным шумом, не доказательство ускорения;
они не обнаружили крупного замедления и сохранили прежний объём передач.
В этих числах нет измерения полного gameplay, GPU timestamps или слабого
ПК; цель60FPS/1080p low остаётся неподтверждённой. Исходные метрики и условия
сохранены в reports/2026-12-10-stances.json.

## Вопрос пользователя о GPU30% — 10 декабря 2026

На снимке native-client имеет GPU29,8%/CPU1,3%. Процесс уже был закрыт
к началу инструментального замера; точное состояние того кадра неизвестно.
Task Manager показывает самый занятый GPU-engine процесса, что не равно
доле полного бюджета кадра; определение Microsoft:
[GPUs in Task Manager](https://devblogs.microsoft.com/directx/gpus-in-the-task-manager/).
Сложность сцены оцениваем также по кадрам/времени GPU и расходу ресурсов.

Добавлен явный диагностический флаг `--gpu-timing`. Если графическая очередь
поддерживает timestampValidBits, выделяются две query: TOP перед render pass,
BOTTOM после него до capture. Чтение после существующего fence без WAIT и
новых submit/idle. Отчёт: average_gpu_ms,p99_gpu_ms,gpu_measured_frames,
gpu_timing_requested,gpu_timestamp_scope. Warmup30 исключён; unsupported/
нетзамеров даёт null, а не0мс. Биты счётчика и wrap учитываются, query pool
сбрасывается в command buffer и корректно освобождается.

В режиме измерения acquire semaphore ждётся на TOP_OF_PIPE, чтобы начальная
отметка не включала ожидание доступного swapchain image. Это может менять
планирование вершинной работы относительно обычного COLOR_ATTACHMENT_OUTPUT.
Таким образом это честно обозначенный режим измерения, не абсолютно
неинвазивный захват. Без флага прежний sync и отсутствие queries сохранены.
Не входят в GPU-интервал CPU preparation, acquire/present wait и capture.

Сопоставление на RTX5060Ti, original schema2-cache, static spawn,1920×1080,
FIFO144Hz,1440frames,validation/capture off: default144.014FPS,p99frame7.491мс;
timed144.012FPS,p99frame7.489мс,GPUmean0.3388мс,p990.3626мс,1410samples.
Обе сцены:98658vertices,staticupload1,dynamic0. Нормальный режим не получил
изменений ради уменьшения показателя Task Manager.

Короткие WMI/NVIDIA samples отличаются по окну/engine: первый720p запуск
показал Windows3D14..33%, затем десятисекундные1080pdefault/timed показывали
в основном5..6%; NVIDIA whole-board12..18%,частоты1462..2707MHz,мощность
33..43W всей платы вместе сdesktop/background. Это разные метрики и условия;
постоянная30%нагрузка скриншота не воспроизведена, её причина не установлена.
Нельзя выводить ускорение из отличия этих процентов или приписывать всю
мощность плате одному процессу. Данных о том, что статическая сцена упирается
в GPU, этот короткий профиль не дал. Полный renderer/frame pipeline и слабый
GPU требуют собственных замеров; цель60FPS/1080p low остаётся открытой.

Статичная карта рисуется каждый кадр; CPU кэширует геометрию, поэтому низкая
загрузка CPU не противоречит GPU-работе. Instance/frustum culling, LOD,
освещение и большие нагрузки ещё впереди; добавлять их по измерениям,
сохраняя прежний baseline. Связанные данные: reports/2026-12-10-jump-gpu.json.

## Масштабирование CPU — принятый следующий подэтап

Перед расширением сущностей отдельно измерена новая капсула на Tutorial:
1664triangles, BVHbuild0,4242мс исключён;8поз×4режима×100000queries,
5серий после2000warmup. Счётчик системного аллокатора:0alloc/0realloc
внутри измеряемых запросов. Медианы batch-time/query: capsule sweep
0,618–3,017мкс против box0,655–1,629мкс; capsule overlap1,075–2,625мкс
против box0,268–0,640мкс. Empty sweep17,1ns против15,6ns. Геометрия форм
различается: это стоимость запросов, не одинаковый результат и не FPS.

Полный независимый QA-контур после capsule включает отдельные overlap/
headroom-проверки каждого тика:642180тиков за11352,59мс (~17,7мкс/тик),
примерно втрое дороже прежнего QA. Это не чистое время контроллера или кадра.
Более дорогая корректная геометрия не объявляется бесплатной оптимизацией;
последующие ускорения проверять теми же oracle и входами. Измерения и условия
сохранены в reports/2026-12-10-capsule.json; runtime query-код не создаётпулы,
locks и heap allocations. Статика GPU по-прежнему upload1,dynamic0.

Предложения пользователя SoA/фазы/чанки/раздельные пулы/Tracy включены в
ARCHITECTURE с условиями приёмки. Выполнять после текущего исправления кромки,
до массовых AI/streaming; новые profiling dependencies пока не установлены.
Сравнения layout и чанков выполняют одинаковую работу с теми же seed/ID,
проверяют serial reference и workers1/2/4/8. Измерять tick p50/p95/p99,
main/frame/GPU, merge/Apply, allocations и трассировку idle/неравномерности.
Число потоков, layout и chunk64/128/256 выбираются по результатам; перенос
маленького Body24bytes в SoA не объявляется ускорением без измерений.

## Контакты и фильтрация поверхностей — 10 декабря 2026

Точная terrain-опора использует локальные triangles без временного BVH.
Release,420000queries:0alloc/0realloc; batch median/query0,967мкс в точке
комнаты Tutorial,1,681мкс на стыке плоских ячеек,8,304мкс на наклонной
сетке с минимальным spacing0,25. Это цена запроса, не время кадра.

Для7текстур512² полная mip-цепочка содержит10уровней и9786700логических
байт вместо7340032 (+2446668, примерно треть). Размер Vulkan allocation
с выравниванием этим числом не измеряется. CPU построение после прогрева:
median83,77мс (82,40..90,79),15серий; без decode/validation/Vulkan upload.
Работа выполняется разово при создании texture array, не каждый кадр.
Trilinear/AF до8× увеличивают качество sampling и могут менять его цену.

Один последовательный короткий before/after профиль на RTX5060Ti,1920×1080,
FIFO144,720frames,690GPU samples,без validation/capture: FPS144,019→143,594;
p99frame7,847→8,326мс; GPUmean0,33396→0,29109мс,p990,34922→0,33776мс.
Поза и геометрия совпадают, меняются вместе mips/AF/culling/depth/normals.
Один прогон не отделяет влияние функций и колебания фоновой нагрузки;
по нему не заявляется устойчивое ускорение или отсутствие frame regression.
Для слабогоGPU и полной игры60FPS остаются непроверенной целью.

Synthetic GPU regression подтверждает фильтрацию по pixel oracle:
доля checker около sRGB188 выросла39,31%→100%, reverse-face blue951→0.
Actual Tutorial before/after PNG просмотрены. Статический кадр не измеряет
temporal shimmer. Raw evidence хранится на D, компактный итог — в
reports/2026-12-10-surfaces.json; [контракт и границы](SURFACE_CONTACT.md).

## CPU-001: воспроизводимая отправная точка

Quiet release на clean94f9b5a (CPU kernel a53c358),12logical threads,
World::demo/AoS24/пол без obstacles/AI.64/4096/65536 bodies,serial+1/2/4/8,
seed42,warmup120,600timed ticks,7rotated repeats.720untimed ticks каждого
режима сверены побитно по всему state и checksum.3s без project build/audit/
render/profile до/нет после; обычный фон Windows и частоты не изолированы.

| Bodies | Serial p50,мкс | Rayon1 | Rayon2 | Rayon4 | Rayon8 |
| --- | ---: | ---: | ---: | ---: | ---: |
|64|0,3|0,8|2,4|3,5|4,1|
|4096|17,6|21,7|14,9|16,1|20,4|
|65536|296,3|301,2|146,5|86,0|81,1|

Это медианы семи per-repeat p50, не один pooled percentile. Для65536 p99:
serial335,3/2workers314,2/4workers158,0/8workers142,6мкс. Полные trials,
разброс и empty Instant pair в reports/2026-12-10-cpu-baseline.json.
Pool creation/reset/warmup/validation/JSON вне таймера; dispatch внутри.
Измерение allocations не выполнялось. Следующий CPU-002 сравнивает serial
cutoff/chunks/layout по одинаковой работе; один этот набор не задаёт
параметры будущего AI или всей игры и не подтверждает60FPS слабогоПК.

GPU-001 принят без нового performance-прогона интегратора: исходный worker
ABBA/profile и границы в docs/agents/agent-3/GPU-001.json. Повторно проверены
pixel identity16cases и реальные movement routes на объединённой сборке.

## FPS-001: uncapped и временный title counter

Versioned fps-audio-54e247b запускается D desktop entrypoint с --uncapped.
F3 включает/выключает FPS и mean frame ms, defaultON. Это successful present
request throughput за250ms, не physical monitor scanout и не GPU timestamp.
Счётчик без per-frame allocation, detailed history opt-in≤1M samples/series.
Physics60Hz и интерполяция не меняются; минимизация сбрасывает sample и ждёт.

Original smoke1500frames1920×1080 подтвердил IMMEDIATE/validation0 на RTX5060Ti;
среднее≈2242FPS и пользовательские2100..3000 — наблюдения малого текущего среза,
не quiet repeatable benchmark. Другие агенты активны; их нагрузка не изолирована.
AI/streaming/lighting/network/animation workload здесь отсутствует. По мере
добавления этих систем заново измерять frame-time/p99/stalls на одинаковом
маршруте и отдельно выбранном минимальном hardware; full-game60FPS ещё не доказаны.

## CHAR-RIG001: стоимость данных и границы измерений

Native CPU kernel использует плоские parent/order, world/scratch matrices,
ordered palette/bind и отдельные position/index/weight arrays. Расчёт позы —
O(nodes), palette — O(bones), positions — O(4*vertices). Buffer allocation и input
validation выполняются при создании; успешные updates переиспользуют scratch
и публикуют результат swap. Это свойство кода, не измерение allocations Rayon.

На50000vertices logical source arrays содержат36*V=1800000bytes, два position
output buffers —24*V=1200000bytes. Не включены Vec/Arc/allocator/driver overhead
или остальные данные модели. Asset input можно разделять между instances;
поза/palette/output принадлежат конкретному instance. Параллельный update берёт
переданный pool и128vertex chunks, serial доступен явно. Пороги/выигрыш скорости
и scaling на реальных animated models пока не измерены; background builds
других агентов не изолированы. Новой FPS/GPU/performance оценки нет.

Обычный клиент ещё не вызывает rig kernel; это reusable CPU math/reference
и подготовка общего game/editor пути. Source adapter, animation evaluation,
GPU skinning и normals/tangents имеют отдельные критерии. CI проверяет численную
корректность, но не заменяет будущий workload profile или original visual proof.

## INT014 — material-world/character composition, 12 декабря 2026

Shared Renderer/pass/depth/fence сохраняет resident world и character index buffers;
composition не добавляет submissions/allocations, existing position writes прежние.
Root hardware:4characterbuffers668logical/672requested-allocationB, device allocation
counts10unlit/11Lambert, afterremove6/7; prospectiveold+candidate14/15. Failed candidate
7actualallocations1192B отличается от8prospective1344B. Material payload/actualbytes
раздельны: actual queried material sizes unavailable в G015, G016 следующий.
8captures/backend240324B<=452704B,24snapshot charges; independently replayed лишь
4exported summaries/16digests. Build/test wall timings в receipt не FPS/benchmarks.
Old-GPU1080p60FPS target остаётся непроверенным; Desktop terrain-grid-262d75e прежний.

## B2B2B / INT015 — bytes и границы измерений, 13 декабря 2026

B2B2B sourced154d6bc:1291ordinary/194no-default/fmt/Clippy25.79s/
release139.02s wall PASS; original2fresh157.65s test/165.40s wall.
INT015 sourceda9a6767/tree73001f62:1349ordinary/fmt/Clippy33.70s/release145s wall
PASS; C015 fresh2reports5316B в58.95s test. Это продолжительность конкретных
build/import checks, не game frame time, throughput benchmark или FPS comparison.
Cache37304B/SHAaac272d1 сохраняет прежние wire/numeric/owned/string budgets;
реальный RSS/allocator peak этим размером не ограничивается.

G016 root HW14phases/0newcaptures/query/validation0 и9affected+legacy PASS;
independent14saved=query/14lifecycle/14oldcount equalities подтверждают bookkeeping,
30summaries/180usage проверены. Resident material HW2256B unlit/2672B Lambert,
saved software1232/1616B; character/main/depth/readback исключены и не прибавлены
в выдуманный total. Bytes отражают successful requested allocations, не physical
residency/VRAM budget. Driver OOM/bind/map/device-loss/physical noncoherent branch
и FPS здесь не доказаны. [Exporter](reports/2026-12-13-character-export.json),
[INT15](reports/2026-12-13-integration-15.json). Desktop/old-GPU60FPS target прежние.
