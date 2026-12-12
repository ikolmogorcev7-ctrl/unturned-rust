# CONTENT-015 — исходные Texture2D identities для face0

**Завершено и принято — 13 декабря 2026.** PR31 closed/merged в INT015,
merge `da9a67679a931dc5623c367826140444f42c79309e6c97f4335b90d0c05d0106`;
worker+ready CI4/4SUCCESS. [Receipt](../reports/2026-12-13-integration-15.json).
Exact merged-source CI pending. Ниже исторический текст, НЕ активное поручение;
CONTENT-015/PR31 не переиспользовать. Следующий C016 стартует только по новому handoff ведущего.

Root publication после INT014 source dc38f6123553b1c4abb26d3972d2f8f7f25cac6524c3b8d3535f41e49317bb84. Exact assignment/policy SHA передаётся ведущим в существующий чат после проверки CI. SDK/Steam readonly; все mutable outputs через свой tools/dev.ps1 на D.

Task: CONTENT-015. Owner Agent2; existing codex/agent-2-content checkout. Назначение опубликовано; начинать после сообщения ведущего с exact base SHA и зелёного CI. Base: supplied exact post-INT014 assignment/policy SHA; clean ff-only без fetch/lazy-fetch/reset/rebase/force. Новый draft PR в codex/native-foundation, строка Task: CONTENT-015; PR29 не переиспользовать.

Сделать FACE0_RESOURCE_IDENTITIES_V1 callable reader/report, meaningful synthetic public-reader tests и один opt-in original metadata harness. C011 raw keys/C013 authored appearance/C014 recipe не повторять; no HumanClothes runtime resolver/cache/CLI.

Whitelist:

- crates/assets/src/bundle/character.rs: **только** additive pub mod face_resources; old bodies/exports unchanged.
- NEW crates/assets/src/bundle/character/face_resources.rs
- NEW crates/assets/src/bundle/character/face_resources/** (source/public-reader adapter, report/tests/handwritten fixtures).
- docs/agents/agent-2/STATUS.md; NEW docs/agents/agent-2/CONTENT-015.md; NEW docs/agents/agent-2/content015/**.

Закрыты bundle.rs/lib.rs/old character modules и C008–C014 notes; cache/main/registry/audio/surfaces/source_io/frozen_source/rig_source/engine/client/Cargo/lock/CI/common docs. Helpers вызываются, не меняются. Никаких private original decoder/registry patches/newdeps. Невозможность bounded adapter без shared change ⇒exact prerequisite ведущему, не unrelated export/stub.

Acceptance:

- **Handwritten serialized class142 bytes** проходят через SAME public reader, не только готовые AssetBundleMetadata structs: null/negative/local/external found/missing, wrongclass, preload overflow/range, same/different-target duplicate, folded alias, missing и fixed order. До reference index/resolution отдельный synthetic case отвергает serialized filenames `a/shared.assets`/`b/SHARED.ASSETS`, в том числе когда external PPtr иначе нашёл бы positive class28/pathID в первом файле. Перестановка entries не может менять отказ или выбирать первый target.
- SDK prefix/slash, malformed/duplicate config keys, layout/version, source-change/hash mismatch, link/escape/create-new/partial-write. Exact cap/+1 cases и pre-read/pre-retain counters. Oversized last class142 prevents **first** class142 read after all-object admission; metadata needed to learn sizes не выдаётся за zero-I/O.
- Public transient negatives объявляют oversized preload/container/dependencies/string в raw bytes; проверить refusal до corresponding retain/decode. Все remaining aggregate limits применены до next parser. Report writer не делает скрытую полную duplicate serde buffer.
- Opt-in original: только config+core, exact2 chains либо measured blocker; before/after hashes; independent repeat byte-equal report, own D receipts with exact command/head/limits/actual counts. No texture/mesh/animation decode, Unity/GPU или replay C008–C014.
- tools/dev.ps1 -Agent2; meaningful unit tests + usual fmt/Clippy/workspace/release/ownership/CI. Synthetic CI; original отдельно opt-in. PASS/NOT RUN честно; SDK/Steam readonly; accepted exact PR head.
