//! Explicit layout evidence only; no guessed suffix parser or model decoder.
use super::*;
fn type_metadata(file: &SerializedFile, o: usize) -> serde_json::Value {
    let object = &file.objects[o];
    let t = &file.types[object.serialized_type_index.unwrap()];
    let tree=file.object_type_tree(o).ok().map(|tree|tree.nodes.iter().map(|n|serde_json::json!({"level":n.level,"type":n.type_name,"name":n.field_name,"bytes":n.byte_size,"flags":n.meta_flags,"version":n.version,"index":n.index,"type_flags":n.type_flags})).collect::<Vec<_>>());
    serde_json::json!({"path_id":object.path_id.to_string(),"object_bytes":object.byte_size,"object_byte_start":object.byte_start,"class":object.class_id,"type_class":t.class_id,"unity":file.unity_version.full_version,"format":file.header.version.0,"endian":file.header.endianness,"platform":file.target_platform,"type_tree_enabled":file.type_tree_enabled,"old_type_hash":t.old_type_hash.map(|bytes|bytes.iter().map(|b|format!("{b:02x}")).collect::<String>()),"is_stripped_type":t.is_stripped_type,"script_type_index":t.script_type_index,"script_id":t.script_id,"tree":tree})
}
#[test]
#[ignore = "Explicit original class137 source-layout probe; own Agent2 runtime"]
fn original_renderer_layout_bridge() {
    let root = crate::source_io::plain_directory(Path::new(
        &std::env::var_os("UNTURNED_ORIGINAL_ROOT").unwrap(),
    ))
    .unwrap();
    let scratch =
        crate::source_io::plain_directory(Path::new(&std::env::var_os("TEMP").unwrap())).unwrap();
    let mut sources = Vec::new();
    for name in [
        "resources.assets",
        "globalgamemanagers.assets",
        "globalgamemanagers",
    ] {
        sources.push(
            crate::source_io::fingerprint(
                &root,
                &format!("Unturned_Data/{name}"),
                128 * 1024 * 1024,
            )
            .unwrap(),
        );
    }
    let source = open_resources(&root, &scratch, &sources).unwrap();
    let mut reader = Reader::new(&source.bundle);
    let mut renderers = Vec::new();
    for path in [3516, 3506] {
        let k = (0, path);
        let identity = reader.identity(k).unwrap();
        assert_eq!(identity.class_id, 137);
        let (f, o) = source.bundle.locate(k).unwrap();
        let file = &source.bundle.collection.serialized_files()[f].file;
        let prefix = unity_rs_core::renderer::read_skinned_mesh_renderer(
            file,
            o,
            RendererReadLimits {
                maximum_object_bytes: 64 * 1024,
                maximum_materials: 32,
                maximum_bones: 256,
                maximum_blend_shape_weights: 256,
                maximum_reference_bytes: 16 * 1024,
            },
        )
        .unwrap();
        renderers.push(serde_json::json!({"identity":identity,"metadata":type_metadata(file,o),"prefix_consumed":identity.object_bytes-prefix.trailing_bytes,"trailing":prefix.trailing_bytes,"bones":prefix.bones.len(),"blend_weights":prefix.blend_shape_weights.len()}));
    }
    let core_source =
        crate::source_io::fingerprint(&root, "Bundles/core.masterbundle", 128 * 1024 * 1024)
            .unwrap();
    let core = BundleReader::open(&root.join("Bundles/core.masterbundle"), &scratch).unwrap();
    let mut seen = BTreeSet::new();
    let mut references = Vec::new();
    for loaded in core.collection.serialized_files() {
        for (o, h) in loaded.file.objects.iter().enumerate() {
            if h.class_id == 137 && seen.insert((loaded.path.clone(), h.serialized_type_index)) {
                references.push(serde_json::json!({"file":loaded.path,"metadata":type_metadata(&loaded.file,o)}));
            }
        }
    }
    let after =
        crate::source_io::fingerprint(&root, "Bundles/core.masterbundle", 128 * 1024 * 1024)
            .unwrap();
    assert_eq!(core_source.sha256, after.sha256);
    for expected in &sources {
        let after =
            crate::source_io::fingerprint(&root, &expected.path, 128 * 1024 * 1024).unwrap();
        assert_eq!(expected.sha256, after.sha256);
    }
    let report = serde_json::json!({"task":"CONTENT-010","sources":sources,"core_source":core_source,"sources_unchanged":true,"renderers":renderers,"references":references});
    let output = Path::new(&std::env::var_os("UNTURNED_AGENT_OUTPUTS").unwrap())
        .join("content-010-layout-probe.json");
    crate::source_io::save_json_new(&report, &root, &output, 2 * 1024 * 1024).unwrap();
    eprintln!(
        "Renderer layout probe: {} reference types; metadata saved to {}",
        seen.len(),
        output.display()
    );
}
