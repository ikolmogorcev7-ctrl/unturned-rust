//! Bind the authored item tracks once. A shared pair of arm curves is
//! insufficient to identify an item action. For example, two Equip clips
//! can move the arms identically but address different children.
use super::{Bank, Model, Result};
use crate::held_parts::{Action, HeldBank, HeldItem, Hook};
use native_engine::inventory::DefinitionId;
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Parts {
    guid: String,
    actions: Vec<Link>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Link {
    role: Action,
    arms: String,
    path_id: i64,
}

impl Parts {
    pub(crate) fn matches(&self, role: Action, arms: &str) -> bool {
        self.actions
            .iter()
            .any(|a| a.role == role && a.arms == arms)
    }
}

pub(super) struct Motion {
    pub(super) bank: HeldBank,
    // No strings, file reads, hierarchy search or allocations while drawing.
    slots: BTreeMap<(DefinitionId, usize), Action>,
}

fn check_mesh(model: &Model, item: &HeldItem, compact: bool) -> Result<Option<[usize; 2]>> {
    let joint = match item.hook {
        Hook::LeftHook => 28,
        Hook::RightHook => 29,
    };
    // GPU-051 already installs the root, including its initial quarter turn.
    // The remaining transform is the sampled hook and its signed scale only.
    if model.hand.joint != joint
        || model.hand.offset != [0.; 3]
        || model.hand.rotation != [0., 0., 0., 1.]
        || model.stow.iter().any(Option::is_some)
        || model.sprint.is_some()
        || (!compact && model.shape.vertices.len() != item.vertex_count())
    {
        return Err("Invalid moving item attachment".into());
    }
    let indices = item.parts().iter().flat_map(|part| {
        part.mesh
            .indices
            .iter()
            .map(move |i| *i + part.first_vertex as u32)
    });
    if compact {
        return Ok(Some([
            item.vertex_count(),
            item.parts().iter().map(|p| p.mesh.indices.len()).sum(),
        ]));
    }
    if !indices.eq(model.shape.indices.iter().copied()) {
        return Err("Moving item index order mismatch".into());
    }
    Ok(None)
}

impl Motion {
    pub(super) fn pack(&self, profile: &Path, pin: &str) -> Result<crate::held_upload::HeldUpload> {
        use crate::{
            character_cpu::{parse_generation, read_input},
            held_mips::MAX_PACK_BYTES,
            held_upload::{HeldUpload, Levels},
        };
        let path = profile.with_file_name("held").join("levels.bin");
        let bytes = read_input(
            &path,
            "held texture levels",
            MAX_PACK_BYTES,
            Some(parse_generation(pin)?),
        )?;
        Ok(HeldUpload::prepare(
            &self.bank,
            None,
            512,
            Levels::Packed {
                bytes: &bytes,
                sha256: pin,
            },
        )?)
    }

    pub(super) fn bind(
        bank: &mut Bank,
        profile: &Path,
        slot: impl Fn(&str) -> Result<(usize, u32)>,
    ) -> Result<Option<Self>> {
        let ids: Vec<_> = bank
            .models
            .iter()
            .filter(|m| m.parts.is_some())
            .map(|m| m.kind)
            .collect();
        let Some(hash) = &bank.held_sha256 else {
            if ids.is_empty() {
                return Ok(None);
            }
            return Err("Missing held index digest".into());
        };
        let held = HeldBank::load(
            &profile.with_file_name("held").join("held.json"),
            hash,
            Some(&ids),
        )?;
        let mut slots = BTreeMap::new();
        for m in &mut bank.models {
            let Some(parts) = &m.parts else { continue };
            let item = held.item(m.kind).ok_or("Missing moving item")?;
            m.compact = check_mesh(m, item, m.uses_bank_mesh(bank.schema)?)?;
            if parts.guid != item.guid
                || parts.actions.len() > 4
                || parts.actions.len() != item.actions().iter().filter(|a| a.enabled).count()
                || !parts.matches(Action::Equip, &m.action)
            {
                return Err("Moving item identity or Equip mismatch".into());
            }
            for (i, link) in parts.actions.iter().enumerate() {
                let (index, duration) = slot(&link.arms)?;
                let action = item
                    .action(link.role)
                    .ok_or("Unavailable moving item action")?;
                if action.clip_path_id != link.path_id
                    || u32::from(action.duration_ticks) != duration
                    || parts.actions[..i].iter().any(|a| a.role == link.role)
                    || slots.insert((m.kind, index), link.role).is_some()
                {
                    return Err("Moving item clip mismatch".into());
                }
            }
            if m.compact.is_none() {
                item.sample(Action::Rest, 0., &mut m.shape.vertices)?;
            }
        }
        Ok(Some(Self { bank: held, slots }))
    }

    pub(super) fn rest(&self, kind: DefinitionId, out: &mut [[f32; 3]]) -> Result<()> {
        Ok(self.bank.sample(kind, Action::Rest, 0., out)?)
    }

    pub(super) fn sample(
        &self,
        model: &mut Model,
        phase: Option<(usize, f32)>,
    ) -> Result<crate::held_parts::HeldPose> {
        let item = self.bank.item(model.kind).ok_or("Missing moving item")?;
        let (role, tick) = if let Some((slot, time)) = phase {
            (
                *self
                    .slots
                    .get(&(model.kind, slot))
                    .ok_or("Unbound moving item action")?,
                f64::from(time),
            )
        } else {
            (Action::Rest, 0.)
        };
        // Same model positions feed the portrait, viewmodel and third person.
        // Overwrite from rest each time, never multiply last frame's result.
        Ok(item.sample_pose(role, tick, &mut model.shape.vertices)?)
    }
}

#[test]
#[ignore = "local moving-item kit with actions and original submeshes"]
fn local_can_rejects_mismatched_clocks_identity_mesh_and_mount() {
    use serde_json::json;
    let profile = std::path::PathBuf::from(std::env::var_os("NATIVE_INTERACTION_PROFILE").unwrap())
        .join("inventory/equipment.json");
    let mut raw: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&profile).unwrap()).unwrap();
    raw["models"]
        .as_array_mut()
        .unwrap()
        .retain(|m| m["kind"] == 13);
    let resolve = |value: &serde_json::Value, duration, index| {
        let mut bank: Bank = serde_json::from_value(value.clone()).unwrap();
        let equip = bank.models[0].action.clone();
        Motion::bind(&mut bank, &profile, |name| {
            Ok(if name == equip {
                (0, 30)
            } else {
                (index, duration)
            })
        })
    };
    assert!(resolve(&raw, 322, 1).unwrap().is_some());
    assert!(resolve(&raw, 321, 1).is_err());
    assert!(resolve(&raw, 322, 0).is_err());
    for (path, replacement) in [
        ("/held_sha256", json!("0".repeat(64))),
        ("/models/0/parts/actions/1/path_id", json!(0)),
        ("/models/0/parts/guid", json!("0".repeat(32))),
        (
            "/models/0/hand/rotation",
            json!([0, 0, 0.70710677, 0.70710677]),
        ),
        ("/models/0/hand/joint", json!(28)),
        (
            "/models/0/stow/0",
            json!({"joint":29,"rotation":[0,0,0,1],"offset":[0,0,0]}),
        ),
    ] {
        let mut altered = raw.clone();
        *altered.pointer_mut(path).unwrap() = replacement;
        assert!(resolve(&altered, 322, 1).is_err(), "{path}");
    }
    let mut altered = raw.clone();
    if raw["schema"] == 4 {
        altered["models"][0]["shape"] = json!({"vertices":[],"indices":[9999]});
    } else {
        altered["models"][0]["shape"]["indices"][0] = json!(9999);
    }
    assert!(resolve(&altered, 322, 1).is_err());
    raw["models"][0]["parts"]["actions"]
        .as_array_mut()
        .unwrap()
        .pop();
    assert!(resolve(&raw, 322, 1).is_err());
}
