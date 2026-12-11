# CONTENT-010 — исходная rootBone и проверенная связь со скелетом

АРХИВ: выполнено и принято через PR21/INT010, source59415a2e.
Не запускать повторно; следующее назначение CONTENT-011.md.

НОВОЕ задание после принятого CONTENT009/PR19. Не повторять raw Mesh preflight
и не продолжать завершённый PR. Новый draft PR: `Task: CONTENT-010`.

Агент №2: `D:\UnturnedRust\worktrees\agent-2-content\unturned-rust`,
ветка `codex/agent-2-content`. Прочитать актуальные AGENTS/TASKS/DEPENDENCIES,
свою STATUS и CONTENT008-SDK/CONTENT009. Сохранить изменения; чистую ветку
обновить fetch + merge --ff-only origin/codex/native-foundation, содержащей
INT009 и это назначение. Без reset/rebase/force; сборки tools/dev.ps1 -Agent2,
все изменяемые данные только в собственном Agent2 runtime на D.

Цель — доказать фактическую renderer→rootBone связь установленного персонажа.
Public core0.6.3 reader class137 заканчивается после blend weights; у двух
выбранных renderer resources.assets:3516/3506 остаётся40байт из392. Это ещё
не доказательство layout tail. SDK Spine и mesh root_bone_name_hash не являются
заменой installed rootBone PPtr. Hips могут быть siblings Spine.

1. Сначала подтвердить matching Unity2022.3.62f3/format22/LE/platform19/class137
   layout по TypeTree или независимо закреплённому reader/type database.
   Сверить metadata old_type_hash/class/script context; не переносить бинарные
   offsets только из YAML/размера40. Sources/hashes/license/field map в notes.
2. Реализовать bounded callable tail reader через public Region/cursor на тех
   же immutable bytes. Проверять metadata, SHA, prefix/tail lengths, checked
   offsets/remaining/consumed bytes до чтения. Raw PPtr/AABB/flags сохранять
   отдельно; unknown layout возвращает Unsupported, без guessed defaults.
3. Новый metadata companion: renderer/source/layout identity, raw rootBone
   PPtr, фактические tail facts и статус resolved/authored_null/unresolved/
   unsupported. Resolve через существующий Reader/AssetCollection к exact
   Transform текущего graph/generation; проверить class/owner/scope/links.
   Запрещены name match, slot0 fallback и требование всех bones под rootBone.
4. Сохранить C008/C009 character/raw-preflight/geometry output побайтно.
   Companion не меняет legacy report/limitations молча. RootBone proof не
   означает native bind-space, pose evaluation или готовые игровые анимации.
5. Synthetic fixtures: truncation каждого участка, offset/size/overflow,
   wrong metadata/hash/class/layout, null/unresolved/wrong-class/out-of-scope,
   palette order≠DFS и hips вне subtree. Проверить отказ до decoder/callback.
   Два fresh original imports с новым prefix, одинаковые reports и неизменные
   источники, metadata-only receipt. Если layout bridge недоступен — точный
   provenance/dependency blocker вместо guessed parser.

Whitelist: character.rs только module/export, character/import.rs только
тонкая сборка companion, character/root_bone.rs и root_bone/,
assets/tests/original_character_bindings.rs, docs/agents/agent-2/.
Не менять raw_mesh/packed/frozen-source/pin guards, старые skin/animation
audits, shared DTO/cache/Cargo/CI, engine/renderer/audio/CLI. Если whitelist
недостаточен — точное предложение ведущему до расширения.

Проверки: fmt/Clippy workspace --all-targets --locked -Dwarnings, workspace
tests/no-default lib/release, source/layout tests и original repeat, ownership.
Steam/SDK read-only, оригинальные raw/numeric assets не в Git; Unity/CLR нет.
STATUS: exact base/head, sources/layout bridge, проверки/границы/следующий шаг.
Новый draft PR в foundation, самостоятельно не сливать; PR19 не переиспользовать.
