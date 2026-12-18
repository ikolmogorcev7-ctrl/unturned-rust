# Передача Unturned Rust новому ведущему · 13 декабря 2026

## Состояние Git

- Основная рабочая копия — `D:\UnturnedRust\repo`. Ветка передачи `codex/native-foundation`,
  удалённая ветка `origin/codex/native-foundation`, основной [draft PR №1](https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/1).
  До оформления этой записи рабочая копия была чистой, локальный и удалённый HEAD совпадали
  на `a258d7f5389f00caf1fda4df5133a76968660493dbeb421d29912393effc7d5d`.
  Контрольная точка передачи — коммит, добавивший этот файл. Его идентификатор можно получить
  командой `git log -1 --format=%H -- docs/reports/2026-12-13-lead-handoff.md`.
- На момент остановки проверок HEAD был `3843083828d9951fd411a670fcc3a9319259c4e8551264301552bf56de3c5fc1`,
  дерево `c9c9b35b86f15e8f99dba96c23c0e3c7b394c6a09289e7b71f9a28cfeb43f88b`,
  рабочая копия была чистой. Этот HEAD сохранён в локальной ветке `codex/int017-candidate`.
  Кандидат собран на исходной базе передачи в порядке PR №35, затем PR №34.
  Промежуточный коммит после №35 — `5bdc9075d17cdc52373b76205cf6af02ac75dadd31b05c14f2d521e7edb0314f`.
  Приёмка INT017 остаётся открытой.
- Последняя принятая реализация диагностики персонажа — B2B2C, `f1e48df3261e720ca14f0b1986dfd62e15848ece27aadbb9b67713ba0cae9ab6`.
  Обычный клиент дважды прочитал кэш с явно указанными узлами `0,0` и обработал
  два меша по 464 и 188 вершин. JSON совпали побайтно, по 2008 байт.
  [Отчёт CPU](2026-12-13-character-cpu.json).
- Автопродолжение прежнего ведущего приостановлено. Чат `01a25012-9aa3-7eb2-93aa-aaa269253beb`,
  автоматизация `2826ecaa-2140-4b62-a4d5-783dd0f7cd5b`, состояние `PAUSED`.

## CONTENT-017 · агент №2

Чат `01a25e0f-4bd0-7ac2-920a-20c2cb19b329` завершил работу. Ветка
`codex/agent-2-content` на `0183cbc186dca1c466e9ff73e67c09af37910f78146f83cf91e330d467bab302`
чистая и совпадает с удалённой. Рабочая копия `D:\UnturnedRust\worktrees\agent-2-content\unturned-rust`.
Ведущий повторил 27 тестов и получил два побайтно совпадающих отчёта по 4888 байт.
В зафиксированном prefab SDK для Third уровень LOD0 связан с renderer `13700004` и `Model_0`,
уровень LOD1 — с renderer `13700000` и `Model_1`. Связь между этим порядком и индексом меша в
кэше, а также выбор LOD во время игры, остаются открытыми.
Отчёт ведущего `D:\UnturnedRust\agents\agent-1\outputs\pr34-root-c017-0183cbc1\receipt.json`.
[Открытый draft PR №34](https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/34) ·
[CI 4/4](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/49049995709).

## GPU-018 · агент №3

Чат `01a25e0f-d9e5-7b73-b9cb-97cc367c85f5` завершил работу. Ветка
`codex/agent-3-renderer` на `7a1bb45f9093bbc2a9570490ee7b33ad4b4189f3716e354f6c15efd2e4fd6f7c`
чистая и совпадает с удалённой. Рабочая копия `D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust`.
Ведущий проверил исправления пути вывода и счётчика потерь при очистке ресурсов.
RTX 5060 Ti и SwiftShader дали по одному успешному прогону с двумя синтетическими мешами,
кадром 160 × 120, 54/54 контрольными пикселями и нулём ошибок, предупреждений
и потерь при очистке. Артефакты агента лежат в `D:\UnturnedRust\agents\agent-3\outputs\gpu018\readmission`.
В `D:\UnturnedRust\agents\agent-1\outputs` сохранены `gpu018-pr35-independent-review.md`
и `int017-review-g018-fix.md`.
[Открытый draft PR №35](https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/35) ·
[CI 4/4](https://github.com/ikolmogorcev7-ctrl/unturned-rust/actions/runs/49056272750).

## Следующая работа ведущего

1. На сохранённом кандидате разобраться с аппаратным запуском
   `camera::character_framing::gpu_tests::captures_two_meshes`. Он скомпилировался
   и завершился на `ERROR_INCOMPATIBLE_DRIVER` в `gpu_tests.rs:444`, результат 0/1,
   PNG отсутствует. Журнал `D:\UnturnedRust\agents\agent-1\outputs\int017-combined-hardware.log`.
   Сверить параметры выбора драйвера Vulkan и слоёв с успешным `hardware.log` и результатами
   из каталога агента №3. В упавшем процессе были очищены `VK_DRIVER_FILES`, `VK_ICD_FILENAMES`
   и `VK_ADD_DRIVER_FILES`. Причина ошибки пока не установлена.
2. Повторить целевой тест через обёртку ведущего с аппаратным Vulkan и валидацией.
   Успешный прогон даёт 54/54 контрольных пикселей и ноль ошибок, предупреждений
   и потерь при очистке. На совмещённом кандидате ещё предстоят форматирование, Clippy,
   workspace-тесты и release-сборка. Перед приёмкой собрать оба проверенных HEAD поверх
   актуальной `codex/native-foundation` и сверить итоговое дерево и CI.
3. После закрытия INT017 остаётся B2B2D. Текущее состояние — подготовленный локальный
   черновик. Для первого прогона планом выбран меш с индексом `0`, явные узлы `0,0`,
   ожидаемая геометрия 464 вершины и 1464 индекса. Предстоит связать CLI с рендером,
   проверить итоговые счётчики Vulkan и сопоставить полученный PNG с независимым расчётом
   силуэта. Подтверждённого PNG по входному кэшу персонажа пока нет. Анимация и управление
   персонажем остаются отдельными задачами.

```powershell
.\tools\dev.ps1 -Agent 1 -Gpu -VulkanLayerPath 'D:/UnturnedRust/session/work/validation/nightly-16a0af0' -CargoArgs @(
    'test', '--locked', '-p', 'native-client', '--bin', 'native-client',
    'camera::character_framing::gpu_tests::captures_two_meshes', '--', '--ignored', '--exact'
)
```

## Локальные материалы и пользовательский запуск

| Материал | Место |
| --- | --- |
| Журналы и черновики ведущего | `D:\UnturnedRust\agents\agent-1\outputs`. `b2b2c-next-original-frame-plan.md`, `b2b2d-cpu.patch`, `b2b2d-capture-source`, `b2b2d_png_oracle.py`, `b2b2d_oracle_mesh.py`. Патч прошёл `git apply --check` на локальном кандидате и остался файлом вне Git. Черновик захвата ожидает сборки. |
| CPU-отчёты и кэш | `b2b2c-original-a.json` и `b2b2c-original-b.json` в каталоге отчётов ведущего. Кэш `D:\UnturnedRust\agents\agent-1\cache\character-export-b2b2b-v1.bin`, 37 304 байта, SHA-256 `aac272d1c4bc62186a4f5e8eaee85837503dcb07835d1fbabd17773fcfb81145`. |
| Локальные зависимости | SDK `D:\UnturnedRust\session\work\u3-sdk` и установка Steam `D:\SteamLibrary\steamapps\common\Unturned` доступны для чтения. `tools/dev.ps1` назначает каждому агенту отдельные каталоги сборки, кэшей и вывода. |
| Кэши проверенной сборки | `D:\UnturnedRust\cache\tutorial-surface-fixes-v1.native-scene.json` и `D:\UnturnedRust\cache\movement-contacts-d4dad7e`. |
| Проверенная сборка | `D:\UnturnedRust\releases\terrain-grid-262d75e`. Хеши `native-client.exe`, `native-launcher.exe`, `BUILD.json` и команды запуска сверены с [отчётом сборки](2026-12-11-terrain-grid.json). |
| Пользовательский запуск | `C:\Users\User\Desktop\Запустить прототип.cmd` вызывает `D:\UnturnedRust\play-tutorial.cmd`. |

[Контрольные записи](../PROGRESS.md) · [Очередь разработки](../TASKS.md) · [Восстановление окружения](../DEPENDENCIES.md).
