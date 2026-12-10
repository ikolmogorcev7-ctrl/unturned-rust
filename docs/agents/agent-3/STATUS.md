# Агент №3: GPU-009

Task: GPU-009
Owner: Agent3
Status: в работе — source review и independent fixtures готовы, Rust checks идут
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
Base: 58f7bf7b5e1a3b274475b69a9151ce8644723edadd54b9a315d7e4e78ef031a7
Head: implementation checkpoint (точный commit будет указан в следующей записи)

## Контрольная запись — 11 декабря 2026

Чистая ветка773d53a обновлена разрешёнными fetch+ff-only до58f7bf7;
934e69f ancestry PASS, coordination CONTENT008/GPU009 прочитан. PR14 merged
подтверждён GitHub; новая задача не продолжает PR14. EnvironmentProbe PASS,
весь runtime Agent3 на D. SDK Git/новые downloads/Unity/игра не использовались.

Test-only renderer/brdf_reference реализует выбранный high linear SpecularSetup/
BRDF1/GGX/approxSmith/nonSwitch/highlightsON slice с explicit indirect diffuse0+
value, indirect specular0 и alpha1. 20tracefields; nohalf/f32emulation, noDTOcopy.
Production renderer.rs получает только cfg(test) module с path attribute.

28independent Decimal28 fixtures/952tracecomponents, abs+rel tolerances2e-10.
PS independent default PASS28/952/hash5,error0 regeneration; это НЕ измеренная
Rust-vs-fixtures ошибка. Rust8tests готовы, compilation/test результаты ещё pending.
Source review Rust APPROVE, 8include hashes/branches/limits закреплены в
[gpu009/SOURCE_MANIFEST.md](gpu009/SOURCE_MANIFEST.md). BRDF SHAabed4236a788bf9a6e8ac05abf7206f32901e45f49059af2f4480a629b950054.

Первый fmt обнаружил отсутствие явных module paths при reused renderer entrypoint;
добавлены path attributes, wrapper fmt после исправления PASS. Значения fixtures
и формулы не подгонялись. Release workspace build выполняется, остальные code
checks будут записаны после завершения. Непроведённые проверки не объявлены PASS.

Далее: Rust-vs-independent comparison/negative cases/GPU008 projections, Clippy/
fmt/release/CPU regressions, scope, новый draft PR с Task: GPU-009. GPU/golden/
performance не запускались. Необходимы отдельные root-owned GPU contract,
installed variant/defaults/sampling/color/runtime light inputs; GPU005 открыт.
