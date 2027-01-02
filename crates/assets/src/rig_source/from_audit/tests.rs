//! Author-created source values only. These tests do not read an installation,
//! mint original provenance, or provide original geometry/frame/pose evidence.
use super::*;
use crate::cache::SourceFile;
use native_engine::rig::{
    Affine, Influences, Pose, PreparedSkin, RigError, Skeleton, SkinBinding as NativeBinding,
    SkinOutput, SkinPalette,
};
use std::sync::Arc;

const GRAPH: [u8; 32] = [0x53; 32];
const IDENTITY_ROWS: [f32; 16] = [
    1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
];
const ASYMMETRIC_ROWS: [f32; 16] = [
    2., 1., -1., 3., 0., 3., 2., -4., 0., 0., -2., 5., 0., 0., 0., 1.,
];
const TRANSLATED_ROWS: [f32; 16] = [
    1., 0., 0., -1., 0., 1., 0., 2., 0., 0., 1., -3., 0., 0., 0., 1.,
];

fn object(path_id: i64, class_id: i32) -> ObjectIdentity {
    ObjectIdentity {
        serialized_file: "author-created.assets".into(),
        path_id,
        class_id,
        object_bytes: 128,
        object_sha256: [path_id as u8; 32],
    }
}

#[derive(Clone)]
struct Fixture {
    nodes: Vec<SourceNode>,
    bindings: Vec<SourceBinding>,
    sources: Vec<SourceFile>,
}
impl Fixture {
    fn new() -> Self {
        let mut nodes: Vec<_> = (0..4)
            .map(|index| SourceNode {
                transform: object(index + 1, 4),
                owner: object(index + 101, 1),
                parent: (index != 0).then_some(0),
                translation: [0.; 3],
                rotation_xyzw: [0., 0., 0., 1.],
                scale: [1.; 3],
            })
            .collect();
        nodes[0].translation = [10., 20., 30.];
        nodes[0].rotation_xyzw = [0., 0., 1., 0.]; // Exact half-turn about Z.
        nodes[0].scale = [2., 3., -4.];
        nodes[1].translation = [1., 2., 3.]; // Hip sibling of the source rootBone.
        nodes[2].translation = [-2., 1., -1.];
        nodes[3].parent = Some(2);
        nodes[3].translation = [0., 1., 2.];
        let first = SourceBinding {
            renderer: object(301, 137),
            mesh: object(401, 43),
            renderer_node: 0,
            root_bone_node: 2,
            // Head before Hip: neither traversal order nor rootBone slot zero.
            palette_nodes: vec![3, 1],
            bind_rows: vec![ASYMMETRIC_ROWS, TRANSLATED_ROWS],
        };
        let second = SourceBinding {
            renderer: object(302, 137),
            mesh: object(402, 43),
            renderer_node: 2,
            root_bone_node: 2,
            palette_nodes: vec![1, 3],
            bind_rows: vec![TRANSLATED_ROWS, IDENTITY_ROWS],
        };
        Self {
            nodes,
            bindings: vec![first, second],
            sources: vec![SourceFile {
                path: "author-created/source.assets".into(),
                bytes: 4096,
                sha256: "12".repeat(32),
            }],
        }
    }

    fn generation(&self) -> Result<[u8; 32]> {
        generation(
            &GRAPH,
            &self.nodes,
            &self.bindings,
            &rig_matrix_layout::synthetic_proof(),
            &self.sources,
        )
    }

    fn snapshot(&self) -> SourceRig {
        SourceRig {
            graph_generation: GRAPH,
            content_generation: self.generation().unwrap(),
            nodes: self.nodes.clone(),
            bindings: self.bindings.clone(),
        }
    }
}

fn layout() -> LayoutEvidence {
    LayoutEvidence {
        unity_version: "2022.3.62f3",
        serialized_version: 22,
        endianness: 0,
        target_platform: 19,
        class_id: 43,
        old_type_hash_hex: "c18fd529f71dbfc0f9b3cdbfb98ea7cd",
        object_byte_start: 1024,
        is_stripped_type: false,
        script_type_index: -1,
        type_tree_enabled: false,
    }
}

fn native_defaults(source: &SourceRig) -> std::result::Result<Vec<Affine>, RigError> {
    source
        .nodes()
        .iter()
        .map(|node| Affine::from_trs(node.translation, node.rotation_xyzw, node.scale)?.reflect_z())
        .collect()
}

// Test-only interoperability construction, not a production source-frame loader.
fn native_fixture(source: &SourceRig) -> (Arc<Skeleton>, Pose, Arc<NativeBinding>) {
    let parents: Vec<_> = source.nodes().iter().map(|node| node.parent).collect();
    let skeleton = Skeleton::new(&parents).unwrap();
    let mut pose = Pose::new(skeleton.clone()).unwrap();
    pose.evaluate(&native_defaults(source).unwrap(), Affine::IDENTITY)
        .unwrap();
    let source_binding = &source.bindings()[0];
    let binds: Vec<_> = source_binding
        .bind_rows
        .iter()
        .map(|&rows| Affine::from_rows(rows).unwrap().reflect_z().unwrap())
        .collect();
    let binding = NativeBinding::new(
        skeleton.clone(),
        source_binding.renderer_node,
        &source_binding.palette_nodes,
        &binds,
    )
    .unwrap();
    (skeleton, pose, binding)
}

#[test]
fn canonical_digest_refuses_ambiguous_or_oversized_source_identity() {
    let mut expected = [0; 32];
    expected[..4].copy_from_slice(&[0x00, 0x01, 0x80, 0xff]);
    let encoded = format!("000180ff{}", "00".repeat(28));
    assert_eq!(digest(&encoded).unwrap(), expected);
    for bad in [
        "".to_owned(),
        "0".repeat(63),
        "0".repeat(65),
        "AB".repeat(32),
        "gg".repeat(32),
    ] {
        assert!(digest(&bad).is_err());
    }
    let valid = CharacterIdentity {
        serialized_file: "fixture.assets".into(),
        path_id: "-23".into(),
        class_id: 43,
        object_bytes: 128,
        object_sha256: "12".repeat(32),
    };
    assert_eq!(identity(&valid, 43).unwrap().path_id, -23);
    for field in 0..5 {
        let mut bad = valid.clone();
        match field {
            0 => bad.path_id = "-023".into(),
            1 => bad.path_id = "0".into(),
            2 => bad.serialized_file = "x".repeat(1025),
            3 => bad.object_bytes = 4 * 1024 * 1024 + 1,
            _ => bad.class_id = 4,
        }
        assert!(identity(&bad, 43).is_err(), "identity field {field}");
    }
}

#[test]
fn source_narrowing_preserves_signed_zero_and_refuses_lossy_or_nonfinite_values() {
    for bits in [
        0x0000_0000,
        0x8000_0000,
        0x0000_0001,
        0x0080_0000,
        0x3f80_0001,
        0xff7f_ffff,
    ] {
        let widened = f64::from(f32::from_bits(bits));
        assert_eq!(exact_f32(widened).unwrap().to_bits(), bits);
    }
    for value in [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MAX,
        1e-300,
        1.0 + 2_f64.powi(-40),
    ] {
        assert!(
            exact_f32(value).is_err(),
            "accepted lossy/nonfinite {value}"
        );
    }
}

#[test]
fn exact_layout_context_is_required_instead_of_a_flat_matrix_label() {
    assert!(matching_layout(&layout()));
    let changes: [fn(&mut LayoutEvidence); 9] = [
        |value| value.unity_version = "2022.3.63f1",
        |value| value.serialized_version = 21,
        |value| value.endianness = 1,
        |value| value.target_platform = 0,
        |value| value.class_id = 137,
        |value| value.old_type_hash_hex = "00000000000000000000000000000000",
        |value| value.is_stripped_type = true,
        |value| value.script_type_index = 0,
        |value| value.object_byte_start += 1,
    ];
    for (field, change) in changes.into_iter().enumerate() {
        let mut bad = layout();
        change(&mut bad);
        assert!(
            !matching_layout(&bad),
            "accepted altered context field {field}"
        );
    }
}

#[test]
fn affine_admission_preserves_shear_and_rejects_nonaffine_singular_or_unsafe_values() {
    validate_affine(ASYMMETRIC_ROWS).unwrap();
    let mut signed_bottom = ASYMMETRIC_ROWS;
    signed_bottom[12] = -0.0;
    validate_affine(signed_bottom).unwrap();
    for field in 0..6 {
        let mut bad = IDENTITY_ROWS;
        match field {
            0 => bad[12] = f32::MIN_POSITIVE,
            1 => bad[15] = 1.0 + f32::EPSILON,
            2 => bad[0] = 0.0,
            3 => bad[3] = f32::NAN,
            4 => bad[5] = f32::INFINITY,
            _ => bad[0] = f32::from_bits(1), // Inverse cannot remain finite f32.
        }
        assert!(
            validate_affine(bad).is_err(),
            "accepted matrix fault {field}"
        );
    }
}

#[test]
fn authored_bind_requires_verified_flat_f32_storage_and_preserves_every_row_bit() {
    let mut rows = ASYMMETRIC_ROWS;
    rows[4] = -0.0;
    let authored = BindPose {
        values: rows.map(f64::from),
        storage: BindPoseStorage::CoreFlatSerializedOrder,
        source_width_mask: 1,
        nonsingular: true,
        determinant: Some(-12.0),
    };
    assert_eq!(
        authored_bind_rows(&authored).unwrap().map(f32::to_bits),
        rows.map(f32::to_bits)
    );
    for field in 0..8 {
        let mut bad = authored.clone();
        match field {
            0 => bad.storage = BindPoseStorage::TypeTreeNamedE00RowMajor,
            1 => bad.source_width_mask = 0,
            2 => bad.source_width_mask = 2,
            3 => bad.source_width_mask = 3,
            4 => bad.nonsingular = false,
            5 => bad.values[3] = 1.0 + 2_f64.powi(-40),
            6 => bad.values[12] = f64::from(f32::MIN_POSITIVE),
            _ => bad.values[0] = f64::NAN,
        }
        assert!(
            authored_bind_rows(&bad).is_err(),
            "accepted bind evidence fault {field}"
        );
    }
}

#[test]
fn bind_only_revision_changes_content_generation_without_changing_graph() {
    let fixture = Fixture::new();
    let first = fixture.snapshot();
    let mut changed = fixture.clone();
    changed.bindings[0].bind_rows[0][3] += 1.0;
    let second = changed.snapshot();
    assert_eq!(first.graph_generation(), second.graph_generation());
    assert_ne!(first.content_generation(), second.content_generation());
    assert_eq!(fixture.generation().unwrap(), fixture.generation().unwrap());
}

#[test]
fn generation_covers_palette_root_mesh_identity_and_raw_float_bits() {
    let baseline = Fixture::new();
    let expected = baseline.generation().unwrap();
    for field in 0..8 {
        let mut changed = baseline.clone();
        match field {
            0 => changed.bindings[0].palette_nodes.swap(0, 1),
            1 => changed.bindings[0].root_bone_node = 1,
            2 => changed.bindings[0].mesh.object_sha256[0] ^= 1,
            3 => changed.bindings[1].renderer.object_sha256[0] ^= 1,
            4 => changed.nodes[0].transform.object_sha256[0] ^= 1,
            5 => changed.nodes[1].rotation_xyzw[0] = -0.0,
            6 => changed.bindings[0].bind_rows[0][4] = -0.0,
            _ => changed.sources[0].bytes += 1,
        }
        assert_ne!(
            expected,
            changed.generation().unwrap(),
            "unbound content field {field}"
        );
    }
}

#[test]
fn generation_frames_source_strings_and_checks_manifest_caps() {
    let mut first = Fixture::new();
    let entry = |path: &str| SourceFile {
        path: path.into(),
        bytes: 1,
        sha256: "12".repeat(32),
    };
    first.sources = vec![entry("ab"), entry("c")];
    let mut second = first.clone();
    second.sources = vec![entry("a"), entry("bc")];
    assert_ne!(first.generation().unwrap(), second.generation().unwrap());
    first.sources = vec![entry("x"); 17];
    assert!(first.generation().is_err());
    first.sources = vec![entry(&"x".repeat(1025))];
    assert!(first.generation().is_err());
    first.sources = vec![entry("x")];
    first.sources[0].sha256 = "f".repeat(63);
    assert!(first.generation().is_err());
}

#[test]
fn retained_snapshot_is_unchanged_after_author_input_mutation() {
    let mut fixture = Fixture::new();
    let retained = fixture.snapshot();
    let generation = *retained.content_generation();
    fixture.nodes[0].translation[0] = 999.;
    fixture.bindings[0].palette_nodes.reverse();
    fixture.bindings[0].bind_rows[0][3] = 999.;
    fixture.sources.clear();
    assert_eq!(*retained.content_generation(), generation);
    assert_eq!(retained.nodes()[0].translation, [10., 20., 30.]);
    assert_eq!(retained.bindings()[0].palette_nodes, [3, 1]);
    assert_eq!(retained.bindings()[0].bind_rows[0], ASYMMETRIC_ROWS);
    assert_eq!(retained.bindings()[0].root_bone_node, 2);
}

#[test]
fn asymmetric_rows_and_single_reflection_match_independent_hand_coordinates() {
    // Source M*[1,2,3,1] = [4,8,-1,1]. Reflecting once gives [4,8,1].
    let source = Affine::from_rows(ASYMMETRIC_ROWS).unwrap();
    let native = source.reflect_z().unwrap();
    assert_eq!(native.transform_point([1., 2., -3.]).unwrap(), [4., 8., 1.]);
    assert_eq!(
        source.transform_point([1., 2., -3.]).unwrap(),
        [10., -4., 11.]
    );
    assert_eq!(
        native
            .reflect_z()
            .unwrap()
            .transform_point([1., 2., -3.])
            .unwrap(),
        [10., -4., 11.]
    );
    assert!(Affine::from_cols(ASYMMETRIC_ROWS).is_err()); // Transpose is non-affine.
}

#[test]
fn source_defaults_bind_order_and_explicit_frame_interoperate_with_native_engine() {
    let source = Fixture::new().snapshot();
    let (_, pose, binding) = native_fixture(&source);
    assert_eq!(
        pose.world(1).unwrap().transform_point([0.; 3]).unwrap(),
        [8., 14., -18.]
    );
    assert_eq!(
        pose.world(3).unwrap().transform_point([0.; 3]).unwrap(),
        [14., 14., -26.]
    );
    assert_eq!(source.bindings()[0].palette_nodes, [3, 1]);
    assert_eq!(source.nodes()[1].parent, Some(0)); // Hip is outside node2 subtree.
    let mut palette = SkinPalette::new(binding.clone()).unwrap();
    assert!(matches!(palette.matrices(), Err(RigError::NotEvaluated)));
    // This controlled native frame is deliberately NOT inferred from node0.
    let renderer = Affine::from_trs([3., -2., 5.], [0., 0., 0., 1.], [1.; 3]).unwrap();
    palette.update_with_renderer(&pose, renderer).unwrap();
    let point = [1., 2., -3.]; // Author-created geometry, never original positions.
    // Slot0: C*B0*C, node3 world, then renderer inverse => [3,-8,-35].
    // Slot1: C*B1*C, node1 world, then renderer inverse => [5,4,-23].
    assert_eq!(
        palette.matrices().unwrap()[0]
            .transform_point(point)
            .unwrap(),
        [3., -8., -35.]
    );
    assert_eq!(
        palette.matrices().unwrap()[1]
            .transform_point(point)
            .unwrap(),
        [5., 4., -23.]
    );
    let mesh = PreparedSkin::new(
        binding,
        &[point],
        &[Influences {
            indices: [0, 1, u16::MAX, u16::MAX],
            weights: [0.25, 0.75, 0.0, -0.0],
        }],
    )
    .unwrap();
    let mut output = SkinOutput::new(&mesh).unwrap();
    mesh.deform_serial(&palette, &mut output).unwrap();
    assert_eq!(output.positions().unwrap(), &[[4.5, 1., -26.]]);
}

#[test]
fn identical_source_content_still_constructs_distinct_native_generations() {
    let source = Fixture::new().snapshot();
    let (one, pose_one, binding_one) = native_fixture(&source);
    let (two, pose_two, binding_two) = native_fixture(&source);
    assert!(!Arc::ptr_eq(&one, &two));
    let mut palette = SkinPalette::new(binding_one.clone()).unwrap();
    palette
        .update_with_renderer(&pose_one, Affine::IDENTITY)
        .unwrap();
    let before: Vec<_> = palette
        .matrices()
        .unwrap()
        .iter()
        .map(|matrix| matrix.to_cols())
        .collect();
    assert_eq!(
        palette.update_with_renderer(&pose_two, Affine::IDENTITY),
        Err(RigError::DifferentSkeleton)
    );
    assert_eq!(
        palette
            .matrices()
            .unwrap()
            .iter()
            .map(|matrix| matrix.to_cols())
            .collect::<Vec<_>>(),
        before
    );
    let mesh = PreparedSkin::new(
        binding_two,
        &[[1., 0., 0.]],
        &[Influences {
            indices: [0; 4],
            weights: [1., 0., 0., 0.],
        }],
    )
    .unwrap();
    let mut output = SkinOutput::new(&mesh).unwrap();
    assert_eq!(
        mesh.deform_serial(&palette, &mut output),
        Err(RigError::DifferentBinding)
    );
    assert!(matches!(output.positions(), Err(RigError::NotEvaluated)));
}

#[test]
fn native_diagnostic_conversion_refuses_nonunit_quaternions_without_repair() {
    unit_rotation(&[0., 0., 1., 0.]).unwrap();
    for rotation in [
        [0.; 4],
        [0., 0., 0., 2.],
        [f32::NAN, 0., 0., 1.],
        [0., f32::INFINITY, 0., 1.],
    ] {
        assert!(unit_rotation(&rotation).is_err());
    }
    let mut fixture = Fixture::new();
    fixture.nodes[1].rotation_xyzw = [0., 0., 0., 2.];
    let source = fixture.snapshot();
    assert!(matches!(
        native_defaults(&source),
        Err(RigError::Invalid("nonunit quaternion"))
    ));
    assert_eq!(source.nodes()[1].rotation_xyzw, [0., 0., 0., 2.]);
}
