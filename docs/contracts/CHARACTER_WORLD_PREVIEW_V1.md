# CHARACTER_WORLD_PREVIEW_V1

B2B2E adds an opt-in, finite scene diagnostic to native-client. It draws one CPU-deformed mesh with the existing scene and depth pass. Standard gameplay, capture, CPU diagnostic and one-shot framing remain separate. The fixed observer does not follow the player. There is no gameplay camera, stance pose, animation, automatic LOD or character material selection here.

## Placement

The input is an existing admitted UPOSCHR1 plus a required generation, ordinal and caller-selected root. Only one parentless node with exactly unit scale is accepted. A root is an explicit test anchor. This check by itself cannot establish foot contact, the authored forward axis or the intended gameplay parent.

1. Validate all original transforms and both skins. For this path alone replace the sole root translation and rotation by identity **before** f32 evaluation of descendants. Since every node belongs to that root, this factors out the same rigid transform from all palettes. It avoids subtracting two distant rounded positions. The immutable input, skin weights, bind transforms, winding conversion and generation remain unchanged.
2. Select that root for every ordered mesh. A failure even on the last unselected mesh prevents publication. Deform once with the serialized descendants. Install one plan, keep its handle across swapchain changes. Indices upload once. CHARACTER_DRAW_V1 still uploads local positions on every submission. The revision is local metadata and cannot justify skipping an upload.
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
