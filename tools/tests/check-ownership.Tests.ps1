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
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('crates/assets/src/bundle/character/curves.rs','docs/agents/agent-2/STATUS.md') $true
Expect-Scope 'codex/agent-2-content/next' 'Task: CONTENT-011' @('crates/assets/tests/original_character_curves.rs') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('crates/assets/tests/original_character_curves.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-012' @('crates/client/src/renderer/skin_probe_gpu.rs','docs/agents/agent-3/STATUS.md') $true
Expect-Scope 'codex/native-foundation' '' @('Cargo.lock','AGENTS.md') $true
Expect-Scope 'codex/agent-1-core' '' @('crates/engine/examples/scaling.rs') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('crates/assets/src/cache.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('crates/assets/src/CACHE.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('crates/assets/src/cache/materials.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('crates/assets/src/CACHE/materials.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-012' @('crates/client/src/main.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-012' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: CONTENT-011' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' '' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/unknown' 'Task: CONTENT-011' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('crates/assets/src/../../client/src/main.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-012' @('crates/client/src/renderer.rs.extra') $false
# A move from another owner's file is represented by delete+add, not just its
# allowed destination. The source must still reject the complete change set.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('crates/client/src/main.rs','crates/assets/src/moved.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('.github/workflows/ci.yml') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('docs/TASKS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-012' @('crates/client/build.rs','crates/client/src/renderer/materials/unlit.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-012' @('crates/client/build.rs.extra') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-005' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-003' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-003' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-004' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-004' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('crates/assets/src/audio_inventory/decode.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('crates/assets/src/audio_inventory.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('crates/assets/src/main.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('crates/assets/src/bundle/audio_audit/effects.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('crates/assets/src/bundle/audio_audit.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-005' @('crates/assets/src/bundle/surfaces.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-006' @('crates/client/src/renderer/materials.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-006' @('crates/assets/src/bundle/surfaces.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-007' @('crates/client/src/renderer/materials.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('crates/assets/src/surface_import/effective.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-007' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-008' @('docs/agents/agent-3/STATUS.md') $false
# Completed task IDs must reject even when every changed path belongs to the role.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-008' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-009' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-012' @('crates/client/build.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-012' @('crates/client/src/renderer/skin_probe.wgsl','crates/client/src/renderer/skin_probe_gpu/tests.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-012' @('crates/client/src/renderer/brdf_probe_contract.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-012' @('crates/client/src/renderer/brdf_reference.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-009' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-010' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('crates/assets/src/bundle/character/raw_mesh.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('crates/assets/src/bundle/character/import.rs','crates/assets/tests/original_character_curves.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-012' @('crates/client/src/renderer/probe_support.rs','crates/client/src/renderer/brdf_raster_gpu/vulkan.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-010' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-011' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('crates/assets/src/bundle/character/root_bone/source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('crates/assets/src/bundle/character/animation.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('crates/assets/src/bundle/character/curves/capture.rs') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('crates/assets/tests/original_character_bindings.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-012' @('crates/client/src/renderer/brdf_shared.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-012' @('crates/client/src/renderer/brdf_raster_gpu/fixtures.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-012' @('crates/client/src/renderer/skin_probe_gpu/wire.rs','crates/client/src/renderer/skin_probe_gpu/oracle.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-012' @('crates/engine/src/rig/skin.rs') $false
Write-Output "Ownership policy tests PASS: $checks cases"
