# GPU-008: observed installed material inputs

Task: GPU-008. Base `633777bbb0f7cfc1c2f7e03bb9f77a616d40ce71313b2960cd7699d08f2cde5e`.
Read-only verification: 2026-12-11. This is a selected metadata audit, not a
runtime adapter, original renderer implementation, or original frame comparison.

## Evidence boundary and repeatability

- **Observed** means a field preserved in the CONTENT-001 metadata snapshot.
  Snapshot `content-001-w2.json`: 343885 bytes, SHA-256
  `049f5c153d943c717bab1716dcf5408eb4004d73f97eedee68b8a5470222d570`.
  The local file is in `D:\UnturnedRust\agents\agent-2\outputs\`; its old example
  filename `tutorial-material-audit-w2.json` in CONTENT-001.md is not present.
- **Reverified now**: all 19 selected source file sizes and SHA-256 values match
  that snapshot. This binds the earlier decoded metadata to the byte-identical
  currently installed inputs; the importer itself was not rerun in GPU-008.
  This does not inventory or verify the entire installation.
- Core container: `Bundles/core.masterbundle`, 117317144 bytes, SHA-256
  `a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf`.
  Logical serialized file: `CAB-13bab8a01683773dc7e9ece82d58bc7a`.
  All selected material/shader/texture nodes report Unity format `2022.3.62f3`.
  This is format metadata, not an independently verified game version or proof
  of the running player's platform defines/graphics settings.
- SDK commit `c8f74c43e229e0510f246b17c0650c050ae0d203`,
  [ProjectVersion.txt](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/ProjectSettings/ProjectVersion.txt)
  has `2022.3.62f3 (96770f904ca7)`. Its Git blob SHA-1 is
  `587f809d710c1fe50fdd2bb95769c489717251ee`. SDK editor version agreement does
  not prove byte-equivalence of installed compiled shaders and SDK wrappers.

[observed-materials.json](observed-materials.json) preserves full string path IDs,
object hashes, shader/texture references, every saved property occurrence,
keywords/tags/disabled passes, declared shader defaults and all recorded raw
pass states. RT states are grouped only when their name/value records are
identical. It contains no texture, mesh or compiled shader payload.

[audit-installed.js](audit-installed.js) checks the exact pinned snapshot,
re-hashes its 19 explicitly listed sources with a 64KiB buffer, checks bounded
counts/paths, and regenerates the JSON on stdout. It reads no unrelated sources,
writes no files, and does not launch Unity or the game. Example from this worktree:

```powershell
$result = & 'C:\Program Files (x86)\Brackets\node.exe' `
  docs/agents/agent-3/gpu008/audit-installed.js `
  D:\UnturnedRust\agents\agent-2\outputs\content-001-w2.json `
  D:\SteamLibrary\steamapps\common\Unturned
if ($LASTEXITCODE -ne 0) { throw 'Source verification failed' }
```

The installed Node executable is only an offline audit tool; no project
dependency or build configuration was added. The helper is deliberately pinned
to this snapshot rather than accepting arbitrary new original material graphs.

## Exact identities in this slice

Identity always includes the core hash and logical serialized file above.
Names alone are not selectors. Full object SHA-256 values are in the JSON.
Definition reachability is derived from the exact authored reference graph;
it does not assert runtime visibility/LOD selection.

| Snapshot node | Definition | Material path ID | Shader path ID | Non-null texture path ID |
| --- | --- | --- | --- | --- |
| 8 | Camera_0 | `-2384967666399259493` | `2648795551334219967` | `-5590812486399732021` |
| 17 | Ladder_Wood_0 | `-3941573492975661870` | `2648795551334219967` | `5090476216738254771` |
| 30 | Poster_0 | `-6101099335710789624` | `2648795551334219967` | `8947046734138787603` |
| 47 | Tank_Fuel_0 | `-8368658029199602563` | `9145526283680762489` | none |
| 68 | Tutorial_0 | `3880323934360793883` | `2648795551334219967` | `3613851555227640913` |
| 71 | Tutorial_0 | `5171536256635365904` | `2648795551334219967` | `-7066239200931607735` |
| 83 | Table_Wood_0 | `761521529922985970` | `2648795551334219967` | `5761292496827938831` |

| Shader | Snapshot node | Object SHA-256 |
| --- | --- | --- |
| Standard (Specular setup) (Decalable), `2648795551334219967` | 62 | `9a4ab7bb4d73cf790077bdf6f4ec500bd0b27ff231e48503f32ea0ec8b865487` |
| Standard (Decalable), `9145526283680762489` | 88 | `20f4886e3e1c10527994e5b5ca5770f27cfaa16e52efd275b9871979d14f0936` |

## Saved values versus declarations

All seven saved materials: `_Mode=0`, `_SrcBlend=1`, `_DstBlend=0`, `_ZWrite=1`,
custom render queue `-1`, no saved tags, no disabled passes, three empty keyword
collections (legacy/valid/invalid), instancing false, raw lightmap flags `4`.
Each has **4 unparsed trailing bytes**; the reader does not claim complete
material serialization coverage. Empty saved keywords do not identify global
lighting keywords, runtime mutations, or a compiled variant.

| Saved property | Six specular materials (`saved_property_sets[0]`) | Metallic Tank (`saved_property_sets[1]`) |
| --- | --- | --- |
| `_Color` | `[1,1,1,1]` | `[0.75,0.75,0.75,1]` |
| `_SpecColor` | `[0,0,0,1]` | `[0.5,0.5,0.5,1]` (not a declared property of the selected metallic shader) |
| `_Glossiness` | `0` | `0.8999999761581421` |
| `_GlossMapScale`, `_SmoothnessTextureChannel` | `1`, `0` | `1`, `0` |
| `_Metallic` | `0` (not declared by the selected specular shader) | `0.5` |
| `_Shininess` | absent | `0.078125` (not declared by the selected metallic shader) |
| `_SpecularHighlights`, `_GlossyReflections` | `1`, `1` | `1`, `1` |
| `_EmissionColor` | `[0,0,0,1]` | `[0,0,0,1]` |
| `_BumpScale`, `_DetailNormalMapScale`, `_OcclusionStrength` | `1`, `1`, `1` | `1`, `1`, `1` |
| `_Parallax`, `_Cutoff`, `_UVSec` | `0.019999999552965164`, `0.5`, `0` | same |

There are no saved integer properties. Float/color lists and texture slot order
are retained in the JSON. Every texture slot has saved scale `[1,1]` and offset
`[0,0]`. Only `_MainTex` is non-null on the six specular materials. All other
slots, including `_BumpMap`, `_DetailNormalMap` and `_SpecGlossMap`, are null.
All slots on the metallic Tank are null, including `_MetallicGlossMap`.
These observations are not proof that all runtime specular/indirect effects
vanish or that a null texture has no declared default.

Both serialized shaders declare 27 properties. Defaults differ from saved
values: declared `_Glossiness=.5`; specular `_SpecColor` RGB is
`0.20000000298023224`; metallic `_Metallic=0`, with raw flag `32` (the SDK
wrapper carries `[Gamma]`). Declared texture defaults are `white` for Main,
specular/metallic, occlusion, emission and detail mask; `bump` for normal/detail
normal, `black` for parallax, `grey` for detail albedo. These default *names* do
not provide default texture bytes or platform-specific normal packing.

SDK wrappers: [specular](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Shaders/Standard/StandardSpecularDecalable.shader#L6-L53),
[metallic](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Game/Sources/Shaders/Standard/StandardDecalable.shader#L6-L54).
Their previously verified canonical Git-blob SHA-256 values and declarations
remain in [MATERIAL_EVIDENCE.json](../MATERIAL_EVIDENCE.json).

## Passes and keywords: what is and is not observed

Both shader snapshots expose state records at subshader0/pass0..3 and
subshader1/pass0..2, 64 scalar/name-value records per pass. The JSON preserves
all of them: 8 general fields and 7 blend fields for each of 8 render targets.

All recorded passes have raw culling2, zTest4, zClip1, alphaToMask0,
conservative0, offsetFactor0, offsetUnits0, blendOp0, blendOpAlpha0 and
color mask15. For the selected pass0 of each subshader, RT0 Src/Dst are named
`_SrcBlend`/`_DstBlend`; zWrite is named `_ZWrite`. **Their serialized val0
is not an effective override** of saved material Src1/Dst0/ZWrite1.
For pass1 RT0 uses named `_SrcBlend` and raw destination1; zWrite0.
The other recorded passes use raw Src1/Dst0/ZWrite1.

RT1..7 have distinct raw records from RT0 for pass0/pass1; the report retains
this difference. No independent-blend applicability is inferred. The audit
reader's explicit allowlist at
[audit.rs](../../../../crates/assets/src/bundle/audit.rs#L549)
does **not** export pass names, LightMode tags, stencil records or compiled
program/variant metadata. The available ordinal records therefore cannot be
silently joined to SDK pass names, and a missing record does not prove stripping.

The SDK declares ForwardBase/ForwardAdd/ShadowCaster/Deferred/Meta wrappers,
specular or metallic setup and pass-dependent keyword variants. ForwardBase
features include `_NORMALMAP`, the three alpha keywords, `_EMISSION`,
`_SPECGLOSSMAP` or `_METALLICGLOSSMAP`, `_DETAIL_MULX2`,
`_SMOOTHNESS_TEXTURE_ALBEDO_CHANNEL_A`, `_SPECULARHIGHLIGHTS_OFF`,
`_GLOSSYREFLECTIONS_OFF`, `_PARALLAXMAP`, plus lighting/fog/instancing variants.
This is SDK declaration evidence, not the installed effective variant.
High/low subshaders differ; do not promote one declaration to every pass.

[StandardShaderUtils](https://github.com/SmartlyDressedGames/U3-SDK/blob/c8f74c43e229e0510f246b17c0650c050ae0d203/Assets/Runtime/Assembly-CSharp/Unturned/Bundles/StandardShaderUtils.cs#L145-L181)
conditionally repairs fade/transparent materials according to keywords; the
mere existence of this utility does not prove a call for these opaque objects.
Its emission repair and shader-name predicate are not a replacement for exact
identity/variant evidence. No runtime mutation has been applied by this audit.

## Texture and vertex inputs

| Texture path ID | Dimensions | Mip count | raw FilterMode | raw WrapU/V |
| --- | --- | --- | --- | --- |
| `-5590812486399732021` | 2×1 | 2 | 0 | 1/1 |
| `5090476216738254771` | 2×1 | 2 | 0 | 1/1 |
| `8947046734138787603` | 16×8 | 5 | 0 | 1/1 |
| `3613851555227640913` | 32×32 | 6 | 2 | 0/0 |
| `-7066239200931607735` | 32×32 | 6 | 2 | 0/0 |
| `5761292496827938831` | 2×2 | 2 | 0 | 1/1 |

All six have raw TextureFormat3, ColorSpace1, textureDimension2, Aniso16,
MipBias0, IsReadable false. These are serialized field values. This report
does not convert raw ColorSpace1 into a sampled pixel encoding or infer how
the original player applied anisotropy/global quality settings. See the parent
GPU-008 source/version evidence for the enum and shader interpretation boundary.

All ten mesh metadata nodes in this graph declare position3/normal3/tangent4/
UV0 dimension2, absent color; their vertex counts are104,20,19503,136,48,192,
238,1215,82,82. This includes authored descendant meshes, not only the seven
rendered primitives used by the preview. CONTENT-003 separately decoded the
seven-primitives slice and validated normal/tangent conversion. Neither this
metadata nor current Lambert proves source TBN transform/normal packing.

No selected normal texture exists to establish actual channel packing,
compression/import conventions or green-channel polarity. Such evidence needs
another explicitly bounded, identity-pinned source material or a permitted
source/golden test. Do not silently use RG/AG/DXT5nm from an unrelated texture.

## Checks and limitations

Executed here: exact snapshot hash/size, 19 source size/hash checks, helper
regeneration, full-i64 reference joins, fixed graph/record count guards and
lossless raw-RT grouping. Source verification receipt remains local at
`D:\UnturnedRust\agents\agent-3\outputs\gpu008-material-source-verification.json`.
The helper initially rejected an incorrect assumption that RT1..7 equalled RT0;
its grouping was corrected to preserve actual differences before publication.

No Unity Editor installation, game launch, new original payload extraction,
production shader compilation, Vulkan test, original frame/golden capture,
performance benchmark or fresh CONTENT-001 importer run was performed here.
These source checks do not claim those omitted checks passed. Original Standard
parity and GPU-005 remain pending, as do compiled variant, runtime lighting/
view/environment inputs and original golden proof.
