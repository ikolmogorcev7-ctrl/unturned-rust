use super::{JointGroup, JointGroupKind, JointTargetError, bind};
use crate::{
    animation_targets::{NodeIdentity, TargetError},
    cache::character::{
        CacheInput, DeclaredProvenance, ManifestInput, NodeInput, PositionOnlyCharacterCache,
        SkinInput, SubmeshInput,
    },
    rig_source::ObjectIdentity,
};

const ONE: u32 = 1.0_f32.to_bits();
const IDENTITY_ROWS: [u32; 16] = [ONE, 0, 0, 0, 0, ONE, 0, 0, 0, 0, ONE, 0, 0, 0, 0, ONE];
const ANCESTOR: usize = 4;
const GROUP_KINDS: [JointGroupKind; 3] = [
    JointGroupKind::RotationXyzw,
    JointGroupKind::TranslationXyz,
    JointGroupKind::ScaleXyz,
];

fn object(path_id: i64, class_id: i32) -> ObjectIdentity {
    ObjectIdentity {
        serialized_file: "joint-fixture.assets".into(),
        path_id,
        class_id,
        object_bytes: 64,
        object_sha256: [0x93; 32],
    }
}

fn cache_input(node_count: usize) -> CacheInput {
    let nodes = (0..node_count)
        .map(|ordinal| NodeInput {
            transform: object(-1 - ordinal as i64, 4),
            owner: object(1000 + ordinal as i64, 1),
            parent: match ordinal {
                0 => None,
                1 | 2 => Some(ANCESTOR as u32),
                3 => Some(1),
                _ => Some(0),
            },
            translation_bits: [ordinal as f32 * 0.25, -0.0, -3.25].map(f32::to_bits),
            rotation_bits: [-0.0, 0.6, 0.0, -0.8].map(f32::to_bits),
            scale_bits: [2.0, -0.75, 1.5].map(f32::to_bits),
        })
        .collect();
    let skins = [[1, 3], [2, 1]]
        .into_iter()
        .enumerate()
        .map(|(ordinal, palette)| SkinInput {
            renderer: object(2000 + ordinal as i64, 137),
            mesh: object(3000 + ordinal as i64, 43),
            renderer_node: 5 + ordinal as u32,
            root_bone_node: ANCESTOR as u32,
            palette_nodes: palette.to_vec(),
            bind_rows_bits: vec![IDENTITY_ROWS; 2],
            positions_bits: vec![[0; 3], [ONE, 0, 0], [0, ONE, 0]],
            influence_dimension: 2,
            weight_bits: [ONE, 0].repeat(3),
            palette_slots: [0, 1].repeat(3),
            source_index_count: 3,
            triangle_indices: vec![0, 1, 2],
            submeshes: vec![SubmeshInput {
                ordinal: 0,
                output_start: 0,
                output_count: 3,
                first_byte: 0,
                index_count: 3,
                topology: 0,
                base_vertex: 0,
                first_vertex: 0,
                vertex_count: 3,
            }],
        })
        .collect();
    CacheInput {
        provenance: DeclaredProvenance {
            rig_content: [1; 32],
            graph: [2; 32],
            geometry: [3; 32],
        },
        sources: vec![ManifestInput {
            path: "fixtures/joint-fixture.assets".into(),
            bytes: 65_536,
            sha256: [4; 32],
        }],
        nodes,
        skins,
    }
}

fn cache(node_count: usize) -> PositionOnlyCharacterCache {
    PositionOnlyCharacterCache::try_new(cache_input(node_count)).unwrap()
}

fn keys(node: &NodeInput) -> NodeIdentity<'_> {
    NodeIdentity {
        transform: &node.transform,
        owner: &node.owner,
    }
}

fn group(cache: &PositionOnlyCharacterCache, index: usize, kind: JointGroupKind) -> JointGroup<'_> {
    let nodes = &cache.data().nodes;
    let node = &nodes[index];
    JointGroup {
        node: keys(node),
        parent: node.parent.map(|parent| keys(&nodes[parent as usize])),
        kind,
    }
}

#[test]
fn three_group_kinds_bind_once_each_and_borrow_the_exact_local_bits() {
    let cache = cache(7);
    let bound = {
        let cloned_node = cache.data().nodes[2].clone();
        let cloned_parent = cache.data().nodes[ANCESTOR].clone();
        let groups = GROUP_KINDS.map(|kind| JointGroup {
            node: keys(&cloned_node),
            parent: Some(keys(&cloned_parent)),
            kind,
        });
        bind(&cache, *cache.generation(), &groups).unwrap()
    };

    assert_eq!(bound.group_count(), 3);
    assert!(std::ptr::eq(bound.generation(), cache.generation()));
    for index in 0..3 {
        let target = bound.get(index).unwrap();
        assert_eq!(target.node, 2);
        assert!(std::ptr::eq(target.local, &cache.data().nodes[2]));
        assert_eq!(
            target.local.translation_bits,
            [0.5, -0.0, -3.25].map(f32::to_bits)
        );
        assert_eq!(
            target.local.rotation_bits,
            [-0.0, 0.6, 0.0, -0.8].map(f32::to_bits)
        );
        assert_eq!(target.local.scale_bits, [2.0, -0.75, 1.5].map(f32::to_bits));
    }
    assert!(bound.get(3).is_none());
    assert!(bound.get(usize::MAX).is_none());
}

#[test]
fn reversed_palettes_keep_group_order_and_use_the_new_cache_generation() {
    let original = cache(7);
    let mut permuted = cache_input(7);
    for skin in &mut permuted.skins {
        skin.palette_nodes.reverse();
        skin.bind_rows_bits.reverse();
        for slot in &mut skin.palette_slots {
            *slot = 1 - *slot;
        }
    }
    let permuted = PositionOnlyCharacterCache::try_new(permuted).unwrap();
    assert_ne!(original.generation(), permuted.generation());
    for (before, after) in original.data().skins.iter().zip(&permuted.data().skins) {
        assert!(before.palette_nodes.iter().rev().eq(&after.palette_nodes));
        assert!(!after.palette_nodes.contains(&(ANCESTOR as u32)));
    }

    let groups = [
        group(&original, 3, JointGroupKind::ScaleXyz),
        group(&original, 4, JointGroupKind::RotationXyzw),
        group(&original, 2, JointGroupKind::ScaleXyz),
        group(&original, 3, JointGroupKind::TranslationXyz),
        group(&original, 1, JointGroupKind::RotationXyzw),
    ];
    for cache in [&original, &permuted] {
        let bound = bind(cache, *cache.generation(), &groups).unwrap();
        assert_eq!(bound.group_count(), groups.len());
        for (index, node) in [3_u8, 4, 2, 3, 1].into_iter().enumerate() {
            let target = bound.get(index).unwrap();
            assert_eq!(target.node, node);
            assert!(std::ptr::eq(
                target.local,
                &cache.data().nodes[usize::from(node)]
            ));
        }
    }
    assert_eq!(
        bind(&permuted, *original.generation(), &groups).err(),
        Some(JointTargetError::Target(TargetError::GenerationMismatch))
    );
}

#[test]
fn repeating_each_group_kind_is_rejected_only_on_the_same_node() {
    let cache = cache(7);
    for (index, kind) in GROUP_KINDS.into_iter().enumerate() {
        let first = group(&cache, 3, kind);
        let another_kind = group(&cache, 3, GROUP_KINDS[(index + 1) % GROUP_KINDS.len()]);
        let another_node = group(&cache, 2, kind);
        let groups = [first, another_kind, another_node, first];
        let accepted = bind(&cache, *cache.generation(), &groups[..3]).unwrap();
        assert_eq!(accepted.group_count(), 3);
        assert_eq!(
            bind(&cache, *cache.generation(), &groups).err(),
            Some(JointTargetError::DuplicateGroup {
                group: 3,
                node: 3,
                kind,
            })
        );
    }
}

#[test]
fn conflicting_identity_parent_and_root_fail_through_the_shared_binding() {
    let cache = cache(7);
    let nodes = &cache.data().nodes;
    let valid = group(&cache, 3, JointGroupKind::ScaleXyz);
    let mut altered_transform = valid.node.transform.clone();
    altered_transform.object_sha256[31] ^= 1;
    let cases = [
        (
            JointGroup {
                node: NodeIdentity {
                    transform: &altered_transform,
                    ..valid.node
                },
                ..valid
            },
            TargetError::TransformNotFound { track: 0 },
        ),
        (
            JointGroup {
                node: NodeIdentity {
                    owner: &nodes[2].owner,
                    ..valid.node
                },
                ..valid
            },
            TargetError::OwnerMismatch { track: 0 },
        ),
        (
            JointGroup {
                parent: Some(keys(&nodes[2])),
                ..valid
            },
            TargetError::ParentMismatch { track: 0 },
        ),
        (
            JointGroup {
                parent: Some(NodeIdentity {
                    transform: &nodes[1].transform,
                    owner: &nodes[2].owner,
                }),
                ..valid
            },
            TargetError::ParentMismatch { track: 0 },
        ),
        (
            JointGroup {
                parent: None,
                ..valid
            },
            TargetError::ParentMismatch { track: 0 },
        ),
        (
            group(&cache, 0, JointGroupKind::RotationXyzw),
            TargetError::RootTarget { track: 0 },
        ),
    ];
    for (invalid, expected) in cases {
        assert_eq!(
            bind(&cache, *cache.generation(), &[invalid]).err(),
            Some(JointTargetError::Target(expected))
        );
    }
}

#[test]
fn group_count_requires_one_through_sixty_four() {
    let cache = cache(66);
    assert_eq!(
        bind(&cache, *cache.generation(), &[]).err(),
        Some(JointTargetError::GroupCount { received: 0 })
    );
    let groups: Vec<_> = (1..=65)
        .rev()
        .map(|index| group(&cache, index, JointGroupKind::RotationXyzw))
        .collect();

    let one = bind(&cache, *cache.generation(), &groups[..1]).unwrap();
    assert_eq!(one.get(0).unwrap().node, 65);
    let full = bind(&cache, *cache.generation(), &groups[..64]).unwrap();
    assert_eq!(full.group_count(), 64);
    for (index, node) in (2_u8..=65).rev().enumerate() {
        assert_eq!(full.get(index).unwrap().node, node);
    }
    assert!(full.get(64).is_none());
    assert_eq!(
        bind(&cache, *cache.generation(), &groups).err(),
        Some(JointTargetError::GroupCount { received: 65 })
    );
}

#[test]
fn a_wrong_parent_in_the_last_group_rejects_the_batch_and_a_retry_succeeds() {
    let cache = cache(65);
    let mut groups: Vec<_> = (1..=64)
        .map(|index| group(&cache, index, JointGroupKind::TranslationXyz))
        .collect();
    let valid_last = groups[63];
    groups[63].parent = Some(keys(&cache.data().nodes[ANCESTOR]));

    assert_eq!(
        bind(&cache, *cache.generation(), &groups).err(),
        Some(JointTargetError::Target(TargetError::ParentMismatch {
            track: 63,
        }))
    );
    groups[63] = valid_last;
    let bound = bind(&cache, *cache.generation(), &groups).unwrap();
    assert_eq!(bound.group_count(), 64);
    let last = bound.get(63).unwrap();
    assert_eq!(last.node, 64);
    assert!(std::ptr::eq(last.local, &cache.data().nodes[64]));
}
