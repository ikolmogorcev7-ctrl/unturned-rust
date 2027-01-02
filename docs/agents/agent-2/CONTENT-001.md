# CONTENT-001: аудит зависимостей материалов Tutorial

Task: CONTENT-001. Владелец: Agent2. Передача ведущему — через draft PR
в `codex/native-foundation`; приёмку и объединение выполняет Agent1.

Аудит проходит от выбранных GUID definitions через prefab, дочерние
GameObject/Transform, mesh/filter/renderer и material к shader и texture slots.
Выборка соответствует объектам текущего preview Tutorial на участке 256×256 м.
В зафиксированной установке это `Camera_0`, `Ladder_Wood_0`, `Poster_0`,
`Table_Wood_0`, `Tank_Fuel_0`, `Tutorial_0`. Выбор определяется размещениями
и GUID, а не угадыванием имени файла. Terrain materials, анимации и поведение
компонентов не входят в этот срез; проверяются все авторские дочерние узлы,
без интерпретации runtime LOD visibility.

Реализация находится в `crates/assets/src/material_audit.rs`,
`material_audit/graph.rs` и `bundle/audit.rs`. Отчёт — самостоятельные
метаданные schema1, **не runtime DTO материалов и не native scene cache**.
Публичная scene schema2, preview colors/colliders и поведение renderer/physics
этой задачей не меняются.

## Запуск в выделенной рабочей копии

Команды выполняются из
`D:\UnturnedRust\worktrees\agent-2-content\unturned-rust`.
Обёртка создаёт отдельные каталоги Agent2 и задаёт его Cargo/target/temp.

```powershell
.\tools\dev.ps1 -Agent 2 -EnvironmentProbe
.\tools\dev.ps1 -Agent 2 -CargoArgs @(
    'run', '--release', '-p', 'native-assets', '--locked', '--',
    'audit-tutorial', 'D:\SteamLibrary\steamapps\common\Unturned',
    '--scratch', 'D:\UnturnedRust\agents\agent-2\temp',
    '--output', 'D:\UnturnedRust\agents\agent-2\outputs\tutorial-material-audit-w2.json',
    '--workers', '2',
    '--source-version', 'installed-version-unverified'
)
```

`installation` задаёт единственный корень оригинальных входов. `--scratch`
и родитель `--output` должны существовать вне этого корня. Выходной файл
должен быть новым: повторный запуск с тем же именем отклоняется. Для сравнения
workers 1/2/4 нужны разные имена файлов и одинаковые остальные аргументы.
CLI доступен с feature `import-bundles`, включённой у native-assets по умолчанию.

## Происхождение и смысл результата

`sources` содержит относительные пути, размеры и SHA-256 выбранных входов.
Они повторно хешируются перед публикацией; `sources_verified_unchanged`
относится к этому списку, а не к полной инвентаризации установки. Definition
сохраняет canonical GUID и хеш точного файла. Узел bundle имеет стабильный ID
из хеша bundle, serialized entry path и полного path ID; path ID записывается
строкой без потери точности i64. `object_sha256` — потоковый SHA-256 точного
serialized object; source hash также охватывает исходный bundle.

`source_version` объявляет вызывающий код, это не проверенная версия игры.
Unity version описывает формат сериализации. `sdk_revision` закреплён на
`c8f74c43e229e0510f246b17c0650c050ae0d203`, но сам по себе не доказывает
совпадение всего установленного контента с SDK. Права остаются
`not_assessed-local-audit-only-no-raw-assets`.

- `supported`: прочитаны поддерживаемые **метаданные** данного узла;
  это не подтверждение игрового или визуального паритета.
- `pending`: узел идентифицирован, но runtime semantics либо часть metadata
  ещё не интерпретированы. Так отмечены material/mesh/shader, LOD и другие
  компоненты вне этого среза; недоступное bounded TypeTree также явно pending.
- `unresolved`: ссылка/идентичность или чтение узла не разрешены; причина
  остаётся в diagnostics. Null texture slot сохраняется отдельно и не
  превращается в выдуманную текстуру.

Отчёт может содержать unresolved и diagnostics: наличие JSON не означает,
что все зависимости поддержаны. Missing, циклы и повторные ссылки имеют
воспроизводимые диагностики; общее использование одной зависимости не цикл.
Глобальное превышение бюджета завершает аудит ошибкой без публикации отчёта.

## Какие сведения сохранены

Material сохраняет списки floats/integers/colors и texture slots с UV scale/
offset, keywords, tags, render queue, disabled passes и размер неразобранного
хвоста. Дубли имён диагностируются и остаются отдельными записями. Non-finite
material values отклоняются, без замены на JSON null.

Shader сохраняет доступные declared properties/defaults и состояния passes:
cull, depth test/write/clip, offsets, alpha-to-mask и blend fields. Связка
`{name, val}` остаётся целой: например, `_ZWrite` требует material binding,
а его serialized `val` нельзя автоматически считать итоговым состоянием.
Defaults, variants, порядок passes и runtime equivalence остаются pending.
Normal/specular/smoothness/alpha channel meanings не выводятся из одного
имени свойства или texture slot. Наличие `_BumpMap` не доказывает его
воспроизведение нативным renderer.

Mesh сохраняет vertex count и channel descriptors, включая dimension для
position/normal/tangent/color/UV0. Compressed/streamed payload не декодируется.
Texture сохраняет доступные размеры, format, mip/color-space и sampler
metadata. Геометрия, RGBA и shader programs в отчёт не экспортируются.

## Бюджеты и повторяемость

| Участок | Текущая граница |
| --- | --- |
| Workers | 1–64; CLI по умолчанию 2 |
| Граф | 4096 уникальных узлов; 32768 авторских references до dedup |
| Facts всего графа | 4 MiB сериализованного JSON, включая пунктуацию |
| Один source file / исходный bundle | 512 MiB; хеширование буфером 64 KiB |
| Один serialized object | 16 MiB; хеширование буфером 64 KiB |
| Material reader | 1 MiB object; строка 4096 bytes; строки суммарно 64 KiB; array 4096 |
| TypeTree одного узла | depth 64; 100000 values; array 50000; строка 4096 bytes |
| TypeTree bytes | byte array 8 MiB; typeless 16 MiB; materialized tree 16 MiB |
| Shader metadata | 64 subshaders; 64 passes/subshader; 256 declared properties |
| Shader state walk | depth 20; порог 1024 facts; array 256; без молчаливого усечения |
| Публикуемый отчёт | 8 MiB; атомарная публикация без перезаписи |

Существующий BundleReader дополнительно ограничивает распакованный bundle
2 GiB на scratch-диске и LZMA dictionary 64 MiB. Resolver definitions имеет
границы 100000 entries, 20000 definition files, 1 MiB на definition и 64 MiB
суммарного текста. Эти лимиты не являются обещанием поддержки ресурса любого
такого размера или общим лимитом RSS процесса.

Граф использует ограниченный Rayon pool: отсортированный frontier читается
порциями не больше числа workers, результаты объединяются в порядке ID.
Уникальный ID читается один раз; nodes/references/diagnostics сортируются.
Workers и elapsed time не входят в manifest, поэтому scheduling не меняет
его байты. Фактические проверки одинакового JSON при 1/2/4 workers и прочие
результаты — см. [STATUS.md](STATUS.md).

## Источники, лицензии и следующие зависимости

Steam/SDK и проверенные native cache доступны только для чтения. Traversal,
symlink/reparse paths, запись внутрь source root и существующий output
отклоняются. Отчёт сначала пишется во временный файл рядом с output,
синхронизируется и публикуется без замены существующего файла. Новый отчёт
остаётся в собственном runtime Agent2; публикация пользовательского cache
принадлежит ведущему. Локальные original assets, manifests и отчёты не входят
в Git; наличие исходника не означает разрешения на распространение, notices
SDK сохраняются.

Результат подготавливает `DATA-001`: ведущий задаёт общий material/channel
контракт, версию, миграцию и бюджеты runtime/editor. После этого и отдельного
назначения возможен `GPU-002` с проверкой исходных shader semantics и pixel
fixtures. Workshop inventory/resolution — очередь `CONTENT-002`, запуск
только после назначения Agent1; загрузка, подписки и обещание полной
совместимости модов в CONTENT-001 не входят. Проверки, exact commits,
локальные границы и CI — см. [STATUS.md](STATUS.md).
