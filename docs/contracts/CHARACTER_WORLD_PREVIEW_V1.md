# CHARACTER_WORLD_PREVIEW_V1

B2B2E adds an opt-in scene diagnostic to native-client. It supports finite captures and a [live view](#live-view). It draws one CPU-deformed mesh with the existing scene and depth pass. Standard gameplay, capture, CPU diagnostic and one-shot framing remain separate. The fixed observer does not follow the player. The default pose stays static. Choose either the optional local-axis diagnostic below or a [native joint clip](NATIVE_JOINT_CLIP_V1.md) using `--character-pose-clip PATH`. An optional [idle and walk pair](NATIVE_JOINT_CLIP_V1.md#optional-idle-and-walk-pair) follows grounded movement. This preview has no gameplay camera, automatic LOD or material selection.

## Placement

The input is an existing admitted UPOSCHR1 plus a required generation, ordinal and caller-selected root. Only one parentless node with exactly unit scale is accepted. A root is an explicit test anchor. This check by itself cannot establish foot contact, the authored forward axis or the intended gameplay parent.

1. Validate all original transforms and both skins. For this path alone replace the sole root translation and rotation by identity **before** f32 evaluation of descendants. Since every node belongs to that root, this factors out the same rigid transform from all palettes. It avoids subtracting two distant rounded positions. The immutable input, skin weights, bind transforms, winding conversion and generation remain unchanged.
2. Select that root for every ordered mesh. A failure even on the last unselected mesh prevents publication. By default deform once with the serialized descendants. Install one plan, keep its handle across swapchain changes. Indices upload once. CHARACTER_DRAW_V1 still uploads local positions on every submission. The revision is local metadata and cannot justify skipping an upload.
3. Draw with column vectors and `T(presentation_feet) * Ry(-yaw)`. Native forward is −Z at zero yaw and +X at positive π/2. Pitch and eye height do not rotate or offset the mesh. The visual origin uses the exact same fixed-step interpolation sample as the eye query. One-tick scripted checks use the latest completed state. There is no correction from a bounding box.
4. The explicit view uses `--character-observer=X,Y,Z,TX,TY,TZ`, a fixed eye and target in native coordinates. Each component is finite and bounded by 100000 in magnitude. Coincident and near-vertical views fail. In JSON, `player.camera_position` remains the controller eye, and `character_world.observer_eye` and `observer_target` give the rendered view. Top-level camera interpolation describes the controller sample.

A capture requires 1–60000 presentations. Default extent is 512×384, maximum 1024×768. A minimized or empty window, an excessive extent or eight missed presentations abort this run. These bounds cannot interrupt a driver call that never returns. The PNG is written for the last presented frame, decoded and published using create-new semantics after shutdown validation, under UNTURNED_AGENT_OUTPUTS. The image may legitimately include occlusion, arbitrary background or no visible model. Tint candidates alone cannot prove visibility. No extra capture, report, world save/load, headless or audio mode can run alongside this diagnostic. The result goes to stdout.

## Reproduce with the authored synthetic marker

From the repository on Windows, set `$py` to Python 3 with Pillow and `$layer` to the local directory containing the Khronos validation manifest. Keep the active runtime on D. The generator and checker do not read external game content.

```powershell
$root = 'D:\UnturnedRust\agents\agent-1'
$name = 'world-' + [guid]::NewGuid().ToString('N')
$file = "$root\outputs\$name.bin"
$fixture = & $py -B tools/qa/world_fixture.py $file | ConvertFrom-Json
if ($LASTEXITCODE) { throw 'Fixture failed' }
$run = @('run','--locked','--release','-p','native-client','--bin','native-client','--',
  '--validation','--frames','20','--player-smoke','--recreate-at-frame','10',
  '--character-world-cache',$file,'--character-expected-generation',$fixture.generation,
  '--character-skin-ordinal','0','--character-world-root','0',
  '--character-observer=3,2.4,14,0,1,10','--character-png',"$name.png")
$env:VK_LAYER_VALIDATE_SYNC = '1'
$env:VK_VALIDATION_VALIDATE_SYNC = '1'
& ./tools/dev.ps1 -Agent 1 -Jobs 5 -Gpu -VulkanLayerPath $layer -CargoArgs $run > "$root\outputs\$name.json"
if ($LASTEXITCODE) { throw 'World preview failed' }
& $py -B tools/qa/world_verify.py --png "$root\outputs\$name.png" --eye 3 2.4 14 --target 0 1 10 --feet 0 0 7.66666667 --yaw 0
if ($LASTEXITCODE) { throw 'Silhouette verification failed' }
```

The unobstructed view assumes the authored demo spawn and 20 scripted ticks of forward speed 7 at 60 Hz. The independent f64 checker uses the original synthetic local points and expected feet, with a two-pixel uncertainty near projected triangle edges. It checks all definite interior and exterior pixels, bounding box, distributed controls and opaque tint. `--self-test` separately rejects a frozen marker, doubled motion and translation, a retained root transform, wrong yaw sign and one extraneous tint pixel. Depth reversal with a foreground object is checked separately by GPU-019.

## Optional pose update in the world loop

Use `--character-pose-swing NODE,AXIS,DEGREES,PEAK_TICKS` only with the bounded world preview. For two tracks, put both specifications in the same argument separated by a single slash. This is a geometric test. It makes no claim about a game's authored rig semantics, gait, clip playback, bone mapping or choice of material. Without this option the one-shot behavior and JSON stay unchanged.

- Pick an existing non-root node at index 0 through 255. The local axis is lowercase `x`, `y` or `z`. A signed peak angle must be finite, at most 180 degrees in magnitude and nonzero after conversion to a half angle in radians. A half period takes 1 through 30000 simulation ticks.
- The controller and pose use the same presentation fraction. For zero completed ticks use the rest pose. Otherwise sample at `ticks - 1 + alpha`, with alpha equal to 1 in the deterministic probe. Reduce the integer tick modulo twice the half period before adding the fraction. No time accumulates from redraw attempts or GPU presentation count. A real-time retry can legitimately see a later simulation time.
- The three native [Hermite keys](NATIVE_SCALAR_HERMITE_V1.md) are 0, the requested angle and 0, with zero slopes at normalized times 0, 1 and 2. Reflect the original translation and rotation into native space once. Apply `T · R · Rdelta · S` from the saved input on each changed angle. Use the original local matrix exactly at zero. Only the observer placement handles the root.
- [SKINNED_UPDATE_V1](SKINNED_UPDATE_V1.md) evaluates all ordered meshes before the selected positions become visible. A failed deformation restores every changed local transform, leaves sampling metadata and committed CPU data intact and terminates the diagnostic without publishing a PNG. A failure during GPU submission still aborts the run. There is no transactional rollback of GPU submissions.
- Reuse the CPU revision only when all sampled angles are unchanged. Draw with the existing installation and upload positions for each submission, including after a swapchain rebuild. The selected indices move to the plan at startup. Other CPU indices are discarded. The cache is released, while prepared geometry, the instance, ordered outputs and their scratch storage survive only in the opt-in moving path. This path adds one fixed state allocation and three engine-owned keys per active track. No per-sample vertex array, pose, thread pool or report object is created on success.
- Only a successful final capture adds `character_world.pose_sample` and sets `pose_policy` to `DiagnosticLocalSwing`. The sample lists the node, track, completed ticks, fraction, final angle, number of evaluated skins, reused samples, local rig revision, boxed state size and logical key bytes. The local revision starts at 1 for the validated rest pose. It is independent of the number of GPU uploads. These byte counts exclude referenced storage and allocator overhead.

### Reproduce a half cycle with authored geometry

Use the Python and validation layer paths set above. The first scripted tick moves forward, then the feet stay fixed for these 12 ticks. The stationary and rotating pieces share no vertices. No game installation or installed cache is needed.

```powershell
$root = 'D:\UnturnedRust\agents\agent-1'
$name = 'swing-' + [guid]::NewGuid().ToString('N')
$file = "$root\outputs\$name.bin"
$meta = "$root\outputs\$name-fixture.json"
& $py -B tools/qa/pose_fixture.py $file | Set-Content -Encoding utf8 $meta
if ($LASTEXITCODE) { throw 'Fixture failed' }
$key = (Get-Content -Raw $meta | ConvertFrom-Json).generation
$run = @('run','--locked','--release','-p','native-client','--bin','native-client','--',
  '--validation','--frames','12','--player-smoke','--smoke-move-ticks','1','--recreate-at-frame','6',
  '--character-world-cache',$file,'--character-expected-generation',$key,
  '--character-skin-ordinal','0','--character-world-root','0',
  '--character-observer=0,1.3,14,0,1.3,10','--character-pose-swing','1,z,60,12',
  '--character-png',"$name.png")
$env:VK_LAYER_VALIDATE_SYNC = '1'
$env:VK_VALIDATION_VALIDATE_SYNC = '1'
& ./tools/dev.ps1 -Agent 1 -Jobs 5 -Gpu -VulkanLayerPath $layer -CargoArgs $run > "$root\outputs\$name.json"
if ($LASTEXITCODE) { throw 'Pose preview failed' }
& $py -B tools/qa/verify_pose_swing.py $meta "$root\outputs\$name.json" "$root\outputs\$name.png" --angle 60 --ordinal 0
if ($LASTEXITCODE) { throw 'Pose projection failed' }
```

With new filenames for each run, 6, 12 and 24 scripted ticks give angles of 30, 60 and 0 degrees. Use a recreate index smaller than the selected run length. The verifier derives the target geometry from the independently supplied angle, native fixture points and logged camera and foot placement. It accepts differences within one pixel of an outer edge and requires visible controls on each piece. It assumes zero yaw, unique tint, no occlusion and this synthetic fixture. To test the placement itself, compare the logged coordinates against an independent control.

### Checking rotation in depth

For a nonzero depth change, select ordinal 1 and replace the swing argument in the 12-tick example with `1,x,55,12`. Pass `--axis x --angle 55 --ordinal 1` to the verifier. Repeat with negative 55 degrees and with the Y axis, changing the client and verifier arguments together. Use a fresh output name each time. The verifier defaults to Z so existing calls keep the same meaning.

The verifier takes the expected axis and angle from the test, checks the reported sample, rotates the moving points about the native pivot and projects the resulting depths. A positive quarter turn maps +Y to +Z about X, +Z to +X about Y and +X to +Y about Z. Only use poses with visible controls on both parts and nondegenerate projected faces. A silhouette alone cannot establish depth ordering between overlapping faces of the same tint.

### Sampling two joints together

Use one or two tracks on distinct, existing non-root nodes. Each segment has a maximum of 48 bytes and its own axis, signed angle and period. The root stays under the player's placement. The tracks can have a parent-child relationship or be independent. Their order in the command does not change the hierarchy.

1. Sample both curves with the same completed tick count and interpolation fraction. Reduce ticks with each period separately. Recompute the changed local matrices from their stored bases. A local error leaves the previous inputs intact.
2. Swap prepared locals into the definition and run one [skinned update](SKINNED_UPDATE_V1.md) for all meshes. The skeleton resolves world matrices in hierarchy order. A parent rotates the child's offset as well as its orientation. When only the parent angle changes, the child's local matrix remains valid and its world matrix is still reevaluated.
3. Restore every changed local on failure. Publish the time and both angles only after success. A changed pose advances the CPU revision once. An unchanged pair updates time and the reuse count without a new revision. Unchanged GPU upload rules apply.
4. A single track keeps the flat report. With a pair, the five per-track fields move to two objects in `pose_sample.tracks`, in command order. Clock, revision, reuse count, evaluated mesh count and bytes stay at sample level. Each active curve has three 16-byte logical keys.

For an independent reproduction, generate the fixture above with `pose_fixture.py --linked` and use its new generation. It has a parent at (0, 1, 0) and a child displaced by (0.5, 0, 0). The moving polygon is bound to the child. Keep the observer, one scripted movement tick and the existing 512×384 extent. Replace the swing argument with `1,y,40,6/2,z,50,12`. Recreate the swapchain halfway through each run. Use fresh output filenames.

| Completed ticks | Parent Y | Child Z | Control |
| --- | --- | --- | --- |
| 6 | 40° | 25° | Both ordinals separately, also reverse the track order on ordinal 0 |
| 12 | 0° | 50° | Child alone away from rest |
| 24 | 0° | 0° | Compare with the same tick without swing |

For the first line, invoke `verify_pose_swing.py fixture.json report.json frame.png --ordinal 0 --axis y --angle 40 --child-axis z --child-angle 25`. The checker uses the rest pivots from the fixture. It rotates the point about the child's rest pivot and then about the parent, independently of command order. This calculation assumes identity rest rotations and unit scales for this fixture. It is not a general rig evaluator.

The parent-relative convention agrees with the public definitions of [local rotation](https://docs.unity3d.com/6000.0/Documentation/ScriptReference/Transform-localRotation.html) and [local position](https://docs.unity3d.com/6000.0/Documentation/ScriptReference/Transform-localPosition.html). These are semantic references only. The numeric checks use authored fixtures and scalar geometry. They do not compare two running engines or verify clip interpolation, blending, retargeting or root motion.

## Opaque surface

The optional unlit world preview takes all four flags alongside the pinned position cache, mesh ordinal, root, observer, frame limit and PNG name.

| Flag | Input |
| --- | --- |
| `--character-uv PATH` | [UVPAIR01](UV_PAIR_STREAM_V1.md) in cache vertex order |
| `--character-colour PATH` | SURFRG01 for all ordered meshes |
| `--character-colour-sha256 HEX64` | Independent SHA-256 of the entire colour file |
| `--character-image-sha256 HEX64` | Independent key of the selected image |

The producer supplies the expected keys separately. Hashing an unknown file and treating the result as its own trusted key defeats that check. The CPU-only diagnostic still accepts UV alone with frame nodes and generation. World preview without these four options uses the existing tint.

SURFRG01 starts with eight ASCII magic bytes, the 32-byte position generation, SHA-256 of the complete UV file including its trailer, and a u32 record count. Each record contains its zero-based ordinal, width and height as u32, the 32-byte image key and tightly packed RGBA8 sRGB in top-to-bottom order. Integers are little-endian. The key hashes the encoded dimensions followed by those pixels. Every alpha byte must be 255. One or two records are allowed with at most 32 MiB of pixels total, plus a 76-byte header and 44 bytes of metadata per image. No trailing data is allowed.

Before creating a window, decode and hash one bounded UV byte slice, check the pinned colour file and validate every image including unselected ones. Check the selected ordinal, identities, vertex count and image key. Only the chosen UV and pixels are copied for installation. The GPU retains a separate UV buffer and a single sRGB texture with nearest filtering and edge clamping. The vertex shader passes through UV in bind order. Only positions change with the pose. A swapchain rebuild recreates the pipeline and retains the static resources. The report distinguishes input pixel bytes from texture upload bytes including mip levels.

### Reproducing the pair test

1. Run `python -B tools/qa/surface_fixture.py --rig pair OUTPUT` with a fresh agent output directory. It emits positions.bin, mesh.uv and colour.rgba. Its JSON provides the independently generated generation, colour_sha256 and image_sha256 array.
2. Run the release client under the GPU wrapper with validation, one mesh ordinal at a time, root 0, `--character-observer=0,1.3,14,0,1.3,10`, the four flags above, a fresh PNG name and `--width 512 --height 384 --player-smoke --smoke-move-ticks 1 --frames 12 --recreate-at-frame 6`. Save stdout as JSON. For the second pose add `--character-pose-swing 1,z,60,12`.
3. Run `python -B tools/qa/verify_surface.py REPORT PNG --ordinal 0 --angle 60` with the actual ordinal and angle (0 or 60). The independent pixel calculation excludes ambiguous triangle and texel boundaries. See [measurements](../reports/2026-12-15-integration-27.json) for the controls on both devices. The walking smoke run uses another fixture and has no independent pixel oracle.

## Pinned preview selection

`--character-preview PATH --character-preview-sha256 HEX64` selects a complete mesh, surface and optional motion set instead of the individual character flags. For a capture continue to pass `--character-observer`, `--frames` and `--character-png` separately. The renderer defaults to 512 × 384. The descriptor cannot override window, observer, output or scene settings.

The caller supplies a trusted digest of the exact JSON file. The client reads at most 4,096 bytes and hashes that same buffer before parsing. Use a single UTF-8 JSON object with unique named fields. Unknown keys, positional arrays, nulls and unsupported versions are invalid. Keys are lowercase 64-digit hexadecimal strings. The required scalar fields are `schema` (1), `root` (0–255) and `skin_ordinal` (0 or 1). The actual cache must contain the selected skin and its sole unparented root must have unit scale.

| JSON field | Fixed sibling file | Check |
| --- | --- | --- |
| `generation` | `positions.bin` | UPOSCHR1 generation verified against the actual payload |
| `colour_sha256` | `colour.rgba` | Entire SURFRG01 file, including its binding to the exact `mesh.uv` file |
| `image_sha256` | Selected record in `colour.rgba` | Width, height and raw RGBA8 of the selected skin |
| `idle_sha256` (optional) | `idle.json` | Entire native clip file, then the existing generation and track checks |
| `walk_sha256` (optional) | `walk.json` | Same checks. Requires idle and two looping clips |

All filenames are relative to the descriptor's parent directory, regardless of the working directory. No path is taken from JSON. Regular file checks follow the filesystem's normal link resolution. The caller chooses a trusted directory and supplies keys independently of untrusted data. Only named clips are opened. No new file opens, hashing or selection happen in the draw loop. With a valid descriptor the world report includes `preview_sha256`. Manual previews omit it.

### Reproduce a transition

Run `python -B tools/qa/preview_fixture.py --rig walker --ordinal 0 NEW_DIRECTORY`. The generator prints the expected test keys and writes all six files in a new directory. Omitting the directory prints the same keys from authored inputs without reading the files. Through the GPU wrapper, run the release client with the following arguments, replacing PATH and HEX64 with the generated preview.json path and preview_sha256 value. Choose a new PNG name for each run.

```text
--character-preview PATH --character-preview-sha256 HEX64
--character-observer=2.1,1.35,10.55,0,0.96,9.0 --character-png preview-walk.png
--validation --player-smoke --smoke-move-ticks 12 --frames 12 --recreate-at-frame 6
```

The final tick is 12 out of a 15-tick transition. Compare the output with the same model and explicit arguments. For a static check use `--rig pair` and either ordinal in a fresh directory, the front observer above and one movement tick. Run verify_surface.py with angle 0. See the [integration results](../reports/2026-12-15-integration-28.json).

## Live view

To watch an authored character in the world, pass `--character-live` with the pinned preview and a fixed observer. This mode accepts interactive movement without requiring a frame limit, an output directory or framebuffer readback. The observer remains where the user placed it. The player can leave the field of view. There is no following camera or shoulder switch in this mode.

Example from the repository root in PowerShell, using the existing agent runtime and a fresh output directory for the generated inputs.

```powershell
$folder = Join-Path 'D:\UnturnedRust\agents\agent-1\outputs' ('walker-' + [guid]::NewGuid().ToString('N'))
$keys = python -B tools/qa/preview_fixture.py --rig walker --ordinal 0 $folder | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw 'Preview generation failed' }
$run = @('run','--quiet','--locked','--release','-p','native-client','--bin','native-client','--',
    '--character-live','--character-preview',(Join-Path $folder 'preview.json'),
    '--character-preview-sha256',$keys.preview_sha256,
    '--character-observer=2.1,1.35,10.55,0,0.96,9.0','--width','1280','--height','720')
& ./tools/dev.ps1 -Agent 1 -Jobs 3 -Gpu -CargoArgs $run
```

WASD moves the player. Esc exits. An optional `--frames N` permits a finite smoke run and is still required for scripted movement. Normal interactive resize and minimize behavior applies. The PNG size, retry and presentation limits remain specific to captures. Live output sets `character_world.live` to true and omits the PNG object. On exit it reports the last presented placement and latest pose sample, which can differ in time if the last present failed. Closing before a successful first presentation yields counters only. The original modes keep their previous capture requirements.

[Local checks](../reports/2026-12-15-live-character.json) used scripted movement, 20 requested movement ticks and a swapchain rebuild on frame 6. The wide run checks presentation and animation counters, without reading pixels back. A separate small capture checks the PNG path. Manual play, original artwork, animation fidelity and performance remain outside these measurements.

### Steps and sound

Add `--character-step-sync` to a pinned preview with both loops and [two known contact times](NATIVE_JOINT_CLIP_V1.md#two-contact-preview-timing). Without a bank the simulation still issues step requests. Only live previews may opt into the existing scene audio via `--scene`, `--audio-bank`, `--collision-surfaces`, `--effective-surfaces` and `--terrain-surfaces` from the same scene. The explicit test override for surface selection remains available. The listener follows the player, even with a fixed visual observer. The PNG path still rejects a bank. See [measurements](../reports/2026-12-15-step-sync.json).

### Optional run loop

Schema 1 accepts an optional `run_sha256` for the fixed sibling `run.json`. For the three-clip mode it requires both earlier clips, loop playback and `--character-step-sync`. The selection digest covers all three file digests. The same 68 KiB, channel and key limits apply independently to each file. Omit the field for the existing two-clip path.

Generate a test set with `python -B tools/qa/run_fixture.py NEW_DIRECTORY`. Use the printed preview key with the live command above and add `--character-step-sync`. Hold Shift while moving to sprint. See [measurements](../reports/2026-12-15-sprint.json) for the limits of the straight-line support check.

### Optional surface lighting

Use `--character-light=0.65,0.82,-0.36,0.34` with a pinned textured preview. The first three finite components point toward the light in world space. A nonzero direction is normalized once and transformed into the local frame with the same yaw as the model at each draw. The last component is ambient light in [0, 1]. Omitting the option preserves the unlit path.

For the authored single-mesh example, run `python -B tools/qa/courier_surface.py NEW_DIR` under the agent outputs directory. Follow [the composition example](../agents/agent-2/CONTENT-030.md) using the returned generation and UV digest, the generated positions and UV files, width 320, height 32, `--base base.raw --layer jacket.raw --layer pants.raw` with the paths resolved inside NEW_DIR, and the directory name for `--output-dir`. Run `python -B tools/qa/courier_surface.py NEW_DIR --finish` to check the assembled output independently and pin the preview. Use the printed key with step sync for the run loop. See [measurements and separate static cache check](../reports/2026-12-15-integration-30.json).

## Seven ground cycles

Schema 1 can also pin `crouch_idle_sha256`, `crouch_move_sha256`, `prone_idle_sha256` and `prone_move_sha256`. Any one requires all four plus idle, walk and run. Each digest names a fixed sibling by replacing the suffix `_sha256` with `.json`. Keep the same preview digest and individual file checks as above. All seven clips must loop and bind to the same skeleton.

This mode uses native simulation ticks. Omit `--character-step-sync`. The client chooses from the actual stance, movement request and effective sprint state, then blends from the current mix over 15 ticks at 60 Hz. It evaluates active tracks and commits the resulting pose once. Ground cycles supply no explicit markers for the audio system. The older two- and three-clip modes retain their timing rules.

## On-foot camera

With a pinned preview, replace `--character-observer` with one of `--player-view right`, `--player-view left` or `--player-view first`. The desktop configuration uses `--character-live --player-view right --width 3440 --height 1440 --uncapped`. H toggles perspective. Q and E select the left and right shoulders in third person. The view offset leaves the movement yaw intact. The initial vertical field of view is 100 degrees for the reference framing at this aspect ratio.

The camera checks a 0.39 m sphere along the path from the stance pivot to the requested eye, up to 2 m. The closest obstacle limits the distance immediately. Recovery follows the newly checked path gradually. Below 0.62 m the player sees the first-person view with the local body hidden, retaining the selected shoulder. Since [INT032](../reports/2026-12-16-integration-32.json) the automatic fallback releases only at 0.65 m or more to avoid repeated changes of perspective near a wall. The report records the last view and counts constrained and hidden frames. Hidden frames include both explicit first-person selection and clearance fallback.

For a finite scripted run add `--player-smoke --view-smoke --frames 64 --smoke-move-ticks 84 --stance-smoke prone --recreate-at-frame 30`. A separate `--smoke-walk` option exercises walking with the player script. [Local camera and motion measurements](../reports/2026-12-16-integration-31.json) cover the Tutorial test route and individual ground cycles. They do not measure foot contact accuracy, manual input latency or performance on older hardware.

## Optional face layer

For the offline composition example above, a 128×128 base accepts `--face face.raw` with 16×16 straight-alpha RGBA8 sRGB pixels. Use `--face-bottom-up` for face input stored bottom row first. The base and clothing always start at the top. The face is placed at (96, 0) in the top-left convention before up to three clothing layers. Without a face the original limit of four clothing layers applies. This also works with `--shared-atlas` and two skins. See [checked inputs and examples](../agents/agent-2/CONTENT-032.md).

## Local ground measurement

For an opt-in CPU check, set `UNTURNED_GROUND_PREVIEW` to the full descriptor path and `UNTURNED_GROUND_SHA256` to its expected digest. Set `UNTURNED_SOLES_JSON` to one pair of nonempty arrays of distinct vertex indices per skin in cache order. Each pair lists the left and right sole samples. For example, `[[[0,1],[2,3]]]` describes one mesh with two points per foot. Choose unique physical samples on the lower sole, excluding duplicated seams. Recheck indices whenever the mesh changes.

```powershell
& ./tools/dev.ps1 -Agent 1 -Jobs 3 -CargoArgs @(
    'test','--locked','-p','native-client','--bin','native-client','--',
    'character_capture::world::contact_probe::measure_native_ground',
    '--ignored','--exact','--nocapture')
```

[Measured cycles](../reports/2026-12-16-ground-contact.json) use the ordinary clip loader and CPU deformation at integer ticks through the seam. The lowest point of the whole mesh is recorded separately from downward sole crossings. A change of sign can also occur during swing. The test only measures local geometry and sets no sound events or height corrections. It is excluded from production builds.

### Sound requests and cycle phase

With the same three environment variables, replace the exact test name above with `character_capture::world::contact_probe::cadence::measure_native_cadence` for the supplied set of seven cycles. The test expects periods of 58 ticks for walk, crouch movement and crawl, and 38 for run. It uses the client's fixed-tick sound tracker, stance blend and sampled CPU geometry. Each case runs for 600 ticks at full weight and again for 60 ticks from idle with a pause on ticks 21 through 40. The simulated audio sink counts requests without playing sound.

[Results](../reports/2026-12-16-ground-cadence.json) record the request times, cycle phases, direction of travel at downward crossings and re-entry weights. Each signed offset measures a request relative to the closest rearward crossing interval's final tick in the repeating steady cycle. Positive values mean the request comes later. The probe leaves this field empty for interrupted motion or missing crossings. Neither a sound marker nor a body height correction follows from these measurements.

## Optional one-shot gesture pair

A seven-cycle descriptor can additionally pin all of `wave_sha256`, `salute_sha256` and `gesture_roots`. Each hash selects its fixed sibling `wave.json` or `salute.json`. Both clips use once playback, the same generation and the existing per-file limits. The three distinct root indices are ordered left shoulder, right shoulder, skull. Supply them for the selected rig. The hierarchy must be a single tree and branches must not overlap or include the player root. Content preparation is responsible for matching indices to their anatomical roles.

G starts a wave on the three subtrees. J starts a salute on the right subtree. K stops the active gesture. These are native preview keys. A new gesture replaces the previous one at a simulation boundary. The last key is included exactly once in simulation time. Samples past that time return to the current ground pose. Each selected joint with tracks replaces its whole local delta. A joint without a gesture track keeps the ground contribution. Selected animated joints must also be present in the union of the seven base clips. No second skinning pass is required. The report adds `pose_sample.gesture` with slot 0 or 1 and relative clip time while active.

For a finite player script, `--gesture-smoke wave`, `salute` or `replace` starts the corresponding clip or replaces a wave with a salute at tick 30. The optional ignored test `character_capture::world::gestures::probe::compare_with_uninterrupted_gait` uses the ground preview path and key variables above. It requires the complete pair with a wave longer than 30 ticks and compares both walks and runs across replacement. See [measurements and limitations](../reports/2026-12-16-integration-34.json), including the visible snap at interruption.
