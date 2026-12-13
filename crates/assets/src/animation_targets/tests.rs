use super::{NodeIdentity, TargetError, TrackChannel, TrackTarget, bind};
use crate::{
    cache::character::{
        CacheInput, DeclaredProvenance, ManifestInput, NodeInput, PositionOnlyCharacterCache,
        SkinInput, SubmeshInput,
    },
    rig_source::ObjectIdentity,
};
use native_engine::rig::{Affine, Pose, Skeleton, SkinBinding, SkinPalette};

const ONE: u32 = 1.0_f32.to_bits();
const IDENTITY_ROWS: [u32; 16] = [ONE, 0, 0, 0, 0, ONE, 0, 0, 0, 0, ONE, 0, 0, 0, 0, ONE];
const ANCESTOR: usize = 4;
const CHANNELS: [TrackChannel; 6] = [
    TrackChannel::Rx,
    TrackChannel::Ry,
    TrackChannel::Rz,
    TrackChannel::Tx,
    TrackChannel::Ty,
    TrackChannel::Tz,
];

fn object(path_id: i64, class_id: i32) -> ObjectIdentity {
    ObjectIdentity {
        serialized_file: "targets-fixture.assets".into(),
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
            translation_bits: [0; 3],
            rotation_bits: [0, 0, 0, ONE],
            scale_bits: [ONE; 3],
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
            path: "fixtures/targets-fixture.assets".into(),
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

fn track(
    cache: &PositionOnlyCharacterCache,
    index: usize,
    channel: TrackChannel,
) -> TrackTarget<'_> {
    let nodes = &cache.data().nodes;
    let node = &nodes[index];
    TrackTarget {
        node: keys(node),
        parent: node.parent.map(|parent| keys(&nodes[parent as usize])),
        channel,
    }
}

fn reject(cache: &PositionOnlyCharacterCache, tracks: &[TrackTarget<'_>], expected: TargetError) {
    assert_eq!(
        bind(cache, *cache.generation(), tracks).err(),
        Some(expected)
    );
}

#[test]
fn copied_keys_join_by_value_and_all_six_channels_can_target_the_same_node() {
    let cache = cache(7);
    let cloned = cache.data().nodes[2].clone();
    let cloned_parent = cache.data().nodes[ANCESTOR].clone();
    let tracks = CHANNELS.map(|channel| TrackTarget {
        node: keys(&cloned),
        parent: Some(keys(&cloned_parent)),
        channel,
    });

    let bound = bind(&cache, *cache.generation(), &tracks).unwrap();
    assert_eq!(bound.nodes(), &[2; 6]);
    assert!(std::ptr::eq(bound.generation(), cache.generation()));
}

#[test]
fn both_palettes_can_be_reversed_without_reordering_the_resolved_tracks() {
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
    }

    let tracks = [
        track(&original, 3, TrackChannel::Ry),
        track(&original, 2, TrackChannel::Ry),
        track(&original, 1, TrackChannel::Tx),
        track(&original, 3, TrackChannel::Tz),
    ];
    for cache in [&original, &permuted] {
        let bound = bind(cache, *cache.generation(), &tracks).unwrap();
        assert_eq!(bound.nodes(), &[3, 2, 1, 3]);
    }
    assert_eq!(
        bind(&permuted, *original.generation(), &tracks).err(),
        Some(TargetError::GenerationMismatch)
    );
}

#[test]
fn a_bound_ancestor_outside_both_palettes_moves_their_descendants() {
    let cache = cache(7);
    let bound = bind(
        &cache,
        *cache.generation(),
        &[track(&cache, ANCESTOR, TrackChannel::Tx)],
    )
    .unwrap();
    assert_eq!(bound.nodes(), &[4]);

    let parents: Vec<_> = cache
        .data()
        .nodes
        .iter()
        .map(|node| node.parent.map(|parent| parent as usize))
        .collect();
    let skeleton = Skeleton::new(&parents).unwrap();
    let mut pose = Pose::new(skeleton.clone()).unwrap();
    let mut local = [Affine::IDENTITY; 7];
    local[usize::from(bound.nodes()[0])] =
        Affine::from_trs([2., 0., 0.], [0., 0., 0., 1.], [1.; 3]).unwrap();
    pose.evaluate(&local, Affine::IDENTITY).unwrap();

    for skin in &cache.data().skins {
        let nodes: Vec<_> = skin
            .palette_nodes
            .iter()
            .map(|&node| node as usize)
            .collect();
        assert!(!nodes.contains(&ANCESTOR));
        let binding = SkinBinding::new(
            skeleton.clone(),
            skin.renderer_node as usize,
            &nodes,
            &[Affine::IDENTITY; 2],
        )
        .unwrap();
        let mut palette = SkinPalette::new(binding).unwrap();
        palette.update(&pose).unwrap();
        for matrix in palette.matrices().unwrap() {
            assert_eq!(matrix.transform_point([1., 2., 3.]).unwrap(), [3., 2., 3.]);
        }
    }
}

const IDENTITY_EDITS: [fn(&mut ObjectIdentity); 5] = [
    |key| key.serialized_file = "other-fixture.assets".into(),
    |key| key.path_id = i64::MAX,
    |key| key.class_id += 1,
    |key| key.object_bytes += 1,
    |key| key.object_sha256[31] ^= 1,
];

#[test]
fn each_field_of_both_node_keys_is_required() {
    let cache = cache(7);
    let valid = track(&cache, 3, TrackChannel::Rz);
    for edit in IDENTITY_EDITS {
        let mut transform = valid.node.transform.clone();
        edit(&mut transform);
        let mut bad = valid;
        bad.node.transform = &transform;
        reject(&cache, &[bad], TargetError::TransformNotFound { track: 0 });

        let mut owner = valid.node.owner.clone();
        edit(&mut owner);
        let mut bad = valid;
        bad.node.owner = &owner;
        reject(&cache, &[bad], TargetError::OwnerMismatch { track: 0 });
    }
}

#[test]
fn each_field_of_both_parent_keys_is_required() {
    let cache = cache(7);
    let valid = track(&cache, 3, TrackChannel::Rz);
    let parent = valid.parent.unwrap();
    for edit in IDENTITY_EDITS {
        let mut transform = parent.transform.clone();
        edit(&mut transform);
        let mut bad = valid;
        bad.parent = Some(NodeIdentity {
            transform: &transform,
            ..parent
        });
        reject(&cache, &[bad], TargetError::ParentMismatch { track: 0 });

        let mut owner = parent.owner.clone();
        edit(&mut owner);
        let mut bad = valid;
        bad.parent = Some(NodeIdentity {
            owner: &owner,
            ..parent
        });
        reject(&cache, &[bad], TargetError::ParentMismatch { track: 0 });
    }
}

#[test]
fn a_valid_key_for_an_unrelated_object_cannot_complete_a_join() {
    let cache = cache(7);
    let nodes = &cache.data().nodes;
    let valid = track(&cache, 3, TrackChannel::Rx);

    let mut bad = valid;
    bad.node.owner = &nodes[2].owner;
    reject(&cache, &[bad], TargetError::OwnerMismatch { track: 0 });

    let mut bad = valid;
    bad.parent = Some(keys(&nodes[2]));
    reject(&cache, &[bad], TargetError::ParentMismatch { track: 0 });

    let mut bad = valid;
    bad.parent = Some(NodeIdentity {
        transform: &nodes[1].transform,
        owner: &nodes[2].owner,
    });
    reject(&cache, &[bad], TargetError::ParentMismatch { track: 0 });

    let mut bad = valid;
    bad.parent = None;
    reject(&cache, &[bad], TargetError::ParentMismatch { track: 0 });
}

#[test]
fn a_root_is_rejected_with_or_without_a_claimed_parent() {
    let cache = cache(7);
    let mut root = track(&cache, 0, TrackChannel::Tx);
    reject(&cache, &[root], TargetError::RootTarget { track: 0 });
    root.parent = Some(keys(&cache.data().nodes[2]));
    reject(&cache, &[root], TargetError::RootTarget { track: 0 });
}

#[test]
fn a_duplicate_channel_at_one_node_is_rejected() {
    let cache = cache(7);
    let first = track(&cache, 2, TrackChannel::Rx);
    let other_channel = track(&cache, 2, TrackChannel::Rz);
    let other_node = track(&cache, 3, TrackChannel::Rx);
    reject(
        &cache,
        &[first, other_channel, other_node, first],
        TargetError::DuplicateChannel {
            track: 3,
            node: 2,
            channel: TrackChannel::Rx,
        },
    );
}

#[test]
fn track_count_requires_one_through_sixty_four() {
    let cache = cache(66);
    reject(&cache, &[], TargetError::TrackCount { received: 0 });
    let tracks: Vec<_> = (1..=65)
        .rev()
        .map(|index| track(&cache, index, TrackChannel::Ty))
        .collect();

    let one = bind(&cache, *cache.generation(), &tracks[..1]).unwrap();
    assert_eq!(one.nodes(), &[65]);
    let full = bind(&cache, *cache.generation(), &tracks[..64]).unwrap();
    let expected: Vec<u8> = (2..=65).rev().collect();
    assert_eq!(full.nodes(), expected.as_slice());
    reject(&cache, &tracks, TargetError::TrackCount { received: 65 });
}

#[test]
fn an_error_on_the_last_track_returns_only_that_error() {
    let cache = cache(65);
    let mut tracks: Vec<_> = (1..=64)
        .map(|index| track(&cache, index, TrackChannel::Tz))
        .collect();
    tracks[63].parent = Some(keys(&cache.data().nodes[ANCESTOR]));
    reject(&cache, &tracks, TargetError::ParentMismatch { track: 63 });

    tracks[63] = track(&cache, 64, TrackChannel::Tz);
    let resolved = bind(&cache, *cache.generation(), &tracks).unwrap();
    assert_eq!(resolved.nodes().len(), 64);
    assert_eq!(resolved.nodes()[63], 64);
}

#[test]
fn the_last_admitted_node_index_fits_in_a_clip_target() {
    let cache = cache(256);
    let tracks = [track(&cache, 255, TrackChannel::Ty)];
    let resolved = bind(&cache, *cache.generation(), &tracks).unwrap();
    assert_eq!(resolved.nodes(), &[u8::MAX]);

    let refused = PositionOnlyCharacterCache::try_new(cache_input(257));
    assert!(
        refused
            .err()
            .unwrap()
            .contains("Invalid character cache top-level counts")
    );
}

#[test]
fn ambiguous_transform_and_owner_addresses_fail_cache_admission() {
    for selector in [
        (|node: &mut NodeInput| -> &mut ObjectIdentity { &mut node.transform })
            as fn(&mut NodeInput) -> &mut ObjectIdentity,
        |node: &mut NodeInput| -> &mut ObjectIdentity { &mut node.owner },
    ] {
        for changed_size in [false, true] {
            let mut input = cache_input(7);
            let duplicate = selector(&mut input.nodes[1]).clone();
            let target = selector(&mut input.nodes[2]);
            *target = duplicate;
            if changed_size {
                target.object_bytes += 1;
            }
            let refused = PositionOnlyCharacterCache::try_new(input);
            assert!(
                refused
                    .err()
                    .unwrap()
                    .contains("Duplicate character graph role identity")
            );
        }
    }
}
