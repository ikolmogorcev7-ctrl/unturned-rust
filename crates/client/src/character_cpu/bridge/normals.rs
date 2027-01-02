//! Body lighting follows the bind surface, including its authored split vertices.
//! A separate vertex on the other side of a hard edge must stay separate.
use super::{
    Candidate, CaptureMesh, Influences, Memory, MeshOutput, Result, SkinInput, influence, native,
};
use glam::Vec3;
use native_engine::rig::Affine;

#[derive(Debug)]
struct Vertex {
    direction: Vec3,
    bones: Influences,
}

#[derive(Default, Debug)]
pub(super) struct Normals {
    bind: Vec<Vertex>,
    packed: Vec<[i8; 4]>,
}

fn direction(bones: &[Affine], v: &Vertex) -> Vec3 {
    let mut result = Vec3::ZERO;
    for (&index, &weight) in v.bones.indices.iter().zip(&v.bones.weights) {
        if weight != 0. {
            // Same ordered linear blend as the positions. Translation is omitted.
            let m = bones[usize::from(index)].to_cols();
            let n = v.direction;
            let xyz = |i| Vec3::new(m[i], m[i + 1], m[i + 2]);
            result += (xyz(0) * n.x + xyz(4) * n.y + xyz(8) * n.z) * weight;
        }
    }
    result.normalize_or_zero()
}

fn pack(n: Vec3) -> [i8; 4] {
    let [x, y, z] = (n * 127.).round().to_array().map(|f| f as i8);
    [x, y, z, 0]
}

impl Normals {
    pub(super) fn new(source: &SkinInput, memory: &mut Memory) -> Result<Self> {
        let count = source.positions_bits.len();
        let mut result = Self::default();
        memory.extend(|budget| {
            result.bind = budget.reserve(count)?;
            result.packed = budget.reserve(count)?;
            result.packed.resize(count, [0; 4]);
            let stride = usize::from(source.influence_dimension);
            for (weights, slots) in source
                .weight_bits
                .chunks_exact(stride)
                .zip(source.palette_slots.chunks_exact(stride))
            {
                result.bind.push(Vertex {
                    direction: Vec3::ZERO,
                    bones: influence(weights, slots)?,
                });
            }
            Ok(())
        })?;
        // Cross in the source basis before reflecting Z and reversing winding.
        // Never weld by coincident position or average across unrelated parts.
        let pos = |i: usize| Vec3::from_array(source.positions_bits[i].map(f32::from_bits));
        for &face in source.triangle_indices.as_chunks::<3>().0 {
            let ids = face.map(|i| i as usize);
            let [a, b, c] = ids.map(pos);
            let n = (b - a).cross(c - a);
            for i in ids {
                result.bind[i].direction += n;
            }
        }
        for v in &mut result.bind {
            v.direction.z = -v.direction.z;
            v.direction = v.direction.normalize_or_zero();
        }
        Ok(result)
    }

    pub(super) fn update(&mut self, candidate: &Candidate, slot: usize) -> Result<()> {
        let frame = native(candidate.instance.frame(), "Character normal frame")?;
        let renderer = native(frame.renderer(slot), "Character normal renderer")?;
        let bones = native(renderer.palette().matrices(), "Character normal palette")?;
        for (out, v) in self.packed.iter_mut().zip(&self.bind) {
            *out = pack(direction(bones, v));
        }
        Ok(())
    }
}

impl CaptureMesh {
    pub(crate) fn update_normals(&mut self) -> Result<()> {
        let candidate = match &self.output {
            MeshOutput::Fixed { .. } => return Ok(()),
            MeshOutput::Moving(s) => &s.candidate,
            MeshOutput::Clip(p) => &p.candidate,
            MeshOutput::Ground(p) => &p.candidate,
        };
        self.normals.update(candidate, self.skin_ordinal)
    }

    pub(crate) fn normals(&self) -> &[[i8; 4]] {
        &self.normals.packed
    }
}
