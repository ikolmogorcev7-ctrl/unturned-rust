use super::*;
use std::cell::Cell;

fn identity(path: i64, class: i32) -> CharacterIdentity {
    CharacterIdentity {
        serialized_file: "resources.assets".into(),
        path_id: path.to_string(),
        class_id: class,
        object_bytes: 128,
        object_sha256: format!("{:064x}", path.unsigned_abs()),
    }
}
fn node(
    index: usize,
    parent: Option<usize>,
    ordinal: usize,
    children: &[usize],
    name: &str,
) -> BoneNode {
    BoneNode {
        game_object: identity(100 + index as i64, 1),
        transform: identity(200 + index as i64, 4),
        name: name.into(),
        parent,
        child_ordinal: ordinal,
        children: children.into(),
        local_position: [0.; 3],
        local_rotation_xyzw: [0., 0., 0., 1.],
        local_scale: [1.; 3],
    }
}
fn graph() -> Vec<BoneNode> {
    vec![
        node(0, None, 0, &[1, 2], "Rig"),
        node(1, Some(0), 0, &[3, 4, 5], "OwnerA"),
        node(2, Some(0), 1, &[6], "OwnerB"),
        node(3, Some(1), 0, &[7], "Branch"),
        node(4, Some(1), 1, &[8], "Hips"),
        node(5, Some(1), 2, &[9], "Spine"),
        node(6, Some(2), 0, &[10], "Branch"),
        node(7, Some(3), 0, &[], "Leaf"),
        node(8, Some(4), 0, &[], "Leg"),
        node(9, Some(5), 0, &[], "Head"),
        node(10, Some(6), 0, &[], "Leaf"),
    ]
}
fn path(group: CurveGroup, ordinal: usize, raw_path: &str) -> CurvePathRef<'_> {
    CurvePathRef {
        group,
        ordinal,
        raw_path,
    }
}
fn budget() -> BindingBudget {
    BindingBudget::new(BindingLimits::default()).unwrap()
}
struct Fixture {
    nodes: Vec<BoneNode>,
    generation: String,
    component: CharacterIdentity,
    owner_node: usize,
    owner_go: CharacterIdentity,
    owner_transform: CharacterIdentity,
}
impl Fixture {
    fn new() -> Self {
        let nodes = graph();
        let generation = graph_fingerprint(&nodes).unwrap();
        Self {
            component: identity(4001, 111),
            owner_node: 1,
            owner_go: nodes[1].game_object.clone(),
            owner_transform: nodes[1].transform.clone(),
            nodes,
            generation,
        }
    }
    fn refreshed(&mut self) {
        self.generation = graph_fingerprint(&self.nodes).unwrap();
    }
    fn owner(&self) -> BindingOwnerInput<'_> {
        BindingOwnerInput {
            component: &self.component,
            node: self.owner_node,
            game_object: &self.owner_go,
            transform: &self.owner_transform,
            graph_fingerprint: &self.generation,
        }
    }
    fn bind(
        &self,
        paths: &[CurvePathRef<'_>],
        budget: &mut BindingBudget,
    ) -> Result<CurveBindingReport, BindingError> {
        bind_curves(&self.nodes, self.owner(), paths, budget)
    }
}
fn assert_no_target(binding: &CurveBinding, status: CurveBindingStatus) {
    assert_eq!(binding.status, status);
    assert_eq!(binding.target_node, None);
    assert_eq!(binding.target, None);
}

#[test]
fn exact_same_leaf_path_is_relative_to_actual_animation_owner() {
    let mut f = Fixture::new();
    let paths = [path(CurveGroup::Quaternion, 0, "Branch/Leaf")];
    let first = f.bind(&paths, &mut budget()).unwrap();
    assert_eq!(first.bindings[0].target_node, Some(7));
    assert_eq!(
        first.bindings[0].target.as_ref(),
        Some(&f.nodes[7].transform)
    );
    f.owner_node = 2;
    f.component = identity(4002, 111);
    f.owner_go = f.nodes[2].game_object.clone();
    f.owner_transform = f.nodes[2].transform.clone();
    let second = f.bind(&paths, &mut budget()).unwrap();
    assert_eq!(second.bindings[0].target_node, Some(10));
    assert_eq!(
        second.bindings[0].target.as_ref(),
        Some(&f.nodes[10].transform)
    );
}

#[test]
fn each_segment_uses_direct_children_instead_of_global_leaf_lookup() {
    let mut f = Fixture::new();
    f.nodes[9].name = "Leaf".into();
    f.refreshed();
    let result = f
        .bind(
            &[
                path(CurveGroup::Position, 0, "Spine/Leaf"),
                path(CurveGroup::Position, 1, "Branch/Leaf"),
                path(CurveGroup::Position, 2, "Leaf"),
            ],
            &mut budget(),
        )
        .unwrap();
    assert_eq!(result.bindings[0].target_node, Some(9));
    assert_eq!(result.bindings[1].target_node, Some(7));
    assert_no_target(&result.bindings[2], CurveBindingStatus::Missing);
}

#[test]
fn duplicate_sibling_names_are_ambiguous_without_first_or_last_choice() {
    let mut f = Fixture::new();
    f.nodes[4].name = "Branch".into();
    f.refreshed();
    let result = f
        .bind(
            &[path(CurveGroup::Quaternion, 0, "Branch/Leaf")],
            &mut budget(),
        )
        .unwrap();
    assert_no_target(&result.bindings[0], CurveBindingStatus::Ambiguous);
}

#[test]
fn case_and_missing_intermediate_segments_do_not_fall_back() {
    let f = Fixture::new();
    let paths = [
        "branch/Leaf",
        "Branch/leaf",
        "Unknown/Leaf",
        "Branch/Missing/Leaf",
    ];
    for (ordinal, raw) in paths.iter().enumerate() {
        let result = f
            .bind(&[path(CurveGroup::Scale, ordinal, raw)], &mut budget())
            .unwrap();
        assert_no_target(&result.bindings[0], CurveBindingStatus::Missing);
    }
}

#[test]
fn malformed_path_policy_is_unsupported_before_any_partial_lookup() {
    let f = Fixture::new();
    for raw in [
        "",
        "/Spine",
        "Spine/",
        "Spine//Head",
        "Spine\\Head",
        ".",
        "..",
        "Unknown/..",
        "Spine/./Head",
        "Spine/../Hips",
        "Spine/\0Head",
    ] {
        let result = f
            .bind(&[path(CurveGroup::Position, 0, raw)], &mut budget())
            .unwrap();
        assert_no_target(&result.bindings[0], CurveBindingStatus::Unsupported);
    }
}

#[test]
fn source_replacement_character_in_path_never_joins_a_replacement_name() {
    let mut f = Fixture::new();
    f.nodes[7].name = "Bad\u{fffd}Name".into();
    f.refreshed();
    let result = f
        .bind(
            &[path(CurveGroup::Quaternion, 0, "Branch/Bad\u{fffd}Name")],
            &mut budget(),
        )
        .unwrap();
    assert_no_target(&result.bindings[0], CurveBindingStatus::Unsupported);
    let f = Fixture::new();
    let result = f
        .bind(
            &[path(CurveGroup::Quaternion, 0, "Branch/Bad\u{fffd}Name")],
            &mut budget(),
        )
        .unwrap();
    assert_no_target(&result.bindings[0], CurveBindingStatus::Unsupported);
}

#[test]
fn replacement_name_anywhere_in_source_graph_is_explicitly_unsupported() {
    let mut f = Fixture::new();
    f.nodes[10].name = "\u{fffd}".into();
    f.refreshed();
    let result = f
        .bind(
            &[path(CurveGroup::Position, 0, "Spine/Head")],
            &mut budget(),
        )
        .unwrap();
    assert_eq!(result.owner_status, CurveBindingStatus::Unsupported);
    assert_no_target(&result.bindings[0], CurveBindingStatus::Unsupported);
}

#[test]
fn same_path_across_three_trs_groups_is_valid_in_source_order() {
    let f = Fixture::new();
    let paths = [
        path(CurveGroup::Scale, 0, "Spine"),
        path(CurveGroup::Quaternion, 0, "Spine"),
        path(CurveGroup::Position, 0, "Spine"),
    ];
    let result = f.bind(&paths, &mut budget()).unwrap();
    for (binding, source) in result.bindings.iter().zip(paths) {
        assert_eq!(binding.group, source.group);
        assert_eq!(binding.source_ordinal, source.ordinal);
        assert_eq!(binding.status, CurveBindingStatus::Resolved);
        assert_eq!(binding.target_node, Some(5));
        assert!(!binding.duplicate_same_group);
    }
}

#[test]
fn duplicate_same_group_paths_keep_both_records_and_neither_target() {
    let f = Fixture::new();
    let result = f
        .bind(
            &[
                path(CurveGroup::Quaternion, 0, "Spine"),
                path(CurveGroup::Quaternion, 1, "Spine"),
                path(CurveGroup::Scale, 0, "Spine"),
            ],
            &mut budget(),
        )
        .unwrap();
    assert_eq!(result.bindings.len(), 3);
    for binding in &result.bindings[..2] {
        assert_no_target(binding, CurveBindingStatus::DuplicateCurve);
        assert!(binding.duplicate_same_group);
    }
    assert_eq!(result.bindings[0].source_ordinal, 0);
    assert_eq!(result.bindings[1].source_ordinal, 1);
    assert_eq!(result.bindings[2].status, CurveBindingStatus::Resolved);
}

#[test]
fn authored_non_dfs_and_nonpalette_order_accepts_hips_sibling_of_spine() {
    let f = Fixture::new();
    let result = f
        .bind(
            &[
                path(CurveGroup::Quaternion, 9, "Spine/Head"),
                path(CurveGroup::Quaternion, 3, "Hips/Leg"),
                path(CurveGroup::Quaternion, 7, "Branch/Leaf"),
                path(CurveGroup::Quaternion, 2, "Spine"),
            ],
            &mut budget(),
        )
        .unwrap();
    assert_eq!(
        result
            .bindings
            .iter()
            .map(|b| b.target_node.unwrap())
            .collect::<Vec<_>>(),
        vec![9, 8, 7, 5]
    );
    assert_eq!(
        result
            .bindings
            .iter()
            .map(|b| b.source_ordinal)
            .collect::<Vec<_>>(),
        vec![9, 3, 7, 2]
    );
    assert_eq!(f.nodes[4].parent, f.nodes[5].parent);
}

#[test]
fn owner_and_target_hash_size_changes_require_the_current_generation() {
    let paths = [path(CurveGroup::Quaternion, 0, "Spine/Head")];
    let mut f = Fixture::new();
    f.owner_go.object_sha256 = "f".repeat(64);
    assert_no_target(
        &f.bind(&paths, &mut budget()).unwrap().bindings[0],
        CurveBindingStatus::OwnerMismatch,
    );
    let mut f = Fixture::new();
    f.owner_transform.object_bytes += 1;
    assert_no_target(
        &f.bind(&paths, &mut budget()).unwrap().bindings[0],
        CurveBindingStatus::OwnerMismatch,
    );
    let mut f = Fixture::new();
    f.nodes[9].transform.object_sha256 = "f".repeat(64);
    assert_no_target(
        &f.bind(&paths, &mut budget()).unwrap().bindings[0],
        CurveBindingStatus::StaleGeneration,
    );
    let mut f = Fixture::new();
    f.nodes[9].transform.object_bytes += 1;
    assert_no_target(
        &f.bind(&paths, &mut budget()).unwrap().bindings[0],
        CurveBindingStatus::StaleGeneration,
    );
}

#[test]
fn owner_scope_class_and_null_source_identity_are_not_guessed() {
    let paths = [path(CurveGroup::Quaternion, 0, "Spine")];
    let mut f = Fixture::new();
    f.owner_node = f.nodes.len();
    assert_no_target(
        &f.bind(&paths, &mut budget()).unwrap().bindings[0],
        CurveBindingStatus::OutOfScope,
    );
    let mut f = Fixture::new();
    f.component.class_id = 95;
    assert_no_target(
        &f.bind(&paths, &mut budget()).unwrap().bindings[0],
        CurveBindingStatus::WrongClass,
    );
    let mut f = Fixture::new();
    f.component.path_id = "0".into();
    assert!(matches!(
        f.bind(&paths, &mut budget()),
        Err(BindingError::InvalidSource(_))
    ));
}

#[test]
fn two_clip_calls_share_curve_work_and_retention_allowances() {
    let f = Fixture::new();
    let paths = [path(CurveGroup::Quaternion, 0, "Spine")];
    let mut curves = BindingBudget::new(BindingLimits {
        curves: 1,
        ..Default::default()
    })
    .unwrap();
    f.bind(&paths, &mut curves).unwrap();
    assert!(matches!(
        f.bind(&paths, &mut curves),
        Err(BindingError::Budget(_))
    ));
    let mut baseline = budget();
    f.bind(&paths, &mut baseline).unwrap();
    let one_work = baseline.usage().work_units;
    let mut work = BindingBudget::new(BindingLimits {
        work_units: one_work,
        ..Default::default()
    })
    .unwrap();
    f.bind(&paths, &mut work).unwrap();
    assert!(matches!(
        f.bind(&paths, &mut work),
        Err(BindingError::Budget(_))
    ));
    assert_eq!(work.usage().work_units, one_work);
}

#[test]
fn exhausted_work_budget_prevents_the_next_name_comparison_callback() {
    let mut b = BindingBudget::new(BindingLimits {
        work_units: 1,
        ..Default::default()
    })
    .unwrap();
    let comparisons = Cell::new(0);
    before_name_comparison(&mut b, || {
        comparisons.set(comparisons.get() + 1);
        true
    })
    .unwrap();
    let result: Result<bool, BindingError> = before_name_comparison(&mut b, || {
        comparisons.set(comparisons.get() + 1);
        panic!("Budget must precede comparison")
    });
    assert!(matches!(result, Err(BindingError::Budget(_))));
    assert_eq!(comparisons.get(), 1);
}

#[test]
fn oversized_paths_and_metadata_are_rejected_before_target_retention() {
    let f = Fixture::new();
    let large = "x".repeat(1025);
    assert!(matches!(
        f.bind(&[path(CurveGroup::Position, 0, &large)], &mut budget()),
        Err(BindingError::Budget(_))
    ));
    let mut b = budget();
    b.usage.retained_metadata_bytes = MAX_METADATA;
    assert!(matches!(
        f.bind(&[path(CurveGroup::Position, 0, "Spine")], &mut b),
        Err(BindingError::Budget(_))
    ));
    let result = f
        .bind(&[path(CurveGroup::Quaternion, 64, "Spine")], &mut budget())
        .unwrap();
    assert_no_target(&result.bindings[0], CurveBindingStatus::Unsupported);
}

#[test]
fn malformed_graphs_never_supply_usable_indices() {
    let paths = [path(CurveGroup::Position, 0, "Spine")];
    let mut f = Fixture::new();
    f.nodes[5].parent = Some(5);
    assert!(matches!(
        f.bind(&paths, &mut budget()),
        Err(BindingError::InvalidGraph(_))
    ));
    let f = Fixture::new();
    let mut owner = f.owner();
    owner.graph_fingerprint = "f";
    let result = bind_curves(&f.nodes, owner, &paths, &mut budget()).unwrap();
    assert_no_target(&result.bindings[0], CurveBindingStatus::StaleGeneration);
    assert_eq!(result.owner_node, None);
}

#[test]
fn binding_report_does_not_duplicate_source_curve_raw_paths() {
    let f = Fixture::new();
    let result = f
        .bind(
            &[path(CurveGroup::Position, 0, "Branch/Leaf")],
            &mut budget(),
        )
        .unwrap();
    assert!(
        !serde_json::to_string(&result)
            .unwrap()
            .contains("Branch/Leaf")
    );
    assert!(result.usage.retained_metadata_bytes > 0);
}

#[test]
fn hard_binding_limits_cannot_be_weakened_or_wrap() {
    assert!(
        BindingBudget::new(BindingLimits {
            curves: 129,
            ..Default::default()
        })
        .is_err()
    );
    assert!(
        BindingBudget::new(BindingLimits {
            work_units: 65537,
            ..Default::default()
        })
        .is_err()
    );
    assert!(
        BindingBudget::new(BindingLimits {
            curves: 0,
            ..Default::default()
        })
        .is_err()
    );
    let mut b = budget();
    b.usage.curves = usize::MAX;
    assert!(matches!(b.curves(1), Err(BindingError::Budget(_))));
    let mut b = budget();
    b.usage.work_units = u64::MAX;
    assert!(matches!(b.work(1), Err(BindingError::Budget(_))));
}
