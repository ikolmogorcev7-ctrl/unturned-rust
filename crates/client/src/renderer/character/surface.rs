//! Immutable inputs for one CPU-skinned mesh. The position stream is independent.
//! These handles outlive the swapchain pipeline and every frame using that pipeline.
use super::super::super::{
    CharacterSurfaceInput, TextureEncoding, Textures, check_allocation_allowance,
    checked_live_allocation_count,
};
use super::table::Table;
use super::{Buffer, BufferBudget, CharacterPlan, DeviceContext, Result};
use ash::vk;
use native_assets::cache::materials::resources::{Filter, MipFilter, Sampler, Wrap};

pub(super) struct Surface {
    pub(super) table: Option<Table>,
    pub(super) uv: Buffer,
    pub(super) texture: Textures,
    pub(super) image_bytes: u64,
}

fn validate(plan: &CharacterPlan, input: &CharacterSurfaceInput<'_>) -> Result<()> {
    let [_] = plan.meshes() else {
        return Err("A character surface requires exactly one selected mesh".into());
    };
    if plan.content_generation() != &input.generation {
        return Err("Character surface generation mismatch".into());
    }
    if input.table_bytes != 0 {
        if !plan.has_selections()
            || plan.surface_layers() != 4
            || (input.width, input.height) != (640, 256)
        {
            return Err("Invalid equipped character layout".into());
        }
        super::table::validate(input.uv0_native_bytes, input.table_bytes, plan.uv_count())?;
    } else {
        let expected = plan
            .uv_count()
            .checked_mul(size_of::<[f32; 2]>())
            .ok_or("Character UV byte size overflow")?;
        if input.uv0_native_bytes.len() != expected
            || input
                .uv0_native_bytes
                .as_chunks::<4>()
                .0
                .iter()
                .any(|b| !f32::from_ne_bytes(*b).is_finite())
        {
            return Err("Character surface needs one finite native UV pair per vertex".into());
        }
    }
    let bytes = (input.width as usize)
        .checked_mul(input.height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or("Character image size overflow")?;
    let total = bytes
        .checked_mul(plan.surface_layers())
        .ok_or("Character surface layer size overflow")?;
    if !(1..=native_assets::cache::MAX_TEXTURE_BYTES).contains(&total)
        || (plan.surface_layers() > 1 && total > CharacterPlan::MAX_VARIANT_BYTES)
        || total != input.pixels.len()
        || input
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .any(|(i, rgba)| {
                let cutout = plan.surface_layers() == 4
                    && (input.width == 384 || input.table_bytes != 0)
                    && input.height == 256
                    && (128..384).contains(&(i % input.width as usize));
                if input.table_bytes != 0 && i % 640 >= 384 {
                    return false;
                }
                rgba[3] != 255 && !(cutout && rgba[3] == 0)
            })
    {
        return Err("Expected bounded opaque RGBA8 character pixels".into());
    }
    Ok(())
}

impl Surface {
    pub(super) fn new(
        ctx: &DeviceContext,
        plan: &CharacterPlan,
        input: CharacterSurfaceInput<'_>,
        budget: &mut BufferBudget<'_>,
    ) -> Result<Self> {
        validate(plan, &input)?;
        // Upload uses a GPU image and one temporary staging allocation. It
        // releases staging before creating the UV, position and index buffers.
        let live = checked_live_allocation_count(&[
            budget.old.other_live_allocations,
            budget.old.old_character_allocations,
        ])?;
        check_allocation_allowance(live, 4, budget.max_count)?;
        // Borrow the precomposed array in place. All layers share a single
        // image, upload, texture view and descriptor set.
        let count = plan.surface_layers();
        let stride = input.pixels.len() / count;
        let mut layers: [&[u8]; CharacterPlan::MAX_SURFACE_LAYERS] =
            [&[]; CharacterPlan::MAX_SURFACE_LAYERS];
        for (dst, src) in layers.iter_mut().zip(input.pixels.chunks_exact(stride)) {
            *dst = src;
        }
        let texture = Textures::from_rgba8_sampled(
            ctx,
            input.width,
            input.height,
            &layers[..count],
            TextureEncoding::SrgbColor,
            &Sampler {
                min: Filter::Nearest,
                mag: Filter::Nearest,
                mip: MipFilter::None,
                wrap_u: Wrap::ClampToEdge,
                wrap_v: Wrap::ClampToEdge,
                anisotropy: 1,
                mip_bias: 0.,
            },
        )?;
        let usage = texture.allocation_usage()?;
        if texture.stats.layers as usize != count
            || usage.image.allocations != 1
            || usage.retained_staging.allocations != 0
        {
            return Err("Unexpected character texture allocation state".into());
        }
        // Keep image accounting outside the geometry-only byte/count budgets.
        // Every new buffer still checks the total device allocation count.
        budget.old.other_live_allocations = checked_live_allocation_count(&[
            budget.old.other_live_allocations,
            usage.image.allocations,
        ])?;
        let mut usage_flags = vk::BufferUsageFlags::VERTEX_BUFFER;
        if input.table_bytes != 0 {
            usage_flags |= vk::BufferUsageFlags::STORAGE_BUFFER;
        }
        let uv = Buffer::new(ctx, input.uv0_native_bytes.len(), usage_flags, budget)?;
        uv.initialize(Some(input.uv0_native_bytes))?;
        let table = (input.table_bytes != 0)
            .then(|| Table::new(ctx, &uv, input.table_bytes))
            .transpose()?;
        Ok(Self {
            table,
            uv,
            texture,
            image_bytes: usage.image.bytes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::CharacterMeshInput;
    use super::*;

    #[test]
    fn layers_require_explicit_plan_exact_bytes_and_valid_draw_selection() {
        use super::super::CharacterHandle;
        use native_engine::rig::Affine;
        use std::sync::Arc;

        let triangle = CharacterMeshInput {
            vertex_count: 3,
            indices: &[0, 1, 2],
            tint: [1.; 4],
        };
        let mut plan = CharacterPlan::new([1; 32], &[triangle]).unwrap();
        let mut input = CharacterSurfaceInput {
            table_bytes: 0,
            generation: [1; 32],
            uv0_native_bytes: &[0; 24],
            width: 3,
            height: 2,
            pixels: &[255; 48],
        };
        assert!(validate(&plan, &input).is_err());
        assert!(plan.set_surface_layers(0).is_err());
        assert!(plan.set_surface_layers(33).is_err());
        plan.set_surface_layers(2).unwrap();
        validate(&plan, &input).unwrap();
        let mut bad = [255; 48];
        bad[47] = 0;
        input.pixels = &bad;
        assert!(validate(&plan, &input).is_err());
        input.pixels = &[255; 24];
        assert!(validate(&plan, &input).is_err());

        let handle = CharacterHandle::installed(Arc::new(plan));
        let positions: [&[[f32; 3]]; 1] = [&[[0.; 3]; 3]];
        let worlds = [Affine::IDENTITY];
        let frame = || handle.frame(1, &positions, &worlds).unwrap();
        assert_eq!(frame().surface_layer(), 0);
        assert_eq!(frame().with_surface_layer(1).unwrap().surface_layer(), 1);
        assert!(frame().with_surface_layer(2).is_err());
        assert!(frame().with_surface_layer(usize::MAX).is_err());
    }

    #[test]
    fn validates_one_matching_mesh_and_exact_native_payloads() {
        let triangle = || CharacterMeshInput {
            vertex_count: 3,
            indices: &[0, 1, 2],
            tint: [1.; 4],
        };
        let plan = CharacterPlan::new([1; 32], &[triangle()]).unwrap();
        let uv = [-0.5_f32, 0., 1., 0., 0., 1.5].map(f32::to_ne_bytes);
        let mut input = CharacterSurfaceInput {
            table_bytes: 0,
            generation: [1; 32],
            uv0_native_bytes: uv.as_flattened(),
            width: 3,
            height: 2,
            pixels: &[255; 24],
        };
        // Clamp-to-edge permits finite coordinates outside the unit interval.
        validate(&plan, &input).unwrap();
        let other = CharacterPlan::new([2; 32], &[triangle()]).unwrap();
        assert!(validate(&other, &input).is_err());
        let pair = CharacterPlan::new([1; 32], &[triangle(), triangle()]).unwrap();
        assert!(validate(&pair, &input).is_err());

        input.uv0_native_bytes = &uv.as_flattened()[..23];
        assert!(validate(&plan, &input).is_err());
        let mut invalid = uv;
        invalid[5] = f32::NAN.to_ne_bytes();
        input.uv0_native_bytes = invalid.as_flattened();
        assert!(validate(&plan, &input).is_err());
        input.uv0_native_bytes = uv.as_flattened();
        input.pixels = &[255; 23];
        assert!(validate(&plan, &input).is_err());
        input.pixels = &[0; 24];
        assert!(validate(&plan, &input).is_err());
        input.width = u32::MAX;
        input.height = u32::MAX;
        assert!(validate(&plan, &input).is_err());
    }
}
