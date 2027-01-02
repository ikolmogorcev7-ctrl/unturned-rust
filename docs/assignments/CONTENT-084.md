# CONTENT-084 · Аудит определений и чтение входов

База назначения содержит эту запись поверх a4f92440. Проверить SHA ведущего, чистый переход, окружение и пути.

Связать GUID с источником при разрешении. Один повтор проверки файла, включая MasterBundle, с отказом при изменении. Измерить обращения при 100 и 1000 определениях, сверить результат при обратном порядке. Объединить ограниченное чтение в Python, проверить длины, хеш и прежние результаты.

## Разрешённые файлы

- docs/agents/agent-2/STATUS.md
- docs/agents/agent-2/CONTENT-084.md
- crates/assets/src/registry.rs
- crates/assets/src/material_audit.rs
- crates/assets/src/material_audit/tests.rs
- crates/assets/src/registry/tests.rs
- tools/local-launch/item_audio.py
- tools/local-launch/item_world.py
- tools/local-launch/gameplay_rules.py
- tools/local-launch/bounded_input.py
- tools/local-launch/test_bounded_input.py

Проверить регрессии, оформление, Clippy, права и CI черновика. Передать ведущему без слияния.
