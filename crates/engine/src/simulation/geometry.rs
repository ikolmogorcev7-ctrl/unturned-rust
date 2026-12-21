//! The physics subset of an imported map. It contains no visual dependencies.
use crate::{
    Aabb, Obstacles, Player, World, collision::StaticTriangleScene, ladder::LadderVolume,
    terrain::HeightField,
};
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TerrainData {
    pub origin: [f32; 2],
    pub spacing: f32,
    pub dimensions: [usize; 2],
    pub heights: Vec<f32>,
}
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LadderData {
    pub anchor: [f32; 3],
    pub center: [f32; 3],
    pub half_extents: [f32; 3],
    pub axes: [[f32; 3]; 3],
}
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct MapData {
    pub spawn: [f32; 3],
    pub terrain: TerrainData,
    pub box_colliders: Vec<[[f32; 3]; 2]>,
    pub triangle_colliders: Vec<[[f32; 3]; 3]>,
    pub ladders: Vec<LadderData>,
}

pub struct Map {
    pub spawn: [f32; 3],
    pub boxes: Obstacles,
    pub terrain: HeightField,
    pub triangles: StaticTriangleScene,
    pub ladders: Vec<LadderVolume>,
}

impl MapData {
    pub fn build(self) -> Result<Map, &'static str> {
        if self.ladders.len() > 4096
            || self.triangle_colliders.len() > 100_000
            || self.box_colliders.len() > 100_000
            || self.terrain.dimensions.iter().any(|&v| v > 1025)
            || !self
                .spawn
                .iter()
                .zip(crate::POSITION_LIMITS)
                .all(|(v, max)| v.is_finite() && v.abs() <= max)
        {
            return Err("Invalid physical map bounds");
        }
        let terrain = HeightField::new(
            self.terrain.origin,
            self.terrain.spacing,
            self.terrain.dimensions,
            self.terrain.heights,
        )
        .map_err(|_| "Invalid terrain")?;
        let (lo, hi) = terrain.bounds();
        if [self.spawn[0], self.spawn[2]]
            .into_iter()
            .enumerate()
            .any(|(i, x)| x < lo[i] || x > hi[i])
        {
            return Err("Spawn outside terrain");
        }
        let triangles = StaticTriangleScene::new(self.triangle_colliders)
            .map_err(|_| "Invalid triangle scene")?;
        let ladders = self
            .ladders
            .into_iter()
            .map(|l| LadderVolume::new(l.anchor, l.center, l.half_extents, l.axes))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "Invalid ladder")?;
        let mut world = World::demo(42, 0);
        world.obstacles = self
            .box_colliders
            .into_iter()
            .map(|[min, max]| Aabb { min, max })
            .collect();
        world.validate().map_err(|_| "Invalid physical obstacles")?;
        let player = Player::spawn_on_terrain(self.spawn, &terrain);
        validate_spawn(&player, &world.obstacles, Some(&triangles))?;
        Ok(Map {
            spawn: self.spawn,
            boxes: world.obstacles,
            terrain,
            triangles,
            ladders,
        })
    }
}

/// Use the same capsule and exact overlap test for authored geometry,
/// standalone worlds and the final PLAYER-filtered regional window.
pub fn validate_spawn(
    player: &Player,
    boxes: &dyn crate::BoxSource,
    triangles: Option<&StaticTriangleScene>,
) -> Result<(), &'static str> {
    let capsule = player
        .collision_capsule()
        .map_err(|_| "Invalid spawn capsule")?;
    if triangles.is_some_and(|t| t.first_overlap_capsule(&capsule).is_some()) {
        return Err(
            "Imported spawn intersects a static mesh; repair/reimport the scene before playing",
        );
    }
    if capsule
        .sweep_candidates(boxes, [0.; 3])
        .any(|(_, b)| capsule.overlaps_aabb(b))
    {
        return Err("Imported spawn intersects an original box collider");
    }
    Ok(())
}
