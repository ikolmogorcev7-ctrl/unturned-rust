# Ready replacement for tools/tests/check-ownership.Tests.ps1 after INT011.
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
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/bundle/character/geometry.rs','docs/agents/agent-2/STATUS.md') $true
Expect-Scope 'codex/agent-2-content/next' 'Task: CONTENT-012' @('crates/assets/tests/original_character_geometry.rs') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('crates/assets/tests/original_character_geometry.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/skin_draw_gpu.rs','docs/agents/agent-3/STATUS.md') $true
Expect-Scope 'codex/native-foundation' '' @('Cargo.lock','AGENTS.md') $true
Expect-Scope 'codex/agent-1-core' '' @('crates/engine/examples/scaling.rs') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/cache.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/CACHE.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/cache/materials.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/CACHE/materials.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/main.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: CONTENT-012' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' '' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/unknown' 'Task: CONTENT-012' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/../../client/src/main.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer.rs.extra') $false
# A move from another owner's file is represented by delete+add, not just its
# allowed destination. The source must still reject the complete change set.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/client/src/main.rs','crates/assets/src/moved.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('.github/workflows/ci.yml') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('docs/TASKS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/build.rs','crates/client/src/renderer/materials/unlit.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/build.rs.extra') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-005' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-003' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-003' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-004' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-004' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/audio_inventory/decode.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/audio_inventory.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/main.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/bundle/audio_audit/effects.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/bundle/audio_audit.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-005' @('crates/assets/src/bundle/surfaces.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-006' @('crates/client/src/renderer/materials.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-006' @('crates/assets/src/bundle/surfaces.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-007' @('crates/client/src/renderer/materials.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/surface_import/effective.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-007' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-008' @('docs/agents/agent-3/STATUS.md') $false
# Completed task IDs must reject even when every changed path belongs to the role.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-008' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-009' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/build.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/skin_draw.wgsl','crates/client/src/renderer/skin_draw_gpu/tests.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/brdf_probe_contract.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/brdf_reference.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-009' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-010' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/bundle/character/raw_mesh.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/bundle/character/import.rs','crates/assets/tests/original_character_geometry.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/probe_support.rs','crates/client/src/renderer/skin_probe_gpu/vulkan.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-010' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-011' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/bundle/character/root_bone/source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/bundle/character/animation.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/bundle/character/geometry/capture.rs') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/tests/original_character_bindings.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/brdf_shared.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/brdf_raster_gpu/fixtures.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/skin_draw_gpu/codec.rs','crates/client/src/renderer/skin_draw_gpu/oracle.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/engine/src/rig/skin.rs') $false

# INT012 additions: retired tasks reject even for otherwise permitted own notes.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-012' @('docs/agents/agent-3/STATUS.md') $false

# Narrow helper/parent access is path authorization only. The lead must review
# preflight's fn -> pub(super) change and thin reuse hunks separately.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/bundle/character/preflight.rs') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/bundle/character.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/skin_probe_gpu.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/skin_probe_gpu/vulkan.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/probe_support/vulkan.rs') $true
Expect-Scope 'codex/agent-3-renderer/next' 'Task: GPU-013' @('crates/client/src/renderer/skin_draw_gpu.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('docs/agents/agent-3/gpu013/fixtures.json') $true

# CONTENT011's accepted module/opt-in and unrelated source/native layers are closed.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/bundle/character/curves.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/bundle/character/curves/keys.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/tests/original_character_curves.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/bundle/character/skin.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/rig_source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/lib.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/bundle/character/geometry_extra.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/bundle/character/geometry.rs.bak') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/bundle/character/preflight.rs.extra') $false

# Accepted GPU012 compute math/ABI/oracle/fixtures remain immutable, including
# case variants of explicit denies. Only the exact old Vulkan file is allowed.
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/skin_probe.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/SKIN_PROBE.WGSL') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/skin_probe_gpu/codec.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/skin_probe_gpu/CODEC.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/skin_probe_gpu/oracle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/skin_probe_gpu/ORACLE.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/skin_probe_gpu/fixtures.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/skin_probe_gpu/FIXTURES.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/skin_probe_gpu/wire.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/skin_probe_gpu/tests.rs') $false

# The otherwise permitted own-notes prefix must not reopen accepted GPU012
# snapshots/receipts/checkpoints, even through alternate casing or a new file.
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('docs/agents/agent-3/gpu012/fixtures.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('docs/agents/agent-3/GPU012/FIXTURES.JSON') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('docs/agents/agent-3/gpu012/new-note.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('docs/agents/agent-3/GPU-012.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('docs/agents/agent-3/gpu-012.MD') $false

# Old BRDF paths are not a blanket Vulkan-extraction grant; production is closed.
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/brdf_probe_gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/brdf_probe_gpu/vulkan.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/brdf_raster_gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/brdf_raster_gpu/vulkan.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/brdf_probe.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/brdf_raster.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/brdf_reference/tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/skin_draw_gpu.rs.extra') $false

# Both workers still reject manifests, lockfile, CI and common contracts.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('Cargo.toml') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('Cargo.lock') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/Cargo.toml') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('Cargo.toml') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('Cargo.lock') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/Cargo.toml') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('.github/workflows/ci.yml') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('docs/contracts/GPU_SKIN_POSITIONS_V1.md') $false

# --no-renames represents both sides. A permitted new destination must not hide
# deletion of accepted old code or a frozen snapshot outside the new scope.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/bundle/character/curves/keys.rs','crates/assets/src/bundle/character/geometry/keys.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('crates/client/src/renderer/skin_probe_gpu/codec.rs','crates/client/src/renderer/skin_draw_gpu/codec.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('docs/agents/agent-3/gpu012/fixtures.json','docs/agents/agent-3/gpu013/fixtures.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/src/bundle/character/geometry.rs','.github/workflows/ci.yml') $false

Write-Output "Ownership policy tests PASS: $checks cases"
