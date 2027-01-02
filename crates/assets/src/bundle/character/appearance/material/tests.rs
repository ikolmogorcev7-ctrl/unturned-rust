use super::super::fixtures::{self, MaterialSpec};
use super::*;
use std::cell::Cell;
use unity_rs_core::material::{MaterialReadLimits, read_material};

fn capture(material: Material) -> SourceMaterial {
    retain_material(material, &mut RetainBudget::default()).unwrap()
}
fn parsed(spec: &MaterialSpec) -> Material {
    fixtures::read_material_fixture(&fixtures::material(spec).0)
}
fn empty_spec() -> MaterialSpec {
    MaterialSpec {
        name: b"x".to_vec(),
        shader: fixtures::ptr(-2, -3),
        valid_keywords: vec![],
        invalid_keywords: vec![],
        lightmap_flags: 0,
        instancing: false,
        double_sided_gi: false,
        queue: 0,
        tags: vec![],
        disabled_passes: vec![],
        textures: vec![],
        integers: vec![],
        floats: vec![],
        colors: vec![],
        tail: vec![],
    }
}

#[test]
fn public_reader_retention_keeps_duplicate_occurrences_across_kinds_and_all_bit_values() {
    let material = fixtures::parsed_material();
    let name = material.name.as_ptr();
    let property = material.saved_properties.floats[0].name.as_ptr();
    let keyword = material.valid_keywords.as_ptr();
    let tags = material.string_tags.as_ptr();
    let retained = capture(material);
    assert_eq!(retained.name().as_ptr(), name);
    assert_eq!(retained.floats()[0].name().as_ptr(), property);
    assert_eq!(retained.valid_keywords().as_ptr(), keyword);
    assert_eq!(retained.string_tags().as_ptr(), tags);
    assert_eq!(retained.valid_keywords(), ["K_A", "K_A", "K_B"]);
    assert_eq!(retained.invalid_keywords(), ["INVALID", "INVALID"]);
    assert_eq!(
        retained.string_tags(),
        [
            ("RenderType".to_owned(), "Opaque".to_owned()),
            ("RenderType".to_owned(), "Cutout".to_owned())
        ]
    );
    assert_eq!(
        retained.disabled_shader_passes(),
        ["ShadowCaster", "DepthOnly", "ShadowCaster"]
    );
    assert_eq!(retained.lightmap_flags(), Some(u32::MAX));
    assert_eq!(retained.enable_instancing_variants(), Some(false));
    assert_eq!(retained.custom_render_queue(), Some(i32::MIN));
    assert_eq!(*retained.integers()[0].value(), i32::MIN);
    assert_eq!(*retained.integers()[1].value(), i32::MAX);
    assert_eq!(*retained.floats()[0].value(), 0x8000_0000);
    assert_eq!(*retained.floats()[2].value(), 0x3f80_0001);
    assert_eq!(
        *retained.colors()[0].value(),
        [0x3e00_0000, 0x8000_0000, 0x3f40_0000, 0x3f80_0000]
    );
    assert_eq!(
        *retained.colors()[1].value(),
        [-1.5_f32, 2.25, 3.5, -4.75].map(f32::to_bits)
    );
    let names = retained
        .property_names()
        .map(|p| (p.kind, p.ordinal, p.name))
        .collect::<Vec<_>>();
    assert_eq!(names.len(), 10);
    assert_eq!(names[0], (PropertyKind::TextureEnvironment, 0, "_Repeated"));
    assert_eq!(names[2], (PropertyKind::TextureEnvironment, 2, "_Repeated"));
    assert_eq!(names[3], (PropertyKind::Integer, 0, "_Repeated"));
    assert_eq!(names[5], (PropertyKind::Float, 0, "_Repeated"));
    assert_eq!(names[8], (PropertyKind::Color, 0, "_Repeated"));
    assert_eq!(retained.numeric_bytes(), 176);
    assert_eq!(retained.plan().counts.aggregate_array_elements, 20);
}

#[test]
fn texture_nulls_signed_scope_and_nonidentity_uv_are_not_replaced_or_converted() {
    let retained = capture(fixtures::parsed_material());
    let textures = retained.texture_environments();
    assert_eq!(textures[0].value().texture(), fixtures::ptr(0, 901));
    assert_eq!(textures[1].value().texture(), fixtures::ptr(0, 0));
    assert_eq!(textures[2].value().texture(), fixtures::ptr(1, -901));
    assert_eq!(
        *textures[0].value().scale_bits(),
        [0x4000_0000, 0xbf00_0000]
    );
    assert_eq!(
        *textures[0].value().offset_bits(),
        [0x8000_0000, 0x3e80_0000]
    );
    assert_eq!(*textures[1].value().offset_bits(), [0, 0x8000_0000]);
    let absent = capture(parsed(&empty_spec()));
    assert!(absent.texture_environments().is_empty());
    assert!(absent.colors().is_empty());
    assert_ne!(absent.fingerprint(), retained.fingerprint());
}

#[test]
fn post_reader_33_environment_failure_precedes_retention_and_saved_target_reference_work() {
    let template = MaterialSpec::default().textures[0].clone();
    let spec = MaterialSpec {
        textures: vec![template; 33],
        ..MaterialSpec::default()
    };
    let reads = Cell::new(0);
    let material = {
        reads.set(reads.get() + 1);
        parsed(&spec)
    };
    assert_eq!(material.saved_properties.texture_environments.len(), 33);
    assert_eq!(reads.get(), 1);
    let copies = Cell::new(0);
    let references = Cell::new(0);
    let mut shared = RetainBudget::default();
    let result = retain_with(material, &mut shared, |_, _| {
        copies.set(1);
        references.set(1);
        Ok(())
    });
    assert!(matches!(result, Err(AppearanceError::Budget(_))));
    assert_eq!(copies.get(), 0);
    assert_eq!(references.get(), 0);
    assert_eq!(shared.usage(), RetainUsage::default());
    // No arbitrary64 scalar-property ceiling: the declared aggregate512 reader
    // and post-reader limits admit65 finite float occurrences in source order.
    let spec = MaterialSpec {
        floats: (0..65).map(|i| (b"_F".to_vec(), i as f32)).collect(),
        ..MaterialSpec::default()
    };
    let material = parsed(&spec);
    let retained = capture(material);
    assert_eq!(retained.floats().len(), 65);
    assert_eq!(*retained.floats()[64].value(), 64.0_f32.to_bits());
}

#[test]
fn nonfinite_public_reader_values_reject_after_read_but_before_transfer_or_target_work() {
    for (field, value) in [
        (0, f32::NAN),
        (0, f32::INFINITY),
        (1, f32::NEG_INFINITY),
        (2, f32::NAN),
        (3, f32::INFINITY),
    ] {
        let mut spec = MaterialSpec::default();
        match field {
            0 => spec.floats[0].1 = value,
            1 => spec.colors[0].1[3] = value,
            2 => spec.textures[0].scale[1] = value,
            _ => spec.textures[0].offset[0] = value,
        }
        let material = parsed(&spec);
        let copies = Cell::new(0);
        let mut shared = RetainBudget::default();
        assert!(matches!(
            retain_with(material, &mut shared, |_, _| {
                copies.set(1);
                Ok(())
            }),
            Err(AppearanceError::Invalid(_))
        ));
        assert_eq!(copies.get(), 0);
        assert_eq!(shared.usage(), RetainUsage::default());
    }
}

#[test]
fn replacement_surrogate_and_lossy_names_never_become_exact_source_name_evidence() {
    for field in 0..5 {
        let mut spec = MaterialSpec::default();
        match field {
            0 => spec.name = vec![0xff],
            1 => spec.textures[0].name = vec![0xed, 0xa0, 0x80],
            2 => spec.valid_keywords[0] = vec![0xff],
            3 => spec.tags[0].1 = vec![0xff],
            _ => spec.disabled_passes[0] = vec![0xff],
        }
        let material = parsed(&spec);
        let copies = Cell::new(0);
        let mut shared = RetainBudget::default();
        assert!(matches!(
            retain_with(material, &mut shared, |_, _| {
                copies.set(1);
                Ok(())
            }),
            Err(AppearanceError::Unsupported(_))
        ));
        assert_eq!(copies.get(), 0);
        assert_eq!(shared.usage(), RetainUsage::default());
    }
}

#[test]
fn all_optional_exposed_fields_keep_absence_distinct_from_explicit_zero_false() {
    let mut absent = parsed(&empty_spec());
    absent.lightmap_flags = None;
    absent.enable_instancing_variants = None;
    absent.custom_render_queue = None;
    let absent = capture(absent);
    let explicit = capture(parsed(&empty_spec()));
    assert_eq!(absent.lightmap_flags(), None);
    assert_eq!(absent.enable_instancing_variants(), None);
    assert_eq!(absent.custom_render_queue(), None);
    assert_eq!(explicit.lightmap_flags(), Some(0));
    assert_eq!(explicit.enable_instancing_variants(), Some(false));
    assert_eq!(explicit.custom_render_queue(), Some(0));
    assert_ne!(absent.fingerprint(), explicit.fingerprint());
    let mut material = fixtures::parsed_material();
    material.legacy_shader_keywords = vec!["legacy".into(), "legacy".into()];
    assert_eq!(
        capture(material).legacy_shader_keywords(),
        ["legacy", "legacy"]
    );
}

#[test]
fn fingerprint_v1_matches_an_independent_271_byte_little_endian_protocol_fixture() {
    // Independently framed with BinaryWriter LE over the documented protocol:
    // pathID-21/name x/shader(-2,-3), empty lists, Some0/Somefalse/Some0,
    // groups1..4,tail0,scope and GI status. This pins byte order/presence/framing.
    let material = capture(parsed(&empty_spec()));
    assert_eq!(material.path_id(), -21);
    assert_eq!(material.shader(), fixtures::ptr(-2, -3));
    assert_eq!(
        material.fingerprint(),
        "dbcda5733faf03f95c35324e3f9a149aaa0e01b22d0ead0cbbf3995246a292c7"
    );
}

#[test]
fn property_keyword_tag_order_bits_and_presence_change_fingerprint_without_mutating_previous_capture()
 {
    let original = capture(fixtures::parsed_material());
    let repeat = capture(fixtures::parsed_material());
    assert!(original == repeat);
    for field in 0..5 {
        let mut spec = MaterialSpec::default();
        match field {
            0 => spec.textures.swap(0, 2),
            1 => spec.integers.swap(0, 1),
            2 => spec.floats[0].1 = 0.0,
            3 => spec.valid_keywords.swap(0, 2),
            _ => spec.tags.swap(0, 1),
        }
        let changed = capture(parsed(&spec));
        assert!(original != changed);
        assert_ne!(original.fingerprint(), changed.fingerprint());
    }
    assert_eq!(*original.floats()[0].value(), 0x8000_0000);
}

#[test]
fn opaque_tail_content_and_skipped_double_sided_gi_are_not_forged_into_full_state() {
    let spec = MaterialSpec::default();
    let (first, offsets) = fixtures::material(&spec);
    let mut second = first.clone();
    second[offsets.double_sided_gi] ^= 1;
    second[offsets.tail] ^= 0xff;
    assert_ne!(Sha256::digest(&first), Sha256::digest(&second));
    let a = capture(fixtures::read_material_fixture(&first));
    let b = capture(fixtures::read_material_fixture(&second));
    assert!(a == b);
    assert_eq!(a.fingerprint(), b.fingerprint());
    assert_eq!(a.trailing_bytes(), 4);
    assert_eq!(a.scope(), "saved_prefix_only");
    assert_eq!(
        a.double_sided_gi_status(),
        "not_exposed_by_public_reader_not_admitted"
    );
    let mut longer = first;
    longer.push(0x55);
    let c = capture(fixtures::read_material_fixture(&longer));
    assert_eq!(c.trailing_bytes(), 5);
    assert_ne!(a.fingerprint(), c.fingerprint());
}

#[test]
fn shared_material_property_string_numeric_and_metadata_caps_are_atomic_before_transfer() {
    let plan = validate_material(&fixtures::parsed_material()).unwrap();
    let u = plan.usage;
    for limits in [
        RetainLimits {
            maximum_materials: 1,
            ..RetainLimits::default()
        },
        RetainLimits {
            maximum_properties: u.properties,
            ..RetainLimits::default()
        },
        RetainLimits {
            maximum_string_bytes: u.string_bytes,
            ..RetainLimits::default()
        },
        RetainLimits {
            maximum_numeric_bytes: u.numeric_bytes,
            ..RetainLimits::default()
        },
        RetainLimits {
            maximum_metadata_bytes: u.metadata_bytes,
            ..RetainLimits::default()
        },
    ] {
        let mut shared = RetainBudget::new(limits).unwrap();
        let _first = retain_material(fixtures::parsed_material(), &mut shared).unwrap();
        let before = shared.usage();
        let copies = Cell::new(0);
        assert!(matches!(
            retain_with(fixtures::parsed_material(), &mut shared, |_, _| {
                copies.set(1);
                Ok(())
            }),
            Err(AppearanceError::Budget(_))
        ));
        assert_eq!(copies.get(), 0);
        assert_eq!(shared.usage(), before);
    }
    let mut shared = RetainBudget::default();
    shared.charge_metadata(17, 3).unwrap();
    assert_eq!(shared.usage().metadata_bytes, 17);
    assert_eq!(shared.usage().string_bytes, 3);
    let before = shared.usage();
    assert!(shared.charge_metadata(u64::MAX, 0).is_err());
    assert_eq!(shared.usage(), before);
}

#[test]
fn shared64_texture_occurrences_do_not_become_a_per_material_public_parser_cap() {
    let template = MaterialSpec::default().textures[0].clone();
    let spec = MaterialSpec {
        textures: vec![template; 32],
        ..MaterialSpec::default()
    };
    let mut shared = RetainBudget::default();
    let _a = retain_material(parsed(&spec), &mut shared).unwrap();
    let _b = retain_material(parsed(&spec), &mut shared).unwrap();
    assert_eq!(shared.usage().materials, 2);
    assert_eq!(shared.usage().texture_references, 64);
    let copies = Cell::new(0);
    let before = shared.usage();
    assert!(matches!(
        retain_with(fixtures::parsed_material(), &mut shared, |_, _| {
            copies.set(1);
            Ok(())
        }),
        Err(AppearanceError::Budget(_))
    ));
    assert_eq!(copies.get(), 0);
    assert_eq!(shared.usage(), before);
}

#[test]
fn public_parser_caps_and_post_reader_limits_have_separate_failure_boundaries() {
    let (source, offsets) = fixtures::material(&MaterialSpec::default());
    for limits in [
        MaterialReadLimits {
            maximum_object_bytes: source.len() as u64 - 1,
            ..reader_limits()
        },
        MaterialReadLimits {
            maximum_array_elements: 1,
            ..reader_limits()
        },
        MaterialReadLimits {
            maximum_total_string_bytes: 1,
            ..reader_limits()
        },
    ] {
        let file = fixtures::file(21, -21, &source);
        assert!(read_material(&file, 0, limits).is_err());
    }
    let mut negative = source.clone();
    fixtures::set_u32(&mut negative, offsets.texture_count, u32::MAX);
    assert!(read_material(&fixtures::file(21, -21, &negative), 0, reader_limits()).is_err());
    let spec = MaterialSpec {
        floats: vec![(b"F".to_vec(), 0.0); 513],
        ..empty_spec()
    };
    let bytes = fixtures::material(&spec).0;
    assert!(read_material(&fixtures::file(21, -21, &bytes), 0, reader_limits()).is_err());
    let mut material = fixtures::parsed_material();
    material.name = "x".repeat(1025);
    let copies = Cell::new(0);
    assert!(matches!(
        retain_with(material, &mut RetainBudget::default(), |_, _| {
            copies.set(1);
            Ok(())
        }),
        Err(AppearanceError::Budget(_))
    ));
    assert_eq!(copies.get(), 0);
    assert!(mul(u64::MAX, 4).is_err());
    assert!(add(u64::MAX, 1).is_err());
}
