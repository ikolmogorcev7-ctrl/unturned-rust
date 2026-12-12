//! Hand-authored source metadata only; no original numeric clip records.
use super::*;
use crate::bundle::character::{
    hierarchy::BoneNode,
    import::{AnimationInput, ClipReference},
};
use std::cell::{Cell, RefCell};

fn identity(path: i64, class: i32) -> CharacterIdentity {
    CharacterIdentity {
        serialized_file: "fixture.assets".into(),
        path_id: path.to_string(),
        class_id: class,
        object_bytes: 128,
        object_sha256: format!("{:064x}", path.unsigned_abs()),
    }
}
fn ptr(file: i32, path: i64) -> ObjectReference {
    ObjectReference {
        file_id: file,
        path_id: path,
    }
}
fn references() -> Vec<ObjectReference> {
    vec![ptr(0, 11), ptr(0, 0), ptr(0, 0), ptr(0, 14)]
}
fn resolved(reference: ObjectReference) -> SelectedClip {
    SelectedClip {
        ordinal: usize::MAX,
        raw: ptr(-1, -1).into(),
        source: identity(reference.path_id, 74),
        key: (0, reference.path_id),
    }
}
fn clip_reference(ordinal: usize, reference: ObjectReference) -> ClipReference {
    ClipReference {
        ordinal,
        raw_file_id: reference.file_id,
        raw_path_id: reference.path_id.to_string(),
        target: (reference.path_id != 0).then(|| identity(reference.path_id, 74)),
        diagnostic: (reference.path_id == 0).then(|| "authored_null".into()),
    }
}
fn node(index: usize, parent: Option<usize>, children: &[usize]) -> BoneNode {
    BoneNode {
        game_object: identity(1000 + index as i64, 1),
        transform: identity(2000 + index as i64, 4),
        name: format!("Node{index}"),
        parent,
        child_ordinal: 0,
        children: children.into(),
        local_position: [0.; 3],
        local_rotation_xyzw: [0., 0., 0., 1.],
        local_scale: [1.; 3],
    }
}
struct Fixture {
    nodes: Vec<BoneNode>,
    animation: AnimationInput,
    selected: AnimationSelection,
}
impl Fixture {
    fn new() -> Self {
        let nodes = vec![node(0, None, &[1]), node(1, Some(0), &[])];
        let refs = references();
        let component = identity(3000, 111);
        let animation = AnimationInput {
            node: 1,
            component: component.clone(),
            default_clip: clip_reference(0, refs[0]),
            clips: refs
                .iter()
                .enumerate()
                .map(|(i, p)| clip_reference(i, *p))
                .collect(),
            trailing_bytes: 8,
        };
        let selected = AnimationSelection {
            component,
            game_object: nodes[1].game_object.clone(),
            transform: nodes[1].transform.clone(),
            component_owner: ptr(0, 1001).into(),
            enabled_raw: 1,
            default_clip: refs[0].into(),
            list_count: refs.len(),
            trailing_bytes: 8,
            clips: resolve_slots(&refs, |p| Ok(resolved(p))).unwrap(),
        };
        Self {
            nodes,
            animation,
            selected,
        }
    }
    fn validate(&self) -> CurveResult<usize> {
        validate_source_join(&self.nodes, &self.animation, &self.selected)
    }
}

#[test]
fn actual_source_ordinals_zero_and_three_choose_refs_without_name_lookup() {
    let mut refs = references();
    refs[1] = ptr(-7, 999);
    refs[2] = ptr(0, 888);
    let calls = RefCell::new(Vec::new());
    let result = resolve_slots(&refs, |p| {
        calls.borrow_mut().push((p.file_id, p.path_id));
        Ok(resolved(p))
    })
    .unwrap();
    assert_eq!(*calls.borrow(), vec![(0, 11), (0, 14)]);
    assert_eq!(
        result.iter().map(|c| c.ordinal).collect::<Vec<_>>(),
        vec![0, 3]
    );
    assert_eq!(
        result
            .iter()
            .map(|c| c.raw.path_id.as_str())
            .collect::<Vec<_>>(),
        vec!["11", "14"]
    );
    assert_eq!(result[0].raw.file_id, 0);
}

#[test]
fn both_slot_shapes_are_admitted_before_any_resolver_callback() {
    let mut invalid_lists = vec![vec![], vec![ptr(0, 11); 3]];
    for ordinal in [0, 3] {
        let mut refs = references();
        refs[ordinal] = ptr(0, 0);
        invalid_lists.push(refs);
        let mut refs = references();
        refs[ordinal] = ptr(-1, 11);
        invalid_lists.push(refs);
    }
    invalid_lists.push(vec![ptr(0, 11); 65]);
    for refs in invalid_lists {
        let calls = Cell::new(0);
        let result = resolve_slots(&refs, |p| {
            calls.set(calls.get() + 1);
            Ok(resolved(p))
        });
        assert!(result.is_err());
        assert_eq!(
            calls.get(),
            0,
            "Malformed selected raw slots must stop before resolver"
        );
    }
}

#[test]
fn unresolved_or_wrong_class_references_never_reach_a_numeric_callback() {
    for wrong_class in [false, true] {
        let resolver_calls = Cell::new(0);
        let numeric_calls = Cell::new(0);
        let result = resolve_slots(&references(), |p| {
            resolver_calls.set(resolver_calls.get() + 1);
            if !wrong_class {
                return Err(invalid("Synthetic unresolved external source"));
            }
            let mut selected = resolved(p);
            selected.source.class_id = 43;
            Ok(selected)
        })
        .map(|_| {
            numeric_calls.set(numeric_calls.get() + 1);
        });
        assert!(matches!(result, Err(CurveError::Invalid(_))));
        assert_eq!(resolver_calls.get(), 1);
        assert_eq!(numeric_calls.get(), 0);
    }
}

#[test]
fn external_resolution_preserves_full_file_identity_and_aliases_are_rejected() {
    let refs = vec![ptr(2, 11), ptr(0, 0), ptr(0, 0), ptr(3, 14)];
    let result = resolve_slots(&refs, |p| {
        let mut selected = resolved(p);
        selected.source.serialized_file = if p.file_id == 2 {
            "External.assets".into()
        } else {
            "external.assets".into()
        };
        selected.key.0 = usize::try_from(p.file_id).unwrap();
        Ok(selected)
    })
    .unwrap();
    assert_eq!(result[0].source.serialized_file, "External.assets");
    assert_eq!(result[1].source.serialized_file, "external.assets");
    assert_eq!(result[0].raw.file_id, 2);
    assert_eq!(result[1].raw.file_id, 3);
    let alias_refs = vec![ptr(2, 11), ptr(0, 0), ptr(0, 0), ptr(3, 11)];
    assert!(matches!(
        resolve_slots(&alias_refs, |p| Ok(resolved(p))),
        Err(CurveError::Invalid(_))
    ));
}

#[test]
fn resolved_target_and_internal_key_path_must_match_the_actual_pptr() {
    for source_path in [false, true] {
        let numeric_calls = Cell::new(0);
        let result = resolve_slots(&references(), |p| {
            let mut selected = resolved(p);
            if source_path {
                selected.source.path_id = "999".into();
            } else {
                selected.key.1 = 999;
            }
            Ok(selected)
        })
        .map(|_| {
            numeric_calls.set(numeric_calls.get() + 1);
        });
        assert!(matches!(result, Err(CurveError::Invalid(_))));
        assert_eq!(numeric_calls.get(), 0);
    }
}

#[test]
fn clip_admission_pins_require_exact_file_class_identity_and_size() {
    assert_eq!(
        clip_pin("resources.assets", 1953, 74, 43240).unwrap(),
        "8e446792fda63dc67f664b509abacd49cf0e95f20710c471b1b496d3fe8af7a8"
    );
    assert_eq!(
        clip_pin("resources.assets", 1954, 74, 37256).unwrap(),
        "98a988d4e69f92fd4d157fd71f4e78db3bd27d8c9b56e7b154c35ed5698b1a74"
    );
    assert!(matches!(
        clip_pin("resources.assets", 1953, 43, 43240),
        Err(CurveError::Invalid(_))
    ));
    assert!(matches!(
        clip_pin("resources.assets", 1953, 74, 65537),
        Err(CurveError::Budget(_))
    ));
    for (file, path, size) in [
        ("Resources.assets", 1953, 43240),
        ("other/resources.assets", 1953, 43240),
        ("resources.assets", 1953, 37256),
        ("resources.assets", 1954, 43240),
        ("resources.assets", 999, 43240),
        ("resources.assets", 1953, 43239),
    ] {
        assert!(matches!(
            clip_pin(file, path, 74, size),
            Err(CurveError::Unsupported(_))
        ));
    }
}

#[test]
fn postbuild_exact_join_returns_the_actual_owner_index() {
    let f = Fixture::new();
    assert_eq!(f.validate().unwrap(), 1);
    let mut f = Fixture::new();
    f.animation.node = 0;
    f.selected.game_object = f.nodes[0].game_object.clone();
    f.selected.transform = f.nodes[0].transform.clone();
    f.selected.component_owner = ptr(0, 1000).into();
    assert_eq!(f.validate().unwrap(), 0);
}

#[test]
fn postbuild_component_owner_and_transform_full_identities_must_match() {
    let changes: [fn(&mut Fixture); 8] = [
        |f| f.animation.component.object_sha256 = "f".repeat(64),
        |f| f.animation.component.object_bytes += 1,
        |f| f.selected.component.class_id = 95,
        |f| f.selected.game_object.object_sha256 = "f".repeat(64),
        |f| f.selected.transform.object_bytes += 1,
        |f| {
            f.selected.game_object.class_id = 4;
            f.nodes[1].game_object.class_id = 4;
        },
        |f| {
            f.selected.transform.class_id = 1;
            f.nodes[1].transform.class_id = 1;
        },
        |f| f.animation.node = 2,
    ];
    for change in changes {
        let mut f = Fixture::new();
        change(&mut f);
        assert!(
            matches!(f.validate(), Err(CurveError::Invalid(_))),
            "No owner index may escape a failed source join"
        );
    }
}

#[test]
fn postbuild_raw_component_owner_scope_cannot_be_substituted() {
    let changes: [fn(&mut Fixture); 5] = [
        |f| f.selected.component_owner.path_id = "0".into(),
        |f| f.selected.component_owner.path_id = "1000".into(),
        |f| f.selected.component_owner.file_id = -1,
        |f| {
            f.selected.game_object.serialized_file = "other.assets".into();
            f.nodes[1].game_object.serialized_file = "other.assets".into();
        },
        |f| f.selected.component_owner.path_id = "01001".into(),
    ];
    for change in changes {
        let mut f = Fixture::new();
        change(&mut f);
        assert!(matches!(f.validate(), Err(CurveError::Invalid(_))));
    }
}

#[test]
fn postbuild_clip_ordinals_raw_refs_hashes_sizes_and_diagnostics_are_exact() {
    let changes: [fn(&mut Fixture); 10] = [
        |f| f.selected.clips[1].ordinal = 2,
        |f| f.animation.clips[3].ordinal = 2,
        |f| f.animation.clips[3].raw_file_id = 2,
        |f| f.animation.clips[3].raw_path_id = "11".into(),
        |f| f.animation.clips[3].target.as_mut().unwrap().object_sha256 = "f".repeat(64),
        |f| f.animation.clips[3].target.as_mut().unwrap().object_bytes += 1,
        |f| {
            f.animation.clips[3]
                .target
                .as_mut()
                .unwrap()
                .serialized_file = "other.assets".into()
        },
        |f| f.animation.clips[3].target = None,
        |f| f.animation.clips[3].diagnostic = Some("Synthetic unresolved".into()),
        |f| {
            f.selected.clips[1].source.class_id = 43;
            f.animation.clips[3].target.as_mut().unwrap().class_id = 43;
        },
    ];
    for change in changes {
        let mut f = Fixture::new();
        change(&mut f);
        assert!(matches!(f.validate(), Err(CurveError::Invalid(_))));
    }
}

#[test]
fn postbuild_reference_list_default_and_remaining_prefix_facts_are_preserved() {
    let changes: [fn(&mut Fixture); 6] = [
        |f| f.selected.list_count += 1,
        |f| f.selected.trailing_bytes += 1,
        |f| f.animation.trailing_bytes += 1,
        |f| f.animation.default_clip.raw_file_id = 2,
        |f| f.animation.default_clip.raw_path_id = "14".into(),
        |f| f.animation.clips.truncate(3),
    ];
    for change in changes {
        let mut f = Fixture::new();
        change(&mut f);
        assert!(matches!(f.validate(), Err(CurveError::Invalid(_))));
    }
}

#[test]
fn postbuild_graph_and_selection_bounds_fail_without_a_usable_owner_index() {
    let mut f = Fixture::new();
    f.nodes.clear();
    assert!(matches!(f.validate(), Err(CurveError::Budget(_))));
    let mut f = Fixture::new();
    f.nodes = vec![f.nodes[0].clone(); 257];
    assert!(matches!(f.validate(), Err(CurveError::Budget(_))));
    let mut f = Fixture::new();
    f.selected.clips.pop();
    assert!(matches!(f.validate(), Err(CurveError::Budget(_))));
    let mut f = Fixture::new();
    f.animation.clips = (0..65).map(|i| clip_reference(i, ptr(0, 11))).collect();
    assert!(matches!(f.validate(), Err(CurveError::Budget(_))));
}

#[path = "fixtures.rs"]
mod scene_fixtures;
use scene_fixtures::{OWNER, OWNER_TF, SceneFixture};

#[test]
fn actual_public_scene_readers_admit_the_selected_resource_owner_before_legacy_callback() {
    let (bundle, spy) = SceneFixture::new().bundle();
    let mut reader = Reader::new(&bundle);
    let legacy_calls = Cell::new(0);
    let result = verify_resource_owner(&mut reader, OWNER, OWNER_TF, (0, 3480))
        .map(|_| legacy_calls.set(legacy_calls.get() + 1));
    assert!(result.is_ok());
    assert_eq!(legacy_calls.get(), 1);
    assert!(
        spy.reads() > 0,
        "Production helper must use public scene payload readers"
    );
}

#[test]
fn resource_container_pointing_to_a_different_third_stops_before_legacy_callback() {
    let mut fixture = SceneFixture::new();
    fixture.resource_root = 5;
    let (bundle, _spy) = fixture.bundle();
    let mut reader = Reader::new(&bundle);
    let legacy_calls = Cell::new(0);
    let result = verify_resource_owner(&mut reader, OWNER, OWNER_TF, (0, 3480))
        .map(|_| legacy_calls.set(legacy_calls.get() + 1));
    assert!(matches!(result, Err(CurveError::Invalid(_))));
    assert_eq!(legacy_calls.get(), 0);
}

#[test]
fn ambiguous_third_and_duplicate_source_child_references_never_choose_one() {
    for duplicate in [false, true] {
        let mut fixture = SceneFixture::new();
        if duplicate {
            fixture.set_transform(2, 1, 0, &[4, 4]);
        } else {
            fixture.set_transform(2, 1, 0, &[4, 8]);
            fixture.set_transform(8, 7, 2, &[]);
        }
        let (bundle, _spy) = fixture.bundle();
        let mut reader = Reader::new(&bundle);
        let legacy_calls = Cell::new(0);
        let result = verify_resource_owner(&mut reader, OWNER, OWNER_TF, (0, 3480))
            .map(|_| legacy_calls.set(legacy_calls.get() + 1));
        assert!(matches!(result, Err(CurveError::Invalid(_))));
        assert_eq!(legacy_calls.get(), 0);
    }
}

#[test]
fn public_scene_owner_father_and_root_parent_mismatches_stop_before_legacy() {
    let changes: [fn(&mut SceneFixture); 4] = [
        |f| f.set_transform(2, 5, 0, &[4]),
        |f| f.set_transform(4, 7, 2, &[]),
        |f| f.set_transform(4, 3, 6, &[]),
        |f| f.set_transform(2, 1, 6, &[4]),
    ];
    for change in changes {
        let mut fixture = SceneFixture::new();
        change(&mut fixture);
        let (bundle, _spy) = fixture.bundle();
        let mut reader = Reader::new(&bundle);
        let legacy_calls = Cell::new(0);
        let result = verify_resource_owner(&mut reader, OWNER, OWNER_TF, (0, 3480))
            .map(|_| legacy_calls.set(legacy_calls.get() + 1));
        assert!(matches!(result, Err(CurveError::Invalid(_))));
        assert_eq!(legacy_calls.get(), 0);
    }
}

#[test]
fn source_component_membership_and_single_animation_are_proved_by_resource_helper() {
    let changes: [fn(&mut SceneFixture); 4] = [
        |f| f.set_game_object(3, "Third", &[4, 3480, 3481]),
        |f| f.set_game_object(3, "Third", &[8, 3480]),
        |f| f.set_game_object(3, "Third", &[4, 4, 3480]),
        |f| f.object(3480).class = 74,
    ];
    for change in changes {
        let mut fixture = SceneFixture::new();
        change(&mut fixture);
        let (bundle, _spy) = fixture.bundle();
        let mut reader = Reader::new(&bundle);
        let legacy_calls = Cell::new(0);
        let result = verify_resource_owner(&mut reader, OWNER, OWNER_TF, (0, 3480))
            .map(|_| legacy_calls.set(legacy_calls.get() + 1));
        assert!(matches!(result, Err(CurveError::Invalid(_))));
        assert_eq!(legacy_calls.get(), 0);
    }
}

#[test]
fn unknown_source_class_and_missing_root_components_are_not_name_fallbacks() {
    let changes: [fn(&mut SceneFixture); 3] = [
        |f| f.object(2).class = 64,
        |f| f.object(4).class = 65,
        |f| f.set_game_object(1, "Root", &[999]),
    ];
    for change in changes {
        let mut fixture = SceneFixture::new();
        change(&mut fixture);
        let (bundle, _spy) = fixture.bundle();
        let mut reader = Reader::new(&bundle);
        let legacy_calls = Cell::new(0);
        let result = verify_resource_owner(&mut reader, OWNER, OWNER_TF, (0, 3480))
            .map(|_| legacy_calls.set(legacy_calls.get() + 1));
        assert!(matches!(result, Err(CurveError::Invalid(_))));
        assert_eq!(legacy_calls.get(), 0);
    }
}

#[test]
fn actual_scene_single_object_and_aggregate_caps_precede_source_payload_reads() {
    for aggregate in [false, true] {
        let mut fixture = SceneFixture::new();
        if !aggregate {
            fixture.object(1).payload = vec![0; 64 * 1024 + 1];
        }
        let (bundle, spy) = fixture.bundle();
        let mut reader = Reader::new(&bundle);
        if aggregate {
            reader.tree_bytes = 1024 * 1024;
        }
        let legacy_calls = Cell::new(0);
        assert_eq!(spy.reads(), 0);
        let result = verify_resource_owner(&mut reader, OWNER, OWNER_TF, (0, 3480))
            .map(|_| legacy_calls.set(legacy_calls.get() + 1));
        assert!(matches!(result, Err(CurveError::Budget(_))));
        assert_eq!(legacy_calls.get(), 0);
        assert_eq!(
            spy.reads(),
            0,
            "Scene cap must reject before any actual Source object-payload read"
        );
    }
}
