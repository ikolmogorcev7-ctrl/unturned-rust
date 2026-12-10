# Agent 3 handoff

Task: GPU-001
Owner: Agent3
Status: assigned; implementation has not started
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
This handoff prepares a workspace; it does not start an external AI agent.
