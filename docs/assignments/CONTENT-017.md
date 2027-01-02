# CONTENT-017 — Уровни детализации тела Third в исходном prefab

**Завершено.** PR №34 принят в [INT017](../reports/2026-12-13-integration-17.json). Не выдавать повторно.


Task: CONTENT-017

Исполнитель — агент №2 в существующем чате и checkout ветки `codex/agent-2-content`. INT016 принят через `bbf5a09feeb8a7e8b98cb00c5fb5c2044e6b07b53e58d9d9f804f14288be3ddf`. Рабочую базу этого назначения (полный SHA публикации контракта и прав) сообщает ведущий после CI. Сначала сверить AGENTS, CONTRIBUTING, TASKS, PROGRESS, свой STATUS, clean checkout, ветку и точный SHA. Запустить `tools/dev.ps1 -Agent 2 -EnvironmentProbe`, затем только clean ff-only на уже доступный SHA. При расхождении сообщить ведущему; без fetch/lazy-fetch, reset, rebase или force. [Отчёт INT016](../reports/2026-12-13-integration-16.json).

Разрешить строки LODGroup зафиксированного Player_Client.prefab до разных class137 renderer и external Mesh. Исполняемая проверка связывает класс, владельца и fileID, выдаёт компактное доказательство и обнаруживает подмену. Результат нужен ведущему для явного выбора одного диагностического меша. Критерии приёмки, входы и границы доказательства заданы в [контракте CONTENT-017](../contracts/THIRD_BODY_LOD_SOURCE_V1.md).

## Разрешённые файлы

- `docs/agents/agent-2/STATUS.md`
- `docs/agents/agent-2/CONTENT-017.md`
- `docs/agents/agent-2/content017/verify-lods.js`
- `docs/agents/agent-2/content017/verify-lods.test.js`
- `docs/agents/agent-2/content017/witness.json`

Это source-only задание. В Git публикуются исполняемая проверка, тесты, метаданные и собственные записи. Исполняемый клиент, импортёр, общий SDK, cache, shared DTO и прежние отчёты закрыты. Общие CI/Cargo/ownership-файлы, ветки и файлы других участников закрыты. SDK/Steam только для чтения. Все изменяемые пути — собственный D runtime.

## Проверки и передача

Запустить тесты checker, выполнить два fresh source-прогона и независимую сверку, как указано в контракте. На этом ПК запуск тестов из checkout: `& 'C:/Program Files (x86)/Brackets/node.exe' docs/agents/agent-2/content017/verify-lods.test.js`. Этим Node ранее проверяли квитанции GPU-016, все нужные модули встроены. Изменений Rust нет. Обязательные PR CI проходят на опубликованном head. Выполнить ownership tests и проверку полного PR diff по точному base/head. В свой STATUS и checkpoint записать команды, результаты, SHA, источники, ограничения и что осталось для ведущего. Создать новый draft PR в `codex/native-foundation` с отдельной строкой `Task: CONTENT-017`. Старые PR32/33 закрыты. Не сливать PR. Ведущий проверяет и объединяет после CI. Проверки на разработке, на head PR и последующую проверку интеграции указывать раздельно.
