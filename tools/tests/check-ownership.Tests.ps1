$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '../check-ownership.ps1')
$policy = Get-Content (Join-Path $PSScriptRoot '../agent-scopes.json') -Raw | ConvertFrom-Json
$checks = 0
$contentTask = 'Task: CONTENT-100'
$rendererTask = 'Task: GPU-095'
function Expect-Scope {
    param([string]$Branch, [string]$Body, [string[]]$Paths, [bool]$Pass)
    $accepted = $true
    try { $null = Test-AgentScope -Policy $policy -Branch $Branch -Body $Body -Paths $Paths }
    catch { $accepted = $false }
    if ($accepted -ne $Pass) { throw "Ownership expectation failed: $Branch / $($Paths -join ',')" }
    $script:checks++
}

# Keep path rejection cases on active IDs so a retired task cannot mask a bad allow-list.
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/appearance.rs','docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content/next' $contentTask @('crates/assets/tests/original_character_appearance.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-018' @('crates/assets/tests/original_character_appearance.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/character.rs','docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/native-foundation' '' @('Cargo.lock','AGENTS.md') $true
Expect-Scope 'codex/agent-1-core' '' @('crates/engine/examples/scaling.rs') $true
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/cache.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/CACHE.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/cache/materials.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/CACHE/materials.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/main.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' $contentTask @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' '' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/unknown' $contentTask @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/../../client/src/main.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer.rs.extra') $false
# A move from another owner's file is represented by delete+add, not just its
# allowed destination. The source must still reject the complete change set.
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/client/src/main.rs','crates/assets/src/moved.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('.github/workflows/ci.yml') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/TASKS.md') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/build.rs','crates/client/src/renderer/materials/unlit.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/build.rs.extra') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-005' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-003' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-003' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-004' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-004' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/audio_inventory/decode.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/audio_inventory.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/main.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/audio_audit/effects.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/audio_audit.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-005' @('crates/assets/src/bundle/surfaces.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-006' @('crates/client/src/renderer/materials.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-006' @('crates/assets/src/bundle/surfaces.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-007' @('crates/client/src/renderer/materials.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/surface_import/effective.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-007' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-008' @('docs/agents/agent-3/STATUS.md') $false
# Completed task IDs must reject even when every changed path belongs to the role.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-008' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-009' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/build.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/character.wgsl','crates/client/src/renderer/character/tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/brdf_probe_contract.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/brdf_reference.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-009' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-010' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/raw_mesh.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/import.rs','crates/assets/tests/original_character_appearance.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/probe_support.rs','crates/client/src/renderer/skin_probe_gpu/vulkan.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-030' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-010' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-011' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/root_bone/source.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/animation.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/appearance/capture.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/tests/original_character_bindings.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/brdf_shared.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/brdf_raster_gpu/fixtures.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/character/codec.rs','crates/client/src/renderer/character/oracle.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/rig/skin.rs') $false

# Retired IDs reject even for otherwise permitted own notes.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-012' @('docs/agents/agent-3/STATUS.md') $false

Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/preflight.rs') $false
# Historical negative retained; retired-ID checks on current STATUS paths appear below.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-014' @('crates/assets/src/bundle/character.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/lib.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/skin_probe_gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/skin_probe_gpu/vulkan.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/probe_support/vulkan.rs') $false
Expect-Scope 'codex/agent-3-renderer/next' $rendererTask @('crates/client/src/renderer/character.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu014/fixtures.json') $false

# CONTENT011's accepted module/opt-in and unrelated source/native layers are closed.
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/curves.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/curves/keys.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/tests/original_character_curves.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/skin.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/rig_source.rs') $false
# The asset example does not need new library exports.
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/lib.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/lib.rs.bak') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content018/link.js') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/cache/character.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/character_capture/world.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/camera/character_framing/gpu_tests/placement.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/camera/character_framing/gpu_tests/placement/reference.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('tools/qa/world_verify.py') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/appearance_extra.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/appearance.rs.bak') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/preflight.rs.extra') $false

# Accepted GPU012 compute math/ABI/oracle/fixtures remain immutable, including
# case variants of explicit denies. Old Vulkan/calibration paths are closed.
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/skin_probe.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/SKIN_PROBE.WGSL') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/skin_probe_gpu/codec.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/skin_probe_gpu/CODEC.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/skin_probe_gpu/oracle.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/skin_probe_gpu/ORACLE.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/skin_probe_gpu/fixtures.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/skin_probe_gpu/FIXTURES.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/skin_probe_gpu/wire.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/skin_probe_gpu/tests.rs') $false

# The current narrow own-notes scope must not reopen accepted GPU012
# snapshots/receipts/checkpoints, even through alternate casing or a new file.
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu012/fixtures.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/GPU012/FIXTURES.JSON') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu012/new-note.md') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/GPU-012.md') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu-012.MD') $false

# Accepted BRDF and G014 character paths remain closed under the active task.
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/brdf_probe_gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/brdf_probe_gpu/vulkan.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/brdf_raster_gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/brdf_raster_gpu/vulkan.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/brdf_probe.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/brdf_raster.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/brdf_reference/tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/character.rs.extra') $false

# Both workers still reject manifests, lockfile, CI and common contracts.
Expect-Scope 'codex/agent-2-content' $contentTask @('Cargo.toml') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('Cargo.lock') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/Cargo.toml') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('Cargo.toml') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('Cargo.lock') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/Cargo.toml') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('.github/workflows/ci.yml') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/contracts/GPU_SKIN_POSITIONS_V1.md') $false

# --no-renames represents both sides. A permitted new destination must not hide
# deletion of accepted old code or a frozen snapshot outside the new scope.
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/curves/keys.rs','crates/assets/src/bundle/character/appearance/keys.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/skin_probe_gpu/codec.rs','crates/client/src/renderer/character/codec.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu012/fixtures.json','docs/agents/agent-3/gpu014/fixtures.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/appearance.rs','.github/workflows/ci.yml') $false

# INT012 completed IDs reject even their current role's STATUS path.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('docs/agents/agent-3/STATUS.md') $false
# C013/G014 notes and production test files are now historical accepted evidence.
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/CONTENT-013.md','docs/agents/agent-2/content013/receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content-012-receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/CONTENT-012.md') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/geometry.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/GPU-014.md','docs/agents/agent-3/gpu014/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/GPU-013.md') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu013/fixtures.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/skin_draw.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/skin_draw_gpu/codec.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/character_tests.rs','crates/client/src/renderer/character_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/main.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content-012-receipt.json','docs/agents/agent-2/content013/moved.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/skin_draw_gpu/codec.rs','crates/client/src/renderer/character/codec.rs') $false

# INT013 completed IDs reject even their still-permitted role STATUS path.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('docs/agents/agent-2/CONTENT-014.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/materials.rs') $false

# Per-role STATUS remains writable; earlier stage notes are frozen.
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/STATUS.md') $true
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/CONTENT-016.md') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content016/receipt.json') $false
Expect-Scope 'codex/agent-2-content/next' $contentTask @('docs/agents/agent-2/content016/source/anchors.md') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/CONTENT-013.md') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content013/receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/status.md') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content-014.md') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/CONTENT014/receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/STATUS.md.extra') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/CONTENT-014.md.bak') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content0140/receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content014-extra/receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content014.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content014/../CONTENT-013.md') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content014/./receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs\agents\agent-2\content014\receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('/docs/agents/agent-2/content014/receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/assignments/CONTENT-014.md') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/reports/2026-12-12-integration-13.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/appearance.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/tests/original_character_appearance.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/appearance/new_audit.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/import.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/engine/src/rig.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('tools/agent-scopes.json') $false

# The former G017 engine exception and the earlier G016 rendering paths are frozen.
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/lib.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/animation_curve.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/animation_curve/validation.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/animation_curve/sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/animation_curve/tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/animation_curve/analytical_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer/next' $rendererTask @('crates/engine/src/animation_curve.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/STATUS.md') $true
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/GPU-017.md') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu017/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu017/analysis/samples.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/Renderer.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/MATERIALS.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/Textures.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/Lighting.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/CHARACTER_MATERIAL_TESTS.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/character_material_GPU_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/materials.rs.extra') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/textures.rs.bak') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/lighting.rs.extra') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/character_material_tests.rs.extra') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/character_material_gpu_tests.rs.bak') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/materials/unrelated.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/materials/unlit.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/textures/upload.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/lighting/resident.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/character_material_tests/helper.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/character_material_gpu_tests/helper.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/../renderer/materials.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/./textures.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates\client\src\renderer\materials.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('/crates/client/src/renderer/lighting.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/status.md') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu-015.md') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/GPU015/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/STATUS.md.extra') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/GPU-015.md.bak') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu0150/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu015-extra/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu015/../GPU-014.md') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu015/./receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs\agents\agent-3\gpu015\receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('/docs/agents/agent-3/gpu015/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/assignments/GPU-015.md') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/reports/2026-12-12-integration-13.json') $false

# GPU-031 renderer sources and verification are frozen.
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/build.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/character.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/character/plan.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-030' @('crates/client/src/renderer/character/plan.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/character/pipeline.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-030' @('crates/client/src/renderer/character/pipeline.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/character/gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-030' @('crates/client/src/renderer/character/gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/CHARACTER/new.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/backend/character.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/backend/character.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/character.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/CHARACTER.WGSL') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/character_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/character_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/GPU-014.md') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu014/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/GPU014/FIXTURES.JSON') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu-014.MD') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/skin_draw_gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/brdf_raster_gpu/oracle.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/brdf_reference/math.rs') $false

# Shared runtime/cache/device ownership and workflow remain outside the worker role.
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/imported_gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/imported_gpu/upload.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/scene.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/scene/character.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/backend.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/scene.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/assets/src/cache.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/assets/src/cache/materials.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('cache/character.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/rig.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('tools/agent-scopes.json') $false

# Task/branch rejection uses otherwise permitted paths to avoid hiding its cause.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-029' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: content-016' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' $rendererTask @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' '' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: gpu-017' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' $contentTask @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' '' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'Codex/agent-2-content' $contentTask @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'Codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/STATUS.md') $false

# --no-renames: an allowed current destination cannot hide a frozen source.
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/appearance.rs','docs/agents/agent-2/content014/source.md') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content013/receipt.json','docs/agents/agent-2/content014/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/character.rs','crates/client/src/renderer/character_material_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/skin_draw_gpu/codec.rs','crates/client/src/renderer/character_material_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu014/receipt.json','docs/agents/agent-3/gpu015/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/materials.rs','crates/client/src/renderer/materials/unrelated.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/STATUS.md','.github/workflows/ci.yml') $false

# The lead role remains unchanged and owns shared prerequisites.
Expect-Scope 'main' '' @('Cargo.toml','crates/assets/src/cache/materials.rs') $true
Expect-Scope 'codex/agent-1-core/next' '' @('tools/agent-scopes.json','.github/workflows/ci.yml') $true
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/texture0.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources.rs') $false
Expect-Scope 'codex/agent-2-content/next' $contentTask @('crates/assets/src/bundle/character/face_resources/texture0/source.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/texture0/tests/handwritten.rs','docs/agents/agent-2/content016/receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character.rs.extra') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/Character.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources.rs.extra') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources.rs.bak') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources_extra.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources0.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources0/source.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources-extra/source.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/FACE_RESOURCES.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/FACE_RESOURCES/source.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/../import.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/./source.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates\assets\src\bundle\character\face_resources\source.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('/crates/assets/src/bundle/character/face_resources/source.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content-015.md') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/CONTENT015/receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/CONTENT-015.md.bak') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content0150/receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content015-extra/receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content015.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content015') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content015/../CONTENT-014.md') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content015/./receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs\agents\agent-2\content015\receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('/docs/agents/agent-2/content015/receipt.json') $false

# Frozen C014/G015 evidence stays explicitly denied, including casing variants.
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/CONTENT-014.md') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content-014.MD') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content014/witness.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/CONTENT014/VERIFY-SOURCE.CJS') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/character_material_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/CHARACTER_MATERIAL_TESTS.RS') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/character_material_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/CHARACTER_MATERIAL_GPU_TESTS.RS') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/GPU-015.md') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu-015.MD') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu015/hardware-receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/GPU015/CPU-REFERENCE.JSON') $false

# Historical G016 test-path lookalikes remain rejected after retirement.
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/MATERIAL_MEMORY_TESTS.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/material_memory_GPU_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/material_memory_tests.rs.extra') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/material_memory_gpu_tests.rs.bak') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/material_memory_tests/helper.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/material_memory_gpu_tests/helper.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/material_memory.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/material_memory/usage.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/material_memory_tests_extra.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/../renderer/material_memory_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/./material_memory_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates\client\src\renderer\material_memory_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('/crates/client/src/renderer/material_memory_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu-016.md') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/GPU016/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/GPU-016.md.bak') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu0160/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu016-extra/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu016') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu016/../GPU-015.md') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu016/./receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs\agents\agent-3\gpu016\receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('/docs/agents/agent-3/gpu016/receipt.json') $false

# Historical retired/future cases retained; current allowed-path task checks are appended below.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-014' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-014' @('crates/assets/src/bundle/character/face_resources.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-015' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-015' @('crates/client/src/renderer/material_memory_tests.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-018' @('crates/assets/src/bundle/character.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-019' @('crates/client/src/renderer/material_memory_gpu_tests.rs') $false

# Historical rename paths stay frozen; current allowed-destination cases are appended below.
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content014/witness.json','docs/agents/agent-2/content015/witness.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/appearance.rs','crates/assets/src/bundle/character/face_resources/source.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/character_material_tests.rs','crates/client/src/renderer/material_memory_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/character_material_gpu_tests.rs','crates/client/src/renderer/material_memory_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu015/hardware-receipt.json','docs/agents/agent-3/gpu016/receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/client/src/renderer/material_memory_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/assets/src/bundle/character/face_resources.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/animation_curve.rs') $false

# Exact role allow-lists also guard against accidental broad grants which a finite
# set of path lookalikes alone cannot exhaustively detect.
function Expect-PolicyList {
    param([string]$RoleName, [string]$Property, [string[]]$Expected, [switch]$Subset)
    $roles = @($policy.roles | Where-Object { $_.name -ceq $RoleName })
    if ($roles.Count -ne 1) { throw "Policy role missing/duplicate: $RoleName" }
    $actual = @($roles[0].$Property)
    if (-not $Subset -and $actual.Count -ne $Expected.Count) { throw "Policy list count changed: $RoleName/$Property" }
    foreach ($item in $Expected) {
        if ($actual -cnotcontains $item) { throw "Policy entry missing: $RoleName/$Property/$item" }
    }
    $script:checks++
}

# Previously positive paths replaced above are now frozen under ACTIVE task IDs.
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-078' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/CONTENT-015.md') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content015/receipt.json') $false
Expect-Scope 'codex/agent-2-content/next' $contentTask @('docs/agents/agent-2/content015/source/anchors.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-078' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/materials.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/textures.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/lighting.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/material_memory_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/material_memory_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer/next' $rendererTask @('crates/client/src/renderer/materials.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/GPU-016.md') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu016/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu016/readback/diagnostics.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character.rs') $false
Expect-Scope 'codex/agent-2-content/next' $contentTask @('crates/assets/src/bundle/character/face_resources/source.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/tests/handwritten.rs','docs/agents/agent-2/content015/receipt.json') $false

# C015 and G016 exact former production/test/note owners are frozen; casing cannot reopen them.
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('CRATES/ASSETS/SRC/BUNDLE/CHARACTER.RS') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/source.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('CRATES/ASSETS/SRC/BUNDLE/CHARACTER/FACE_RESOURCES/SOURCE.RS') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/config.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('CRATES/ASSETS/SRC/BUNDLE/CHARACTER/FACE_RESOURCES/CONFIG.RS') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/fixtures.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('CRATES/ASSETS/SRC/BUNDLE/CHARACTER/FACE_RESOURCES/FIXTURES.RS') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/tests.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('CRATES/ASSETS/SRC/BUNDLE/CHARACTER/FACE_RESOURCES/TESTS.RS') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/io_tests.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('CRATES/ASSETS/SRC/BUNDLE/CHARACTER/FACE_RESOURCES/IO_TESTS.RS') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/source_tests.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('CRATES/ASSETS/SRC/BUNDLE/CHARACTER/FACE_RESOURCES/SOURCE_TESTS.RS') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/CONTENT-015.md') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('DOCS/AGENTS/AGENT-2/CONTENT-015.MD') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content015/receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('DOCS/AGENTS/AGENT-2/CONTENT015/RECEIPT.JSON') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-078' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('CRATES/CLIENT/SRC/RENDERER.RS') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/materials.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('CRATES/CLIENT/SRC/RENDERER/MATERIALS.RS') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/textures.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('CRATES/CLIENT/SRC/RENDERER/TEXTURES.RS') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/lighting.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('CRATES/CLIENT/SRC/RENDERER/LIGHTING.RS') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/material_memory_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('CRATES/CLIENT/SRC/RENDERER/MATERIAL_MEMORY_TESTS.RS') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/material_memory_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('CRATES/CLIENT/SRC/RENDERER/MATERIAL_MEMORY_GPU_TESTS.RS') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/GPU-016.md') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('DOCS/AGENTS/AGENT-3/GPU-016.MD') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu016/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('DOCS/AGENTS/AGENT-3/GPU016/RECEIPT.JSON') $false

# All known prior IDs reject otherwise allowed STATUS and new module paths.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-001' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-002' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-003' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-004' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-005' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-006' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-007' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-008' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-009' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-010' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-014' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-001' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-002' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-003' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-004' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-005' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-006' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-007' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-008' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-009' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-010' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-011' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-012' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-015' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/face_resources/texture0.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/engine/src/animation_curve.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-018' @('crates/assets/src/bundle/character/face_resources/texture0.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-019' @('crates/engine/src/lib.rs','crates/engine/src/animation_curve.rs') $false

# New parent/module roots, siblings, wrong case and paths that would escape a broad prefix.
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/texture0.rs.extra') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/texture0.rs.bak') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/Texture0.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/TEXTURE0.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/texture00.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/texture0-extra.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/texture0.rs/helper.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/texture0') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/texture0-extra/helper.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/texture00/helper.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/TEXTURE0/helper.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/texture0/../source.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/texture0/./source.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/texture0/sub/../../source.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/texture0/../texture0/source.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/FACE_RESOURCES.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/FACE_RESOURCES/texture0.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources.rs/helper.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources.rs.bak') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates\assets\src\bundle\character\face_resources\texture0\source.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('/crates/assets/src/bundle/character/face_resources/texture0.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('D:/crates/assets/src/bundle/character/face_resources/texture0.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/lib.rs.extra') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/lib.rs.bak') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/lib.rs/helper.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/Lib.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/LIB.RS') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/animation_curve.rs.extra') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/animation_curve.rs.bak') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/Animation_curve.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/ANIMATION_CURVE.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/animation_curves.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/animation_curve0.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/animation_curve.rs/helper.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/animation_curve') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/animation_curve0/sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/animation_curve-extra/sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/ANIMATION_CURVE/sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/animation_curve/../rig.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/animation_curve/./sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/animation_curve/sub/../../rig.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/animation_curve/../animation_curve/sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/rig.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/rig/skin.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/collision.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/player.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/terrain.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/lib.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/rig/animation_curve.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/examples/animation_curve.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/tests/animation_curve.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/Cargo.toml') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/main.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/assets/src/main.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('Cargo.toml') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('Cargo.lock') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('.github/workflows/ci.yml') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('tools/check-ownership.ps1') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates\engine\src\animation_curve\sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('/crates/engine/src/animation_curve.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('D:/crates/engine/src/animation_curve.rs') $false

# Lookalikes of former note names must also fail under the active task IDs.
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content-016.md') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/CONTENT-016.md.bak') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/CONTENT016/receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content0160/receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content016-extra/receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content016.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content016') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content016/../CONTENT-015.md') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content016/./receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu-017.md') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/GPU-017.md.bak') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/GPU017/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu0170/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu017-extra/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu017.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu017') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu017/../GPU-016.md') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu017/./receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs\agents\agent-2\content016\receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs\agents\agent-3\gpu017\receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('/docs/agents/agent-2/content016/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('/docs/agents/agent-3/gpu017/receipt.json') $false

# Both former full-PR grants and mixed frozen paths now fail under active IDs.
Expect-Scope 'codex/agent-2-content/next' $contentTask @('crates/assets/src/bundle/character/face_resources.rs','crates/assets/src/bundle/character/face_resources/texture0.rs','crates/assets/src/bundle/character/face_resources/texture0/source.rs','docs/agents/agent-2/STATUS.md','docs/agents/agent-2/CONTENT-016.md','docs/agents/agent-2/content016/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer/next' $rendererTask @('crates/engine/src/lib.rs','crates/engine/src/animation_curve.rs','crates/engine/src/animation_curve/sample.rs','docs/agents/agent-3/STATUS.md','docs/agents/agent-3/GPU-017.md','docs/agents/agent-3/gpu017/receipt.json') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character.rs','crates/assets/src/bundle/character/face_resources/texture0/source.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/source.rs','crates/assets/src/bundle/character/face_resources/texture0/source.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/config.rs','crates/assets/src/bundle/character/face_resources/texture0/source.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/tests.rs','crates/assets/src/bundle/character/face_resources/texture0/source.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/agents/agent-2/content015/receipt.json','crates/assets/src/bundle/character/face_resources/texture0/source.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/materials.rs','crates/engine/src/animation_curve/sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/renderer/material_memory_tests.rs','crates/engine/src/animation_curve/sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/rig.rs','crates/engine/src/animation_curve/sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/rig/skin.rs','crates/engine/src/animation_curve/sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu016/receipt.json','crates/engine/src/animation_curve/sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('docs/agents/agent-3/gpu015/receipt.json','crates/engine/src/animation_curve/sample.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/texture0.rs','crates/engine/src/animation_curve.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/animation_curve.rs','crates/assets/src/bundle/character/face_resources/texture0.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/src/bundle/character/face_resources/texture0.rs','tools/agent-scopes.json') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/engine/src/lib.rs','tools/agent-scopes.json') $false
Expect-Scope 'codex/agent-2-content' $rendererTask @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' $contentTask @('docs/agents/agent-3/STATUS.md') $false


# Keep each retired ID and the frozen prior deliverables closed.
foreach ($id in 16..48) {
    Expect-Scope 'codex/agent-2-content' ("Task: CONTENT-0$id") @('docs/agents/agent-2/STATUS.md') $false
}
foreach ($id in 17..45) {
    Expect-Scope 'codex/agent-3-renderer' ("Task: GPU-0$id") @('docs/agents/agent-3/STATUS.md') $false
}
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-027' @('crates/client/src/character_capture.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/camera/character_framing/gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/character_capture.rs','crates/client/src/character_capture/window.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/character_capture/window.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/tests/character_cpu_cli.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('docs/reports/2026-12-13-character-cpu.json') $false

# Run the same boundary cases for every exact grant. The lists are pinned below.
$activeRoles = @($policy.roles | Where-Object { $_.name -ne 'lead' })
$workers = @(
    @{ Role='content'; Task=$contentTask; Branch='codex/agent-2-content'; Other='codex/agent-3-renderer'; OtherTask=$rendererTask; Retired='Task: CONTENT-099'; Future='Task: CONTENT-101' },
    @{ Role='renderer'; Task=$rendererTask; Branch='codex/agent-3-renderer'; Other='codex/agent-2-content'; OtherTask=$contentTask; Retired='Task: GPU-094'; Future='Task: GPU-096' }
)
# The exact bridge entry point belongs only to CONTENT-079. Neighbours
# remain closed and all renderer, stale task and lookalike denials apply.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-078' @('crates/client/src/character_cpu/bridge.rs') $false
$shared = @(
    'docs/agents/agent-2/CONTENT-099.md',
    'docs/assignments/CONTENT-099.md',
    'crates/client/src/dashboard/ground/parity.rs',
    'docs/agents/agent-3/GPU-094.md',
    'docs/assignments/GPU-094.md',
    'crates/host/src/network/window/tests/actions.rs',
    'docs/assignments/CONTENT-098.md',
    'docs/agents/agent-2/CONTENT-098.md',
    'crates/client/src/dashboard/ground/parity/projection.rs',
    'crates/client/src/dashboard/ground/parity/projection/reopen.rs',
    'docs/assignments/GPU-093.md',
    'docs/agents/agent-3/GPU-093.md',
    'crates/host/tests/local_room.rs',
    'crates/host/tests/local_room/predicted.rs',
    'docs/assignments/CONTENT-097.md',
    'docs/agents/agent-2/CONTENT-097.md',
    'crates/client/src/dashboard/tests/pointer.rs',
    'crates/client/src/dashboard/tests/pointer/viewport.rs',
    'docs/assignments/GPU-092.md',
    'docs/agents/agent-3/GPU-092.md',
    'crates/host/tests/local_room/events.rs',
    'docs/assignments/CONTENT-096.md',
    'docs/agents/agent-2/CONTENT-096.md',
    'crates/client/src/dashboard/tests/pointer/changes.rs',
    'docs/assignments/GPU-091.md',
    'docs/agents/agent-3/GPU-091.md',
    'crates/host/tests/local_room/aim.rs',
    'docs/assignments/CONTENT-095.md',
    'docs/agents/agent-2/CONTENT-095.md',
    'docs/assignments/GPU-090.md',
    'docs/agents/agent-3/GPU-090.md',
    'crates/host/tests/local_room/hand.rs',
    'docs/assignments/CONTENT-094.md',
    'docs/agents/agent-2/CONTENT-094.md',
    'crates/client/src/dashboard/ground/parity/buttons.rs',
    'crates/client/src/dashboard/ground/parity/buttons/resume.rs',
    'docs/assignments/GPU-089.md',
    'docs/agents/agent-3/GPU-089.md',
    'crates/engine/src/simulation/input.rs',
    'crates/engine/src/simulation/input/angles.rs',
    'docs/assignments/CONTENT-093.md',
    'docs/agents/agent-2/CONTENT-093.md',
    'crates/client/src/dashboard/ground/parity/buttons/handoff.rs',
    'docs/assignments/GPU-088.md',
    'docs/agents/agent-3/GPU-088.md',
    'crates/host/tests/delivery.rs',
    'crates/host/tests/support/transit.rs',
    'docs/assignments/CONTENT-092.md',
    'docs/agents/agent-2/CONTENT-092.md',
    'crates/client/src/camera/third/regressions.rs',
    'crates/client/src/camera/third/regressions/aim.rs',
    'docs/assignments/GPU-087.md',
    'docs/agents/agent-3/GPU-087.md',
    'tools/qa/shoulder_pick.py',
    'tools/qa/test_shoulder_pick.py',
    'docs/assignments/CONTENT-091.md',
    'docs/agents/agent-2/CONTENT-091.md',
    'tools/qa/client_metrics.py',
    'tools/qa/test_client_metrics.py',
    'docs/assignments/GPU-086.md',
    'docs/agents/agent-3/GPU-086.md',
    'tools/qa/perf_compare.py',
    'tools/qa/test_perf_compare.py',
    'docs/assignments/CONTENT-090.md',
    'docs/agents/agent-2/CONTENT-090.md',
    'crates/client/src/dashboard/ground/parity/consumables.rs',
    'docs/assignments/GPU-085.md',
    'docs/agents/agent-3/GPU-085.md',
    'tools/qa/catalog_migration.py',
    'tools/qa/test_catalog_migration.py',
    'docs/assignments/CONTENT-089.md',
    'docs/agents/agent-2/CONTENT-089.md',
    'crates/host/tests/consumable_variants.rs',
    'docs/assignments/GPU-084.md',
    'docs/agents/agent-3/GPU-084.md',
    'tools/qa/group_regions.py',
    'tools/qa/test_group_regions.py',
    'docs/assignments/CONTENT-088.md',
    'docs/agents/agent-2/CONTENT-088.md',
    'tools/qa/engine_dependencies.py',
    'tools/qa/test_engine_dependencies.py',
    'docs/assignments/GPU-083.md',
    'docs/agents/agent-3/GPU-083.md',
    'tools/qa/group_resume.py',
    'tools/qa/test_group_resume.py',
    'docs/assignments/GPU-082.md',
    'docs/agents/agent-3/GPU-082.md',
    'crates/client/tests/imported_save.rs',
    'crates/client/tests/imported_save/checks.rs',
    'docs/assignments/CONTENT-087.md',
    'docs/agents/agent-2/CONTENT-087.md',
    'crates/client/src/dashboard/equipment.rs',
    'crates/client/src/dashboard/equipment/resume.rs',
    'crates/client/src/character_capture/world.rs',
    'crates/client/src/pose_layer.rs',
    'crates/client/src/pose_layer/resume.rs',
    'crates/client/src/dashboard/tests/local.rs',
    'crates/client/src/dashboard/tests/local/resume.rs',
    'docs/assignments/GPU-081.md',
    'docs/agents/agent-3/GPU-081.md',
    'crates/client/src/options.rs',
    'crates/client/src/startup.rs',
    'crates/client/src/presentation.rs',
    'crates/client/tests/cli.rs',
    'docs/assignments/CONTENT-086.md',
    'docs/agents/agent-2/CONTENT-086.md',
    'tools/local-launch/medical.py',
    'tools/local-launch/item_audio.py',
    'tools/local-launch/item_world.py',
    'tools/local-launch/ground_steam.py',
    'tools/local-launch/item_cards.py',
    'tools/local-launch/item_controls.py',
    'tools/local-launch/item_flasks.py',
    'tools/local-launch/item_inspect.py',
    'tools/local-launch/life_hud.py',
    'tools/local-launch/publish_directory.py',
    'tools/local-launch/test_publish_directory.py',
    'docs/agents/agent-3/gpu077/checks.json', 'docs/assignments/GPU-078.md',
    'docs/agents/agent-2/content082/checks.json', 'docs/assignments/CONTENT-083.md',
    'docs/agents/agent-2/content081/checks.json','docs/assignments/CONTENT-082.md',
    'docs/agents/agent-2/content080/checks.json','docs/assignments/CONTENT-081.md','crates/client/src/character_cpu/bridge/remote.rs',
    'docs/agents/agent-3/gpu076/checks.json', 'docs/assignments/GPU-077.md',
    'docs/agents/agent-2/content079/checks.json', 'docs/assignments/CONTENT-080.md',
    'docs/agents/agent-3/gpu075/checks.json', 'docs/assignments/GPU-076.md',
    'docs/agents/agent-2/content078/checks.json', 'docs/assignments/CONTENT-079.md',
    'docs/agents/agent-3/gpu074/checks.json', 'docs/assignments/GPU-075.md',
    'docs/agents/agent-2/content077/checks.json', 'docs/assignments/CONTENT-078.md',
    'docs/agents/agent-3/gpu073/checks.json', 'docs/assignments/GPU-074.md',
    'docs/agents/agent-2/content076/checks.json', 'docs/assignments/CONTENT-077.md',
    'docs/agents/agent-2/content075/checks.json', 'docs/agents/agent-3/gpu072/checks.json',
    'docs/assignments/CONTENT-076.md', 'docs/assignments/GPU-073.md',
    'docs/agents/agent-2/content074/checks.json', 'docs/agents/agent-3/gpu071/checks.json',
    'docs/assignments/CONTENT-075.md', 'docs/assignments/GPU-072.md',
    'docs/agents/agent-2/content073/checks.json', 'docs/agents/agent-3/gpu070/checks.json',
    'docs/assignments/CONTENT-074.md', 'docs/assignments/GPU-071.md',
    'docs/agents/agent-2/content072/checks.json', 'docs/agents/agent-3/gpu069/checks.json',
    'docs/assignments/CONTENT-073.md', 'docs/assignments/GPU-070.md',
    'docs/agents/agent-2/content071/checks.json', 'docs/agents/agent-3/gpu068/checks.json',
    'docs/assignments/CONTENT-072.md', 'docs/assignments/GPU-069.md',
    'docs/agents/agent-2/content070/checks.json', 'docs/agents/agent-3/gpu067/checks.json',
    'docs/assignments/CONTENT-071.md', 'docs/assignments/GPU-068.md',
    'docs/agents/agent-2/content069/checks.json', 'docs/agents/agent-3/gpu066/checks.json',
    'docs/assignments/CONTENT-070.md', 'docs/assignments/GPU-067.md',
    'docs/agents/agent-2/content068/checks.json', 'docs/agents/agent-3/gpu065/checks.json',
    'docs/assignments/CONTENT-069.md', 'docs/assignments/GPU-066.md',
    'docs/agents/agent-2/content067/checks.json', 'docs/agents/agent-3/gpu064/checks.json',
    'docs/assignments/CONTENT-068.md', 'docs/assignments/GPU-065.md',
    'docs/agents/agent-2/content066/checks.json', 'docs/agents/agent-3/gpu063/checks.json',
    'docs/assignments/CONTENT-067.md', 'docs/assignments/GPU-064.md',
    'docs/agents/agent-2/content065/checks.json', 'docs/agents/agent-3/gpu062/checks.json',
    'docs/assignments/CONTENT-066.md', 'docs/assignments/GPU-063.md',
    'docs/agents/agent-2/content064/checks.json', 'docs/agents/agent-3/gpu061/checks.json',
    'docs/assignments/CONTENT-065.md', 'docs/assignments/GPU-062.md',
    'docs/agents/agent-2/content063/checks.json', 'docs/agents/agent-3/gpu060/checks.json',
    'docs/assignments/CONTENT-064.md', 'docs/assignments/GPU-061.md',
    'docs/agents/agent-2/content062/checks.json', 'docs/agents/agent-3/gpu059/checks.json',
    'docs/assignments/CONTENT-063.md', 'docs/assignments/GPU-060.md',
    'crates/client/src/inspect_projection.rs', 'crates/client/tests/inspect_projection.rs',
    'docs/agents/agent-2/content061/checks.json', 'docs/agents/agent-3/gpu058/checks.json',
    'docs/assignments/CONTENT-062.md', 'docs/assignments/GPU-059.md',
    'docs/assignments/CONTENT-061.md', 'docs/assignments/GPU-058.md',
    'docs/assignments/CONTENT-060.md', 'docs/assignments/GPU-057.md',
    'docs/assignments/CONTENT-059.md', 'docs/assignments/GPU-056.md',
    'docs/assignments/CONTENT-058.md', 'docs/assignments/GPU-055.md',
    'docs/assignments/CONTENT-057.md', 'docs/assignments/GPU-054.md',
    'docs/assignments/CONTENT-056.md', 'docs/assignments/GPU-053.md',
    'docs/assignments/CONTENT-055.md', 'docs/assignments/GPU-052.md',
    'docs/assignments/CONTENT-054.md', 'docs/assignments/GPU-051.md',
    'docs/assignments/CONTENT-053.md', 'docs/assignments/GPU-050.md',
    'docs/assignments/CONTENT-052.md', 'docs/assignments/GPU-049.md', 'docs/reports/2026-12-18-consumables.md',
    'docs/assignments/CONTENT-049.md', 'docs/assignments/GPU-046.md', 'crates/client/src/renderer/ground/visibility.rs',
    'docs/assignments/CONTENT-045.md', 'docs/reports/2026-12-16-integration-44.json',
    'crates/client/src/gesture_menu/paint.rs', 'crates/client/src/scene.rs','crates/engine/src/inventory.rs',
    'docs/assignments/CONTENT-044.md', 'docs/assignments/GPU-045.md', 'docs/reports/2026-12-16-integration-43.json',
    'docs/reports/2026-12-16-ground-sync.json', 'crates/client/src/interaction.rs',
    'crates/client/src/renderer/outline.wgsl',
    'docs/assignments/CONTENT-043.md', 'docs/assignments/GPU-044.md', 'docs/reports/2026-12-16-integration-42.json',
    'docs/reports/2026-12-16-ground-stride.json', 'crates/client/src/character_capture/world/contact_probe/stride.rs',
    'crates/client/src/character_capture/world/action_probe.rs',
    'docs/assignments/CONTENT-042.md', 'docs/assignments/GPU-043.md', 'docs/reports/2026-12-16-integration-41.json',
    'docs/reports/2026-12-16-pose-actions.md','crates/client/src/gesture_clock.rs','crates/client/src/gesture_clock/tests.rs',
    'docs/assignments/CONTENT-041.md', 'docs/assignments/GPU-042.md', 'docs/reports/2026-12-16-integration-40.json',
    'docs/reports/2026-12-16-gesture-menu.md', 'crates/client/src/viewmodel.rs', 'crates/client/src/held_actions.rs',
    'crates/client/src/main.rs', 'crates/client/src/character_cpu.rs', 'crates/client/src/character_cpu/bridge.rs',
    'crates/client/src/renderer.rs.bak', 'crates/assets/src/cache/character.rs',
    'crates/engine/src/rig.rs', 'crates/engine/src/rig/instance.rs', 'crates/engine/tests/skinned_update.rs',
    'docs/contracts/CHARACTER_WORLD_PREVIEW_V1.md', 'crates/client/src/character_cpu/bridge/swing.rs',
    'tools/qa/pose_fixture.py', 'tools/qa/verify_pose_swing.py',
    'docs/contracts/UV_PAIR_STREAM_V1.md', 'docs/contracts/SKINNED_UPDATE_V1.md', 'tools/dev.ps1', 'tools/agent-scopes.json', 'tools/tests/check-ownership.Tests.ps1',
    'crates/engine/src/animation_clip.rs', 'crates/engine/src/animation_clip/tests.rs',
    'crates/client/src/character_cpu/bridge/clip.rs', 'crates/client/src/character_cpu/bridge/tests/clip.rs',
    'docs/contracts/NATIVE_JOINT_CLIP_V1.md', 'tools/qa/verify_joint_clip.py',
    'docs/assignments/CONTENT-022.md', 'docs/assignments/GPU-023.md',
    'docs/reports/2026-12-13-integration-22.json',
    'docs/assignments/CONTENT-023.md', 'docs/assignments/GPU-024.md',
    'docs/reports/2026-12-14-integration-23.json', 'tools/qa/walker_fixture.py', 'tools/qa/verify_walker.py',
    'docs/assignments/CONTENT-024.md', 'docs/assignments/GPU-025.md',
    'docs/reports/2026-12-14-integration-24.json', 'crates/engine/src/animation_clip/rotation.rs',
    'docs/assignments/CONTENT-025.md', 'docs/assignments/GPU-026.md',
    'docs/reports/2026-12-14-integration-25.json', 'crates/client/src/character_cpu/bridge/clip/rotation.rs',
    'docs/assignments/CONTENT-026.md', 'docs/assignments/GPU-027.md',
    'tools/qa/surface_fixture.py', 'docs/reports/2026-12-14-integration-26.json', 'crates/client/src/character_cpu/bridge/clip/vector.rs',
    '.github/workflows/ci.yml', 'Cargo.lock', 'docs/TASKS.md', 'AGENTS.md',
    'crates/client/src/ground_motion.rs', 'crates/client/src/ground_motion/tests.rs', 'crates/client/src/projection.rs',
    'docs/reports/2026-12-16-player-audit.md', 'crates/engine/examples/box_scaling.rs',
    'docs/assignments/CONTENT-039.md', 'docs/assignments/GPU-040.md', 'docs/reports/2026-12-16-integration-38.json',
    'crates/client/src/animation_set.rs', 'docs/contracts/ANIMATION_SET_V1.md', 'docs/reports/2026-12-16-animation-set.md',
    'docs/assignments/CONTENT-040.md', 'docs/assignments/GPU-041.md', 'docs/reports/2026-12-16-integration-39.json',
    'crates/client/src/gesture_menu.rs', 'crates/client/src/gesture_menu/input.rs',
    'docs/TECHNICAL_DEBT.md', 'docs/assignments/CONTENT-038.md', 'docs/assignments/GPU-039.md', 'docs/reports/2026-12-16-integration-37.json',
    'docs/assignments/CONTENT-037.md', 'docs/assignments/GPU-038.md', 'docs/reports/2026-12-16-integration-36.json',
    'docs/assignments/CONTENT-036.md', 'docs/assignments/GPU-037.md', 'docs/reports/2026-12-16-integration-35.json',
    'docs/assignments/CONTENT-035.md', 'docs/assignments/GPU-036.md', 'docs/reports/2026-12-16-integration-34.json',
    'docs/assignments/CONTENT-034.md', 'docs/assignments/GPU-035.md', 'docs/reports/2026-12-16-integration-33.json',
    'docs/assignments/CONTENT-033.md', 'docs/assignments/GPU-034.md', 'docs/reports/2026-12-16-integration-32.json',
    'docs/assignments/CONTENT-032.md', 'docs/assignments/GPU-033.md', 'docs/reports/2026-12-16-integration-31.json',
    'docs/assignments/CONTENT-031.md', 'docs/assignments/GPU-032.md', 'docs/reports/2026-12-15-integration-30.json',
    'tools/qa/courier_surface.py', 'tools/qa/run_fixture.py',
    'docs/assignments/CONTENT-030.md', 'docs/assignments/GPU-031.md', 'docs/reports/2026-12-15-integration-29.json',
    'docs/assignments/CONTENT-029.md', 'docs/assignments/GPU-030.md',
    'docs/reports/2026-12-15-integration-28.json', 'tools/qa/preview_fixture.py',
    'crates/client/src/character_capture/world/inputs.rs', 'crates/client/tests/character_cpu_cli.rs',
    'docs/assignments/CONTENT-027.md', 'docs/assignments/GPU-028.md',
    'docs/assignments/CONTENT-028.md', 'docs/assignments/GPU-029.md',
    'docs/reports/2026-12-15-integration-27.json', 'tools/qa/verify_surface.py',
    'crates/client/src/character_capture/surface.rs', 'crates/client/src/renderer/character/surface.rs',
    'crates/client/src/renderer/character_surface.wgsl', 'crates/client/src/character_cpu/uv_input.rs',
    'docs/contracts/CHARACTER_CAPTURE_FRAMING_V1.md', 'docs/contracts/THIRD_BODY_LOD_SOURCE_V1.md'
)
foreach ($worker in $workers) {
    $role = $activeRoles | Where-Object { $_.name -ceq $worker.Role }
    $grants = @($role.allowed_prefixes)
    $status = @($grants | Where-Object { $_.EndsWith('/STATUS.md') })
    $receipt = $grants[-1]
    foreach ($wrongTask in @($worker.Retired, $worker.Future, $worker.OtherTask)) {
        Expect-Scope $worker.Branch $wrongTask $status $false
    }
    Expect-Scope ($worker.Branch + '/next') $worker.Task $grants $true
    foreach ($path in $grants) {
        Expect-Scope $worker.Branch $worker.Task @($path) $true
        $firstSlash = $path.IndexOf('/')
        $lookalikes = @(
            $path.ToUpperInvariant(), ($path + '.bak'), ($path + '/other'), $path.Replace('/', '\'), ('/' + $path),
            $path.Insert($firstSlash, '/.'), $path.Insert($firstSlash, '/bad/..')
        )
        foreach ($lookalike in $lookalikes) {
            Expect-Scope $worker.Branch $worker.Task @($lookalike) $false
        }
        Expect-Scope $worker.Other $worker.OtherTask @($path) $false
    }
    $directory = $receipt.Substring(0, $receipt.LastIndexOf('/'))
    $basename = $receipt.Substring($directory.Length + 1)
    foreach ($lookalike in @(($directory + '/another.rs'), ($directory + '-more/' + $basename), $directory, ($directory + '/tmp/receipt.json'))) {
        Expect-Scope $worker.Branch $worker.Task @($lookalike) $false
    }
    $assignment = 'docs/assignments/' + $role.active_tasks[0] + '.md'
    $frozenPaths = $shared + @($assignment) + @($role.denied_paths) + @($role.denied_prefixes | ForEach-Object { $_ + 'old.rs' })
    foreach ($frozen in $frozenPaths) {
        Expect-Scope $worker.Branch $worker.Task @($frozen, $receipt) $false
    }
}

Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/character_capture/ground_motion.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/character_capture/ground_motion/tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/camera/obstruction.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/camera/third/other.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/examples/compose_surface.rs') $false
Expect-Scope 'codex/agent-2-content' $contentTask @('crates/assets/examples/compose_surface/tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/camera/third.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/camera/third/regressions/other.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/character_capture/gesture_mask/other.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/character_capture/gesture_mask.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/character_capture/gesture_mask/tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/character_capture/gesture_clock/other.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/character_capture/gesture_clock.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/character_capture/gesture_clock/tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/character_capture/gesture_mask.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/character_capture/world/gestures.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/character_capture/world/gestures/probe.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/character_capture/look_pose/other.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/character_capture.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/character_capture/look_pose/tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/character_capture/look_pose/active/other.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/character_cpu/bridge/clip/ground.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/character_capture/look_pose.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/character_capture/look_pose/active.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/character_capture/look_pose/active/tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' $rendererTask @('crates/client/src/camera/third/regressions/near_plane/other.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-036' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-037' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-092' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-087' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-093' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-088' @('docs/agents/agent-3/STATUS.md') $false
# Compare the current pair at the top of TASKS with the two assignments.
# These documents are checks, never a source of permissions for a branch.
$docs = Join-Path $PSScriptRoot '../../docs'
$tasks = Get-Content -LiteralPath (Join-Path $docs 'TASKS.md') -Raw -Encoding UTF8
$current = ($tasks -split '(?m)^## ', 3)[1]
foreach ($worker in $workers) {
    $id = $worker.Task.Substring('Task: '.Length)
    if (-not $current.Contains("](assignments/$id.md)")) {
        throw "The active task $id is missing from the current assignments in docs/TASKS.md"
    }
    $assignment = Get-Content -LiteralPath (Join-Path $docs "assignments/$id.md") -Raw -Encoding UTF8
    $files = ($assignment -split '(?m)^## ')[-1]
    $listed = @($files -split '\r?\n' | ForEach-Object {
        if ($_ -cmatch '^- (.+)$') { $Matches[1] }
    } | Sort-Object -CaseSensitive -Unique)
    Expect-PolicyList $worker.Role 'allowed_prefixes' $listed
}

Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-094' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-089' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-095' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-090' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-096' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-091' @('docs/agents/agent-3/STATUS.md') $false
# Keep exact role lists independent of runtime expectations.
Expect-PolicyList 'content' 'active_tasks' @('CONTENT-100')
Expect-PolicyList 'content' 'allowed_prefixes' @('docs/agents/agent-2/STATUS.md','docs/agents/agent-2/CONTENT-100.md','crates/client/src/dashboard/ground/parity/receipts.rs','crates/client/src/dashboard/ground/parity/receipts/late.rs')
Expect-PolicyList 'content' 'denied_paths' @('crates/assets/src/cache.rs','crates/assets/src/main.rs','crates/assets/src/audio_inventory.rs','crates/assets/src/bundle/audio_audit.rs','crates/assets/src/surface_import/effective.rs','docs/agents/agent-2/CONTENT-014.md','crates/assets/src/bundle/character.rs','crates/assets/src/bundle/character/face_resources/source.rs','crates/assets/src/bundle/character/face_resources/config.rs','crates/assets/src/bundle/character/face_resources/fixtures.rs','crates/assets/src/bundle/character/face_resources/tests.rs','crates/assets/src/bundle/character/face_resources/io_tests.rs','crates/assets/src/bundle/character/face_resources/source_tests.rs','docs/agents/agent-2/CONTENT-015.md','crates/assets/src/bundle/character/face_resources.rs','crates/assets/src/bundle/character/face_resources/texture0.rs','docs/agents/agent-2/CONTENT-016.md','docs/agents/agent-2/CONTENT-017.md','docs/agents/agent-2/CONTENT-018.md','crates/assets/src/character_uv.rs','docs/agents/agent-2/CONTENT-019.md','crates/assets/src/uv_stream.rs','docs/agents/agent-2/CONTENT-020.md','crates/assets/src/uv_producer.rs','docs/agents/agent-2/CONTENT-021.md','crates/assets/src/character_surface.rs','docs/agents/agent-2/CONTENT-022.md','crates/assets/src/animation_targets.rs','docs/agents/agent-2/CONTENT-023.md','crates/assets/src/rotation_keys.rs','docs/agents/agent-2/CONTENT-024.md','crates/assets/src/joint_targets.rs','docs/agents/agent-2/CONTENT-025.md','crates/assets/src/vector_keys.rs','docs/agents/agent-2/CONTENT-026.md','crates/assets/src/surface_payload.rs','docs/agents/agent-2/CONTENT-027.md','crates/assets/src/surface_encoder.rs','docs/agents/agent-2/CONTENT-028.md','crates/assets/src/lib.rs','crates/assets/src/surface_layers.rs','crates/assets/src/surface_layers/tests.rs','docs/agents/agent-2/CONTENT-029.md','docs/agents/agent-2/CONTENT-030.md','docs/agents/agent-2/CONTENT-031.md','crates/assets/examples/compose_surface.rs','crates/assets/examples/compose_surface/tests.rs','docs/agents/agent-2/CONTENT-032.md','docs/agents/agent-2/CONTENT-033.md','docs/agents/agent-2/CONTENT-034.md','docs/agents/agent-2/CONTENT-035.md','docs/agents/agent-2/CONTENT-036.md','docs/agents/agent-2/CONTENT-037.md','docs/agents/agent-2/CONTENT-038.md','docs/agents/agent-2/CONTENT-039.md','docs/agents/agent-2/CONTENT-040.md','docs/agents/agent-2/CONTENT-041.md','docs/agents/agent-2/CONTENT-042.md','docs/agents/agent-2/CONTENT-043.md','docs/agents/agent-2/CONTENT-044.md','docs/agents/agent-2/CONTENT-045.md','docs/agents/agent-2/CONTENT-049.md','docs/agents/agent-2/CONTENT-050.md','docs/agents/agent-2/CONTENT-051.md','docs/agents/agent-2/CONTENT-052.md','docs/agents/agent-2/CONTENT-053.md','docs/agents/agent-2/CONTENT-054.md','docs/agents/agent-2/CONTENT-055.md','docs/agents/agent-2/CONTENT-056.md','docs/agents/agent-2/CONTENT-057.md','docs/agents/agent-2/CONTENT-058.md','docs/agents/agent-2/CONTENT-059.md','docs/agents/agent-2/CONTENT-060.md','docs/agents/agent-2/CONTENT-061.md','docs/agents/agent-2/CONTENT-062.md','docs/agents/agent-2/CONTENT-063.md','docs/agents/agent-2/CONTENT-064.md','docs/agents/agent-2/CONTENT-065.md','docs/agents/agent-2/CONTENT-066.md','docs/agents/agent-2/CONTENT-067.md','docs/agents/agent-2/CONTENT-068.md','docs/agents/agent-2/CONTENT-069.md','docs/agents/agent-2/CONTENT-070.md','docs/agents/agent-2/CONTENT-071.md','docs/agents/agent-2/CONTENT-072.md','docs/agents/agent-2/CONTENT-073.md')
Expect-PolicyList 'content' 'denied_prefixes' @('crates/assets/src/cache/','crates/assets/src/audio_inventory/','crates/assets/src/bundle/audio_audit/','docs/agents/agent-2/content014/','docs/agents/agent-2/content015/','crates/assets/src/bundle/character/face_resources/texture0/','docs/agents/agent-2/content016/','docs/agents/agent-2/content017/','docs/agents/agent-2/content018/','crates/assets/src/character_uv/','docs/agents/agent-2/content019/','crates/assets/src/uv_stream/','docs/agents/agent-2/content020/','crates/assets/src/uv_producer/','docs/agents/agent-2/content021/','crates/assets/src/character_surface/','docs/agents/agent-2/content022/','crates/assets/src/animation_targets/','docs/agents/agent-2/content023/','crates/assets/src/rotation_keys/','docs/agents/agent-2/content024/','crates/assets/src/joint_targets/','docs/agents/agent-2/content025/','crates/assets/src/vector_keys/','docs/agents/agent-2/content026/','crates/assets/src/surface_payload/','docs/agents/agent-2/content027/','crates/assets/src/surface_encoder/','docs/agents/agent-2/content028/','docs/agents/agent-2/content029/','docs/agents/agent-2/content030/','docs/agents/agent-2/content031/','docs/agents/agent-2/content032/','docs/agents/agent-2/content033/','docs/agents/agent-2/content034/','docs/agents/agent-2/content035/','docs/agents/agent-2/content036/','docs/agents/agent-2/content037/','docs/agents/agent-2/content038/','docs/agents/agent-2/content039/','docs/agents/agent-2/content040/','docs/agents/agent-2/content041/','docs/agents/agent-2/content042/','docs/agents/agent-2/content043/','docs/agents/agent-2/content044/','docs/agents/agent-2/content045/','docs/agents/agent-2/content049/','docs/agents/agent-2/content050/','docs/agents/agent-2/content051/','docs/agents/agent-2/content052/','docs/agents/agent-2/content053/','docs/agents/agent-2/content054/','docs/agents/agent-2/content055/','docs/agents/agent-2/content056/','docs/agents/agent-2/content057/','docs/agents/agent-2/content058/','docs/agents/agent-2/content059/','docs/agents/agent-2/content060/','docs/agents/agent-2/content061/','docs/agents/agent-2/content062/','docs/agents/agent-2/content063/','docs/agents/agent-2/content064/','docs/agents/agent-2/content065/','docs/agents/agent-2/content066/','docs/agents/agent-2/content067/','docs/agents/agent-2/content068/','docs/agents/agent-2/content069/','docs/agents/agent-2/content070/','docs/agents/agent-2/content071/','docs/agents/agent-2/content072/','docs/agents/agent-2/content073/')
Expect-PolicyList 'renderer' 'active_tasks' @('GPU-095')
Expect-PolicyList 'renderer' 'allowed_prefixes' @('docs/agents/agent-3/STATUS.md','docs/agents/agent-3/GPU-095.md','crates/host/src/network/window/tests/actions/ladder.rs','crates/host/src/network/window/tests/actions/ladder/angles.rs')
Expect-PolicyList 'renderer' 'denied_paths' @('crates/client/src/renderer/skin_probe.wgsl','crates/client/src/renderer/skin_probe_gpu/codec.rs','crates/client/src/renderer/skin_probe_gpu/oracle.rs','crates/client/src/renderer/skin_probe_gpu/fixtures.rs','crates/client/src/renderer/brdf_probe_contract.rs','crates/client/src/renderer/brdf_reference.rs','crates/client/src/renderer/brdf_shared.wgsl','crates/client/src/renderer/brdf_probe.wgsl','crates/client/src/renderer/brdf_raster.wgsl','docs/agents/agent-3/GPU-012.md','crates/client/src/renderer/skin_draw.wgsl','crates/client/src/renderer/skin_draw_gpu.rs','crates/client/src/renderer/skin_probe_gpu.rs','docs/agents/agent-3/GPU-013.md','crates/client/build.rs','crates/client/src/renderer/character.rs','crates/client/src/renderer/backend/character.rs','crates/client/src/renderer/character.wgsl','crates/client/src/renderer/character_tests.rs','crates/client/src/renderer/character_gpu_tests.rs','docs/agents/agent-3/GPU-014.md','crates/client/src/renderer/character_material_tests.rs','crates/client/src/renderer/character_material_gpu_tests.rs','docs/agents/agent-3/GPU-015.md','crates/client/src/renderer/materials.rs','crates/client/src/renderer/textures.rs','crates/client/src/renderer/lighting.rs','crates/client/src/renderer/material_memory_tests.rs','crates/client/src/renderer/material_memory_gpu_tests.rs','docs/agents/agent-3/GPU-016.md','crates/engine/src/lib.rs','crates/engine/src/animation_curve.rs','docs/agents/agent-3/GPU-017.md','crates/client/src/camera.rs','crates/client/src/camera/character_framing.rs','crates/client/src/camera/character_framing/tests.rs','docs/agents/agent-3/GPU-018.md','crates/client/src/camera/character_framing/gpu_tests/placement.rs','docs/agents/agent-3/GPU-019.md','crates/client/src/camera/character_framing/gpu_tests/uv.rs','docs/agents/agent-3/GPU-020.md','crates/client/src/camera/character_framing/gpu_tests/deformation.rs','docs/agents/agent-3/GPU-021.md','crates/client/src/camera/character_framing/gpu_tests/occlusion.rs','docs/agents/agent-3/GPU-022.md','crates/client/src/camera/character_framing/gpu_tests/shoulder.rs','docs/agents/agent-3/GPU-023.md','crates/client/src/camera/character_framing/gpu_tests/joint_clip.rs','docs/agents/agent-3/GPU-024.md','crates/client/src/camera/character_framing/gpu_tests/lod_pose.rs','docs/agents/agent-3/GPU-025.md','crates/client/src/camera/character_framing/gpu_tests/pose_blend.rs','docs/agents/agent-3/GPU-026.md','crates/client/src/camera/character_framing/gpu_tests.rs','crates/client/src/camera/character_framing/gpu_tests/rotation_skin.rs','docs/agents/agent-3/GPU-027.md','crates/client/src/character_capture/surface_input.rs','docs/agents/agent-3/GPU-028.md','docs/agents/agent-3/GPU-029.md','crates/client/src/character_capture/surface_light.rs','crates/client/src/character_capture/surface_light/tests.rs','crates/client/src/renderer/character_surface_lit.wgsl','docs/agents/agent-3/GPU-030.md','crates/client/src/renderer/character/surface.rs','crates/client/src/character_capture/surface_gpu_tests/reference.rs','crates/client/src/renderer/character/plan.rs','crates/client/src/renderer/character/pipeline.rs','crates/client/src/renderer/character/gpu.rs','crates/client/src/character_capture/surface_gpu_tests.rs','crates/client/src/character_capture/surface_gpu_tests/lit.rs','docs/agents/agent-3/GPU-031.md','crates/client/src/character_capture/ground_motion.rs','crates/client/src/character_capture/ground_motion/tests.rs','docs/agents/agent-3/GPU-032.md','crates/client/src/camera/third.rs','docs/agents/agent-3/GPU-033.md','crates/client/src/character_capture/gesture_mask.rs','crates/client/src/character_capture/gesture_mask/tests.rs','docs/agents/agent-3/GPU-034.md','crates/client/src/character_capture/gesture_clock.rs','crates/client/src/character_capture/gesture_clock/tests.rs','docs/agents/agent-3/GPU-035.md','crates/client/src/character_capture.rs','crates/client/src/character_capture/look_pose/tests.rs','docs/agents/agent-3/GPU-036.md','crates/client/src/character_capture/look_pose.rs','crates/client/src/character_capture/look_pose/active.rs','crates/client/src/character_capture/look_pose/active/tests.rs','docs/agents/agent-3/GPU-037.md','crates/client/src/camera/third/regressions.rs','crates/client/src/camera/third/regressions/near_plane.rs','docs/agents/agent-3/GPU-038.md','docs/agents/agent-3/GPU-039.md','crates/client/src/gesture_menu/layout.rs','crates/client/tests/gesture_layout.rs','docs/agents/agent-3/GPU-040.md','docs/agents/agent-3/GPU-041.md','docs/agents/agent-3/GPU-042.md','docs/agents/agent-3/GPU-043.md','docs/agents/agent-3/GPU-044.md','docs/agents/agent-3/GPU-045.md','docs/agents/agent-3/GPU-046.md','docs/agents/agent-3/GPU-047.md','docs/agents/agent-3/GPU-048.md','docs/agents/agent-3/GPU-049.md','docs/agents/agent-3/GPU-050.md','docs/agents/agent-3/GPU-051.md','crates/client/src/character_capture/held_parts.rs','crates/client/tests/held_parts.rs','crates/client/src/character_capture/held_parts/manifest.rs','crates/client/src/character_capture/held_parts/load.rs','crates/client/src/character_capture/held_parts/sample.rs','crates/client/src/character_capture/held_parts/geometry.rs','crates/client/src/character_capture/held_parts/tests.rs','docs/agents/agent-3/GPU-052.md','crates/client/src/character_capture/held_surface.rs','crates/client/tests/held_surface.rs','crates/client/src/character_capture/held_surface/atlas.rs','crates/client/src/character_capture/held_surface/tests.rs','docs/agents/agent-3/GPU-053.md','crates/client/src/character_capture/held_material.rs','crates/client/tests/held_material.rs','crates/client/src/character_capture/held_material/tests.rs','crates/client/src/character_capture/held_material/sample.wgsl','docs/agents/agent-3/GPU-054.md','crates/client/src/character_capture/held_mips.rs','crates/client/tests/held_mips.rs','crates/client/src/character_capture/held_mips/tests.rs','crates/client/src/character_capture/held_mips/level.wgsl','docs/agents/agent-3/GPU-055.md','crates/client/src/character_capture/held_upload.rs','crates/client/tests/held_upload.rs','crates/client/src/character_capture/held_upload/tests.rs','crates/client/src/character_capture/held_upload/vertex.wgsl','docs/agents/agent-3/GPU-056.md','docs/agents/agent-3/GPU-057.md','docs/agents/agent-3/GPU-058.md','crates/client/src/inspect_projection.rs','crates/client/tests/inspect_projection.rs','docs/agents/agent-3/GPU-059.md','crates/client/src/character_capture/held_channels.rs','crates/client/src/character_capture/held_channels/tests.rs','crates/client/src/character_capture/held_channels/sample.wgsl','crates/client/tests/held_channels.rs','docs/agents/agent-3/GPU-060.md','crates/client/src/character_capture/item_particles.rs','crates/client/src/character_capture/item_particles/tests.rs','crates/client/src/character_capture/item_particles/profile.rs','crates/client/tests/item_particles.rs','docs/agents/agent-3/GPU-061.md','crates/client/src/renderer/item_billboards.rs','crates/client/src/renderer/item_billboards/tests.rs','crates/client/src/renderer/item_billboards.wgsl','crates/client/tests/item_billboards.rs','docs/agents/agent-3/GPU-062.md','crates/client/src/renderer/item_emitters.rs','crates/client/src/renderer/item_emitters/tests.rs','crates/client/tests/item_emitters.rs','docs/agents/agent-3/GPU-063.md','crates/client/src/renderer/item_particle_draw.rs','crates/client/src/renderer/item_particle_draw/tests.rs','crates/client/tests/item_particle_draw.rs','docs/agents/agent-3/GPU-064.md','crates/client/src/renderer/item_particle_stream.rs','crates/client/src/renderer/item_particle_stream/tests.rs','crates/client/tests/item_particle_stream.rs','docs/agents/agent-3/GPU-065.md','crates/client/src/renderer/ground_particles.rs','crates/client/src/renderer/ground_particles/tests.rs','crates/client/tests/ground_particles.rs','docs/agents/agent-3/GPU-066.md','crates/client/src/renderer/portrait_particles.rs','crates/client/src/renderer/portrait_particles/tests.rs','crates/client/tests/portrait_particles.rs','docs/agents/agent-3/GPU-067.md','crates/client/src/renderer/overlay_clip.rs','crates/client/src/renderer/overlay_clip/tests.rs','crates/client/tests/overlay_clip.rs','docs/agents/agent-3/GPU-068.md','crates/client/src/renderer/card_text.rs','crates/client/src/renderer/card_text/tests.rs','crates/client/tests/card_text.rs','docs/agents/agent-3/GPU-069.md','crates/client/src/renderer/vision_grade.rs','crates/client/src/renderer/vision_grade/tests.rs','crates/client/tests/vision_grade.rs','docs/agents/agent-3/GPU-070.md')
Expect-PolicyList 'renderer' 'denied_prefixes' @('docs/agents/agent-3/gpu012/','crates/client/src/renderer/skin_draw_gpu/','docs/agents/agent-3/gpu013/','docs/agents/agent-3/gpu014/','docs/agents/agent-3/gpu015/','docs/agents/agent-3/gpu016/','crates/engine/src/animation_curve/','docs/agents/agent-3/gpu017/','docs/agents/agent-3/gpu018/','crates/client/src/camera/character_framing/gpu_tests/placement/','docs/agents/agent-3/gpu019/','crates/client/src/camera/character_framing/gpu_tests/uv/','docs/agents/agent-3/gpu020/','crates/client/src/camera/character_framing/gpu_tests/deformation/','docs/agents/agent-3/gpu021/','crates/client/src/camera/character_framing/gpu_tests/occlusion/','docs/agents/agent-3/gpu022/','crates/client/src/camera/character_framing/gpu_tests/shoulder/','docs/agents/agent-3/gpu023/','crates/client/src/camera/character_framing/gpu_tests/joint_clip/','docs/agents/agent-3/gpu024/','crates/client/src/camera/character_framing/gpu_tests/lod_pose/','docs/agents/agent-3/gpu025/','crates/client/src/camera/character_framing/gpu_tests/pose_blend/','docs/agents/agent-3/gpu026/','crates/client/src/camera/character_framing/gpu_tests/rotation_skin/','docs/agents/agent-3/gpu027/','crates/client/src/character_capture/surface_input/','docs/agents/agent-3/gpu028/','docs/agents/agent-3/gpu029/','docs/agents/agent-3/gpu030/','docs/agents/agent-3/gpu031/','crates/client/src/renderer/character/','crates/client/src/character_capture/surface_gpu_tests/','docs/agents/agent-3/gpu032/','docs/agents/agent-3/gpu033/','docs/agents/agent-3/gpu034/','docs/agents/agent-3/gpu035/','docs/agents/agent-3/gpu036/','docs/agents/agent-3/gpu037/','docs/agents/agent-3/gpu038/','docs/agents/agent-3/gpu039/','docs/agents/agent-3/gpu040/','docs/agents/agent-3/gpu041/','docs/agents/agent-3/gpu042/','docs/agents/agent-3/gpu043/','docs/agents/agent-3/gpu044/','docs/agents/agent-3/gpu045/','docs/agents/agent-3/gpu046/','docs/agents/agent-3/gpu047/','docs/agents/agent-3/gpu048/','docs/agents/agent-3/gpu049/','docs/agents/agent-3/gpu050/','docs/agents/agent-3/gpu051/','docs/agents/agent-3/gpu052/','docs/agents/agent-3/gpu053/','docs/agents/agent-3/gpu054/','docs/agents/agent-3/gpu055/','docs/agents/agent-3/gpu056/','docs/agents/agent-3/gpu057/','docs/agents/agent-3/gpu058/','docs/agents/agent-3/gpu059/','docs/agents/agent-3/gpu060/','docs/agents/agent-3/gpu061/','docs/agents/agent-3/gpu062/','docs/agents/agent-3/gpu063/','docs/agents/agent-3/gpu064/','docs/agents/agent-3/gpu065/','docs/agents/agent-3/gpu066/','docs/agents/agent-3/gpu067/','docs/agents/agent-3/gpu068/','docs/agents/agent-3/gpu069/','docs/agents/agent-3/gpu070/')
Write-Output "Ownership policy tests PASS: $checks cases"
