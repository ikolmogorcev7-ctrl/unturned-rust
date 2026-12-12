# Ready replacement for tools/tests/check-ownership.Tests.ps1 after accepted INT015; NOT PUBLISHED/ASSIGNED by this file.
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

# All337 scope cases +8 list guards retained; BODY-only FUTURE-FIRST rotation to C016/G017.
# Keep path rejection cases on active IDs so a retired task cannot mask a bad allow-list.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/appearance.rs','docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content/next' 'Task: CONTENT-016' @('crates/assets/tests/original_character_appearance.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-017' @('crates/assets/tests/original_character_appearance.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/character.rs','docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/native-foundation' '' @('Cargo.lock','AGENTS.md') $true
Expect-Scope 'codex/agent-1-core' '' @('crates/engine/examples/scaling.rs') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/cache.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/CACHE.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/cache/materials.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/CACHE/materials.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/main.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: CONTENT-016' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' '' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/unknown' 'Task: CONTENT-016' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/../../client/src/main.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer.rs.extra') $false
# A move from another owner's file is represented by delete+add, not just its
# allowed destination. The source must still reject the complete change set.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/client/src/main.rs','crates/assets/src/moved.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('.github/workflows/ci.yml') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/TASKS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/build.rs','crates/client/src/renderer/materials/unlit.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/build.rs.extra') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-005' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-003' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-003' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-004' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-004' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/audio_inventory/decode.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/audio_inventory.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/main.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/audio_audit/effects.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/audio_audit.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-005' @('crates/assets/src/bundle/surfaces.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-006' @('crates/client/src/renderer/materials.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-006' @('crates/assets/src/bundle/surfaces.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-007' @('crates/client/src/renderer/materials.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/surface_import/effective.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-007' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-008' @('docs/agents/agent-3/STATUS.md') $false
# Completed task IDs must reject even when every changed path belongs to the role.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-008' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-009' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/build.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/character.wgsl','crates/client/src/renderer/character/tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/brdf_probe_contract.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/brdf_reference.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-009' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-010' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/raw_mesh.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/import.rs','crates/assets/tests/original_character_appearance.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/probe_support.rs','crates/client/src/renderer/skin_probe_gpu/vulkan.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-018' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-010' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-011' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/root_bone/source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/animation.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/appearance/capture.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/tests/original_character_bindings.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/brdf_shared.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/brdf_raster_gpu/fixtures.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/character/codec.rs','crates/client/src/renderer/character/oracle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/rig/skin.rs') $false

# Retired IDs reject even for otherwise permitted own notes.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-011' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-012' @('docs/agents/agent-3/STATUS.md') $false

# Narrow helper/parent access is path authorization only. The lead must review
# face_resources.rs/lib.rs thin exports separately; no old-body mutation is authorized.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/preflight.rs') $false
# Historical negative retained; retired-ID checks on current STATUS paths appear below.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-014' @('crates/assets/src/bundle/character.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/lib.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/skin_probe_gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/skin_probe_gpu/vulkan.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/probe_support/vulkan.rs') $false
Expect-Scope 'codex/agent-3-renderer/next' 'Task: GPU-017' @('crates/client/src/renderer/character.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu014/fixtures.json') $false

# CONTENT011's accepted module/opt-in and unrelated source/native layers are closed.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/curves.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/curves/keys.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/tests/original_character_curves.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/skin.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/rig_source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/lib.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/appearance_extra.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/appearance.rs.bak') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/preflight.rs.extra') $false

# Accepted GPU012 compute math/ABI/oracle/fixtures remain immutable, including
# case variants of explicit denies. Old Vulkan/calibration paths are closed.
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/skin_probe.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/SKIN_PROBE.WGSL') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/skin_probe_gpu/codec.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/skin_probe_gpu/CODEC.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/skin_probe_gpu/oracle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/skin_probe_gpu/ORACLE.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/skin_probe_gpu/fixtures.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/skin_probe_gpu/FIXTURES.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/skin_probe_gpu/wire.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/skin_probe_gpu/tests.rs') $false

# The current narrow own-notes scope must not reopen accepted GPU012
# snapshots/receipts/checkpoints, even through alternate casing or a new file.
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu012/fixtures.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/GPU012/FIXTURES.JSON') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu012/new-note.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/GPU-012.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu-012.MD') $false

# Accepted BRDF and G014 character paths remain closed under active G017.
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/brdf_probe_gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/brdf_probe_gpu/vulkan.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/brdf_raster_gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/brdf_raster_gpu/vulkan.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/brdf_probe.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/brdf_raster.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/brdf_reference/tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/character.rs.extra') $false

# Both workers still reject manifests, lockfile, CI and common contracts.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('Cargo.toml') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('Cargo.lock') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/Cargo.toml') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('Cargo.toml') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('Cargo.lock') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/Cargo.toml') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('.github/workflows/ci.yml') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/contracts/GPU_SKIN_POSITIONS_V1.md') $false

# --no-renames represents both sides. A permitted new destination must not hide
# deletion of accepted old code or a frozen snapshot outside the new scope.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/curves/keys.rs','crates/assets/src/bundle/character/appearance/keys.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/skin_probe_gpu/codec.rs','crates/client/src/renderer/character/codec.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu012/fixtures.json','docs/agents/agent-3/gpu014/fixtures.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/appearance.rs','.github/workflows/ci.yml') $false

# INT012 completed IDs reject even their current role's STATUS path.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-012' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-013' @('docs/agents/agent-3/STATUS.md') $false
# C013/G014 notes and production test files are now historical accepted evidence.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/CONTENT-013.md','docs/agents/agent-2/content013/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content-012-receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/CONTENT-012.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/geometry.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/GPU-014.md','docs/agents/agent-3/gpu014/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/GPU-013.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu013/fixtures.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/skin_draw.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/skin_draw_gpu/codec.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/character_tests.rs','crates/client/src/renderer/character_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/main.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content-012-receipt.json','docs/agents/agent-2/content013/moved.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/skin_draw_gpu/codec.rs','crates/client/src/renderer/character/codec.rs') $false

# INT013 completed IDs reject even their still-permitted role STATUS path.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-013' @('docs/agents/agent-2/CONTENT-014.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-014' @('crates/client/src/renderer/materials.rs') $false

# Rotated own-note positives; original negative paths remain unchanged and frozen.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/STATUS.md') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/CONTENT-016.md') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content016/receipt.json') $true
Expect-Scope 'codex/agent-2-content/next' 'Task: CONTENT-016' @('docs/agents/agent-2/content016/source/anchors.md') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/CONTENT-013.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content013/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/status.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content-014.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/CONTENT014/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/STATUS.md.extra') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/CONTENT-014.md.bak') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content0140/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content014-extra/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content014.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content014/../CONTENT-013.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content014/./receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs\agents\agent-2\content014\receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('/docs/agents/agent-2/content014/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/assignments/CONTENT-014.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/reports/2026-12-12-integration-13.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/appearance.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/tests/original_character_appearance.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/appearance/new_audit.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/import.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/engine/src/rig.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('tools/agent-scopes.json') $false

# G017 exact engine module exception: renderer role gets no broad engine or renderer grant.
# Path policy cannot enforce Rust hunk semantics: lib.rs only pub mod animation_curve;
# new real module and export land together; all former G016 paths stay frozen.
# Other engine/rig/main/Cargo/CI files remain outside this task.
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/lib.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/animation_curve.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/animation_curve/validation.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/animation_curve/sample.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/animation_curve/tests.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/animation_curve/analytical_tests.rs') $true
Expect-Scope 'codex/agent-3-renderer/next' 'Task: GPU-017' @('crates/engine/src/animation_curve.rs') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/STATUS.md') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/GPU-017.md') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu017/receipt.json') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu017/analysis/samples.json') $true
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/Renderer.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/MATERIALS.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/Textures.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/Lighting.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/CHARACTER_MATERIAL_TESTS.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/character_material_GPU_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/materials.rs.extra') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/textures.rs.bak') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/lighting.rs.extra') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/character_material_tests.rs.extra') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/character_material_gpu_tests.rs.bak') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/materials/unrelated.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/materials/unlit.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/textures/upload.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/lighting/resident.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/character_material_tests/helper.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/character_material_gpu_tests/helper.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/../renderer/materials.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/./textures.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates\client\src\renderer\materials.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('/crates/client/src/renderer/lighting.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/status.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu-015.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/GPU015/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/STATUS.md.extra') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/GPU-015.md.bak') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu0150/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu015-extra/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu015/../GPU-014.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu015/./receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs\agents\agent-3\gpu015\receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('/docs/agents/agent-3/gpu015/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/assignments/GPU-015.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/reports/2026-12-12-integration-13.json') $false

# Accepted G014 implementation/shader/tests and all earlier GPU proof stay frozen.
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/build.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/character.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/character/plan.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/character/pipeline.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/character/gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/CHARACTER/new.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/backend/character.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/backend/character.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/character.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/CHARACTER.WGSL') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/character_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/character_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/GPU-014.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu014/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/GPU014/FIXTURES.JSON') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu-014.MD') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/skin_draw_gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/brdf_raster_gpu/oracle.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/brdf_reference/math.rs') $false

# Shared runtime/cache/device ownership and workflow remain outside G017.
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/imported_gpu.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/imported_gpu/upload.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/scene.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/scene/character.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/backend.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/scene.wgsl') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/assets/src/cache.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/assets/src/cache/materials.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('cache/character.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/rig.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('tools/agent-scopes.json') $false

# Task/branch rejection uses otherwise permitted paths to avoid hiding its cause.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-017' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: content-016' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: GPU-017' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' '' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: gpu-017' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: CONTENT-016' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' '' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'Codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'Codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/STATUS.md') $false

# --no-renames: an allowed current destination cannot hide a frozen source.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/appearance.rs','docs/agents/agent-2/content014/source.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content013/receipt.json','docs/agents/agent-2/content014/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/character.rs','crates/client/src/renderer/character_material_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/skin_draw_gpu/codec.rs','crates/client/src/renderer/character_material_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu014/receipt.json','docs/agents/agent-3/gpu015/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/materials.rs','crates/client/src/renderer/materials/unrelated.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/STATUS.md','.github/workflows/ci.yml') $false

# The lead role remains unchanged and owns shared prerequisites.
Expect-Scope 'main' '' @('Cargo.toml','crates/assets/src/cache/materials.rs') $true
Expect-Scope 'codex/agent-1-core/next' '' @('tools/agent-scopes.json','.github/workflows/ci.yml') $true
# INT015: C016 owns only new texture0 module/subtree plus thin parent export;
# G017 owns only new animation_curve module/subtree plus thin lib export.
# Review must verify face_resources.rs only pub mod texture0; lib.rs only
# pub mod animation_curve;. No other parent body edits; no empty root stubs.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/texture0.rs') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources.rs') $true
Expect-Scope 'codex/agent-2-content/next' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/texture0/source.rs') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/texture0/tests/handwritten.rs','docs/agents/agent-2/content016/receipt.json') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character.rs.extra') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/Character.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources.rs.extra') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources.rs.bak') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources_extra.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources0.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources0/source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources-extra/source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/FACE_RESOURCES.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/FACE_RESOURCES/source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/../import.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/./source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates\assets\src\bundle\character\face_resources\source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('/crates/assets/src/bundle/character/face_resources/source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content-015.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/CONTENT015/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/CONTENT-015.md.bak') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content0150/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content015-extra/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content015.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content015') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content015/../CONTENT-014.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content015/./receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs\agents\agent-2\content015\receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('/docs/agents/agent-2/content015/receipt.json') $false

# Frozen C014/G015 evidence stays explicitly denied, including casing variants.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/CONTENT-014.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content-014.MD') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content014/witness.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/CONTENT014/VERIFY-SOURCE.CJS') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/character_material_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/CHARACTER_MATERIAL_TESTS.RS') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/character_material_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/CHARACTER_MATERIAL_GPU_TESTS.RS') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/GPU-015.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu-015.MD') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu015/hardware-receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/GPU015/CPU-REFERENCE.JSON') $false

# Historical G016 test-path lookalikes remain rejected after retirement.
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/MATERIAL_MEMORY_TESTS.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/material_memory_GPU_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/material_memory_tests.rs.extra') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/material_memory_gpu_tests.rs.bak') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/material_memory_tests/helper.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/material_memory_gpu_tests/helper.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/material_memory.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/material_memory/usage.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/material_memory_tests_extra.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/../renderer/material_memory_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/./material_memory_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates\client\src\renderer\material_memory_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('/crates/client/src/renderer/material_memory_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu-016.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/GPU016/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/GPU-016.md.bak') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu0160/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu016-extra/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu016') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu016/../GPU-015.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu016/./receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs\agents\agent-3\gpu016\receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('/docs/agents/agent-3/gpu016/receipt.json') $false

# Historical retired/future cases retained; current allowed-path task checks are appended below.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-014' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-014' @('crates/assets/src/bundle/character/face_resources.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-015' @('docs/agents/agent-3/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-015' @('crates/client/src/renderer/material_memory_tests.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-017' @('crates/assets/src/bundle/character.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-018' @('crates/client/src/renderer/material_memory_gpu_tests.rs') $false

# Historical rename paths stay frozen; current allowed-destination cases are appended below.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content014/witness.json','docs/agents/agent-2/content015/witness.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/appearance.rs','crates/assets/src/bundle/character/face_resources/source.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/character_material_tests.rs','crates/client/src/renderer/material_memory_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/character_material_gpu_tests.rs','crates/client/src/renderer/material_memory_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu015/hardware-receipt.json','docs/agents/agent-3/gpu016/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/client/src/renderer/material_memory_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/assets/src/bundle/character/face_resources.rs') $false
# INT015 conscious exception: actual new native module; formerly G016-forbidden, G017 now owns it.
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/animation_curve.rs') $true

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
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/CONTENT-015.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content015/receipt.json') $false
Expect-Scope 'codex/agent-2-content/next' 'Task: CONTENT-016' @('docs/agents/agent-2/content015/source/anchors.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/materials.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/textures.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/lighting.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/material_memory_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/material_memory_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer/next' 'Task: GPU-017' @('crates/client/src/renderer/materials.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/GPU-016.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu016/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu016/readback/diagnostics.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character.rs') $false
Expect-Scope 'codex/agent-2-content/next' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/tests/handwritten.rs','docs/agents/agent-2/content015/receipt.json') $false

# C015 and G016 exact former production/test/note owners are frozen; casing cannot reopen them.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('CRATES/ASSETS/SRC/BUNDLE/CHARACTER.RS') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('CRATES/ASSETS/SRC/BUNDLE/CHARACTER/FACE_RESOURCES/SOURCE.RS') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/config.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('CRATES/ASSETS/SRC/BUNDLE/CHARACTER/FACE_RESOURCES/CONFIG.RS') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/fixtures.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('CRATES/ASSETS/SRC/BUNDLE/CHARACTER/FACE_RESOURCES/FIXTURES.RS') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/tests.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('CRATES/ASSETS/SRC/BUNDLE/CHARACTER/FACE_RESOURCES/TESTS.RS') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/io_tests.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('CRATES/ASSETS/SRC/BUNDLE/CHARACTER/FACE_RESOURCES/IO_TESTS.RS') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/source_tests.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('CRATES/ASSETS/SRC/BUNDLE/CHARACTER/FACE_RESOURCES/SOURCE_TESTS.RS') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/CONTENT-015.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('DOCS/AGENTS/AGENT-2/CONTENT-015.MD') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content015/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('DOCS/AGENTS/AGENT-2/CONTENT015/RECEIPT.JSON') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('CRATES/CLIENT/SRC/RENDERER.RS') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/materials.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('CRATES/CLIENT/SRC/RENDERER/MATERIALS.RS') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/textures.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('CRATES/CLIENT/SRC/RENDERER/TEXTURES.RS') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/lighting.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('CRATES/CLIENT/SRC/RENDERER/LIGHTING.RS') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/material_memory_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('CRATES/CLIENT/SRC/RENDERER/MATERIAL_MEMORY_TESTS.RS') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/material_memory_gpu_tests.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('CRATES/CLIENT/SRC/RENDERER/MATERIAL_MEMORY_GPU_TESTS.RS') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/GPU-016.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('DOCS/AGENTS/AGENT-3/GPU-016.MD') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu016/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('DOCS/AGENTS/AGENT-3/GPU016/RECEIPT.JSON') $false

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
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-017' @('crates/assets/src/bundle/character/face_resources/texture0.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-018' @('crates/engine/src/lib.rs','crates/engine/src/animation_curve.rs') $false

# New parent/module roots, siblings, wrong case and paths that would escape a broad prefix.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/texture0.rs.extra') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/texture0.rs.bak') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/Texture0.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/TEXTURE0.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/texture00.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/texture0-extra.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/texture0.rs/helper.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/texture0') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/texture0-extra/helper.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/texture00/helper.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/TEXTURE0/helper.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/texture0/../source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/texture0/./source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/texture0/sub/../../source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/texture0/../texture0/source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/FACE_RESOURCES.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/FACE_RESOURCES/texture0.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources.rs/helper.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources.rs.bak') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates\assets\src\bundle\character\face_resources\texture0\source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('/crates/assets/src/bundle/character/face_resources/texture0.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('D:/crates/assets/src/bundle/character/face_resources/texture0.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/lib.rs.extra') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/lib.rs.bak') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/lib.rs/helper.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/Lib.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/LIB.RS') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/animation_curve.rs.extra') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/animation_curve.rs.bak') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/Animation_curve.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/ANIMATION_CURVE.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/animation_curves.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/animation_curve0.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/animation_curve.rs/helper.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/animation_curve') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/animation_curve0/sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/animation_curve-extra/sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/ANIMATION_CURVE/sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/animation_curve/../rig.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/animation_curve/./sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/animation_curve/sub/../../rig.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/animation_curve/../animation_curve/sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/rig.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/rig/skin.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/collision.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/player.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/terrain.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/lib.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/rig/animation_curve.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/examples/animation_curve.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/tests/animation_curve.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/Cargo.toml') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/main.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/assets/src/main.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('Cargo.toml') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('Cargo.lock') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('.github/workflows/ci.yml') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('tools/check-ownership.ps1') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates\engine\src\animation_curve\sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('/crates/engine/src/animation_curve.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('D:/crates/engine/src/animation_curve.rs') $false

# Current note lookalikes must be rejected for current task IDs, independently of retired paths.
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content-016.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/CONTENT-016.md.bak') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/CONTENT016/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content0160/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content016-extra/receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content016.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content016') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content016/../CONTENT-015.md') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content016/./receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu-017.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/GPU-017.md.bak') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/GPU017/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu0170/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu017-extra/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu017.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu017') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu017/../GPU-016.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu017/./receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs\agents\agent-2\content016\receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs\agents\agent-3\gpu017\receipt.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('/docs/agents/agent-2/content016/receipt.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('/docs/agents/agent-3/gpu017/receipt.json') $false

# Exact full-PR positives and --no-renames negatives: allowed destination never hides a frozen source.
Expect-Scope 'codex/agent-2-content/next' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources.rs','crates/assets/src/bundle/character/face_resources/texture0.rs','crates/assets/src/bundle/character/face_resources/texture0/source.rs','docs/agents/agent-2/STATUS.md','docs/agents/agent-2/CONTENT-016.md','docs/agents/agent-2/content016/receipt.json') $true
Expect-Scope 'codex/agent-3-renderer/next' 'Task: GPU-017' @('crates/engine/src/lib.rs','crates/engine/src/animation_curve.rs','crates/engine/src/animation_curve/sample.rs','docs/agents/agent-3/STATUS.md','docs/agents/agent-3/GPU-017.md','docs/agents/agent-3/gpu017/receipt.json') $true
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character.rs','crates/assets/src/bundle/character/face_resources/texture0/source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/source.rs','crates/assets/src/bundle/character/face_resources/texture0/source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/config.rs','crates/assets/src/bundle/character/face_resources/texture0/source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/tests.rs','crates/assets/src/bundle/character/face_resources/texture0/source.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('docs/agents/agent-2/content015/receipt.json','crates/assets/src/bundle/character/face_resources/texture0/source.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/materials.rs','crates/engine/src/animation_curve/sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/client/src/renderer/material_memory_tests.rs','crates/engine/src/animation_curve/sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/rig.rs','crates/engine/src/animation_curve/sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/rig/skin.rs','crates/engine/src/animation_curve/sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu016/receipt.json','crates/engine/src/animation_curve/sample.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('docs/agents/agent-3/gpu015/receipt.json','crates/engine/src/animation_curve/sample.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/texture0.rs','crates/engine/src/animation_curve.rs') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/animation_curve.rs','crates/assets/src/bundle/character/face_resources/texture0.rs') $false
Expect-Scope 'codex/agent-2-content' 'Task: CONTENT-016' @('crates/assets/src/bundle/character/face_resources/texture0.rs','tools/agent-scopes.json') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: GPU-017' @('crates/engine/src/lib.rs','tools/agent-scopes.json') $false
Expect-Scope 'codex/agent-2-content' 'Task: GPU-017' @('docs/agents/agent-2/STATUS.md') $false
Expect-Scope 'codex/agent-3-renderer' 'Task: CONTENT-016' @('docs/agents/agent-3/STATUS.md') $false

# Exact lists retain ALL previous explicit denies and only the documented new narrow grants.
Expect-PolicyList 'content' 'active_tasks' @('CONTENT-016')
Expect-PolicyList 'content' 'allowed_prefixes' @('crates/assets/src/bundle/character/face_resources.rs','crates/assets/src/bundle/character/face_resources/texture0.rs','crates/assets/src/bundle/character/face_resources/texture0/','docs/agents/agent-2/STATUS.md','docs/agents/agent-2/CONTENT-016.md','docs/agents/agent-2/content016/')
Expect-PolicyList 'content' 'denied_paths' @('crates/assets/src/cache.rs','crates/assets/src/main.rs','crates/assets/src/audio_inventory.rs','crates/assets/src/bundle/audio_audit.rs','crates/assets/src/surface_import/effective.rs','docs/agents/agent-2/CONTENT-014.md','crates/assets/src/bundle/character.rs','crates/assets/src/bundle/character/face_resources/source.rs','crates/assets/src/bundle/character/face_resources/config.rs','crates/assets/src/bundle/character/face_resources/fixtures.rs','crates/assets/src/bundle/character/face_resources/tests.rs','crates/assets/src/bundle/character/face_resources/io_tests.rs','crates/assets/src/bundle/character/face_resources/source_tests.rs','docs/agents/agent-2/CONTENT-015.md')
Expect-PolicyList 'content' 'denied_prefixes' @('crates/assets/src/cache/','crates/assets/src/audio_inventory/','crates/assets/src/bundle/audio_audit/','docs/agents/agent-2/content014/','docs/agents/agent-2/content015/')
Expect-PolicyList 'renderer' 'active_tasks' @('GPU-017')
Expect-PolicyList 'renderer' 'allowed_prefixes' @('crates/engine/src/lib.rs','crates/engine/src/animation_curve.rs','crates/engine/src/animation_curve/','docs/agents/agent-3/STATUS.md','docs/agents/agent-3/GPU-017.md','docs/agents/agent-3/gpu017/')
Expect-PolicyList 'renderer' 'denied_paths' @('crates/client/src/renderer/skin_probe.wgsl','crates/client/src/renderer/skin_probe_gpu/codec.rs','crates/client/src/renderer/skin_probe_gpu/oracle.rs','crates/client/src/renderer/skin_probe_gpu/fixtures.rs','crates/client/src/renderer/brdf_probe_contract.rs','crates/client/src/renderer/brdf_reference.rs','crates/client/src/renderer/brdf_shared.wgsl','crates/client/src/renderer/brdf_probe.wgsl','crates/client/src/renderer/brdf_raster.wgsl','docs/agents/agent-3/GPU-012.md','crates/client/src/renderer/skin_draw.wgsl','crates/client/src/renderer/skin_draw_gpu.rs','crates/client/src/renderer/skin_probe_gpu.rs','docs/agents/agent-3/GPU-013.md','crates/client/build.rs','crates/client/src/renderer/character.rs','crates/client/src/renderer/backend/character.rs','crates/client/src/renderer/character.wgsl','crates/client/src/renderer/character_tests.rs','crates/client/src/renderer/character_gpu_tests.rs','docs/agents/agent-3/GPU-014.md','crates/client/src/renderer/character_material_tests.rs','crates/client/src/renderer/character_material_gpu_tests.rs','docs/agents/agent-3/GPU-015.md','crates/client/src/renderer.rs','crates/client/src/renderer/materials.rs','crates/client/src/renderer/textures.rs','crates/client/src/renderer/lighting.rs','crates/client/src/renderer/material_memory_tests.rs','crates/client/src/renderer/material_memory_gpu_tests.rs','docs/agents/agent-3/GPU-016.md')
Expect-PolicyList 'renderer' 'denied_prefixes' @('docs/agents/agent-3/gpu012/','crates/client/src/renderer/skin_draw_gpu/','docs/agents/agent-3/gpu013/','crates/client/src/renderer/character/','docs/agents/agent-3/gpu014/','docs/agents/agent-3/gpu015/','docs/agents/agent-3/gpu016/')
Write-Output "Ownership policy tests PASS: $checks cases"
