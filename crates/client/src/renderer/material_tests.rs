//! Contract and allocation-plan tests. Inputs first pass shared validation, so
//! these failures exercise backend readiness rather than malformed Rust DTOs.
use super::super::material_fixtures as fixtures;
use super::*;
use native_assets::cache::materials::{
    TextureBinding, UvTransform,
    scene::SceneInput,
    vertices::{UvChannel, VertexChannel},
};

#[test]
fn synthetic_input_is_exclusive_and_validated_before_device_setup() {
    use super::super::SceneSource;
    let (cache, plan) = SceneSource::Cache(None).prepare().unwrap();
    assert!(cache.is_none() && plan.is_none());
    let scene = MaterialScene::new(fixtures::input()).unwrap();
    let (cache, plan) = SceneSource::Synthetic(&scene).prepare().unwrap();
    assert!(cache.is_none());
    assert_eq!(plan.unwrap().stats.draws, 2);
}

fn reject(input: SceneInput, diagnostic: &str) {
    let scene =
        MaterialScene::new(input).expect("backend-negative input must be structurally valid");
    let error = match super::super::SceneSource::Synthetic(&scene).prepare() {
        Ok(_) => panic!("unsupported input accepted; expected {diagnostic}"),
        Err(error) => error.to_string(),
    };
    assert!(error.starts_with("GPU-004:"), "{error}");
    assert!(error.contains(diagnostic), "expected {diagnostic}: {error}");
}

fn sampling(input: &mut SceneInput) -> &mut SamplingDescription {
    match &mut input.texture_uses[0].interpretation {
        Resolution::Resolved { value, .. } => value,
        Resolution::Pending { .. } => panic!("fixture starts with resolved sampling"),
    }
}

#[test]
fn preparation_preserves_authored_draw_index_order_uv_and_linear_tint() {
    let mut raw = fixtures::input();
    raw.materials[0].bindings[0] = TextureBinding::new(
        0,
        "_BaseMap".into(),
        TextureRef::Resolved {
            key: fixtures::id(30),
        },
        UvTransform::new([-2., 0.5], [1.25, 0.125]).unwrap(),
    )
    .unwrap();
    raw.primitives.reverse();
    raw.primitives[0].indices = vec![2, 3, 0, 0, 1, 2];
    let scene = MaterialScene::new(raw).unwrap();
    let before = scene.to_canonical_json().unwrap();
    let plan = prepare(&scene).unwrap();

    assert_eq!(plan.resources.len(), 2);
    assert_eq!(plan.resources[0].encoding, TextureEncoding::SrgbColor);
    assert_eq!(plan.resources[1].encoding, TextureEncoding::LinearRgba8Data);
    assert_eq!(
        plan.stats,
        MaterialStats {
            geometry_uploads: 0,
            texture_uploads: 0,
            texture_resources: 2,
            texture_bytes: 40,
            vertex_bytes: 160,
            index_bytes: 48,
            draws: 2,
        }
    );
    assert_eq!(plan.indices, [2, 3, 0, 0, 1, 2, 0, 1, 2, 0, 2, 3]);
    assert_eq!((plan.draws[0].resource, plan.draws[1].resource), (1, 0));
    assert_eq!(
        (plan.draws[0].first_index, plan.draws[1].first_index),
        (0, 6)
    );
    assert_eq!(
        (plan.draws[0].vertex_offset, plan.draws[1].vertex_offset),
        (0, 4)
    );
    assert_eq!((plan.draws[0].indices, plan.draws[1].indices), (6, 6));
    assert!(plan.draws[0].reflect_v);
    assert!(!plan.draws[1].reflect_v);
    assert_eq!(plan.draws[1].scale_offset, [-2., 0.5, 1.25, 0.125]);
    assert_eq!(plan.draws[0].tint, fixtures::LINEAR_TINT);
    for (packed, authored) in plan
        .vertices
        .as_chunks::<4>()
        .0
        .iter()
        .zip(scene.primitives())
    {
        for (index, vertex) in packed.iter().enumerate() {
            assert_eq!(vertex.position, authored.input().vertices.positions[index]);
            assert_eq!(
                vertex.uv,
                authored.input().vertices.uv_channels[0].values[index * 2..index * 2 + 2]
            );
        }
    }
    assert_eq!(scene.to_canonical_json().unwrap(), before);
}

#[test]
fn matching_encoding_groups_layers_and_repeated_source_is_resident_once() {
    let mut raw = fixtures::input();
    if let Resolution::Resolved { value, .. } = &mut raw.texture_uses[1].interpretation {
        value.encoding = PixelEncoding::SrgbColor;
    }
    let scene = MaterialScene::new(raw.clone()).unwrap();
    let plan = prepare(&scene).unwrap();
    assert_eq!(plan.resources.len(), 1);
    assert_eq!(plan.resources[0].layers.len(), 2);
    assert_eq!((plan.draws[0].layer, plan.draws[1].layer), (0, 1));
    assert_eq!(plan.stats.texture_bytes, 40);

    raw.materials[1].bindings[0] = TextureBinding::new(
        0,
        "_BaseMap".into(),
        TextureRef::Resolved {
            key: fixtures::id(30),
        },
        UvTransform::new([1.; 2], [0.; 2]).unwrap(),
    )
    .unwrap();
    raw.textures.remove(1);
    let scene = MaterialScene::new(raw).unwrap();
    let plan = prepare(&scene).unwrap();
    assert_eq!(plan.resources.len(), 1);
    assert_eq!(plan.resources[0].layers.len(), 1);
    assert_eq!((plan.draws[0].layer, plan.draws[1].layer), (0, 0));
    assert_eq!(plan.stats.texture_bytes, 20);
    assert_eq!(plan.draws.len(), 2);
}

#[test]
fn the_same_source_used_with_two_encodings_requires_two_resources_and_byte_charges() {
    let mut raw = fixtures::input();
    raw.materials[1].bindings[0] = TextureBinding::new(
        0,
        "_BaseMap".into(),
        TextureRef::Resolved {
            key: fixtures::id(30),
        },
        UvTransform::new([1.; 2], [0.; 2]).unwrap(),
    )
    .unwrap();
    raw.textures.remove(1);
    let scene = MaterialScene::new(raw).unwrap();
    let plan = prepare(&scene).unwrap();
    assert_eq!(plan.resources.len(), 2);
    assert_eq!(plan.stats.texture_bytes, 40);
    assert_eq!(
        plan.resources[0].layers[0].as_ptr(),
        plan.resources[1].layers[0].as_ptr()
    );
    assert_ne!(plan.resources[0].encoding, plan.resources[1].encoding);
    assert_ne!(plan.draws[0].resource, plan.draws[1].resource);
    assert_eq!((plan.draws[0].layer, plan.draws[1].layer), (0, 0));
}

#[test]
fn pending_null_shader_and_unrecognized_template_never_select_a_fallback() {
    for shader in [
        ShaderRef::Null {},
        ShaderRef::Pending {
            requested: Some(fixtures::id(100)),
            reason: "not resolved".into(),
        },
    ] {
        let mut raw = fixtures::input();
        raw.materials[0].shader = shader;
        raw.materials[0].template = TemplateSelection::Pending {
            reason: "shader pending".into(),
        };
        reject(raw, "pending/null shader");
    }
    for case in 0..4 {
        let mut raw = fixtures::input();
        if case == 0 {
            raw.materials[0].template = TemplateSelection::Pending {
                reason: "not confirmed".into(),
            };
        } else if let TemplateSelection::Confirmed {
            template_id,
            version,
            workflow,
            ..
        } = &mut raw.materials[0].template
        {
            match case {
                1 => *template_id = "unknown/source-shader".into(),
                2 => *version = "3".into(),
                _ => *workflow = Workflow::StandardMetallic,
            }
        }
        reject(raw, "template id/version/workflow");
    }
}

#[test]
fn pending_lighting_and_source_lighting_do_not_become_synthetic_unlit_implicitly() {
    for lighting in [
        LightingInput::Pending {
            reason: "unknown ambient".into(),
        },
        LightingInput::LinearAmbientDirectional {
            ambient_linear_rgb: [0.1; 3],
            directionals: vec![],
            evidence: fixtures::evidence(),
        },
    ] {
        let mut raw = fixtures::input();
        raw.lighting = lighting;
        reject(raw, "SyntheticUnlit required");
    }
}

#[test]
fn source_pass_variants_and_queue_metadata_require_an_explicit_supported_contract() {
    for case in 0..13 {
        let mut raw = fixtures::input();
        let material = &mut raw.materials[0];
        let expected = match case {
            0 => {
                material.render_queue = 2001;
                "queue/keywords/tags/disabled passes"
            }
            1 => {
                material.keywords.push("UNKNOWN".into());
                "queue/keywords/tags/disabled passes"
            }
            2 => {
                material.tags.push(Tag {
                    source_slot: 0,
                    key: "RenderType".into(),
                    value: "Opaque".into(),
                });
                "queue/keywords/tags/disabled passes"
            }
            3 => {
                material.disabled_passes.push("base".into());
                "queue/keywords/tags/disabled passes"
            }
            4 => {
                material.passes.clear();
                "exactly one base pass"
            }
            _ => {
                let pass = &mut material.passes[0];
                match case {
                    5 => pass.subshader = 1,
                    6 => pass.pass = 1,
                    7 => pass.variant = "other".into(),
                    8 => pass.name = "other".into(),
                    9 => pass.lod = Some(0),
                    10 => pass.light_mode = Some("ForwardBase".into()),
                    11 => pass.keywords.push("UNKNOWN".into()),
                    _ => pass.raw_states.push(RawState {
                        field: StateField::DepthWrite,
                        target: None,
                        expression: StateExpression::Unknown {
                            raw_name: "unknown_depth_write".into(),
                            raw_value: Some(0.),
                            reason: "source state interpretation unavailable".into(),
                            evidence: Some(fixtures::evidence()),
                        },
                    }),
                }
                "pass/variant"
            }
        };
        reject(raw, expected);
    }
}

#[test]
fn authored_properties_are_not_reinterpreted_as_linear_rgba_tint() {
    for case in 0..8 {
        let mut raw = fixtures::input();
        let properties = &mut raw.materials[0].properties;
        let expected = match case {
            0 => {
                properties.clear();
                "exactly one linear _BaseColor"
            }
            1 => {
                properties[0].property = "_Color".into();
                "unsupported tint"
            }
            2 => {
                properties[0].source_slot = 1;
                "unsupported tint"
            }
            3 => {
                properties[0].value = PropertyValue::Scalar {
                    value: 0.5,
                    encoding: ValueEncoding::Linear,
                };
                "unsupported tint"
            }
            4 => {
                properties[0].value = PropertyValue::Color {
                    rgba: [0.5; 4],
                    encoding: ValueEncoding::Srgb,
                };
                "unsupported tint"
            }
            5 => {
                properties[0].value = PropertyValue::Color {
                    rgba: [-0.1, 0., 0., 1.],
                    encoding: ValueEncoding::Linear,
                };
                "unsupported tint"
            }
            6 => {
                properties[0].value = PropertyValue::Color {
                    rgba: [1., 1., 1., 1.1],
                    encoding: ValueEncoding::Linear,
                };
                "unsupported tint"
            }
            _ => {
                let mut extra = properties[0].clone();
                extra.source_slot = 1;
                properties.push(extra);
                "exactly one linear _BaseColor"
            }
        };
        reject(raw, expected);
    }
}

#[test]
fn opaque_depth_cull_blend_and_write_masks_fail_closed_on_pending_or_different_state() {
    for case in 0..22 {
        let mut raw = fixtures::input();
        let state = &mut raw.materials[0].passes[0].effective;
        let expected = match case {
            0 => {
                state.depth_write = Resolution::Pending {
                    reason: "raw val does not establish state".into(),
                };
                "pending depth write"
            }
            1 => {
                state.cull = fixtures::resolved(CullMode::Front);
                "effective cull"
            }
            2 => {
                state.front_face = fixtures::resolved(FrontFace::Clockwise);
                "effective front face"
            }
            3 => {
                state.depth_compare = fixtures::resolved(CompareOp::Always);
                "effective depth compare"
            }
            4 => {
                state.depth_write = fixtures::resolved(false);
                "effective depth write"
            }
            5 => {
                state.depth_clip = fixtures::resolved(false);
                "effective depth clip"
            }
            6 => {
                state.alpha_to_coverage = fixtures::resolved(true);
                "effective alpha to coverage"
            }
            7 => {
                state.alpha_clip = fixtures::resolved(AlphaClip::Threshold { value: 0.5 });
                "effective alpha clip"
            }
            8 => {
                state.depth_bias = fixtures::resolved(DepthBias {
                    constant: 1.,
                    slope: 0.,
                    clamp: 0.,
                });
                "effective depth bias"
            }
            9 => {
                state.blend_constants = fixtures::resolved([1.; 4]);
                "effective blend constants"
            }
            10 => {
                if let Resolution::Resolved { value, .. } = &mut state.stencil {
                    value.enabled = true;
                }
                "effective stencil"
            }
            11 => {
                let mut extra = state.blend_targets[0].clone();
                extra.target = 1;
                state.blend_targets.push(extra);
                "blend target count"
            }
            _ => {
                let target = &mut state.blend_targets[0];
                match case {
                    12 => {
                        target.target = 1;
                        "unsupported blend target"
                    }
                    13 => {
                        target.enabled = fixtures::resolved(true);
                        "effective blend enabled"
                    }
                    14 => {
                        target.source_rgb = fixtures::resolved(BlendFactor::SourceAlpha);
                        "effective source RGB"
                    }
                    15 => {
                        target.destination_rgb = fixtures::resolved(BlendFactor::One);
                        "effective destination RGB"
                    }
                    16 => {
                        target.operation_rgb = fixtures::resolved(BlendOp::Subtract);
                        "effective RGB blend op"
                    }
                    17 => {
                        target.source_alpha = fixtures::resolved(BlendFactor::Zero);
                        "effective source alpha"
                    }
                    18 => {
                        target.destination_alpha = fixtures::resolved(BlendFactor::One);
                        "effective destination alpha"
                    }
                    19 => {
                        target.operation_alpha = fixtures::resolved(BlendOp::Max);
                        "effective alpha blend op"
                    }
                    20 => {
                        target.color_mask = fixtures::resolved(7);
                        "effective color write mask"
                    }
                    _ => {
                        target.color_mask = Resolution::Pending {
                            reason: "mask unresolved".into(),
                        };
                        "pending color write mask"
                    }
                }
            }
        };
        reject(raw, expected);
    }
}

#[test]
fn sampling_requires_confirmed_semantic_uv_channels_and_supported_sampler() {
    for case in 0..11 {
        let mut raw = fixtures::input();
        let expected = match case {
            0 => {
                raw.texture_uses[0].interpretation = Resolution::Pending {
                    reason: "raw enum is not evidence".into(),
                };
                "pending texture sampling"
            }
            1 => {
                sampling(&mut raw).semantic = "normal_map".into();
                "semantic/UV/swizzle"
            }
            2 => {
                sampling(&mut raw).swizzle = [Channel::B, Channel::G, Channel::R, Channel::A];
                "semantic/UV/swizzle"
            }
            3 => {
                sampling(&mut raw).uv_channel = 1;
                let mut uv1 = raw.primitives[0].vertices.uv_channels[0].clone();
                uv1.channel = 1;
                raw.primitives[0].vertices.uv_channels.push(uv1);
                "semantic/UV/swizzle"
            }
            4 => {
                sampling(&mut raw).sampler.min = Filter::Linear;
                "unsupported sampler"
            }
            5 => {
                sampling(&mut raw).sampler.mag = Filter::Linear;
                "unsupported sampler"
            }
            6 => {
                sampling(&mut raw).sampler.mip = MipFilter::Linear;
                "unsupported sampler"
            }
            7 => {
                sampling(&mut raw).sampler.wrap_u = Wrap::Repeat;
                "unsupported sampler"
            }
            8 => {
                sampling(&mut raw).sampler.wrap_v = Wrap::MirroredRepeat;
                "unsupported sampler"
            }
            9 => {
                sampling(&mut raw).sampler.anisotropy = 2;
                "unsupported sampler"
            }
            _ => {
                sampling(&mut raw).sampler.mip_bias = 0.5;
                "unsupported sampler"
            }
        };
        reject(raw, expected);
    }
    // PixelEncoding is a closed two-variant enum. Unknown wire names fail at
    // the shared parser rather than being represented by a guessed GPU mode.
    let bytes = fixtures::scene().to_canonical_json().unwrap();
    let wire = String::from_utf8(bytes)
        .unwrap()
        .replace("srgb_color", "unknown_encoding");
    assert!(MaterialScene::from_json(wire.as_bytes()).is_err());
}

#[test]
fn missing_pending_and_unavailable_textures_never_receive_an_implicit_default() {
    for texture in [
        TextureRef::Null,
        TextureRef::Pending {
            requested: Some(fixtures::id(999)),
            reason: "not available".into(),
        },
    ] {
        let mut raw = fixtures::input();
        raw.materials[0].bindings[0] = TextureBinding::new(
            0,
            "_BaseMap".into(),
            texture,
            UvTransform::new([1.; 2], [0.; 2]).unwrap(),
        )
        .unwrap();
        raw.texture_uses[0].interpretation = Resolution::Pending {
            reason: "no confirmed null texture policy".into(),
        };
        reject(raw, "pending/null base texture");
    }
    for decoded in [
        DecodedTexture::Unavailable {
            reason: "unsupported source codec".into(),
        },
        DecodedTexture::Rgba8 {
            width: 1,
            height: 4,
            rgba: vec![0; 16],
            evidence: fixtures::evidence(),
        },
    ] {
        let mut raw = fixtures::input();
        raw.textures[0].decoded = decoded;
        reject(raw, "decoded square RGBA8 required");
    }
    let mut raw = fixtures::input();
    raw.materials[0].bindings[0] = TextureBinding::new(
        0,
        "_MainTex".into(),
        TextureRef::Resolved {
            key: fixtures::id(30),
        },
        UvTransform::new([1.; 2], [0.; 2]).unwrap(),
    )
    .unwrap();
    reject(raw, "unsupported texture slot");
}

#[test]
fn source_local_and_additional_authored_channels_are_rejected_without_truncation() {
    for case in 0..7 {
        let mut raw = fixtures::input();
        let vertices = &mut raw.primitives[0].vertices;
        let expected = if case == 0 {
            vertices.space = VertexSpace::SourceLocal {};
            "NativeWorld required"
        } else {
            match case {
                1 => vertices.normals = Some(vec![[0., 0., 1.]; 4]),
                2 => vertices.tangents = Some(vec![[1., 0., 0., 1.]; 4]),
                3 => {
                    vertices.colors = Some(VertexChannel {
                        dimension: 4,
                        values: vec![1.; 16],
                    })
                }
                4 => vertices.uv_channels.push(UvChannel {
                    channel: 1,
                    dimension: 2,
                    values: vec![0.; 8],
                }),
                5 => {
                    vertices.uv_channels[0] = UvChannel {
                        channel: 0,
                        dimension: 3,
                        values: vec![0.; 12],
                    }
                }
                _ => {
                    vertices.uv_channels[0] = UvChannel {
                        channel: 0,
                        dimension: 4,
                        values: vec![0.; 16],
                    }
                }
            }
            "position and UV0dimension2 only"
        };
        reject(raw, expected);
    }
}

#[test]
fn finite_authored_uv_and_transform_can_still_overflow_and_are_rejected() {
    let mut raw = fixtures::input();
    raw.primitives[0].vertices.uv_channels[0].values[0] = f32::MAX;
    raw.materials[0].bindings[0] = TextureBinding::new(
        0,
        "_BaseMap".into(),
        TextureRef::Resolved {
            key: fixtures::id(30),
        },
        UvTransform::new([2., 1.], [0.; 2]).unwrap(),
    )
    .unwrap();
    reject(raw, "UV transform overflow");
}

#[test]
fn shared_validation_rejects_dangling_typed_links_before_the_backend() {
    for case in 0..8 {
        let mut raw = fixtures::input();
        match case {
            0 => raw.shaders.clear(),
            1 => {
                raw.textures.remove(0);
            }
            2 => raw.primitives[0].material = fixtures::id(999),
            3 => raw.texture_uses[0].material = fixtures::id(999),
            4 => raw.texture_uses[0].source_slot = 1,
            5 => raw.primitives[0].vertices.uv_channels.clear(),
            6 => raw.primitives[0].indices[0] = 4,
            _ => {
                raw.primitives[0].vertices.uv_channels[0] = UvChannel {
                    channel: 0,
                    dimension: 1,
                    values: vec![0.; 4],
                }
            }
        }
        assert!(
            MaterialScene::new(raw).is_err(),
            "dangling/invalid case {case}"
        );
    }
}

#[test]
fn duplicate_encoding_copies_are_charged_before_allocating_mip_or_vertex_payloads() {
    let mut raw = fixtures::input();
    // Only one decoded source (16,793,604 bytes) exists in the shared scene.
    // Its two explicit encodings require 33,587,208 GPU base bytes, over32MiB.
    raw.textures.truncate(1);
    raw.textures[0].metadata.width = Some(2049);
    raw.textures[0].metadata.height = Some(2049);
    raw.textures[0].decoded = DecodedTexture::Rgba8 {
        width: 2049,
        height: 2049,
        rgba: vec![0; 2049 * 2049 * 4],
        evidence: fixtures::evidence(),
    };
    raw.materials[1].bindings[0] = TextureBinding::new(
        0,
        "_BaseMap".into(),
        TextureRef::Resolved {
            key: fixtures::id(30),
        },
        UvTransform::new([1.; 2], [0.; 2]).unwrap(),
    )
    .unwrap();
    reject(raw, "aggregate GPU base texture budget exceeded");
}

fn distinct_resource_input(count: usize) -> SceneInput {
    let mut raw = fixtures::input();
    let material = raw.materials[0].clone();
    let texture = raw.textures[0].clone();
    let texture_use = raw.texture_uses[0].clone();
    raw.materials.clear();
    raw.textures.clear();
    raw.texture_uses.clear();
    for side in 1..=count {
        let material_id = fixtures::id(2000 + side as i64);
        let texture_id = fixtures::id(3000 + side as i64);
        let mut instance = material.clone();
        instance.source_material = material_id.clone();
        instance.bindings[0] = TextureBinding::new(
            0,
            "_BaseMap".into(),
            TextureRef::Resolved {
                key: texture_id.clone(),
            },
            UvTransform::new([1.; 2], [0.; 2]).unwrap(),
        )
        .unwrap();
        raw.materials.push(instance);
        let mut instance = texture.clone();
        instance.source_texture = texture_id;
        instance.metadata.width = Some(side as i64);
        instance.metadata.height = Some(side as i64);
        instance.decoded = DecodedTexture::Rgba8 {
            width: side as u32,
            height: side as u32,
            rgba: vec![0; side * side * 4],
            evidence: fixtures::evidence(),
        };
        raw.textures.push(instance);
        let mut instance = texture_use.clone();
        instance.material = material_id;
        raw.texture_uses.push(instance);
    }
    for primitive in &mut raw.primitives {
        primitive.material = fixtures::id(2001);
    }
    raw
}

#[test]
fn resource_limit_is_aggregate_across_small_different_dimensions() {
    let scene = MaterialScene::new(distinct_resource_input(64)).unwrap();
    let plan = prepare(&scene).unwrap();
    assert_eq!(plan.resources.len(), 64);
    assert_eq!(plan.stats.texture_resources, 64);
    assert!(plan.stats.texture_bytes < 1024 * 1024);
    reject(
        distinct_resource_input(65),
        "texture resource budget exceeded",
    );
}
