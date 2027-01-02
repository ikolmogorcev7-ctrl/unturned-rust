//! Authored test inputs for the GPU-004 synthetic template. These factories use
//! the shared material contract directly; no original asset payload is present.

use native_assets::cache::materials::{
    SourceObjectId, SourceOrigin, TextureBinding, TextureRef, UvTransform,
    resources::*,
    scene::{MaterialScene, Provenance, SceneInput},
    semantics::*,
    vertices::{DirectionNormalization, PrimitiveInput, UvChannel, VertexInput, VertexSpace},
};

/// Top row first: four distinct colors and four distinct alpha values. The first
/// texel has nonzero RGB and alpha zero, making a hidden opaque discard visible.
pub(crate) const CORNERS: [[u8; 4]; 4] = [
    [128, 64, 32, 0],
    [32, 128, 64, 64],
    [64, 32, 128, 128],
    [255, 128, 64, 255],
];
pub(crate) const LINEAR_TINT: [f32; 4] = [0.5, 0.75, 0.25, 0.5];

pub(crate) fn id(number: i64) -> SourceObjectId {
    SourceObjectId::new(
        SourceOrigin::EditorProject {
            guid: "ca".repeat(16),
        },
        "ac".repeat(32),
        "synthetic/gpu004.material-scene".into(),
        number,
    )
    .unwrap()
}

pub(crate) fn evidence() -> Evidence {
    Evidence {
        source: id(100),
        locator: "GPU-004 authored synthetic fixture; no original shader parity".into(),
    }
}

pub(crate) fn resolved<T>(value: T) -> Resolution<T> {
    Resolution::Resolved {
        value,
        evidence: evidence(),
    }
}

pub(crate) fn effective_state() -> EffectiveRenderState {
    let inert_stencil = StencilFace {
        compare: CompareOp::Always,
        pass: StencilOp::Keep,
        fail: StencilOp::Keep,
        depth_fail: StencilOp::Keep,
    };
    EffectiveRenderState {
        cull: resolved(CullMode::Back),
        front_face: resolved(FrontFace::CounterClockwise),
        depth_compare: resolved(CompareOp::LessOrEqual),
        depth_write: resolved(true),
        depth_clip: resolved(true),
        blend_targets: vec![BlendTarget {
            target: 0,
            enabled: resolved(false),
            source_rgb: resolved(BlendFactor::One),
            destination_rgb: resolved(BlendFactor::Zero),
            operation_rgb: resolved(BlendOp::Add),
            source_alpha: resolved(BlendFactor::One),
            destination_alpha: resolved(BlendFactor::Zero),
            operation_alpha: resolved(BlendOp::Add),
            color_mask: resolved(15),
        }],
        blend_constants: resolved([0.; 4]),
        alpha_to_coverage: resolved(false),
        alpha_clip: resolved(AlphaClip::Disabled {}),
        depth_bias: resolved(DepthBias {
            constant: 0.,
            slope: 0.,
            clamp: 0.,
        }),
        stencil: resolved(StencilState {
            enabled: false,
            front: inert_stencil,
            back: inert_stencil,
            reference: 0,
            read_mask: 0,
            write_mask: 0,
        }),
    }
}

/// Both materials refer to the same explicit synthetic shader identity, but use
/// distinct texture identities and encodings. Identical bytes therefore cannot
/// accidentally make a resource selected with the wrong encoding pass the test.
pub(crate) fn input() -> SceneInput {
    let mut materials = Vec::new();
    let mut textures = Vec::new();
    let mut texture_uses = Vec::new();
    let mut primitives = Vec::new();
    for (index, encoding, orientation, bounds) in [
        (
            0,
            PixelEncoding::SrgbColor,
            UvOrientation::KeepAfterSlotTransform,
            [-2., -0.25],
        ),
        (
            1,
            PixelEncoding::LinearRgba8Data,
            UvOrientation::ReflectVAfterSlotTransform,
            [0.25, 2.],
        ),
    ] {
        let material = id(10 + index * 10);
        let texture = id(30 + index * 10);
        materials.push(MaterialInput {
            source_material: material.clone(),
            shader: ShaderRef::Resolved { key: id(100) },
            template: TemplateSelection::Confirmed {
                shader: id(100),
                template_id: "native.synthetic.opaque-unlit-base-color".into(),
                version: "1".into(),
                workflow: Workflow::SyntheticOpaqueUnlit,
                evidence: Box::new(evidence()),
            },
            properties: vec![MaterialProperty {
                source_slot: 0,
                property: "_BaseColor".into(),
                value: PropertyValue::Color {
                    rgba: LINEAR_TINT,
                    encoding: ValueEncoding::Linear,
                },
            }],
            bindings: vec![
                TextureBinding::new(
                    0,
                    "_BaseMap".into(),
                    TextureRef::Resolved {
                        key: texture.clone(),
                    },
                    UvTransform::new([1.; 2], [0.; 2]).unwrap(),
                )
                .unwrap(),
            ],
            keywords: vec![],
            tags: vec![],
            render_queue: 2000,
            disabled_passes: vec![],
            passes: vec![PassInput {
                subshader: 0,
                pass: 0,
                variant: "base".into(),
                lod: None,
                name: "base".into(),
                light_mode: None,
                keywords: vec![],
                raw_states: vec![],
                effective: effective_state(),
            }],
        });
        textures.push(TextureInput {
            source_texture: texture,
            // Saved numbers deliberately provide no sampling or color-space
            // hints. Only the explicit TextureUse below selects the backend.
            metadata: TextureMetadata {
                width: Some(2),
                height: Some(2),
                mip_count: None,
                raw_format: None,
                raw_color_space: None,
                sampler: RawSampler {
                    filter_mode: None,
                    wrap_u: None,
                    wrap_v: None,
                    wrap_w: None,
                    anisotropy: None,
                    mip_bias: None,
                },
            },
            decoded: DecodedTexture::Rgba8 {
                width: 2,
                height: 2,
                rgba: CORNERS.concat(),
                evidence: evidence(),
            },
        });
        texture_uses.push(TextureUse {
            material: material.clone(),
            source_slot: 0,
            interpretation: resolved(SamplingDescription {
                semantic: "base_color".into(),
                encoding,
                sampler: Sampler {
                    min: Filter::Nearest,
                    mag: Filter::Nearest,
                    mip: MipFilter::None,
                    wrap_u: Wrap::ClampToEdge,
                    wrap_v: Wrap::ClampToEdge,
                    anisotropy: 1,
                    mip_bias: 0.,
                },
                uv_channel: 0,
                uv_orientation: orientation,
                swizzle: [Channel::R, Channel::G, Channel::B, Channel::A],
            }),
        });
        primitives.push(PrimitiveInput {
            primitive_id: format!("synthetic/quad/{index}"),
            mesh: id(50 + index * 10),
            material,
            source_slot: 0,
            vertices: VertexInput {
                positions: vec![
                    [bounds[0], -1., 0.],
                    [bounds[1], -1., 0.],
                    [bounds[1], 1., 0.],
                    [bounds[0], 1., 0.],
                ],
                normals: None,
                tangents: None,
                colors: None,
                uv_channels: vec![UvChannel {
                    channel: 0,
                    dimension: 2,
                    values: vec![0., 1., 1., 1., 1., 0., 0., 0.],
                }],
                space: VertexSpace::NativeWorld {
                    source_to_native: [
                        [1., 0., 0., 0.],
                        [0., 1., 0., 0.],
                        [0., 0., 1., 0.],
                        [0., 0., 0., 1.],
                    ],
                    direction_normalization: DirectionNormalization::Preserved,
                    winding_reversed: false,
                    tangent_sign_adjusted: false,
                },
            },
            indices: vec![0, 1, 2, 0, 2, 3],
        });
    }
    SceneInput {
        provenance: Provenance {
            sdk_revision: "aa".repeat(20),
            source_version: "GPU-004 synthetic calibration v1".into(),
            rights_status: "authored test data; no original payload".into(),
        },
        shaders: vec![id(100)],
        textures,
        materials,
        texture_uses,
        primitives,
        lighting: LightingInput::SyntheticUnlit {
            evidence: evidence(),
        },
    }
}

pub(crate) fn scene() -> MaterialScene {
    MaterialScene::new(input()).unwrap()
}
