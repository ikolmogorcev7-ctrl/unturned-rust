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

Execution status: independent pre-GPU reference PASS. Actual GPU015 receipt audit
has NOT RUN yet at this checkpoint; root records later hardware/software commands
and exact heads. Physical noncoherent/real driver OOM/device-loss, original source
admission/appearance/frame/pose/normals/tangents and performance remain NOT RUN or
outside this diagnostic proof. Runtime head null is preserved; CI binding is
external metadata, never filled by inference.
