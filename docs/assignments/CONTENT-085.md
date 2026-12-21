# CONTENT-085 · Целостность входов при подготовке профилей

База назначения содержит эту запись после 47a703a7. Сверить полный SHA, чистый переход, окружение и пути.

- R4. Для импорта клипов, префабов и зависимостей разбирать те же байты, которые прошли проверку. Сохранить ограничения размеров до чтения, проверку GUID и прежние вызовы medical. Отдельная проверка замены источника после чтения.
- R5. В разборе DAT коллайдеров единообразно учесть метку UTF-8 в начале. Проверить исключение из набора и переопределение пути в первой строке при LF и CRLF. Хеш относится к исходным байтам.

## Разрешённые файлы

- docs/agents/agent-2/STATUS.md
- docs/agents/agent-2/CONTENT-085.md
- tools/local-launch/held_clips.py
- tools/local-launch/test_held_clips.py
- tools/local-launch/medical.py
- tools/local-launch/item_colliders.py
- tools/local-launch/test_item_colliders.py
- tools/local-launch/bounded_input.py
- tools/local-launch/test_bounded_input.py

Проверить автономные тесты Python, права и CI черновика. Передать ведущему без слияния. Содержимое игровых ресурсов в репозиторий не добавлять.
