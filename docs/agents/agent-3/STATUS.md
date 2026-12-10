# Агент №3: GPU-008

Task: GPU-008
Owner: Agent3
Status: PR/review — source audit и локальные audit checks завершены
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
Base: 633777bbb0f7cfc1c2f7e03bb9f77a616d40ce71313b2960cd7699d08f2cde5e
Source/reference checkpoint: 1f9efa01d145495cc37b52e931df71a5dc4d0b378eaf80541ed030e501364311
Evidence head: b305f5a0b0e3ef0d677edee9001962e9ba4e1d59d2156585068243cb52939cde
PR: https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/14 (draft, Task: GPU-008)
PR base: codex/native-foundation; точный final head/checks — в PR14

## Результат — 11 декабря 2026

PR13 merged проверен через GitHub. Чистая ветка обновлена fetch + ff-only
с daa313cb до633777b; checkpoint присутствует. Новые инструкции прочитаны;
EnvironmentProbe подтвердил изолированный Agent3 runtime на D.

[GPU-008.md](GPU-008.md) — отчёт, availability matrix, concrete next contract.
[GPU-008.json](GPU-008.json) — машинная контрольная запись проверок/ограничений.
Matching official Unity2022.3.62f3 shader ZIP найден, скачан и хеширован:
outerSHAe2f98242, innerSHAc2f5d4a2, MIT notice сохранён. Источники и ZIP в
Agent3 cache на D; в Git только notes/hashes/helpers/authored references/notice.
Повторно проверены19original source files,7materials/2shaders/6textures;
metadata repeat SHA2b285d41. 11SDK blobs и2wrapper pairs проверены.

verify.ps1:29numeric cases/20size+SHAchecks PASS; max error1.1102230246251565e-16.
ReferencesOnly PASS. Root повторил metadata/helper/wrapper checks и rejection
неверного snapshot. Независимый review references и пяти reports без blockers,
24relative links существуют. Итоговый scope/CI точного head фиксируется в PR.
Локальный ownership check: PASS14paths. Создан новый draftPR14, PR13 не переиспользован.
Сначала audit helpers выявили ошибки Math.Min overload, comma precedence и
предположение об одинаковых RTstates; всё исправлено до успешных повторов.

Original compiled variant, normal packing witness, effective defaults приNull,
per-use color/sampling resolution, runtime lighting/SH и original golden ещё
missing. Opaque Standard alpha1 и BRDF1 Disney diffuse отделены от Lambert.
Предложение ведущему использует existing MaterialScene; camera уже runtime input.

Локальные Cargo fmt/Clippy/test/release, GPU/Vulkan/readback/frozen capture и
performance в GPU008 НЕ запускались: production пути не изменялись. Принятые
GPU007/INT006 checks не записаны как свежие проверки GPU008. CI — отдельно по
точному PR head. GPU005/original Standard parity остаётся следующей задачей.

Отклонение: sparse SDK Git подкачивал missing objects в существующий SDK .git
на D (объём не измерен), tracked files/HEAD не менялись. Финальный helper
использует --no-lazy-fetch. Unity ZIP/распаковка только в Agent3 cache.
Editor не устанавливался, игра не запускалась. Production WGSL/pipeline/main/
Cargo/CI/shared DTO/cache не менялись; PR самостоятельно не сливается.
