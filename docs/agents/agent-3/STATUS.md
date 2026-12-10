# Агент №3: GPU-006

Task: GPU-006
Owner: Agent3
Status: PR/review — локальные проверки завершены, ожидает приёмки ведущим
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
Base: 9a5df976b537f85134ccd24a8a04381cdac7034b3989902367ba1b1a18fed46a
Implementation head: ce9600c8639414ffaf5e59244807c2bcebecbb3679e98dd08219629f7e6f8c0e
PR base: codex/native-foundation; новый draft с Task: GPU-006

## Начало и результат

Checkout был чистым на a22ce4ad; незавершённых изменений не было. PR8 проверен
как merged. Разрешённый ff-only успешен до 9a5df97. Актуальные инструкции,
«Пятая волна», контракт и журнал прочитаны. EnvironmentProbe подтвердил Agent3 на D.

Template native.synthetic.opaque-unlit-base-color version2 поддерживает
прямоугольные RGBA8 и явно заданный sampler из общего DTO: nearest/linear
min/mag, none/nearest/linear mip, Repeat/Clamp/Mirror по U/V, signed mip bias и AF.
Version1 сохраняет квадратные текстуры, фиксированный sampler и старый путь
построения/загрузки mip. Legacy renderer и WGSL также сохранены.

Группировка учитывает dimensions, encoding и весь sampler. Копии одного source
с разным sampling учитываются отдельно. Base cap 32 MiB и resource cap 64
сохранены. Для all-v1 mip cap прежний: 44 739 243 bytes; для v2/mixed — 64 MiB
с точным суммированием, включая NPOT/1×N. Геометрия и draw/index order прежние.

Все hardware limits проверяются до первого image allocation. Неподдержанные
AF/bias/filter получают диагностику без fallback/clamp. AF>1 требует Linear
min/mag. Request, configured maximum и device limits видимы через stats.
Review выявило ошибку maxLOD0 при разных min/mag без mip: для v2 исправлено
на NEAREST mip/maxLOD0.25, v1 state сохранена. Оба независимых review без blockers.

## Проверки

Через свою tools/dev.ps1 -Agent 3: fmt, workspace Clippy all-targets -D warnings,
workspace tests и release workspace build — PASS. 517 ordinary invocations,
включая 60 reused module tests. 20 новых CPU functions: 9 rect mips, 10 v2 plan
и один независимый oracle. Проверены 108 typed combinations и негативные случаи.
Layout-only 1×8388608 = 67 108 860 bytes без payload allocation; это не GPU extent
support claim. Legal DTO stress: 64 sampler copies 16×8192 = 44 826 368 mip bytes.

Все GPU-запуски через dev.ps1 -Agent 3 -Gpu, Khronos nightly-16a0af0 + sync validation:
- Полный debug GPU suite: 10 functions PASS, включая GPU-003/GPU-004 и 16 прежних
  Tutorial/culling RGBA comparisons. Ручной geometry benchmark не запускался.
- V2 debug и release: по 34 patches × 4 phases, каждый patch 3×3 pixels.
  Initial/repeated/recreate/resize 640×360→360×640; 4×2/3×5/1×7, оба encodings,
  wrap/bilinear/min/mag/mip/bias/alpha. Target B8G8R8A8_SRGB; RGB tolerance 2,
  alpha tolerance 1; максимальная измеренная ошибка 1.
- 28 ресурсов, 1288 logical texture bytes, 2720 vertex bytes, 816 index bytes,
  34 draws. Поколения ресурсов стабильны; фактический transfer counter 1 на
  ресурс, geometry upload 1. Validation errors 0, включая destroy.
- AF проверен отдельно на constant-image invariants: requested/configured 2,
  enabled device limit 16, bias limit 15. Exact AF footprint не утверждается.

Release Tutorial побайтно совпал с принятым GPU-003 frozen baseline. PNG SHA256:
0e41e5580a07be24c703c12379a651ccc91a48ef75ecd417791c8cf17aa58eb9.
Static vertices 98658, geometry upload1/dynamic0, textures7×512²/10mips/AF8 и
validation0 прежние. Cache SHA a7232e7e0946bf18a8ce8fcb681b855520acf2c176d0ec23c94a4b4a1074c771.
Original PNG/payload остаются только в runtime. Main/CLI, Cargo/CI, shared
cache/DTO, build.rs и legacy scene.wgsl не менялись. Ownership PASS.

## Передача и границы

GPU-006.md описывает контракт; GPU-006.json содержит результаты обоих builds.
Последний notes commit также уточняет один устаревший комментарий format query;
исполняемый код указан implementation head выше. Exact final head/CI фиксируются
в новом draft PR. Самостоятельного слияния нет; приёмка и интеграция у ведущего.

Это synthetic calibration. Logical bytes не включают Vulkan padding/driver
allocations; total VRAM/peak RAM/FPS преимущества не измерялись и не заявлены.
GPU-005 original shader/lighting остаётся отдельной задачей после audited inputs,
includes/packing и original golden evidence.
