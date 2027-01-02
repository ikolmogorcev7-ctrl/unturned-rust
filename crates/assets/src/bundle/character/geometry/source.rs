use super::*;
use serde::ser::{SerializeSeq, SerializeStruct};
use unity_rs_core::{
    mesh::{MeshGeometry, read_mesh_geometry},
    serialized::SerializedFile,
};

pub(in crate::bundle::character) struct Capture {
    meshes: Vec<SourceSkinnedMesh>,
    counters: GeometryCounters,
    graph: String,
}
fn identity(id: &CharacterIdentity, class: i32) -> GeometryResult<()> {
    if id.class_id != class
        || id.object_bytes == 0
        || id.object_bytes > 4 * 1024 * 1024
        || id.serialized_file.is_empty()
        || id.serialized_file.len() > 1024
        || id.path_id.len() > 20
        || id.path_id.parse::<i64>().ok().is_none_or(|n| n == 0)
        || id.object_sha256.len() != 64
        || !id
            .object_sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(GeometryError::Invalid(
            "Geometry invalid full source identity/class/size before I/O".into(),
        ));
    }
    Ok(())
}
/// No list-ordinal join: full Mesh and renderer identities plus graph/palette are required.
pub(super) fn select<'a>(
    audit: &'a CharacterMeshPreflightAudit,
    roots: &root_bone::RootBoneAudit,
    graph: &str,
) -> GeometryResult<Vec<(&'a SkinBinding, &'a preflight::DecodedMeshPreflight)>> {
    if audit.character.skins.len() != 2
        || audit.mesh_preflights.len() != 2
        || roots.bindings.len() != 2
    {
        return Err(GeometryError::Invalid(
            "Geometry requires exactly two unique skin/preflight/rootBone records".into(),
        ));
    }
    if roots.graph_fingerprint != graph {
        return Err(GeometryError::Invalid(
            "Geometry source graph generation mismatch".into(),
        ));
    }
    let mut renderers = BTreeSet::new();
    let mut meshes = BTreeSet::new();
    let mut selected = Vec::new();
    selected
        .try_reserve_exact(2)
        .map_err(|e| GeometryError::Budget(e.to_string()))?;
    for skin in &audit.character.skins {
        identity(&skin.renderer, 137)?;
        identity(&skin.mesh, 43)?;
        if !renderers.insert((&skin.renderer.serialized_file, &skin.renderer.path_id))
            || !meshes.insert((&skin.mesh.serialized_file, &skin.mesh.path_id))
        {
            return Err(GeometryError::Invalid(
                "Duplicate geometry renderer/Mesh identity".into(),
            ));
        }
        if skin.bone_palette.is_empty()
            || skin.bone_palette.len() > 256
            || skin
                .bone_palette
                .iter()
                .any(|&i| i >= audit.character.nodes.len())
            || skin.node >= audit.character.nodes.len()
        {
            return Err(GeometryError::Invalid(
                "Geometry renderer/palette outside source graph".into(),
            ));
        }
        let matches: Vec<_> = audit
            .mesh_preflights
            .iter()
            .filter(|p| p.preflight.object == skin.mesh)
            .collect();
        let [preflight] = matches.as_slice() else {
            return Err(GeometryError::Invalid(
                "Missing/duplicate full Mesh preflight identity".into(),
            ));
        };
        if !preflight.exact_pin_guard_retained
            || preflight.decoder_calls != 1
            || preflight.preflight.raw.bind_pose_count != skin.bone_palette.len() as u64
        {
            return Err(GeometryError::Invalid(
                "Geometry requires retained original guard and matching bind/palette counts".into(),
            ));
        }
        let joins: Vec<_> = roots
            .bindings
            .iter()
            .filter(|r| r.renderer == skin.renderer)
            .collect();
        let [root] = joins.as_slice() else {
            return Err(GeometryError::Invalid(
                "Missing/duplicate full renderer rootBone companion identity".into(),
            ));
        };
        let join = &root.join;
        if join.status != root_bone::joins::RootBoneJoinStatus::Resolved
            || join.graph_fingerprint != graph
            || join.renderer.as_ref() != Some(&skin.renderer)
            || join.renderer_node != Some(skin.node)
            || join.renderer_owner.as_ref() != Some(&audit.character.nodes[skin.node].game_object)
            || join.palette_nodes != skin.bone_palette
        {
            return Err(GeometryError::Invalid(
                "Geometry renderer/owner/palette/generation companion mismatch".into(),
            ));
        }
        selected.push((skin, *preflight));
    }
    Ok(selected)
}
fn layout(file: &SerializedFile, o: usize) -> GeometryResult<raw_mesh::RawMeshLayout<'_>> {
    let h = file
        .objects
        .get(o)
        .ok_or_else(|| GeometryError::Invalid("Missing selected Mesh object header".into()))?;
    let t = h
        .serialized_type_index
        .and_then(|i| file.types.get(i))
        .ok_or_else(|| {
            GeometryError::Unsupported("Missing Mesh serialized native type metadata".into())
        })?;
    Ok(raw_mesh::RawMeshLayout {
        unity_version: &file.unity_version.full_version,
        serialized_version: file.header.version.0,
        endianness: file.header.endianness,
        target_platform: file.target_platform,
        class_id: h.class_id,
        serialized_type_class_id: t.class_id,
        object_byte_start: h.byte_start,
        old_type_hash: t.old_type_hash,
        is_stripped_type: t.is_stripped_type,
        script_type_index: t.script_type_index,
        script_id: t.script_id,
        type_tree_enabled: file.type_tree_enabled,
    })
}
fn owned_strings(
    skin: &SkinBinding,
    raw: &raw_mesh::RawMeshEvidence,
    graph: &str,
) -> GeometryResult<u64> {
    let mut n = 0u64;
    // Mesh identity is owned twice: direct association and immutable raw binding.
    for id in [&skin.renderer, &skin.mesh, &skin.mesh] {
        for s in [&id.serialized_file, &id.path_id, &id.object_sha256] {
            if s.len() > 1024 {
                return Err(GeometryError::Budget(
                    "Geometry source string exceeds1KiB".into(),
                ));
            }
            n = budget::add(n, s.len() as u64)?;
        }
    }
    for s in [raw.name.as_str(), raw.stream_path.as_str(), graph] {
        if s.len() > 1024 {
            return Err(GeometryError::Budget(
                "Geometry source string exceeds1KiB".into(),
            ));
        }
        n = budget::add(n, s.len() as u64)?;
    }
    budget::add(n, 128) // legacy geometry SHA and full payload SHA, both64 ASCII bytes
}
pub(in crate::bundle::character) fn capture(
    bundle: &BundleReader,
    audit: &CharacterMeshPreflightAudit,
    roots: &root_bone::RootBoneAudit,
) -> GeometryResult<Capture> {
    let graph = root_bone::joins::graph_fingerprint(&audit.character.nodes)
        .map_err(|e| GeometryError::Invalid(e.to_string()))?;
    let selected = select(audit, roots, &graph)?;
    let mut budget = budget::Budget::new(budget::RetainLimits::default())?;
    let mut result = Vec::new();
    result
        .try_reserve_exact(2)
        .map_err(|e| GeometryError::Budget(e.to_string()))?;
    for (skin, old) in selected {
        let indices: Vec<_> = bundle
            .collection
            .serialized_files()
            .iter()
            .enumerate()
            .filter(|(_, f)| f.path == skin.mesh.serialized_file)
            .map(|(i, _)| i)
            .collect();
        let [f] = indices.as_slice() else {
            return Err(GeometryError::Invalid(
                "Missing/duplicate selected serialized filename".into(),
            ));
        };
        let key = (
            *f,
            skin.mesh
                .path_id
                .parse::<i64>()
                .map_err(|e| GeometryError::Invalid(e.to_string()))?,
        );
        let (f, o) = bundle.locate(key).map_err(GeometryError::Invalid)?;
        let file = &bundle.collection.serialized_files()[f].file;
        let context = layout(file, o)?;
        raw_mesh::validate_layout(context)?; // before capture/seek
        if file.objects[o].byte_size != skin.mesh.object_bytes || file.objects[o].class_id != 43 {
            return Err(GeometryError::Invalid(
                "Selected Mesh metadata differs from admitted identity before read".into(),
            ));
        }
        let p = budget::plan_raw(&old.preflight.raw)?;
        budget.charge(
            skin.mesh.object_bytes,
            owned_strings(skin, &old.preflight.raw, &graph)?,
            p,
        )?;
        let mut bytes = Vec::new();
        let size = usize::try_from(skin.mesh.object_bytes)
            .map_err(|_| GeometryError::Budget("Raw Mesh size conversion".into()))?;
        bytes
            .try_reserve_exact(size)
            .map_err(|e| GeometryError::Budget(e.to_string()))?;
        bytes.resize(size, 0);
        file.object_region(o)
            .map_err(|e| GeometryError::Invalid(e.to_string()))?
            .cursor()
            .read_exact(&mut bytes)
            .map_err(|e| GeometryError::Invalid(e.to_string()))?;
        // Accepted C009 evidence uses the identical private FrozenSource object and
        // identity. It supplies the early retention plan; this helper independently
        // rechecks current bytes/SHA/raw layout AND exact pins before the new callback.
        let (bound, mut decoded) = preflight::before_decoder(
            &bytes,
            &skin.mesh,
            context,
            raw_mesh::RawMeshLimits::default(),
            || {
                budget.counters.geometry_decoder_calls += 1;
                read_mesh_geometry(file, o, skin_read_limits()).map_err(text_error)
            },
        )?;
        drop(bytes);
        let mesh = retain(skin, &graph, bound, &mut decoded, &old.geometry_sha256, p)?;
        result.push(mesh);
    }
    budget.counters.legacy_mesh_decoder_calls = audit
        .mesh_preflights
        .iter()
        .map(|p| u64::from(p.decoder_calls))
        .sum();
    Ok(Capture {
        meshes: result,
        counters: budget.counters,
        graph,
    })
}
pub(super) fn retain(
    skin: &SkinBinding,
    graph: &str,
    bound: preflight::BoundMeshPreflight,
    geometry: &mut MeshGeometry,
    old_geometry: &str,
    p: budget::Plan,
) -> GeometryResult<SourceSkinnedMesh> {
    let raw = &bound.raw;
    if bound.object != skin.mesh
        || geometry.mesh.path_id.to_string() != skin.mesh.path_id
        || geometry.mesh.vertices.len() as u64 != p.vertices
        || geometry.mesh.bind_poses.len() as u64 != p.binds
        || geometry.mesh.sub_meshes.len() as u64 != p.sub_meshes
        || geometry.mesh.name != raw.name
        || geometry.mesh.blend_shapes.is_some()
    {
        return Err(GeometryError::Invalid(
            "Decoded Mesh identity/counts/name/blend-shape mismatch".into(),
        ));
    }
    let digest = projection::geometry_sha256(&geometry.mesh);
    if digest != old_geometry {
        return Err(GeometryError::Invalid(
            "Geometry changed from accepted C009 digest of same full Mesh identity".into(),
        ));
    }
    attributes::validate_attributes(geometry, raw)?;
    // Every submesh is checked before moving any arrays into the result.
    let mut total = 0u64;
    for (ordinal, (decoded, s)) in geometry
        .mesh
        .sub_meshes
        .iter()
        .zip(&raw.sub_meshes)
        .enumerate()
    {
        let end = budget::add(u64::from(s.first_vertex), u64::from(s.vertex_count))?;
        let byte_end = budget::add(
            u64::from(s.first_byte),
            budget::mul(u64::from(s.index_count), 2)?,
        )?;
        if s.topology != 0
            || s.base_vertex != 0
            || !s.index_count.is_multiple_of(3)
            || !s.first_byte.is_multiple_of(2)
            || end > p.vertices
            || byte_end > raw.index_bytes
            || (
                decoded.first_byte,
                decoded.index_count,
                decoded.first_vertex,
                decoded.vertex_count,
            ) != (s.first_byte, s.index_count, s.first_vertex, s.vertex_count)
            || decoded.indices.len() != s.index_count as usize
            || decoded
                .indices
                .iter()
                .any(|&i| u64::from(i) >= p.vertices || i < s.first_vertex || u64::from(i) >= end)
        {
            return Err(GeometryError::Invalid(format!(
                "Geometry submesh{ordinal} source range/count/index mismatch"
            )));
        }
        total = budget::add(total, decoded.indices.len() as u64)?;
    }
    if total != p.indices {
        return Err(GeometryError::Invalid(
            "Decoded ordered submesh indices do not cover admitted index count".into(),
        ));
    }
    let influences = influences::retain_influences(&mut geometry.mesh, raw)?;
    let attributes = attributes::retain_attributes(geometry, raw)?;
    let mut sub_meshes = Vec::new();
    sub_meshes
        .try_reserve_exact(raw.sub_meshes.len())
        .map_err(|e| GeometryError::Budget(e.to_string()))?;
    for (ordinal, (s, decoded)) in raw
        .sub_meshes
        .iter()
        .zip(std::mem::take(&mut geometry.mesh.sub_meshes))
        .enumerate()
    {
        sub_meshes.push(SourceSubMesh {
            ordinal,
            raw: s.clone(),
            indices: decoded.indices,
        });
    }
    let mut palette = Vec::new();
    palette
        .try_reserve_exact(skin.bone_palette.len())
        .map_err(|e| GeometryError::Budget(e.to_string()))?;
    palette.extend_from_slice(&skin.bone_palette);
    let actual = budget::add(
        budget::add(attributes.numeric_bytes(), influences.numeric_bytes())?,
        budget::add(
            budget::mul(total, 4)?,
            budget::mul(palette.len() as u64, 8)?,
        )?,
    )?;
    if actual != p.retained {
        return Err(GeometryError::Invalid(
            "Retained numeric byte plan differs from actual arrays".into(),
        ));
    }
    let mut value = SourceSkinnedMesh {
        renderer: skin.renderer.clone(),
        mesh: skin.mesh.clone(),
        graph: graph.into(),
        palette,
        raw: bound,
        attributes,
        sub_meshes,
        influences,
        old_geometry: digest,
        payload: String::new(),
        numeric_bytes: actual,
    };
    value.payload = fingerprint::mesh(&value);
    Ok(value)
}
pub(in crate::bundle::character) fn finish(
    legacy: curves::CharacterCurvesImport,
    capture: Capture,
) -> GeometryResult<CharacterGeometryImport> {
    if legacy.graph_fingerprint() != capture.graph {
        return Err(GeometryError::Invalid(
            "Geometry/C011 generation changed before publication".into(),
        ));
    }
    let c011 = fingerprint::canonical(&legacy.report(), 2 * 1024 * 1024)?;
    let generation = fingerprint::generation(&capture.graph, &capture.meshes);
    let result = CharacterGeometryImport {
        legacy,
        meshes: capture.meshes,
        counters: capture.counters,
        generation,
        c011,
    };
    fingerprint::canonical(&result.report(), 2 * 1024 * 1024)?;
    Ok(result)
}

/// Bounded metadata view; no legacy reports, key arrays or numeric mesh arrays.
pub struct CharacterGeometryReport<'a>(pub(super) &'a CharacterGeometryImport);
impl Serialize for CharacterGeometryReport<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let v = self.0;
        let legacy = &v.legacy.legacy().original.character;
        let mut s = serializer.serialize_struct("CharacterGeometryReport", 15)?;
        s.serialize_field("schema", &1u32)?;
        s.serialize_field("sources", &legacy.sources)?;
        s.serialize_field(
            "sources_verified_unchanged",
            &legacy.sources_verified_unchanged,
        )?;
        s.serialize_field(
            "class43_layout_provenance",
            &v.legacy.legacy().original.layout_provenance,
        )?;
        s.serialize_field(
            "accepted_class137_reference",
            &v.legacy.legacy().root_bones.layout,
        )?;
        s.serialize_field(
            "reader_provenance",
            &ReaderProvenance {
                crate_version: "unity-rs-core=0.6.3",
                api: "mesh::read_mesh_geometry",
                vcs: "bc6e2a78f60d93d6e21b9445171fb431dff18c30",
                mesh_rs_bytes: 178891,
                mesh_rs_sha256: "987db172af25fcfefdcbe6aee49e539e088993372552447a8b50a60a087c3922",
                raw_and_exact_pin_guards_retained: true,
            },
        )?;
        s.serialize_field("source_graph_fingerprint", v.legacy.graph_fingerprint())?;
        s.serialize_field("payload_generation", &v.generation)?;
        s.serialize_field("meshes", &MeshesView(&v.meshes))?;
        s.serialize_field("geometry_counters", &v.counters)?;
        s.serialize_field("legacy_c011_counters", v.legacy.counters())?;
        s.serialize_field("legacy_c008_c009_c010", v.legacy.compatibility())?;
        s.serialize_field("legacy_c011_metadata", &v.c011)?;
        s.serialize_field("retained_limits", &budget::RetainLimits::default())?;
        s.serialize_field("limitations",&[
            "Source Unity mesh-local bits only; no reflection, UV flip, normalization, vertex reorder or native/runtime identity",
            "UNorm8 colors are public-decoder normalized f32, not original color bytes; no gamma conversion",
            "Only exact pinned resident Mesh1815/N2 and1818/N4 admitted; absent channels stay absent; decoded padding excluded",
            "Authored bind matrices remain in unchanged legacy/SourceRig evidence; decoded temporary binds and bone hashes are dropped",
            "Legacy C008/C009/C010/C011 meanings/limits/counters/blockers unchanged; new influence proof is separate",
            "Source geometry admission is not B2 instance/frame/LOD/material/normal-tangent deformation, animation evaluator or original render parity",
            "Numeric byte counters are logical array representation, not allocator/RSS or process peak; immutable FrozenSource and old C011 coexist",
        ])?;
        s.end()
    }
}
#[derive(Serialize)]
struct ReaderProvenance {
    crate_version: &'static str,
    api: &'static str,
    vcs: &'static str,
    mesh_rs_bytes: u64,
    mesh_rs_sha256: &'static str,
    raw_and_exact_pin_guards_retained: bool,
}
struct MeshesView<'a>(&'a [SourceSkinnedMesh]);
impl Serialize for MeshesView<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct View<'a> {
            renderer: &'a CharacterIdentity,
            mesh: &'a CharacterIdentity,
            source_graph_fingerprint: &'a str,
            ordered_palette_nodes: &'a [usize],
            raw_preflight: &'a preflight::BoundMeshPreflight,
            attributes: &'a [attributes::AttributeMetadata; 12],
            attribute_diagnostics: &'a attributes::AttributeDiagnostics,
            influences: &'a influences::InfluenceMetadata,
            legacy_geometry_sha256: &'a str,
            payload_fingerprint: &'a str,
            retained_numeric_bytes: u64,
            sub_meshes: SubMeshesView<'a>,
        }
        let mut s = serializer.serialize_seq(Some(self.0.len()))?;
        for m in self.0 {
            s.serialize_element(&View {
                renderer: &m.renderer,
                mesh: &m.mesh,
                source_graph_fingerprint: &m.graph,
                ordered_palette_nodes: &m.palette,
                raw_preflight: &m.raw,
                attributes: m.attributes.metadata(),
                attribute_diagnostics: m.attributes.diagnostics(),
                influences: m.influences.metadata(),
                legacy_geometry_sha256: &m.old_geometry,
                payload_fingerprint: &m.payload,
                retained_numeric_bytes: m.numeric_bytes,
                sub_meshes: SubMeshesView(&m.sub_meshes),
            })?;
        }
        s.end()
    }
}
struct SubMeshesView<'a>(&'a [SourceSubMesh]);
impl Serialize for SubMeshesView<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct SubView<'a> {
            ordinal: usize,
            source: &'a raw_mesh::RawSubMesh,
            decoded_index_count: usize,
            decoded_representation: &'static str,
        }
        let mut s = serializer.serialize_seq(Some(self.0.len()))?;
        for sub in self.0 {
            s.serialize_element(&SubView {
                ordinal: sub.ordinal,
                source: &sub.raw,
                decoded_index_count: sub.indices.len(),
                decoded_representation: "public_decoder_u32_unreordered",
            })?;
        }
        s.end()
    }
}
