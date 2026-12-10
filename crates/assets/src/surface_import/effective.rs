//! Owned metadata envelope for the borrowed explicit terrain resolver.
use super::*;
use crate::terrain_effective::*;

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum OwnedGuidReference {
    Absent,
    Invalid {
        raw: Option<String>,
    },
    Valid {
        raw: String,
        guid: String,
    },
    Malformed {
        raw: Option<String>,
        diagnostic: String,
    },
}
impl OwnedGuidReference {
    fn borrowed(&self) -> ExplicitGuidRef<'_> {
        match self {
            Self::Absent => ExplicitGuidRef::Absent,
            Self::Invalid { raw } => ExplicitGuidRef::Invalid {
                raw: raw.as_deref(),
            },
            Self::Valid { raw, guid } => ExplicitGuidRef::Valid { raw, guid },
            Self::Malformed { raw, diagnostic } => ExplicitGuidRef::Malformed {
                raw: raw.as_deref(),
                diagnostic,
            },
        }
    }
    fn from_borrowed(value: ExplicitGuidRef<'_>) -> Self {
        match value {
            ExplicitGuidRef::Absent => Self::Absent,
            ExplicitGuidRef::Invalid { raw } => Self::Invalid {
                raw: raw.map(str::to_owned),
            },
            ExplicitGuidRef::Valid { raw, guid } => Self::Valid {
                raw: raw.into(),
                guid: guid.into(),
            },
            ExplicitGuidRef::Malformed { raw, diagnostic } => Self::Malformed {
                raw: raw.map(str::to_owned),
                diagnostic: diagnostic.into(),
            },
        }
    }
}
#[derive(Debug, Serialize)]
pub struct OwnedMaterialRedirects {
    pub christmas: OwnedGuidReference,
    pub halloween: OwnedGuidReference,
    pub april_fools: OwnedGuidReference,
}
impl TerrainMaterialSource {
    pub(super) fn redirects(&self) -> TerrainMaterialRedirects<'_> {
        TerrainMaterialRedirects {
            guid: &self.guid,
            christmas: self.redirects.christmas.borrowed(),
            halloween: self.redirects.halloween.borrowed(),
            april_fools: self.redirects.april_fools.borrowed(),
            provenance: DefinitionProvenance {
                path: &self.source.path,
                sha256: &self.source.sha256,
            },
        }
    }
}
pub(super) fn parse_redirects(bytes: &[u8]) -> Result<OwnedMaterialRedirects, String> {
    if bytes.len() > 1024 * 1024 {
        return Err("Terrain redirect definition exceeds1MiB".into());
    }
    let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
    let doc = native_dat::parse(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let body = doc
        .root
        .get("Asset")
        .and_then(native_dat::Value::as_object)
        .unwrap_or(&doc.root);
    let read = |name| -> Result<OwnedGuidReference, String> {
        let Some(value) = body.get(name) else {
            return Ok(OwnedGuidReference::Absent);
        };
        // AssetReference<T>(IDatNode) explicitly supports a scalar IDatValue
        // as well as a dictionary containing GUID (pinned SDK lines61..75).
        let value = if let Some(object) = value.as_object() {
            object.get("GUID")
        } else {
            Some(value)
        };
        let Some(value) = value else {
            return Ok(OwnedGuidReference::Invalid { raw: None });
        };
        if matches!(value, native_dat::Value::Flag) {
            return Ok(OwnedGuidReference::Invalid { raw: None });
        }
        let Some(raw) = value.as_str() else {
            return Ok(OwnedGuidReference::Malformed {
                raw: None,
                diagnostic: "AssetReference GUID is not a string".into(),
            });
        };
        if raw.len() > 1024 {
            return Err("Terrain redirect raw GUID exceeds1024bytes".into());
        }
        if raw.trim().is_empty()
            || raw.trim() == "00000000000000000000000000000000"
            || raw.trim() == "00000000-0000-0000-0000-000000000000"
        {
            return Ok(OwnedGuidReference::Invalid {
                raw: Some(raw.into()),
            });
        }
        Ok(match crate::source::canonical_guid(raw) {
            Some(guid) => OwnedGuidReference::Valid {
                raw: raw.into(),
                guid,
            },
            None => OwnedGuidReference::Malformed {
                raw: Some(raw.into()),
                diagnostic: "GUID outside audited nonzero32/36hex subset; no redirect inferred"
                    .into(),
            },
        })
    };
    Ok(OwnedMaterialRedirects {
        christmas: read("Christmas_Redirect")?,
        halloween: read("Halloween_Redirect")?,
        april_fools: read("AprilFools_Redirect")?,
    })
}

#[derive(Debug, Serialize)]
pub struct OwnedDefinitionProvenance {
    pub path: String,
    pub sha256: String,
}
impl From<DefinitionProvenance<'_>> for OwnedDefinitionProvenance {
    fn from(value: DefinitionProvenance<'_>) -> Self {
        Self {
            path: value.path.into(),
            sha256: value.sha256.into(),
        }
    }
}
#[derive(Debug, Serialize)]
pub struct OwnedRedirectStep {
    pub reason: RedirectReason,
    pub from_guid: String,
    pub to_guid: Option<String>,
    pub applied: bool,
    pub reference: Option<OwnedGuidReference>,
    pub provenance: OwnedDefinitionProvenance,
}
impl From<RedirectStep<'_>> for OwnedRedirectStep {
    fn from(v: RedirectStep<'_>) -> Self {
        Self {
            reason: v.reason,
            from_guid: v.from_guid.into(),
            to_guid: v.to_guid.map(str::to_owned),
            applied: v.applied,
            reference: v.reference.map(OwnedGuidReference::from_borrowed),
            provenance: v.provenance.into(),
        }
    }
}
#[derive(Debug, Serialize)]
pub struct OwnedEffectiveLayer {
    pub tile_coord: [i32; 2],
    pub layer: usize,
    pub slot_origin: Option<LayerSlotOrigin>,
    pub authored_guid: Option<String>,
    pub initial_guid: Option<String>,
    pub effective_guid: Option<String>,
    pub redirect_chain: [Option<OwnedRedirectStep>; 1],
    pub raw_physics_material: Option<String>,
    pub effective_physical_name: Option<String>,
    pub normalization: Option<PhysicalNameNormalization>,
    pub physical_status: Option<TerrainSurfaceStatus>,
    pub material_provenance: Option<OwnedDefinitionProvenance>,
    pub status: EffectiveTerrainStatus,
    pub diagnostic: Option<&'static str>,
}
impl From<EffectiveTerrainLayer<'_>> for OwnedEffectiveLayer {
    fn from(v: EffectiveTerrainLayer<'_>) -> Self {
        Self {
            tile_coord: v.tile_coord,
            layer: v.layer,
            slot_origin: v.slot_origin,
            authored_guid: v.authored_guid.map(str::to_owned),
            initial_guid: v.initial_guid.map(str::to_owned),
            effective_guid: v.effective_guid.map(str::to_owned),
            redirect_chain: v.redirect_chain.map(|v| v.map(Into::into)),
            raw_physics_material: v.raw_physics_material.map(str::to_owned),
            effective_physical_name: v.effective_physical_name.map(str::to_owned),
            normalization: v.normalization,
            physical_status: v.physical_status,
            material_provenance: v.material_provenance.map(Into::into),
            status: v.status,
            diagnostic: v.diagnostic,
        }
    }
}
#[derive(Debug, Serialize)]
pub struct EffectiveTerrainReport {
    pub context: EffectiveContextSummary,
    /// Source terrain_points.selection.selected_layer indexes this tile's slot.
    pub selection_link: &'static str,
    pub layers: Vec<OwnedEffectiveLayer>,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn redirect_parsing_preserves_absence_null_valid_and_unsupported_without_guessing() {
        let r=parse_redirects(b"Asset\n{\nChristmas_Redirect\n{\nGUID 11111111111111111111111111111111\n}\nHalloween_Redirect\n{\nGUID 00000000000000000000000000000000\n}\n}\n").unwrap();
        assert!(matches!(r.christmas, OwnedGuidReference::Valid { .. }));
        assert!(matches!(r.halloween, OwnedGuidReference::Invalid { .. }));
        assert!(matches!(r.april_fools, OwnedGuidReference::Absent));
        let r = parse_redirects(b"Christmas_Redirect invalid\nHalloween_Redirect\n{\n}\n").unwrap();
        assert!(matches!(r.christmas, OwnedGuidReference::Malformed { .. }));
        assert!(matches!(
            r.halloween,
            OwnedGuidReference::Invalid { raw: None }
        ));
        assert!(parse_redirects(b"Christmas_Redirect x\nChristmas_Redirect y\n").is_err());
        let scalar=parse_redirects(b"Christmas_Redirect 11111111-1111-1111-1111-111111111111\nHalloween_Redirect 00000000000000000000000000000000\nAprilFools_Redirect\n").unwrap();
        assert!(
            matches!(scalar.christmas,OwnedGuidReference::Valid {ref guid,..} if guid=="11111111111111111111111111111111")
        );
        assert!(matches!(
            scalar.halloween,
            OwnedGuidReference::Invalid { .. }
        ));
        assert!(matches!(
            scalar.april_fools,
            OwnedGuidReference::Invalid { raw: None }
        ));
    }
}
