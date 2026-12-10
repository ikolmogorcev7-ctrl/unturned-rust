# Агент №3: GPU-008

Task: GPU-008
Owner: Agent3
Status: в работе — matching source и численные references проверены
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
Base: 633777bbb0f7cfc1c2f7e03bb9f77a616d40ce71313b2960cd7699d08f2cde5e
PR base: codex/native-foundation; будет новый draft с Task: GPU-008

## Контрольная запись — 11 декабря 2026

PR13 merged подтверждён через GitHub. Чистая ветка обновлена fetch + ff-only
с daa313cb до633777b; checkpoint присутствует. Прочитаны обновлённые AGENTS,
TASKS, PROGRESS, DEPENDENCIES, MATERIAL_CONTRACT и правила проекта.
EnvironmentProbe подтвердил изолированный Agent3 runtime на D.

Найден и скачан официальный shader ZIP именно Unity2022.3.62f3/revision96770f904ca7.
Outer SHAe2f98242, innerSHAc2f5d4a2, MIT notice сохранён. Источники и ZIP только
в Agent3 cache на D; в Git metadata/хэши/авторские synthetic references.
Source receipt и анализ — [gpu008/SOURCE_ANALYSIS.md](gpu008/SOURCE_ANALYSIS.md).
Скрипт verify.ps1 проверил29численных случаев и20file size/SHA256;
max absolute error1.1102230246251565e-16. Независимый review повторил эти проверки.

Сначала verifier выявил две ошибки собственного PowerShell helper: выбор
integer overload Math.Min и приоритет comma при array/multiply. Исправлены;
последующие full и ReferencesOnly запуски PASS. Это не production/GPU bugs.

Установленный core повторно сверяется с source snapshot. Formula availability
не доказывает runtime BRDF/quality/packing/light uniforms. Original golden,
Vulkan/GPU проверки и Cargo suite в GPU008 пока не запускались: renderer/DTO
не меняются. Результаты GPU007 — отдельная принятая история в GPU-007.md/json.

Далее: завершить installed material/SDK lighting evidence matrix, минимальный
контракт ведущему, провести итоговое review и открыть новый draft PR.
Production WGSL/pipeline/main/Cargo/CI/shared DTO/cache не изменяются.
