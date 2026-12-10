# Agent 2 — CONTENT-007

Task: CONTENT-007
Owner: Agent 2
Status: local validation complete; draft PR ready for lead acceptance
Branch: `codex/agent-2-content`
Assigned/ff-only base: `633777bbb0f7cfc1c2f7e03bb9f77a616d40ce71313b2960cd7699d08f2cde5e`
Production code: `0f1595e1d06838ccba29a666404dd3d96d84a7536e14e751ba9b6865cd3b3d4c`
Final tests: `0b4d972231eae02fa48243b86d4d0589a720a6bad499f43fa7ea5fe5a7e46d89`
New draft PR: <https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/15>
Exact final head and final-head CI: recorded in PR15 after final notes commit.

Начальный checkout чистый; git fetch origin и разрешённый ff-only выполнены,
633777b подтверждён. Прочитаны AGENTS/PROGRESS/DEPENDENCIES/TASKS и прежнийSTATUS.
CONTENT-006 принят через PR12, он не переиспользован. Без reset/rebase/force.
Сборки/тесты только tools/dev.ps1 -Agent2, собственные каталоги на D, Steam read-only.

Новый отдельный prefab witness: имена, orderedchildren/components, полный class/
identity/object hash inventory, owner/reverse links, Rigidbody states. Истинное
absence требует полного подтверждённого inventory; broken/null/duplicate/
unsupported/owner mismatch оставляет Unknown. Accepted collider membership и
sourcecount/identity/range/order проверяются. ColliderSurface/ColliderQuery и
C006report прежние. SDK repair/region/clutter/rubble/effectivehittransform не
вычисляются, runtime externalparent не угадывается. Root-only RBremoval и
семантика source DAT задокументированы. Sections lookup по имени проверен
отдельным тестом с порядком Section_7 перед Section_0 без перенумерации.

Originalv1 PASS75.71s с C006 byte regression и fresh legacy import;
v2 repeat PASS22.16s. 6prefabs/47placements/7bindings/18nodes/49components,
20sources/0reader-blockers; у всех18inventoryполные, class54отсутствует.
Root source scope не равен полной runtime-input completeness. Raw missingDAT
и неприменённый runtime context сохранены явно. Object hash work4926bytes.
Reportsv1/v2 byte-identical239126bytes:
SHA256 `2d330ce4d6d664c2fbb25c38c11f22d19ba7eaf0e0489d2b4683a8d542f3882a`.
C006report3579508bytes сохранил SHA256 `b87e7d04ad97f4355edcd74b2c0830353b6156ced3daee364ce7560e42ad8153`.
Fresh legacy38789304bytes сохранил SHA256 `a7232e7e0946bf18a8ce8fcb681b855520acf2c176d0ec23c94a4b4a1074c771`.

Проверки: targeted29PASS, дополнительная Sectionsregression PASS в finalworkspace;
всего30новых unit tests. Final fmt/Clippy PASS, workspace691PASS/22ignored/0fail,
releaseworkspace PASS, no-default assets lib120PASS. Ownershippolicy37cases PASS;
finalpaths после notes commit. Original harness отдельно ignored в ordinaryCI,
запущен явно на локальной установке. Code-head CI48572051487 4/4SUCCESS; exact final GitHubCI/head фиксируются в PR15.

Checkpoint1:282cf84 source witness/reader/parser/synthetic cases, initial29PASS.
Checkpoint2:0f1595e Clippy style guard, productionfreeze, originalv1/v2 PASS.
Checkpoint3:0b4d972 namedSections regression; finalworkspace/Clippy PASS.
Contract: [CONTENT-007.md](CONTENT-007.md); SDK: [CONTENT-007-SDK.md](CONTENT-007-SDK.md);
metadata receipt: [CONTENT-007.json](CONTENT-007.json).

Budgets explicit: graph8MiB и отдельный cache8MiB, финальный envelope checked;
это serialized/work limits, не RSS. Неизвестные classes вне auditedsubset
сохраняются Unsupported. Raw assets/SDK payload/PCM в Git нет. Audio/cache/engine/
client/Cargo/CI не менялись, dependencies не добавлены. Следующий шаг — приёмка
конкретного head PR15 ведущим и его runtime-context adapter. Самостоятельно
PR не сливать.
