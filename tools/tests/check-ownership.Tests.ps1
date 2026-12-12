# Ready replacement for tools/tests/check-ownership.Tests.ps1 after INT014.
# Relative imports intentionally target that repository destination.
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '../check-ownership.ps1')
$policy = Get-Content (Join-Path $PSScriptRoot '../agent-scopes.json') -Raw | ConvertFrom-Json
$checks = 0
function Expect-Scope {
    param([string]$Branch, [string]$Body, [string[]]$Paths, [bool]$Pass)
    $accepted = $true
    try { $null = Test-AgentScope -Policy $policy -Branch $Branch -Body $Body -Paths $Paths }
    catch { $accepted = $false }
    if ($accepted -ne $Pass) { throw "Ownership expectation failed: $Branch / $($Paths -join ',')" }
    $script:checks++
}

# Existing 257-case baseline retains every case; current body IDs rotate to C015/G016.
# Keep path rejection cases on active IDs so a retired task cannot mask a bad allow-list.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/appearance.rs','docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content/next' 'Task: CONTENT-015' @('crates/assets/tests/original_character_appearance.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/tests/original_character_appearance.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/character.rs','docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/native-foundation' '' @('Cargo.lock','AGENTS.md') $true
Expect-Scope 'codex/agent-1-core' '' @('crates/engine/examples/scaling.rs') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/cache.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/CACHE.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/cache/materials.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/CACHE/materials.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/main.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: CONTENT-015' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' '' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/unknown' 'Task: CONTENT-015' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/../../client/src/main.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer.rs.extra') $false
# A move from another owner's file is represented by delete+add, not just its
# allowed destination. The source must still reject the complete change set.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/client/src/main.rs','crates/assets/src/moved.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('.github/workflows/ci.yml') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/TASKS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/build.rs','crates/client/src/renderer/materials/unlit.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/build.rs.extra') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-005' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-003' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-003' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-004' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-004' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/audio_inventory/decode.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/audio_inventory.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/main.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/audio_audit/effects.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/audio_audit.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-005' @('crates/assets/src/bundle/surfaces.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-006' @('crates/client/src/renderer/materials.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-006' @('crates/assets/src/bundle/surfaces.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-007' @('crates/client/src/renderer/materials.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/surface_import/effective.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-007' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-008' @('docs/agents/agent-3/STATUS.md') $false
# Completed task IDs must reject even when every changed path belongs to the role.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-008' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-009' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/build.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/character.wgsl','crates/client/src/renderer/character/tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/brdf_probe_contract.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/brdf_reference.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-009' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-010' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/raw_mesh.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/import.rs','crates/assets/tests/original_character_appearance.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/probe_support.rs','crates/client/src/renderer/skin_probe_gpu/vulkan.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-010' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-011' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/root_bone/source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/animation.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/appearance/capture.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/tests/original_character_bindings.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/brdf_shared.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/brdf_raster_gpu/fixtures.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/character/codec.rs','crates/client/src/renderer/character/oracle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/engine/src/rig/skin.rs') $false

# Retired IDs reject even for otherwise permitted own notes.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-012' @('docs/agents/agent-3/STATUS.md') $false

# Narrow helper/parent access is path authorization only. The lead must review
# new appearance orchestration and production renderer opt-in hunks separately.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/preflight.rs') $false
# Retained negative: retired C014 never authorizes the new C015 thin-export exception.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-014' @('crates/assets/src/bundle/character.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/skin_probe_gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/skin_probe_gpu/vulkan.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/probe_support/vulkan.rs') $false
Expect-Scope 'codex/agent-3-renderer/next' 'Task: GPU-016' @('crates/client/src/renderer/character.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu014/fixtures.json') $false

# CONTENT011's accepted module/opt-in and unrelated source/native layers are closed.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/curves.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/curves/keys.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/tests/original_character_curves.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/skin.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/rig_source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/lib.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/appearance_extra.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/appearance.rs.bak') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/preflight.rs.extra') $false

# Accepted GPU012 compute math/ABI/oracle/fixtures remain immutable, including
# case variants of explicit denies. Old Vulkan/calibration paths are closed.
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/skin_probe.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/SKIN_PROBE.WGSL') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/skin_probe_gpu/codec.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/skin_probe_gpu/CODEC.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/skin_probe_gpu/oracle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/skin_probe_gpu/ORACLE.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/skin_probe_gpu/fixtures.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/skin_probe_gpu/FIXTURES.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/skin_probe_gpu/wire.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/skin_probe_gpu/tests.rs') $false

# The current narrow own-notes scope must not reopen accepted GPU012
# snapshots/receipts/checkpoints, even through alternate casing or a new file.
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu012/fixtures.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/GPU012/FIXTURES.JSON') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu012/new-note.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/GPU-012.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu-012.MD') $false

# Accepted BRDF and G014 character paths are closed under the active G016 ID.
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/brdf_probe_gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/brdf_probe_gpu/vulkan.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/brdf_raster_gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/brdf_raster_gpu/vulkan.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/brdf_probe.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/brdf_raster.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/brdf_reference/tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/character.rs.extra') $false

# Both workers still reject manifests, lockfile, CI and common contracts.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('Cargo.toml') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('Cargo.lock') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/Cargo.toml') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('Cargo.toml') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('Cargo.lock') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/Cargo.toml') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('.github/workflows/ci.yml') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/contracts/GPU_SKIN_POSITIONS_V1.md') $false

# --no-renames represents both sides. A permitted new destination must not hide
# deletion of accepted old code or a frozen snapshot outside the new scope.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/curves/keys.rs','crates/assets/src/bundle/character/appearance/keys.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/skin_probe_gpu/codec.rs','crates/client/src/renderer/character/codec.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu012/fixtures.json','docs/agents/agent-3/gpu014/fixtures.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/appearance.rs','.github/workflows/ci.yml') $false

# INT012 completed IDs reject even their current role's STATUS path.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('docs/agents/agent-3/STATUS.md') $false
# C013/G014 notes and production test files are now historical accepted evidence.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/CONTENT-013.md','docs/agents/agent-2/content013/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/content-012-receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/CONTENT-012.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/geometry.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/GPU-014.md','docs/agents/agent-3/gpu014/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/GPU-013.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu013/fixtures.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/skin_draw.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/skin_draw_gpu/codec.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/character_tests.rs','crates/client/src/renderer/character_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/main.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/content-012-receipt.json','docs/agents/agent-2/content013/moved.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/skin_draw_gpu/codec.rs','crates/client/src/renderer/character/codec.rs') $false

# INT013 completed IDs reject even their still-permitted role STATUS path.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('docs/agents/agent-2/CONTENT-014.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/materials.rs') $false

# Rotated own-note positives; original negative paths remain unchanged and frozen.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/STATUS.md') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/CONTENT-015.md') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/content015/receipt.json') $true
Expect-Scope 'codex/agent-2-content/next' 'Task: CONTENT-015' @('docs/agents/agent-2/content015/source/anchors.md') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/CONTENT-013.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/content013/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/status.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/content-014.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/CONTENT014/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/STATUS.md.extra') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/CONTENT-014.md.bak') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/content0140/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/content014-extra/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/content014.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/content014/../CONTENT-013.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/content014/./receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs\agents\agent-2\content014\receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('/docs/agents/agent-2/content014/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/assignments/CONTENT-014.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/reports/2026-12-12-integration-13.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/appearance.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/tests/original_character_appearance.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/appearance/new_audit.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/import.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/engine/src/rig.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('tools/agent-scopes.json') $false

# Current G016 production/test paths are exact; no directory-wide Rust grant.
# Path policy cannot enforce hunk semantics. Lead review must keep renderer.rs /
# materials.rs / textures.rs to allocation-byte bookkeeping; preserve G012..G015,
# and restrict lighting.rs to matching size bookkeeping/read-only getters.
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/materials.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/textures.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/lighting.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/material_memory_tests.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/material_memory_gpu_tests.rs') $true
Expect-Scope 'codex/agent-3-renderer/next' 'Task: GPU-016' @('crates/client/src/renderer/materials.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/STATUS.md') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/GPU-016.md') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu016/receipt.json') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu016/readback/diagnostics.json') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/Renderer.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/MATERIALS.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/Textures.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/Lighting.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/CHARACTER_MATERIAL_TESTS.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/character_material_GPU_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/materials.rs.extra') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/textures.rs.bak') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/lighting.rs.extra') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/character_material_tests.rs.extra') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/character_material_gpu_tests.rs.bak') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/materials/unrelated.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/materials/unlit.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/textures/upload.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/lighting/resident.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/character_material_tests/helper.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/character_material_gpu_tests/helper.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/../renderer/materials.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/./textures.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates\client\src\renderer\materials.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('/crates/client/src/renderer/lighting.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/status.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu-015.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/GPU015/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/STATUS.md.extra') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/GPU-015.md.bak') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu0150/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu015-extra/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu015/../GPU-014.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu015/./receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs\agents\agent-3\gpu015\receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('/docs/agents/agent-3/gpu015/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/assignments/GPU-015.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/reports/2026-12-12-integration-13.json') $false

# Accepted G014 implementation/shader/tests and all earlier GPU proof stay frozen.
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/build.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/character.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/character/plan.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/character/pipeline.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/character/gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/CHARACTER/new.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/backend/character.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/backend/character.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/character.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/CHARACTER.WGSL') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/character_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/character_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/GPU-014.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu014/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/GPU014/FIXTURES.JSON') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu-014.MD') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/skin_draw_gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/brdf_raster_gpu/oracle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/brdf_reference/math.rs') $false

# Shared runtime/cache/device ownership and workflow remain outside G016.
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/imported_gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/imported_gpu/upload.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/scene.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/scene/character.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/backend.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/scene.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/assets/src/cache.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/assets/src/cache/materials.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('cache/character.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/engine/src/rig.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('tools/agent-scopes.json') $false

# Task/branch rejection uses otherwise permitted paths to avoid hiding its cause.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: content-015' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: GPU-016' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' '' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: gpu-016' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: CONTENT-015' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' '' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'Codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'Codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/STATUS.md') $false

# --no-renames: an allowed current destination cannot hide a frozen source.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/appearance.rs','docs/agents/agent-2/content014/source.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/content013/receipt.json','docs/agents/agent-2/content014/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/character.rs','crates/client/src/renderer/character_material_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/skin_draw_gpu/codec.rs','crates/client/src/renderer/character_material_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu014/receipt.json','docs/agents/agent-3/gpu015/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/materials.rs','crates/client/src/renderer/materials/unrelated.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/STATUS.md','.github/workflows/ci.yml') $false

# The lead role remains unchanged and owns shared prerequisites.
Expect-Scope 'main' '' @('Cargo.toml','crates/assets/src/cache/materials.rs') $true
Expect-Scope 'codex/agent-1-core/next' '' @('tools/agent-scopes.json','.github/workflows/ci.yml') $true
# INT014: path authorization permits only the new C015 module/export and G016
# allocation-size files. It cannot inspect Rust hunks: lead review must verify
# character.rs has only pub mod face_resources; and renderer.rs only the summary
# wrapper/type visibility/test registrations. No broader module/body permission.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character.rs') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/face_resources.rs') $true
Expect-Scope 'codex/agent-2-content/next' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/face_resources/source.rs') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/face_resources/tests/handwritten.rs','docs/agents/agent-2/content015/receipt.json') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character.rs.extra') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/Character.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/face_resources.rs.extra') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/face_resources.rs.bak') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/face_resources_extra.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/face_resources0.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/face_resources0/source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/face_resources-extra/source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/FACE_RESOURCES.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/FACE_RESOURCES/source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/face_resources') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/face_resources/../import.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/face_resources/./source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates\assets\src\bundle\character\face_resources\source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('/crates/assets/src/bundle/character/face_resources/source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/content-015.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/CONTENT015/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/CONTENT-015.md.bak') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/content0150/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/content015-extra/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/content015.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/content015') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/content015/../CONTENT-014.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/content015/./receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs\agents\agent-2\content015\receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('/docs/agents/agent-2/content015/receipt.json') $false

# Newly frozen C014/G015 evidence is explicitly denied, including casing variants.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/CONTENT-014.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/content-014.MD') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/content014/witness.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/CONTENT014/VERIFY-SOURCE.CJS') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/character_material_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/CHARACTER_MATERIAL_TESTS.RS') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/character_material_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/CHARACTER_MATERIAL_GPU_TESTS.RS') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/GPU-015.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu-015.MD') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu015/hardware-receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/GPU015/CPU-REFERENCE.JSON') $false

# New exact test paths never authorize siblings, suffixes or directories.
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/MATERIAL_MEMORY_TESTS.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/material_memory_GPU_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/material_memory_tests.rs.extra') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/material_memory_gpu_tests.rs.bak') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/material_memory_tests/helper.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/material_memory_gpu_tests/helper.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/material_memory.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/material_memory/usage.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/material_memory_tests_extra.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/../renderer/material_memory_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/./material_memory_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates\client\src\renderer\material_memory_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('/crates/client/src/renderer/material_memory_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu-016.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/GPU016/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/GPU-016.md.bak') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu0160/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu016-extra/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu016') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu016/../GPU-015.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu016/./receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs\agents\agent-3\gpu016\receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('/docs/agents/agent-3/gpu016/receipt.json') $false

# New retired/future IDs use otherwise allowed paths; task rejection stays meaningful.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-014' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-014' @('crates/assets/src/bundle/character/face_resources.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-015' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-015' @('crates/client/src/renderer/material_memory_tests.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/material_memory_gpu_tests.rs') $false

# A currently allowed destination cannot conceal a frozen source in --no-renames diff.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('docs/agents/agent-2/content014/witness.json','docs/agents/agent-2/content015/witness.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/assets/src/bundle/character/appearance.rs','crates/assets/src/bundle/character/face_resources/source.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/character_material_tests.rs','crates/client/src/renderer/material_memory_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/client/src/renderer/character_material_gpu_tests.rs','crates/client/src/renderer/material_memory_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('docs/agents/agent-3/gpu015/hardware-receipt.json','docs/agents/agent-3/gpu016/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-015' @('crates/client/src/renderer/material_memory_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/assets/src/bundle/character/face_resources.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-016' @('crates/engine/src/animation_curve.rs') $false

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
Expect-PolicyList 'content' 'active_tasks' @('CONTENT-015')
Expect-PolicyList 'content' 'allowed_prefixes' @('crates/assets/src/bundle/character.rs','crates/assets/src/bundle/character/face_resources.rs','crates/assets/src/bundle/character/face_resources/','docs/agents/agent-2/STATUS.md','docs/agents/agent-2/CONTENT-015.md','docs/agents/agent-2/content015/')
Expect-PolicyList 'content' 'denied_paths' @('crates/assets/src/cache.rs','crates/assets/src/main.rs','crates/assets/src/audio_inventory.rs','crates/assets/src/bundle/audio_audit.rs','crates/assets/src/surface_import/effective.rs','docs/agents/agent-2/CONTENT-014.md') -Subset
Expect-PolicyList 'content' 'denied_prefixes' @('crates/assets/src/cache/','crates/assets/src/audio_inventory/','crates/assets/src/bundle/audio_audit/','docs/agents/agent-2/content014/') -Subset
Expect-PolicyList 'renderer' 'active_tasks' @('GPU-016')
Expect-PolicyList 'renderer' 'allowed_prefixes' @('crates/client/src/renderer.rs','crates/client/src/renderer/materials.rs','crates/client/src/renderer/textures.rs','crates/client/src/renderer/lighting.rs','crates/client/src/renderer/material_memory_tests.rs','crates/client/src/renderer/material_memory_gpu_tests.rs','docs/agents/agent-3/STATUS.md','docs/agents/agent-3/GPU-016.md','docs/agents/agent-3/gpu016/')
Expect-PolicyList 'renderer' 'denied_paths' @('crates/client/src/renderer/skin_probe.wgsl','crates/client/src/renderer/skin_probe_gpu/codec.rs','crates/client/src/renderer/skin_probe_gpu/oracle.rs','crates/client/src/renderer/skin_probe_gpu/fixtures.rs','crates/client/src/renderer/brdf_probe_contract.rs','crates/client/src/renderer/brdf_reference.rs','crates/client/src/renderer/brdf_shared.wgsl','crates/client/src/renderer/brdf_probe.wgsl','crates/client/src/renderer/brdf_raster.wgsl','docs/agents/agent-3/GPU-012.md','crates/client/src/renderer/skin_draw.wgsl','crates/client/src/renderer/skin_draw_gpu.rs','crates/client/src/renderer/skin_probe_gpu.rs','docs/agents/agent-3/GPU-013.md','crates/client/build.rs','crates/client/src/renderer/character.rs','crates/client/src/renderer/backend/character.rs','crates/client/src/renderer/character.wgsl','crates/client/src/renderer/character_tests.rs','crates/client/src/renderer/character_gpu_tests.rs','docs/agents/agent-3/GPU-014.md','crates/client/src/renderer/character_material_tests.rs','crates/client/src/renderer/character_material_gpu_tests.rs','docs/agents/agent-3/GPU-015.md') -Subset
Expect-PolicyList 'renderer' 'denied_prefixes' @('docs/agents/agent-3/gpu012/','crates/client/src/renderer/skin_draw_gpu/','docs/agents/agent-3/gpu013/','crates/client/src/renderer/character/','docs/agents/agent-3/gpu014/','docs/agents/agent-3/gpu015/') -Subset
Write-Output "Ownership policy tests PASS: $checks cases"
