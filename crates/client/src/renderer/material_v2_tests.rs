//! GPU-006 plan checks use the existing shared typed scene. No Vulkan/window
//! is needed: allocation budgets and unsupported contracts fail before upload.
use super::super::material_fixtures as fixtures;
use super::*;
use native_assets::cache::materials::{TextureBinding, UvTransform, scene::SceneInput};

fn input(width: u32, height: u32) -> SceneInput {
    let mut scene = fixtures::input();
    for material in &mut scene.materials {
        if let TemplateSelection::Confirmed { version, .. } = &mut material.template {
            *version = TEMPLATE_VERSION_V2.into();
        }
    }
    for texture in &mut scene.textures {
        texture.metadata.width = Some(i64::from(width));
        texture.metadata.height = Some(i64::from(height));
        texture.decoded = DecodedTexture::Rgba8 {
            width,
            height,
            rgba: [64, 128, 192, 96].repeat(width as usize * height as usize),
            evidence: fixtures::evidence(),
        };
    }
    scene
}

fn sampling(scene: &mut SceneInput, ordinal: usize) -> &mut SamplingDescription {
    match &mut scene.texture_uses[ordinal].interpretation {
        Resolution::Resolved { value, .. } => value,
        Resolution::Pending { .. } => panic!("synthetic sampling is explicitly resolved"),
    }
}

fn one_source(scene: &mut SceneInput) {
    scene.textures.truncate(1);
    scene.materials[1].bindings[0] = TextureBinding::new(
        0,
        "_BaseMap".into(),
        TextureRef::Resolved {
            key: fixtures::id(30),
        },
        UvTransform::new([1.; 2], [0.; 2]).unwrap(),
    )
    .unwrap();
    sampling(scene, 1).encoding = PixelEncoding::SrgbColor;
}

fn reject(scene: SceneInput, expected: &str) {
    let validated =
        MaterialScene::new(scene).expect("backend-negative input remains structurally valid");
    match prepare(&validated) {
        Ok(_) => panic!("unsupported scene accepted: {expected}"),
        Err(error) => assert!(error.to_string().contains(expected), "{error}"),
    }
}

#[test]
fn v2_rectangles_keep_authored_geometry_order_and_charge_exact_mip_extents() {
    // Independent integer references: each dimension halves separately, with
    // 1 retained once that dimension reaches 1. No square 4/3 approximation.
    for (width, height, per_image) in [(3, 2, 28), (1, 7, 44), (7, 1, 44), (3, 5, 72), (5, 3, 72)] {
        let mut raw = input(width, height);
        raw.primitives.reverse();
        let scene = MaterialScene::new(raw).unwrap();
        let canonical = scene.to_canonical_json().unwrap();
        let plan = prepare(&scene).unwrap();
        assert_eq!(plan.resources.len(), 2);
        assert!(
            plan.resources
                .iter()
                .all(|resource| resource.width == width && resource.height == height)
        );
        assert_eq!(plan.stats.texture_bytes, per_image * 2);
        assert_eq!(plan.stats.geometry_uploads, 0);
        assert_eq!(plan.stats.texture_uploads, 0);
        assert_eq!(plan.stats.vertex_bytes, 160);
        assert_eq!(plan.stats.index_bytes, 48);
        assert_eq!(plan.indices, [0, 1, 2, 0, 2, 3, 0, 1, 2, 0, 2, 3]);
        assert_eq!((plan.draws[0].resource, plan.draws[1].resource), (1, 0));
        assert_eq!(
            plan.vertices[0].position,
            scene.primitives()[0].input().vertices.positions[0]
        );
        assert_eq!(scene.to_canonical_json().unwrap(), canonical);
    }
}

#[test]
fn v2_accepts_all_typed_filter_wrap_and_mip_modes_without_inference() {
    for min in [Filter::Nearest, Filter::Linear] {
        for mag in [Filter::Nearest, Filter::Linear] {
            for mip in [MipFilter::None, MipFilter::Nearest, MipFilter::Linear] {
                for wrap_u in [Wrap::Repeat, Wrap::ClampToEdge, Wrap::MirroredRepeat] {
                    for wrap_v in [Wrap::Repeat, Wrap::ClampToEdge, Wrap::MirroredRepeat] {
                        let mut raw = input(3, 2);
                        let sampler = &mut sampling(&mut raw, 0).sampler;
                        *sampler = Sampler {
                            min,
                            mag,
                            mip,
                            wrap_u,
                            wrap_v,
                            anisotropy: 1,
                            mip_bias: -0.75,
                        };
                        let expected = sampler.clone();
                        let scene = MaterialScene::new(raw).unwrap();
                        let plan = prepare(&scene).unwrap();
                        assert_eq!(plan.resources[0].sampler, expected);
                    }
                }
            }
        }
    }
}

#[test]
fn sampler_identity_controls_dedup_and_every_sampling_copy_is_charged() {
    let mut identical = input(3, 2);
    one_source(&mut identical);
    let scene = MaterialScene::new(identical.clone()).unwrap();
    let plan = prepare(&scene).unwrap();
    assert_eq!(plan.resources.len(), 1);
    assert_eq!(plan.resources[0].layers.len(), 1);
    assert_eq!(plan.stats.texture_bytes, 28);
    for changed in 0..9 {
        let mut raw = identical.clone();
        let sampler = &mut sampling(&mut raw, 1).sampler;
        match changed {
            0 => sampler.min = Filter::Linear,
            1 => sampler.mag = Filter::Linear,
            2 => sampler.mip = MipFilter::Nearest,
            3 => sampler.mip = MipFilter::Linear,
            4 => sampler.wrap_u = Wrap::Repeat,
            5 => sampler.wrap_v = Wrap::MirroredRepeat,
            6 => sampler.mip_bias = 0.125,
            7 => sampler.mip_bias = -0.125,
            _ => {
                sampler.min = Filter::Linear;
                sampler.mag = Filter::Linear;
                sampler.anisotropy = 2;
            }
        }
        let scene = MaterialScene::new(raw).unwrap();
        let plan = prepare(&scene).unwrap();
        assert_eq!(plan.resources.len(), 2, "sampler field case {changed}");
        assert!(
            plan.resources
                .iter()
                .all(|resource| resource.layers.len() == 1)
        );
        assert_eq!(
            plan.stats.texture_bytes, 56,
            "sampling copies both own mips"
        );
        assert_eq!((plan.draws[0].resource, plan.draws[1].resource), (0, 1));
    }
    let mut signed_zero = identical;
    sampling(&mut signed_zero, 1).sampler.mip_bias = -0.0;
    let scene = MaterialScene::new(signed_zero).unwrap();
    let plan = prepare(&scene).unwrap();
    assert_eq!(
        plan.resources.len(),
        1,
        "equivalent signed zero bias does not create a second resource"
    );
}

#[test]
fn dimensions_and_encoding_separate_arrays_while_compatible_sources_share_layers() {
    let mut raw = input(3, 2);
    sampling(&mut raw, 1).encoding = PixelEncoding::SrgbColor;
    let scene = MaterialScene::new(raw.clone()).unwrap();
    let plan = prepare(&scene).unwrap();
    assert_eq!(plan.resources.len(), 1);
    assert_eq!(plan.resources[0].layers.len(), 2);
    assert_eq!(plan.stats.texture_bytes, 56);
    raw.textures[1].decoded = DecodedTexture::Rgba8 {
        width: 2,
        height: 3,
        rgba: vec![128; 24],
        evidence: fixtures::evidence(),
    };
    let scene = MaterialScene::new(raw.clone()).unwrap();
    let plan = prepare(&scene).unwrap();
    assert_eq!(
        plan.resources.len(),
        2,
        "same area is not the same dimensions"
    );
    assert_eq!((plan.resources[0].width, plan.resources[0].height), (3, 2));
    assert_eq!((plan.resources[1].width, plan.resources[1].height), (2, 3));
    assert_eq!(plan.stats.texture_bytes, 56);
    sampling(&mut raw, 1).encoding = PixelEncoding::LinearRgba8Data;
    let scene = MaterialScene::new(raw).unwrap();
    assert_eq!(prepare(&scene).unwrap().resources.len(), 2);
}

#[test]
fn version_one_keeps_square_fixed_sampler_rules_and_unknown_versions_fail() {
    let mut raw = input(3, 2);
    if let TemplateSelection::Confirmed { version, .. } = &mut raw.materials[0].template {
        *version = TEMPLATE_VERSION.into();
    }
    reject(raw, "decoded square RGBA8 required");
    let mut raw = input(2, 2);
    if let TemplateSelection::Confirmed { version, .. } = &mut raw.materials[0].template {
        *version = TEMPLATE_VERSION.into();
    }
    sampling(&mut raw, 0).sampler.min = Filter::Linear;
    reject(
        raw,
        "unsupported sampler; nearest/clamp/no mip/AF1/bias0 required",
    );
    let mut raw = input(3, 2);
    if let TemplateSelection::Confirmed { version, .. } = &mut raw.materials[0].template {
        *version = "3".into();
    }
    reject(raw, "unsupported/pending template id/version/workflow");
}

#[test]
fn mixed_versions_share_compatible_resources_without_widening_the_v1_contract() {
    let mut raw = input(2, 2);
    one_source(&mut raw);
    if let TemplateSelection::Confirmed { version, .. } = &mut raw.materials[0].template {
        *version = TEMPLATE_VERSION.into();
    }
    let scene = MaterialScene::new(raw.clone()).unwrap();
    let plan = prepare(&scene).unwrap();
    assert_eq!(plan.resources.len(), 1);
    assert_eq!(plan.stats.texture_bytes, 20);
    sampling(&mut raw, 1).sampler.min = Filter::Linear;
    let scene = MaterialScene::new(raw.clone()).unwrap();
    let plan = prepare(&scene).unwrap();
    assert_eq!(plan.resources.len(), 2);
    assert_eq!(plan.stats.texture_bytes, 40);
    sampling(&mut raw, 0).sampler.min = Filter::Linear;
    reject(
        raw,
        "unsupported sampler; nearest/clamp/no mip/AF1/bias0 required",
    );
}

#[test]
fn v2_rejects_anisotropy_nearest_ambiguity_and_bad_shared_sampler_values() {
    let mut raw = input(3, 2);
    sampling(&mut raw, 0).sampler.anisotropy = 2;
    reject(
        raw,
        "unsupported v2 anisotropy with non-linear min/mag filters",
    );
    for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut raw = input(3, 2);
        sampling(&mut raw, 0).sampler.mip_bias = invalid;
        assert!(MaterialScene::new(raw).is_err());
    }
    for invalid in [0, 17] {
        let mut raw = input(3, 2);
        sampling(&mut raw, 0).sampler.anisotropy = invalid;
        assert!(MaterialScene::new(raw).is_err());
    }
}

#[test]
fn hardware_capability_failures_are_explicit_and_never_clamp_requested_sampling() {
    let base = vk::FormatFeatureFlags::SAMPLED_IMAGE;
    let linear = base | vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR;
    let mut sampler = Sampler {
        min: Filter::Nearest,
        mag: Filter::Nearest,
        mip: MipFilter::None,
        wrap_u: Wrap::Repeat,
        wrap_v: Wrap::MirroredRepeat,
        anisotropy: 1,
        mip_bias: 0.,
    };
    assert!(sampling_caps(&sampler, base, 1., 2.).is_ok());
    assert!(sampling_caps(&sampler, vk::FormatFeatureFlags::empty(), 1., 2.).is_err());
    for case in 0..3 {
        let mut required = sampler.clone();
        match case {
            0 => required.min = Filter::Linear,
            1 => required.mag = Filter::Linear,
            _ => required.mip = MipFilter::Linear,
        }
        assert!(sampling_caps(&required, base, 16., 2.).is_err());
        assert!(sampling_caps(&required, linear, 16., 2.).is_ok());
    }
    for bias in [-2.25, 2.25] {
        sampler.mip_bias = bias;
        let error = sampling_caps(&sampler, linear, 16., 2.)
            .unwrap_err()
            .to_string();
        assert!(error.contains("mip bias exceeds device limit; no fallback"));
        assert_eq!(sampler.mip_bias, bias);
    }
    sampler.mip_bias = 0.;
    sampler.min = Filter::Linear;
    sampler.mag = Filter::Linear;
    sampler.anisotropy = 8;
    for limit in [1., 4.] {
        let error = sampling_caps(&sampler, linear, limit, 2.)
            .unwrap_err()
            .to_string();
        assert!(error.contains("anisotropy exceeds enabled device capability/limit; no fallback"));
        assert_eq!(sampler.anisotropy, 8);
    }
    assert!(sampling_caps(&sampler, linear, 8., 2.).is_ok());
    assert_eq!(sampler.anisotropy, 8);
}

fn sampling_variants(width: u32, height: u32, count: usize) -> SceneInput {
    let mut raw = input(width, height);
    raw.textures.truncate(1);
    let material = raw.materials[0].clone();
    let texture_use = raw.texture_uses[0].clone();
    raw.materials.clear();
    raw.texture_uses.clear();
    for index in 0..count {
        let mut instance = material.clone();
        instance.source_material = fixtures::id(1000 + index as i64);
        let mut usage = texture_use.clone();
        usage.material = instance.source_material.clone();
        if let Resolution::Resolved { value, .. } = &mut usage.interpretation {
            value.sampler.mip_bias = index as f32 / 64.;
        }
        raw.materials.push(instance);
        raw.texture_uses.push(usage);
    }
    for primitive in &mut raw.primitives {
        primitive.material = fixtures::id(1000);
    }
    raw
}

#[test]
fn rectangular_tail_bytes_exceed_square_bound_but_fit_the_exact_v2_budget() {
    // Only 512KiB is decoded; 64 explicit sampler copies own 32MiB base.
    // Exact 16x8192 mip chain =700412 bytes each (14 levels). Thus 44826368
    // bytes are required, beyond the old 44739243 square-only bound.
    let raw = sampling_variants(16, 8192, 64);
    let scene = MaterialScene::new(raw).unwrap();
    let plan = prepare(&scene).unwrap();
    assert_eq!(plan.resources.len(), 64);
    assert!(
        plan.resources
            .iter()
            .all(|resource| resource.layers.len() == 1)
    );
    assert_eq!(plan.stats.texture_bytes, 44_826_368);
    assert!(plan.stats.texture_bytes > MAX_TEXTURE_BYTES as u64);
    assert!(plan.stats.texture_bytes < MAX_TEXTURE_BYTES_V2 as u64);
}

#[test]
fn aggregate_resource_and_base_budgets_include_same_source_sampler_copies() {
    reject(
        sampling_variants(3, 2, 65),
        "texture resource budget exceeded",
    );
    reject(
        sampling_variants(2049, 2049, 2),
        "aggregate GPU base texture budget exceeded",
    );
}
