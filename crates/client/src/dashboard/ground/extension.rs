//! Import the old identity from its files, not from caller-provided hashes.
//! Normal scene loading checks the new files, the old save checks the old
//! identity, and existing asset references must be unchanged in both.
use super::{Map, Result};
use crate::{
    Args,
    character_cpu::{parse_generation, read_input},
    dashboard::{Dashboard, MAX_INVENTORY_BYTES, Profile},
};
use native_engine::inventory::actor::MAX_RULES_BYTES;
use native_host::session_save::imported::Binding;
use serde_json::Value;
use std::{collections::BTreeSet, path::Path};

struct ProfileData {
    ui: Value,
    map: Value,
    hash: [u8; 32],
    rules: [u8; 32],
    scene: [u8; 32],
}

fn take_hash(v: &mut Value, key: &str) -> Result<[u8; 32]> {
    let value = v
        .as_object_mut()
        .and_then(|o| o.remove(key))
        .ok_or("Missing inventory digest")?;
    Ok(parse_generation(
        value.as_str().ok_or("Invalid inventory digest")?,
    )?)
}

fn profile(path: &Path, pin: Option<[u8; 32]>) -> Result<ProfileData> {
    let bytes = read_input(path, "inventory", MAX_INVENTORY_BYTES, pin)?;
    let hash = parse_generation(&native_assets::source::sha256(&bytes))?;
    // The typed parser also rejects duplicate fields. Compare every UI
    // attribute, including future ones, apart from the two changed links.
    serde_json::from_slice::<Profile>(&bytes)?;
    let mut ui = serde_json::from_slice(&bytes)?;
    let ground = take_hash(&mut ui, "ground_sha256")?;
    let rules = take_hash(&mut ui, "rules_sha256")?;
    let data = read_input(
        &path.with_file_name("ground.json"),
        "ground",
        super::MAX_GROUND_BYTES,
        Some(ground),
    )?;
    let scene = parse_generation(&serde_json::from_slice::<Map>(&data)?.scene_sha256)?;
    let map = serde_json::from_slice(&data)?;
    Ok(ProfileData {
        ui,
        map,
        hash,
        rules,
        scene,
    })
}

// Ignore only a suffix, never removed, edited or reordered existing entries.
fn suffix(current: &Value, extended: &mut Value, key: &str) -> Result<Vec<Value>> {
    let base = current
        .get(key)
        .and_then(Value::as_array)
        .ok_or("Missing base entries")?;
    let candidates = extended
        .get_mut(key)
        .and_then(Value::as_array_mut)
        .ok_or("Missing destination entries")?;
    if candidates.len() < base.len() {
        return Err("Cannot shrink an inventory profile".into());
    }
    Ok(candidates.split_off(base.len()))
}

fn keys<'a>(items: impl Iterator<Item = &'a Value>, key: &str) -> Result<BTreeSet<u64>> {
    let mut ids = BTreeSet::new();
    for entry in items {
        let id = entry
            .pointer(key)
            .and_then(Value::as_u64)
            .ok_or("Missing extension ID")?;
        if !ids.insert(id) {
            return Err("Duplicate extension ID".into());
        }
    }
    Ok(ids)
}

fn compatible(a: &ProfileData, b: &mut ProfileData) -> Result<()> {
    let added = suffix(&a.ui, &mut b.ui, "catalog")?;
    let shapes = suffix(&a.map, &mut b.map, "shapes")?;
    let colliders = suffix(&a.map, &mut b.map, "colliders")?;
    // The usual loader checks shared art references and all definitions
    // against the rules. Only a new independent model needs its own shape.
    let independent = keys(
        added.iter().filter(|i| i["art_source"].is_null()),
        "/definition/id",
    )?;
    if added.is_empty()
        || keys(shapes.iter(), "/kind")? != independent
        || keys(colliders.iter(), "/kind")? != independent
        || a.ui != b.ui
        || a.map != b.map
    {
        return Err("Incompatible inventory presentation or existing ground models".into());
    }
    Ok(())
}

impl Dashboard {
    pub(crate) fn original_profile(args: &Args, original: &Path) -> Result<Binding> {
        let target = args
            .inventory_profile
            .as_deref()
            .ok_or("Missing extended profile")?;
        let pin = parse_generation(
            args.inventory_profile_sha256
                .as_deref()
                .ok_or("Missing profile digest")?,
        )?;
        let a = profile(original, None)?;
        let mut b = profile(target, Some(pin))?;
        compatible(&a, &mut b)?;
        let rules = read_input(
            &original.with_file_name("rules.json"),
            "original gameplay rules",
            MAX_RULES_BYTES,
            Some(a.rules),
        )?;
        Ok(Binding::new(a.scene, a.hash, rules))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> ProfileData {
        ProfileData {
            ui: json!({"catalog":[{"definition":{"id":9},"name":"old"}],"equipment_sha256":"same","items":[1]}),
            map: json!({"shapes":[{"kind":9,"mesh":1}],"colliders":[{"kind":9,"size":[1,2,3]}],
                "spawns":[{"kind":9}],"page":{"sha256":"old"}}),
            hash: [1; 32],
            rules: [2; 32],
            scene: [3; 32],
        }
    }

    fn extended() -> ProfileData {
        let mut b = sample();
        b.ui["catalog"].as_array_mut().unwrap().extend([
            json!({"definition":{"id":10},"name":"own"}),
            json!({"definition":{"id":11},"name":"shared","art_source":9}),
        ]);
        for field in ["shapes", "colliders"] {
            b.map[field]
                .as_array_mut()
                .unwrap()
                .push(json!({"kind":10}));
        }
        b
    }

    #[test]
    fn only_added_models_can_extend_existing_inventory_presentation() {
        let a = sample();
        assert!(compatible(&a, &mut extended()).is_ok());
        assert!(compatible(&a, &mut sample()).is_err());
        for (ui, path, new) in [
            (true, "/catalog/0/name", json!("different")),
            (true, "/equipment_sha256", json!("new")),
            (true, "/items/0", json!(8)),
            (true, "/catalog/2/art_source", Value::Null),
            (false, "/shapes/0/mesh", json!(0)),
            (false, "/colliders/0/size/1", json!(3)),
            (false, "/spawns/0/kind", json!(10)),
            (false, "/shapes/1/kind", json!(9)),
            (false, "/colliders/1/kind", json!(11)),
            (false, "/page/sha256", json!("new")),
        ] {
            let mut b = extended();
            let object = if ui { &mut b.ui } else { &mut b.map };
            *object.pointer_mut(path).unwrap() = new;
            assert!(compatible(&a, &mut b).is_err(), "{path}");
        }
        let mut b = extended();
        b.ui["catalog"].as_array_mut().unwrap().swap(0, 1);
        assert!(compatible(&a, &mut b).is_err());
        let mut b = extended();
        b.map["colliders"].as_array_mut().unwrap().clear();
        assert!(compatible(&a, &mut b).is_err());
    }
}
