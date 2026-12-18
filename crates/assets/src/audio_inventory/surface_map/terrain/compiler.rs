//! Pure cooking of source splat cells for an explicit normal-runtime context.
//!
//! The caller verifies the source inputs against the dependency fingerprints.
//! CONTENT-006 alone resolves defaults/physical names; this compiler selects one
//! of its eight slot results using the original raw weight comparison. Cooked
//! coordinates remain source X/Z. Native Z reflection belongs to cache sampling.

use crate::{
    cache::{
        SourceFile,
        surfaces::{
            SceneBinding,
            terrain::{
                CELL_COUNT, MAX_PALETTE, MAX_TILES, TerrainContext as CacheContext,
                TerrainMaterial, TerrainSurfaces, TerrainTile, validate_dependencies,
            },
        },
    },
    registry::ResolvedDefinition,
    terrain_effective::{
        EffectiveTerrainLayer, EffectiveTerrainStatus, TerrainContext, TerrainEffective,
        TerrainMaterialRedirects,
    },
    terrain_surfaces::TerrainSurfaceStatus,
    tutorial::{SPLATMAP_LAYERS, SplatmapTile, TileDefinition},
};
use std::collections::BTreeMap;

const MAX_COOKED_BYTES: usize = 4 * 1024 * 1024;

/// Compile verified source inputs; no files, clock, editor or audio bank are read.
/// A definition's byte length comes from its exact caller-verified dependency,
/// because DefinitionProvenance itself contains only a path and SHA-256.
pub(super) fn compile<'a>(
    binding: SceneBinding,
    tiles: &'a [TileDefinition],
    splats: &'a [SplatmapTile],
    materials: &'a [ResolvedDefinition],
    redirects: &'a [TerrainMaterialRedirects<'a>],
    dependencies: &[SourceFile],
) -> Result<TerrainSurfaces, String> {
    // Validate before cloning dependency strings or allocating cooked grids.
    // Share the native format's canonical path/hash/byte policy.
    validate_dependencies(dependencies)?;
    if tiles.len() > MAX_TILES
        || tiles
            .len()
            .checked_mul(CELL_COUNT)
            .is_none_or(|bytes| bytes > MAX_COOKED_BYTES)
    {
        return Err("cooked terrain tables exceed64tiles/4MiB".into());
    }
    let resolver = TerrainEffective::new(
        tiles,
        splats,
        materials,
        redirects,
        TerrainContext::normal_runtime_no_holiday(),
    )
    .map_err(error_text)?;
    // CONTENT-006 validates shapes, duplicates and input/work budgets before
    // either of these bounded indexes is constructed.
    let splats: BTreeMap<_, _> = splats.iter().map(|splat| (splat.coord, splat)).collect();
    let dependency_index: BTreeMap<_, _> = dependencies
        .iter()
        .map(|source| (source.path.as_str(), source))
        .collect();
    let mut sorted_tiles: Vec<_> = tiles.iter().collect();
    sorted_tiles.sort_unstable_by_key(|tile| tile.coord);
    let mut palette = Vec::new();
    palette.try_reserve_exact(MAX_PALETTE).map_err(error_text)?;
    let mut cooked = Vec::new();
    cooked.try_reserve_exact(tiles.len()).map_err(error_text)?;
    for tile in sorted_tiles {
        let mut cells = Vec::new();
        cells.try_reserve_exact(CELL_COUNT).map_err(error_text)?;
        if let Some(splat) = splats.get(&tile.coord) {
            // Resolve names/defaults/provenance eight times per tile, never once
            // per cell. Unused invalid slots create no palette entries.
            let mut slots = Vec::new();
            slots
                .try_reserve_exact(SPLATMAP_LAYERS)
                .map_err(error_text)?;
            for layer in 0..SPLATMAP_LAYERS {
                slots.push(
                    resolver
                        .resolve_layer(tile.coord, layer)
                        .map_err(error_text)?,
                );
            }
            let mut slot_ids = [None; SPLATMAP_LAYERS];
            for weights in &splat.weights {
                let mut selected = 0;
                // Strict greater-than preserves the first tied layer, including
                // all-zero cells. No weight normalization or second-best retry.
                for layer in 1..SPLATMAP_LAYERS {
                    if weights[layer] > weights[selected] {
                        selected = layer;
                    }
                }
                let id = match slot_ids[selected] {
                    Some(id) => id,
                    None => {
                        let material = cook_slot(&slots[selected], &dependency_index);
                        let id = intern(&mut palette, material)?;
                        slot_ids[selected] = Some(id);
                        id
                    }
                };
                cells.push(id);
            }
        } else {
            // Missing bytes do not establish constructor/all-zero splat weights.
            let id = intern(
                &mut palette,
                TerrainMaterial::Pending {
                    reason: "Source splatmap is unavailable; dominant terrain layer is unknown"
                        .into(),
                },
            )?;
            cells.resize(CELL_COUNT, id);
        }
        cooked.push(TerrainTile {
            coord: tile.coord,
            cells,
        });
    }
    TerrainSurfaces::new(
        binding,
        CacheContext::NormalRuntimeNoHoliday,
        palette,
        cooked,
        dependencies.to_vec(),
    )
}

fn cook_slot(
    slot: &EffectiveTerrainLayer<'_>,
    dependencies: &BTreeMap<&str, &SourceFile>,
) -> TerrainMaterial {
    if slot.status != EffectiveTerrainStatus::Resolved
        || slot.physical_status != Some(TerrainSurfaceStatus::SourcePhysicalName)
    {
        return TerrainMaterial::Pending {
            reason: format!(
                "Selected terrain material has no confirmed physical name: {:?}",
                slot.status
            ),
        };
    }
    let (Some(name), Some(guid), Some(provenance)) = (
        slot.effective_physical_name,
        slot.effective_guid,
        slot.material_provenance,
    ) else {
        return pending("Resolved terrain slot lacks physical name, GUID or definition provenance");
    };
    if name.is_empty() || name.len() > 1024 || name.chars().any(char::is_control) {
        return pending(
            "Selected terrain physical name is empty, oversized or contains control characters",
        );
    }
    let Some(definition) = dependencies
        .get(provenance.path)
        .filter(|definition| definition.sha256 == provenance.sha256)
    else {
        return pending(
            "Selected terrain definition has no exact path/hash in the verified dependency manifest",
        );
    };
    TerrainMaterial::Resolved {
        name: name.into(),
        material_guid: guid.to_ascii_lowercase(),
        definition: (**definition).clone(),
    }
}

/// First use wins, across sorted tiles and each tile's source row-major cells.
/// Every newly inserted entry is immediately assigned to a cell by the caller.
fn intern(palette: &mut Vec<TerrainMaterial>, material: TerrainMaterial) -> Result<u8, String> {
    if let Some(index) = palette.iter().position(|existing| existing == &material) {
        return Ok(index as u8);
    }
    if palette.len() == MAX_PALETTE {
        return Err("used terrain palette exceeds128entries".into());
    }
    let index = u8::try_from(palette.len()).map_err(error_text)?;
    palette.push(material);
    Ok(index)
}

fn pending(reason: &str) -> TerrainMaterial {
    TerrainMaterial::Pending {
        reason: reason.into(),
    }
}
fn error_text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests;
