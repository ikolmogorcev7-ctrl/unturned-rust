ВЫПОЛНЕНО: CONTENT-008 принято ведущим через PR17. Повторно не выполнять.
Следующее поручение имеет отдельный ID и файл CONTENT-009.md.
Текст ниже сохранён как историческое задание.

Ты — агент №2 проекта Unturned Rust. Задание: CONTENT-008 — ограниченный
импорт и аудит исходных данных оригинального персонажа: скелет, skinning,
анимационные входы. Это подготовка следующего игрового этапа; ведущий параллельно
подключает шаги/приземление и effective surface context.

Работай в `D:\UnturnedRust\worktrees\agent-2-content\unturned-rust`, ветка
`codex/agent-2-content`. Сохрани свои изменения и проверь чистоту. Прочитай
AGENTS, TASKS, ARCHITECTURE, ROADMAP, DEPENDENCIES, PROGRESS и свой STATUS.
Согласованная база — актуальная `origin/codex/native-foundation`, содержащая
934e69f и новый coordination checkpoint CONTENT008/GPU009. Синхронизируй чистую
ветку через `git fetch origin`, затем `git merge --ff-only origin/codex/native-foundation`.
Без reset/rebase/force. После EnvironmentProbe используй только
`tools/dev.ps1 -Agent 2`; все build/cache/temp/outputs — в собственном runtime на D.

1. Найди точные identities оригинального body/clothing rig и связанного animator
   через установленный Unturned и pinned SDK c8f74c43e229e0510f246b17c0650c050ae0d203.
   Для первого slice выбери не более двух skinned meshes и двух animation clips.
   Фиксируй selection/provenance, без подмены оригинала тестовой моделью.
2. Реализуй отдельный bounded callable audit/import API: ordered bone hierarchy,
   Transform identities, bind poses, bone indices/weights и vertex counts;
   animation references/тип кривых/сжатие/частота/длина. Сохраняй raw evidence и
   missing/unsupported явно. Не выдавай имена clips за декодированные анимации.
3. Предложи ведущему минимальный общий DTO для скелета/skin/animation, учитывая
   native отражение Z, space/bind transforms, reload и будущий редактор. Общую
   cache-схему сам не меняй. Сначала доказательства небольшого slice.
4. Добавь meaningful synthetic tests на identities/joins, циклы/родителей,
   неверные индексы/weights/matrices, budgets до чтения/размножения и unknown
   compressed data. Original opt-in должен повторяться и сохранять источники.

Границы: твои assets/dat модули и `docs/agents/agent-2/`. Для новых модулей
разрешены тонкие exports в assets/lib.rs и bundle.rs; ведущий их параллельно
не меняет. Не трогай cache/, audio_inventory/, surface_import/effective.rs,
client/engine/launcher/Cargo/CI/общие docs; не меняй C007 API/report meanings.
Source установка `D:\SteamLibrary\steamapps\common\Unturned` только читается.
Не устанавливай Unity. SDK читать без автоматического lazy-fetch; недостающий
exact blob получай отдельно в свой cache на D с hash, не меняя общий SDK.
Оригинальные meshes/clips/textures/raw dumps не коммитить.

После проверки: новый draft PR в `codex/native-foundation`, отдельная строка
`Task: CONTENT-008`. Не переиспользуй PR15 и не сливай самостоятельно. STATUS:
base/head, exact команды и фактические результаты, fingerprints/границы/блокеры,
dependency proposal. Все неизменённые прежние тесты не выдавай за свежий proof.
