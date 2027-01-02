use super::GestureMask;

// Authored tree in cache order. Neither parents nor siblings are contiguous.
const PARENTS: [Option<u32>; 17] = [
    Some(8),  //  0 right finger
    Some(7),  //  1 pelvis
    Some(13), //  2 left foot
    Some(11), //  3 skull
    Some(11), //  4 right shoulder
    Some(10), //  5 left hand
    Some(9),  //  6 right foot
    None,     //  7 root
    Some(15), //  8 right hand
    Some(1),  //  9 right thigh
    Some(12), // 10 left elbow
    Some(1),  // 11 spine
    Some(11), // 12 left shoulder
    Some(1),  // 13 left thigh
    Some(3),  // 14 jaw
    Some(4),  // 15 right elbow
    Some(5),  // 16 left finger
];
const WAVE: [u32; 3] = [12, 4, 3];
const SALUTE: [u32; 1] = [4];

fn check_nodes(mask: &GestureMask, expected: &[usize]) {
    for node in 0..256 {
        assert_eq!(mask.contains(node), expected.contains(&node), "node {node}");
    }
    assert!(!mask.contains(256));
    assert!(!mask.contains(usize::MAX));
}

#[test]
fn salute_selects_the_right_shoulder_through_the_finger() {
    check_nodes(
        &GestureMask::new(&PARENTS, &SALUTE).unwrap(),
        &[0, 4, 8, 15],
    );
}

#[test]
fn wave_selects_both_shoulders_and_skull_in_any_order() {
    for roots in [
        WAVE,
        [12, 3, 4],
        [4, 12, 3],
        [4, 3, 12],
        [3, 12, 4],
        [3, 4, 12],
    ] {
        check_nodes(
            &GestureMask::new(&PARENTS, &roots).unwrap(),
            &[0, 3, 4, 5, 8, 10, 12, 14, 15, 16],
        );
    }
}

#[test]
fn cache_indices_select_static_and_moving_descendants_but_exclude_moving_legs() {
    let wave = GestureMask::new(&PARENTS, &WAVE).unwrap();
    // Two samples per channel, in a different order from the cache. Keep
    // constant tracks even when a sibling or ancestor has no track at all.
    let tracks = [
        (13, [1, 4]), // moving left thigh
        (8, [0, 0]),  // static right hand
        (1, [5, 6]),  // pelvis
        (14, [7, 7]), // static jaw
        (11, [0, 2]), // spine
        (6, [3, 1]),  // moving right foot
        (15, [1, 8]), // moving right elbow
        (2, [1, 5]),  // moving left foot
        (9, [8, 2]),  // moving right thigh
        (16, [4, 3]), // left finger
    ];
    let selected = tracks.into_iter().filter(|(node, _)| wave.contains(*node));
    assert!(selected.eq([(8, [0, 0]), (14, [7, 7]), (15, [1, 8]), (16, [4, 3])]));
    assert!(wave.contains(0) && wave.contains(5)); // descendants without tracks
}

#[test]
fn reversed_chains_cover_every_supported_size_and_nonzero_graph_roots() {
    // At size one the only node is the graph root, so no branch is selectable.
    assert!(GestureMask::new(&[None], &[0]).is_err());
    for count in 2..=256 {
        let mut parents: Vec<_> = (1..count).map(Some).collect();
        parents.push(None);
        let branch = (count - 1) / 2;
        let mask = GestureMask::new(&parents, &[branch]).unwrap();
        for node in 0..256 {
            assert_eq!(
                mask.contains(node),
                node <= branch as usize,
                "size {count}, node {node}"
            );
        }
    }
}

#[test]
fn each_cache_index_can_be_selected_without_aliasing_another_bit() {
    for leaf in 0..256 {
        let root = (leaf + 1) % 256;
        let mut parents = [Some(root as u32); 256];
        parents[root] = None;
        let mask = GestureMask::new(&parents, &[leaf as u32]).unwrap();
        check_nodes(&mask, &[leaf]);
    }
}

#[test]
fn last_node_can_be_a_branch_root_or_a_descendant_without_wrapping() {
    assert_eq!(size_of::<GestureMask>(), 32);
    let mut parents = [Some(255); 256];
    parents[1] = None;
    parents[255] = Some(1);
    let mask = GestureMask::new(&parents, &[255]).unwrap();
    for node in 0..256 {
        assert_eq!(mask.contains(node), node != 1);
    }
    parents[255] = Some(254);
    parents[254] = Some(1);
    let mask = GestureMask::new(&parents, &[254]).unwrap();
    assert!(mask.contains(255));
    let subtree = GestureMask::new(&parents, &[255]).unwrap();
    assert!(subtree.contains(255) && !subtree.contains(254));
    assert!(GestureMask::new(&parents, &[256]).is_err());
    assert!(GestureMask::new(&parents, &[u32::MAX]).is_err());
}

#[test]
fn rejects_empty_or_oversized_graph_and_invalid_branch_counts() {
    assert!(GestureMask::new(&[], &[0]).is_err());
    let mut oversized = [Some(0); 257];
    oversized[0] = None;
    assert!(GestureMask::new(&oversized, &[1]).is_err());
    assert!(GestureMask::new(&PARENTS, &[]).is_err());
    assert!(GestureMask::new(&PARENTS, &[0; 17]).is_err());
}

#[test]
fn configured_masks_accept_two_or_four_disjoint_branches() {
    check_nodes(
        &GestureMask::new(&PARENTS, &[4, 12]).unwrap(),
        &[0, 4, 5, 8, 10, 12, 15, 16],
    );
    check_nodes(
        &GestureMask::new(&PARENTS, &[4, 12, 3, 9]).unwrap(),
        &[0, 3, 4, 5, 6, 8, 9, 10, 12, 14, 15, 16],
    );
}

#[test]
fn rejects_graph_root_duplicates_and_nested_branches_in_either_order() {
    assert!(GestureMask::new(&PARENTS, &[7]).is_err());
    for roots in [
        [12, 7, 3],
        [4, 3, 4],
        [4, 0, 3], // both found on the first path
        [0, 4, 3],
        [14, 3, 12], // skull already resolved when reaching jaw
        [3, 14, 12],
    ] {
        assert!(GestureMask::new(&PARENTS, &roots).is_err(), "{roots:?}");
    }
}

#[test]
fn rejects_invalid_parents_even_outside_the_selected_subtree() {
    for invalid in [17, 256, u32::MAX] {
        assert!(GestureMask::new(&PARENTS, &[12, 4, invalid]).is_err());
        let mut parents = PARENTS;
        parents[13] = Some(invalid);
        assert!(GestureMask::new(&parents, &SALUTE).is_err());
    }
}

#[test]
fn rejects_forests_and_cycles_including_disconnected_ones() {
    assert!(GestureMask::new(&[Some(1), Some(0)], &[1]).is_err());
    let mut parents = PARENTS;
    parents[13] = None;
    assert!(GestureMask::new(&parents, &SALUTE).is_err());
    parents[13] = Some(13);
    assert!(GestureMask::new(&parents, &SALUTE).is_err());
    parents[13] = Some(2);
    assert!(GestureMask::new(&parents, &SALUTE).is_err());
    let mut full = [Some(0); 256];
    full[0] = None;
    full[255] = Some(255);
    assert!(GestureMask::new(&full, &[255]).is_err());
}
