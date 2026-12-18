use super::{MAX_SKIN_VERTICES, RigError, SkinBinding, SkinPalette, buffer};
use glam::Vec3;
use rayon::prelude::*;
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
pub struct Influences {
    pub indices: [u16; 4],
    pub weights: [f32; 4],
}

/// Validated immutable SoA mesh input. Source evidence and normal/tangent policy
/// are deliberately separate from this position-only native kernel.
#[derive(Debug)]
pub struct PreparedSkin {
    binding: Arc<SkinBinding>,
    positions: Vec<[f32; 3]>,
    indices: Vec<[u16; 4]>,
    weights: Vec<[f32; 4]>,
}
impl PreparedSkin {
    pub fn new(
        binding: Arc<SkinBinding>,
        positions: &[[f32; 3]],
        influences: &[Influences],
    ) -> Result<Self, RigError> {
        let count = positions.len();
        if !(1..=MAX_SKIN_VERTICES).contains(&count) {
            return Err(RigError::Limit("skin vertices"));
        }
        if influences.len() != count {
            return Err(RigError::CountMismatch);
        }
        // Validate the full bounded input before retaining any geometry arrays.
        for (position, influence) in positions.iter().zip(influences) {
            if !position.iter().all(|v| v.is_finite()) {
                return Err(RigError::NonFinite("mesh position"));
            }
            let mut sum = 0.0_f64;
            for (&slot, &weight) in influence.indices.iter().zip(&influence.weights) {
                if !weight.is_finite() || !(0.0..=1.0).contains(&weight) {
                    return Err(RigError::Invalid("skin weight"));
                }
                if weight > 0.0 && usize::from(slot) >= binding.palette_len() {
                    return Err(RigError::IndexOutOfBounds);
                }
                sum += f64::from(weight);
            }
            if (sum - 1.0).abs() > 1e-4 {
                return Err(RigError::Invalid("skin weight sum"));
            }
        }
        let mut retained = buffer(count, [0.0; 3])?;
        retained.copy_from_slice(positions);
        let mut indices = buffer(count, [0; 4])?;
        let mut weights = buffer(count, [0.0; 4])?;
        for (index, influence) in influences.iter().enumerate() {
            indices[index] = influence.indices;
            weights[index] = influence.weights;
        }
        Ok(Self {
            binding,
            positions: retained,
            indices,
            weights,
        })
    }
    pub fn vertex_count(&self) -> usize {
        self.positions.len()
    }
    fn check(&self, palette: &SkinPalette, output: &SkinOutput) -> Result<(), RigError> {
        if !Arc::ptr_eq(&self.binding, &palette.binding)
            || !Arc::ptr_eq(&self.binding, &output.binding)
        {
            return Err(RigError::DifferentBinding);
        }
        if output.positions.len() != self.vertex_count() {
            return Err(RigError::CountMismatch);
        }
        palette.matrices()?;
        Ok(())
    }
    fn position(&self, palette: &SkinPalette, vertex: usize) -> Option<[f32; 3]> {
        let point = Vec3::from_array(self.positions[vertex]);
        let mut result = Vec3::ZERO;
        // Fixed influence order; identical arithmetic in every execution mode.
        // No projective divide or implicit weight normalization is performed.
        for influence in 0..4 {
            let weight = self.weights[vertex][influence];
            if weight != 0.0 {
                let slot = usize::from(self.indices[vertex][influence]);
                result += palette.matrices[slot].0.transform_point3(point) * weight;
            }
        }
        result.is_finite().then(|| result.to_array())
    }
    pub fn deform_serial(
        &self,
        palette: &SkinPalette,
        output: &mut SkinOutput,
    ) -> Result<(), RigError> {
        self.stage(palette, output, None)?;
        output.publish();
        Ok(())
    }
    pub fn deform_parallel(
        &self,
        palette: &SkinPalette,
        output: &mut SkinOutput,
        pool: &rayon::ThreadPool,
    ) -> Result<(), RigError> {
        self.stage(palette, output, Some(pool))?;
        output.publish();
        Ok(())
    }

    // Only scratch is writable until the complete update is ready to publish.
    pub(super) fn stage(
        &self,
        palette: &SkinPalette,
        output: &mut SkinOutput,
        pool: Option<&rayon::ThreadPool>,
    ) -> Result<(), RigError> {
        self.check(palette, output)?;
        if let Some(pool) = pool {
            return self.fill_parallel(palette, &mut output.scratch, pool);
        }
        for (vertex, value) in output.scratch.iter_mut().enumerate() {
            *value = self
                .position(palette, vertex)
                .ok_or(RigError::VertexFailure(vertex))?;
        }
        Ok(())
    }

    fn fill_parallel(
        &self,
        palette: &SkinPalette,
        scratch: &mut [[f32; 3]],
        pool: &rayon::ThreadPool,
    ) -> Result<(), RigError> {
        let first_failure = pool.install(|| {
            scratch
                .par_chunks_mut(128)
                .enumerate()
                .filter_map(|(chunk, values)| {
                    for (offset, value) in values.iter_mut().enumerate() {
                        let vertex = chunk * 128 + offset;
                        match self.position(palette, vertex) {
                            Some(point) => *value = point,
                            None => return Some(vertex),
                        }
                    }
                    None
                })
                .min()
        });
        if let Some(vertex) = first_failure {
            return Err(RigError::VertexFailure(vertex));
        }
        Ok(())
    }
}

/// Snapshot storage reused across updates, not a partially updated render buffer.
#[derive(Debug)]
pub struct SkinOutput {
    binding: Arc<SkinBinding>,
    positions: Vec<[f32; 3]>,
    scratch: Vec<[f32; 3]>,
    evaluated: bool,
}
impl SkinOutput {
    pub fn new(mesh: &PreparedSkin) -> Result<Self, RigError> {
        Ok(Self {
            binding: mesh.binding.clone(),
            positions: buffer(mesh.vertex_count(), [0.0; 3])?,
            scratch: buffer(mesh.vertex_count(), [0.0; 3])?,
            evaluated: false,
        })
    }
    pub fn positions(&self) -> Result<&[[f32; 3]], RigError> {
        if !self.evaluated {
            return Err(RigError::NotEvaluated);
        }
        Ok(&self.positions)
    }
    pub(super) fn publish(&mut self) {
        std::mem::swap(&mut self.positions, &mut self.scratch);
        self.evaluated = true;
    }
}
