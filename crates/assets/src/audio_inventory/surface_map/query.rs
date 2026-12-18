//! Transfer confirmed authored facts from CONTENT-006 into the scene companion.
//!
//! This is offline metadata validation, not runtime query eligibility. SDK model
//! repairs, rubble, activation outside the selected prefab and Rigidbody hit
//! routing remain separate. The caller must bind tag names using its verified
//! installed catalog; raw tag IDs are not interpreted here.

use crate::{
    bundle::surfaces::{
        SurfaceObject,
        query::{
            ColliderQuery, FactStatus, HierarchyStatus, RawScalar, ReferenceStatus, SourceFact,
            SourceLink,
        },
        tags::TagNameStatus,
    },
    cache::surfaces::QueryFacts,
};

const MAX_HIERARCHY: usize = 64;
const MAX_TAG_BYTES: usize = 128;
const MAX_OBJECT_BYTES: u64 = 64 * 1024;

/// Preserve even false flags. A `Resolved` result confirms authored metadata
/// only, and is never permission to include/exclude geometry or select a sound.
pub(super) fn authored_query_facts(query: &ColliderQuery) -> QueryFacts {
    match checked_facts(query) {
        Ok(facts) => facts,
        // Fixed reasons neither retain unbounded source diagnostics nor invent
        // defaults for incomplete facts. Every reason is well below1024bytes.
        Err(reason) => QueryFacts::Pending {
            reason: reason.into(),
        },
    }
}

fn checked_facts(query: &ColliderQuery) -> Result<QueryFacts, &'static str> {
    let owner = resolved_link(&query.owner, 1)
        .ok_or("Authored collider owner identity/reference is incomplete or inconsistent")?;
    require(
        query.owner_matches_traversed_game_object == Some(true),
        "Authored collider owner does not confirm the traversed GameObject",
    )?;
    let layer = present_value(&query.layer).ok_or("Authored source layer is unavailable")?;
    require(
        layer < 32 && integer_raw(&query.layer, u64::from(layer)),
        "Authored source layer is outside0..32 or inconsistent with its raw scalar",
    )?;
    let tag_id = present_value(&query.tag_id).ok_or("Authored source tag ID is unavailable")?;
    require(
        integer_raw(&query.tag_id, u64::from(tag_id)),
        "Authored source tag ID is inconsistent with its raw scalar",
    )?;
    let enabled = boolean_fact(&query.enabled)
        .ok_or("Authored enabled flag is unavailable or inconsistent")?;
    let trigger = boolean_fact(&query.is_trigger)
        .ok_or("Authored trigger flag is unavailable or inconsistent")?;
    require(
        matches!(
            query.tag_name.status,
            TagNameStatus::BuiltIn | TagNameStatus::InstalledCustom
        ) && query.tag_name.diagnostic.is_none(),
        "Authored tag name has not been confirmed by the caller-bound catalog",
    )?;
    let tag = query
        .tag_name
        .name
        .as_deref()
        .filter(|name| {
            !name.is_empty() && name.len() <= MAX_TAG_BYTES && !name.chars().any(char::is_control)
        })
        .ok_or(
            "Confirmed authored tag name is missing, oversized or contains control characters",
        )?;

    let hierarchy = &query.hierarchy;
    let nodes = &hierarchy.owner_to_root;
    require(
        hierarchy.status == HierarchyStatus::CompleteToPrefabRoot
            && hierarchy.diagnostic.is_none()
            && !nodes.is_empty()
            && nodes.len() <= MAX_HIERARCHY,
        "Authored activity hierarchy is not a complete bounded prefab chain",
    )?;
    require(
        &nodes[0].game_object == owner,
        "Authored activity hierarchy does not start at the exact collider owner",
    )?;
    let mut active = true;
    for (index, node) in nodes.iter().enumerate() {
        require(
            valid_object(&node.game_object, 1),
            "Authored activity node has invalid GameObject identity/hash",
        )?;
        let transform = resolved_link(&node.transform, 4).ok_or(
            "Authored activity node Transform identity/reference is unavailable or inconsistent",
        )?;
        for earlier in &nodes[..index] {
            require(
                !same_identity(&earlier.game_object, &node.game_object),
                "Authored activity hierarchy repeats a GameObject identity",
            )?;
            require(
                !earlier
                    .transform
                    .target
                    .as_ref()
                    .is_some_and(|earlier| same_identity(earlier, transform)),
                "Authored activity hierarchy repeats a Transform identity",
            )?;
        }
        let self_active = boolean_fact(&node.active_self)
            .ok_or("Authored activity node activeSelf is unavailable or inconsistent")?;
        // Inspect every node even after a false value: missing later facts must
        // remain Pending rather than being hidden by boolean short-circuiting.
        active &= self_active;
        if let Some(next) = nodes.get(index + 1) {
            let parent = node
                .parent_transform
                .as_ref()
                .and_then(|link| resolved_link(link, 4))
                .ok_or("Authored activity chain has no confirmed parent Transform")?;
            let next_transform = resolved_link(&next.transform, 4)
                .ok_or("Authored next activity node Transform is unavailable or inconsistent")?;
            require(
                parent == next_transform,
                "Authored parent Transform differs from the next activity node Transform",
            )?;
        }
        // No requirement on the final prefab root's parent: ancestors outside
        // the selected prefab are deliberately not part of this authored proof.
    }
    require(
        hierarchy.authored_active_in_prefab == Some(active),
        "Authored aggregate activity differs from the complete node activity AND",
    )?;
    Ok(QueryFacts::Resolved {
        layer,
        tag: tag.into(),
        enabled,
        active,
        trigger,
    })
}

fn present_value<T: Copy>(fact: &SourceFact<T>) -> Option<T> {
    (fact.status == FactStatus::Present && fact.diagnostic.is_none())
        .then_some(fact.value)
        .flatten()
}

fn boolean_fact(fact: &SourceFact<bool>) -> Option<bool> {
    let value = present_value(fact)?;
    matches!(fact.raw, Some(RawScalar::Boolean(raw)) if raw == value).then_some(value)
}

// Confirm only raw/typed scalar agreement, not tag semantics or another TypeTree
// parser. Signed/unsigned source integers are preserved by CONTENT-006.
fn integer_raw<T>(fact: &SourceFact<T>, expected: u64) -> bool {
    match &fact.raw {
        Some(RawScalar::Signed(raw)) if raw.len() <= 20 => {
            raw.parse::<i64>()
                .ok()
                .and_then(|value| u64::try_from(value).ok())
                == Some(expected)
        }
        Some(RawScalar::Unsigned(raw)) if raw.len() <= 20 => {
            raw.parse::<u64>().ok() == Some(expected)
        }
        _ => false,
    }
}

fn resolved_link(link: &SourceLink, class: i32) -> Option<&SurfaceObject> {
    if link.status != ReferenceStatus::Resolved || link.diagnostic.is_some() {
        return None;
    }
    let target = link
        .target
        .as_ref()
        .filter(|object| valid_object(object, class))?;
    let raw = link.raw.as_ref()?;
    (raw.file_id >= 0 && raw.path_id == target.path_id).then_some(target)
}

fn valid_object(object: &SurfaceObject, class: i32) -> bool {
    let path = logical_path(&object.serialized_file);
    object.class_id == class
        && object.object_bytes > 0
        && object.object_bytes <= MAX_OBJECT_BYTES
        && !path.is_empty()
        && path.len() <= 1024
        && !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && path
            .split('/')
            .all(|part| !matches!(part, "" | "." | "..") && !part.ends_with(['.', ' ']))
        && object.path_id.len() <= 20
        && object
            .path_id
            .parse::<i64>()
            .is_ok_and(|id| id != 0 && id.to_string() == object.path_id)
        && object.object_sha256.len() == 64
        && object
            .object_sha256
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn logical_path(path: &str) -> &str {
    path.strip_prefix("archive:/").unwrap_or(path)
}
fn same_identity(a: &SurfaceObject, b: &SurfaceObject) -> bool {
    logical_path(&a.serialized_file).eq_ignore_ascii_case(logical_path(&b.serialized_file))
        && a.path_id == b.path_id
}
fn require(valid: bool, message: &'static str) -> Result<(), &'static str> {
    valid.then_some(()).ok_or(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::surfaces::{
        RawMaterialPointer,
        query::{ActivityNode, HierarchyActivity},
        tags::TagName,
    };

    fn object(id: i64, class: i32) -> SurfaceObject {
        SurfaceObject {
            serialized_file: "CAB-source".into(),
            path_id: id.to_string(),
            class_id: class,
            object_bytes: 64,
            object_sha256: "a".repeat(64),
        }
    }
    fn link(id: i64, class: i32) -> SourceLink {
        SourceLink {
            raw: Some(RawMaterialPointer {
                file_id: 0,
                path_id: id.to_string(),
            }),
            status: ReferenceStatus::Resolved,
            target: Some(object(id, class)),
            diagnostic: None,
        }
    }
    fn boolean(value: bool) -> SourceFact<bool> {
        SourceFact {
            status: FactStatus::Present,
            raw: Some(RawScalar::Boolean(value)),
            value: Some(value),
            diagnostic: None,
        }
    }
    fn unsigned<T>(value: T, raw: &str) -> SourceFact<T> {
        SourceFact {
            status: FactStatus::Present,
            raw: Some(RawScalar::Unsigned(raw.into())),
            value: Some(value),
            diagnostic: None,
        }
    }
    fn fixture() -> ColliderQuery {
        ColliderQuery {
            owner: link(1, 1),
            owner_matches_traversed_game_object: Some(true),
            layer: unsigned(16, "16"),
            tag_id: unsigned(20007, "20007"),
            tag_name: TagName {
                status: TagNameStatus::InstalledCustom,
                name: Some("Medium".into()),
                diagnostic: None,
            },
            is_trigger: boolean(false),
            enabled: boolean(true),
            block_collision_layer_member: Some(true),
            hierarchy: HierarchyActivity {
                owner_to_root: vec![
                    ActivityNode {
                        game_object: object(1, 1),
                        active_self: boolean(true),
                        transform: link(11, 4),
                        parent_transform: Some(link(12, 4)),
                    },
                    ActivityNode {
                        game_object: object(2, 1),
                        active_self: boolean(true),
                        transform: link(12, 4),
                        parent_transform: Some(SourceLink {
                            raw: Some(RawMaterialPointer {
                                file_id: 0,
                                path_id: "0".into(),
                            }),
                            status: ReferenceStatus::AuthoredNull,
                            target: None,
                            diagnostic: None,
                        }),
                    },
                ],
                status: HierarchyStatus::CompleteToPrefabRoot,
                authored_active_in_prefab: Some(true),
                diagnostic: None,
                inclusion_context: "synthetic authored proof",
            },
        }
    }
    fn pending(query: &ColliderQuery) {
        match authored_query_facts(query) {
            QueryFacts::Pending { reason } => assert!(
                !reason.is_empty() && reason.len() <= 1024 && !reason.chars().any(char::is_control)
            ),
            resolved => panic!("expected pending, got {resolved:?}"),
        }
    }

    #[test]
    fn known_and_false_authored_flags_are_preserved_without_eligibility_filtering() {
        let mut query = fixture();
        assert_eq!(
            authored_query_facts(&query),
            QueryFacts::Resolved {
                layer: 16,
                tag: "Medium".into(),
                enabled: true,
                active: true,
                trigger: false,
            }
        );
        query.layer = unsigned(0, "0");
        query.tag_id = unsigned(0, "0");
        query.tag_name = TagName {
            status: TagNameStatus::BuiltIn,
            name: Some("Untagged".into()),
            diagnostic: None,
        };
        query.enabled = boolean(false);
        query.is_trigger = boolean(true);
        query.hierarchy.owner_to_root[1].active_self = boolean(false);
        query.hierarchy.authored_active_in_prefab = Some(false);
        query.block_collision_layer_member = Some(false);
        assert_eq!(
            authored_query_facts(&query),
            QueryFacts::Resolved {
                layer: 0,
                tag: "Untagged".into(),
                enabled: false,
                active: false,
                trigger: true,
            }
        );
    }

    #[test]
    fn missing_malformed_or_contradictory_scalar_and_unconfirmed_tag_facts_stay_pending() {
        for edit in 0..10 {
            let mut query = fixture();
            match edit {
                0 => query.layer.status = FactStatus::Missing,
                1 => query.tag_id.status = FactStatus::Malformed,
                2 => query.enabled.value = None,
                3 => query.is_trigger.status = FactStatus::Unavailable,
                4 => query.tag_name.status = TagNameStatus::UnknownId,
                5 => query.tag_name.status = TagNameStatus::Unavailable,
                6 => query.tag_name.name = None,
                7 => query.tag_id.value = None,
                8 => query.enabled.raw = Some(RawScalar::Boolean(false)),
                _ => query.layer.raw = Some(RawScalar::Unsigned("17".into())),
            }
            pending(&query);
        }
    }

    #[test]
    fn owner_reference_identity_and_traversal_mismatches_are_not_guessed() {
        for edit in 0..11 {
            let mut query = fixture();
            match edit {
                0 => query.owner.status = ReferenceStatus::Unresolved,
                1 => query.owner.target = None,
                2 => query.owner.target.as_mut().unwrap().class_id = 4,
                3 => query.owner.target.as_mut().unwrap().object_sha256 = "bad".into(),
                4 => query.owner.raw = None,
                5 => query.owner.raw.as_mut().unwrap().path_id = "0".into(),
                6 => query.owner.raw.as_mut().unwrap().path_id = "2".into(),
                7 => query.owner.raw.as_mut().unwrap().file_id = -1,
                8 => query.owner_matches_traversed_game_object = None,
                9 => query.owner_matches_traversed_game_object = Some(false),
                _ => query.hierarchy.owner_to_root[0].game_object.object_sha256 = "b".repeat(64),
            }
            pending(&query);
        }
    }

    #[test]
    fn hierarchy_must_be_complete_contiguous_and_consistent_even_after_a_false_node() {
        for edit in 0..13 {
            let mut query = fixture();
            match edit {
                0 => query.hierarchy.status = HierarchyStatus::Incomplete,
                1 => query.hierarchy.owner_to_root.clear(),
                2 => query.hierarchy.authored_active_in_prefab = None,
                3 => query.hierarchy.authored_active_in_prefab = Some(false),
                4 => query.hierarchy.owner_to_root[0].active_self.status = FactStatus::Missing,
                5 => query.hierarchy.owner_to_root[1].active_self.value = None,
                6 => {
                    query.hierarchy.owner_to_root[0].transform.status = ReferenceStatus::Unresolved
                }
                7 => query.hierarchy.owner_to_root[0].parent_transform = Some(link(13, 4)),
                8 => query.hierarchy.owner_to_root[1].game_object = object(1, 1),
                9 => query
                    .hierarchy
                    .owner_to_root
                    .resize(65, query.hierarchy.owner_to_root[1].clone()),
                10 => query.hierarchy.owner_to_root[1].game_object.class_id = 4,
                11 => query.hierarchy.owner_to_root[0].parent_transform = None,
                _ => {
                    query.hierarchy.owner_to_root[0].active_self = boolean(false);
                    query.hierarchy.authored_active_in_prefab = Some(false);
                    query.hierarchy.owner_to_root[1].active_self.status = FactStatus::Malformed;
                }
            }
            pending(&query);
        }
    }

    #[test]
    fn invalid_layer_tag_name_or_source_identity_is_bounded_pending_metadata() {
        for edit in 0..10 {
            let mut query = fixture();
            match edit {
                0 => query.layer = unsigned(32, "32"),
                1 => query.tag_name.name = Some(String::new()),
                2 => query.tag_name.name = Some("x".repeat(129)),
                3 => query.tag_name.name = Some("Medium\n".into()),
                4 => query.owner.target.as_mut().unwrap().serialized_file = "../escape".into(),
                5 => query.owner.target.as_mut().unwrap().path_id = "+1".into(),
                6 => query.owner.target.as_mut().unwrap().object_bytes = 0,
                7 => query.owner.target.as_mut().unwrap().object_bytes = 65537,
                8 => query.owner.target.as_mut().unwrap().object_sha256 = "A".repeat(64),
                _ => {
                    query.hierarchy.owner_to_root[1]
                        .transform
                        .target
                        .as_mut()
                        .unwrap()
                        .serialized_file = "CAB:source".into()
                }
            }
            pending(&query);
        }
    }

    #[test]
    fn the_prefab_root_does_not_invent_activity_from_its_outside_parent() {
        let mut query = fixture();
        query.hierarchy.owner_to_root[1].parent_transform = Some(link(900, 4));
        assert!(matches!(
            authored_query_facts(&query),
            QueryFacts::Resolved { active: true, .. }
        ));
        query.hierarchy.owner_to_root[1].parent_transform = None;
        assert!(matches!(
            authored_query_facts(&query),
            QueryFacts::Resolved { active: true, .. }
        ));
    }
}
