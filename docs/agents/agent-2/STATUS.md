# Agent 2 — CONTENT-001

Task: CONTENT-001
Owner: Agent2
Status: implementation in progress; local/CI acceptance pending
Bootstrap: 77814ad9eff02bcfc8e548cc9dccd83d87e40e55abcfea9c9673ffd5c0d55d22
Branch: codex/agent-2-content
Checkout: D:\UnturnedRust\worktrees\agent-2-content\unturned-rust
PR base: codex/native-foundation
PR: https://github.com/ikolmogorcev7-ctrl/unturned-rust/pull/2 (draft; no merge)

## Implementation

Separate native-assets audit-tutorial CLI and metadata graph. Sources have
caller-declared version, SHA-256, canonical GUID or bundle/entry/pathID identity,
per-object streamed SHA-256 and supported/pending/unresolved status. Material
saved values/UV/texture slots, shader pass bindings, mesh channel descriptors,
renderer and texture metadata are retained without raw geometry/RGBA/programs.
Shader/material runtime parity remains pending DATA-001/GPU-002.

Read-only roots and references reject traversal/reparse paths. Scratch and
atomic create-new report stay outside source root. Selected sources are hashed
again before report publication. Bounded Rayon traversal merges sorted batches;
missing/cyclic/duplicate references and budgets have synthetic regression tests.

Changes only in crates/assets/src, crates/assets/tests, and these notes.
Native scene schema2, preview colors/colliders, renderer, physics, launcher,
Cargo manifests/lockfile, global instructions and progress are untouched.

## Validation checkpoint

EnvironmentProbe: Agent2 checkout/runtime and CARGO_HOME/TARGET/TEMP on its D paths.
Remote heads confirmed: bootstrap 77814ad; worker initial d16048a; clean start.
Initial native-assets cargo check PASS. First assets test run PASS: 43 library,
15 existing CLI tests; later refinements/CLI regression require the final rerun.
Real installed Tutorial audit and full workspace/fmt/Clippy/release/CI pending.

All original content and audit reports remain local, outside Git. Existing
validated scene hash is recorded in agent-2 outputs for before/after comparison.
Next: complete real six-type audit, source/cache preservation and exact checks,
then commit/push and update draft PR for Agent1 review; never merge it.
