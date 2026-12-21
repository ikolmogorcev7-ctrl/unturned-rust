# CONTENT-004: инвентаризация звуков движения

Task: CONTENT-004. Агент №2, 10 декабря 2026.
Назначенная база: `312907a4835d21d66b2e7f8920ed298fb2896589010c576fa422509fe5247fbb`.
SDK revision: `c8f74c43e229e0510f246b17c0650c050ae0d203`.
Точные SDK paths, строки и 14 source hashes — в [CONTENT-004-SDK.md](CONTENT-004-SDK.md).
Source validation head: `3e6094197cfd9ea07740a38ef988ee7840df05d3a0b683be2bdd0049f7fb21db`.
Итоговые проверки — в [STATUS.md](STATUS.md) и [metadata receipt](CONTENT-004.json).
Exact final head/CI — в новом [draft PR9](https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/9).

## Область и запуск

`native-assets audit-movement-audio` читает только выбранную официальную
установку: `Bundles/MasterBundle.dat`, непосредственные `.asset` в
`Bundles/Assets/PhysicsMaterials`, выбранный `Bundles/Effects/General/Bones/Bones.dat`
и `Bundles/core.masterbundle` поколения 6.
Цепочка: physics material → GUID fallback → первый объявленный AudioDefs key
`FootstepWalk` / `FootstepRun` / `BipedLand` → MasterBundleReference владельца
привязки → проверенный `SDG.Unturned.OneShotAudioDefinition` → PPtr clips →
AudioClip → логический resource, offset и length внутри выбранного контейнера.
Дополнительно PlayerLife.onLanded→breakLegs→BonesRef проверяется отдельным
bounded prefab→GameObject/Transform→AudioSource→AudioClip authoring audit.
Связанные injury clips не превращаются в обычный BipedLand или jump sound.
Fallback не продолжается после найденного ключа с пустой либо неразрешимой
ссылкой. Отсутствие key, явно пустая ссылка и пустой clips — разные состояния.
Дубликаты, циклы, пропуски и неподдержанные формы получают явные diagnostics.

Это offline audit и минимальная проверка декодирования. Runtime playback,
audio backend/events, Workshop, extensions/load order и полный звуковой
каталог игры остаются следующими срезами. Отдельная штатная jump-ветка SDK
меняет velocity/stamina без прямой audio reference; это узкое отрицательное
доказательство для данного пути, не утверждение обо всех эффектах прыжка.

Запускать из назначенной рабочей копии через собственный wrapper агента №2.
Он размещает Cargo/target/temp/cache/outputs на D; общий build.ps1 не используется.

```powershell
Set-Location 'D:\UnturnedRust\worktrees\agent-2-content\unturned-rust'
.\tools\dev.ps1 -Agent 2 -EnvironmentProbe
.\tools\dev.ps1 -Agent 2 -CargoArgs @(
    'run','--release','-p','native-assets','--locked','--',
    'audit-movement-audio',
    'D:\SteamLibrary\steamapps\common\Unturned',
    '--scratch','D:\UnturnedRust\agents\agent-2\temp',
    '--output','D:\UnturnedRust\agents\agent-2\outputs\content-004-review.json',
    '--source-version','local-installation-audit-v1',
    '--decode-one','--strict'
)
```

`installation` — позиционный аргумент, без `--installation`. `--scratch` и
`--output` обязательны и находятся вне installation. Output должен быть новым;
для повторного запуска выбрать другое имя. `--source-version` — метка вызывающего,
а не доказательство версии/владения; default `installed-version-unverified`.
Без `--decode-one` выполняется только inventory. С ним — максимум 8 попыток в
детерминированном порядке, до первого успешного decode. Число попыток записывается
в отчёт. `--strict` даёт неуспешный exit при наличии blockers; сохранённый отчёт
остаётся доступен для разбора. Команда доступна с feature `import-bundles`,
включённой у CLI по умолчанию.

## Отчёт и защита источников

Metadata-only JSON schema 1 отделён от runtime cache/scene DTO. Он сохраняет
surface GUID/name, владельца binding и fallback, definition/script/clip identities,
AudioClip load type, preload/background/legacy3D flags, raw compression format,
rate/channels/bits/duration/subsound, resource path/range и encoded frames.
Все логические serialized/resource identities принадлежат единственному
top-level `container`: относительный путь, размер и SHA-256 исходного core.
У definition, MonoScript и clip дополнительно свои serialized file, decimal
pathID, classID, object size и SHA-256 именно object bytes. Отдельно считаются
encoded payload SHA-256 и, после decode, SHA-256 только PCM без WAV header.
Hash контейнера не подменяет hashes объектов и payload.

Resource и external audio PPtr используют собственный `logical_index`:
безопасный точный логический путь с ASCII case-insensitive сравнением имеет
приоритет; иначе разрешён только один basename. Дубликаты/неоднозначность и
traversal отвергаются. `archive:/` — логический префикс, не путь к файлу ОС.
Проверяются class 114/115/83, имя и namespace MonoScript, ненулевые ссылки и
checked offset+length внутри resource. Внешние файлы по resource path не открываются.

Source/output/scratch guards отвергают symlink/reparse traversal, выход из
выбранного корня, output внутри установки и перезапись. Исходные текстовые bytes
сверяются с fingerprint перед разбором; источники повторно хешируются перед
публикацией отчёта, а перечень PhysicsMaterials повторно сравнивается.
JSON ограничен 4 MiB и публикуется create-new через временный файл.
Исходная установка не изменяется. UnityFS временно распаковывается в private
scratch; декодированный PCM остаётся исключительно в памяти и на диск не пишется.
Полные runtime отчёты, encoded audio, raw PCM, контейнеры и SDK source payload в Git
не добавляются. Компактная CONTENT-004.json содержит только проверочные метаданные,
source hashes и ссылки. Наличие локальной установки не устанавливает права на её контент;
`rights_status` остаётся `not_assessed-local-audit-only`.

## Бюджеты и смысл статусов

| Участок | Ограничение до соответствующей работы |
| --- | --- |
| Discovery и текст | Не более 256 entries; 1–128 surface `.asset`; 64 KiB на MasterBundle/surface metadata; 4 MiB суммарно на surface bytes |
| Граф | До 128 разных OneShot definitions; fallback chain до 128; clips array до 128 на definition; до 1024 разных AudioClip |
| Object / TypeTree | Object ≤64 KiB до hash/read; depth 16, values 4096, array 128, string 1024 bytes, byte/typeless arrays 4096 bytes, materialized data 256 KiB |
| Encoded audio | Payload 1 byte–4 MiB на clip; суммарно до 64 MiB hashed payload ranges |
| Decode scope | Один FSB subsound, selector 0; mono/stereo; 8000–96000 Hz; конечная положительная duration ≤10 секунд; не более 128 metadata/WAV chunks |
| PCM | Консервативная оценка FSB до codec probe; exact WAV output ≤8 MiB до reserve, затем bounded writer; максимум 8 попыток до первого успеха |
| Общий BundleReader | Core input ≤512 MiB; decoded scratch ≤2 GiB; LZMA dictionary ≤64 MiB; serialized entry ≤256 MiB с отдельными bounded metadata/index readers |

Это logical/work budgets, не точная граница RSS. Порядок surface/binding/target
детерминирован; payload hash читается потоково. Cheap `inspect` читает заголовки
без создания codec state. Native decoder вызывается только после preflight;
после записи сверяются count, rate/channels/duration с допуском 1 ms + 1 sample,
полнота frames и finite samples. Float PCM проверяется до преобразования,
которое иначе могло бы скрыть NaN. Report не содержит массивов samples.

`metadata_verified` означает совпадение Unity metadata с encoded header,
без утверждения об успешном декодировании каждого клипа. `decode_verified`
подтверждает конкретный PCM audit. `metadata_blocked`, `metadata_mismatch`,
`selector_unsupported`, `codec_unsupported`, `codec_or_payload_blocked` и
`decode_blocked` сохраняют ошибку и не становятся ready. Неизвестный codec,
отсутствующий Vorbis setup CRC, malformed bank либо выход за бюджет дают явную
ошибку. Поддержанные входы этого reader — single-subsound FSB5 и PCM RIFF/WAVE;
перечень native codecs не является доказательством полного codec parity игры.

## Первый реальный прогон v1

Первый source run Agent2: strict PASS, 26 sources, 24 surfaces, 72 bindings
(64 `authored_reference` + 8 `no_authored_definition`), 29 definitions,
366 clips, 0 blockers. Все клипы — FSB5 Vorbis / 48000 Hz / mono / load_type 0;
payload ranges суммарно 1292544 bytes, durations 0.15075–1.1353958333333334 s.
У Alien/Flesh отсутствуют все три movement bindings; у MetalBase — Walk/Run.
Эти восемь отсутствий сохранены без придуманного звука и не равны missing refs.

Успешно декодирован `footstep_grass_walk_06`: 12078 frames, 0.251625 s,
signed PCM16 LE, 24156 PCM bytes, finite samples, peak_abs 0.61260986328125.

| Provenance v1 | Значение |
| --- | --- |
| Core SHA-256 | `a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf` |
| Logical serialized file / pathID | `CAB-13bab8a01683773dc7e9ece82d58bc7a` / `-1024115594077431163` |
| Object SHA-256 | `d9f6834eb4907af26dc70d2be702c4226e8ee9deefda98892dc7cf86d9c9570f` |
| Resource offset / length | `11210848` / `2176` bytes |
| Encoded payload SHA-256 | `6a9bc5cfebc2efd8484037bd5dbf5f51097fba8c66556bd87fc961f288d6e33b` |
| PCM SHA-256 | `9d4c3be6eb232c31e9b76b368491ba98b573c6d16a69b3c8d5b61f71d805a7f0` |

Финальные strict v4/v5 дополнительно включают BonesRef:27sources,24surfaces,
72bindings,29OneShot definitions,1effect prefab/AudioSource,367AudioClips,0blockers.
Bone AudioClip `Bones`:Vorbis48000Hz/stereo,21888frames/0.456s,
CompressedInMemory; offset10534656/7008bytes, payloadSHA256
`5a0c928352943d905af94f9f33b678940ee676f0cd7793b4d0a48bfe38aa7c9d`.
Метаданные Bones проверены; единственный минимальный decode остаётся grasswalk06.
Общий encoded payload1299552bytes. SourceOneShotAudio key у Bones.dat отсутствует;
добавление такого ключа потребует отдельного audited AudioReference traversal.

Два полных отчёта побайтно воспроизводимы по длине877208bytes и SHA-256
`d68d73e5978556ac7cddf19cb9ba437c18e11f2bade70a386ba98b299a0708c6`.
Они находятся в own Agent2 outputs как content-004-movement-audio-v4.json/v5.json;
source_version=installed-version-unverified, --decode-one --strict. Все27source
hashes перепроверены, core и прежний validated schema2 cache не изменены.
Конкретные identities/object/payload/PCM hashes и источники — CONTENT-004.json.

## Зависимости и проверки

Металлические поверхности имеют исходные шаги: `Metal_Static` → MetalLow_Walk/
MetalLow_Run, `Metal_Dynamic` → MetalHigh_Walk/MetalHigh_Run; `Metal_Slip`
наследует шаги Metal_High. Отсутствие Walk/Run у отдельного MetalBase не означает
отсутствие металлических шагов. MetalBase задаёт BipedLand, который наследуют
оба варианта. Эти различия сохранены в bindings и проверяются отдельной
synthetic регрессией.

В оригинальных OneShot definitions сохранены clip slots:MetalHigh_Run20,
MetalHigh_Walk10,MetalLow_Run27,MetalLow_Walk16. Их AudioClip ссылки входят
в общий inventory, а не заменяются клипом grasswalk, выбранным для minimal decode.

`m_LoadType` сохранён и как raw integer, и как проверенное имя:0DecompressOnLoad,
1CompressedInMemory,2Streaming; unknown остаётся unmapped. Основание:
[Unity2022.3 AudioClipLoadType](https://docs.unity3d.com/2022.3/Documentation/ScriptReference/AudioClipLoadType.html)
и [UnityCsReference2022.3](https://github.com/Unity-Technologies/UnityCsReference/blob/2022.3/Modules/Audio/Public/ScriptBindings/Audio.bindings.cs).
Отдельный resource-файл не означает Streaming playback. В проверенном срезе
load_type=0; background/preload и legacy3D сохранены отдельно.

Cargo manifests/lockfile не менялись; native decoder уже присутствует в
`unity-rs-core = 0.6.3`. Unity/CLR, FSB native library и внешние codec processes
не запускаются. Проверенные installed dependency manifests:

| Существующая dependency | Лицензия / заявленный MSRV |
| --- | --- |
| unity-rs-core 0.6.3 | MIT / Rust 1.88 |
| lewton 0.10.2 | MIT OR Apache-2.0 / rust-version не объявлен |
| ruopus 0.1.2 | MIT / Rust 1.85 |
| symphonia, symphonia-core, symphonia-bundle-mp3 0.6.1 | MPL-2.0 / Rust 1.85 |

FSB Vorbis setup-header constants происходят из fsbex 0.3.0; используется MIT
option, copyright 2023 astral4. Сохранять поставляемый unity-rs-core
`FSB_VORBIS_NOTICE.md` вместе с относящимися third-party notices при дистрибуции.
Заявленный dependency MSRV не заменяет проверку workspace на Rust 1.88.

Synthetic scope: missing/duplicate/null refs и fallback/cycles; strict resource
и external PPtr aliases; malformed counts/offsets/RIFF/FSB; multisubsound и
unknown codecs; input/output/duration caps; float NaN/Inf; generated PCM frame
counts/hash; source/output/reparse guards. Fixtures генерируются тестами и не
содержат оригинальные звуки. На source validation head прошли fmt,
Clippy-Dwarnings,400workspace ordinary invocations (24 reused modules), release,
85no-default assets library и26ownership policy cases. CONTENT-004 добавляет
29Windows unit tests +1CLI test; Unix дополнительно проверяет source symlink.
Полный original audit повторён дважды с одинаковым hash. Final PR CI включает
Windows/Ubuntu/Vulkan/MSRV1.88; exact head и его статус записаны в PR9.
GPU/playback/performance parity этим этапом не проверены.
