# MATERIAL_ALLOCATION_BYTES_V1 — material allocation observability

Root publication после INT014 source dc38f6123553b1c4abb26d3972d2f8f7f25cac6524c3b8d3535f41e49317bb84. Exact assignment/policy SHA передаётся ведущим в существующий чат после проверки CI. SDK/Steam readonly; все mutable outputs через свой tools/dev.ps1 на D.

### Domain и typed API

Additive G016-B observability после G015. Retain allocation_size **успешных** explicit VkDeviceMemory allocations material geometry/every image/optional light и retained texture staging. Источник — те же VkMemoryRequirements.size, что переданы allocate_memory. Это successful requested allocation bytes, не logical payload/physical residency/VRAM heap budget/driver overhead/total GPU footprint. Rendering/admission/budgets/features/shaders/ABI прежние.

Normal-compiled:

- AllocationUsage { allocations:u32, bytes:u64 } — маленький Copy value, checked pair validation/addition.
- MaterialAllocationSummary { geometry, texture_images, light_uniform, retained_staging, resident_material, tracked_material }, все AllocationUsage; readonly values/getters, no Vec/String/JSON/handles.
- Renderer::material_allocation_summary(&self) -> Result<Option<MaterialAllocationSummary>>. None означает нет MaterialScene. No Vulkan call/allocation/lock/wait/mutation/upload. Narrow unused allowance допустим лишь на новом opt-in entrypoint.

resident_material = geometry+texture_images+light_uniform; tracked_material = resident_material+retained_staging. Checked u32/u64, overflow⇒Err (no wrapping/saturation). Все MaterialGpu.resources учитываются независимо от layers/encoding/sampler; geometry/light once. tracked_material.allocations совпадает с current MaterialGpu::live_memory_allocation_count().

Renderer main/depth/readback/legacy texture/character **исключены**. Поля total_gpu_memory/world+character total с пропусками запрещены. Existing CharacterStats allocation_bytes остаётся отдельно. Logical MaterialStats/TextureStats/LightStats (включая LIGHT_BYTES288) не переименовываются/не заменяются. No source/cache DTO/schema change.

### Exact owner fields и lifecycle

- MaterialGpu, materials.rs659: NEW memory_allocation_bytes:u64 для geometry memory. Init0; assign req.size immediately after allocation success782–794 before bind/map.
- Textures, textures.rs279: NEW image_allocation_bytes:u64 и staging_allocation_bytes:u64. Init0; assign respective req.size after successful allocations567–576/585–594 before bind/map. Один image allocation включает все layers/mips.
- LightGpu, lighting.rs45: NEW memory_allocation_bytes:u64; init0, assign requirements.size after107–118 before bind119.

Handle/bytes invariant:

1. Before allocation или memory-type/allocate failure: null/0; requirements query не создаёт live bytes.
2. Success: nonnull/requested size, даже если следующий bind/map/descriptor шаг fails. **Никакой fallible операции между присвоением successful handle и size.** Partial owner уже отвечает за cleanup.
3. После фактического free_memory: null/0. Size не обнулять до free. Texture constructor освобождает staging до successful return690–692 ⇒staging0. Existing Drop partial paths reset pairs после free; destruction/wait ordering прежний.
4. Getter rejects null/nonzero и nonnull/zero как AccountingInvariant. Нельзя скрывать stale bytes правилом «null⇒0». No cumulative/high-water counter под видом live bytes.

Pure helper в materials.rs может принимать numeric (is_live,bytes), без fake ash Device; light/textures return narrow checked category records. Не вводить general GPU allocator.

Failed material constructor не возвращает successful summary; partial allocated bytes owned до existing Drop. Failed **character** replacement material owner не меняет; CandidateReport сюда не прибавляется. После fail→retry/draw/finish/remove/recreate полный material summary побитово прежний. Main/depth/readback при resize могут меняться, но исключены.

G015 count guards и character steady4buffers/32MiB,peak8/64MiB сохранены. Bytes — наблюдаемость, не новый budget/fallback. No extra waits/submits/uploads/allocations, no device selection/template/math/pipeline changes. Existing owner Drop игнорирует device_wait_idle errors: G016 не перерабатывает это и не делает new device-loss/unknown-idle safety claims.
