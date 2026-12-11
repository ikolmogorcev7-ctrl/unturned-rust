# Ready replacement for tools/tests/check-ownership.Tests.ps1 after INT012.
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

# Existing 62-case baseline, with active IDs and task-specific allowed paths rotated.
# Keep path rejection cases on active IDs so a retired task cannot mask a bad allow-list.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/bundle/character/appearance.rs','docs/agents/agent-2/STATUS.md') $true
Expect-Scope 'codex/agent-2-content/next' 'Task: CONTENT-013' @('crates/assets/tests/original_character_appearance.rs') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-014' @('crates/assets/tests/original_character_appearance.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/character.rs','docs/agents/agent-3/STATUS.md') $true
Expect-Scope 'codex/native-foundation' '' @('Cargo.lock','AGENTS.md') $true
Expect-Scope 'codex/agent-1-core' '' @('crates/engine/examples/scaling.rs') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/cache.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/CACHE.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/cache/materials.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/CACHE/materials.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/main.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: CONTENT-013' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' '' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/unknown' 'Task: CONTENT-013' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/../../client/src/main.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer.rs.extra') $false
# A move from another owner's file is represented by delete+add, not just its
# allowed destination. The source must still reject the complete change set.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/client/src/main.rs','crates/assets/src/moved.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('.github/workflows/ci.yml') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('docs/TASKS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/build.rs','crates/client/src/renderer/materials/unlit.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/build.rs.extra') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-005' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-003' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-003' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-004' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-004' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/audio_inventory/decode.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/audio_inventory.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/main.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/bundle/audio_audit/effects.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/bundle/audio_audit.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-005' @('crates/assets/src/bundle/surfaces.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-006' @('crates/client/src/renderer/materials.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-006' @('crates/assets/src/bundle/surfaces.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-007' @('crates/client/src/renderer/materials.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/surface_import/effective.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-007' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-008' @('docs/agents/agent-3/STATUS.md') $false
# Completed task IDs must reject even when every changed path belongs to the role.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-008' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-009' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/build.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/character.wgsl','crates/client/src/renderer/character/tests.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/brdf_probe_contract.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/brdf_reference.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-009' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-010' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/bundle/character/raw_mesh.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/bundle/character/import.rs','crates/assets/tests/original_character_appearance.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/probe_support.rs','crates/client/src/renderer/skin_probe_gpu/vulkan.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-015' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-010' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-011' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/bundle/character/root_bone/source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/bundle/character/animation.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/bundle/character/appearance/capture.rs') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/tests/original_character_bindings.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/brdf_shared.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/brdf_raster_gpu/fixtures.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/character/codec.rs','crates/client/src/renderer/character/oracle.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/engine/src/rig/skin.rs') $false

# Retired IDs reject even for otherwise permitted own notes.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-012' @('docs/agents/agent-3/STATUS.md') $false

# Narrow helper/parent access is path authorization only. The lead must review
# new appearance orchestration and production renderer opt-in hunks separately.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/bundle/character/preflight.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/bundle/character.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/skin_probe_gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/skin_probe_gpu/vulkan.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/probe_support/vulkan.rs') $false
Expect-Scope 'codex/agent-3-renderer/next' 'Task: GPU-014' @('crates/client/src/renderer/character.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('docs/agents/agent-3/gpu014/fixtures.json') $true

# CONTENT011's accepted module/opt-in and unrelated source/native layers are closed.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/bundle/character/curves.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/bundle/character/curves/keys.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/tests/original_character_curves.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/bundle/character/skin.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/rig_source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/lib.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/bundle/character/appearance_extra.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/bundle/character/appearance.rs.bak') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/bundle/character/preflight.rs.extra') $false

# Accepted GPU012 compute math/ABI/oracle/fixtures remain immutable, including
# case variants of explicit denies. Old Vulkan/calibration paths are closed.
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/skin_probe.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/SKIN_PROBE.WGSL') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/skin_probe_gpu/codec.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/skin_probe_gpu/CODEC.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/skin_probe_gpu/oracle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/skin_probe_gpu/ORACLE.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/skin_probe_gpu/fixtures.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/skin_probe_gpu/FIXTURES.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/skin_probe_gpu/wire.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/skin_probe_gpu/tests.rs') $false

# The otherwise permitted own-notes prefix must not reopen accepted GPU012
# snapshots/receipts/checkpoints, even through alternate casing or a new file.
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('docs/agents/agent-3/gpu012/fixtures.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('docs/agents/agent-3/GPU012/FIXTURES.JSON') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('docs/agents/agent-3/gpu012/new-note.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('docs/agents/agent-3/GPU-012.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('docs/agents/agent-3/gpu-012.MD') $false

# Old BRDF paths are closed; only the assigned character production slice is open.
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/brdf_probe_gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/brdf_probe_gpu/vulkan.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/brdf_raster_gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/brdf_raster_gpu/vulkan.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/brdf_probe.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/brdf_raster.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/brdf_reference/tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/character.rs.extra') $false

# Both workers still reject manifests, lockfile, CI and common contracts.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('Cargo.toml') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('Cargo.lock') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/Cargo.toml') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('Cargo.toml') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('Cargo.lock') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/Cargo.toml') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('.github/workflows/ci.yml') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('docs/contracts/GPU_SKIN_POSITIONS_V1.md') $false

# --no-renames represents both sides. A permitted new destination must not hide
# deletion of accepted old code or a frozen snapshot outside the new scope.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/bundle/character/curves/keys.rs','crates/assets/src/bundle/character/appearance/keys.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/skin_probe_gpu/codec.rs','crates/client/src/renderer/character/codec.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('docs/agents/agent-3/gpu012/fixtures.json','docs/agents/agent-3/gpu014/fixtures.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/bundle/character/appearance.rs','.github/workflows/ci.yml') $false

# INT012 completed IDs reject even their current role's STATUS path.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('docs/agents/agent-3/STATUS.md') $false
# New exact notes paths do not reopen historical accepted evidence.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('docs/agents/agent-2/CONTENT-013.md','docs/agents/agent-2/content013/receipt.json') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('docs/agents/agent-2/content-012-receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('docs/agents/agent-2/CONTENT-012.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/src/bundle/character/geometry.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('docs/agents/agent-3/GPU-014.md','docs/agents/agent-3/gpu014/receipt.json') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('docs/agents/agent-3/GPU-013.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('docs/agents/agent-3/gpu013/fixtures.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/skin_draw.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/skin_draw_gpu/codec.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/character_tests.rs','crates/client/src/renderer/character_gpu_tests.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/main.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('docs/agents/agent-2/content-012-receipt.json','docs/agents/agent-2/content013/moved.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/skin_draw_gpu/codec.rs','crates/client/src/renderer/character/codec.rs') $false
Write-Output "Ownership policy tests PASS: $checks cases"
