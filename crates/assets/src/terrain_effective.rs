//! Explicit-context Landscape material selection, derived from U3 SDK
//! c8f74c43e229e0510f246b17c0650c050ae0d203 LandscapeTile.read/constructor,
//! LandscapeMaterialAsset.getHolidayRedirect, and EditorAssetRedirector.Redirect.
//! See LICENSE.txt and THIRDPARTYNOTICES.txt. No filesystem, clock, or SDK runtime
//! is consulted. Source-unredirected TerrainSurfaces remains a separate API.

use crate::{
    registry::ResolvedDefinition,
    terrain_surfaces::{
        COMPOSITE_ENUM_UNSUPPORTED, PhysicalNameNormalization, TerrainSurfaceSample,
        TerrainSurfaceStatus, TerrainSurfaces, guid_key, is_landscape, normalize_name,
    },
    tutorial::{MapError, SplatmapTile, TileDefinition},
};
use serde::Serialize;
use std::collections::BTreeMap;

pub const DEFAULT_MATERIAL_GUID: &str = "498ca625072d443a876b2a4f11896018";
pub const MAX_REDIRECT_RECORDS: usize = 4096;
pub const MAX_REDIRECT_HOPS: usize = 1;

/// Caller-supplied identity of the exact parsed definition or redirect input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DefinitionProvenance<'a> {
    pub path: &'a str,
    pub sha256: &'a str,
}

/// Preserve authored absence, invalid/null, and malformed input separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ExplicitGuidRef<'a> {
    Absent,
    Invalid {
        raw: Option<&'a str>,
    },
    Valid {
        raw: &'a str,
        guid: &'a str,
    },
    Malformed {
        raw: Option<&'a str>,
        diagnostic: &'a str,
    },
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct TerrainMaterialRedirects<'a> {
    pub guid: &'a str,
    pub christmas: ExplicitGuidRef<'a>,
    pub halloween: ExplicitGuidRef<'a>,
    pub april_fools: ExplicitGuidRef<'a>,
    pub provenance: DefinitionProvenance<'a>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Holiday {
    None,
    Christmas,
    Halloween,
    AprilFools,
    Other,
    Unknown,
}

/// A confirmed EditorAssetRedirector.Redirect<T> outcome, not a recursive rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum EditorRedirectResult<'a> {
    Asset { guid: &'a str },
    KeepOriginalNoMapping,
    KeepOriginalMissingTarget,
    KeepOriginalWrongType,
    Unavailable,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct EditorRedirect<'a> {
    pub original_guid: &'a str,
    pub result: EditorRedirectResult<'a>,
    pub provenance: DefinitionProvenance<'a>,
}

#[derive(Debug, Clone, Copy)]
pub enum EditorContext<'a> {
    Disabled,
    /// An editor may be active, but its redirect configuration is unavailable.
    Unknown,
    /// Complete caller-confirmed outcomes. No entry means no mapping.
    ExplicitResults(&'a [EditorRedirect<'a>]),
}

#[derive(Debug, Clone, Copy)]
pub struct TerrainContext<'a> {
    /// The already-established SDK Level.shouldUseHolidayRedirects flag.
    pub should_use_holiday_redirects: bool,
    pub holiday: Holiday,
    pub editor: EditorContext<'a>,
}
impl TerrainContext<'_> {
    pub const fn normal_runtime_no_holiday() -> Self {
        Self {
            should_use_holiday_redirects: false,
            holiday: Holiday::None,
            editor: EditorContext::Disabled,
        }
    }
    pub fn summary(self) -> EffectiveContextSummary {
        EffectiveContextSummary {
            should_use_holiday_redirects: self.should_use_holiday_redirects,
            holiday: self.holiday,
            editor: match self.editor {
                EditorContext::Disabled => EditorMode::Disabled,
                EditorContext::Unknown => EditorMode::Unknown,
                EditorContext::ExplicitResults(_) => EditorMode::ExplicitResults,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EditorMode {
    Disabled,
    Unknown,
    ExplicitResults,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct EffectiveContextSummary {
    pub should_use_holiday_redirects: bool,
    pub holiday: Holiday,
    pub editor: EditorMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerSlotOrigin {
    AuthoredGuid,
    AuthoredInvalid,
    ConstructorDefaultGreen,
    ConstructorInvalid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RedirectReason {
    Christmas,
    Halloween,
    AprilFools,
    EditorAsset,
    EditorNoMapping,
    EditorMissingTarget,
    EditorWrongType,
    EditorUnavailable,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct RedirectStep<'a> {
    pub reason: RedirectReason,
    pub from_guid: &'a str,
    pub to_guid: Option<&'a str>,
    pub applied: bool,
    pub reference: Option<ExplicitGuidRef<'a>>,
    pub provenance: DefinitionProvenance<'a>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectiveTerrainStatus {
    Resolved,
    ResolvedNoPhysicalName,
    MissingTileDefinition,
    MissingSplatmap,
    InvalidSelectedReference,
    MissingLandscapeMaterial,
    MaterialProvenanceMissing,
    RedirectMetadataMissing,
    RedirectInputMalformed,
    HolidayContextUnknown,
    EditorContextUnknown,
    EditorTargetUnavailable,
    NormalizationUnsupported,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct EffectiveTerrainSample<'a> {
    pub context: EffectiveContextSummary,
    pub source: TerrainSurfaceSample<'a>,
    pub slot_origin: Option<LayerSlotOrigin>,
    pub authored_guid: Option<&'a str>,
    pub initial_guid: Option<&'a str>,
    pub effective_guid: Option<&'a str>,
    /// LandscapeTile performs at most one redirect; later targets are not walked.
    pub redirect_chain: [Option<RedirectStep<'a>>; MAX_REDIRECT_HOPS],
    pub raw_physics_material: Option<&'a str>,
    pub effective_physical_name: Option<&'a str>,
    pub normalization: Option<PhysicalNameNormalization>,
    pub physical_status: Option<TerrainSurfaceStatus>,
    pub material_provenance: Option<DefinitionProvenance<'a>>,
    pub status: EffectiveTerrainStatus,
    pub diagnostic: Option<&'static str>,
}

/// Weight-independent slot evidence. A sampled selected_layer directly indexes
/// these eight per-tile results; this avoids duplicating context at every point.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct EffectiveTerrainLayer<'a> {
    pub context: EffectiveContextSummary,
    pub tile_coord: [i32; 2],
    pub layer: usize,
    pub slot_origin: Option<LayerSlotOrigin>,
    pub authored_guid: Option<&'a str>,
    pub initial_guid: Option<&'a str>,
    pub effective_guid: Option<&'a str>,
    pub redirect_chain: [Option<RedirectStep<'a>>; MAX_REDIRECT_HOPS],
    pub raw_physics_material: Option<&'a str>,
    pub effective_physical_name: Option<&'a str>,
    pub normalization: Option<PhysicalNameNormalization>,
    pub physical_status: Option<TerrainSurfaceStatus>,
    pub material_provenance: Option<DefinitionProvenance<'a>>,
    pub status: EffectiveTerrainStatus,
    pub diagnostic: Option<&'static str>,
}

#[derive(Debug)]
pub struct TerrainEffective<'a> {
    source: TerrainSurfaces<'a>,
    tiles: BTreeMap<[i32; 2], &'a TileDefinition>,
    materials: BTreeMap<[u8; 16], &'a ResolvedDefinition>,
    redirects: BTreeMap<[u8; 16], &'a TerrainMaterialRedirects<'a>>,
    editor: BTreeMap<[u8; 16], &'a EditorRedirect<'a>>,
    context: TerrainContext<'a>,
}

impl<'a> TerrainEffective<'a> {
    pub fn new(
        tiles: &'a [TileDefinition],
        splatmaps: &'a [SplatmapTile],
        materials: &'a [ResolvedDefinition],
        redirects: &'a [TerrainMaterialRedirects<'a>],
        context: TerrainContext<'a>,
    ) -> Result<Self, MapError> {
        let editor_entries = match context.editor {
            EditorContext::ExplicitResults(entries) => entries,
            _ => &[],
        };
        if redirects.len() > MAX_REDIRECT_RECORDS || editor_entries.len() > MAX_REDIRECT_RECORDS {
            return Err(MapError(
                "effective terrain redirect input exceeds4096records".into(),
            ));
        }
        // Validate every bounded record before building indexes or resolving a rule.
        for redirect in redirects {
            guid_key(redirect.guid)?;
            validate_provenance(redirect.provenance)?;
            for reference in [redirect.christmas, redirect.halloween, redirect.april_fools] {
                validate_reference(reference)?;
            }
        }
        for entry in editor_entries {
            guid_key(entry.original_guid)?;
            validate_provenance(entry.provenance)?;
            if let EditorRedirectResult::Asset { guid } = entry.result {
                guid_key(guid)?;
            }
        }
        let source = TerrainSurfaces::new(tiles, splatmaps, materials)?;
        let mut redirect_index = BTreeMap::new();
        for redirect in redirects {
            if redirect_index
                .insert(guid_key(redirect.guid)?, redirect)
                .is_some()
            {
                return Err(MapError(
                    "duplicate effective terrain material metadata GUID".into(),
                ));
            }
        }
        let mut editor_index = BTreeMap::new();
        for entry in editor_entries {
            if editor_index
                .insert(guid_key(entry.original_guid)?, entry)
                .is_some()
            {
                return Err(MapError(
                    "duplicate explicit editor redirect original GUID".into(),
                ));
            }
        }
        Ok(Self {
            source,
            tiles: tiles.iter().map(|tile| (tile.coord, tile)).collect(),
            materials: materials
                .iter()
                .filter(|material| is_landscape(material))
                .map(|material| Ok((guid_key(&material.guid)?, material)))
                .collect::<Result<_, MapError>>()?,
            redirects: redirect_index,
            editor: editor_index,
            context,
        })
    }

    pub fn context(&self) -> EffectiveContextSummary {
        self.context.summary()
    }

    pub fn sample(&self, world_xz: [f32; 2]) -> Result<EffectiveTerrainSample<'a>, MapError> {
        self.resolve(self.source.sample(world_xz)?)
    }

    pub fn sample_cell(
        &self,
        tile: [i32; 2],
        cell_xz: [usize; 2],
    ) -> Result<EffectiveTerrainSample<'a>, MapError> {
        self.resolve(self.source.sample_cell(tile, cell_xz)?)
    }

    /// Resolve an authored or constructor slot without consulting splat weights.
    /// Missing splats remain missing for sample(); they do not prevent this query.
    pub fn resolve_layer(
        &self,
        tile_coord: [i32; 2],
        layer: usize,
    ) -> Result<EffectiveTerrainLayer<'a>, MapError> {
        if layer >= crate::tutorial::SPLATMAP_LAYERS {
            return Err(MapError("effective terrain layer is outside0..8".into()));
        }
        let tile = self.tiles.get(&tile_coord);
        let authored_guid = tile
            .and_then(|tile| tile.material_guids.get(layer))
            .and_then(Option::as_deref);
        // This private carrier contains only slot facts, never claimed weight
        // selection. It is not exposed as a sampled source record by this API.
        let slot = TerrainSurfaceSample {
            context: crate::terrain_surfaces::SOURCE_LAYER_CONTEXT,
            tile_coord,
            cell_xz: [0; 2],
            sdk_splatmap_coord: [0; 2],
            raw_weights: None,
            selected_layer: Some(layer),
            selected_weight: None,
            material_guid: authored_guid,
            raw_physics_material: None,
            source_physical_name: None,
            normalization: None,
            status: if tile.is_some() {
                TerrainSurfaceStatus::MissingLandscapeMaterial
            } else {
                TerrainSurfaceStatus::MissingTileDefinition
            },
        };
        let result = self.resolve(slot)?;
        Ok(EffectiveTerrainLayer {
            context: result.context,
            tile_coord,
            layer,
            slot_origin: result.slot_origin,
            authored_guid: result.authored_guid,
            initial_guid: result.initial_guid,
            effective_guid: result.effective_guid,
            redirect_chain: result.redirect_chain,
            raw_physics_material: result.raw_physics_material,
            effective_physical_name: result.effective_physical_name,
            normalization: result.normalization,
            physical_status: result.physical_status,
            material_provenance: result.material_provenance,
            status: result.status,
            diagnostic: result.diagnostic,
        })
    }

    fn resolve(
        &self,
        source: TerrainSurfaceSample<'a>,
    ) -> Result<EffectiveTerrainSample<'a>, MapError> {
        let mut sample = EffectiveTerrainSample {
            context: self.context.summary(),
            source,
            slot_origin: None,
            authored_guid: source.material_guid,
            initial_guid: None,
            effective_guid: None,
            redirect_chain: [None],
            raw_physics_material: None,
            effective_physical_name: None,
            normalization: None,
            physical_status: None,
            material_provenance: None,
            status: EffectiveTerrainStatus::MissingTileDefinition,
            diagnostic: None,
        };
        if source.status == TerrainSurfaceStatus::MissingTileDefinition {
            return Ok(sample);
        }
        if source.status == TerrainSurfaceStatus::MissingSplatmap {
            sample.status = EffectiveTerrainStatus::MissingSplatmap;
            sample.diagnostic = Some(
                "splat input unavailable; constructor weights are not assumed without read evidence",
            );
            return Ok(sample);
        }
        let tile = self
            .tiles
            .get(&source.tile_coord)
            .ok_or_else(|| MapError("effective terrain source tile disappeared".into()))?;
        let layer = source
            .selected_layer
            .ok_or_else(|| MapError("effective terrain selected layer is unavailable".into()))?;
        let (origin, initial) = match tile.material_guids.get(layer) {
            Some(Some(guid)) => (LayerSlotOrigin::AuthoredGuid, Some(guid.as_str())),
            Some(None) => (LayerSlotOrigin::AuthoredInvalid, None),
            None if layer == 0 => (
                LayerSlotOrigin::ConstructorDefaultGreen,
                Some(DEFAULT_MATERIAL_GUID),
            ),
            None => (LayerSlotOrigin::ConstructorInvalid, None),
        };
        sample.slot_origin = Some(origin);
        sample.initial_guid = initial;
        sample.effective_guid = initial;
        let Some(initial) = initial else {
            sample.status = EffectiveTerrainStatus::InvalidSelectedReference;
            sample.diagnostic = Some(
                "selected authored invalid or untouched constructor-invalid slot; no second-best layer fallback",
            );
            return Ok(sample);
        };
        // LandscapeTile.read loops authored slots only. Untouched constructor
        // references never run through its holiday/editor redirect branches.
        if origin == LayerSlotOrigin::AuthoredGuid {
            if self.context.should_use_holiday_redirects {
                let original_exists = self.materials.contains_key(&guid_key(initial)?);
                if original_exists {
                    let reason = match self.context.holiday {
                        Holiday::Christmas => Some(RedirectReason::Christmas),
                        Holiday::Halloween => Some(RedirectReason::Halloween),
                        Holiday::AprilFools => Some(RedirectReason::AprilFools),
                        Holiday::Unknown => {
                            sample.status = EffectiveTerrainStatus::HolidayContextUnknown;
                            sample.diagnostic =
                                Some("holiday redirect flag is set but active holiday is unknown");
                            return Ok(sample);
                        }
                        Holiday::None | Holiday::Other => None,
                    };
                    if let Some(reason) = reason {
                        let Some(record) = self.redirects.get(&guid_key(initial)?) else {
                            sample.status = EffectiveTerrainStatus::RedirectMetadataMissing;
                            sample.diagnostic = Some(
                                "holiday redirect metadata for the original material is unavailable",
                            );
                            return Ok(sample);
                        };
                        let reference = match reason {
                            RedirectReason::Christmas => record.christmas,
                            RedirectReason::Halloween => record.halloween,
                            RedirectReason::AprilFools => record.april_fools,
                            _ => unreachable!("only holiday reasons enter holiday lookup"),
                        };
                        let mut step = RedirectStep {
                            reason,
                            from_guid: initial,
                            to_guid: None,
                            applied: false,
                            reference: Some(reference),
                            provenance: record.provenance,
                        };
                        match reference {
                            ExplicitGuidRef::Valid { guid, .. } => {
                                // Replacement tests validity, not target existence.
                                step.to_guid = Some(guid);
                                step.applied = true;
                                sample.effective_guid = Some(guid);
                            }
                            ExplicitGuidRef::Malformed { .. } => {
                                sample.redirect_chain[0] = Some(step);
                                sample.status = EffectiveTerrainStatus::RedirectInputMalformed;
                                sample.diagnostic = Some(
                                    "selected holiday redirect field has malformed/unconfirmed parse semantics",
                                );
                                return Ok(sample);
                            }
                            ExplicitGuidRef::Absent | ExplicitGuidRef::Invalid { .. } => {}
                        }
                        sample.redirect_chain[0] = Some(step);
                    }
                }
                // Holiday flag suppresses editor even for a missing original,
                // no matching holiday, or an invalid holiday redirect.
            } else {
                match self.context.editor {
                    EditorContext::Disabled => {}
                    EditorContext::Unknown => {
                        sample.status = EffectiveTerrainStatus::EditorContextUnknown;
                        sample.diagnostic = Some(
                            "editor redirect availability is unknown; no runtime outcome inferred",
                        );
                        return Ok(sample);
                    }
                    EditorContext::ExplicitResults(_) => {
                        if let Some(record) = self.editor.get(&guid_key(initial)?) {
                            let mut step = RedirectStep {
                                reason: RedirectReason::EditorNoMapping,
                                from_guid: initial,
                                to_guid: None,
                                applied: false,
                                reference: None,
                                provenance: record.provenance,
                            };
                            match record.result {
                                EditorRedirectResult::Asset { guid } => {
                                    step.reason = RedirectReason::EditorAsset;
                                    step.to_guid = Some(guid);
                                    // The caller already confirmed a non-null SDK
                                    // result. Missing local metadata cannot undo it.
                                    step.applied = true;
                                    sample.effective_guid = Some(guid);
                                    if !self.materials.contains_key(&guid_key(guid)?) {
                                        sample.redirect_chain[0] = Some(step);
                                        sample.status =
                                            EffectiveTerrainStatus::EditorTargetUnavailable;
                                        sample.diagnostic = Some(
                                            "caller-confirmed editor redirect was applied; target LandscapeMaterialAsset definition was not supplied to this resolver; installed data availability is not inferred",
                                        );
                                        return Ok(sample);
                                    }
                                }
                                EditorRedirectResult::KeepOriginalNoMapping => {}
                                EditorRedirectResult::KeepOriginalMissingTarget => {
                                    step.reason = RedirectReason::EditorMissingTarget
                                }
                                EditorRedirectResult::KeepOriginalWrongType => {
                                    step.reason = RedirectReason::EditorWrongType
                                }
                                EditorRedirectResult::Unavailable => {
                                    step.reason = RedirectReason::EditorUnavailable;
                                    sample.redirect_chain[0] = Some(step);
                                    sample.status = EffectiveTerrainStatus::EditorTargetUnavailable;
                                    sample.diagnostic = Some(
                                        "editor redirect result is unavailable; original retained only as provisional input",
                                    );
                                    return Ok(sample);
                                }
                            }
                            sample.redirect_chain[0] = Some(step);
                        }
                    }
                }
            }
        }
        let effective = sample
            .effective_guid
            .expect("a valid initial reference remains assigned");
        let key = guid_key(effective)?;
        let Some(material) = self.materials.get(&key) else {
            sample.status = EffectiveTerrainStatus::MissingLandscapeMaterial;
            sample.diagnostic = Some(
                "effective reference remains assigned but matching LandscapeMaterialAsset data is unavailable",
            );
            return Ok(sample);
        };
        let normalized = normalize_name(material.physics_material.as_deref());
        sample.raw_physics_material = normalized.raw;
        sample.effective_physical_name = normalized.name;
        sample.normalization = Some(normalized.normalization);
        sample.physical_status = Some(normalized.status);
        sample.material_provenance = self.redirects.get(&key).map(|metadata| metadata.provenance);
        if normalized.status == TerrainSurfaceStatus::NormalizationPending {
            sample.status = EffectiveTerrainStatus::NormalizationUnsupported;
            sample.diagnostic = Some(COMPOSITE_ENUM_UNSUPPORTED);
        } else if sample.material_provenance.is_none() {
            sample.status = EffectiveTerrainStatus::MaterialProvenanceMissing;
            sample.diagnostic =
                Some("effective material has no caller-supplied parsed-definition provenance");
        } else if normalized.status == TerrainSurfaceStatus::SourcePhysicalName {
            sample.status = EffectiveTerrainStatus::Resolved;
        } else {
            sample.status = EffectiveTerrainStatus::ResolvedNoPhysicalName;
        }
        Ok(sample)
    }
}

fn validate_provenance(provenance: DefinitionProvenance<'_>) -> Result<(), MapError> {
    let path = provenance.path;
    if path.is_empty()
        || path.len() > 1024
        || path.contains(['\\', ':'])
        || path.chars().any(char::is_control)
        || path.split('/').any(|part| {
            part.is_empty() || part == "." || part == ".." || part.ends_with(['.', ' '])
        })
        || provenance.sha256.len() != 64
        || !provenance
            .sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(MapError(
            "invalid/oversized effective terrain definition provenance".into(),
        ));
    }
    Ok(())
}

fn validate_reference(reference: ExplicitGuidRef<'_>) -> Result<(), MapError> {
    let (raw, diagnostic) = match reference {
        ExplicitGuidRef::Absent => (None, None),
        ExplicitGuidRef::Invalid { raw } => (raw, None),
        ExplicitGuidRef::Valid { raw, guid } => {
            guid_key(guid)?;
            (Some(raw), None)
        }
        ExplicitGuidRef::Malformed { raw, diagnostic } => (raw, Some(diagnostic)),
    };
    for text in raw.into_iter().chain(diagnostic) {
        if text.len() > 1024 || text.contains('\0') {
            return Err(MapError(
                "effective terrain redirect raw/diagnostic exceeds1024bytes or containsNUL".into(),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "0123456789abcdef0123456789abcdef";
    const B: &str = "abcdef0123456789abcdef0123456789";
    const C: &str = "11111111111111111111111111111111";
    const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn provenance() -> DefinitionProvenance<'static> {
        DefinitionProvenance {
            path: "Bundles/Assets/Landscapes/Materials/Synthetic.asset",
            sha256: SHA,
        }
    }
    fn metadata(guid: &str) -> TerrainMaterialRedirects<'_> {
        TerrainMaterialRedirects {
            guid,
            christmas: ExplicitGuidRef::Absent,
            halloween: ExplicitGuidRef::Absent,
            april_fools: ExplicitGuidRef::Absent,
            provenance: provenance(),
        }
    }
    fn material(guid: &str, physical: Option<&str>) -> ResolvedDefinition {
        ResolvedDefinition {
            guid: guid.into(),
            name: "synthetic".into(),
            kind: "SDG.Unturned.LandscapeMaterialAsset, Assembly-CSharp".into(),
            legacy_id: None,
            prefab_path: None,
            texture_path: None,
            mask_path: None,
            physics_material: physical.map(str::to_owned),
            rubble_destroy: false,
        }
    }
    fn tile(guids: &[Option<&str>]) -> TileDefinition {
        TileDefinition {
            coord: [0; 2],
            material_guids: guids.iter().map(|guid| guid.map(str::to_owned)).collect(),
        }
    }
    fn valid(guid: &str) -> ExplicitGuidRef<'_> {
        ExplicitGuidRef::Valid { raw: guid, guid }
    }
    fn christmas(editor: EditorContext<'_>) -> TerrainContext<'_> {
        TerrainContext {
            should_use_holiday_redirects: true,
            holiday: Holiday::Christmas,
            editor,
        }
    }

    #[test]
    fn normal_context_preserves_source_sample_and_slot_defaults_are_explicit() {
        let tiles = [tile(&[])];
        let splats = [SplatmapTile {
            coord: [0; 2],
            weights: vec![[0; 8]; 256 * 256],
        }];
        let materials = [material(DEFAULT_MATERIAL_GUID, Some("Foliage"))];
        let records = [metadata(DEFAULT_MATERIAL_GUID)];
        let effective = TerrainEffective::new(
            &tiles,
            &splats,
            &materials,
            &records,
            TerrainContext::normal_runtime_no_holiday(),
        )
        .unwrap();
        let sample = effective.sample([0.0; 2]).unwrap();
        assert_eq!(
            sample.source.status,
            TerrainSurfaceStatus::MissingAuthoredLayer
        );
        assert_eq!(sample.source.raw_weights, Some([0; 8]));
        assert_eq!(sample.authored_guid, None);
        assert_eq!(
            sample.slot_origin,
            Some(LayerSlotOrigin::ConstructorDefaultGreen)
        );
        assert_eq!(sample.initial_guid, Some(DEFAULT_MATERIAL_GUID));
        assert_eq!(sample.effective_guid, sample.initial_guid);
        assert_eq!(sample.effective_physical_name, Some("Foliage"));
        assert_eq!(sample.status, EffectiveTerrainStatus::Resolved);
        assert!(sample.redirect_chain[0].is_none());
        assert_eq!(sample.material_provenance, Some(provenance()));
        let source = TerrainSurfaces::new(&tiles, &splats, &materials).unwrap();
        assert_eq!(
            serde_json::to_value(source.sample([0.0; 2]).unwrap()).unwrap(),
            serde_json::to_value(sample.source).unwrap()
        );
        assert_eq!(
            effective.resolve_layer([0; 2], 1).unwrap().slot_origin,
            Some(LayerSlotOrigin::ConstructorInvalid)
        );
        assert_eq!(
            effective.resolve_layer([0; 2], 1).unwrap().status,
            EffectiveTerrainStatus::InvalidSelectedReference
        );
    }

    #[test]
    fn authored_null_overwrites_default_and_missing_splat_does_not_invent_weights() {
        let tiles = [tile(&[None])];
        let materials = [material(DEFAULT_MATERIAL_GUID, Some("Foliage"))];
        let records = [metadata(DEFAULT_MATERIAL_GUID)];
        let effective = TerrainEffective::new(
            &tiles,
            &[],
            &materials,
            &records,
            TerrainContext::normal_runtime_no_holiday(),
        )
        .unwrap();
        let layer = effective.resolve_layer([0; 2], 0).unwrap();
        assert_eq!(layer.slot_origin, Some(LayerSlotOrigin::AuthoredInvalid));
        assert_eq!(layer.initial_guid, None);
        assert_eq!(layer.effective_physical_name, None);
        assert_eq!(
            layer.status,
            EffectiveTerrainStatus::InvalidSelectedReference
        );
        assert_eq!(
            effective.sample([0.0; 2]).unwrap().status,
            EffectiveTerrainStatus::MissingSplatmap
        );
        assert_eq!(
            effective.resolve_layer([1; 2], 0).unwrap().status,
            EffectiveTerrainStatus::MissingTileDefinition
        );
        assert!(effective.resolve_layer([0; 2], 8).is_err());
        assert!(effective.sample([f32::NAN, 0.0]).is_err());
    }

    #[test]
    fn default_green_is_not_redirected_but_authored_same_guid_is() {
        let tiles = [tile(&[])];
        let authored = [tile(&[Some(DEFAULT_MATERIAL_GUID)])];
        let materials = [
            material(DEFAULT_MATERIAL_GUID, Some("Foliage")),
            material(B, Some("Snow")),
        ];
        let mut green = metadata(DEFAULT_MATERIAL_GUID);
        green.christmas = valid(B);
        let records = [green, metadata(B)];
        for (input, expected, origin) in [
            (
                &tiles[..],
                DEFAULT_MATERIAL_GUID,
                LayerSlotOrigin::ConstructorDefaultGreen,
            ),
            (&authored[..], B, LayerSlotOrigin::AuthoredGuid),
        ] {
            let effective = TerrainEffective::new(
                input,
                &[],
                &materials,
                &records,
                christmas(EditorContext::Unknown),
            )
            .unwrap();
            let layer = effective.resolve_layer([0; 2], 0).unwrap();
            assert_eq!(layer.slot_origin, Some(origin));
            assert_eq!(layer.effective_guid, Some(expected));
            assert_eq!(layer.status, EffectiveTerrainStatus::Resolved);
            assert_eq!(
                layer.redirect_chain[0].is_some(),
                origin == LayerSlotOrigin::AuthoredGuid
            );
        }
    }

    #[test]
    fn holiday_redirect_is_one_hop_even_for_cycles_and_self_links() {
        let tiles = [tile(&[Some(A)])];
        let materials = [
            material(A, Some("Grass")),
            material(B, Some("METAL_STATIC")),
        ];
        let mut a = metadata(A);
        let mut b = metadata(B);
        a.christmas = valid(B);
        b.christmas = valid(A);
        let records = [a, b];
        let effective = TerrainEffective::new(
            &tiles,
            &[],
            &materials,
            &records,
            christmas(EditorContext::Disabled),
        )
        .unwrap();
        let layer = effective.resolve_layer([0; 2], 0).unwrap();
        assert_eq!(layer.effective_guid, Some(B));
        assert_eq!(layer.effective_physical_name, Some("Metal"));
        assert_eq!(layer.redirect_chain.len(), 1);
        let step = layer.redirect_chain[0].unwrap();
        assert_eq!(
            (step.from_guid, step.to_guid, step.applied),
            (A, Some(B), true)
        );
        a.christmas = valid(A);
        let records = [a];
        let effective = TerrainEffective::new(
            &tiles,
            &[],
            &materials,
            &records,
            christmas(EditorContext::Disabled),
        )
        .unwrap();
        assert_eq!(
            effective.resolve_layer([0; 2], 0).unwrap().effective_guid,
            Some(A)
        );
    }

    #[test]
    fn holiday_missing_target_replaces_reference_and_never_uses_editor_fallback() {
        let tiles = [tile(&[Some(A)])];
        let materials = [material(A, Some("Grass")), material(C, Some("Concrete"))];
        let mut a = metadata(A);
        a.christmas = valid(B);
        let records = [a, metadata(C)];
        let editors = [EditorRedirect {
            original_guid: A,
            result: EditorRedirectResult::Asset { guid: C },
            provenance: provenance(),
        }];
        let effective = TerrainEffective::new(
            &tiles,
            &[],
            &materials,
            &records,
            christmas(EditorContext::ExplicitResults(&editors)),
        )
        .unwrap();
        let layer = effective.resolve_layer([0; 2], 0).unwrap();
        assert_eq!(layer.effective_guid, Some(B));
        assert_eq!(
            layer.status,
            EffectiveTerrainStatus::MissingLandscapeMaterial
        );
        assert_eq!(
            layer.redirect_chain[0].unwrap().reason,
            RedirectReason::Christmas
        );
        let missing_original = [material(C, Some("Concrete"))];
        let effective = TerrainEffective::new(
            &tiles,
            &[],
            &missing_original,
            &records,
            christmas(EditorContext::ExplicitResults(&editors)),
        )
        .unwrap();
        let layer = effective.resolve_layer([0; 2], 0).unwrap();
        assert_eq!(layer.effective_guid, Some(A));
        assert!(layer.redirect_chain[0].is_none());
    }

    #[test]
    fn invalid_absent_malformed_and_unknown_holiday_remain_different() {
        let tiles = [tile(&[Some(A)])];
        let materials = [material(A, Some("Grass"))];
        for reference in [
            ExplicitGuidRef::Absent,
            ExplicitGuidRef::Invalid {
                raw: Some("00000000000000000000000000000000"),
            },
            ExplicitGuidRef::Malformed {
                raw: Some("bad"),
                diagnostic: "invalid typed field",
            },
        ] {
            let mut a = metadata(A);
            a.christmas = reference;
            let records = [a];
            let effective = TerrainEffective::new(
                &tiles,
                &[],
                &materials,
                &records,
                christmas(EditorContext::Unknown),
            )
            .unwrap();
            let layer = effective.resolve_layer([0; 2], 0).unwrap();
            assert_eq!(layer.effective_guid, Some(A));
            let step = layer.redirect_chain[0].unwrap();
            assert!(!step.applied);
            assert_eq!(step.reference, Some(reference));
            assert_eq!(
                layer.status,
                if matches!(reference, ExplicitGuidRef::Malformed { .. }) {
                    EffectiveTerrainStatus::RedirectInputMalformed
                } else {
                    EffectiveTerrainStatus::Resolved
                }
            );
        }
        let records = [metadata(A)];
        for holiday in [Holiday::None, Holiday::Other, Holiday::Unknown] {
            let context = TerrainContext {
                holiday,
                ..christmas(EditorContext::Unknown)
            };
            let effective =
                TerrainEffective::new(&tiles, &[], &materials, &records, context).unwrap();
            assert_eq!(
                effective.resolve_layer([0; 2], 0).unwrap().status,
                if holiday == Holiday::Unknown {
                    EffectiveTerrainStatus::HolidayContextUnknown
                } else {
                    EffectiveTerrainStatus::Resolved
                }
            );
        }
    }

    #[test]
    fn all_holidays_choose_their_own_raw_field() {
        let tiles = [tile(&[Some(A)])];
        let materials = [
            material(A, Some("Grass")),
            material(B, Some("Snow")),
            material(C, Some("Sand")),
        ];
        let mut a = metadata(A);
        a.christmas = valid(B);
        a.halloween = valid(C);
        a.april_fools = ExplicitGuidRef::Invalid { raw: None };
        let records = [a, metadata(B), metadata(C)];
        for (holiday, expected) in [
            (Holiday::Christmas, B),
            (Holiday::Halloween, C),
            (Holiday::AprilFools, A),
        ] {
            let effective = TerrainEffective::new(
                &tiles,
                &[],
                &materials,
                &records,
                TerrainContext {
                    holiday,
                    ..christmas(EditorContext::Disabled)
                },
            )
            .unwrap();
            assert_eq!(
                effective.resolve_layer([0; 2], 0).unwrap().effective_guid,
                Some(expected)
            );
        }
    }

    #[test]
    fn editor_confirmed_result_is_single_hop_and_unknown_results_are_pending() {
        let tiles = [tile(&[Some(A)])];
        let materials = [material(A, Some("Grass")), material(B, Some("Snow"))];
        let records = [metadata(A), metadata(B)];
        for (result, expected_guid, expected_status) in [
            (
                EditorRedirectResult::Asset { guid: B },
                B,
                EffectiveTerrainStatus::Resolved,
            ),
            (
                EditorRedirectResult::Asset { guid: C },
                C,
                EffectiveTerrainStatus::EditorTargetUnavailable,
            ),
            (
                EditorRedirectResult::KeepOriginalNoMapping,
                A,
                EffectiveTerrainStatus::Resolved,
            ),
            (
                EditorRedirectResult::KeepOriginalMissingTarget,
                A,
                EffectiveTerrainStatus::Resolved,
            ),
            (
                EditorRedirectResult::KeepOriginalWrongType,
                A,
                EffectiveTerrainStatus::Resolved,
            ),
            (
                EditorRedirectResult::Unavailable,
                A,
                EffectiveTerrainStatus::EditorTargetUnavailable,
            ),
        ] {
            let editors = [
                EditorRedirect {
                    original_guid: A,
                    result,
                    provenance: provenance(),
                },
                EditorRedirect {
                    original_guid: B,
                    result: EditorRedirectResult::Asset { guid: A },
                    provenance: provenance(),
                },
            ];
            let effective = TerrainEffective::new(
                &tiles,
                &[],
                &materials,
                &records,
                TerrainContext {
                    editor: EditorContext::ExplicitResults(&editors),
                    ..TerrainContext::normal_runtime_no_holiday()
                },
            )
            .unwrap();
            let layer = effective.resolve_layer([0; 2], 0).unwrap();
            assert_eq!(layer.effective_guid, Some(expected_guid));
            assert_eq!(layer.status, expected_status);
            assert_eq!(
                layer.redirect_chain[0].unwrap().applied,
                matches!(result, EditorRedirectResult::Asset { .. })
            );
            if matches!(result, EditorRedirectResult::Asset { guid: C }) {
                assert_eq!(layer.effective_physical_name, None);
                assert_eq!(layer.redirect_chain[0].unwrap().to_guid, Some(C));
                assert!(
                    layer
                        .diagnostic
                        .unwrap()
                        .contains("definition was not supplied")
                );
            }
        }
        let effective = TerrainEffective::new(
            &tiles,
            &[],
            &materials,
            &records,
            TerrainContext {
                editor: EditorContext::Unknown,
                ..TerrainContext::normal_runtime_no_holiday()
            },
        )
        .unwrap();
        assert_eq!(
            effective.resolve_layer([0; 2], 0).unwrap().status,
            EffectiveTerrainStatus::EditorContextUnknown
        );
        let only_target = [material(B, Some("Snow"))];
        let editors = [EditorRedirect {
            original_guid: A,
            result: EditorRedirectResult::Asset { guid: B },
            provenance: provenance(),
        }];
        let effective = TerrainEffective::new(
            &tiles,
            &[],
            &only_target,
            &records,
            TerrainContext {
                editor: EditorContext::ExplicitResults(&editors),
                ..TerrainContext::normal_runtime_no_holiday()
            },
        )
        .unwrap();
        assert_eq!(
            effective.resolve_layer([0; 2], 0).unwrap().effective_guid,
            Some(B)
        );
    }

    #[test]
    fn missing_provenance_and_composite_enum_are_explicit_not_custom_names() {
        let tiles = [tile(&[Some(A)])];
        let materials = [material(A, Some("Grass"))];
        let effective = TerrainEffective::new(
            &tiles,
            &[],
            &materials,
            &[],
            TerrainContext::normal_runtime_no_holiday(),
        )
        .unwrap();
        assert_eq!(
            effective.resolve_layer([0; 2], 0).unwrap().status,
            EffectiveTerrainStatus::MaterialProvenanceMissing
        );
        let effective = TerrainEffective::new(
            &tiles,
            &[],
            &materials,
            &[],
            christmas(EditorContext::Disabled),
        )
        .unwrap();
        assert_eq!(
            effective.resolve_layer([0; 2], 0).unwrap().status,
            EffectiveTerrainStatus::RedirectMetadataMissing
        );
        let records = [metadata(A)];
        for raw in [
            "CLOTH_DYNAMIC,TILE_STATIC",
            "1,2",
            "Grass,Snow",
            "NONE,",
            ",",
            "cloth_dynamic, TILE_STATIC",
        ] {
            let materials = [material(A, Some(raw))];
            let effective = TerrainEffective::new(
                &tiles,
                &[],
                &materials,
                &records,
                TerrainContext::normal_runtime_no_holiday(),
            )
            .unwrap();
            let layer = effective.resolve_layer([0; 2], 0).unwrap();
            assert_eq!(layer.raw_physics_material, Some(raw));
            assert_eq!(layer.effective_physical_name, None);
            assert_eq!(
                layer.status,
                EffectiveTerrainStatus::NormalizationUnsupported
            );
            assert_eq!(layer.diagnostic, Some(COMPOSITE_ENUM_UNSUPPORTED));
        }
        let json = serde_json::to_value(effective.resolve_layer([0; 2], 0).unwrap()).unwrap();
        assert_eq!(json["status"], "redirect_metadata_missing");
    }

    #[test]
    fn record_count_duplicates_references_and_provenance_are_bounded_before_resolution() {
        let too_many = vec![metadata(A); MAX_REDIRECT_RECORDS + 1];
        assert!(
            TerrainEffective::new(
                &[],
                &[],
                &[],
                &too_many,
                TerrainContext::normal_runtime_no_holiday()
            )
            .is_err()
        );
        let duplicates = [metadata(A), metadata("0123456789ABCDEF0123456789ABCDEF")];
        assert!(
            TerrainEffective::new(
                &[],
                &[],
                &[],
                &duplicates,
                TerrainContext::normal_runtime_no_holiday()
            )
            .is_err()
        );
        let editors = [EditorRedirect {
            original_guid: A,
            result: EditorRedirectResult::KeepOriginalNoMapping,
            provenance: provenance(),
        }; 2];
        assert!(
            TerrainEffective::new(
                &[],
                &[],
                &[],
                &[],
                TerrainContext {
                    editor: EditorContext::ExplicitResults(&editors),
                    ..TerrainContext::normal_runtime_no_holiday()
                }
            )
            .is_err()
        );
        let mut invalid = metadata(A);
        invalid.christmas = valid("00000000000000000000000000000000");
        assert!(
            TerrainEffective::new(
                &[],
                &[],
                &[],
                &[invalid],
                TerrainContext::normal_runtime_no_holiday()
            )
            .is_err()
        );
        invalid = metadata(A);
        invalid.provenance.path = "../escape.asset";
        assert!(
            TerrainEffective::new(
                &[],
                &[],
                &[],
                &[invalid],
                TerrainContext::normal_runtime_no_holiday()
            )
            .is_err()
        );
        invalid.provenance = DefinitionProvenance {
            path: "safe.asset",
            sha256: "bad",
        };
        assert!(
            TerrainEffective::new(
                &[],
                &[],
                &[],
                &[invalid],
                TerrainContext::normal_runtime_no_holiday()
            )
            .is_err()
        );
        let long = "x".repeat(1025);
        invalid = metadata(A);
        invalid.christmas = ExplicitGuidRef::Malformed {
            raw: Some(&long),
            diagnostic: "bad",
        };
        assert!(
            TerrainEffective::new(
                &[],
                &[],
                &[],
                &[invalid],
                TerrainContext::normal_runtime_no_holiday()
            )
            .is_err()
        );
    }
}
