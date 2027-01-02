# GPU-014 independent capture/resource audit

This is a small integration audit of authored diagnostic fixtures. It does not
run Vulkan, regenerate renderer pixels or establish original character parity.
The immutable input API and root/backend responsibilities are described in INPUT.md.

## Helper and reproducible scope

`verify-captures.js` runs on Node6 with built-in fs/path/crypto/zlib/assert only.
It accepts the full local receipt and an optional NEW result under the Agent3 D
outputs directory. A third optional argument selects a local PNG directory for
old receipts; `--metadata-only` instead explicitly skips PNG reading. Results use
`flag:'wx'`, preserving earlier receipts/audits.

For new receipts, the helper consumes `image.png_hex` directly. It validates
canonical hex and <=4096 encoded bytes BEFORE Buffer construction, the exact
declared byte count and SHA, all PNG chunk CRCs, RGBA8/noninterlaced IHDR, complete
IEND and bounded streaming zlib output. Authored PNG filters0..4 are decoded.
Decoded RGBA dimensions/size/SHA must match the receipt. The reader is scoped to
these authored bounded captures, not a general original-asset image importer.

Expected colors are independently calculated from authored linear tints and
the standard piecewise linear-to-sRGB function. Expected coverage uses scalar
f64 projection of the declared native source corners, A/B translations, two
asymmetric model frames, fixed RH65-degree/.05..300 camera and nearer-depth
selection. Overlay includes the declared earlier legacy triangle. No captured
pixel supplies expected data or masks. Every reported center is cross-checked
against that independent calculation, then every pixel in its3x3 neighborhood
is decoded and checked. RGB uses the fixed2-level gate, alpha255 and clear are
exact. The two ordinary fixture images are additionally checked entirely clear.
They are empty diagnostic fixtures, not a substitute for Tutorial regressions.

Resource hashes are reconstructed independently from authored source f32 values,
f32 native translation arithmetic, ordered u32 indices and64-byte canonical A5
guards. The audit checks static/index hashes, A/B repeats, identities, counters,
CPU-invalid retained snapshot, reinstall and resize residency, and allocation
requirements/old+candidate peaks. It distinguishes buffer objects from allocated
memory and backed logical bytes. No live Vulkan objects are accessed.

The full receipt serializes ten resource summaries, including the rejected-input
snapshot; seventeen snapshots were executed/charged by the producer. The seven
other live-only snapshots are covered by runtime assertions but are not claimed
as independently raw-reconstructed here. Likewise a failed candidate's immediate
before/after equality is asserted by the GPU test; the receipt exposes its peak
report and the subsequent retained-owner frame.

## Hardware evidence

The first hardware receipt is from source
`491d0977008801b79f3a2aacfdfa37e2d495f38d6cd5e411fbd6478e88f5e9a9`.
The PNG transport version is from
`64f17038fbdbfae20883784bd9bc1e8cd3faaf27ec7d0e306bc46e408314bc0f`.
Both were independently audited on the retained local evidence. All eleven PNG
hashes AND decoded RGBA hashes are identical between versions, as are controls,
resource/candidate reports, device and source/SPIR-V fingerprints.

Hardware v2 local audit:

- 11 images, 54 controls, 486 neighborhood pixels: 1458 RGB components and 486 alpha checks.
- Maximum actual RGB error0 with fixed allowance2. Clear checks828components
  are exact; the whole two ordinary images contain51456exact clear pixels.
- Minimum independent3x3 edge distance2.690656278066414px.
- Ten recorded resource summaries,40independently reconstructed guarded hashes.
- Old installed set remains four buffers,1352logical/1368allocated bytes, with
  two index uploads/24bytes across six position updates. Reinstallation creates
  a different owner; its three updates preserve indices and survive resize.
  Nine character frames total give18draws and7344position payload upload bytes.
- Failed fourth candidate allocation: eight buffer objects/2704logical bytes,
  seven backed allocations/2596bytes; prospective eight allocations/2736bytes.
  Successful replacement reaches eight allocations/2736bytes. Four other live
  explicit device allocations make the prospective total12.
- Raw captures1001472B plus17*1352snapshot bytes =1024456B. Encoded PNG transport
  adds6921B: total1031377B, below the declared3081920B and4MiB limit.
- NVIDIA RTX5060Ti, Vulkan1.0 requested/physical1.4.357, SRGB target, GRAPHICS path,
  no COMPUTE prerequisite. Recorded validation and teardown errors/warnings0.

Raw receipts/images remain local; metadata audit result copies are committed here:
`D:/UnturnedRust/agents/agent-3/outputs/gpu014-hardware-v1-independent-png-audit.json`
and `gpu014-hardware-v2-independent-png-audit.json`. Full receipts/PNG hex stay on
D; compact committed receipts must omit transport hex. Root STATUS binds the
exact test commands, heads, worker/CI run and other Renderer regressions.

## Initial software receipt and limits

The first software receipt from CI48884164644 has no transported PNG bytes.
Only its54REPORTED center values and resource metadata were independently
checked: center RGB maximum error1, reported alpha/clear exact,40guard hashes and
all phase/candidate/counter checks passed. Steady allocations1352B; failed peak
seven allocations/2564B, successful peak eight/2704B. Runtime head remains null.
Its result explicitly says `complete_PNG_audit:false`; no actual3x3/full-image
software PNG success is inferred from that receipt.

## Self-contained software evidence

The software v2 receipt separately passed the FULL same helper, including actual
PNG pixels. CI48886104439, Ubuntu job150340440557, tested source
`64f17038fbdbfae20883784bd9bc1e8cd3faaf27ec7d0e306bc46e408314bc0f`.
Runtime `head` remains null; that SHA/run/job is the external workflow binding,
not an invented runtime field. Full local receipt SHA-256:
`83b001f978fd509b720c2c7bc76df535cba32e7ac1486cadbd0d15476476546c`.

- 11 bounded embedded PNGs passed CRC, streaming decode, image dimensions and
  PNG/decoded-RGBA SHA checks. All54controls/486neighborhood pixels were checked:
  1458RGB components,486alpha and828exact clear components. The two whole ordinary
  images contain51456exact clear pixels.
- Maximum actual RGB error1, below the unchanged2-level gate. A designated worst
  component is pose-0/far-only control, pixel(90,52), green: expected188/actual187.
  Alpha255 and declared clear remain exact. The independent edge margin minimum
  stays2.690656278066414px.
- Ten recorded resource summaries/40independently reconstructed guarded hashes
  pass. Counters, persistence, rejection, reinstall and resize follow the same
  six old-set/three new-set frame sequence. Steady allocations1352B, failed peak
  seven allocations2564B, successful peak eight allocations2704B. Buffer-object
  peak8/logical2704B and prospective total device allocations12 remain bounded.
- PNG transport6925B plus raw/snapshot1024456B totals1031381B, below the predeclared
  3081920B and4MiB. No limit or image criterion was changed after output.
- All eleven PNG AND decoded RGBA hashes are unchanged from software v1, as are
  controls, counters, guarded hashes, candidates, source/SPIR-V fingerprints and
  device capabilities. The worker's reported heap capacity changed from
  16464277504B to16760320000B; each actual requirement fits either. Heap capacity
  is physical-worker metadata, not a retained renderer allocation or RSS bound.
- llvmpipe LLVM20.1.2, physical Vulkan1.4.318, Vulkan1.0 graphics path requested,
  B8G8R8A8_SRGB. Recorded Khronos/synchronization-validation through teardown has
  zero errors, zero warnings and zero cleanup device losses.

The raw receipt/PNG payload is retained only on D. The metadata audit summary
is copied to software-v2-audit.json; its original result path is:
`D:/UnturnedRust/agents/agent-3/outputs/gpu014-software-v2-independent-png-audit.json`.
No raw PNG hex belongs in the committed compact receipt; its original full
receipt/hash/path is retained separately by the root collector.

Physical noncoherent execution remains NOT RUN when all four buffers are coherent.
Device-loss injection, unknown-idle failure injection, original source admission,
appearance/pose/normal/tangent parity, GPU skinning and performance are not proved
by these captures. CPU classification tests and reviewed cleanup code are
separate evidence, not injected GPU failures.
