//! Metadata adapter for the content audit; never decodes textures or mesh geometry.
use super::*;
use crate::material_audit::graph::{Node, Reader, Reference, Source, Status};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub(crate) struct Catalog<'a> {
    pub bundle: &'a BundleReader,
    pub origin: Source,
    pub definitions: BTreeMap<String, Node>,
    pub keys: BTreeMap<String, Key>,
}

impl<'a> Catalog<'a> {
    pub fn new(bundle: &'a BundleReader, origin: Source) -> Result<Self, String> {
        let mut keys = BTreeMap::new();
        for (fi, loaded) in bundle.collection.serialized_files().iter().enumerate() {
            for object in &loaded.file.objects {
                let id = object_id(&origin, &loaded.path, object.path_id);
                if keys.insert(id, (fi, object.path_id)).is_some() {
                    return Err("Duplicate serialized file/path ID in audit catalog".into());
                }
            }
        }
        Ok(Self {
            bundle,
            origin,
            definitions: BTreeMap::new(),
            keys,
        })
    }

    fn id(&self, key: Key) -> String {
        object_id(
            &self.origin,
            &self.bundle.collection.serialized_files()[key.0].path,
            key.1,
        )
    }

    pub fn container_reference(&self, path: &str, class: i32) -> Result<String, String> {
        self.bundle.container(path, class).map(|key| self.id(key))
    }

    fn add_reference(&self, node: &mut Node, fi: usize, slot: String, ptr: ObjectReference) {
        if ptr.is_null() {
            node.facts
                .insert(format!("null_reference/{slot}"), json!(true));
            return;
        }
        match self.bundle.reference(fi, ptr) {
            Ok(key) => node.references.push(Reference {
                slot,
                target: self.id(key),
            }),
            Err(error) => {
                node.status = Status::Unresolved;
                node.diagnostics.push(format!(
                    "{slot}: fileID={} pathID={}: {error}",
                    ptr.file_id, ptr.path_id
                ));
            }
        }
    }

    fn object(&self, id: &str, key: Key) -> Result<Node, String> {
        let (fi, oi) = self.bundle.locate(key)?;
        let file = &self.bundle.collection.serialized_files()[fi].file;
        let object = &file.objects[oi];
        // Per-object bytes and type-tree allocations are bounded independently.
        if object.byte_size > 16 * 1024 * 1024 {
            return Err("Object exceeds 16MiB audit budget".into());
        }
        let mut cursor = file.object_region(oi).map_err(text_error)?.cursor();
        let mut hasher = Sha256::new();
        let mut buffer = [0; 64 * 1024];
        loop {
            let n = cursor.read(&mut buffer).map_err(text_error)?;
            if n == 0 {
                break;
            }
            hasher.update(&buffer[..n]);
        }
        let mut node = Node {
            id: id.into(),
            kind: format!("unity_class_{}", object.class_id),
            status: Status::Supported,
            source: self.source(id),
            object_sha256: Some(format!("{:x}", hasher.finalize())),
            facts: BTreeMap::from([
                ("class_id".into(), json!(object.class_id)),
                ("path_id".into(), json!(object.path_id.to_string())),
                ("serialized_bytes".into(), json!(object.byte_size)),
                (
                    "unity_version".into(),
                    json!(file.unity_version.full_version),
                ),
                (
                    "support_scope".into(),
                    json!("metadata_only_not_runtime_parity"),
                ),
            ]),
            references: vec![],
            diagnostics: vec![],
        };
        if object.class_id == 21 {
            let material = read_material(
                file,
                oi,
                MaterialReadLimits {
                    maximum_object_bytes: 1024 * 1024,
                    maximum_string_bytes: 4096,
                    maximum_total_string_bytes: 64 * 1024,
                    maximum_array_elements: 4096,
                },
            )
            .map_err(text_error)?;
            if material
                .saved_properties
                .floats
                .iter()
                .any(|p| !p.value.is_finite())
                || material
                    .saved_properties
                    .colors
                    .iter()
                    .any(|p| p.value.iter().any(|v| !v.is_finite()))
                || material
                    .saved_properties
                    .texture_environments
                    .iter()
                    .any(|p| {
                        p.value
                            .scale
                            .iter()
                            .chain(&p.value.offset)
                            .any(|v| !v.is_finite())
                    })
            {
                return Err(
                    "Non-finite material property; refusing lossy JSON null substitution".into(),
                );
            }
            node.kind = "material".into();
            node.status = Status::Pending;
            node.facts.insert("name".into(), json!(material.name));
            node.facts.insert(
                "keywords".into(),
                json!([
                    material.legacy_shader_keywords,
                    material.valid_keywords,
                    material.invalid_keywords
                ]),
            );
            node.facts.insert(
                "custom_render_queue".into(),
                json!(material.custom_render_queue),
            );
            node.facts
                .insert("tags".into(), json!(material.string_tags));
            node.facts.insert(
                "disabled_shader_passes".into(),
                json!(material.disabled_shader_passes),
            );
            node.facts.insert(
                "unparsed_trailing_bytes".into(),
                json!(material.trailing_bytes),
            );
            node.facts
                .insert("lightmap_flags".into(), json!(material.lightmap_flags));
            node.facts.insert(
                "enable_instancing_variants".into(),
                json!(material.enable_instancing_variants),
            );
            for (kind, names) in [
                (
                    "floats",
                    material
                        .saved_properties
                        .floats
                        .iter()
                        .map(|p| p.name.as_str())
                        .collect::<Vec<_>>(),
                ),
                (
                    "integers",
                    material
                        .saved_properties
                        .integers
                        .iter()
                        .map(|p| p.name.as_str())
                        .collect(),
                ),
                (
                    "colors",
                    material
                        .saved_properties
                        .colors
                        .iter()
                        .map(|p| p.name.as_str())
                        .collect(),
                ),
                (
                    "textures",
                    material
                        .saved_properties
                        .texture_environments
                        .iter()
                        .map(|p| p.name.as_str())
                        .collect(),
                ),
            ] {
                let mut seen = HashSet::new();
                for name in names {
                    if !seen.insert(name) {
                        node.diagnostics.push(format!(
                            "Duplicate {kind} property {name:?}; authored entries preserved"
                        ));
                    }
                }
            }
            self.add_reference(&mut node, fi, "shader".into(), material.shader);
            // Lists preserve duplicate property names instead of silently choosing one.
            node.facts.insert(
                "floats".into(),
                json!(
                    material
                        .saved_properties
                        .floats
                        .iter()
                        .map(|p| json!({"name":p.name,"value":p.value}))
                        .collect::<Vec<_>>()
                ),
            );
            node.facts.insert(
                "integers".into(),
                json!(
                    material
                        .saved_properties
                        .integers
                        .iter()
                        .map(|p| json!({"name":p.name,"value":p.value}))
                        .collect::<Vec<_>>()
                ),
            );
            node.facts.insert(
                "colors".into(),
                json!(
                    material
                        .saved_properties
                        .colors
                        .iter()
                        .map(|p| json!({"name":p.name,"value":p.value}))
                        .collect::<Vec<_>>()
                ),
            );
            let mut slots = Vec::new();
            for (index, p) in material
                .saved_properties
                .texture_environments
                .iter()
                .enumerate()
            {
                slots.push(json!({"name":p.name,"scale":p.value.scale,"offset":p.value.offset,"is_null":p.value.texture.is_null()}));
                self.add_reference(
                    &mut node,
                    fi,
                    format!("texture/{index}/{}", p.name),
                    p.value.texture,
                );
            }
            node.facts.insert("texture_slots".into(), json!(slots));
            node.diagnostics.push("Saved values retained without assuming shader defaults or normal/specular/smoothness/alpha channel semantics; runtime material contract pending DATA-001".into());
            return Ok(node);
        }
        if !matches!(
            object.class_id,
            1 | 4 | 23 | 28 | 33 | 43 | 48 | 64 | 137 | 205
        ) {
            node.status = Status::Pending;
            node.diagnostics.push("Component fingerprinted; dependencies/behavior outside this material audit are pending".into());
            return Ok(node);
        }
        let tree = match file
            .read_type_tree_value_with_limits(
                oi,
                TypeTreeReadLimits {
                    maximum_depth: 64,
                    maximum_values: 100_000,
                    maximum_array_elements: 50_000,
                    maximum_string_bytes: 4096,
                    maximum_byte_array_bytes: 8 * 1024 * 1024,
                    maximum_typeless_bytes: 16 * 1024 * 1024,
                    maximum_materialized_bytes: 16 * 1024 * 1024,
                    ..Default::default()
                },
            )
            .map_err(text_error)
        {
            Ok(tree) => tree,
            Err(error) => {
                node.status = Status::Pending;
                node.diagnostics
                    .push(format!("Bounded type-tree metadata unavailable: {error}"));
                return Ok(node);
            }
        };
        if let Some(name) = string_field(&tree, "m_Name") {
            node.facts.insert("name".into(), json!(name));
        }
        match object.class_id {
            1 => {
                node.kind = "game_object".into();
                let game = read_game_object(file, oi, scene_limits()).map_err(text_error)?;
                node.facts.insert("layer".into(), json!(game.layer));
                copy_fields(&tree, &["m_IsActive", "m_Tag"], &mut node.facts);
                for (i, c) in game.components.iter().enumerate() {
                    self.add_reference(&mut node, fi, format!("component/{i}"), c.component);
                }
            }
            4 => {
                node.kind = "transform".into();
                let transform = read_transform(file, oi, scene_limits()).map_err(text_error)?;
                // Owner and parent are structural back-references, not dependency edges.
                for (i, child) in transform.children.iter().enumerate() {
                    let result = (|| {
                        let k = self.bundle.reference(fi, *child)?;
                        let (cf, co) = self.bundle.locate(k)?;
                        let t = read_transform(
                            &self.bundle.collection.serialized_files()[cf].file,
                            co,
                            scene_limits(),
                        )
                        .map_err(text_error)?;
                        Ok::<_, String>((cf, t.component.game_object))
                    })();
                    match result {
                        Ok((cf, p)) => {
                            self.add_reference(&mut node, cf, format!("child_game_object/{i}"), p)
                        }
                        Err(e) => {
                            node.status = Status::Unresolved;
                            node.diagnostics.push(format!("child/{i}: {e}"));
                        }
                    }
                }
            }
            33 | 64 => {
                node.kind = if object.class_id == 33 {
                    "mesh_filter"
                } else {
                    "mesh_collider"
                }
                .into();
                if let Some(ptr) = field(&tree, "m_Mesh").and_then(pointer) {
                    self.add_reference(&mut node, fi, "mesh".into(), ptr);
                } else {
                    node.status = Status::Unresolved;
                    node.diagnostics.push("Missing m_Mesh pointer".into());
                }
            }
            23 | 137 => {
                node.kind = "renderer".into();
                copy_fields(
                    &tree,
                    &[
                        "m_Enabled",
                        "m_CastShadows",
                        "m_ReceiveShadows",
                        "m_MotionVectors",
                        "m_LightProbeUsage",
                        "m_ReflectionProbeUsage",
                    ],
                    &mut node.facts,
                );
                if let Some(TypeValue::Array(materials)) = field(&tree, "m_Materials") {
                    for (i, p) in materials.iter().enumerate() {
                        if let Some(ptr) = pointer(p) {
                            self.add_reference(&mut node, fi, format!("material/{i}"), ptr);
                        } else {
                            node.status = Status::Unresolved;
                            node.diagnostics
                                .push(format!("Invalid material pointer {i}"));
                        }
                    }
                } else {
                    node.status = Status::Unresolved;
                    node.diagnostics.push("Missing material slots".into());
                }
                if object.class_id == 137 {
                    if node.status != Status::Unresolved {
                        node.status = Status::Pending;
                    }
                    node.diagnostics
                        .push("Skinned renderer animation/bones pending".into());
                }
            }
            28 => {
                node.kind = "texture".into();
                copy_fields(
                    &tree,
                    &[
                        "m_Width",
                        "m_Height",
                        "m_TextureFormat",
                        "m_MipCount",
                        "m_ColorSpace",
                        "m_IsReadable",
                        "m_TextureDimension",
                    ],
                    &mut node.facts,
                );
                if let Some(settings) = field(&tree, "m_TextureSettings") {
                    copy_fields(
                        settings,
                        &[
                            "m_FilterMode",
                            "m_Aniso",
                            "m_MipBias",
                            "m_WrapU",
                            "m_WrapV",
                            "m_WrapW",
                        ],
                        &mut node.facts,
                    );
                }
                node.diagnostics.push(
                    "Texture payload not decoded; channel interpretation depends on shader".into(),
                );
            }
            43 => {
                node.kind = "mesh".into();
                if let Some(data) = field(&tree, "m_VertexData") {
                    copy_fields(data, &["m_VertexCount"], &mut node.facts);
                    if let Some(TypeValue::Array(channels)) = field(data, "m_Channels") {
                        let summaries: Vec<_> = channels
                            .iter()
                            .map(|c| {
                                let mut f = BTreeMap::new();
                                copy_fields(
                                    c,
                                    &["stream", "offset", "format", "dimension"],
                                    &mut f,
                                );
                                f
                            })
                            .collect();
                        for (name, index) in [
                            ("position", 0),
                            ("normal", 1),
                            ("tangent", 2),
                            ("color", 3),
                            ("uv0", 4),
                        ] {
                            let dimension = channels
                                .get(index)
                                .and_then(|v| field(v, "dimension"))
                                .and_then(integer_value);
                            node.facts
                                .insert(format!("channel/{name}/dimension"), json!(dimension));
                        }
                        node.facts
                            .insert("vertex_channels".into(), json!(summaries));
                    }
                }
                node.status = Status::Pending;
                node.diagnostics.push("Channel descriptors retained; compressed/streamed channel payloads and geometry not decoded in audit".into());
            }
            48 => {
                node.kind = "shader".into();
                node.status = Status::Pending;
                if let Some(parsed) = field(&tree, "m_ParsedForm") {
                    if let Some(name) = string_field(parsed, "m_Name") {
                        node.facts.insert("name".into(), json!(name));
                    }
                    shader_states(parsed, &mut node.facts)?;
                    shader_properties(parsed, &mut node.facts)?;
                }
                node.diagnostics.push("Serialized pass states retained where available; ShaderLab defaults, compiled programs, variants and runtime equivalence pending; no raw shader code exported".into());
            }
            205 => {
                node.kind = "lod_group".into();
                node.status = Status::Pending;
                node.diagnostics.push(
                    "All authored prefab children audited; runtime LOD visibility not interpreted"
                        .into(),
                );
            }
            _ => {}
        }
        Ok(node)
    }
}

impl Reader for Catalog<'_> {
    fn source(&self, id: &str) -> Source {
        if let Some(node) = self.definitions.get(id) {
            return node.source.clone();
        }
        let mut source = self.origin.clone();
        if let Some(&(fi, _)) = self.keys.get(id) {
            source.path = format!(
                "{}#{}",
                source.path,
                self.bundle.collection.serialized_files()[fi].path
            );
        }
        source
    }
    fn read_node(&self, id: &str) -> Result<Node, String> {
        if let Some(node) = self.definitions.get(id) {
            return Ok(node.clone());
        }
        self.object(
            id,
            *self.keys.get(id).ok_or("Unresolved serialized identity")?,
        )
    }
}

fn object_id(source: &Source, path: &str, id: i64) -> String {
    // Hash the file identity so embedded separators cannot alias different paths.
    format!(
        "original:{}:{}:{id}",
        source.sha256,
        format!("{:x}", Sha256::digest(path.as_bytes()))
    )
}

fn scalar(value: &TypeValue) -> Option<Value> {
    match value {
        TypeValue::Signed(v) => Some(json!(v)),
        TypeValue::Unsigned(v) => Some(json!(v)),
        TypeValue::Float32(v) if v.is_finite() => Some(json!(v)),
        TypeValue::Float(v) if v.is_finite() => Some(json!(v)),
        TypeValue::Boolean(v) => Some(json!(v)),
        TypeValue::String(v) if v.len() <= 4096 => Some(json!(v)),
        _ => None,
    }
}
fn copy_fields(tree: &TypeValue, names: &[&str], out: &mut BTreeMap<String, Value>) {
    for name in names {
        if let Some(value) = field(tree, name).and_then(scalar) {
            out.insert((*name).into(), value);
        }
    }
}

fn collect_shader_states(
    tree: &TypeValue,
    path: &str,
    depth: usize,
    out: &mut BTreeMap<String, Value>,
) -> Result<(), String> {
    if depth > 20 || out.len() >= 1024 {
        return Err(
            "Shader state metadata exceeds depth20/facts1024 budget; refusing silent truncation"
                .into(),
        );
    }
    match tree {
        TypeValue::Object(fields) => {
            for f in fields {
                let next = format!("{path}/{}", f.name);
                if matches!(
                    f.name.as_str(),
                    "culling"
                        | "zClip"
                        | "zTest"
                        | "zWrite"
                        | "offsetFactor"
                        | "offsetUnits"
                        | "alphaToMask"
                        | "conservative"
                        | "m_CullMode"
                        | "m_ZTest"
                        | "m_ZWrite"
                        | "srcBlend"
                        | "destBlend"
                        | "srcBlendAlpha"
                        | "destBlendAlpha"
                        | "blendOp"
                        | "blendOpAlpha"
                        | "colMask"
                ) {
                    let value = scalar(&f.value).or_else(|| {
                        field(&f.value, "val").and_then(scalar).map(
                            |val| json!({"name":field(&f.value,"name").and_then(scalar),"val":val}),
                        )
                    });
                    if let Some(value) = value {
                        out.insert(format!("pass_state{next}"), value);
                    }
                }
                if !matches!(
                    f.name.as_str(),
                    "m_SubProgramBlob" | "compressedBlob" | "m_ProgramMask" | "m_Properties"
                ) {
                    collect_shader_states(&f.value, &next, depth + 1, out)?;
                }
            }
        }
        TypeValue::Array(values) => {
            if values.len() > 256 {
                return Err(
                    "Shader state array exceeds 256 entries; refusing silent truncation".into(),
                );
            }
            for (i, v) in values.iter().enumerate() {
                collect_shader_states(v, &format!("{path}/{i}"), depth + 1, out)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn shader_states(parsed: &TypeValue, facts: &mut BTreeMap<String, Value>) -> Result<(), String> {
    let Some(TypeValue::Array(subs)) = field(parsed, "m_SubShaders") else {
        return Err("Shader subshader metadata is unavailable".into());
    };
    if subs.len() > 64 {
        return Err("Shader exceeds 64 subshader budget".into());
    }
    for (s, sub) in subs.iter().enumerate() {
        let Some(TypeValue::Array(passes)) = field(sub, "m_Passes") else {
            return Err("Shader pass metadata is unavailable".into());
        };
        if passes.len() > 64 {
            return Err("Shader exceeds 64 passes per subshader budget".into());
        }
        for (p, pass) in passes.iter().enumerate() {
            if let Some(state) = field(pass, "m_State") {
                collect_shader_states(state, &format!("/subshader/{s}/pass/{p}"), 0, facts)?;
            }
        }
    }
    Ok(())
}

fn shader_properties(
    parsed: &TypeValue,
    facts: &mut BTreeMap<String, Value>,
) -> Result<(), String> {
    let Some(TypeValue::Array(props)) =
        field(parsed, "m_PropInfo").and_then(|v| field(v, "m_Props"))
    else {
        return Ok(());
    };
    if props.len() > 256 {
        return Err("Shader exceeds 256 property metadata budget".into());
    }
    let mut entries = Vec::new();
    for prop in props {
        let mut entry = BTreeMap::new();
        copy_fields(
            prop,
            &["m_Name", "m_Description", "m_Type", "m_Flags"],
            &mut entry,
        );
        for i in 0..4 {
            let key = format!("m_DefValue[{i}]");
            if let Some(value) = field(prop, &key).and_then(scalar) {
                entry.insert(key, value);
            }
        }
        if let Some(texture) = field(prop, "m_DefTexture") {
            let mut defaults = BTreeMap::new();
            copy_fields(texture, &["m_DefaultName", "m_TexDim"], &mut defaults);
            entry.insert("m_DefTexture".into(), json!(defaults));
        }
        entries.push(entry);
    }
    facts.insert("declared_shader_properties".into(), json!(entries));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use unity_rs_core::type_tree::TypeField;
    fn object(fields: Vec<(&str, TypeValue)>) -> TypeValue {
        TypeValue::Object(
            fields
                .into_iter()
                .map(|(name, value)| TypeField {
                    name: name.into(),
                    value,
                })
                .collect(),
        )
    }
    #[test]
    fn shader_state_retains_material_binding_and_excludes_program_payload() {
        let tree = object(vec![
            (
                "zWrite",
                object(vec![
                    ("name", TypeValue::String("_ZWrite".into())),
                    ("val", TypeValue::Float32(0.)),
                ]),
            ),
            (
                "compressedBlob",
                TypeValue::String("RAW_PROGRAM_MUST_NOT_LEAK".into()),
            ),
        ]);
        let mut facts = BTreeMap::new();
        collect_shader_states(&tree, "", 0, &mut facts).unwrap();
        assert_eq!(
            facts["pass_state/zWrite"],
            json!({"name":"_ZWrite","val":0.0})
        );
        let report = serde_json::to_string(&facts).unwrap();
        assert!(!report.contains("RAW_PROGRAM"));
        assert_eq!(facts.len(), 1);
        assert!(scalar(&TypeValue::Float32(f32::NAN)).is_none());
        let oversized = TypeValue::Array(vec![tree; 257]);
        assert!(collect_shader_states(&oversized, "", 0, &mut BTreeMap::new()).is_err());
    }
    #[test]
    fn stable_identity_uses_full_i64_and_file_identity() {
        let source = Source {
            kind: "original".into(),
            version: "fixture".into(),
            path: "core".into(),
            sha256: "abc".into(),
        };
        let a = object_id(&source, "file/a", 9_007_199_254_740_993);
        assert!(a.ends_with(":9007199254740993"));
        assert_ne!(a, object_id(&source, "file/a", 9_007_199_254_740_992));
        assert_ne!(a, object_id(&source, "file/b", 9_007_199_254_740_993));
    }
}
