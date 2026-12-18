# FACE0_TEXTURE0_SOURCE_V1 — исходная texture0 и ограниченные base pixels

Root publication после INT015 source da9a67679a931dc5623c367826140444f42c79309e6c97f4335b90d0c05d0106, tree73001f62. Exact starting publication SHA передаётся ведущим после CI; SDK/Steam readonly, mutable paths только own D runtime.

Domain: C014 bare remote Third face=0, `Items/Faces/0/Texture.png`. Fresh обе C015 chains,
pixels только first unique target. Emission source absence не означает runtime null/default texel.
Offline metadata/basepixels, no HumanClothes completion/native/cache admission/appearance.

### API и authority

Normal compile под existing import-bundles, namespace `bundle::character::face_resources::texture0`:

- `audit_original_face0_texture0_metadata(installation:&Path,scratch:&Path) -> Result<Face0Texture0Metadata,String>`.
- `read_original_face0_texture0(installation:&Path,scratch:&Path) -> Result<Face0Texture0Pixels,String>`.
  Этот вызов повторяет fresh admission внутри себя; не принимает metadata/audit/JSON как proof.
- Private construction, shared getters; pixels: `width`, `height`, borrowed `rgba8()`; raw report отдельно.
  Нет Deserialize source token, public mutable fields, source/cache DTO или pixel cloning getter.
- Optional metadata-report writer: existing `source_io::save_json_new`, create-new ≤128KiB вне
  installation, no pixels/source dumps/full serde buffer. Pixel report: dimensions/count/hash/status.

Порядок одного fresh вызова:

1. Existing path/root/scratch checks, config/core fingerprints/bounds, verified config/prefix/version;
   только config/core, no scans/sidecars.
2. `source::open` один раз: SAME immutable Regions, basename/index/aggregate gates. No resources RAM,
   BundleReader/load*. `inspect` SAME collection, обе chains и все C015 raw gates.
3. Первый outcome UniqueTexture2D/один occurrence; re-resolve raw PPtr SAME collection. Match full
   file/class28/pathID/length/hash identity. Fixed index/pathID не заменяет container resolution.
4. Pins ниже сверить после discovery. Metadata/generation hash и mutable scratch/JSON не authority.
5. Object/tree preflight; public TypeTree read, retain selected fields, drop full TypeValue до texture
   reader/decode. Numeric cross-checks с public Texture2D, storage/profile/checked sizes до decoder.
6. Decode, dimensions/length/capacity/SHA checks; re-fingerprint sources before return/publication.
   Source mismatch => Err/no output; pixel gate refusal => decoder calls0.

Известные pins сверять ПОСЛЕ fresh discovery, не использовать вместо него:

- core117317144B/SHA `a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf`;
  config571B/SHA `e60f7b1280180944951b33f0754c4a5523add5794421ec9dea40a168206bf181`;
  generation6, prefix Assets/CoreMasterBundle, Windows19/2022.3.62f3/serialized22/LE.
- serialized `CAB-13bab8a01683773dc7e9ece82d58bc7a`; class142 path1/3073988B/SHA
  `f56882bf9fffc433dd0cb5b65ca1201f179429ab395d627811dd1c2751d2ee13`;
  raw ordinal3604, PPtr(0,-4814103724627405627), preload33075+1.
- target class28/path-4814103724627405627/1488B/SHA
  `70a7efa429ef9245f0e917567035fbb6b0870884e7a0b20f1d8c65d117e8778f`.
- Existing C015 observation Emission MissingContainer/0matches/closure=false сохраняется явно.
  Для exact pinned source новый результат должен повторить это; никакого synthesized emission.

### Raw metadata и cross-checks

Embedded class28 tree должен присутствовать; нельзя подставить guessed caller-supplied tree.
Перед TypeTree reader: bound node count/depth/string footprint; schema/types проверять по embedded nodes.
Из ordered Object выбирать ТОЛЬКО unique exact paths/expected scalar widths; duplicate/missing/wrong-type
required field => explicit layout refusal. Никаких first/last-match или alias-name guesses.

Retain source values, присутствие и raw f32 bits. Boolean поля — reader-decoded logical values (u8!=0) с presence/schema, не исходные Boolean-байты и не proof strict0/1. Signed/Unsigned scalar width проверяется по embedded tree nodes, поскольку TypeValue его не сохраняет:

- name (display string, не raw UTF8 identity: public strings могут replacement-decode), width/height,
  complete image size, format integer, mip count/stripped, image count, texture dimension;
- `m_TextureSettings` filter/aniso/mipBias/wrapU/V/W и raw `m_ColorSpace`, `m_LightmapFormat`;
- source readability/preprocess/ignore-mip-limit/streaming flags, mip-limit group/priority и alpha setting,
  если они объявлены embedded layout; presence не превращать в default false/zero;
- inline `image data` kind/offset/size либо bounded ByteArray; full `m_StreamData` offset/size/path;
  platform blob presence/size/hash, target platform и type-tree/layout digest.

Exact field names/widths pinned tree зафиксировать после metadata read; mismatch required paths =>
layout gate, no guesses/parser copy. Sampler/color codes raw integers/bits, unknown явно Unknown,
не native sampler/encoding. Float bits не нормализовать. No gamma/color conversion/premultiply/
sampler/AF/LOD/mip-limit/shader defaults. Hash object/encoded/RGBA — разные поля.

Сверить TypeTree numeric header fields с read_texture2d. Inline data size и SHA публичной data Region
должны совпасть с object.subregion(TypeValue offset,size) либо borrowed ByteArray. Нельзя менять
публичный Texture2D.data, подсовывать синтетический file/collection или использовать mutable spool Region.

### Pixel profile и budget gates

Initial profile: один measured format из existing ordinary integer-linear или internal block
DXT1/DXT3/DXT5/BC4/BC5. No arbitrary texture API; actual format-specific synthetic oracle обязателен.
Crunch/ETC/ASTC/BC6H/PVRTC/Switch/float HDR вне initial domain. Для иного actual existing codec
root отдельно рассматривает bounded working allocations/oracle; no new decoder/dependency.

Pixels принимаются только при inline data, platform19, image_count=1/dimension=2,
positive dimensions, no stripped mips, непустом payload, platform_blob_size=0 и supported exact format.
Inline branch: stream descriptor отсутствует либо явно empty/zero по embedded schema; conflicting
nonempty stream descriptor => отказ. Внешний stream => `ExternalPayloadNotAdmitted(path,size,offset)`
с metadata, texture/decoder calls=0; не добавлять resource в collection и не читать sidecar.

`mip_dimensions`/`mip_region` existing public API для declared resident levels, checked sum всех
regions равна data.len и complete-image-size для этого narrow ordinary profile; bounds применяются
до decode. Не реализовывать собственные block formulas/parser для обхода public refusal.
Результат `decode_mip_rgba8(0, limits)` — RGBA8 в documented Unity decoded row order,
никакого vertical flip/PNG encoder. Остальные mips измеряются/проверяются, но не декодируются.

| Категория | Новый предел / gate |
| --- | --- |
| Existing source/serialized/class142 budgets | Все C015 ceilings сохраняются; frozen sum≤256MiB/class142 transient≤64MiB отдельно от RSS. |
| Selected targets / texture object | exactly1 / ≤16KiB; actual original1488B, проверка before tree/texture reader. |
| Embedded selected tree | ≤512nodes, depth≤32, raw/resolved names≤32KiB; до dynamic read. |
| TypeTreeReadLimits (явно все поля) | depth32, values4096, array_elements4096, string1024B, typeless16KiB, byte_array16KiB, materialized1MiB. |
| Retained new metadata / report | ≤32KiB / ≤128KiB; bounded copy/format/write, no full TypeValue JSON. |
| TextureReadLimits (явно все поля) | dimension1024, mip_levels11, image_count1, string1024B, platform_blob4096B, payload16KiB, output4MiB, decoder_working16MiB. |
| Shape / chain | checked width*height*4≤4MiB; mip_count≤full chain for dimensions; all level regions fit, checked sum/complete size/data length. |
| Input/output retention | encoded input≤16KiB; RGBA length AND actual Vec capacity≤4MiB; name String cap recorded; no second retained pixel Vec. |
| Requested/logical decoder-buffer envelope | Для initial linear/internal codecs: encoded Vec≤16KiB + RGBA≤4MiB + bounded metadata; 16MiB decoder limit не равен global RSS bound. |

До reader/decode: checked products/sums/usize conversions и соответствующие advertised limits;
после public return: actual capacities проверяются/записываются. After-the-fact capacity gate не
выдавать за cap allocator peak. Full dynamic metadata drop перед decode; retained source Regions
живут только в рамках вызова, returned pixels не удерживают entire181MiB collection.

Metadata entrypoint: report с PixelNotAttempted. Pixel entrypoint при unsupported profile => Err с
measured dimensions/format/storage/requested-cap/counters, no accepted pixels/substitute/metadata-only
success. API feasibility не доказывает actual format. Failed actual gate оставляет C016 pixels открытым;
root решает prerequisite/перепубликацию metadata-only. Worker caps не повышает.

### C016 meaningful acceptance

- Handwritten serialized class28 + tree через SAME readers; independent known RGBA/alpha/channels/
  row-order/partial block edge; actual admitted format covered, no structs-only tests.
- Fresh duplicate/alias/null/negative/file/class/preload chain failures before texture reader;
  duplicate basenames before index. Borrow old fixtures можно, old tests/production logic frozen.
- Duplicate/missing/type-width fields, header mismatch/nonfinite bits/bad counts/mips/stripped/zero/
  multi-image/dimension/blob/external/codec; exact cap/+1 и counted pre-read/pre-reserve/pre-decode gates.
- Same Region hash, altered audit cannot choose target, source-change/scratch tamper/output escape/
  create-new/partial-write. Pixel call cannot trust metadata from prior call.
- Original opt-in only config/core: metadata then admitted pixels; two fresh imports, equal metadata/
  source/header/encoded/RGBA hashes, unchanged sources, first RGBA unchanged after second import/drop.
  Counters/limits/capacities; EmissionMissing/closure=false retained. No C008–C014 replay/shader/mesh/
  animation/Unity/GPU. Pixels own D only; Git metadata/hashes/commands only.

Внутренняя capacity encoded Vec публичным API не раскрывается. Input limit — ограничение длины/request, RGBA actual retained capacity проверяется после return и до retention. Категории не являются доказанным allocator-peak или RSS bound.

