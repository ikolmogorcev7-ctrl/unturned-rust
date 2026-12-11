//! Canonical geometry digest, without exporting original numeric assets.
use super::*;
use unity_rs_core::mesh::Mesh;
pub(super) fn geometry_sha256(mesh: &Mesh) -> String {
    let mut hash = Sha256::new();
    hash.update(b"unturned-character-geometry-v1\0");
    hash.update((mesh.vertices.len() as u64).to_le_bytes());
    for v in &mesh.vertices {
        for x in v {
            hash.update(x.to_bits().to_le_bytes());
        }
    }
    hash.update([u8::from(mesh.normals.is_some())]);
    if let Some(values) = &mesh.normals {
        hash.update((values.len() as u64).to_le_bytes());
        for v in values {
            for x in v {
                hash.update(x.to_bits().to_le_bytes());
            }
        }
    }
    hash.update([u8::from(mesh.uv0.is_some())]);
    if let Some(values) = &mesh.uv0 {
        hash.update((values.len() as u64).to_le_bytes());
        for v in values {
            for x in v {
                hash.update(x.to_bits().to_le_bytes());
            }
        }
    }
    hash.update((mesh.sub_meshes.len() as u64).to_le_bytes());
    for s in &mesh.sub_meshes {
        for v in [s.first_byte, s.index_count, s.first_vertex, s.vertex_count] {
            hash.update(v.to_le_bytes());
        }
        hash.update((s.indices.len() as u64).to_le_bytes());
        for i in &s.indices {
            hash.update(i.to_le_bytes());
        }
    }
    format!("{:x}", hash.finalize())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Explicit original core bundle: read-only layout evidence, no mesh decode"]
    fn original_mesh_layout_reference() {
        let root = crate::source_io::plain_directory(Path::new(
            &std::env::var_os("UNTURNED_ORIGINAL_ROOT").unwrap(),
        ))
        .unwrap();
        let scratch =
            crate::source_io::plain_directory(Path::new(&std::env::var_os("TEMP").unwrap()))
                .unwrap();
        let before =
            crate::source_io::fingerprint(&root, "Bundles/core.masterbundle", 128 * 1024 * 1024)
                .unwrap();
        let bundle = BundleReader::open(&root.join("Bundles/core.masterbundle"), &scratch).unwrap();
        let mut seen = BTreeSet::new();
        let mut result = Vec::new();
        for loaded in bundle.collection.serialized_files() {
            for (o, object) in loaded.file.objects.iter().enumerate() {
                if object.class_id != 43 {
                    continue;
                }
                let index = object.serialized_type_index.unwrap();
                if !seen.insert((loaded.path.clone(), index)) {
                    continue;
                }
                let t = &loaded.file.types[index];
                let fp = crate::bundle::mesh_preflight::fingerprint(&loaded.file, o).unwrap();
                result.push(serde_json::json!({"file":loaded.path,"old_type_hash":t.old_type_hash.map(|bytes|bytes.iter().map(|b|format!("{b:02x}")).collect::<String>()),"fingerprint":fp,"tree_nodes":loaded.file.object_type_tree(o).unwrap().nodes.len(),"unity":loaded.file.unity_version.full_version,"format":loaded.file.header.version.0,"platform":loaded.file.target_platform,"endian":loaded.file.header.endianness,"is_stripped_type":t.is_stripped_type,"script_type_index":t.script_type_index,"script_id":t.script_id}));
            }
        }
        let after =
            crate::source_io::fingerprint(&root, "Bundles/core.masterbundle", 128 * 1024 * 1024)
                .unwrap();
        assert_eq!(before.sha256, after.sha256);
        let receipt = serde_json::json!({"source":before,"source_unchanged":true,"layouts":result});
        let output = Path::new(&std::env::var_os("UNTURNED_AGENT_OUTPUTS").unwrap())
            .join("content-009-layout-reference.json");
        crate::source_io::save_json_new(&receipt, &root, &output, 256 * 1024).unwrap();
        eprintln!("{receipt}");
    }
}
