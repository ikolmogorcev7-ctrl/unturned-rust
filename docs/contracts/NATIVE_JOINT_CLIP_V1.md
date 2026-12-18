# NATIVE_JOINT_CLIP_V1

Native joint curves for a bounded, opt-in world preview. The clip belongs to a specific validated position cache. All geometry and key data for these checks are authored fixtures. The existing swing probe, one-shot capture, first-person controller and normal launch remain available unchanged.

## Input

Pass `--character-pose-clip PATH` together with the existing [world preview](CHARACTER_WORLD_PREVIEW_V1.md) options. It conflicts with `--character-pose-swing`. The client checks the clip before creating a window. An example file has this shape. Replace the generation with the 64 lowercase hex characters for the intended cache.

```json
{
  "schema": 1,
  "generation": "0d84c0ba3c8034208b653d7bcc0695c34421ecf0d47a6a30679c61987f829e44",
  "duration_ticks": 24,
  "playback": "loop",
  "tracks": [
    {"node": 1, "channel": "ry", "keys": [[0,0,0,0], [9,20,1,-1], [24,0,0,0]]},
    {"node": 2, "channel": "rz", "keys": [[0,0,0,0], [6,-15,2,2], [15,30,0,0], [24,0,0,0]]}
  ]
}
```

- Regular UTF-8 JSON file, 1–69,632 bytes. The 68 KiB budget covers a verified 67,234-byte drinking clip without resampling or dropping keys. The clip and each track are named records. Duplicate fields, unknown fields, extra data, positional records and non-string enum tags fail. Use plain ASCII for the generation and enum names. The client also checks the independent `--character-expected-generation` against the loaded cache. Matching generations protect against accidental mismatches, without establishing the author's intent or the authenticity of a clip.
- Integer duration of 1–60,000 simulation ticks at 60 Hz. Playback is `once` or `loop`. For a loop the endpoint values of each channel must match. Matching tangents at the seam remain the author's choice.
- 1–64 unique (node, channel) pairs. The node is the stable zero-based cache index, independent of palette order or mesh selection. In the world preview the sole root is reserved for placement. An ancestor outside a mesh palette can still move a descendant. Track order is arbitrary.
- 2–1,024 keys per channel, 2,048 in total. Each key is exactly `[tick, value, incoming slope, outgoing slope]` in f32. Slopes are units per tick. The first and last times must be 0 and the common duration. Interior times may be fractional and must be strictly increasing in file order. Each curve uses [scalar Hermite interpolation](NATIVE_SCALAR_HERMITE_V1.md). Each component and sampled value must be finite and at most 1,000,000 in magnitude. Overshoot is checked at the sampled times.
- `rx`, `ry`, `rz` are additive local rotation angles in native degrees. `tx`, `ty`, `tz` are offsets in the parent coordinate system in world units. Missing channels contribute zero. A producer must convert its own coordinates and tangent units explicitly.

## Binding and playback

The client owns decoding, generation checks and basis conversion. The engine's `BoundClip` takes ownership of native curves, validates ranges, sorts targets once and maps tracks on each joint to a shared slot. Its preallocated track vector must have capacity at most 64. Sampling checks the identity of the skeleton Arc, even for equal topology. No JSON or file I/O enters the engine. A clip player owns its own scratch storage.

The presentation time is zero before the first tick. Otherwise it is `ticks - 1 + alpha`, shared with the feet. Once mode holds the last key. Loop mode reduces the integer step modulo duration before adding the fraction. Only the exact seam returns to zero. If rounding up would prematurely reach the seam, the final fractional sample uses the preceding representable f32. There is no time accumulation from render attempts. The first key is sampled before installation, including a nonzero starting pose.

For column vectors the local matrix is `T(rest + offset) · R(rest) · Rz · Ry · Rx · S(rest)`. X acts first on the scaled point. The client builds the native unscaled rest orientation once and retains signed scales. It does not decompose the reflected matrix. Zero deltas restore the original local matrix exactly. The skeleton resolves parent order.

The engine samples all curves before exposing any new deltas. The client composes changed locals in preallocated targets and swaps them into the definition for one [skinned update](SKINNED_UPDATE_V1.md). A failure restores the exact former locals and leaves clock, revision, published channels and both output meshes unchanged. The diagnostic aborts without publishing a PNG. A valid retry is tested at the CPU boundary. Successful unchanged samples advance clock metadata and reuse the published pose. GPU uploads still follow submissions.

The final report uses `character_world.pose_policy = NativeJointClip`. Its `pose_sample` includes the shared clock, channel values in canonical node/channel order, number of keys, node count, revision, reuses, skin count and component byte counts. The existing single and dual swing reports keep their previous shapes. Timing, allocator overhead, the complete skeleton and the GPU resources are outside the reported component sizes.

## Scripted input

With `--player-smoke`, the window requests no initial focus and identifies the automated test in its title. The client ignores live movement, stance, camera keys and mouse capture even if the window gains focus. Escape, F3 and window close remain available. Both simulation clocks select standing unless `--stance-smoke` requests a scripted change. An interactive launch retains live input.

## Reproduce the four-channel check

From the repository on Windows, set `$py` to Python 3 with Pillow and `$layer` to the Khronos validation manifest directory. Use a fresh name per capture. The generator and checker use only the linked two-polygon fixture. Neither reads external game files.

```powershell
$root = 'D:\UnturnedRust\agents\agent-1\outputs'
$name = 'clip-' + [guid]::NewGuid().ToString('N')
$file = "$root\$name.bin"
$meta = "$root\$name-fixture.json"
$clip = "$root\$name-clip.json"
& $py -B tools/qa/pose_fixture.py --linked $file | Set-Content -Encoding utf8 $meta
if ($LASTEXITCODE) { throw 'Fixture failed' }
& $py -B tools/qa/verify_joint_clip.py generate $meta $clip
if ($LASTEXITCODE) { throw 'Clip failed' }
$key = (Get-Content -Raw $meta | ConvertFrom-Json).generation
$run = @('run','--locked','--release','-p','native-client','--bin','native-client','--',
  '--validation','--frames','12','--player-smoke','--smoke-move-ticks','1','--recreate-at-frame','6',
  '--character-world-cache',$file,'--character-expected-generation',$key,
  '--character-skin-ordinal','0','--character-world-root','0',
  '--character-observer=0,1.3,14,0,1.3,10','--character-pose-clip',$clip,
  '--character-png',"$name.png")
$env:VK_LAYER_VALIDATE_SYNC = '1'
$env:VK_VALIDATION_VALIDATE_SYNC = '1'
& ./tools/dev.ps1 -Agent 1 -Jobs 5 -Gpu -VulkanLayerPath $layer -CargoArgs $run > "$root\$name.json"
if ($LASTEXITCODE) { throw 'Clip preview failed' }
& $py -B tools/qa/verify_joint_clip.py check $meta $clip "$root\$name.json" "$root\$name.png" --ticks 12 --ordinal 0
if ($LASTEXITCODE) { throw 'Projection failed' }
```

The independent checker converts Hermite spans to cubic Bézier controls in double precision. It applies the child's X and Z rotations around its own pivot, then parent Y rotation and translation X, and projects the resulting vertices. It tests a visible, unobstructed fixture with zero yaw. A difference must be within one pixel of an outer edge. This is a geometric check of four authored channels. Source clip interpretation, quaternion tracks, blending, root motion, skin materials and a gameplay camera are outside this contract.

## Optional idle and walk pair

The world preview accepts a second loop with `--character-walk-clip PATH`. Supply the idle loop through `--character-pose-clip PATH`. Both files use the format above, each with its own limits and the same required cache generation. Both must loop. Before the window opens the client binds them to the same skeleton, keeping the idle slots first and appending any walk-only joints. At most 128 targets are reserved. Absent channels use zero deltas from rest.

The opt-in preview selects a moving pose for an upright, grounded player with nonzero input and horizontal displacement, excluding climbing. All other states use idle as a preview fallback. No distinct jump, sprint or crouch clip is selected. Each simulation step moves the walk weight by 1/15 toward the selected endpoint. Presentation interpolates the last two weights with the same fraction as the feet. Reversal keeps the current weight and phase. A fresh walk starts at phase zero. Idle follows the simulation clock. A fully faded loop is skipped, including its curve validation at that sample. Translation offsets mix in parent space, rotations follow the shortest quaternion arc before signed rest scale, and a single hierarchy update deforms the meshes together.

The [reference duration](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/CharacterAnimator.cs#L145-L153) is 0.25 seconds. The selection, clocks and interruptible linear envelope are native design choices. SDK state names and timing do not establish matching poses. `NativeLocomotion` reports the idle inputs separately under `idle_tracks`, a second clock and weight under `walk`, and null clocks for inactive loops. `NativeJointClip` keeps its previous fields.

### Reproduce a transition on an authored rig

Run in the existing Agent 1 environment, with the validation directory in `$layer` and Python with Pillow in `$py`. The two loops have independent durations of 120 and 40 ticks. The foot controllers give a precise vertical contact reference. Their authored horizontal speed differs from the scripted sprint, so these checks cannot certify world-space foot locking. This is a fixed observer experiment.

```powershell
$root = 'D:\UnturnedRust\agents\agent-1\outputs'
$name = 'walk-' + [guid]::NewGuid().ToString('N')
$file = "$root\$name"
$key = & $py -B tools/qa/verify_walker.py generate $file
if ($LASTEXITCODE) { throw 'Fixture failed' }
$env:VK_LAYER_VALIDATE_SYNC = '1'
$env:VK_VALIDATION_VALIDATE_SYNC = '1'
foreach ($tick in 1,8,15,20,30) {
  $run = @('run','--locked','--release','-p','native-client','--bin','native-client','--',
    '--validation','--frames',"$tick",'--width','860','--height','360',
    '--player-smoke','--smoke-move-ticks','15','--character-world-cache',"$file.bin",
    '--character-expected-generation',$key,'--character-skin-ordinal','0','--character-world-root','0',
    '--character-observer=2.1,1.35,10.55,0,0.96,9.0','--character-pose-clip',"$file.idle.json",
    '--character-walk-clip',"$file.walk.json",'--character-png',"$name-$tick.png")
  if ($tick -ge 15) { $run += @('--recreate-at-frame','8') }
  & ./tools/dev.ps1 -Agent 1 -Jobs 3 -Gpu -VulkanLayerPath $layer -CargoArgs $run > "$file-$tick.json"
  if ($LASTEXITCODE) { throw 'Preview failed' }
  & $py -B tools/qa/verify_walker.py check "$file-$tick.json" "$file-$tick.png" $tick
  if ($LASTEXITCODE) { throw 'Reference check failed' }
}
```

## Native XYZW rotation tracks (schema 2)

The existing clip options accept either version. Schema 1 retains its strict scalar-only format. Schema 2 requires both a `tracks` list (possibly empty) and a nonempty `rotations` list. All other top-level fields, cache checks, root restriction, interpolation clock and file cap stay the same. Replace the illustrative generation below with the pinned generation of your own rig.

```json
{
  "schema": 2,
  "generation": "0d84c0ba3c8034208b653d7bcc0695c34421ecf0d47a6a30679c61987f829e44",
  "duration_ticks": 8,
  "playback": "loop",
  "tracks": [],
  "rotations": [{
    "node": 1,
    "sign_mode": "shortest_arc",
    "keys": [
      [0, [0,0,0,1], [0,0,0,0], [0,0,0,0]],
      [4, [0,0,1,0], [0,0,0,0], [0,0,0,0]],
      [8, [0,0,0,-1], [0,0,0,0], [0,0,0,0]]
    ]
  }]
}
```

Each key is a tick followed by XYZW value, incoming derivative and outgoing derivative, both in units per tick. The rotation is a local delta applied after signed rest scale and before rest rotation. An XYZW track can share a node with scalar translation. Duplicate rotations and simultaneous Euler channels on that same node in the same clip are rejected. The two formats may be blended across different clips. One quaternion consumes one track and a whole timestamped XYZW record consumes one key. The combined limits remain 64 tracks, 2,048 keys, 2–1,024 keys per curve.

Before binding, the client validates through native-assets. `shortest_arc` aligns adjacent hemispheres and flips both derivatives with their value. At exact orthogonality the input sign is kept. `preserve` leaves authored signs unchanged. A loop compares endpoint orientations up to sign and preserves its last incoming arc. Maximum deviation of the squared key norm from one is 0.0001. The endpoint absolute cosine must be at least 1−10⁻⁸. Adjacent hemisphere selection alone does not constrain the path between keys when derivatives are large.

The engine resolves slots at binding. Each sample searches one interval for all four components, evaluates cubic Hermite in f64 and normalizes the result. A nonfinite vector, component above 1,000,000 in magnitude or norm below 10⁻⁸ aborts the sample. The previous published transforms, vertices and sample report stay intact. The optional report uses `channel: xyzw` for the normalized four-component input. Pair reports use idle inputs and walk time/weight as before. The scheme specifies native data only. It makes no claim of matching external animation formats, pose layers, model coordinates or default clothing.

Targeted tests use `animation_clip::` in native-engine and `character_cpu::bridge::tests::rotation::` in native-client. They cover full turns, different formats on either side of a transition, fractional ticks, the key budget, signed scale, and recovery after cancellation at the midpoint.

### Exact joint targets

In a schema 2 rotation the `node` field may also be an object with exactly `joint` and `parent` records. Both carry `transform` and `owner`. Each identity contains `serialized_file` (string), `path_id` (signed 64-bit integer), `class_id` (signed 32-bit integer), `object_bytes` (unsigned 64-bit integer), and `object_sha256` (64 lowercase hexadecimal digits). Preserve integer precision when generating JSON. Identities must refer to the current cache. Any stale field or a different immediate parent rejects the whole clip. There is no name fallback. The root is reserved for placement. A duplicate rotation is rejected even if one entry uses an index and the other its matching record.

The client resolves identity records together at load through `joint_targets::bind`. The engine gets only validated node ordinals and native keys. Scalar channels continue to use numeric indices. Storage retained by quaternion key vectors counts towards the combined key budget, including spare capacity. At a neutral rotation of either sign the original local basis is reused. Pair blending still chooses the shortest arc separately at each sample. A relative angle crossing 180 degrees during a fade may switch branches and needs a continuity policy for that kind of authored motion.

## Native displacement and scale groups (schema 3)

Schema 3 keeps `tracks` mandatory, permits an optional `rotations` array and requires at least one entry in `vectors`. Explicit null lists are invalid. Schemas 1 and 2 reject `vectors`, including an empty array. All file and aggregate limits remain the same. A grouped record counts as one key regardless of component count. The client resolves both group lists together against the pinned generation, including the immediate parent when an identity is supplied.

```json
{
  "schema": 3,
  "generation": "0d84c0ba3c8034208b653d7bcc0695c34421ecf0d47a6a30679c61987f829e44",
  "duration_ticks": 8,
  "playback": "loop",
  "tracks": [],
  "vectors": [
    {"node": 1, "kind": "translation", "keys": [
      [0, [0,0,0], [0,0,0], [0,0.02,0]],
      [8, [0,0,0], [0,-0.02,0], [0,0,0]]
    ]},
    {"node": 1, "kind": "scale", "keys": [
      [0, [1,1,1], [0,0,0], [0,0,0]],
      [4, [1,1.05,1], [0,0,0], [0,0,0]],
      [8, [1,1,1], [0,0,0], [0,0,0]]
    ]}
  ]
}
```

Replace the example generation with the pinned generation of your own rig. Each key supplies a tick, XYZ value, incoming derivative and outgoing derivative per tick. The engine evaluates the three coordinates together in f64. Translation adds an offset in the parent frame. It conflicts with any scalar translation on that node in the same clip. Scale multiplies the signed rest axes before the local rotation and rest orientation. A node can have one group of each kind. Groups use the same ordinal or full joint and parent syntax as rotations. The root stays reserved for placement.

Scale factors must be positive at every key and every sample the client evaluates. The engine does not certify unsampled times between keys. Overshoot beyond the component bound, zero after narrowing to f32, or a singular resulting transform aborts the pose. Both meshes, the revision and the reported sample retain the last successful state. A later valid sample may proceed. During a fade a missing offset is zero and a missing multiplier is one. Positive multipliers blend linearly before signed rest scale is applied. These rules describe native clips and synthetic verification only.

Targeted filters are `animation_clip::vector::` in native-engine and `character_cpu::bridge::tests::vector::` in native-client.

## Two-contact preview timing

`--character-step-sync` opts a pinned idle/walk pair into a loop with alternating foot plants at half-duration and at the wrap. Use it only with clips authored for those positions. No bone search, additional sound trigger, root motion or foot locking occurs. The client follows standing ground movement intent, including blocked movement. Other stances and airborne ticks fade the walk out. The original 15-tick weight transition stays independent.

The audio observer reports a request, a clock restart without a step, or seconds left. The client spreads the remaining swing over the fixed intervals up to the strict deadline. On a request, the last point of the tick reaches the marker even if playback is unavailable. A pause holds the phase until a silent deadline or handled landing settles the foot at the nearest planted pose. This prevents a nearly complete swing stretching across a fresh period. Sampling interpolates within each tick, including the wrap. Rendering again never advances the timer. The report adds `walk.phase_source = "footstep_requests"` after the first timed tick.

With two clips the preview shares one authored movement between both speeds. Ground slip and acoustic output timing need independent validation.

## Walk and sprint transitions

The pinned SDK selects moving states in PlayerAnimator.cs lines 932–1014 and uses a 0.25 s crossfade in CharacterAnimator.cs lines 11 and 145–153. The preview uses its own linear envelope and shared phase. A fully idle start fades directly into the requested gait. A stop freezes the gait ratio as movement fades out. A change during movement adjusts the ratio by 1/15 each tick.

When run.json is present both loops sample the same fraction of a cycle, even at different durations. Local movements are blended before applying the idle transition and rest transform. Missing joints contribute rest. Zero-weight inputs are skipped. The binding table is built once. A failed sample retains the entire previous publication, including reported times and weights. The optional run object and the walk object each report their effective weight. Idle receives the remainder. This transition has no independent upper-body layer.
