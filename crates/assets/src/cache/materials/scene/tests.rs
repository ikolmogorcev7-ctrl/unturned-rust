use super::super::resources::*;
use super::super::semantics::{Evidence, ShaderRef, TemplateSelection};
use super::super::vertices::{UvChannel, VertexChannel, VertexInput, VertexSpace};
use super::super::{SourceOrigin, TextureBinding, UvTransform};
use super::*;
use serde_json::{Value, json};
use std::io::Write;

fn id(number: i64) -> SourceObjectId {
    SourceObjectId::new(
        SourceOrigin::Original,
        "ab".repeat(32),
        "Shared.assets".into(),
        number,
    )
    .unwrap()
}
fn evidence() -> Evidence {
    Evidence {
        source: id(2),
        locator: "synthetic fixture; not original parity".into(),
    }
}
fn input() -> SceneInput {
    SceneInput {
        provenance: Provenance {
            sdk_revision: "aa".repeat(20),
            source_version: "synthetic-v1".into(),
            rights_status: "synthetic only".into(),
        },
        shaders: vec![id(2)],
        textures: vec![TextureInput {
            source_texture: id(3),
            metadata: TextureMetadata {
                width: Some(1),
                height: Some(1),
                mip_count: Some(1),
                raw_format: Some(4),
                raw_color_space: Some(1),
                sampler: RawSampler {
                    filter_mode: Some(987),
                    wrap_u: None,
                    wrap_v: None,
                    wrap_w: None,
                    anisotropy: None,
                    mip_bias: None,
                },
            },
            decoded: DecodedTexture::Rgba8 {
                width: 1,
                height: 1,
                rgba: vec![128, 128, 128, 0],
                evidence: evidence(),
            },
        }],
        materials: vec![MaterialInput {
            source_material: id(1),
            shader: ShaderRef::Resolved { key: id(2) },
            template: TemplateSelection::Pending {
                reason: "source shader implementation not available".into(),
            },
            properties: vec![],
            bindings: vec![
                TextureBinding::new(
                    0,
                    "_MainTex".into(),
                    TextureRef::Resolved { key: id(3) },
                    UvTransform::new([1.0; 2], [0.0; 2]).unwrap(),
                )
                .unwrap(),
            ],
            keywords: vec![],
            tags: vec![],
            render_queue: -1,
            disabled_passes: vec![],
            passes: vec![],
        }],
        texture_uses: vec![TextureUse {
            material: id(1),
            source_slot: 0,
            interpretation: Resolution::Pending {
                reason: "raw color-space enum has not been resolved".into(),
            },
        }],
        primitives: vec![PrimitiveInput {
            primitive_id: "instance/0".into(),
            mesh: id(4),
            material: id(1),
            source_slot: 0,
            vertices: VertexInput {
                positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                normals: None,
                tangents: None,
                colors: None,
                uv_channels: vec![UvChannel {
                    channel: 0,
                    dimension: 2,
                    values: vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
                }],
                space: VertexSpace::SourceLocal {},
            },
            indices: vec![0, 1, 2],
        }],
        lighting: LightingInput::Pending {
            reason: "original lighting unverified".into(),
        },
    }
}
fn resolved_use() -> Resolution<SamplingDescription> {
    Resolution::Resolved {
        value: SamplingDescription {
            semantic: "synthetic/base_color_rgba".into(),
            encoding: PixelEncoding::SrgbColor,
            sampler: Sampler {
                min: Filter::Linear,
                mag: Filter::Linear,
                mip: MipFilter::Linear,
                wrap_u: Wrap::Repeat,
                wrap_v: Wrap::Repeat,
                anisotropy: 1,
                mip_bias: 0.0,
            },
            uv_channel: 0,
            uv_orientation: UvOrientation::KeepAfterSlotTransform,
            swizzle: [Channel::R, Channel::G, Channel::B, Channel::A],
        },
        evidence: evidence(),
    }
}

#[test]
fn roundtrip_preserves_unknown_metadata_and_rgba_without_guessing() {
    let scene = MaterialScene::new(input()).unwrap();
    let bytes = scene.to_canonical_json().unwrap();
    let loaded = MaterialScene::from_json(&bytes).unwrap();
    assert_eq!(scene, loaded);
    assert_eq!(bytes, loaded.to_canonical_json().unwrap());
    assert_eq!(loaded.textures()[0].metadata.raw_color_space, Some(1));
    assert_eq!(loaded.textures()[0].metadata.sampler.filter_mode, Some(987));
    assert!(matches!(
        loaded.texture_uses()[0].interpretation,
        Resolution::Pending { .. }
    ));
    assert!(
        matches!(&loaded.textures()[0].decoded, DecodedTexture::Rgba8 { rgba, .. } if rgba == &[128,128,128,0])
    );
    assert_eq!(loaded.decoded_texture_count(), 1);
}

#[test]
fn registry_order_is_canonical_but_primitive_draw_order_is_retained() {
    let mut a = input();
    a.shaders.push(id(9));
    let mut second = a.textures[0].clone();
    second.source_texture = id(8);
    a.textures.push(second);
    let mut primitive = a.primitives[0].clone();
    primitive.primitive_id = "instance/z-first".into();
    a.primitives.insert(0, primitive);
    let mut b = a.clone();
    b.shaders.reverse();
    b.textures.reverse();
    let document = MaterialScene::new(a).unwrap();
    assert_eq!(
        document.to_canonical_json().unwrap(),
        MaterialScene::new(b).unwrap().to_canonical_json().unwrap()
    );
    assert_eq!(document.primitives()[0].primitive_id(), "instance/z-first");
}

#[test]
fn dangling_and_conflicting_typed_resources_are_rejected() {
    let original = input();
    for edit in 0..8 {
        let mut bad = original.clone();
        match edit {
            0 => bad.shaders.clear(),
            1 => bad.textures.clear(),
            2 => bad.primitives[0].material = id(999),
            3 => bad.texture_uses[0].material = id(999),
            4 => bad.texture_uses[0].source_slot = 99,
            5 => bad.primitives[0].mesh = id(1),
            6 => {
                bad.shaders.push(id(1));
            }
            _ => {
                bad.textures[0].source_texture = id(1);
            }
        }
        assert!(MaterialScene::new(bad).is_err(), "invalid link case {edit}");
    }
}

#[test]
fn duplicate_identities_and_use_ordinals_are_rejected() {
    for edit in 0..5 {
        let mut bad = input();
        match edit {
            0 => bad.shaders.push(id(2)),
            1 => bad.textures.push(bad.textures[0].clone()),
            2 => bad.materials.push(bad.materials[0].clone()),
            3 => bad.primitives.push(bad.primitives[0].clone()),
            _ => bad.texture_uses.push(bad.texture_uses[0].clone()),
        }
        assert!(MaterialScene::new(bad).is_err());
    }
}

#[test]
fn missing_null_pending_undecoded_and_unknown_semantics_stay_distinct() {
    for reference in [
        TextureRef::Null,
        TextureRef::Pending {
            requested: Some(id(998)),
            reason: "missing external source".into(),
        },
    ] {
        let mut raw = input();
        raw.materials[0].bindings[0] = TextureBinding::new(
            0,
            "_MainTex".into(),
            reference,
            UvTransform::new([1.0; 2], [0.0; 2]).unwrap(),
        )
        .unwrap();
        raw.textures[0].decoded = DecodedTexture::Unavailable {
            reason: "codec not implemented".into(),
        };
        let scene = MaterialScene::new(raw).unwrap();
        assert_eq!(scene.decoded_texture_count(), 0);
        assert_eq!(
            scene,
            MaterialScene::from_json(&scene.to_canonical_json().unwrap()).unwrap()
        );
    }
    let mut absent = input();
    absent.materials[0].bindings.clear();
    absent.texture_uses.clear();
    assert!(
        MaterialScene::new(absent).unwrap().materials()[0]
            .bindings
            .is_empty()
    );
    let mut missing_interpretation = input();
    missing_interpretation.texture_uses.clear();
    assert!(MaterialScene::new(missing_interpretation).is_err());
}

#[test]
fn effective_sampling_checks_uv_availability_without_raw_enum_conversion() {
    let mut raw = input();
    raw.texture_uses[0].interpretation = resolved_use();
    assert!(MaterialScene::new(raw.clone()).is_ok());
    raw.primitives[0].vertices.uv_channels.clear();
    assert!(MaterialScene::new(raw).is_err());
    let mut raw = input();
    raw.texture_uses[0].interpretation = resolved_use();
    raw.materials[0].bindings[0] = TextureBinding::new(
        0,
        "_MainTex".into(),
        TextureRef::Null,
        UvTransform::new([1.0; 2], [0.0; 2]).unwrap(),
    )
    .unwrap();
    assert!(MaterialScene::new(raw).is_err());
}

#[test]
fn legacy_preview_requires_reimport_and_other_versions_are_explicit_errors() {
    let legacy = br#"{"schema":2,"vertices":[],"anything_baked":true}"#;
    assert_eq!(
        inspect_format(legacy).unwrap(),
        InputFormat::LegacyBakedPreviewNeedsReimport
    );
    assert!(
        MaterialScene::from_json(legacy)
            .unwrap_err()
            .to_string()
            .contains("reimport")
    );
    for bytes in [
        br#"{"schema":3}"#.as_slice(),
        br#"{"schema":1,"format":"other"}"#.as_slice(),
    ] {
        assert!(inspect_format(bytes).is_err());
    }
}

#[test]
fn unknown_fields_and_duplicate_schema_fields_are_not_accepted() {
    let scene = MaterialScene::new(input()).unwrap();
    let mut wire: Value = serde_json::from_slice(&scene.to_canonical_json().unwrap()).unwrap();
    wire["scene"]["textures"][0]["metadata"]["guessed_srgb"] = json!(true);
    assert!(MaterialScene::from_json(&serde_json::to_vec(&wire).unwrap()).is_err());
    assert!(
        inspect_format(br#"{"schema":1,"schema":1,"format":"native-material-scene"}"#).is_err()
    );
}

#[test]
fn finite_dimensions_lighting_and_sampler_validation_are_enforced() {
    for edit in 0..6 {
        let mut raw = input();
        match edit {
            0 => raw.textures[0].metadata.sampler.mip_bias = Some(f32::NAN),
            1 => {
                raw.textures[0].decoded = DecodedTexture::Rgba8 {
                    width: 2,
                    height: 1,
                    rgba: vec![0; 4],
                    evidence: evidence(),
                }
            }
            2 => {
                raw.lighting = LightingInput::LinearAmbientDirectional {
                    ambient_linear_rgb: [f32::INFINITY, 0.0, 0.0],
                    directionals: vec![],
                    evidence: evidence(),
                }
            }
            3 => {
                raw.lighting = LightingInput::LinearAmbientDirectional {
                    ambient_linear_rgb: [0.0; 3],
                    directionals: vec![DirectionalLight {
                        direction: [0.0; 3],
                        linear_rgb: [1.0; 3],
                    }],
                    evidence: evidence(),
                }
            }
            4 => raw.provenance.source_version.clear(),
            _ => {
                raw.texture_uses[0].interpretation = resolved_use();
                if let Resolution::Resolved { value, .. } = &mut raw.texture_uses[0].interpretation
                {
                    value.sampler.anisotropy = 0;
                }
            }
        }
        assert!(
            MaterialScene::new(raw).is_err(),
            "invalid resource case {edit}"
        );
    }
}

#[test]
fn aggregate_geometry_and_texture_limits_are_checked() {
    let mut raw = input();
    raw.primitives[0].vertices.positions = vec![[0.0; 3]; 110001];
    raw.primitives[0].vertices.uv_channels.clear();
    let mut second = raw.primitives[0].clone();
    second.primitive_id = "instance/1".into();
    raw.primitives.push(second);
    assert!(
        MaterialScene::new(raw)
            .unwrap_err()
            .to_string()
            .contains("aggregate vertex")
    );
    let mut raw = input();
    raw.materials[0].bindings.clear();
    raw.texture_uses.clear();
    raw.textures.clear();
    for n in 0..9 {
        let mut texture = input().textures.remove(0);
        texture.source_texture = id(100 + n);
        texture.decoded = DecodedTexture::Rgba8 {
            width: 1024,
            height: 1024,
            rgba: vec![0; 4 * 1024 * 1024],
            evidence: evidence(),
        };
        raw.textures.push(texture);
    }
    assert!(
        MaterialScene::new(raw)
            .unwrap_err()
            .to_string()
            .contains("aggregate decoded")
    );
}

#[test]
fn collections_are_bounded_during_decode_and_output_is_bounded_during_write() {
    let mut raw = input();
    raw.shaders = vec![id(2); MAX_RECORDS + 1];
    let bytes = serde_json::to_vec(&json!({"format":FORMAT,"schema":SCHEMA,"scene":raw})).unwrap();
    assert!(
        MaterialScene::from_json(&bytes)
            .unwrap_err()
            .to_string()
            .contains("collection")
    );
    let mut writer = BudgetWriter::new(Vec::new(), 3);
    writer.write_all(b"abc").unwrap();
    assert!(writer.write_all(b"d").is_err());
    assert_eq!(writer.inner, b"abc");
    let mut count = usize::MAX;
    assert!(add(&mut count, 1, usize::MAX, "overflow").is_err());
}

#[test]
fn non_power_of_two_textures_roundtrip_under_the_same_retained_budget() {
    let mut raw = input();
    raw.materials[0].bindings.clear();
    raw.texture_uses.clear();
    raw.textures.clear();
    for n in 0..3 {
        let mut texture = input().textures.remove(0);
        texture.source_texture = id(100 + n);
        texture.decoded = DecodedTexture::Rgba8 {
            width: 1536,
            height: 1536,
            rgba: vec![0; 1536 * 1536 * 4],
            evidence: evidence(),
        };
        raw.textures.push(texture);
    }
    let scene = MaterialScene::new(raw).unwrap();
    let bytes = scene.to_canonical_json().unwrap();
    assert!(bytes.len() < MAX_JSON_BYTES);
    let loaded = MaterialScene::from_json(&bytes).unwrap();
    assert_eq!(
        loaded
            .textures()
            .iter()
            .map(TextureInput::retained_bytes)
            .sum::<usize>(),
        3 * 1536 * 1536 * 4
    );
    assert_eq!(loaded, scene);
}

#[test]
fn effective_orientation_and_signed_zero_are_explicit_and_canonical() {
    let mut a = input();
    a.textures[0].metadata.sampler.mip_bias = Some(-0.0);
    a.texture_uses[0].interpretation = resolved_use();
    if let Resolution::Resolved { value, .. } = &mut a.texture_uses[0].interpretation {
        value.sampler.mip_bias = -0.0;
    }
    a.lighting = LightingInput::LinearAmbientDirectional {
        ambient_linear_rgb: [-0.0; 3],
        directionals: vec![],
        evidence: evidence(),
    };
    let mut b = a.clone();
    b.textures[0].metadata.sampler.mip_bias = Some(0.0);
    if let Resolution::Resolved { value, .. } = &mut b.texture_uses[0].interpretation {
        value.sampler.mip_bias = 0.0;
    }
    b.lighting = LightingInput::LinearAmbientDirectional {
        ambient_linear_rgb: [0.0; 3],
        directionals: vec![],
        evidence: evidence(),
    };
    let first = MaterialScene::new(a).unwrap().to_canonical_json().unwrap();
    assert_eq!(
        first,
        MaterialScene::new(b.clone())
            .unwrap()
            .to_canonical_json()
            .unwrap()
    );
    if let Resolution::Resolved { value, .. } = &mut b.texture_uses[0].interpretation {
        value.uv_orientation = UvOrientation::ReflectVAfterSlotTransform;
    }
    assert_ne!(
        first,
        MaterialScene::new(b).unwrap().to_canonical_json().unwrap()
    );
}

#[test]
fn irregular_full_vertex_channels_roundtrip_with_aggregate_capacity_budget() {
    let mut raw = input();
    raw.materials[0].bindings.clear();
    raw.texture_uses.clear();
    raw.textures.clear();
    raw.primitives.clear();
    let count = 65537;
    for n in 0..3 {
        raw.primitives.push(PrimitiveInput {
            primitive_id: format!("instance/{n}"),
            mesh: id(4),
            material: id(1),
            source_slot: 0,
            vertices: VertexInput {
                positions: vec![[0.0; 3]; count],
                normals: Some(vec![[0.0, 1.0, 0.0]; count]),
                tangents: Some(vec![[1.0, 0.0, 0.0, 1.0]; count]),
                colors: Some(VertexChannel {
                    dimension: 4,
                    values: vec![0.0; count * 4],
                }),
                uv_channels: (0..8)
                    .map(|channel| UvChannel {
                        channel,
                        dimension: 4,
                        values: vec![0.0; count * 4],
                    })
                    .collect(),
                space: VertexSpace::SourceLocal {},
            },
            indices: vec![0, 1, 2],
        });
    }
    let scene = MaterialScene::new(raw).unwrap();
    let bytes = scene.to_canonical_json().unwrap();
    assert!(bytes.len() < MAX_JSON_BYTES);
    let loaded = MaterialScene::from_json(&bytes).unwrap();
    assert_eq!(loaded.primitives().len(), 3);
    assert_eq!(
        loaded
            .primitives()
            .iter()
            .map(|p| p.retained_bytes().unwrap())
            .sum::<usize>(),
        scene
            .primitives()
            .iter()
            .map(|p| p.retained_bytes().unwrap())
            .sum::<usize>()
    );
    assert_eq!(loaded, scene);
}
