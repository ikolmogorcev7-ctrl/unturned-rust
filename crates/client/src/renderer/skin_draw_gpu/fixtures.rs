//! Author-created two-pose native scenes. No original mesh/pose/animation data.
use super::super::skin_probe_gpu::draw_pack;
use super::codec::{self, Attribute, DrawScene, FrameInput};
use glam::{Mat4, Vec3};
use native_engine::rig::{
    Affine, Influences, Pose, PreparedSkin, Skeleton, SkinBinding, SkinOutput, SkinPalette,
};
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Clone, Debug, Serialize)]
pub(super) struct Camera {
    pub eye: [f32; 3],
    pub target: [f32; 3],
    pub up: [f32; 3],
    pub fov: f32,
    pub near: f32,
    pub far: f32,
}
#[derive(Clone, Debug)]
pub(super) struct PoseData {
    pub name: String,
    pub palette: Vec<[f32; 16]>,
    pub engine_positions: Vec<[f32; 3]>,
}
#[derive(Clone, Debug)]
pub(super) struct Scene {
    pub name: String,
    pub positions: Vec<[f32; 3]>,
    pub influence_indices: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    pub uv: Vec<[f32; 2]>,
    pub color: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
    pub renderer_world: [f32; 16],
    pub view_projection: [f32; 16],
    pub camera: Camera,
    pub poses: [PoseData; 2],
    pub construction: Value,
}
impl Scene {
    pub(super) fn draw_scene(&self) -> Result<DrawScene, String> {
        if self.positions.len() != self.influence_indices.len()
            || self.positions.len() != self.weights.len()
            || self.positions.len() != self.uv.len()
            || self.positions.len() != self.color.len()
        {
            return Err("draw typed position/influence/weight/UV/color exact counts".into());
        }
        let frame = |pose: &PoseData| -> Result<FrameInput, String> {
            let [header, palette, vertices] = draw_pack(
                &pose.palette,
                &self.positions,
                &self.influence_indices,
                &self.weights,
            )?;
            Ok(FrameInput {
                header,
                palette,
                vertices,
            })
        };
        let attrs: Vec<_> = self
            .uv
            .iter()
            .zip(&self.color)
            .map(|(&uv, &color)| Attribute { uv, color })
            .collect();
        Ok(DrawScene {
            name: self.name.clone(),
            frames: [frame(&self.poses[0])?, frame(&self.poses[1])?],
            static_attrs: codec::encode_static(&attrs),
            indices: codec::encode_indices(&self.indices),
            uniform: codec::encode_uniform(self.renderer_world, self.view_projection),
            width: 64,
            height: 64,
        })
    }
}

pub(super) fn scenes() -> Result<Vec<Scene>, String> {
    let renderer = Affine::from_rows([
        1., 0.125, 0., 0.25, 0., 1., 0.125, -0.125, 0., 0., 1., 0.25, 0., 0., 0., 1.,
    ])
    .map_err(|e| e.to_string())?;
    // Pinned uploaded projection*view. Camera is translated, axis-oriented RH,
    // focal2; dynamic glam reconstruction is only a declaration cross-check.
    let vp = [
        2.,
        0.,
        0.,
        0.,
        0.,
        2.,
        0.,
        0.,
        0.,
        0.,
        -8.0 / 7.0,
        -1.,
        -0.5,
        0.25,
        16.0 / 7.0,
        3.,
    ];
    let camera = Camera {
        eye: [0.25, -0.125, 3.],
        target: [0.25, -0.125, 0.],
        up: [0., 1., 0.],
        fov: 0.9272952,
        near: 1.,
        far: 8.,
    };
    let computed = Mat4::perspective_rh(camera.fov, 1., camera.near, camera.far)
        * Mat4::look_at_rh(
            Vec3::from_array(camera.eye),
            Vec3::from_array(camera.target),
            Vec3::from_array(camera.up),
        );
    if computed
        .to_cols_array()
        .iter()
        .zip(vp)
        .any(|(&a, b)| (a - b).abs() > 2e-6)
    {
        return Err("pinned RH camera convention mismatch".into());
    }
    let configurations = [
        (3usize, 1usize, [2u32, 0, 1]),
        (65, 17, [64, 3, 1]),
        (513, 17, [512, 7, 2]),
        (1024, 256, [1023, 19, 4]),
    ];
    let mut result = Vec::new();
    for (count, palette_count, triangle) in configurations {
        let name = format!("native-indexed-{count}");
        let mut positions = vec![[0., 0., 1.]; count];
        let corners = [
            [-0.375, -0.625, 1.5],
            [0.6875, -0.5625, 0.75],
            [-0.25, 0.375, 1.25],
        ];
        let corner_uv = [[0.125, 0.1875], [0.8125, 0.125], [0.25, 0.875]];
        let corner_color = [
            [1.5, 0.125, 0.25],
            [1.875, 0.375, 0.625],
            [1.25, 0.75, 0.1875],
        ];
        let mut uv = vec![[0.0625, 0.9375]; count];
        let mut color = vec![[0.25, 0.25, 0.25]; count];
        for (corner, &index) in triangle.iter().enumerate() {
            positions[index as usize] = corners[corner];
            uv[index as usize] = corner_uv[corner];
            color[index as usize] = corner_color[corner];
        }
        let slots = if palette_count == 1 {
            [0; 4]
        } else {
            [(palette_count - 1) as u16, 7, 3, 0]
        };
        let mut influence_indices = Vec::new();
        let mut weights = Vec::new();
        for vertex in 0..count {
            let mut ids = slots;
            let w = match vertex % 5 {
                0 => [0.125, 0.25, 0.375, 0.25],
                1 => {
                    ids[0] = 65535;
                    [-0., 0.25, 0.25, 0.5]
                }
                2 => {
                    ids[1] = 65535;
                    [0.25, 0., 0.25, 0.5]
                }
                3 => {
                    ids[2] = 65535;
                    [0.25, 0.25, -0., 0.5]
                }
                _ => {
                    ids[3] = 65535;
                    [0.25, 0.25, 0.5, 0.]
                }
            };
            influence_indices.push(ids);
            weights.push(w);
        }
        let root = palette_count + 1;
        let mut parents = vec![Some(0); palette_count + 2];
        parents[0] = Some(root);
        parents[root] = None;
        let skeleton = Skeleton::new(&parents).map_err(|e| e.to_string())?;
        let nodes: Vec<_> = (1..=palette_count).rev().collect();
        let binding = SkinBinding::new(
            skeleton.clone(),
            0,
            &nodes,
            &vec![Affine::IDENTITY; palette_count],
        )
        .map_err(|e| e.to_string())?;
        let mesh = PreparedSkin::new(
            binding.clone(),
            &positions,
            &influence_indices
                .iter()
                .zip(&weights)
                .map(|(&indices, &weights)| Influences { indices, weights })
                .collect::<Vec<_>>(),
        )
        .map_err(|e| e.to_string())?;
        let mut poses = Vec::new();
        for (pose_name, translation) in [
            ("A", [0.03125, 0.03125, -0.03125]),
            ("B", [0.09375, -0.03125, 0.03125]),
        ] {
            let mut local = vec![Affine::IDENTITY; palette_count + 2];
            local[0] = renderer;
            for (slot, &node) in nodes.iter().enumerate() {
                let offset = [
                    ((slot % 3) as f32 - 1.) / 256.,
                    ((slot % 5) as f32 - 2.) / 256.,
                    ((slot % 7) as f32 - 3.) / 256.,
                ];
                let t = std::array::from_fn(|c| translation[c] + offset[c]);
                local[node] =
                    Affine::from_trs(t, [0., 0., 0., 1.], [1.; 3]).map_err(|e| e.to_string())?;
            }
            let mut pose = Pose::new(skeleton.clone()).map_err(|e| e.to_string())?;
            pose.evaluate(&local, Affine::IDENTITY)
                .map_err(|e| e.to_string())?;
            let mut palette = SkinPalette::new(binding.clone()).map_err(|e| e.to_string())?;
            palette
                .update_with_renderer(&pose, renderer)
                .map_err(|e| e.to_string())?;
            let matrices = palette
                .matrices()
                .map_err(|e| e.to_string())?
                .iter()
                .map(|m| m.to_cols())
                .collect();
            let mut output = SkinOutput::new(&mesh).map_err(|e| e.to_string())?;
            mesh.deform_serial(&palette, &mut output)
                .map_err(|e| e.to_string())?;
            poses.push(PoseData {
                name: pose_name.into(),
                palette: matrices,
                engine_positions: output.positions().map_err(|e| e.to_string())?.to_vec(),
            });
        }
        result.push(Scene{name,positions,influence_indices,weights,uv,color,indices:triangle.to_vec(),renderer_world:renderer.to_cols(),view_projection:vp,camera:camera.clone(),poses:poses.try_into().map_err(|_|"pose count")?,
            construction:json!({"native":"Skeleton/Pose/SkinBinding/SkinPalette; bindI authorfixture","skeleton_parents":parents,"palette_nodes":nodes,"renderer_matches_graphics":true,"instance_world":"identity","positions":"mesh-local NativeWorld","palette":"captured SkinPalette::matrices().to_cols","poses":"A/B bone local translations differ; allgraphics/staticinputsfixed"})});
    }
    Ok(result)
}
