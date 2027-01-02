//! GPU-007 readiness checks use the shared validated DTO, never a renderer copy
//! of the material contract. Vulkan and a display are not required here.
use super::super::material_fixtures as fixtures;
use super::*;
use native_assets::cache::materials::{
    TextureBinding, UvTransform,
    scene::SceneInput,
    vertices::{DirectionNormalization, UvChannel, VertexChannel},
};

const LAMBERT_ID: &str = "native.synthetic.opaque-lambert";

fn input() -> SceneInput {
    let mut raw = fixtures::input();
    for material in &mut raw.materials {
        if let TemplateSelection::Confirmed {
            template_id,
            version,
            workflow,
            ..
        } = &mut material.template
        {
            *template_id = LAMBERT_ID.into();
            *version = "1".into();
            *workflow = Workflow::SyntheticLambert;
        }
    }
    for primitive in &mut raw.primitives {
        primitive.vertices.normals = Some(vec![[0., 0., 1.]; 4]);
        if let VertexSpace::NativeWorld {
            direction_normalization,
            ..
        } = &mut primitive.vertices.space
        {
            *direction_normalization = DirectionNormalization::UnitLength;
        }
    }
    raw.lighting = LightingInput::LinearAmbientDirectional {
        ambient_linear_rgb: [0.125, 0.25, 0.5],
        directionals: vec![DirectionalLight {
            direction: [0.6, 0., 0.8],
            linear_rgb: [0.75, 1.5, 2.],
        }],
        evidence: fixtures::evidence(),
    };
    raw
}

fn lighting(raw: &mut SceneInput) -> (&mut [f32; 3], &mut Vec<DirectionalLight>) {
    let LightingInput::LinearAmbientDirectional {
        ambient_linear_rgb,
        directionals,
        ..
    } = &mut raw.lighting
    else {
        panic!("fixture starts with explicit linear lighting")
    };
    (ambient_linear_rgb, directionals)
}

fn backend_error(raw: SceneInput) -> String {
    let scene = MaterialScene::new(raw).expect("backend-negative input must be structurally valid");
    match prepare(&scene) {
        Ok(_) => panic!("unsupported Lambert inputs must not select a fallback"),
        Err(error) => {
            let diagnostic = error.to_string();
            assert!(!diagnostic.trim().is_empty());
            diagnostic
        }
    }
}

fn sampling(raw: &mut SceneInput, ordinal: usize) -> &mut SamplingDescription {
    match &mut raw.texture_uses[ordinal].interpretation {
        Resolution::Resolved { value, .. } => value,
        Resolution::Pending { .. } => panic!("fixture starts with resolved sampling"),
    }
}

#[test]
fn lambert_plan_keeps_native_positions_normals_uv_and_authored_index_order() {
    let mut raw = input();
    let normals = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.], [-1., 0., 0.]];
    for primitive in &mut raw.primitives {
        primitive.vertices.normals = Some(normals.to_vec());
        if let VertexSpace::NativeWorld {
            source_to_native, ..
        } = &mut primitive.vertices.space
        {
            // This metadata records an already applied transform. Applying it
            // again would move the positions and corrupt the authored normals.
            *source_to_native = [
                [2., 0.5, 0., 123.],
                [0., 3., 0.25, -456.],
                [0., 0., 4., 78.],
                [0., 0., 0., 1.],
            ];
        }
    }
    raw.primitives.reverse();
    raw.primitives[0].indices = vec![2, 3, 0, 0, 1, 2];
    let scene = MaterialScene::new(raw).unwrap();
    let unchanged = scene.to_canonical_json().unwrap();
    let plan = prepare(&scene).unwrap();
    assert!(plan.vertices.is_empty());
    assert_eq!(std::mem::size_of::<LitMaterialVertex>(), 32);
    assert_eq!(plan.lit_vertices.len(), 8);
    assert_eq!(plan.stats.vertex_bytes, 256);
    assert_eq!(plan.stats.index_bytes, 48);
    assert_eq!(plan.stats.draws, 2);
    assert_eq!(plan.stats.geometry_uploads, 0);
    assert_eq!(plan.stats.texture_uploads, 0);
    assert_eq!(plan.indices, [2, 3, 0, 0, 1, 2, 0, 1, 2, 0, 2, 3]);
    assert_eq!(
        (plan.draws[0].first_index, plan.draws[1].first_index),
        (0, 6)
    );
    assert_eq!(
        (plan.draws[0].vertex_offset, plan.draws[1].vertex_offset),
        (0, 4)
    );
    assert_eq!((plan.draws[0].resource, plan.draws[1].resource), (1, 0));
    for (packed, authored) in plan
        .lit_vertices
        .as_chunks::<4>()
        .0
        .iter()
        .zip(scene.primitives())
    {
        for (index, vertex) in packed.iter().enumerate() {
            assert_eq!(vertex.position, authored.input().vertices.positions[index]);
            assert_eq!(vertex.normal, normals[index]);
            assert_eq!(
                vertex.uv,
                authored.input().vertices.uv_channels[0].values[index * 2..index * 2 + 2]
            );
        }
    }
    assert_eq!(scene.to_canonical_json().unwrap(), unchanged);
}

#[test]
fn lambert_uniform_contains_explicit_values_count_and_zero_padding() {
    let scene = MaterialScene::new(input()).unwrap();
    let plan = prepare(&scene).unwrap();
    let data = plan.lighting.as_ref().unwrap();
    assert_eq!(std::mem::size_of_val(data), 288);
    assert_eq!(data.ambient, [0.125, 0.25, 0.5, 0.]);
    assert_eq!(data.counts, [1, 0, 0, 0]);
    assert_eq!(data.directionals[0].direction, [0.6, 0., 0.8, 0.]);
    assert_eq!(data.directionals[0].rgb, [0.75, 1.5, 2., 0.]);
    for unused in &data.directionals[1..] {
        assert_eq!(unused.direction, [0.; 4]);
        assert_eq!(unused.rgb, [0.; 4]);
    }
}

#[test]
fn ambient_only_and_zero_lighting_remain_explicit_lambert_inputs() {
    for ambient in [[0.; 3], [0.125, 0.25, 0.5]] {
        let mut raw = input();
        let (stored_ambient, directionals) = lighting(&mut raw);
        *stored_ambient = ambient;
        directionals.clear();
        let scene = MaterialScene::new(raw).unwrap();
        let plan = prepare(&scene).unwrap();
        let data = plan.lighting.as_ref().unwrap();
        assert_eq!(data.ambient, [ambient[0], ambient[1], ambient[2], 0.]);
        assert_eq!(data.counts, [0; 4]);
        assert_eq!(std::mem::size_of_val(data), 288);
        assert!(plan.vertices.is_empty());
        assert_eq!(plan.lit_vertices.len(), 8);
        assert!(
            data.directionals
                .iter()
                .all(|light| light.direction == [0.; 4] && light.rgb == [0.; 4])
        );
    }
}

#[test]
fn eight_lights_and_per_component_hdr_cap_are_not_a_cap_on_the_sum() {
    let directions = [
        [1., 0., 0.],
        [-1., 0., 0.],
        [0., 1., 0.],
        [0., -1., 0.],
        [0., 0., 1.],
        [0., 0., -1.],
        [0.6, 0., 0.8],
        [-0.6, 0., 0.8],
    ];
    let mut raw = input();
    let (ambient, lights) = lighting(&mut raw);
    *ambient = [16.; 3];
    *lights = directions
        .into_iter()
        .map(|direction| DirectionalLight {
            direction,
            linear_rgb: [16.; 3],
        })
        .collect();
    let scene = MaterialScene::new(raw).unwrap();
    let plan = prepare(&scene).unwrap();
    let data = plan.lighting.as_ref().unwrap();
    assert_eq!(data.ambient, [16., 16., 16., 0.]);
    assert_eq!(data.counts, [8, 0, 0, 0]);
    for (index, direction) in directions.iter().enumerate() {
        assert_eq!(
            data.directionals[index].direction,
            [direction[0], direction[1], direction[2], 0.]
        );
        assert_eq!(data.directionals[index].rgb, [16., 16., 16., 0.]);
    }
}

#[test]
fn backend_rejects_each_ambient_or_directional_component_above_sixteen() {
    for changed in 0..6 {
        let mut raw = input();
        let (ambient, lights) = lighting(&mut raw);
        if changed < 3 {
            ambient[changed] = 16.001;
        } else {
            lights[0].linear_rgb[changed - 3] = 16.001;
        }
        backend_error(raw);
    }
}

#[test]
fn lambert_requires_authored_normals_native_world_and_unit_length_assertion() {
    for changed in 0..3 {
        let mut raw = input();
        let vertices = &mut raw.primitives[0].vertices;
        match changed {
            0 => vertices.normals = None,
            1 => {
                let VertexSpace::NativeWorld {
                    direction_normalization,
                    ..
                } = &mut vertices.space
                else {
                    unreachable!()
                };
                *direction_normalization = DirectionNormalization::Preserved;
            }
            _ => vertices.space = VertexSpace::SourceLocal {},
        }
        backend_error(raw);
    }
}

#[test]
fn lambert_rejects_tangent_color_and_extra_uv_without_silent_truncation() {
    for changed in 0..5 {
        let mut raw = input();
        let vertices = &mut raw.primitives[0].vertices;
        match changed {
            0 => vertices.tangents = Some(vec![[1., 0., 0., 1.]; 4]),
            1 => {
                vertices.colors = Some(VertexChannel {
                    dimension: 4,
                    values: vec![1.; 16],
                })
            }
            2 => vertices.uv_channels.push(UvChannel {
                channel: 1,
                dimension: 2,
                values: vec![0.; 8],
            }),
            dimension => {
                let dimension = dimension as u8;
                vertices.uv_channels[0].dimension = dimension;
                vertices.uv_channels[0].values = vec![0.; usize::from(dimension) * 4];
            }
        }
        backend_error(raw);
    }
}

#[test]
fn shared_validation_rejects_bad_normal_or_light_shapes_before_backend_readiness() {
    for changed in 0..11 {
        let mut raw = input();
        match changed {
            0 => raw.primitives[0]
                .vertices
                .normals
                .as_mut()
                .unwrap()
                .truncate(3),
            1 => raw.primitives[0].vertices.normals.as_mut().unwrap()[0] = [0.; 3],
            2 => raw.primitives[0].vertices.normals.as_mut().unwrap()[0] = [0., 0., 2.],
            3 => raw.primitives[0].vertices.normals.as_mut().unwrap()[0][0] = f32::NAN,
            4 => raw.primitives[0].vertices.normals.as_mut().unwrap()[0][0] = f32::INFINITY,
            5 => lighting(&mut raw).1[0].direction = [0.; 3],
            6 => lighting(&mut raw).1[0].direction = [0., 0., 2.],
            7 => lighting(&mut raw).1[0].direction[0] = f32::NAN,
            8 => lighting(&mut raw).0[0] = f32::INFINITY,
            9 => lighting(&mut raw).1[0].linear_rgb[0] = -0.01,
            _ => {
                let light = lighting(&mut raw).1[0].clone();
                *lighting(&mut raw).1 = vec![light; 9];
            }
        }
        assert!(
            MaterialScene::new(raw).is_err(),
            "shared malformed case {changed}"
        );
    }
}

#[test]
fn lambert_template_identity_workflow_version_shader_and_state_are_explicit() {
    for changed in 0..8 {
        let mut raw = input();
        let material = &mut raw.materials[0];
        match changed {
            0 => {
                material.template = TemplateSelection::Pending {
                    reason: "not confirmed".into(),
                }
            }
            1 => {
                let TemplateSelection::Confirmed { template_id, .. } = &mut material.template
                else {
                    unreachable!()
                };
                *template_id = "native.synthetic.guessed-lambert".into();
            }
            2 => {
                let TemplateSelection::Confirmed { version, .. } = &mut material.template else {
                    unreachable!()
                };
                *version = "2".into();
            }
            3 => {
                let TemplateSelection::Confirmed { workflow, .. } = &mut material.template else {
                    unreachable!()
                };
                *workflow = Workflow::StandardMetallic;
            }
            4 => {
                material.shader = ShaderRef::Pending {
                    requested: Some(fixtures::id(100)),
                    reason: "not resolved".into(),
                };
                material.template = TemplateSelection::Pending {
                    reason: "not confirmed".into(),
                };
            }
            5 => material.passes[0].effective.depth_write = fixtures::resolved(false),
            6 => {
                material.passes[0].effective.alpha_clip =
                    fixtures::resolved(AlphaClip::Threshold { value: 0.5 })
            }
            _ => material.render_queue = 3000,
        }
        backend_error(raw);
    }
}

#[test]
fn mixed_unlit_and_lambert_scenes_are_reported_explicitly_in_both_registry_orders() {
    for unlit_material in 0..2 {
        let mut raw = input();
        let TemplateSelection::Confirmed {
            template_id,
            workflow,
            ..
        } = &mut raw.materials[unlit_material].template
        else {
            unreachable!()
        };
        *template_id = "native.synthetic.opaque-unlit-base-color".into();
        *workflow = Workflow::SyntheticOpaqueUnlit;
        let error = backend_error(raw);
        assert!(error.to_lowercase().contains("mixed"), "{error}");
    }
}

#[test]
fn lambert_never_substitutes_unlit_or_pending_lighting() {
    for light in [
        LightingInput::SyntheticUnlit {
            evidence: fixtures::evidence(),
        },
        LightingInput::Pending {
            reason: "authoring input unavailable".into(),
        },
    ] {
        let mut raw = input();
        raw.lighting = light;
        backend_error(raw);
    }
}

#[test]
fn lambert_version_one_inherits_rectangular_and_typed_sampler_contract_from_gpu006() {
    let mut raw = input();
    for texture in &mut raw.textures {
        texture.decoded = DecodedTexture::Rgba8 {
            width: 3,
            height: 5,
            rgba: [128, 64, 32, 96].repeat(15),
            evidence: fixtures::evidence(),
        };
    }
    for ordinal in 0..2 {
        sampling(&mut raw, ordinal).sampler = Sampler {
            min: Filter::Linear,
            mag: Filter::Linear,
            mip: MipFilter::Linear,
            wrap_u: Wrap::MirroredRepeat,
            wrap_v: Wrap::Repeat,
            anisotropy: 2,
            mip_bias: -0.75,
        };
    }
    let scene = MaterialScene::new(raw).unwrap();
    let plan = prepare(&scene).unwrap();
    assert_eq!(plan.stats.texture_bytes, 144);
    assert_eq!(plan.stats.vertex_bytes, 256);
    assert_eq!(plan.resources.len(), 2);
    for resource in &plan.resources {
        assert_eq!((resource.width, resource.height), (3, 5));
        assert_eq!(resource.sampler.min, Filter::Linear);
        assert_eq!(resource.sampler.mag, Filter::Linear);
        assert_eq!(resource.sampler.mip, MipFilter::Linear);
        assert_eq!(resource.sampler.wrap_u, Wrap::MirroredRepeat);
        assert_eq!(resource.sampler.wrap_v, Wrap::Repeat);
        assert_eq!(resource.sampler.anisotropy, 2);
        assert_eq!(resource.sampler.mip_bias, -0.75);
    }
}

fn sampler_copies(count: usize, width: u32, height: u32) -> SceneInput {
    let mut raw = input();
    let material = raw.materials[0].clone();
    let texture_use = raw.texture_uses[0].clone();
    raw.materials.clear();
    raw.texture_uses.clear();
    raw.textures.truncate(1);
    raw.textures[0].decoded = DecodedTexture::Rgba8 {
        width,
        height,
        rgba: vec![0; width as usize * height as usize * 4],
        evidence: fixtures::evidence(),
    };
    for ordinal in 0..count {
        let mut material = material.clone();
        material.source_material = fixtures::id(2000 + ordinal as i64);
        material.bindings[0] = TextureBinding::new(
            0,
            "_BaseMap".into(),
            TextureRef::Resolved {
                key: fixtures::id(30),
            },
            UvTransform::new([1.; 2], [0.; 2]).unwrap(),
        )
        .unwrap();
        let mut usage = texture_use.clone();
        usage.material = material.source_material.clone();
        if let Resolution::Resolved { value, .. } = &mut usage.interpretation {
            value.sampler.mip_bias = ordinal as f32 / 128.;
        }
        raw.materials.push(material);
        raw.texture_uses.push(usage);
    }
    for primitive in &mut raw.primitives {
        primitive.material = fixtures::id(2000);
    }
    raw
}

#[test]
fn lambert_sampling_copies_keep_exact_rectangular_budget_and_resource_limits() {
    let scene = MaterialScene::new(sampler_copies(64, 16, 8192)).unwrap();
    let plan = prepare(&scene).unwrap();
    assert_eq!(plan.resources.len(), 64);
    assert_eq!(plan.stats.texture_bytes, 44_826_368);
    assert!(plan.stats.texture_bytes > MAX_TEXTURE_BYTES as u64);
    assert!(plan.stats.texture_bytes <= MAX_TEXTURE_BYTES_V2 as u64);
    backend_error(sampler_copies(65, 1, 1));
    backend_error(sampler_copies(2, 2049, 2049));
}

#[test]
fn lit_vertex_stride_is_charged_at_shared_vertex_and_index_limits() {
    use native_assets::cache::materials::scene::{MAX_TOTAL_INDICES, MAX_TOTAL_VERTICES};
    let mut raw = input();
    raw.primitives.truncate(1);
    let primitive = &mut raw.primitives[0];
    primitive.vertices.positions = vec![[0.; 3]; MAX_TOTAL_VERTICES];
    primitive.vertices.normals = Some(vec![[0., 0., 1.]; MAX_TOTAL_VERTICES]);
    primitive.vertices.uv_channels[0].values = vec![0.; MAX_TOTAL_VERTICES * 2];
    primitive.indices = [0, 1, (MAX_TOTAL_VERTICES - 1) as u32].repeat(MAX_TOTAL_INDICES / 3);
    let scene = MaterialScene::new(raw).unwrap();
    let plan = prepare(&scene).unwrap();
    assert_eq!(plan.lit_vertices.len(), MAX_TOTAL_VERTICES);
    assert_eq!(plan.stats.vertex_bytes, MAX_TOTAL_VERTICES as u64 * 32);
    assert_eq!(plan.stats.index_bytes, MAX_TOTAL_INDICES as u64 * 4);
    assert_eq!(plan.stats.vertex_bytes + plan.stats.index_bytes, 9_680_000);

    let mut oversized = input();
    oversized.primitives[0].vertices.normals = Some(vec![[0., 0., 1.]; MAX_TOTAL_VERTICES + 1]);
    assert!(MaterialScene::new(oversized).is_err());
}

#[test]
fn existing_unlit_plan_has_no_light_payload_and_keeps_twenty_byte_vertices() {
    let scene = fixtures::scene();
    let plan = prepare(&scene).unwrap();
    assert!(plan.lighting.is_none());
    assert!(plan.lit_vertices.is_empty());
    assert_eq!(plan.vertices.len(), 8);
    assert_eq!(plan.stats.vertex_bytes, 160);
    assert_eq!(std::mem::size_of::<MaterialVertex>(), 20);
}
