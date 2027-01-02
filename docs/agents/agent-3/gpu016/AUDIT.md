# GPU-016 independent numeric receipt audit

Assigned base: `f6d29398357fc6740da7d2fb87afcd9d959f7c8906968a43fc72b07bfdaaa7ca`.
`verify-memory.js` uses Node6 built-ins only. It reads numeric receipts and
canonical WGSL hashes; it performs no Vulkan call, frame capture or PNG decoding.
Result writes require a NEW own-Agent3 D output path and preserve earlier data.
The audit checks exact safe-integer values for these tiny driver requirements;
unsupported numbers beyond JavaScript's exact integer range fail explicitly.
The separate Rust CPU tests cover full u32/u64 overflow semantics.

## Checked evidence

Both hardware and software PASS independently. Per backend:

- Two profiles, 14 ordered lifecycle stages, 30 summary objects/180 Usage records.
- 14 saved-vs-fresh-query equalities, 14 baseline lifecycle equalities and 14 matches
  against the existing material allocation-count getter.
- All six categories are checked for zero/live consistency and independently
  recomputed resident/tracked sums. Geometry/images/light are counted once;
  staging is zero after construction and stays excluded from resident.
- Actual legacy Renderer returns None; capture requests0 and PNG bytes0.
- Character install/draw, controlled BeforeAllocation refusal, retry, resize,
  finish/remove and following material-only draw retain the material summary.
  Failed character replacement keeps its prior per-install success counters.
- Canonical material/Lambert/character WGSL hashes agree with current unchanged
  source. Recorded validation and teardown errors/warnings/cleanup losses are0.

The fresh-query oracle in the reviewed cfg(test) source queries the SAME live
buffer/image requirements again and does not read the new saved size fields.
The independent JavaScript audit checks those recorded query values; it does
not itself query the driver. Baseline logical upload/residency values are present
in the receipt; their before/after equality additionally uses executed producer
assertions rather than invented per-stage world dumps.

## Successful requested material allocation bytes

| Backend/profile | Geometry | Two images | Optional light | Resident/tracked bytes | Allocations |
| --- | ---: | ---: | ---: | ---: | ---: |
| NVIDIA unlit-v2 |208|2048|0|2256|3|
| NVIDIA Lambert |304|2048|320|2672|4|
| llvmpipe unlit-v2 |208|1024|0|1232|3|
| llvmpipe Lambert |304|1024|288|1616|4|

Retained staging is0allocations/0bytes in EVERY observed stage. These are
successful requested allocation sizes, not logical texture bytes, physical
residency or total VRAM/RSS. For example logical mip payload remains40bytes while
the two image allocations request2048bytes on NVIDIA and1024on llvmpipe. Logical
LIGHT_BYTES remains288 even where the NVIDIA UBO requests320. Driver-dependent
request sizes are expected to differ; saved sizes equal fresh requirements on
each backend, and no new byte budget/fallback was imposed.

Renderer depth is separate and character uses four separate allocations:
632bytes on NVIDIA and608on llvmpipe. Complete device allocation counts are4/5
before character,8/9while installed and4/5after removal. None of those extra
owners leaks into material categories. The host-injected failed character
candidate reaches seven old+candidate allocations:1124bytes NVIDIA/1076llvmpipe,
with prospective eight allocations1264/1216bytes and whole-device counts12/13.
It is a character retention check, not material constructor/driver OOM proof.

## Exact source and receipt bindings

Hardware runtime head:
`6a60cedc980751d24747b23562e50545c1151de678f0a9552fbb7c4d62eb1ec9`.
NVIDIA RTX5060Ti, driver raw2605318144, physical Vulkan1.4.357; existing Vulkan1.0
GRAPHICS path and B8G8R8A8_SRGB. Full receipt23559bytes (below65536), SHA-256:
`a8aee4e9d8dc9e07212a735c47bd7dfc8a235cb60046bc2247c83f3e458a3409`.

Software runtime head remains null. External source binding is the same worker
head6a60ced above, workflow48963013217, Ubuntu job150596403216. The independently
read actual checkout from the job log is PR-merge commit
`88318e5f435698b4cca687cdb6df88121d6588e46088a8de989ce4e9eb4ab9b6`.
These are separate identities; no external SHA replaces the unset runtime field.
Root verified source CI SUCCESS4/4. The retained workflow JSON was downloaded
earlier while in_progress; it is not misrepresented as a final-status snapshot.

llvmpipe LLVM20.1.2, driver raw104865800, physical Vulkan1.4.318. Local software
receipt23509bytes contains the original23507byte JSON plus CRLF; payload tokens
match the job log exactly. File SHA:
`733ec9af23d3ee95ecc72a35d3b25cbc34ffc878aab3099d6fd42a1f81bb7a5d`.
Original JSON SHA:
`2b42789bf734f87e70c7d9c6042338260deedf91ece3aab91788843e6c74318e`.
The Git `software-receipt.json` is this exact 23507-byte JSON payload with no
ending newline, SHA `2b42789bf734f87e70c7d9c6042338260deedf91ece3aab91788843e6c74318e`.
It deliberately omits only the own-D transport CRLF. The original 23509-byte
own-D receipt remains unchanged with SHA `733ec9af23d3ee95ecc72a35d3b25cbc34ffc878aab3099d6fd42a1f81bb7a5d`.
The 23559-byte hardware Git receipt has no ending newline and retains the
original `a8aee4e9d8dc9e07212a735c47bd7dfc8a235cb60046bc2247c83f3e458a3409` SHA.
Full job log7993836bytes SHA:
`bd449790a3e85ba353a5ea2d569b7b2c6a1c9a1d0c991dd54e0a6f237a28fc0a`.

Local full audit results:
`D:/UnturnedRust/agents/agent-3/outputs/gpu016-hardware-v1-independent-audit.json`
and `gpu016-source-software-v1-independent-audit.json`. Root may retain compact
numeric receipt/audit copies in GPU016 notes; raw logs remain on D.

## Limits

Real material allocation/bind/map OOM, device-loss/unknown-idle injection and a
physical noncoherent branch were NOT RUN. Positive retained staging was covered
by pure numeric CPU cases, not observed in returned successful GPU constructors.
Existing owner idle-error handling was not rewritten or newly certified. This
zero-capture observability test does not establish RGBA parity, original source/
appearance/frame/pose correctness, shader parity, GPU skinning or FPS.
