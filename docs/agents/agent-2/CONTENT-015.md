# CONTENT-015 — два исходных запроса face0

Task: CONTENT-015

Owner Agent2; branch `codex/agent-2-content`.
Exact assigned base `f6d29398357fc6740da7d2fb87afcd9d959f7c8906968a43fc72b07bfdaaa7ca`.
Startup clean, previous exact head `48bb4928e69985aa12f53db16eecedc175fa8f316b78a36a4709aec3a23fd3dd` verified.
Supplied commit present, clean `git merge --ff-only` PASS; no fetch/lazy-fetch/prune/gc/reset/rebase/force.
C014/PR29 accepted through INT014, independently checked merged `dc38f612`; not repeated or reused.
Read AGENTS/CONTRIBUTING/TASKS/PROGRESS/DEPENDENCIES/ARCHITECTURE, own STATUS,
[assignment](../../assignments/CONTENT-015.md) and full [contract](../../contracts/FACE0_RESOURCE_IDENTITIES_V1.md).

## Callable result

Normal existing `import-bundles` feature:

- `bundle::character::face_resources::audit_original_face0_resources(&Path,&Path)`.
- `write_original_face0_resources(&Path,&Path,&Path)` with bounded streaming create-new publication.
- Private `Face0ResourceAudit` construction; borrowed `report()`, `requests()`, `closure_complete()`.
  Immutable public getters expose raw occurrences/outcomes/identities; no Deserialize proof token.

Exactly ordered requests `Items/Faces/0/Texture.png`, `Items/Faces/0/Emission.png`.
SDK-derived prefix formatting uses selected MasterBundleConfig typed lookup, preserving the slash branch;
no extension retry, basename/suffix/resource alias or fallback. Strict existing native-dat parsing,
duplicate/malformed relevant config refusal, exact core.masterbundle/effective generation6.
[Narrow pinned SDK evidence](content015/sdk.md): three exact local blobs109917B, sizes/tree/SHA256/Gitblob checked;
shader not read/acquired, SDK readonly. Existing C014 evidence and old import paths unchanged.

This is offline source object identity evidence. It does not execute LoadAsset or prove runtime appearance,
shader defaults, sampling/color-space, pixels, entitlement, current instance/frame/pose or native/cache admission.
Source null PPtr is not a claim that Unity LoadAsset returned null. A class28 object hash is over original
serialized object bytes, not a decoded image. C013/rig-init/C014 limitations remain.

## Admission and provenance

Only explicit regular installation and scratch outside it. Read only Bundles/MasterBundle.dat and
Bundles/core.masterbundle, no recursive scans or external/sidecar loading. Existing source_io handles
regular/reparse/path/fingerprints/create-new; no edits to shared helpers.

Compressed source freezes through the existing fingerprint-checked immutable helper. Public UnityFsBundle
table admission precedes disk spooling through stored copy or existing native spool_lzma. Before any entry
Vec, all serialized flags4 entries and their aggregate are admitted; resource entries remain disk data.
Spooling hashes just admitted serialized ranges from the immutable compressed bytes. Frozen entry Vec hashes
must match these digests, so a mutable scratch pathname alone cannot authenticate parsed source bytes.
Metadata, class142 and object hashing use these SAME immutable Regions. Compressed snapshot and bundle owner
are dropped before parsing serialized headers/metadata. Full original fingerprints repeat after audit.

Public SerializedFileHeader checks all headers/metadata byte sums before first SerializedFile parser.
Remaining object/node/string allowances are passed before each subsequent public parser.
Portable ASCII-fold serialized basenames are unique across directories/casing **before reference index
construction**, avoiding the public filename resolver's first match. Index has empty resources and a bounded
reference-entry count. No AssetCollection::load, legacy BundleReader index, entry_region lazy decode or private decoder.

All class142 objects are enumerated/admitted before the first public read_asset_bundle_metadata call.
The requested preload/container/dependency slots and string limits define a checked transient envelope,
separate from observed Vec/String capacities after return. One metadata object is processed and dropped
before the next; selected matches retain raw key/order/PPtr/preload range and physical class142 identity/hash.
Negative file_id is classified before path_id==0; preload checked addition/range precedes resolution.
Every matching occurrence is retained before dedup. Any two occurrences, including same target or mixed
outcomes, give Duplicate and no selected target hash. Only a sole resolved class28 receives a target identity.
Missing/null/negative/local-missing/external-missing/wrongclass/preload-invalid remain explicit in two outcomes.

## Bounds

| Category | Gate |
| --- | --- |
| Config/compressed | 64KiB /128MiB before read/copy |
| UnityFS | 4096blocks/entries,4096B paths,16MiB blockinfo,2GiB expanded disk,64MiB LZMA dictionary |
| Immutable serialized | ≤4 files,each≤256MiB,aggregate≤256MiB before first Vec |
| Parsed metadata | aggregate64MiB,objects200000,TTnodes500000,raw+resolved TT strings32MiB |
| Types | conservative partition2048 regular+2048 reference/file, joint4096 |
| Reference index | 300000 entries; resource index0 |
| class142 | ≤4,each16MiB,aggregate32MiB before first class142 reader |
| Public call | preload1000000,container100000,dependencies/class-version4096,string4096B,total8MiB |
| Transient | checked requested slot products+8MiB strings+8MiB overhead≤64MiB |
| Selection | ≤8 matches/request,key≤1024B,metadata≤128KiB; formatting/target joins checked before retain |
| Hash/report | target16MiB/aggregate32MiB,64KiB hash buffer,report≤128KiB incl LF |

The public parser has separate type and raw/resolved string ceilings. To enforce joint caps before
allocation, this adapter partitions types2048/2048 and halves the remaining raw/resolved TT string allowance
before each parser. Conservative refusal is possible; it is recorded in report caps. No limit is increased
to fit actual installed content. A future upstream `maximum_total_types` and joint raw/resolved string ceiling
would remove that conservative partition; no vendor/registry/private patch is made here.
Categories compressed snapshot/dictionary/frozen entries/parsed metadata+index/one class142 transient/selected
metadata are separate. Requested slots and observed capacities are not global allocator/RSS measurements.

## Tests and handoff checkpoint

Implementation checkpoint `9066bc6395d6e3f7ae855f433f973176cf3fb98fa1b5f61d9e5a87ee1d872735`.
Formatted implementation/extra regressions head `ab98347636a2635de02d0952bd3573d2304cef5d78eebf234c436709f3d5e1d9`.
Initial production check PASS1m22; first targeted40PASS/1ignored; final targeted42PASS/1ignored.
Clippy workspace/all-targets/-Dwarnings PASS38.30s; fmt check PASS. Workspace1284 ordinary invocations,
49ignored/36suite results PASS; release workspace PASS2m23s. 42 new ordinary Windows cases;
earlier targeted runs are not counted again as unique workspace tests. Existing regressions are not new original proof.
345 active ownership policy cases PASS. [Exact commands/checks](content015/checks.json).

## Fresh original result

At exact Rust head `ab98347636a2635de02d0952bd3573d2304cef5d78eebf234c436709f3d5e1d9`,
one explicit opt-in harness performed TWO independent imports into fresh prefix
`content015-original-ab98347636a2-r1-{a,b}.json`. Both reports5316B, byte-equal,
SHA256 `2f67159a46805a4d62d39a9c68fa444fe2c651928a5d8d57ab89f11e5c8a489f`.
Harness60.01s,1PASS, full source fingerprints before/after equal; not an original C008..C014 replay.
[Metadata report](content015/original-report.json) and [command/receipt](content015/original-receipt.json)
are metadata only; no captured original payload. JSON does not construct an accepted source token.

| Request | Observed original source outcome |
| --- | --- |
| Texture.png | UniqueTexture2D. CAB-13bab8a01683773dc7e9ece82d58bc7a/class142 path1,3073988B/SHA f56882bf9fffc433dd0cb5b65ca1201f179429ab395d627811dd1c2751d2ee13. Ordinal3604/raw PPtr(0,-4814103724627405627)/preload33075+1 → class28 path-4814103724627405627,1488B/SHA70a7efa429ef9245f0e917567035fbb6b0870884e7a0b20f1d8c65d117e8778f. |
| Emission.png | MissingContainer,0 matching occurrences in the complete admitted core class142 set. No target identity fabricated. |

**closure_complete=false**: one source identity found, second request absent. MissingContainer does not prove
Unity LoadAsset returned null or any white/black/default emission texel. No aliases/extension retry added.
This missing source chain is the downstream boundary for root's future operation resolver, not a byte-cap failure.

Measured config571B/SHA e60f7b1280180944951b33f0754c4a5523add5794421ec9dea40a168206bf181;
compressed core117317144B/SHA a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf.
Generation6/prefix Assets/CoreMasterBundle. Expanded disk1440469139B; frozen serialized181115235B;
1serialized/2resource entries, metadata2873437B,103554objects/75regularTypes/0referenceTypes,
10828TTnodes,38035rawTT+150745resolvedTT strings,103555reference-index entries/resource-index0.
One public class142 call:144105preloads/14264container entries/0dependencies/980683string bytes,
observed capacities equal these counts. Requested transient envelope38475520B, not observed RSS.
Hashed class1423073988B +unique target1488B; selected metadata5335B. All caps unchanged.
Compressed snapshot dropped before parsing, entry digest verified, resource payload not materialized in RAM.

Exact command: set UNTURNED_FACE0_ORIGINAL=1, UNTURNED_FACE0_INSTALLATION to the explicit installed root,
UNTURNED_FACE0_PREFIX=content015-original-ab98347636a2-r1, then
`tools/dev.ps1 -Agent 2 -CargoArgs @('test','-p','native-assets','--lib','original_face0_metadata_repeat','--locked','--','--ignored','--nocapture')`.
Full commands and env are retained in original-receipt.json; output/scratch use wrapper-selected own Agent2 D.

Handwritten serialized22/class142 fixtures exercise the SAME public reader, not constructed metadata structs.
Coverage includes all outcomes, fixed order, positive external alias, duplicate aliases/same/different targets,
invalid raw counts/string lengths/remaining storage, exact/+1 caps, late oversize before first reader,
same-byte hash evidence, prefix/config, changed source, path escape/link and transactional publication.
The ambiguous external case demonstrates that both candidate files have a positive class28/pathID while
production admission rejects both file orders before reader callback or target-payload read.
Metadata I/O needed to learn object sizes is not claimed to be zero source I/O.

All commands use own tools/dev.ps1 -Agent2; mutable Cargo/cache/temp/output only Agent2 D. Steam/SDK readonly.
No cache/source_io/frozen_source/rig_source/old imports/CLI/Cargo/CI/common-doc edits. Thin character.rs export only.
No C008..C014 original replay, Unity, texture/mesh/animation reader or GPU tests are part of this source stage.
New separate draft PR Task CONTENT-015 will record exact tested/final heads and actual CI results; no self-merge.
