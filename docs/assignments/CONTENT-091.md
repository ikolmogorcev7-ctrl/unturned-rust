# CONTENT-091 · Проверка одной серии кадров

В tools/qa/client_metrics.py подготовь функцию extract(report) для уже разобранного словаря окна и CLI python -B tools/qa/client_metrics.py report.json. Успех даёт JSON на stdout, при ошибке функции ValueError с указанием поля, у CLI код 2 и пояснение в stderr. Для CLI проверять повторные ключи, NaN, бесконечность, неверные типы и неполные данные. Текст протокола сверить с №1 до завершения кода.

Возвращай словарь с полями metrics, samples, driver. Словарь metrics содержит положительные числа tick_mean_ms, tick_p99_ms, gpu_mean_ms, gpu_p99_ms, frame_p99_ms, load_ms, peak_working_set_bytes, device_local_peak_bytes. В samples нужны только целые ticks, gpu, frames по числу измерений после прогрева. driver — список по локальным кучам в исходном порядке, в каждом объекте heap (индекс исходной кучи с нуля), samples и peak_observed_usage_bytes. Если опрос драйвера недоступен, обе величины null. Счётчик драйвера справочный. Не складывай разновременные максимумы разных куч.

Проверяй только однозначную серию mode=vulkan, один такт на кадр со старта на 0. Признак сценарного запуска camera_interpolation_enabled должен быть ровно false. Нужен отдельный отказ при true с теми же счётчиками. Прогрев 30, после него от 1000 до 65536 полных измерений. Сверь значения ticks, presented_frames, measured_frames, gpu_measured_frames, cpu.simulation_tick.count, а также count, dropped, approximate_percentiles, mean_ms, p50_ms, p95_ms, p99_ms и max_ms у трёх нужных сводок. Время берётся из cpu.simulation_tick_after_warmup, gpu_render и presentation. При 65536 замерах этих рядов полный cpu.simulation_tick.count уже равен 65566 и его процентили могут быть приближёнными, у трёх используемых рядов обязательно точные. Требуй полные положительные и конечные величины, упорядоченные процентили, отсутствие пропусков и переполнений ввода. Проверяй gpu_timing_requested, gpu_timing_active, gpu_timestamp_scope, дублирующие p99_frame_ms, average_gpu_ms и p99_gpu_ms. Отдельно отклоняй захват изображения capture != null либо character_world.png != null, включая случай одного заданного пути и второго пустого. Кодирование PNG в последнем кадре смешало бы измерение игры и запись снимка. Не принимать ошибки и предупреждения проверки графики, потери устройства, отказы выделения памяти, пропуски эффектов из-за лимита и ненулевой остаток выделений после освобождения.

RAM брать из process_memory.peak_working_set_bytes. Память локальных выделений Vulkan брать из gpu_allocations.device_local.peak_bytes. Проверить согласованность текущих объёмов с total и heaps, а также реальные границы пика. Поля cpu.simulation_tick_after_warmup, scene_load_ms (в результат load_ms) и gpu_allocations.device_local в этой базе появятся позже у №1. Пока нужны синтетические контрольные данные и отрицательные случаи, в том числе две локальные кучи с разными по времени пиками и большая нелокальная куча. Не принимай старый отчёт за полную серию.

## Разрешённые файлы

- docs/agents/agent-2/STATUS.md
- docs/agents/agent-2/CONTENT-091.md
- tools/qa/client_metrics.py
- tools/qa/test_client_metrics.py

Работай только после сообщения от №1 с полным SHA, через чистое обновление до него. Проверь окружение с Jobs 1 и права. Только стандартная библиотека Python. Синтетические проверки включить в обычный unittest discover из tools/qa, проверить также с -O. Не запускать Cargo, окно, GPU, реальные измерения или профили игры. Верни номер черновика PR в codex/native-foundation, полный SHA, проверки, границы и CI по точной отправленной версии. Не выполняй слияние.
