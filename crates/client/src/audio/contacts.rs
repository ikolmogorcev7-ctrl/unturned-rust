//! Native cache -> source-filtered geometry -> borrowed material names.
//! The frozen context owns static policies; audio queries never open original files.
use native_assets::cache::surfaces::{
    PhysicalMaterial, SceneBinding,
    runtime::{EffectiveSurfaces, MaterialRoute, RuntimeContext, TrianglePolicy as AssetPolicy},
    terrain::{TerrainMaterial, TerrainSurfaces},
};
#[cfg(test)]
use native_engine::Aabb;
use native_engine::{
    collision::{StaticTriangleScene, TrianglePolicy},
    motion_audio::{
        ground::{self, GroundKind, ProbePolicies},
        phase::GroundSample,
    },
    terrain::HeightField,
};
use serde::Serialize;
use std::{collections::BTreeMap, fs::File, io::Read, path::Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SurfaceToken {
    Box(usize),
    Triangle(usize),
    Terrain(usize),
    Ladder,
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct ContactStats {
    pub queries: u64,
    pub cast_hits: u64,
    pub misses: u64,
    pub controller_grounded_misses: u64,
    pub unknown_material_hits: u64,
    pub ladder_overrides: u64,
    pub errors: u64,
}
#[derive(Serialize)]
pub(crate) struct ContactReport {
    pub context: RuntimeContext,
    pub scene_sha256: String,
    pub witness_sha256: String,
    pub statistics: ContactStats,
    pub selected_materials: BTreeMap<String, u64>,
}

pub(crate) struct ContactWorld {
    effective: EffectiveSurfaces,
    terrain: TerrainSurfaces,
    boxes: Vec<bool>,
    triangles: Vec<TrianglePolicy>,
    box_counts: Vec<u64>,
    triangle_counts: Vec<u64>,
    terrain_counts: Vec<u64>,
    stats: ContactStats,
}
impl ContactWorld {
    pub(crate) fn load(
        collision: &Path,
        effective: &Path,
        terrain: &Path,
        scene_bytes: &[u8],
    ) -> Result<Self, String> {
        let collision = read_bounded(
            collision,
            native_assets::cache::surfaces::MAX_JSON_BYTES as u64,
        )?;
        let effective = read_bounded(
            effective,
            native_assets::cache::surfaces::runtime::MAX_JSON_BYTES as u64,
        )?;
        let terrain = read_bounded(
            terrain,
            native_assets::cache::surfaces::terrain::MAX_JSON_BYTES as u64,
        )?;
        Self::from_bytes(&collision, &effective, &terrain, scene_bytes)
    }
    fn from_bytes(
        collision: &[u8],
        effective: &[u8],
        terrain: &[u8],
        scene: &[u8],
    ) -> Result<Self, String> {
        let effective = EffectiveSurfaces::from_json(
            effective,
            collision,
            RuntimeContext::SettledStaticIntact,
        )?;
        effective
            .collision()
            .validate_binding(&SceneBinding::from_cache_bytes(scene)?)?;
        let terrain = TerrainSurfaces::from_json(terrain)?;
        terrain.validate_binding(effective.binding())?;
        let boxes = (0..effective.binding().box_count())
            .map(|i| effective.box_included(i).ok_or("Missing effective box"))
            .collect::<Result<Vec<_>, _>>()?;
        let triangles = (0..effective.binding().triangle_count())
            .map(|i| {
                Ok(
                    match effective
                        .triangle_policy(i)
                        .ok_or("Missing effective triangle")?
                    {
                        AssetPolicy::Ignore => TrianglePolicy::Ignore,
                        AssetPolicy::TwoSided => TrianglePolicy::TwoSided,
                        AssetPolicy::FrontFaceOnly => TrianglePolicy::FrontFaceOnly,
                    },
                )
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Self {
            box_counts: vec![0; boxes.len()],
            triangle_counts: vec![0; triangles.len()],
            terrain_counts: vec![0; terrain.palette().len()],
            effective,
            terrain,
            boxes,
            triangles,
            stats: ContactStats::default(),
        })
    }

    pub(crate) fn query(
        &mut self,
        feet: [f32; 3],
        controller_grounded: bool,
        boxes: &(impl native_engine::BoxSource + ?Sized),
        meshes: &StaticTriangleScene,
        terrain: Option<&HeightField>,
    ) -> Result<GroundSample<SurfaceToken>, String> {
        self.stats.queries = self.stats.queries.saturating_add(1);
        let result = ground::probe_filtered(
            feet,
            boxes,
            meshes,
            terrain,
            ProbePolicies {
                boxes: &self.boxes,
                triangles: &self.triangles,
                terrain: self.effective.terrain().included(),
            },
        )
        .map_err(|e| e.to_string());
        let hit = match result {
            Ok(hit) => hit,
            Err(error) => {
                self.stats.errors = self.stats.errors.saturating_add(1);
                return Err(error);
            }
        };
        let mut token = None;
        if let Some(hit) = hit {
            self.stats.cast_hits = self.stats.cast_hits.saturating_add(1);
            let route = match hit.kind {
                GroundKind::Box { index } => {
                    token = Some(SurfaceToken::Box(index));
                    self.effective
                        .for_box(index)
                        .ok_or("Unknown box metadata")?
                        .material_route()
                }
                GroundKind::Mesh { triangle_index } => {
                    token = Some(SurfaceToken::Triangle(triangle_index));
                    self.effective
                        .for_triangle(triangle_index)
                        .ok_or("Unknown triangle metadata")?
                        .material_route()
                }
                GroundKind::Terrain { .. } => MaterialRoute::TerrainAtQueryFeet,
            };
            if route == MaterialRoute::TerrainAtQueryFeet {
                let sample = self.terrain.sample_native([feet[0], feet[2]])?;
                token = match (sample.material_index, sample.material) {
                    (Some(index), Some(TerrainMaterial::Resolved { .. })) => {
                        Some(SurfaceToken::Terrain(index))
                    }
                    _ => None,
                };
            }
            if token.and_then(|t| self.material_name(t)).is_none() {
                token = None;
                self.stats.unknown_material_hits =
                    self.stats.unknown_material_hits.saturating_add(1);
            }
            if let Some(selected) = token {
                let counter = match selected {
                    SurfaceToken::Box(i) => &mut self.box_counts[i],
                    SurfaceToken::Triangle(i) => &mut self.triangle_counts[i],
                    SurfaceToken::Terrain(i) => &mut self.terrain_counts[i],
                    SurfaceToken::Ladder => {
                        unreachable!("cast does not synthesize ladder overrides")
                    }
                };
                *counter = counter.saturating_add(1);
            }
        } else {
            self.stats.misses = self.stats.misses.saturating_add(1);
            if controller_grounded {
                self.stats.controller_grounded_misses =
                    self.stats.controller_grounded_misses.saturating_add(1)
            }
        }
        GroundSample::from_cast(feet, hit.is_some(), token, controller_grounded)
            .map_err(|e| e.to_string())
    }
    pub(crate) fn ladder(&mut self, feet: [f32; 3]) -> Result<GroundSample<SurfaceToken>, String> {
        self.stats.ladder_overrides = self.stats.ladder_overrides.saturating_add(1);
        GroundSample::new(feet, true, Some(SurfaceToken::Ladder)).map_err(|e| e.to_string())
    }
    pub(crate) fn material_name(&self, token: SurfaceToken) -> Option<&str> {
        match token {
            SurfaceToken::Ladder => Some("Tile"),
            SurfaceToken::Terrain(index) => match self.terrain.palette().get(index)? {
                TerrainMaterial::Resolved { name, .. } => Some(name),
                TerrainMaterial::Pending { .. } => None,
            },
            SurfaceToken::Box(index) => {
                match &self.effective.collision().box_record(index)?.material {
                    PhysicalMaterial::Resolved { name, .. } => Some(name),
                    PhysicalMaterial::Pending { .. } => None,
                }
            }
            SurfaceToken::Triangle(index) => {
                match &self.effective.collision().triangle_record(index)?.material {
                    PhysicalMaterial::Resolved { name, .. } => Some(name),
                    PhysicalMaterial::Pending { .. } => None,
                }
            }
        }
    }
    /// Closed set of material names the immutable collision scene can return.
    /// Include the full terrain palette even when terrain is reached via a mesh.
    pub(super) fn materials(&self) -> impl Iterator<Item = &str> {
        (0..self.boxes.len())
            .map(SurfaceToken::Box)
            .chain((0..self.triangles.len()).map(SurfaceToken::Triangle))
            .chain((0..self.terrain_counts.len()).map(SurfaceToken::Terrain))
            .filter_map(|token| self.material_name(token))
    }

    pub(crate) fn report(&self) -> ContactReport {
        // Aggregation/strings happen only for reports, never inside a query.
        let mut selected_materials = BTreeMap::<String, u64>::new();
        for (index, &count) in self.box_counts.iter().enumerate() {
            if let Some(name) = self
                .material_name(SurfaceToken::Box(index))
                .filter(|_| count > 0)
            {
                *selected_materials.entry(name.into()).or_default() += count;
            }
        }
        for (index, &count) in self.triangle_counts.iter().enumerate() {
            if let Some(name) = self
                .material_name(SurfaceToken::Triangle(index))
                .filter(|_| count > 0)
            {
                *selected_materials.entry(name.into()).or_default() += count;
            }
        }
        for (index, &count) in self.terrain_counts.iter().enumerate() {
            if let Some(name) = self
                .material_name(SurfaceToken::Terrain(index))
                .filter(|_| count > 0)
            {
                *selected_materials.entry(name.into()).or_default() += count;
            }
        }
        if self.stats.ladder_overrides > 0 {
            *selected_materials.entry("Tile".into()).or_default() += self.stats.ladder_overrides;
        }
        ContactReport {
            context: self.effective.context(),
            scene_sha256: self.effective.binding().scene_sha256().into(),
            witness_sha256: self.effective.witness_sha256().into(),
            statistics: self.stats.clone(),
            selected_materials,
        }
    }
}

pub(crate) fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    if file.metadata().map_err(|e| e.to_string())?.len() > limit {
        return Err("Native audio input exceeds byte budget".into());
    }
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit {
        return Err("Native audio input grew beyond byte budget".into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests;
