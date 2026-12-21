//! Optional held-model emitters. A model change owns creation and removal.
//! Sampling time belongs to the character, never to the number of cameras.
use super::{CaptureMesh, Gear, Result};
use crate::renderer::inspect::InspectSource;
use crate::{
    held_parts::{HeldBank, HeldItem, ParticlePose},
    item_billboards::{Camera, Light, Projection, Quad, Vertex},
    item_emitters::{Emitters, Group, Key, Step},
    item_particles::{Bundle, Forces, LIMIT, Node, ParticleBank, Source, View, Visibility},
};
use glam::{Mat3, Mat4, Quat, Vec3};
use native_engine::inventory::{DefinitionId, ItemId};
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pins {
    json_sha256: String,
    rgba_sha256: String,
}

const VIEWS: [View; 3] = [View::First, View::Third, View::Inspect];

fn source(item: &HeldItem, view: View) -> Result<Source<'_>> {
    let a = item
        .particle_anchor()
        .ok_or("Missing held particle anchor")?;
    Ok(Source {
        id: item.id,
        asset_guid: &item.guid,
        model_guid: &a.model_guid,
        anchor: &a.prefab_path,
        node: Node::Equip {
            parent: a.parent,
            node: a.node,
        },
        view,
    })
}

impl Pins {
    pub(super) fn install(&self, profile: &Path, held: &HeldBank) -> Result<Steam> {
        self.install_at(&profile.with_file_name("held").join("particles"), held)
    }

    pub(super) fn install_at(&self, root: &Path, held: &HeldBank) -> Result<Steam> {
        let bank = ParticleBank::load(Some(Bundle {
            root,
            json_sha256: &self.json_sha256,
            rgba_sha256: &self.rgba_sha256,
        }))?
        .ok_or("Missing particle bank")?;
        // Cross-check both directions before the profile becomes visible.
        for id in bank.definitions() {
            let item = held
                .item(id)
                .ok_or("Particle recipe outside held catalog")?;
            bank.spawn(source(item, View::First)?, 0, Forces::default())?
                .ok_or("Unbound held particle recipe")?;
        }
        if bank.definitions().len()
            != held
                .items()
                .iter()
                .filter(|i| i.particle_anchor().is_some())
                .count()
        {
            return Err("Missing recipe for marked held model".into());
        }
        Ok(Steam {
            emitters: Emitters::new(Some(bank)),
            sequence: 0,
            active: None,
            quads: [[Vertex::default(); 4]; LIMIT],
            count: 0,
            portrait: [[Vertex::default(); 4]; LIMIT],
            portrait_count: 0,
            depth: 0.,
        })
    }
}

struct Active {
    keys: [Key; 3],
    time: Option<f64>,
    frame: u64,
    mesh_from_node: Mat4,
}

pub(super) struct Steam {
    emitters: Emitters,
    sequence: u64,
    active: Option<Active>,
    quads: [Quad; LIMIT],
    count: usize,
    // Inspect is submitted in the same frame as the world or the hands.
    portrait: [Quad; LIMIT],
    portrait_count: usize,
    depth: f32,
}

impl Steam {
    pub(super) fn attach_if_needed(
        &mut self,
        item: &HeldItem,
    ) -> std::result::Result<(), crate::held_parts::Error> {
        if self.active.is_none()
            && item.particle_anchor().is_some()
            && self.select(Some(item)).is_err()
        {
            // A partial set of emitter keys must not survive the failure.
            self.emitters.clear();
            return Err(crate::held_parts::Error::Invalid(
                "held emitter attachment failed",
            ));
        }
        Ok(())
    }

    fn select(&mut self, item: Option<&HeldItem>) -> Result<()> {
        self.count = 0;
        self.portrait_count = 0;
        if let Some(old) = self.active.take() {
            for key in old.keys {
                self.emitters.remove(key)?;
            }
        }
        let Some(item) = item.filter(|i| i.particle_anchor().is_some()) else {
            return Ok(());
        };
        let mut keys = [Key(0); 3];
        for (i, view) in VIEWS.into_iter().enumerate() {
            self.sequence = self.sequence.checked_add(1).ok_or("Emitter key overflow")?;
            let key = Key(self.sequence);
            if !self
                .emitters
                .attach(key, source(item, view)?, key.0, Forces::default())?
            {
                return Err("Missing held emitter".into());
            }
            keys[i] = key;
        }
        self.active = Some(Active {
            keys,
            time: None,
            frame: 0,
            mesh_from_node: Mat4::IDENTITY,
        });
        Ok(())
    }

    fn step(&mut self, time: f64, joint: Mat4, scale: Vec3, pose: ParticlePose) -> Result<()> {
        let active = self.active.as_mut().ok_or("Missing active emitter")?;
        self.count = 0;
        self.portrait_count = 0;
        // Motion::bind requires an identity socket. Sign changes in the hook
        // and its children are part of the forward transform only.
        active.mesh_from_node = joint * Mat4::from_scale(scale) * pose.hook_from_node;
        let dt = crate::item_emitters::presentation_step(&mut active.time, time, 60.)
            .ok_or("Invalid character particle clock")?;
        if dt == 0. {
            return Ok(());
        }
        // Only the skeleton contributes this basis. Neither a shrinking
        // mesh nor the hook scale may enter the world acceleration frame.
        let unit = Mat3::from_mat4(joint);
        let basis = Mat3::from_cols(
            unit.x_axis.normalize(),
            unit.y_axis.normalize(),
            unit.z_axis.normalize(),
        );
        if !basis.is_finite() || (basis.determinant() - 1.).abs() > 0.001 {
            return Err("Invalid rigid particle joint".into());
        }
        let forces = Forces {
            // The only world force is vertical, invariant to character yaw.
            world_rotation: (Quat::from_mat3(&basis) * pose.rotation).normalize(),
            external_world: Vec3::ZERO,
        };
        active.frame += 1;
        for key in active.keys {
            self.emitters.step(
                key,
                active.frame,
                Step::Advance {
                    seconds: dt,
                    time_scale: 1.,
                    forces,
                },
            )?;
        }
        Ok(())
    }

    fn group(key: Key, mesh_from_node: Mat4, layer_mask: u32) -> Group {
        Group {
            key,
            world_from_node: mesh_from_node,
            // The held renderer currently publishes LOD0 only. A single
            // model in this pass needs no depth ordering with other models.
            visibility: Visibility {
                model_active: true,
                camera_open: true,
                layer_mask,
                lod: 0,
            },
            depth: 0.,
        }
    }

    fn prepare(&mut self, first: bool, camera: &Camera, light: Light) -> Result<()> {
        self.count = 0;
        let Some(active) = &self.active else {
            return Ok(());
        };
        let (key, layer) = if first {
            (active.keys[0], 11)
        } else {
            (active.keys[1], 10)
        };
        let group = Self::group(key, active.mesh_from_node, 1 << layer);
        self.count = self
            .emitters
            .collect(camera, light, &[group], &mut self.quads)?;
        Ok(())
    }
}

impl Gear {
    pub(in crate::character_capture) fn select_particles(
        &mut self,
        held: Option<(ItemId, DefinitionId)>,
    ) -> Result<()> {
        if held != self.active.held {
            // An instance can change while the definition remains the same.
            self.clear_particles()?;
        }
        Ok(())
    }

    pub(super) fn clear_particles(&mut self) -> Result<()> {
        if let Some(steam) = &mut self.particles {
            steam.select(None)?;
        }
        Ok(())
    }

    pub(in crate::character_capture) fn step_particles(
        &mut self,
        mesh: &CaptureMesh,
        ticks: u64,
        alpha: f32,
    ) -> Result<()> {
        let Some(steam) = self.particles.as_mut().filter(|s| s.active.is_some()) else {
            return Ok(());
        };
        let index = self.selected.ok_or("Missing active particle model")?;
        let joint = self.models[index].hand.joint;
        steam.step(
            ticks as f64 + f64::from(alpha),
            Mat4::from_cols_array(&mesh.joint_in_mesh(joint)?.to_cols()),
            mesh.attachment_scale(joint)?.into(),
            self.pose.particle.ok_or("Missing active particle pose")?,
        )
    }

    pub(in crate::character_capture) fn particle_bank(&self) -> Option<&ParticleBank> {
        self.particles.as_ref()?.emitters.bank()
    }

    pub(in crate::character_capture) fn inspect_source(&self) -> Option<InspectSource> {
        let active = self.particles.as_ref()?.active.as_ref()?;
        Some(InspectSource {
            key: active.keys[2],
            mesh_from_node: active.mesh_from_node,
        })
    }

    pub(in crate::character_capture) fn prepare_portrait(
        &mut self,
        pass: Option<(InspectSource, &Camera)>,
    ) -> Result<()> {
        let Some(steam) = &mut self.particles else {
            return Ok(());
        };
        steam.portrait_count = 0;
        // A page may still slide out after a drop or a replacement with
        // another copy of the same item. Never reuse that old emitter.
        if let Some((pose, camera)) = pass
            && steam.active.as_ref().is_some_and(|a| a.keys[2] == pose.key)
        {
            let group = Steam::group(pose.key, pose.mesh_from_node, 1 << 13);
            let light = Light {
                toward_light: Vec3::Y,
                ambient: Vec3::ONE,
                direct: Vec3::ZERO,
            };
            steam.portrait_count =
                steam
                    .emitters
                    .collect(camera, light, &[group], &mut steam.portrait)?;
        }
        Ok(())
    }

    pub(in crate::character_capture) fn portrait_quads(&self) -> &[Quad] {
        self.particles
            .as_ref()
            .map_or(&[], |s| &s.portrait[..s.portrait_count])
    }

    pub(in crate::character_capture) fn particle_depth(&self) -> f32 {
        self.particles.as_ref().map_or(0., |s| s.depth)
    }

    pub(in crate::character_capture) fn particle_quads(&self) -> &[Quad] {
        self.particles.as_ref().map_or(&[], |s| &s.quads[..s.count])
    }

    pub(in crate::character_capture) fn has_particles(&self) -> bool {
        self.particles.as_ref().is_some_and(|s| s.active.is_some())
    }

    pub(in crate::character_capture) fn prepare_particles(
        &mut self,
        first: bool,
        clip_from_mesh: Mat4,
        extent: [u32; 2],
        light: Option<[f32; 4]>,
    ) -> Result<&[Quad]> {
        let Some(steam) = &mut self.particles else {
            return Ok(&[]);
        };
        let camera = Camera::new(
            clip_from_mesh,
            Projection::Perspective,
            extent.map(|v| v as f32),
        )?;
        let [x, y, z, ambient] = light.unwrap_or([0., 1., 0., 1.]);
        let light = Light {
            toward_light: Vec3::new(x, y, z),
            ambient: Vec3::splat(ambient),
            direct: Vec3::splat(1. - ambient),
        };
        steam.depth = steam.active.as_ref().map_or(0., |active| {
            clip_from_mesh.row(3).dot(active.mesh_from_node.w_axis)
        });
        steam.prepare(first, &camera, light)?;
        Ok(&steam.quads[..steam.count])
    }
}

#[cfg(test)]
impl Gear {
    pub(in crate::character_capture) fn particle_clocks(&self) -> Option<[(u64, f64, usize); 3]> {
        let steam = self.particles.as_ref()?;
        let active = steam.active.as_ref()?;
        Some(active.keys.map(|key| {
            let item = steam.emitters.get(key).unwrap();
            (key.0, item.elapsed(), item.alive())
        }))
    }
}

#[test]
#[ignore = "isolated pinned 170-model catalog and CONTENT-063 files"]
fn local_steam_rejects_missing_models_and_replaced_inputs() {
    let path = std::path::PathBuf::from(std::env::var_os("NATIVE_STEAM_PROFILE").unwrap())
        .join("inventory/equipment.json");
    let bank: super::Bank = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let mut pins = bank.particles.unwrap();
    let held = |ids: Option<&[u16]>| {
        HeldBank::load(
            &path.with_file_name("held").join("held.json"),
            bank.held_sha256.as_ref().unwrap(),
            ids,
        )
        .unwrap()
    };
    assert!(pins.install(&path, &held(Some(&[1931, 1938]))).is_err());
    let models = held(None);
    let mut steam = pins.install(&path, &models).unwrap();
    assert_eq!(steam.emitters.bank().unwrap().size(), [8, 8]);
    for item in models.items() {
        steam.select(Some(item)).unwrap();
        assert_eq!(
            steam.active.is_some(),
            matches!(item.id, 1931 | 1938 | 1978)
        );
    }
    steam.select(models.item(1931)).unwrap();
    let pose = ParticlePose {
        hook_from_node: Mat4::IDENTITY,
        rotation: Quat::IDENTITY,
    };
    let keys = steam.active.as_ref().unwrap().keys;
    let elapsed = |s: &Steam| keys.map(|k| s.emitters.get(k).unwrap().elapsed());
    let initial = elapsed(&steam);
    for t in [10., 671.] {
        steam.step(t, Mat4::IDENTITY, Vec3::ONE, pose).unwrap();
        assert_eq!(elapsed(&steam), initial);
    }
    for t in [670., f64::NAN] {
        assert!(steam.step(t, Mat4::IDENTITY, Vec3::ONE, pose).is_err());
    }
    steam.step(672., Mat4::IDENTITY, Vec3::ONE, pose).unwrap();
    for (old, new) in initial.into_iter().zip(elapsed(&steam)) {
        assert!((new - old - 1. / 60.).abs() < 1e-6);
    }
    let old = steam.emitters.slot_bytes();
    assert!(old > 0);
    for id in [1931, 1931, 1938, 1978, 1129, 14] {
        steam.select(models.item(id)).unwrap();
        assert_eq!(steam.emitters.slot_bytes(), old);
    }
    std::mem::swap(&mut pins.rgba_sha256, &mut pins.json_sha256);
    assert!(pins.install(&path, &models).is_err());
    std::mem::swap(&mut pins.rgba_sha256, &mut pins.json_sha256);
    pins.rgba_sha256 = "0".repeat(64);
    assert!(pins.install(&path, &models).is_err());
}
