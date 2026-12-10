# CONTENT-002: локальная инвентаризация Workshop

Task: CONTENT-002. Владелец: Agent2. База назначения:
`8c4e8d38ea879714e4e1533f17493ca058d355e3c5cc1fd6ee7a8dbb4a67f149`.
Изменения передаются ведущему новым draft PR в `codex/native-foundation`.
Exact head, проверки и их ограничения — в [STATUS.md](STATUS.md).

Это отдельный metadata-only CLI/library срез: локальные файлы → заявленные
идентичности → подтверждённые ссылки → детерминированный отчёт schema1.
Используются `workshop.rs`, `workshop/metadata.rs`, `workshop/resolve.rs`,
общие `source.rs`, `source_io.rs` и `dependency_graph.rs`. Сохранён прежний
`material_audit::graph` re-export. Native scene schema2, runtime mod loading,
renderer/physics, launcher и общая совместимость модов этим этапом не меняются.

## Запуск

Из `D:\UnturnedRust\worktrees\agent-2-content\unturned-rust`:

```powershell
.\tools\dev.ps1 -Agent 2 -EnvironmentProbe
.\tools\dev.ps1 -Agent 2 -CargoArgs @(
    'run', '--release', '-p', 'native-assets', '--locked', '--',
    'workshop', 'D:\SteamLibrary\steamapps\workshop\content\304930',
    '--source-kind', 'workshop',
    '--source-version', 'local-snapshot-unverified',
    '--workers', '2',
    '--output', 'D:\UnturnedRust\agents\agent-2\outputs\workshop-inventory-w2.json',
    '--strict'
)
```

Корень передаётся явно. `--source-kind workshop` обязателен; другая декларация
отклоняется. `--source-version` необязателен, при наличии содержит 1–256 bytes
и остаётся заявлением вызывающего кода. Workers: 1–64, по умолчанию 2.
Выходной файл обязателен, должен быть новым и находиться вне source root;
его родитель уже должен существовать. Для повторов/сравнения workers нужны
разные имена output. Scratch и Steam API не используются.

`--strict` меняет код завершения для отсутствующего корня, present_no_packages,
конфликтов, unresolved nodes и обнаруженных циклов. При таких диагностируемых
ошибках отчёт сначала сохраняется. Обычный pending не считается strict error.
Fatal I/O/work-budget/publication error не публикует частичный результат.
Пустой существующий root отмечается `empty`; отсутствие — `not_found`.

На контрольной точке стандартный root
`D:\SteamLibrary\steamapps\workshop\content\304930` **отсутствовал**.
Реальные пакеты не загружались и их совместимость не проверялась. Код
проверяется на synthetic packages; результаты — в [STATUS.md](STATUS.md).

## Что идентифицируется и разрешается

Только непосредственные дочерние каталоги с десятичным ненулевым u64 именем
становятся package candidates. ID нормализуется в десятичную строку без
потери точности после 2^53. Например, разные написания одного числа могут
дать конфликт, а не два независимых published IDs. Остальные root entries
диагностируются, зависимости из них не угадываются.

Числовой каталог и `app_id: "304930"` означают выбранное назначение отчёта,
**не** доказательство Steam installation/subscription, авторства или прав.
SDK получает настоящий published ID/path через Steam install info; этот
инвентаризатор его не запрашивает. `identity_evidence` прямо сохраняет
caller-selected root/source-kind и unverified numeric-directory candidate.

Definition reader различает текст SDK DAT и SDKv2 `Metadata`/`Asset`:
canonical GUID берётся из `Metadata.GUID` либо legacy root GUID; тип — из
`Metadata.Type` либо body Type; optional ID — u16. Нулевой/malformed/missing
GUID definition не заменяется новым. Parser diagnostics, включая duplicate
keys, видимы как unresolved; восстановленные значения после диагностик не
регистрируются как identities/dependencies. Binary DAT и Unity YAML имеют
отдельные pending kinds. DAT без asset identity/type может быть localization
или иной config и не получает выдуманный GUID.

Тип пакета определяется по точным root marker names в порядке SDK:
`Map.meta`, `Localization.meta`, `Object.meta`, `Item.meta`, `Vehicle.meta`.
Отсутствие marker оставляет тип unknown. Только для `Map.meta` и **ровно одного**
дочернего map directory с `Level.dat` интерпретируется его `Config.json`.
Проверяется расположение/наличие Level.dat, не полная валидность его binary
формата. Любой другой JSON только fingerprinted, без поиска произвольных GUID.

Поддерживаемые ссылки ограничены исходниками SDK:

| Контекст | Поля и смысл |
| --- | --- |
| Проверенный map Config.json | `RequiredWorkshopFileIds`: array ненулевых u64 JSON integers; `Asset.GUID`: LevelAsset reference; optional `Version`: строка до 256 bytes |
| `SDG.Unturned.LandscapeMaterialAsset` | `Foliage`, `Christmas_Redirect`, `Halloween_Redirect`, `AprilFools_Redirect` |
| `SDG.Framework.Foliage.FoliageObjectInfoAsset` | `Object` |
| Известный typed DAT reference | Scalar GUID либо dictionary `{ GUID ... }`; посторонние GUID-looking поля не сканируются |
| `MasterBundle.dat` | `Asset_Bundle_Name`, `Asset_Prefix`, generation 2–6 из `Master_Bundle_Version`, иначе `Asset_Bundle_Version`, иначе SDK default 2 |

У map Asset без GUID используется unassigned default; корректный Guid.Empty
в reference означает null и не создаёт missing asset. Guid.Empty в identity
самого definition недопустим. JSON `Asset: null` отдельно отмечается pending:
GUID dependency не выводится, nullable conversion SDK value-type не объявлена
проверенной. Непустой некорректный GUID — unresolved. JSON RequiredWorkshop IDs
не принимают отрицательные/дробные/нулевые значения или строки вместо integer.
Повторные JSON имена с ASCII case folding выявляются до использования данных.

MasterBundle file target строится относительно **каталога его config** внутри
пакета; обратные separators нормализуются. Локальный lookup использует ASCII
case folding и отказывает при нескольких case variants. Он проверяет наличие
файла, но не декодирует bundle и не доказывает, что в нём есть нужный asset.
Definition `Master_Bundle_Override`, `Bundle_Override_Path` и другие bundle
claims пока только facts/pending. Общее разрешение nearest master bundle,
ContentReference `{Name, Path}` и MasterBundleReference `{MasterBundle, AssetPath}`
не выдаётся за реализованное. В MasterBundle.dat не придумывается общий список
Workshop dependencies из неизвестного поля `Dependencies`.

Resolver индексирует все candidates до lookup. Duplicate item ID/GUID не
получает победителя по порядку файлов, hash или workers. Missing references
сохраняются как unresolved nodes с явным отсутствием source/hash evidence;
общая зависимость нескольких owners не является циклом. Наличие directory
без valid definitions не считается подтверждением SDK AssetOrigin availability.

## Что остаётся неизвестным

Steam child dependencies/collection children, subscriptions и
`compatibility_version` имеют `not_queried_unknown`. Локальный map `Version`
и master bundle generation — разные claims, ни один не заменяет Steam
`compatibility_version` key-value tag. Отсутствие локального declarations
не доказывает, что у Steam item нет зависимостей.

Owner whitelist `AssetBundleCustomData.ownerWorkshopFileId/ownerWorkshopFileIds`
не прочитан: `rights_status = not_assessed_owner_whitelist_not_read`.
Это ограничение владельца, не список зависимостей. Bundle не декодируется,
защита/права не обходятся. DLL/EXE не загружаются и не выполняются. Анимации,
звук, модели, остальные typed references, игровые механики и runtime loading
остаются pending; это не приёмка совместимости произвольного Workshop-контента.

## Fingerprints, воспроизводимость и I/O

Каждый обычный файл хешируется потоково SHA-256 буфером 64 KiB; отчёт хранит
только относительный путь, длину и digest. Package fingerprint — SHA-256 с
меткой `workshop-package-fingerprint-v1` и отсортированными JSON tuples
`(relative_path, byte_length, file_sha256)`, а не hash одного masterbundle.
Декларация версии остаётся отдельно от content fingerprint. Original raw
assets, mesh/RGBA/program bytes и локальные manifests не экспортируются в Git.

До завершения повторяются discovery (package/file/child-directory set) и
хеширование файлов. `sources_verified_unchanged` относится к выбранным sources;
при отсутствии sources это null, а не доказанная проверка пустой установки.
Сортируются discovery, IDs, references и diagnostics. Rayon читает порциями
не больше workers; результаты объединяются в порядке входов. Workers/time не
сериализуются, поэтому scheduling не меняет байты report при одинаковых inputs.

Input/output parents и relative references проверяются на traversal,
symlink/reparse, выход за root и неоднозначные separators/streams. Root может
отсутствовать: проверяются существующие ancestors, сам source root не создаётся.
Output вне root проверяется до чтения контента и перед публикацией. Bounded
writer пишет временный файл рядом с output, flush/sync и persist_noclobber
не заменяют существующий файл. Это защита обычной локальной инвентаризации,
а не обещание sandbox для конкурентно изменяемого недоверенного filesystem.

## Текущие бюджеты

| Участок | Default limit |
| --- | --- |
| Discovery | 256 packages; 4096 files; 65536 directory entries; relative path 1024 bytes |
| File hashing | 512 MiB/file; 2 GiB суммарно по выбранным package files |
| Один metadata input | 1 MiB; выбранные DAT fields/metadata path 4096 bytes; map Version 256 bytes |
| DAT parser | depth 64; 65536 tokens; 32768 nodes; 64 diagnostics |
| Полный map JSON tree | depth 64; 32768 values; 4096 entries/array/object; strings/keys 4096 bytes; 64 duplicate diagnostics |
| Retained metadata до graph construction | Суммарно 4 MiB: encoded Node плюс field/target strings reference lists; проверка после каждого результата bounded batch |
| Authored metadata dependencies | 32768 item/GUID/file references до graph construction |
| Workshop graph | 8192 nodes; 32768 edges до dedup; 4 MiB encoded facts |
| Publication | 8 MiB с ограничением во время записи |

Неинтерпретируемые DAT fields ограничены общим input/node budget; граница
4096 bytes относится к явно читаемым strings, а в JSON — ко всем strings/keys.

4 MiB retained accounting — граница представления данных, не точное измерение
RSS: worker batch временно держит результаты чтения, есть allocations и индексы.
Graph отдельно учитывает package-to-file edges и synthetic missing nodes.
Превышения не устраняются усечением списка зависимостей. Фактические проверки
workers1/2/4, conflicts/shared/missing/cycles, root/output guards и unchanged
inputs, команды fmt/Clippy/tests/release/CI — см. [STATUS.md](STATUS.md).

## Пиннутые источники и происхождение

Все ссылки ниже относятся к U3 SDK
`c8f74c43e229e0510f246b17c0650c050ae0d203`; SHA-256 рассчитан по точным
`git show` blob bytes, без преобразования переводов строк. Полные исходные
пути имеют prefix `Assets/Runtime/Assembly-CSharp/Unturned/`.

| Источник и проверенный участок | SHA-256 |
| --- | --- |
| [Level/LevelInfo.cs:41,106,145](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Level/LevelInfo.cs#L32-L149): Asset, Version, RequiredWorkshopFileIds; dependency availability:438–453 | `9775be85884474e437c4d452f405d9c3b03ad63ad109ea533e36dec11ec8e992` |
| [Level/Level.cs:909–973](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Level/Level.cs#L909-L973): Level.dat marker и JSON deserialization | `d4976d570fa62cf88ec92c5b4d4c5f14fa78b5f3b4f84043ffbe18a2041234cc` |
| [Tools/WorkshopTool.cs:9–20,111–144](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Tools/WorkshopTool.cs#L9-L20): package markers и nested map layout | `8cc99c552c5eb451c359929a3b1689067e220e5dab2cbe5e2b2fc1b2ab67d169` |
| [Bundles/AssetReference.cs:23,61–79](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/AssetReference.cs#L23-L79): GUID property, scalar/dictionary parsing | `61691afc2e9c050a48d0bae0f8996989878152ad2621b3f7b3664d4d93b75718` |
| [Bundles/MasterBundleConfig.cs:21–51](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/MasterBundleConfig.cs#L21-L51): name/prefix/generation precedence | `7d5a09674f79e19c27e2364e05d3e276756c648e31f12c96b5a21b7ca016d5be` |
| [Bundles/LandscapeMaterialAsset.cs:142–156](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/LandscapeMaterialAsset.cs#L142-L156): typed GUIDs и ContentReference distinction | `a1713206dc159cd409648a44a566255315aee260729b8239a19e72a12b1484b1` |
| [Bundles/ContentReference.cs:63–104](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ContentReference.cs#L63-L104): Name/Path | `2c2682bbff508b35a289a24eb717df797054636023b18af2754424f6edf0b0a0` |
| [Bundles/MasterBundleReference.cs:25–63](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/MasterBundleReference.cs#L25-L63): MasterBundle/AssetPath | `ab73ea33dd504c098cce493f37d2b9fd6f739ff17700e974f07b677d7f973643` |
| [Bundles/DedicatedUGC.cs:248,385–396](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/DedicatedUGC.cs#L385-L396): children требуют Steam query | `3d49ceae3753c303147311be79e75c03a063c38b8d5c05f4cfd06adff6c0dfbc` |

Дополнительный typed field подтверждён
[FoliageObjectInfoAsset.cs:110](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Framework/Foliage/FoliageObjectInfoAsset.cs#L110).
Ownership constraints:
[AssetBundleCustomData.cs](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/ModHooks/AssetBundleCustomData.cs).
Steam compatibility tag:
[TempSteamworksWorkshop.cs:53,103–126](https://github.com/smartlydressedgames/u3-sdk/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Provider/Services/TempSteamworksWorkshop.cs#L53).
Метаданные не дают права на распространение оригинальных ресурсов; SDK notices
сохраняются. Runtime import, разрешение дополнительных typed fields, данные
реально установленных пакетов и визуальная/поведенческая совместимость требуют
следующих назначенных подэтапов и отдельной приёмки ведущим.

Дополнения итоговой проверки CONTENT-002: JSON lookup известных полей выполняется
с ASCII case folding; неоднозначные дубликаты блокируют восстановленные значения.
Хеширование ограничено размером каждого файла из начального discovery, чтобы
concurrent Steam update не расширял общий бюджет чтения. Полный список conflict
candidates хранится один раз; короткие diagnostics не разрастаются квадратично.
GUID resolution проверяет identity и локальную достижимость, не эмулирует
AssetReference<T> runtime class casting/наследование произвольных mod types.

Case-ambiguous file diagnostics также не повторяют полный список candidates;
все варианты доступны через source paths. Unix regression проверяет отказ
выбрать один из двух файлов, различающихся только регистром.
