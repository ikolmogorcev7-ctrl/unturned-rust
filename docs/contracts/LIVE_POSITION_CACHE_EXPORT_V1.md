# LIVE_POSITION_CACHE_EXPORT_V1 — live pair to UPOSCHR1

Root CHAR-RIG001B2B2B, following accepted POSITION_ONLY_CHARACTER_CACHE_V1.
The binary format, cache caps, old importers and source proof APIs are unchanged.
This contract adds an offline producer and safe create-new file publication.
It does not add native conversion, a client consumer, a pose/frame evaluator,
original material readiness or rendering/animation equivalence.

## Entry points and authority

Under the existing import-bundles feature:

- rig_source::position_cache::from_live_pair(&CharacterSourcePair) returns the
  immutable PositionOnlyCharacterCache.
- rig_source::position_cache_io::write_original_position_cache(root,scratch,output)
  checks the destination, calls read_original_with_geometry once, projects that
  SAME live pair, releases it, and publishes canonical binary bytes.

The pair remains privately constructed by its existing live reader. There is no
new SourceRig/pair/proof constructor, Deserialize path or original decoder.
Private borrowed-view fixtures test mapping/admission; they do not mint source
authority. Normal assets default-features=false still has no engine or Unity
decoder production edge. A loaded cache is CacheValidated and optionally
ExpectedKeyMatched; its self-hash does not authenticate original files, omitted
channels, layout proof or runtime selection. FreshSourceAdmitted describes only
the actual producer's successful live import, not a persisted boolean token.

## Complete preflight before target allocation

Validate both skins, all graph/source associations and output bounds before
creating the target allocation ledger or any target skin numeric reservations.
No first-skin copy is allowed before a failing second skin is rejected.

1. Validate source schemas/generations, unchanged-source flags, canonical digest
   and full identity syntax/classes, exact source declarations and scoped identity
   conflicts. Preserve the three C008 source manifest entries and append the
   exact C010 layout-reference source unless an identical declaration is already
   present; conflicting or otherwise duplicate declarations refuse. Do not omit
   core.masterbundle. Identity filenames map unambiguously to declared sources.
2. Compare ordered rig nodes to the same retained C010 graph: full Transform and
   GameObject identities, parents and every source TRS bit. Check graph-generation
   agreement across C010/C011/C012/rig and all meshes. Parents/cycles, unit rotation,
   finite/source-domain constraints must pass without normalization or reordering.
3. Join C008 skin, C009 preflight, C010 renderer/root companion and C012 mesh by
   unique full renderer/Mesh identities, never record-order zip or first winner.
   Preserve rig binding order. Check distinct renderer nodes and admitted exact
   pins, decoder counts, raw Mesh layout/consumption/packed/blend/channel fields.
4. Verify resolved C010 rootBone, renderer owner/node, reciprocal target graph
   relations, raw tail pointer/layout/hash/consumption and exact renderer prefix
   span. The intentionally unresolved old C008 field is not the resolved target.
   Ordered palette, all authored bind evidence and rig rows agree bit-for-bit;
   no transpose, inverse, fit-to-default or rootBone-as-frame inference.
5. Match every retained/omitted attribute presence, descriptor, representation,
   dimension and element count with raw/preflight metadata. Positions are source
   Float32 dimension3. Colors' decoded UNorm8 floats are not original byte proof.
   Match raw channels12/13 and authored N2/N4 weight bits/slots, V*N counts and
   metadata/statistics. Every slot, including zero-weight slots, must be valid.
   Finite weights/sums pass the existing tolerance without repair or padding.
6. Preserve ordered source submeshes and raw descriptors. Apply the tighter cache
   limit8 even though C012 admits32. Check source index16 byte ranges, topology0,
   baseVertex0, vertex spans, actual indices and separately bounded flat output.
   Raw source_index_count is not the sum of flattened indices: overlapping or
   gapped source submesh ranges can remain. Empty individual submeshes are valid
   when total geometry is nonempty.

Source positions/TRS/binds/weights retain their f32 bits, signed zero, palette and
pair order. N2 has exactly two authored pairs. Source indices/winding are unchanged.
Normal/tangent/color/UV/curves are omitted; the C012 generation is declared
provenance over the complete live payload and cannot be recomputed by this cache.
Reflection, winding conversion and native fixed4 padding belong to the consumer.

## Work and retained capacity bounds

Use the frozen cache limits: file8MiB including header, numeric8MiB, explicit
retained Vec/String capacities10MiB, aggregate string capacities64KiB and each
string1024B. Sources1..16/each1..128MiB/aggregate256MiB provenance-only; nodes<=256,
skins<=2, palette<=256, per-skin V<=50000/I<=150000, aggregate V<=100000/I<=300000,
submeshes<=8, N exactly2 or4. Never raise caps to admit real data.

Numeric bytes = 44*G + sum(68*P + 12*V + 8*V*N + 4*I + 36*S).
Exact file bytes = 160 + 44*source_count + 112*G + 153*skin_count + all string
lengths + numeric bytes. All arithmetic and requested output allocation totals
are checked before copying. The existing shape/full-string maximum remains
5742034B, below8MiB.

One monotonic ledger charges each requested final Vec/String capacity before
fallible try_reserve_exact and validates actual capacity afterward. All nested
identity filenames and containers share it. Fill final arrays once, then move
one CacheInput into the unchanged final try_new gate; no geometry clone, another
wire graph or intermediate whole binary payload. Small bounded source helper
metadata allocations are separate; live pair/cache and later caller wire buffers
can coexist. These category budgets are not process RSS or allocator overhead.

## Binary file publication

source_io::save_new_with factors the existing JSON publication mechanics:
checked output outside the canonical source root, same-parent NamedTempFile,
LimitedWriter, emitter, flush, sync_all, destination recheck, persist_noclobber.
Errors drop the temporary file; existing files are never overwritten and no
partial final cache is exposed. Parent directories must already exist and pass
the existing nonlink/nonreparse checks. Original filename/ParentDir spelling is
checked before platform absolute normalization, including trailing dot/space and
ADS refusal. This does not claim immunity to arbitrary concurrent replacement of
an already checked parent directory.

The wrapper checks invalid/existing/source destinations before expensive live
reads and rechecks at publication. Binary callback only calls character::write_to:
no JSON serializer or appended newline. Existing metadata JSON stays pretty+LF.
The cache model itself acquires no filesystem capability or public FS method.

## Acceptance

Private author-created N2/N4 fixtures exercise all joins, signed zero, inventory
reordering, invalid second skin before target fill, raw-vs-flat indices, empty/
overlapping submeshes, all field/cap+1 cases and shared requested/actual capacity.
Source_io tests cover exact binary bytes/unchanged JSON LF, partial emitter/limit
errors, collision during write, sentinel preservation/temp cleanup and invalid
spelling/source-path refusal. Wrapper tests use empty sources to prove output
rejection precedes the reader.

Explicit opt-in original_position_cache uses two independent live imports,
checks accepted C010/C012 bytes and complete graph/geometry/manifest/submesh bits,
compares deterministic canonical binary bytes, bounded reload/expected key and
refused overwrite, and verifies all four original source hashes before/after.
All mutable test paths are confined to canonical Agent1 D runtime outside source;
the receipt is metadata-only. Ordinary pure path tests cover that gate. Raw cache
and original numeric arrays never enter Git. Standard required checks plus
no-default checks are recorded in the stage receipt; no GPU/FPS/parity claim.
