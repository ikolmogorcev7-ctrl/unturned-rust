# CHAR-RIG001: default TRS, animation and renderer context

Read-only source audit at SDK c8f74c43e229e0510f246b17c0650c050ae0d203.
It identifies missing initialization/pose evidence for the original adapter.
It does not explain the numerical residuals by fitting a transform and does not
change the verified native kernel. No Unity execution or source writes occurred.

## Verified sources

Paths below are relative to Assets/Runtime/Assembly-CSharp/Unturned/.

| Source | Bytes | SHA256 |
| --- | ---: | --- |
| Characters/CharacterAnimator.cs | 4470 | cd273939f1179465b228375c67a825642ead0b1298a57d298bcc3e1650112e1c |
| Characters/HumanAnimator.cs | 2548 | cb8b9eb9ab675efa8f8c191a5f1abacb9da3005faf7351d45f8d1c1829eaaa33 |
| Player/PlayerAnimator.cs | 58318 | 8c5ef88e97127b33114caa7185541902d9e523b6d57bdbcfa9dc28f502f1142c |
| Characters/HumanClothes.cs | 43350 | d0916fbff6fcc5f2737de18034f0cb83ee8ef8e90714c76ce54705654354755b |
| Player/Player.cs | 62557 | adcfaf200549e424d436375833a59af335b76256ae8d48d32978db757c64f1a2 |
| Player/PlayerClothing.cs | 63702 | b0666f657353e341c19b70132e1cd591da80ccd3b34fbdd6654640b2458e12ff |

The first three missing sparse-checkout blobs were fetched at exact pinned URLs
into memory only; others came from the known SDK cache. Git blob SHA1 matched
pinned git ls-tree, with GIT_NO_LAZY_FETCH=1. SDK/other-agent caches unchanged.
Only links/hashes/analysis are retained here, not copied source files.

## Source behavior

- [Player initialization1628–1650](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/Player.cs#L1628-L1650)
  initializes clothing before animator/equipment in that explicit method. This
  does not establish a universal Unity Awake/LateUpdate execution order.
- [CharacterAnimator init202–218](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/CharacterAnimator.cs#L202-L218)
  finds Animation and rig links; it does not reset all TRS to a bind pose.
  [State/play145–181](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/CharacterAnimator.cs#L145-L181)
  applies CrossFade/Play; BLEND at line11 is0.25f. Sample is a separate API.
- [PlayerAnimator state932–1015](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerAnimator.cs#L932-L1015)
  selects Move/Idle based on motion/stance. Lines1387–1390 apply state and human
  parameters to the third animator;1017–1048 define lean/pitch/stance offset.
- [HumanAnimator29–77](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanAnimator.cs#L29-L77)
  temporarily reparents shoulders/hook to Skull, applies spine/skull rotation and
  world offset, restores parents to Spine; LateUpdate applies the procedural pose.
- [PlayerAnimator init1593–1694](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerAnimator.cs#L1593-L1694)
  reparents the first viewmodel, sets local position/rotation/handedness scale;
  third/inspect have their own scale and renderer/skeleton context.
- [HumanClothes Awake1623–1662](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Characters/HumanClothes.cs#L1623-L1662)
  retains original sharedMesh and rig links. The reviewed clothing file chooses
  overrides and changes sharedMesh by LOD (969–1036,1575–1607); it does not rebuild
  bones/bindposes/rootBone. Mesh replacement alone is not a bind reset.
- [PlayerClothing context1742–1805](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerClothing.cs#L1742-L1805)
  selects first/third/inspect context and visual clothing/handedness.

## Diagnostic and remaining proof

[Historical C009 default-TRS replay](2026-12-11-rig-default-pose.json) uses the
accepted report and independently implemented f64 matrix math. All32 authored
bind matrices are finite/invertible with exact affine bottom rows; nevertheless
the default-node renderer frame does not give identity palettes. This is not a
bind failure: neither default prefab TRS nor clip time0 is proven bind pose.

Palette translation residuals are mesh-local units, not proven metres. Mixed
linear/translation matrix-slot spread is not a length. The diagnostic threshold
is descriptive, not an original-parity tolerance. No implied frame is substituted
and no authored bind matrix is recomputed to remove the difference.

The next adapter needs exact instance/mesh/LOD/clothing generation, palette and
rootBone provenance, explicit renderer frame, independently verified bind-space,
decoded clip bindings/curves and selected state/time/layer/mixing, followed by the
correct procedural phase/parenting semantics. A controlled source pose reference
is required. A pose manufactured from inverse(bind) is not an independent oracle.

Source field order is already proved separately by
[rig-layout metadata](2026-12-11-rig-layout.json). The verified native position
kernel and its synthetic tests remain valid; runtime animation/normals/tangents/
GPU integration and original rendered output are subsequent stages.
