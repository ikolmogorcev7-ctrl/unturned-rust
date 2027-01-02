# FACE0_RESOURCE_IDENTITIES_V1 — два исходных запроса лица

Root publication после INT014 source dc38f6123553b1c4abb26d3972d2f8f7f25cac6524c3b8d3535f41e49317bb84. Exact assignment/policy SHA передаётся ведущим в существующий чат после проверки CI. SDK/Steam readonly; все mutable outputs через свой tools/dev.ps1 на D.

### Domain и API

Source-only offline stage для C014 controlled bare remote Third, face=0. Разрешить ровно2 fixed requested keys в identities исходных Texture2D objects core:

1. Items/Faces/0/Texture.png
2. Items/Faces/0/Emission.png

Не выполняет HumanClothes/Unity LoadAsset; не доказывает runtime identity/appearance, pixels/defaults/sampling/color-space, entitlement, current instance/frame/pose/source-native generation.

SDK pin c8f74c43e229e0510f246b17c0650c050ae0d203. HumanClothes993–994 вызывает **MasterBundleConfig.LoadAsset<Texture2D>**: Config204–221 добавляет Asset_Prefix/slash,374–377 делает один typed LoadAsset. Extension-retry из другого MasterBundle.load не применяется. Assets301/2172–2174: coreMasterBundle имеет тип MasterBundleConfig, selected by coreOrigin+exact core.masterbundle. Эти blobs локально доступны: Assets5f24fce9926cc5381770c1c001a9207528d6a137, Config0a7cf4a9a58d2e9d73444c0b076c1d05f73422d3, MasterBundleab90dd4aee2f7dd3b8d7fbabd3c6178d583b6ae2; SDK prefix Assets/Runtime/Assembly-CSharp/Unturned/Bundles/.

Input: explicit regular installation root и scratch вне него. Читать только Bundles/MasterBundle.dat и core.masterbundle; no recursive scans/sidecar loading. Config: scalar Asset_Bundle_Name=core.masterbundle, safe nonempty ASCII Asset_Prefix, effective generation6: Master_Bundle_Version иначе Asset_Bundle_Version иначе SDK2 (rejected). Duplicate relevant config keys/malformed values — refusal. Installed571B config сейчас имеет Assets/CoreMasterBundle; фактическое значение и SHA перечитывать. SDK trailing-slash branch сохраняется; traversal/backslash/colon/NUL/empty interior segments запрещены.

Domain: Windows19/Unity2022.3.62f3/serialized22/little-endian. Не выводить game build equivalence. Native matching policy — ASCII-fold exact full container path; retain raw spelling. No basename/suffix/extension/Resources aliases/fallback; это не полный proof Unity string-lookup semantics.

Normal-compiled under existing import-bundles:

- audit_original_face0_resources(&Path installation,&Path scratch) -> Result<Face0ResourceAudit,String>.
- Private construction/shared getters; borrowed canonical metadata report. Ровно2 ordered request records, closure-complete flag. Reuse existing SourceFile/CharacterIdentity; no Deserialize proof token/shared runtime/cache DTO.
- Optional write_original_face0_resources(...,output:&Path): bounded create-new source-report writer вне installation, ≤128KiB; failure не публикует partial file. No CLI/main.

Report: config/core path,length,SHA256, SDK/version/domain; requested/formatted/raw keys; physical serialized-file/class142 pathID/hash, occurrence ordinal, raw PPtr(file_id,path_id), preload index/size, outcome. Unique target: serialized-file/pathID/class28/object length/SHA256. Hash streaming serialized object bytes, **без texture reader/decoded pixels/resS reads**. Такой hash не является hash decoded image. Private result доказывает только этот reader, не C013/rigo/cache/runtime admission. Root позже присоединит C014 operation plan и instance generation.

### Source adapter: только public readers

NEW face_resources/source.rs, narrow orchestration:

1. Existing source_io checks regular paths/reparse/roots and fingerprints; existing character snapshot/frozen_source helpers или public immutable Region bind compressed snapshot к тому же hash. Sizes checked before copies. SDK/Steam readonly; own Agent2 D scratch.
2. Public UnityFsBundle::open_with_limits для table; stored copy и existing native bundle::spool_lzma для bounded LZMA→own disk. No custom UnityFS/header/PPtr/class142 decoder/new codecs, no AssetCollection::load*/entry_region с whole-block lazy RAM decode. Не копировать legacy texture/material/index/fallback paths.
3. Preflight entry ranges/counts, then freeze **только serialized entries flags4** в bounded immutable public Regions before any SerializedFile parser. Resource entries не materialize в RAM. Public SerializedFile::open_with_options, AssetCollection::from_loaded_parts(files,empty resources), bounded reference index. До construction reference index/resolution отвергнуть duplicate portable ASCII-fold basenames admitted serialized files, включая разные directories/casing (`a/shared.assets`, `b/SHARED.ASSETS`): public filename lookup выбирает первый match, поэтому без этого admission не доказывает unique external target. Проверка не более4 имён, exact external resolution только внутри admitted collection. Metadata/class142/target hashing используют SAME Regions; no private field replacement. Compressed snapshot drop перед serialized parsing.
4. До first class142 call enumerate и preflight все class142 objects по count/bytes/transient envelope. По одному вызвать **тот же pinned public** SerializedFile::read_asset_bundle_metadata (serialized.rs878–966); process/drop metadata before next. BundleReader.containers/Catalog closure/read_texture2d не использовать.

Public reader выделяет preload_table/container/dependencies/strings. Нет maximum_total_allocation_bytes/object cap: нужны external object preflight и все ContainerMetadataReadLimits. read_count проверяет count/remaining до reserve; strings checked до read. Выбор2keys не делает reader allocation-free.

### Outcomes, raw duplicates

Сохранить каждое matching occurrence во всём admitted class142 set **до dedup**. Positive лишь при одном occurrence и resolved class28. Same-target duplicates, different targets, mixed outcomes и folded aliases — explicit Duplicate refusal, raw spellings/ordinals сохранены; не first/last/first-class28 wins.

Vocabulary: MissingContainer; NullReference; InvalidNegativeFileId; UnresolvedLocal; UnresolvedExternal; WrongClass; InvalidPreloadRange; Duplicate; UniqueTexture2D. file_id<0 — invalid отдельно от path_id==0: **pinned ObjectReference::is_null объединяет оба**, его недостаточно. file_id0 resolves locally; positive может разрешиться только в admitted collection через public resolve_object_reference; no external file I/O/fetch. preload_index+size checked against preload_table.len: public reader сам join не проверяет. Preload references не обходятся как dependency closure.

Null/missing/wrongclass/duplicate сохраняются в двух request outcomes, closure=false; malformed binary/budget/version/source-change ⇒Err/no output. Source null reference не означает «Unity LoadAsset вернул null». Target payload не копируется ради hash; до unique resolution target hashing не нужен. В Git metadata/hashes, no original payload/source dumps.

### Bounds и transient gates

Products/sums checked; gate before corresponding read/copy/reserve. Не повышать cap под actual input без root decision.

| Категория | V1 предел |
| --- | --- |
| Config/compressed core/requests |64KiB/128MiB/exactly2 |
| UnityFS table |≤4096 blocks/entries, path≤4096B, blockinfo≤16MiB; expanded disk≤2GiB, LZMA dictionary≤64MiB |
| Serialized entries |≤4, each≤256MiB; **sum frozen entries≤256MiB**, checked before first entry Vec |
| Serialized metadata aggregate |metadata byte lengths≤64MiB; objects≤200000 total; types≤4096/file; TT nodes≤500000,total TT strings≤32MiB; public per-file limits use remaining aggregate |
| Reference index |≤300000 entries; no resource index |
| class142 objects |≤4;each≤16MiB/sum≤32MiB; sequential |
| Per public class142 call |preload≤1000000;container≤100000;dependencies/class-version≤4096;string≤4096B,total strings≤8MiB |
| Transient metadata envelope |checked P*sizeof(ObjectReference)+C*sizeof(AssetBundleContainerEntry)+D*sizeof(String)+8MiB strings+8MiB overhead allowance ≤64MiB, before reader |
| Selected retention |≤8matches/request;raw matched key≤1024B;selected metadata≤128KiB |
| Hash/report |unique target object≤16MiB,total≤32MiB;SHA buffer64KiB;report≤128KiB |

Resource payload stays on disk. Working categories отдельно: compressed snapshot128MiB/dictionary64MiB/frozen serialized256MiB/parsed metadata+index/one class142 transient64MiB/selected metadata. Drop compressed snapshot before parsing; no simultaneous4 metadata Vec sets. Не обещать global64MiB/RSS limit: public slots/strings bounded by limits, не custom allocator. Record requested slots/strings and observed Vec capacities после return; after-the-fact capacities не заменяют preflight. Unknown actual serialized/metadata sizes — measured blocker, не truncation.

Если aggregate parse ceilings нельзя выразить до next public parser, refuse before next read. Нужный public serialized header reader допустим; собственный binary header parser запрещён. Никакого source/cache proof из mutable scratch pathname; parsed/hashed object Regions immutable.
