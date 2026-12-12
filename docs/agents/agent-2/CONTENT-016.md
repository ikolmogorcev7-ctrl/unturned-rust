# CONTENT-016 — face0 Texture0 metadata и inline mip0

Task: CONTENT-016

Owner Agent2; branch `codex/agent-2-content`.
Exact assigned base `dfa40aa8eb27681a26316360c2ed96c704ccda53635e5d6c047b9f016e7e2624`.
Startup clean, old exact head `9c07dd9f72b5f3e3a8994828853c4b65f04c80194f84b5716d756d231d02de8c` verified;
supplied object present, clean ff-only exact SHA PASS. No fetch/lazy-fetch/prune/gc/reset/rebase/force/model/settings/other-checkout changes.
C015/PR31 independently verified merged `da9a6767` through INT015, not repeated/reused.
Read current AGENTS/CONTRIBUTING/TASKS/PROGRESS/DEPENDENCIES/ARCHITECTURE/ownSTATUS,
[assignment](../../assignments/CONTENT-016.md) and full [FACE0_TEXTURE0_SOURCE_V1](../../contracts/FACE0_TEXTURE0_SOURCE_V1.md).

## Callable result and scope

Existing `import-bundles` feature, namespace `bundle::character::face_resources::texture0`:

- `audit_original_face0_texture0_metadata(&Path,&Path)` returns privately constructed metadata with `report()/identity()/requests()`.
- `read_original_face0_texture0(&Path,&Path)` always repeats fresh discovery/admission; result exposes `width()/height()/rgba8()/report()`.
- Optional `write_original_face0_texture0_metadata` uses existing bounded create-new streaming publication outside installation.

No Deserialize/source proof constructor, mutable public fields, clone-pixels getter or metadata argument to pixel API.
Both C015 chains/raw occurrences/outcomes remain in report. EmissionMissing/closure=false does not become runtime null/default texel.
Offline source metadata/pixels only: no HumanClothes completion, native/cache admission, instance/frame/pose/render parity,
sampler/encoding/gamma/AF/LOD/mip-limit/default interpretation. No source shader acquisition or new dependency/decoder.

Whitelist respected: NEW texture0.rs/texture0/**; parent face_resources.rs **exactly one** `pub mod texture0;` line;
own STATUS/CONTENT-016/content016. All C015 source/config/fixtures/tests/notes/receipts, character.rs, helpers,
source_io/frozen_source/rig_source/cache/engine/client/Cargo/lock/CI/common docs unchanged.

## Same-source pipeline and bounds

Existing root/scratch/config/core fingerprint checks; only Bundles/MasterBundle.dat and core.masterbundle, no scans/sidecars.
C015 `source::open` once and `inspect` on SAME immutable collection; both chains freshly read. Re-resolve raw PPtr,
rehash full target identity in SAME collection, then verify every config/core/class142/occurrence/target pin from contract.
Fixed pathID or metadata/JSON is not authority. All old C015 caps/admissions remain, including basename rejection before index,
aggregate frozen256MiB, class142 transient64MiB, no resource index/materialization in RAM.

Selected object class28/≤16KiB before TypeTree/TextureReader. Embedded selected tree≤512nodes/depth32/raw+resolved names32KiB
before dynamic read. Unique exact ordered Object paths, duplicate/missing/kind/width refusal; GLTextureSettings24/StreamingInfo−1
and scalar widths checked. All seven TypeTreeReadLimits explicit:32depth/4096values/4096array/1024string/16KiBtypeless/
16KiBbyte-array/1MiBmaterialized. Retention precharged≤32KiB; full TypeValue/payload arrays explicitly dropped before TextureReader.

Raw fields preserve declared presence/type/width, signed/unsigned values, Float32 bits and reader-decoded logical booleans
(`u8!=0`, not original bytes or strict0/1 proof). Source display name is not raw UTF8 identity. Actual alpha-optional/fallback/
readability/preprocess/mip-limit/streaming settings are retained where declared; missing optionals stay absent. Sampler/color
interpretation explicitly Unknown. Inline/platform blob kind/offset/size/SHA, complete stream descriptor and layout digest retained.

Production pixel profile **only independently measured RGBA32/code4**. External/nonempty stream, nonzero platform blob,
bad shape/surface/mips/stripped/format refuse before TextureReader/decoder; no fallback or resource loading. Raw numeric header
cross-checks public Texture2D; TypeValue inline subregion identity and SHA match public data Region. All declared mip byte
lengths/offsets come from public `mip_dimensions/mip_region`, checked sum equals data and complete image size before decode.
Only `decode_mip_rgba8(0)` called. Unity decoded row order retained, no flip/premultiply/color conversion.

All eight TextureReadLimits explicit: dimension1024/mips11/images1/string1024/blob4096/input16KiB/output4MiB/working16MiB.
RGBA checked product and usize conversions precede decode; returned dimensions/length/**actual capacity** gate before retention.
Encoded private Vec capacity is **UnavailableInPublicApi**: only input length/request claimed. Returned pixels own only RGBA+metadata,
not entire source Region/collection. Categories are not global allocator peak/RSS measurements.

## Fresh original measurements

Initial embedded-schema probe:48nodes,734 decoded type/field-name bytes, no dynamic values/pixels. Subsequent metadata-only probe:
RGBA32/code4,16×16,5mips,stripped0,1364inline bytes, confirming eligibility rather than assuming it.
Initial pipeline repeat at checkpoint `338642b780259d7a79c4a98b3d9f58ee22e5645c8d167d0811b17862fb5b17fa` passed86.79s;
later tree-evidence report additions changed report bytes/hash; old diagnostic files remain own outputs, not substituted for final proof.

**Final exact Rust head:** `2f5c18750c2326ad4387dc5cc6283b9d593699ca0ea1fd2b19f6955f1f99b9f1`.
One explicit opt-in harness first calls metadata, then TWO independent fresh pixel imports. New prefix
`content016-final-2f5c18750c23-r1-{metadata,a,b}.json`. Final harness86.49s,1PASS; source fingerprints before/after unchanged;
first RGBA unchanged after second import **and after dropping second result**. No C008–C015 original harness replay.

| Measured category | Evidence |
| --- | --- |
| Object identity | CAB-13bab8a01683773dc7e9ece82d58bc7a/class28/path−4814103724627405627/1488B/SHA70a7efa429ef9245f0e917567035fbb6b0870884e7a0b20f1d8c65d117e8778f |
| Embedded layout |48nodes/maxlevel4/raw+resolved footprint1218B; digest db1d6f5da52c05f3c2fd3e203df988ff938fafe36763f08433b12487768f27e3 |
| Retained metadata |8365 accounted bytes, not allocator/RSS measurement; full value dropped=true,1dynamic reader |
| Input | TypelessData object-relative offset108/1364B/SHA97fb7e53fcaa76ee395c0717a27ab3cb90e8c0e634901d068c35dbae2643ea8f; empty stream0/0/path-empty; platform blob0 |
| Header |16×16/RGBA32/code4/5mips/stripped0/imagecount1/dimension2/complete1364B |
| Resident mips |16²/8²/4²/2²/1²; public lengths1024/256/64/16/4; offsets0/1024/1280/1344/1360; sum1364 |
| RGBA mip0 |1024B/actualcapacity1024B/SHA0d30b33f8a0a9b732527b6b2517ddc85c2201bc2702d3e29e71a5e0299ea8907 |
| Calls per pixels import |1source open,1class142 reader,1dynamic tree reader,1TextureReader,1decoder;5mip dimensions+5regions;2encoded hashes/2728B |
| Final reports | two16811B pixel reports, byte-equal SHA039d0aa61615ba6c5f72832b08c9c337072de6905a488754ad50628978c3dfab; metadata-only14199B with PixelNotAttempted |

Public `uses_unity_crunch` flag is true for Unity2022 even for non-Crunch formats; report labels it version-wide.
Exact measured format4 controls admission; flag is not interpreted as actual Crunch storage.
Original config/core and both C015 chain hashes/identities/EmissionMissing unchanged. Caps not raised.

## Checks and commands

27 meaningful ordinary Windows tests PASS/3 opt-in ignored, including raw handwritten class28+embedded trees,
RGBA32 independent channel/alpha/odd-row/mip oracle, malformed schema/width/count/storage gates and counted pre-read/decode refusals.
Additional public DXT5 color/alpha/partial-block oracles are API regressions **only**, not production codec admission.
Name/node/object/depth/capacity exact/+1, same-bytes/different Region, altered audit/fingerprint, chain aliases/null/negative/file/class/
preload, duplicate basenames-before-index and transactional output tested. Existing frozen C015 fixtures borrowed, not edited.
Static independent integration review found no open P1/P2. Early probe compiler field typo and noncanonical temporary-root test fixture
were corrected; initial Clippy style diagnostics fixed, no parser/dependency patch.

Commands through own `tools/dev.ps1 -Agent 2 -CargoArgs @(...)`:

- `test -p native-assets --lib bundle::character::face_resources::texture0 --locked`:27PASS/3ignored.
- Explicit env UNTURNED_TEXTURE0_ORIGINAL=1, UNTURNED_TEXTURE0_INSTALLATION=D:\SteamLibrary\steamapps\common\Unturned,
  UNTURNED_TEXTURE0_PREFIX=content016-final-2f5c18750c23-r1;
  `test -p native-assets --lib original_texture0_repeat --locked -- --ignored --nocapture`:1PASS86.49s.
- `fmt --all -- --check`; `clippy --workspace --all-targets --locked -- -D warnings`:final Clippy PASS22.24s.
- `test --workspace --locked`:1376 ordinary invocations PASS/55ignored/37suite results; includes old regressions,27new Windows ordinary cases.
- `build --release --workspace --locked`:PASS2m25s.
- Current policy533 cases PASS; final full-path ownership/diff/link/metadata-hash check and new draft PR follow notes commit.

Own runtime/cache/temp/target/output Agent2 D only, Steam/SDK readonly. Pixels1024B remain only runtime output `.rgba8`, never Git.
Git contains metadata/hashes/commands only. [Original metadata report](content016/original-report.json),
[exact original command/receipt](content016/original-receipt.json), [usual-check commands/results](content016/checks.json).
The container_stats counters describe the inherited C015 pass; C016 selection separately rehashes the1488B target once before tree admission.
Final documentation head/PR/CI recorded in NEW PR body and own outputs/content016-handoff.json.

## PR33 — обязательное поле m_MipsStripped

Проверенная ревизия Rust — `536c458101e53b49f05415d22a78c053a1859a889c8044e1b1f75a020f8d01a0`.
На исходном head PR `a79096d49bc071bc65c436ab8de3a6d8cc9a3afe6f98f936e765f10f0e2255b5`
новый тест с переименованным полем воспроизвёл дефект. Метаданные принимались, а ошибку выдавал
следующий этап при обращении за пикселями. Теперь отсутствие точного пути `m_MipsStripped` даёт
ошибку `Required texture embedded path m_MipsStripped missing` при проверке встроенной схемы.

Тест `missing_required_header_field_stops_before_dynamic_texture_and_decode_calls` по очереди
переименовывает восемь полей синтетического заголовка. В каждом случае он проверяет имя поля
в ошибке и ноль вызовов динамического чтения, чтения Texture2D и декодера. С таблицей контракта
также сверены имя, настройки текстуры, цветовые коды, данные изображения и условные поля.
Если объявлен `m_StreamData`, обязательны все три вложенных поля.

Свежий запуск `original_texture0_repeat` занял 87,35 с. Префикс собственных outputs —
`content016-review-536c4581-r1`. Метаданные (14 199 байт), оба отчёта (по 16 811 байт)
и RGBA (1024 байта) по SHA-256 совпали с результатами исходного PR.
Оригинальные config/core прошли повторную проверку хешей после чтения.

Команды выполнялись из рабочей копии агента №2. Для original-проверки заданы
`UNTURNED_TEXTURE0_ORIGINAL=1`, `UNTURNED_TEXTURE0_INSTALLATION=D:\SteamLibrary\steamapps\common\Unturned`
и `UNTURNED_TEXTURE0_PREFIX=content016-review-536c4581-r1`.

| Аргументы Cargo для `tools/dev.ps1 -Agent 2` | Результат |
| --- | --- |
| `test -p native-assets --lib missing_required_header_field_stops --locked` | До исправления получен ожидаемый отказ теста. После исправления тест прошёл в составе модуля. |
| `test -p native-assets --lib bundle::character::face_resources::texture0 --locked` | 28 прошли, 3 запускаются отдельно. |
| `test -p native-assets --lib original_texture0_repeat --locked -- --ignored --nocapture` | Один тест прошёл. Включает чтение метаданных и два независимых чтения пикселей. |
| `fmt --all -- --check` | PASS |
| `clippy --workspace --all-targets --locked -- -D warnings` | PASS |
| `test --workspace --locked` | 1377 успешных запусков, 55 пропущено, 37 итогов наборов. |
| `build --release --workspace --locked` | PASS, 2 мин 23 с. |

`tools/tests/check-ownership.Tests.ps1` — 533 случая прошли. Проверка полного diff от
назначенной базы через `tools/check-ownership.ps1` разрешила все 14 путей PR.
Итоговый SHA и ссылка на CI этой правки указаны в [PR №33](https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/33).
No old original replay/shader/mesh/animation/Unity/local GPU. No visual parity/runtime appearance/full port/FPS claim.
