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

- Regular UTF-8 JSON file, 1–65,536 bytes. The clip and each track are named records. Duplicate fields, unknown fields, extra data, positional records and non-string enum tags fail. Use plain ASCII for the generation and enum names. The client also checks the independent `--character-expected-generation` against the loaded cache. Matching generations protect against accidental mismatches, without establishing the author's intent or the authenticity of a clip.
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
