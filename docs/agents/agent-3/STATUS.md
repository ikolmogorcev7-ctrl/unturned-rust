# Агент №3: GPU-009

Task: GPU-009
Owner: Agent3
Status: PR/review — реализация и локальные CPU checks завершены
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
Base: 58f7bf7b5e1a3b274475b69a9151ce8644723edadd54b9a315d7e4e78ef031a7
Head (проверенный implementation): 0950b42aa0a4d9560a6ae77b3be0eb10caafd2eb4095029ec96181b2a0c0dea6
Проверенный report head: 49f6b30fe1fb1fc0efc90cc62585d9e8f44f27c039984dc3da1ca402afcb88b9
Последующие commits — только notes/handoff; точный final head/checks фиксируются в PR16.
PR: https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/16 (новый draft, Task: GPU-009)
PR base: codex/native-foundation; при создании d4dad7efc5658cc28c75d5e60b3ff98052e1dc95565ca42a891c43f63c259da7
Local checks относятся к assigned base58f7bf7; root audio base продвинулся отдельно.

## Результат — 11 декабря 2026

Чистая773d53a обновлена fetch+ff-only до58f7bf7, ancestry934e69f и coordination
CONTENT008/GPU009 PASS. PR14 merged подтверждён, EnvironmentProbe PASS; Agent3
runtime на D. SDK Git/downloads/Unity/игра в GPU009 не использовались.

[GPU-009.md](GPU-009.md) — отчёт/команды/границы/следующий контракт;
[GPU-009.json](GPU-009.json) — машинная запись результатов.
Test-only high linear SpecularSetup/BRDF1/GGX/approxSmith/nonSwitch/highlightsON
oracle,20tracefields; explicit indirect diffuse и indirect specular0/opaquealpha1.
Renderer.rs только3строки cfg(test)+path+mod; production paths прежние.

PASS: fmt, workspace/all-target Clippy -Dwarnings, release workspace;
8unique Rust functions×2testentrypoints (16invocations),28independentcases/
952terms каждый. Max absolute error4.54747350886464119e-13 (grazing-both/visibility),
max tolerance fraction4.17815382446247519e-5; abs+rel tolerance2e-10 each:
abs(actual-expected)<=2e-10+2e-10*abs(expected). Это f64 math, не GPU pixel tolerance.
66nonfinite/15unit/38range reject,26validboundaries,9GPU008projections PASS.
Client bin136passed/4ignored; workspace libs449passed/3ignored =585unit invocations.
Independent Decimal28 helper PASS28/952/5sourcehash,error0regeneration; corrupted
input/expected rejected. Independent final review APPROVE, ownership9paths и
40policy regressions PASS; final scope10paths PASS, CI отдельно по точному PR head.

Exact sources2022.3.62f3/rev96770f904ca7;8include SHA вgpu009/SOURCE_MANIFEST.
BRDF SHA256 abed4236a788bf9a6e8ac05abf7206f32901e45f49059af2f4480a629b950054
Utils SHA256 933ebc67abe331d2120397b50323af034a2c8324db91505bbba140d4245f1dcc
Git LF fixturesSHA b07a0babf2c81b6eae43a9f974da7aa454f270e76a6fb4c86cdaf042a801cb87
MIT notice изGPU008 сохранён, raw sources толькоAgent3 cache наD.

NOT RUN: local unfiltered workspace integration/CLI (main не запускался), ignored
GPU/Vulkan/readback/frozenTutorial/originalgame/golden/performance/halfemulation.
Первый fmt требовал explicit module paths (renderer переиспользуется test target);
исправлено до compilation/tests. IndependentPS собственныеdevelopmenterrors
записаны вREFERENCE_METHOD. Expected/tolerance не подгонялись подRust.

Следующие inputs: root-owned controlledGPUbranch/linearinputs/readback/tolerance;
installed exactpass/variant/macros дляoriginalmapping; verifiedpayload/defaults/
sampling/color (activeNullOcclusionMap), worldbasis/lightinguniformconversion/
ambientSH и reproduciblegolden. Camera уже runtimeinput, sharedDTOкопии нет.
Никакихproduction WGSL/pipeline/scene/build.rs/main/Cargo/CI/sharedDTO/cache
changes. GPU005 не закрыт; новыйdraftPR самостоятельно не сливается.
