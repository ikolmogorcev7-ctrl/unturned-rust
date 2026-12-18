# GPU-015 small independent capture audit

Assigned base: `cf3ce660121107ba3b3d8a778cb99e99d98b4cdc9e920f9ddbcf5c3b6a92b04a`.
Only GPU015-owned audit files are written. Existing GPU014 PNG decoder is reused
read-only through its exported `png(Buffer)`; no old note/helper/test is changed.
No additional dependency, Cargo command or Vulkan execution is needed.

`verify-captures.js --reference [NEW_OWN_D_RESULT]` evaluates the declared authored
source f32 corners/translations/model rows in scalar f64, fixed65deg RH camera
and standard linear-to-sRGB. It verifies all six coverage categories and each
3x3 neighborhood for both poses, material-only/combined and unlit/Lambert cases.
The before-GPU run checked eight variants/48controls/432neighborhood positions,
minimum outer-edge distance1.8959229110793578px. Center margins are>=3px and the
visible A/B control changes body1 to nearer body0. RGB2/alpha255/clear-exact gates
are fixed before output; shader pixels are never expected data.

The reference was written before GPU015 execution to the own-D file
`D:/UnturnedRust/agents/agent-3/outputs/gpu015-independent-pre-gpu-reference-v2.json`,
SHA-256 `28ad346992f5d09de3f9706d229ad9a1a225bf9f83b1ebc8d45bf5a093321a4c`.
An earlier center-only reference file is preserved rather than overwritten.
CPU.md contains the human-readable color/control tables. This is a tiny
integration reference, not another raster-conditioning/freeze project.

`verify-captures.js RECEIPT [NEW_OWN_D_RESULT]` is prepared for actual hardware
and software receipts separately. It checks:

- Exactly two declared templates and eight self-contained PNGs, each canonical
  hex<=4096bytes before decode; PNG CRC/profile/streaming-inflate/filter checks
  are supplied by the unchanged readonly decoder. PNG and decoded RGBA hashes,
  dimensions and sizes must match the receipt.
- All48controls/432pixels:1296RGB components and432alpha values. Each center is
  independently projected/classified and each3x3 pixel uses the same fixed
  color/depth expectation. Declared clear is exact; combinedA repeat is compared
  as full decoded bytes and PNG hash, not only control centers.
- Native4/5-vertex body payloads,12ordered u32 indices and64-byte A5 guards are
  reconstructed independently with ordinary f32 source+translation arithmetic.
  Four retained resized/repeated resource summaries give16guarded hash checks.
  Buffer identities/index residency survive restore; full upload/submit/actual
  completion relationships and pipeline generations are checked.
- Material geometry uploads1, textures3/40mip bytes, optional Lambert light
  uploads1/288logical bytes. Actual owner counts are renderer2 +material4/5
  +character4:10unlit/11Lambert steady; before the fourth candidate allocation,
  other6/7 plus old4+candidate4 gives14/15prospective device allocations.
- Failed candidate reports distinguish eight buffer objects from seven backed
  allocations; checked character limits remain4steady/8replacement allocations,
  <=8MiB each, <=32/64MiB totals and unchanged guarded logical bounds. Material
  queried driver bytes are explicitly unavailable where owners do not retain
  requirements size; logical geometry/mip/light bytes are not substituted.
- Eight capture requests, snapshot count<=40 with668bytes each, exact summed
  raw+PNG evidence and predeclared452704byte bound<4MiB. PNG limit totals32768B;
  no extra capture retry is hidden in the audit.

The receipt exports resize/repeat resource witnesses and a material baseline.
Other live-only before/after rejection/world-residency assertions executed by
the Rust producer are not claimed as independently raw-reconstructed by this
helper. Those require the producer test/source plus its successful execution.
The helper records that limit rather than fabricating missing snapshots.

The preceding reference/helper was prepared before actual readback. The later
actual executions below use its unchanged geometry, colors, control positions
and fixed gates. No Rust/GPU/Cargo/Git command was run by this independent auditor.

## Actual hardware

Hardware full receipt head:
`28a5d5078d4dcdc845a2350e5349261518f959f77fba5071ba991685d5165c86`.
Root records that this is a notes-only descendant of the production/test source
tested by software below. Full local receipt SHA-256:
`ceb792be5b7d3b04980a907402330b4902ee3ca797c3f4055a1f9029f1c86416`.

Independent actual audit PASS: eight embedded PNGs passed CRC/profile/streaming
decode and both encoded/decoded SHA checks. All48controls/432pixels were checked:
1296RGB components,432exact alpha and288exact clear components. Maximum RGB error
is0 under fixed allowance2. Minimum actual-neighborhood reference edge distance
remains1.8959229110793578px. Full combinedA repeats match decoded bytes and PNG
hash in BOTH unlit-v2 and Lambert profiles, with material-only interleaving.

Four exported resize/repeat resource summaries give16independently reconstructed
guarded payload hashes. Each observed new installation retains two static index
uploads/48bytes; resized position uploads/submits/completions2 become4at repeat,
with pipeline generation2->3 and unchanged position/index buffers. These are
OBSERVED PER-INSTALLATION counters. Old-install whole-run totals are not exported
and are not inferred from capture count or source control flow.

Actual live allocations are10for unlit (renderer2+material4+character4) and11for
Lambert (renderer2+material5+character4); after removal they remain6/7. Before a
fourth candidate allocation the full prospective device counts are14/15. The
character owner has668logical/672allocated bytes. The controlled failed candidate
reaches eight buffer objects/1336logical bytes, but seven backed allocations/
1192bytes; prospective eight allocations would be1344bytes. These are the new
character-set limits, not material-world total memory/RSS bounds.

Material logical payload remains unlit240vertex+72index+40texture-mip bytes;
Lambert384vertex+72index+40texture-mip+288light bytes. Material queried driver
allocation bytes are unavailable in the existing owner and are not replaced by
these logical values. World before/after retention and other unexported rejection
snapshots rely on the producer's executed assertions, separately from these four
independent exported resource witnesses.

Actual evidence charge:221184captured RGBA bytes +24*668snapshot bytes =237216raw
bytes, plus3108encoded PNG bytes =240324total, within the452704predeclared bound
and4MiB. All eight allowed capture requests were used; no capture retry is hidden.
NVIDIA RTX5060Ti, driver raw2605318144, physical Vulkan1.4.357; Vulkan1.0 GRAPHICS
path requested, no COMPUTE requirement, B8G8R8A8_SRGB. Recorded validation and
cleanup errors/warnings/losses are0, synchronization validation requested.

## Actual software and external source binding

Software full actual PNG audit also PASS, independently of the hardware result.
Runtime receipt `head` is null and stays null. Official retained workflow metadata
reports CI48928145558 completed SUCCESS at source
`3e7a2ae6dc3636cf126d01c8070c4bd293055184b3a114c801f5e23c083eec05`;
Ubuntu job150483687157 is the root-supplied job binding. No runtime SHA was filled
by inference. The source/test paths match the hardware's notes-only descendant.

The same eight PNGs/48controls/432pixels/1296RGB components were decoded and
checked. Maximum RGB error is1 at unlit combinedA/body-front-over-material,
pixel(47,27), blue expected188/actual187. Alpha432 and declared-clear288components
remain exact. FullA repeat, all16guarded hash reconstructions, observed per-install
counts2->4, pipeline generations2->3 and allocation categories10/11,6/7,14/15 pass.
Software character allocations are668bytes; failed backed peak1184bytes/seven
allocations, prospective1336bytes/eight allocations. Guards/logical charges and
total evidence240324bytes are the same as hardware.

llvmpipe LLVM20.1.2, physical Vulkan1.4.318, driver raw104865800, Vulkan1.0 GRAPHICS
requested and B8G8R8A8_SRGB. Recorded validation/cleanup errors/warnings/losses0.
All material/character/Lambert WGSL and vertex/fragment SPIR-V fingerprints match
hardware. The material-only image hashes are identical between backends; combined
images differ within the unchanged color gates. No universal cross-driver bit
identity is claimed.

Full software receipt30916bytes SHA-256:
`6fbe3ab3fc000e1773fc2eff34ab9ff70efc05691fa6894945df0088c8a094e5`.
Its JSON tokens exactly match the job log payload; the local file adds only CRLF.
The original30914byte JSON substring SHA is
`3ce152c5e7a626efed91ed8377f7f6d7b011e666a6cac67c3f5685d72fa3f6ac`.
Full job log7962333bytes SHA:
`2a46befe2a946f66ea7510b3db0f440d12371804a145ba6cdeee980db1434470`.

Local full audit results:
`D:/UnturnedRust/agents/agent-3/outputs/gpu015-hardware-v1-independent-audit.json`
and `gpu015-software-v1-independent-audit.json`. Full receipts/PNG hex/raw logs
stay on D; root may copy compact metadata audit summaries into GPU015 notes.
Physical noncoherent/real driver OOM/device-loss remain NOT RUN; host fault
injection is not driver OOM evidence. Original source admission, appearance,
frame/pose/normals/tangents, GPU skinning and performance remain outside this proof.
