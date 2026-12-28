//! A first-person mesh sharing the active character's vertices and pose.
//! The importer matches triangle corners (position, UV, joints and weights).
//! Only the projection and a subset of triangles differ at draw time.
mod sway;
use crate::character_cpu::{CaptureMesh, parse_generation, read_input};
use glam::{Mat4, Quat};
use native_engine::rig::Affine;
use serde::Deserialize;
use std::path::Path;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    schema: u8,
    generation: String,
    skin_ordinal: usize,
    anchor: usize,
    offset: [f32; 3],
    rotation: [f32; 4],
    fov_y: f32,
    near: f32,
    far: f32,
    triangles: Vec<u32>,
}

/// Keep original triangle order within each group. The first-person subset
/// is a prefix of the full mesh, so switching views never uploads indices.
fn partition(source: &mut [u32], ids: &[u32]) -> Result<u32> {
    let count = source.len() / 3;
    if !source.len().is_multiple_of(3)
        || ids.is_empty()
        || ids.len() >= count
        || ids.windows(2).any(|p| p[0] >= p[1])
        || ids[ids.len() - 1] as usize >= count
    {
        return Err("Invalid first-person triangle subset".into());
    }
    let limit = u32::try_from(ids.len() * 3)?;
    let mut reordered = Vec::new();
    reordered.try_reserve_exact(source.len())?;
    for &i in ids {
        let start = i as usize * 3;
        reordered.extend_from_slice(&source[start..start + 3]);
    }
    let mut selected = ids.iter().copied().peekable();
    for (i, face) in source.as_chunks::<3>().0.iter().enumerate() {
        if selected.next_if_eq(&(i as u32)).is_none() {
            reordered.extend_from_slice(face);
        }
    }
    source.copy_from_slice(&reordered);
    Ok(limit)
}

pub(crate) struct Viewmodel {
    anchor: usize,
    local_camera: Affine,
    climbing: bool,
    tilt: Quat,
    sway: sway::Sway,
    held_alpha: Option<f32>,
    fov: f32,
    near: f32,
    far: f32,
    pub indices: u32,
}

impl Profile {
    fn parse(bytes: &[u8], generation: [u8; 32], ordinal: usize) -> Result<Self> {
        if bytes.trim_ascii_start().first() != Some(&b'{') {
            return Err("Expected viewmodel object".into());
        }
        let p: Self = serde_json::from_slice(bytes)?;
        if p.schema != 1
            || parse_generation(&p.generation)? != generation
            || p.skin_ordinal != ordinal
            || !(1.0..=179.0).contains(&p.fov_y)
            || !(0.001..=1.0).contains(&p.near)
            || !(p.near..=1000.).contains(&p.far)
            || p.near >= p.far
            || p.offset.iter().any(|v| !v.is_finite() || v.abs() > 10.)
            || (p.rotation.iter().map(|q| q * q).sum::<f32>() - 1.).abs() > 1e-4
        {
            return Err("Incompatible viewmodel geometry or projection".into());
        }
        Ok(p)
    }
}

impl Viewmodel {
    pub fn load(path: &Path, digest: [u8; 32], mesh: &mut CaptureMesh) -> Result<Self> {
        // At most 50k triangle ordinals on the existing bounded mesh.
        let bytes = read_input(path, "viewmodel", 512 * 1024, Some(digest))?;
        let p = Profile::parse(&bytes, mesh.generation, mesh.skin_ordinal)?;
        mesh.joint_in_mesh(p.anchor)?;
        let local_camera = Affine::from_trs(p.offset, p.rotation, [1.; 3])?;
        Ok(Self {
            anchor: p.anchor,
            local_camera,
            climbing: false,
            tilt: Quat::IDENTITY,
            sway: sway::Sway::default(),
            held_alpha: None,
            fov: p.fov_y.to_radians(),
            near: p.near,
            far: p.far,
            indices: partition(mesh.indices_mut(), &p.triangles)?,
        })
    }

    pub(crate) fn sway_phase(&self) -> native_host::session_save::imported::SwayPhase {
        self.sway.phase()
    }

    pub(crate) fn resume_sway(&mut self, phase: &native_host::session_save::imported::SwayPhase) {
        self.sway = sway::Sway::resume(phase);
    }

    pub fn record_sway(
        &mut self,
        motion: &native_engine::player::MotionState,
        wish: [f32; 2],
        yaw: f32,
    ) {
        if self.climbing {
            self.sway = sway::Sway::default();
        } else {
            self.sway.record(motion, wish, yaw);
        }
    }

    pub fn present_sway(&mut self, alpha: f32, held: bool) {
        self.held_alpha = (held && !self.climbing).then_some(alpha);
    }

    pub fn set_climbing(&mut self, climbing: bool) {
        self.climbing = climbing;
    }

    /// SDK PlayerAnimator.cs:1522-1528. In the native camera basis positive
    /// pitch lifts the sight line. The scene projection itself stays unchanged.
    pub fn update_camera(&mut self, pitch: f32, yaw: f32, dt: f32) {
        if !self.climbing {
            self.sway.turn(pitch, yaw, dt);
        }
        self.tilt = if self.climbing {
            let goal = Quat::from_rotation_x(pitch * 60. / crate::renderer::PLAYER_FOV);
            self.tilt.lerp(goal, (8. * dt).clamp(0., 1.))
        } else {
            Quat::IDENTITY
        };
    }

    pub fn projection(&self, mesh: &CaptureMesh, extent: [u32; 2]) -> Result<Mat4> {
        let (offset, rotation) = self
            .held_alpha
            .map_or(([0.; 3], self.tilt), |alpha| self.sway.sample(alpha));
        let camera = mesh
            .joint_in_mesh(self.anchor)?
            .compose(self.local_camera)?
            .compose(Affine::from_trs(offset, rotation.to_array(), [1.; 3])?)?;
        self.project_from(camera, extent)
    }

    fn project_from(&self, camera: Affine, [width, height]: [u32; 2]) -> Result<Mat4> {
        if width == 0 || height == 0 {
            return Err("Empty viewmodel extent".into());
        }
        let view = Mat4::from_cols_array(&camera.inverse()?.to_cols());
        let projection =
            Mat4::perspective_rh(self.fov, width as f32 / height as f32, self.near, self.far);
        Ok(projection * view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn subset_is_a_permutation_and_invalid_ids_do_not_mutate() {
        let mut data = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        let before = data;
        for ids in [&[][..], &[0, 0], &[2, 1], &[4], &[0, 1, 2, 3], &[u32::MAX]] {
            assert!(partition(&mut data, ids).is_err());
            assert_eq!(data, before);
        }
        assert_eq!(partition(&mut data, &[1, 3]).unwrap(), 6);
        assert_eq!(data, [4, 5, 6, 10, 11, 12, 1, 2, 3, 7, 8, 9]);
    }
    #[test]
    fn rejects_other_generations_skins_and_invalid_cameras() {
        let data = serde_json::json!({"schema":1,"generation":"00".repeat(32),"skin_ordinal":0,"anchor":2,
            "offset":[0,0,0],"rotation":[0,0,0,1],"fov_y":60,"near":0.01,"far":256,"triangles":[1]});
        let bytes = serde_json::to_vec(&data).unwrap();
        assert!(Profile::parse(&bytes, [0; 32], 0).is_ok());
        assert!(Profile::parse(&bytes, [1; 32], 0).is_err());
        assert!(Profile::parse(&bytes, [0; 32], 1).is_err());
        for (field, v) in [
            ("near", 0),
            ("far", 0),
            ("fov_y", 180),
            ("schema", 2),
            ("extra", 1),
        ] {
            let mut bad = data.clone();
            bad[field] = v.into();
            assert!(Profile::parse(&serde_json::to_vec(&bad).unwrap(), [0; 32], 0).is_err());
        }
    }
    #[test]
    fn viewmodel_keeps_vertical_framing_and_aspect_without_world_camera_motion() {
        let mut v = Viewmodel {
            anchor: 0,
            local_camera: Affine::IDENTITY,
            climbing: false,
            tilt: Quat::IDENTITY,
            sway: sway::Sway::default(),
            held_alpha: None,
            fov: 60f32.to_radians(),
            near: 0.01,
            far: 256.,
            indices: 3,
        };
        let eye = Affine::from_trs([0., 1., 0.], [0., 0., 0., 1.], [1.; 3]).unwrap();
        assert!(v.project_from(eye, [1, 0]).is_err());
        v.set_climbing(true);
        for hz in [30, 60, 144] {
            v.tilt = Quat::IDENTITY;
            for _ in 0..hz {
                v.update_camera(45f32.to_radians(), 0., 1. / hz as f32);
            }
            assert!((v.tilt * glam::Vec3::NEG_Z).y > 0.45);
            assert!(
                v.tilt
                    .angle_between(Quat::from_rotation_x(27f32.to_radians()))
                    < 0.001
            );
        }
        v.set_climbing(false);
        v.update_camera(0.7, 0., 1. / 60.);
        assert_eq!(v.tilt, Quat::IDENTITY);
        for extent in [[1280, 720], [3440, 1440], [800, 600]] {
            let vp = v.project_from(eye, extent).unwrap();
            let p = vp.project_point3(glam::vec3(0.25, 1.25, -1.));
            assert!((p.y - 0.4330127).abs() < 1e-5);
            assert!((p.x * extent[0] as f32 - p.y * extent[1] as f32).abs() < 0.001);
            assert!((0.0..1.0).contains(&p.z));
        }
    }
}
