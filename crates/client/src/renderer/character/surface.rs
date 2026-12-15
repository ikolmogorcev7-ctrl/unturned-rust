//! Immutable inputs for one CPU-skinned mesh. The position stream is independent.
//! These handles outlive the swapchain pipeline and every frame using that pipeline.
use super::super::super::{
    CharacterSurfaceInput, TextureEncoding, Textures, check_allocation_allowance,
    checked_live_allocation_count,
};
use super::{Buffer, BufferBudget, CharacterPlan, DeviceContext, Result};
use ash::vk;
use native_assets::cache::materials::resources::{Filter, MipFilter, Sampler, Wrap};

pub(super) struct Surface {
    pub(super) uv: Buffer,
    pub(super) texture: Textures,
    pub(super) image_bytes: u64,
}

fn validate(plan: &CharacterPlan, input: &CharacterSurfaceInput<'_>) -> Result<()> {
    let [mesh] = plan.meshes() else {
        return Err("A character surface requires exactly one selected mesh".into());
    };
    if plan.content_generation() != &input.generation {
        return Err("Character surface generation mismatch".into());
    }
    let expected = mesh
        .vertex_count()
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
    let bytes = (input.width as usize)
        .checked_mul(input.height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or("Character image size overflow")?;
    if !(1..=native_assets::cache::MAX_TEXTURE_BYTES).contains(&bytes)
        || bytes != input.pixels.len()
        || input
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|rgba| rgba[3] != 255)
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
        let texture = Textures::from_rgba8_sampled(
            ctx,
            input.width,
            input.height,
            &[input.pixels],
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
        if usage.image.allocations != 1 || usage.retained_staging.allocations != 0 {
            return Err("Unexpected character texture allocation state".into());
        }
        // Keep image accounting outside the geometry-only byte/count budgets.
        // Every new buffer still checks the total device allocation count.
        budget.old.other_live_allocations = checked_live_allocation_count(&[
            budget.old.other_live_allocations,
            usage.image.allocations,
        ])?;
        let uv = Buffer::new(
            ctx,
            input.uv0_native_bytes.len(),
            vk::BufferUsageFlags::VERTEX_BUFFER,
            budget,
        )?;
        uv.initialize(Some(input.uv0_native_bytes))?;
        Ok(Self {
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
    fn validates_one_matching_mesh_and_exact_native_payloads() {
        let triangle = || CharacterMeshInput {
            vertex_count: 3,
            indices: &[0, 1, 2],
            tint: [1.; 4],
        };
        let plan = CharacterPlan::new([1; 32], &[triangle()]).unwrap();
        let uv = [-0.5_f32, 0., 1., 0., 0., 1.5].map(f32::to_ne_bytes);
        let mut input = CharacterSurfaceInput {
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
