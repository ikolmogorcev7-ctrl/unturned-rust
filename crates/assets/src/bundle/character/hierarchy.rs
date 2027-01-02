//! Source Transform joins. No pose evaluation, reparenting, or native reflection.
use super::CharacterIdentity;
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize)]
pub struct BoneNode {
    pub game_object: CharacterIdentity,
    pub transform: CharacterIdentity,
    pub name: String,
    pub parent: Option<usize>,
    pub child_ordinal: usize,
    pub children: Vec<usize>,
    pub local_position: [f32; 3],
    pub local_rotation_xyzw: [f32; 4],
    pub local_scale: [f32; 3],
}
pub fn validate_hierarchy(nodes: &[BoneNode]) -> Result<(), String> {
    if nodes.is_empty() || nodes.len() > 256 {
        return Err("Hierarchy requires1..256nodes".into());
    }
    let mut identities = BTreeSet::new();
    let mut objects = BTreeSet::new();
    for (i, n) in nodes.iter().enumerate() {
        if n.transform.class_id != 4
            || n.game_object.class_id != 1
            || n.name.len() > 1024
            || !identities.insert((&n.transform.serialized_file, &n.transform.path_id))
            || !objects.insert((&n.game_object.serialized_file, &n.game_object.path_id))
        {
            return Err("Duplicate/wrong-class Transform/GameObject identity".into());
        }
        if n.children.len() > 256
            || n.local_position
                .iter()
                .chain(n.local_rotation_xyzw.iter())
                .chain(n.local_scale.iter())
                .any(|x| !x.is_finite())
            || n.local_scale.contains(&0.0)
            || n.local_rotation_xyzw.iter().map(|x| x * x).sum::<f32>() < 1e-12
        {
            return Err("Invalid source TRS/child budget".into());
        }
        match n.parent {
            None if i == 0 => {}
            Some(p) if p < i && nodes[p].children.get(n.child_ordinal) == Some(&i) => {}
            _ => return Err("Cycle, disconnected or nonreciprocal parent".into()),
        }
        let mut unique = BTreeSet::new();
        for (ordinal, &child) in n.children.iter().enumerate() {
            let c = nodes.get(child).ok_or("Child index out of bounds")?;
            if !unique.insert(child) || c.parent != Some(i) || c.child_ordinal != ordinal {
                return Err("Duplicate/nonreciprocal ordered child".into());
            }
        }
        let mut ancestor = n.parent;
        let mut depth = 0;
        while let Some(p) = ancestor {
            depth += 1;
            if depth > 64 {
                return Err("Hierarchy depth budget".into());
            }
            ancestor = nodes[p].parent;
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn node(id: usize, parent: Option<usize>) -> BoneNode {
        let identity = |class| CharacterIdentity {
            serialized_file: "resources.assets".into(),
            path_id: id.to_string(),
            class_id: class,
            object_bytes: 100,
            object_sha256: "a".repeat(64),
        };
        BoneNode {
            game_object: identity(1),
            transform: identity(4),
            name: "bone".into(),
            parent,
            child_ordinal: 0,
            children: vec![],
            local_position: [0.; 3],
            local_rotation_xyzw: [0., 0., 0., 1.],
            local_scale: [1.; 3],
        }
    }
    fn pair() -> Vec<BoneNode> {
        let mut a = node(1, None);
        a.children.push(1);
        vec![a, node(2, Some(0))]
    }
    #[test]
    fn exact_ordered_join() {
        assert!(validate_hierarchy(&pair()).is_ok());
    }
    #[test]
    fn cycle_and_unreciprocated_parent() {
        let mut n = pair();
        n[1].parent = Some(1);
        assert!(validate_hierarchy(&n).is_err());
        n = pair();
        n[0].children.clear();
        assert!(validate_hierarchy(&n).is_err());
    }
    #[test]
    fn duplicate_identity_and_child() {
        let mut n = pair();
        n[1].transform = n[0].transform.clone();
        assert!(validate_hierarchy(&n).is_err());
        n = pair();
        n[0].children.push(1);
        assert!(validate_hierarchy(&n).is_err());
    }
    #[test]
    fn finite_pose_and_nonzero_scale() {
        let mut n = pair();
        n[1].local_rotation_xyzw[0] = f32::NAN;
        assert!(validate_hierarchy(&n).is_err());
        n = pair();
        n[1].local_scale[2] = 0.;
        assert!(validate_hierarchy(&n).is_err());
    }
    #[test]
    fn empty_and_node_budget() {
        assert!(validate_hierarchy(&[]).is_err());
        assert!(validate_hierarchy(&vec![node(1, None); 257]).is_err());
    }
}
