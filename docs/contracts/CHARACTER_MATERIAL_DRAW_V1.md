# CHARACTER_MATERIAL_DRAW_V1 — additive material-world / native-character composition

Root contract for GPU-015 after accepted INT013. Publication foundation: `полный SHA опубликованного assignment/policy commit из сообщения ведущего (потомок INT013 source761f8ecd)`, заполняется root при dispatch вместе с assignment/policy. Этот контракт добавляет отдельный material profile поверх существующих Renderer и CHARACTER_DRAW_V1. Он не меняет прежние методы/отказы или значение frozen G014 receipts.

## Existing facts и цель

Existing Renderer поддерживает immutable MaterialScene через `from_material_scene`/`draw_material` и native CPU-position/tint character через CharacterPlan/Handle/Frame и legacy V1 methods. Все выполняются на текущем Vulkan1.0 GRAPHICS+present context, one frame in flight, swapchain/pass/depth/capture machinery.

Actual draw_inner уже содержит material.record, затем character.record в одном pass, но V1 install/draw profile guards отвергают material renderer. G014 tests намеренно проверяют этот отказ и сохраняют `material_mix_rejected:true`. Нельзя удалить guards, переписать frozen test/receipt и назвать это сохранением V1.

Новый result — explicit material-world + native-character composition с existing shader pipelines, без нового scene/source/cache DTO, второго backend или GPU skinning. Material template остаётся существующим synthetic opaque-unlit-v1/v2 либо opaque-Lambert; это не оригинальный Standard/Clothes shader.

## Public/crate-visible boundary

Новые normal-compiled methods на existing Renderer:

```rust
install_material_character(Arc<CharacterPlan>) -> Result<CharacterHandle>
draw_material_with_character(eye, target, capture, &CharacterFrame<'_>) -> Result<DrawOutcome>
```

Точные существующие camera/capture parameter types берутся из Renderer. Никаких дополнительных ownership/serialization wrappers у caller не требуется. Existing CharacterPlan/Handle/borrowed Frame ABI и getters сохраняются полностью.

| Entry point | Legacy Renderer: material=None | Material Renderer: material=Some |
| --- | --- | --- |
| install_character | Existing V1 install | Existing V1 refusal before candidate/fence work |
| install_material_character | New explicit profile refusal | New transactional install |
| draw_with_character | Existing V1 optional legacy world + character | Existing V1 refusal before acquire/write |
| draw_material_with_character | New explicit profile refusal | Material world then character in shared pass |
| draw_material | Existing no-material refusal | Existing material-only draw, installed character omitted |

MaterialScene + legacy SceneGeometry remains Unsupported. New combined draw structurally accepts no legacy geometry argument. Нет автоматического upgrade старого method в material profile или implicit draw установленного character.

`finish_character`, `remove_character`, character stats/fault/snapshot support общие. После remove MaterialScene сохраняется. Source/client bridge сам выбирает правильные methods; прежний B2 legacy consumer продолжает V1 без изменения.

## Typed private routing и неизменный backend

Install wrappers передают private typed Legacy/Material profile в один implementation body. Profile mismatch проверяется **до** installation counter calculation, poison/fence waits, pending injected fault consumption и candidate construction. Новый профиль использует существующий CharacterGpu constructor/transaction, а не копию upload/ownership logic.

Draw wrappers передают explicit private Legacy/Material input variant, содержащий borrowed existing Frame. No-character draw передаёт None. Guard variant↔Renderer.material и запрещённая legacy geometry комбинация проверяются до full frame/camera validation и acquire. После admission один общий путь проверяет/загружает/рисует оба профиля; не копировать camera/MVP/skin math, record loop, barriers, capture, submit или completion logic. Untyped allow_mixing bool через старый публичный method не разрешён.

Публичный Plan/Frame не содержит material profile flag. В existing backend каждый successful `CharacterGpu::create` вызывает `CharacterHandle::installed(plan)` после полного успеха; создаётся fresh private Arc<ResourceIdentity>. ptr_eq plan+resource защищает Renderer/installation. Один и тот же Arc<Plan> на другом Renderer или при reinstall получает другой marker. Failed candidate сохраняет old owner/marker и success counters. Handle не держит device/Vulkan objects; remove/drop не продлевает GPU lifetime через caller handle.

`character.rs`, `character/plan.rs`, `character/gpu.rs`, `character/pipeline.rs`, shaders и accepted test/source math не нуждаются в изменениях для этого контракта и закрыты для GPU015.

## Spaces, camera, appearance и command order

Наследовать CHARACTER_DRAW_V1: positions уже NativeMeshLocal, ordered native indices/winding уже converted caller, explicit native renderer_world Affine и native eye/target. Renderer не отражает ось повторно, не угадывает rootBone/frame/bind pose, не нормализует weights и не аутентифицирует original source по hash/count/revision.

Один checked existing view-projection для material world и тела:65deg RH, near0.05/far300/upY и текущий extent. Full character frame, handle, camera, model/MVP validation до первого acquire/write; no fallback camera/transforms. Material geometry уже NativeWorld согласно existing MaterialScene; character model применяется ровно один раз existing MVP math.

Record order: существующий material pipeline/layout/resources/112-byte push и ordered material draws, затем existing character pipeline/layout/80-byte push/indexed draws. Всё в одном active pass/shared depth и одной submit/present последовательности. Character CullNone/unlit opaque tint/depth LEQUAL, SRGB target требования прежние. Material shader math/sampler/mips/blend/depth/cull, Lambert UBO и descriptor semantics прежние. Никаких новых WGSL/SPV/build outputs, normals/tangents/UV/texture inputs у character или original appearance fallback.

Material-only draw после combined draw должен заново полностью связывать свой pipeline/vertex/index/descriptor/push state и не рисовать тело. Следующий combined draw снова связывает обе существующие ветки. Installed character сам по себе не меняет no-character draw semantics.

## Transaction, synchronization и lifecycle

Новая install использует existing old+candidate transaction и previous frame fence. Full plan admission до retained candidate work; failed last allocation/map/pipeline не удаляет old resources и не меняет old handle/bytes/success counters. Host injected fault в rejected wrong-profile method не потребляется и candidate report не меняется.

Full CPU-invalid frame/foreign/stale/profile rejection до map/write/acquire оставляет prior uploaded bytes и success counters неизменными. Если `handle.frame` отклоняет input раньше Renderer, отчёт отличает эту границу. GPU/map/submit failure не объявлять atomic rollback; shared poison/unknown-completion shutdown guards прежние.

One-frame fence защищает host position writes, command/depth/readback reuse; existing HOST_WRITE→VERTEX/INDEX dependencies, coherent/noncoherent handling и completion counters сохраняются. Новая composition не добавляет queue submissions, waits, device_wait_idle, per-frame resource/result allocations или очередной window loop/context в production.

Material geometry/textures/light и character position/index buffers resident через resize. Обе pass-dependent pipelines/layouts уничтожаются перед старым pass и создаются для нового существующим lifecycle; failure не разрешает stale pipeline. Root Renderer child teardown/device ownership/DEVICE_LOST handling прежние. Не рефакторить unrelated old cleanup владельцев.

## Полное device allocation-count allowance

Existing CharacterGpu::AllocationContext уже принимает `other_live_allocations` и old character count/bytes. Source этого count теперь должен быть правильным для обоих профилей.

Считать checked sum **реальных live VkDeviceMemory handles**:

- Renderer main vertex memory, depth memory, readback memory, legacy Textures if present;
- MaterialGpu shared vertex/index memory;
- resident image memory **каждого** MaterialGpu Textures resource;
- optional LightGpu uniform memory;
- simultaneously live old/candidate character allocations в existing buffer-budget logic.

Narrow read-only owner getters разрешены в materials.rs/textures.rs/lighting.rs. На install boundary texture constructors завершены, staging freed; invariant проверить. Не считать views/samplers/descriptors/command objects за VkDeviceMemory; не считать VkSwapchain-owned driver images как explicit vkAllocateMemory данного кода. Один self.material.is_some() не является allocation count.

Перед **каждым** new character vkAllocateMemory существующий backend проверяет count с candidate increments. Перед depth/readback vkAllocateMemory при recreate renderer проверяет тот же live count + installed character и требуемый один новый allocation. При live==max следующий allocation отвергается до вызова. Checked arithmetic, near-cap CPU tests; не менять device API/features/queue selection или character caps. Getter не выполняет GPU waits/allocations и не открывает mutable Vulkan handles caller.

## Memory/work bounds

Character V1 без изменений:1..2 meshes, per-mesh3..50000V/3..150000I triangle u32; aggregate100000V/300000I; position payload<=1200000B/index<=1200000B;64-byte guards each side; logical<=2400512B; steady<=4 buffers/32MiB explicit memory allocations; old+candidate<=8 buffers/logical4801024B/64MiB; each driver memory requirement<=8MiB и device limits. Domain finite abs<=1e6 для position/model/VP, finite MVP, explicit tint RGB[0,1]/alpha1 — прежний.

Material current caps прежние:<=64 resources, geometry<=64MiB, decoded base texture<=32MiB; current exact mip/encoding/sampler resource-byte caps (v2<=64MiB) сохраняются. Полный MaterialGpu at most64 resident image allocations +1 shared geometry +1 optional light, фактическое число определяется live handles. Не поднимать budgets или dedup different samplers/encodings ради passing test.

Composition добавляет **ноль** новых GPU buffers/images/memory allocations сверх этих уже существующих owners; индексы/материал/textures/light загружаются один раз при existing installation/construction, position payload — существующим character draw. Steady/replacement caps относятся к character, не ко всему миру. Report actual allocation count, character queried allocation bytes и material logical payload отдельно. Если existing owner не хранит queried material memory size, честно написать unavailable; payload не называть actual driver allocation/RSS. Driver internals/allocator metadata исключены явно.

## Acceptance и immutable evidence

New CPU modules проверяют typed profile matrix, full checked count sum, exact/near-cap/overflow admission и fresh opaque identities. No unsafe fake Renderer/driver error proof. Existing accepted numerical tests/fixtures/oracles/gates/captures/receipts не редактировать.

Один new bounded ignored GPU child проверяет sequential existing opaque-unlit-v2 и Lambert scenes, two ordered native CPU-position meshes, explicit nonidentity transforms, material/character depth overlap, material-only interleave, A/B repeat, resize, stale/foreign/reinstalled/removed handles, invalid input retention, wrong-profile fault-not-consumed, failed candidate→retry, finish/remove/drop. До GPU зафиксировать tiny independent coverage/color criteria; existing shaders math и G014 captures unchanged. Не строить новый massive conditioning проект.

Actual legacy API на material renderer по-прежнему fails, в том числе после new-profile install; old G014 receipt остаётся `material_mix_rejected:true` для своего V1 вызова. New APIs на legacy renderer fail. Material-only после combined не содержит character, но material residency/uploads/light unchanged; remove не удаляет material resources.

Новые raw+snapshot+encoded evidence суммарно<=4MiB/backend, capture requests<=8/backend включая retries/оба templates. Charge sizes/counts до allocation. Tiny96×72/128×96 fixtures; projected safe interior/clear/occlusion controls и simple independent f64/SRGB ожидания. Suggested fixed gates RGB<=2u8, covered alpha255, declared clear exact. Не менять criterion после readback. Hardware/software separately, Khronos+sync through teardown zero errors/warnings; NOT RUN hardware memory/fault branches честно отмечены. No speedup/FPS/original parity claim.

## Test integration и ownership contract

New files `renderer/character_material_tests.rs` и `renderer/character_material_gpu_tests.rs` регистрируются в renderer.rs через cfg(test)/path. Existing `tests/imported_gpu.rs` уже импортирует renderer.rs; менять его не нужно. New ignored name `renderer::character_material_gpu_tests::material_character_profile_reuses_renderer` автоматически входит в existing Linux imported_gpu ignored suite. Child sentinel/receipt namespace отдельный GPU015; module_path/current_exe isolation с bounded timeout, без main/CLI/build/Cargo/CI edits.

Worker production scope: exact renderer.rs integration hunks и narrow material/texture/light allocation getters; two new tests и own GPU015 notes. Old character backend/shaders/tests/frozen notes, existing material tests/fixtures/shaders, imported_gpu/build/CI/main/source/cache/native adapter и общие contracts закрыты. Assignment содержит полный whitelist. Root публикует этот контракт/policy и принимает конкретный integration result.

Standard fmt/Clippy/workspace tests/release и affected hardware renderer regressions обязательны; existing software suite сохраняется. Проверки связывать с exact tested/final heads, record actual limits/requests/allocations/upload/submission/completion/capture/validation counts, PASS/NOT RUN и D evidence hashes. Source/current instance joins, original runtime appearance/frame/pose, native normal/tangent/evaluator/client publication остаются root work. GPU-005 остаётся open.
