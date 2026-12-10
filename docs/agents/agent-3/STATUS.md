# Agent 3 handoff

Task: GPU-001
Owner: Agent3
Status: implementation in progress; acceptance checks pending
Bootstrap: 77814ad9eff02bcfc8e548cc9dccd83d87e40e55abcfea9c9673ffd5c0d55d22
Branch: codex/agent-3-renderer
Checkout: D:\UnturnedRust\worktrees\agent-3-renderer\unturned-rust
PR base: codex/native-foundation

First result: Conservative frustum culling derived from existing render vertices/ranges. Preserve schema2, draw order, static revision and one-time uploads.

Read AGENTS.md, docs/TASKS.md, CONTRIBUTING.md and architecture/provenance.
Use this checkout's tools/dev.ps1 -Agent 3; never the legacy global build.ps1.
Mutable runtime: D:\UnturnedRust\agents\agent-3\{target,cargo-home,temp,cache,outputs}.
Steam, SDK and validated shared scene caches are read-only.

Record exact head, changes, commands/results, limits and next action here.
Global TASKS/PROGRESS/shared contracts are edited only by Agent1.
## GPU-001 implementation checkpoint - 10 December 2026

Starting head: 7e74be2603662c60a8f4fc2352376f2785086365564ac0587e5a5a8d3913031b.
Assigned checkout/branch and remote heads verified; EnvironmentProbe confirms
Agent3 target/cargo-home/temp/cache/outputs isolation. No other checkout edited.

Implemented render-vertex AABBs once on import, exact ordered range partition
guard with full-tail fallback, Vulkan six-plane CPU culling from the actual
GPU matrix, adjacent visible draw coalescing and conservative rounding margin.
Terrain, primitive order, cache schema2, collision data, revision and uploads
are preserved. No dependencies, main/report/CLI or shared contracts changed.

CPU coverage includes six planes/tangency, near/far, camera inside, rotation,
aspect, invalid matrices, far-plane f32 cancellation, range gaps/overlap/order/
terrain crossing/empty metadata and geometry retention. An independent review
identified the far-plane rounding case; its regression is included.

Latest completed client check: tools/dev.ps1 -Agent 3 -CargoArgs
@('test','-p','native-client','--locked'): 30 binary + 6 CLI tests PASS, plus
19 repeated unit tests from the integration harness. Vulkan tests were ignored
in that CPU run. Additional straddling-box/terrain-only assertions, full
workspace fmt/Clippy/tests/release and GPU acceptance are still pending.

New ignored GPU QA harness compares full/culling RGBA at front/rear180,
swapchain rebuild and portrait resize, and checks gap/overlap fallback,
validation0/static upload1/dynamic0. Test-only controls/counters avoid a new
product report contract. Optional GPU001_SCENE reads a local cache; optional
GPU001_PROFILE runs separate validation-free/capture-free1920x1080 ABBA
comparisons and pure CPU preparation batches. These env inputs belong only to
the test harness, not the client. No performance result is claimed yet.

Next: complete full checks; reserve GPU via tools/dev.ps1 -Gpu, compare pixels
on synthetic and read-only Tutorial cache, then measure in an uncontended
window and update this note/PR with exact heads, results and limits. Agent1
alone integrates accepted work and updates global TASKS/PROGRESS.
