# SKINNED_UPDATE_V1 — coherent native pose and CPU vertices

This adds an opt-in operation to [RIG_INSTANCE_V1](RIG_INSTANCE_V1.md). It accepts authored native inputs without selecting a clip or inferring any game-specific bind pose. The existing `RigInstance::update` remains a matrices-only operation. Existing single-mesh `deform_serial` and `deform_parallel` still publish their own outputs on success.

## Ownership and sampling

`RigInstance::update_skinned` receives the full set of absolute local transforms, the instance matrix, explicit renderer frames, an ordered slice of references to prepared meshes, an exclusive output slice and an optional borrowed Rayon pool. Each slot still requires the exact binding Arc for both the mesh and output and the expected vertex count. The caller must pair geometry, topology, source generation and slots correctly. Two meshes sharing one binding and size cannot be distinguished by those checks alone.

The caller supplies one frame for each renderer in one of two ways.

- `RendererFrames::Worlds` provides the actual renderer matrices. This is required where a transform node is insufficient.
- `RendererFrames::Nodes` names explicit node indices in the native skeleton. Each matrix is resolved from the pending pose, including its instance transform and all animated ancestors. This option is used only when the caller has chosen a node frame. No lookup by name, automatic root selection or renderer-node equivalence is implied.

## Commit and failure

1. Check slice lengths and revision availability. Evaluate one pending pose and all ordered palettes. Numeric failures or invalid node references return `SkinUpdateError::Rig`.
2. Compute each mesh into its existing private scratch array. Use the existing serial kernel or the caller's pool for 128-vertex chunks. Process mesh slots in order. Report the first failing slot and, for arithmetic failure, its lowest failing vertex index deterministically via `SkinUpdateError::Skin`.
3. After the last success, swap every output and publish the rig state and revision under exclusive Rust borrows. These swaps cannot return errors or invoke user code. No new vertex buffers, thread pools or per-update vectors are constructed by the operation. Internal task scheduling costs remain the responsibility of Rayon.
4. An error retains the preceding visible pose, palette matrices, placements, revision and all positions. Before the first successful call on fresh objects these remain unavailable. A failed operation may dirty scratch arrays, which are fully written again before publication.

This guarantee applies to one call and the exact objects it received. A later matrices-only update, a separate deformation or replacing an output does not maintain their association. A revision is local to the rig. The transaction ends on the CPU and does not roll back an already submitted GPU command.

## Client and verification

One-shot CPU and world diagnostics submit the full ordered cache together. They now reuse the pending pose instead of sampling nodes into a second Pose object at load time. The existing JSON memory fields describe the new storage. Temporary sampling pose bytes are zero. The bridge keeps two node indices on its own stack. Both geometry limits and the existing publication rules for PNG and reports remain unchanged.

The repeated-sample test moves the chosen node and its parent. Another test uses a fixed root, changes a weighted child twice, then restores it. Both paths check placements and vertices. Engine tests cover exact serial and three-worker output, failure on vertex 256 of mesh 1, recovery, mismatched bindings and counts, revision exhaustion, buffer reuse and A → B → A. Timing is a separate manual release-mode observation, with no speed threshold.

```powershell
& ./tools/dev.ps1 -Agent 1 -Jobs 5 -CargoArgs @('test','--locked','--release','-p','native-engine','--test','skinned_update','--','--include-ignored','--nocapture','--test-threads=1')
```

This stage does not add a clip reader, a time sampler, a playable animation, GPU skinning or a material path. The default observer still draws one static pose.
