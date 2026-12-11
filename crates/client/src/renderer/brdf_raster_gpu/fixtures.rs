//! Author-created NativeWorld fixtures, not a second runtime scene format.

use glam::{Mat4, Vec3};
use serde::Serialize;

pub(super) const CLEAR: [f32; 4] = [-17.0, -19.0, -23.0, -29.0];

#[repr(C)]
#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct Camera {
    pub eye: [f32; 3],
    pub target: [f32; 3],
    pub up: [f32; 3],
    pub vertical_fov_radians: f32,
    pub near: f32,
    pub far: f32,
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct Fixture {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub camera: Camera,
    pub view_projection: [f32; 16],
    pub eye: [f32; 3],
    pub albedo: [f32; 3],
    pub specular: [f32; 3],
    pub smoothness: f32,
    pub light_direction: [f32; 3],
    pub light_rgb: [f32; 3],
    pub indirect_diffuse: [f32; 3],
}

impl Fixture {
    pub fn vertex_bytes(&self) -> Vec<u8> {
        self.vertices
            .iter()
            .flat_map(|v| v.position.into_iter().chain(v.normal))
            .flat_map(f32::to_le_bytes)
            .collect()
    }

    pub fn index_bytes(&self) -> Vec<u8> {
        self.indices.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    pub fn uniform_bytes(&self) -> Vec<u8> {
        let vectors = [
            [self.eye[0], self.eye[1], self.eye[2], 0.0],
            [self.albedo[0], self.albedo[1], self.albedo[2], 0.0],
            [
                self.specular[0],
                self.specular[1],
                self.specular[2],
                self.smoothness,
            ],
            [
                self.light_direction[0],
                self.light_direction[1],
                self.light_direction[2],
                0.0,
            ],
            [self.light_rgb[0], self.light_rgb[1], self.light_rgb[2], 0.0],
            [
                self.indirect_diffuse[0],
                self.indirect_diffuse[1],
                self.indirect_diffuse[2],
                0.0,
            ],
        ];
        self.view_projection
            .into_iter()
            .chain(vectors.into_iter().flatten())
            .flat_map(f32::to_le_bytes)
            .collect()
    }
}

fn fixture(name: &str, oblique: bool) -> Fixture {
    let eye = if oblique {
        [1.1, 0.6, 3.2]
    } else {
        [0.0, 0.0, 3.0]
    };
    let camera = Camera {
        eye,
        target: [0.1, 0.05, 0.0],
        up: [0.0, 1.0, 0.0],
        vertical_fov_radians: 55.0f32.to_radians(),
        near: 0.1,
        far: 20.0,
    };
    let width = 48;
    let height = 40;
    let projection = Mat4::perspective_rh(
        camera.vertical_fov_radians,
        width as f32 / height as f32,
        camera.near,
        camera.far,
    );
    let view = Mat4::look_at_rh(
        Vec3::from_array(eye),
        Vec3::from_array(camera.target),
        Vec3::from_array(camera.up),
    );
    // Frozen from the CPU-only glam calculation before first GPU execution.
    // Keep uploaded bits stable across platform math libraries. The live glam
    // convention and independent scalar f64 camera derivation are cross-checked,
    // but neither silently replaces these pinned calibration inputs.
    let view_projection = if oblique {
        [
            0x3fc393d6, 0xbdbdf814, 0xbe9775ac, 0xbe96b3cd, 0x00000000, 0x3ff2a46e, 0xbe269b0a,
            0xbe25c5c8, 0xbef478cc, 0xbe97f9aa, 0xbf7255e0, 0xbf711faf, 0xbe1c764d, 0xbdaf1dfd,
            0x40568277, 0x405bd64a,
        ]
    } else {
        [
            0x3fccca7f, 0xba8bb501, 0x3d091fcf, 0x3d08704a, 0x00000000, 0x3ff5da02, 0x3c891fcf,
            0x3c88704a, 0x3d5a719a, 0x3d02f9af, 0xbf808dd2, 0xbf7fd28a, 0xbe23d534, 0xbdc47687,
            0x403a6619, 0x403fdde8,
        ]
    }
    .map(f32::from_bits);
    assert!(
        view_projection
            .into_iter()
            .zip((projection * view).to_cols_array())
            .all(|(pinned, computed)| (pinned - computed).abs() < 2e-6)
    );
    let positions = if oblique {
        [[-1.0, -0.8, 0.4], [1.15, -0.6, -0.5], [-0.3, 1.1, 0.2]]
    } else {
        [[-1.1, -0.8, 0.0], [1.2, -0.55, 0.0], [-0.35, 1.05, 0.0]]
    };
    let normals = if oblique {
        [[0.0, 0.0, 2.0], [0.7, 0.0, 1.1], [-0.2, 0.9, 1.4]]
    } else {
        [[0.0, 0.0, 1.0]; 3]
    };
    Fixture {
        name: name.into(),
        width,
        height,
        vertices: positions
            .into_iter()
            .zip(normals)
            .map(|(position, normal)| Vertex { position, normal })
            .collect(),
        indices: vec![0, 1, 2],
        camera,
        view_projection,
        eye,
        albedo: [0.65, 0.45, 0.2],
        specular: [0.07, 0.03, 0.02],
        smoothness: 0.6,
        light_direction: [0x3e9badd4, 0x3ec828a2, 0x3f5e660a].map(f32::from_bits),
        light_rgb: [1.1, 0.85, 0.65],
        indirect_diffuse: [0.03, 0.04, 0.02],
    }
}

pub(super) fn fixtures() -> Vec<Fixture> {
    let front = fixture("constant-front-asymmetric", false);
    let oblique = fixture("oblique-different-w-authored-normals", true);
    let mut zero_front = fixture("specular0-front-rough", false);
    zero_front.specular = [0.0; 3];
    zero_front.smoothness = 0.0;
    // Deliberately oblique light makes the retained Disney diffuse distinguishable
    // from a Lambert replacement by substantially more than the frozen RGB gate.
    zero_front.light_direction = [0x3f646bb8, 0x3e865d7b, 0x3ebc1c79].map(f32::from_bits);
    // Keep the SAME authored geometry/material/normal/light, change only camera.
    let mut zero_oblique = zero_front.clone();
    zero_oblique.name = "specular0-oblique-rough".into();
    let oblique_camera = fixture("unused", true);
    zero_oblique.camera = oblique_camera.camera;
    zero_oblique.eye = oblique_camera.eye;
    zero_oblique.view_projection = oblique_camera.view_projection;
    let mut zero_smooth = zero_oblique.clone();
    zero_smooth.name = "specular0-oblique-smooth".into();
    zero_smooth.smoothness = 0.75;
    let mut hdr = front.clone();
    hdr.name = "linear-hdr-direct".into();
    hdr.light_rgb = [9.0, 6.0, 4.0];
    vec![front, oblique, zero_front, zero_oblique, zero_smooth, hdr]
}
