//! Opt-in metadata-only bridge; no animation clip numeric parser is invoked.
use super::*;
use crate::bundle::{
    BundleReader,
    character::{Reader, open_resources, snapshot},
};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};
use unity_rs_core::serialized::SerializedFile;

fn metadata(file: &SerializedFile, index: usize) -> serde_json::Value {
    let object = &file.objects[index];
    let kind = &file.types[object.serialized_type_index.unwrap()];
    let tree = file.object_type_tree(index).ok().map(|tree| {
        assert!(tree.nodes.len() <= 4096 && tree.string_buffer.len() <= 64 * 1024);
        tree.nodes.iter().map(|node| {
            assert!(node.type_name.len() <= 128 && node.field_name.len() <= 128);
            serde_json::json!({"level":node.level,"type":node.type_name,"name":node.field_name,
                "bytes":node.byte_size,"flags":node.meta_flags,"version":node.version,
                "index":node.index,"type_flags":node.type_flags,
                "reference_type_hash":format!("{:016x}",node.reference_type_hash),
                "type_string_offset":node.type_string_offset,"name_string_offset":node.name_string_offset})
        }).collect::<Vec<_>>()
    });
    serde_json::json!({"path_id":object.path_id.to_string(),"object_bytes":object.byte_size,
        "object_byte_start":object.byte_start,"class":object.class_id,"type_class":kind.class_id,
        "unity":file.unity_version.full_version,"format":file.header.version.0,
        "endian":file.header.endianness,"platform":file.target_platform,
        "type_tree_enabled":file.type_tree_enabled,"is_stripped_type":kind.is_stripped_type,
        "script_type_index":kind.script_type_index,"script_id":kind.script_id,
        "old_type_hash":kind.old_type_hash.map(|bytes|bytes.iter().map(|b|format!("{b:02x}")).collect::<String>()),
        "tree":tree})
}

#[test]
#[ignore = "Explicit original class74 layout bridge, metadata only, own agent runtime"]
fn original_animation_layout_bridge() {
    assert!(matches!(
        std::env::var("UNTURNED_AGENT_ID").as_deref(),
        Ok("1" | "2")
    ));
    let root = crate::source_io::plain_directory(Path::new(
        &std::env::var_os("UNTURNED_ORIGINAL_ROOT").unwrap(),
    ))
    .unwrap();
    let scratch =
        crate::source_io::plain_directory(Path::new(&std::env::var_os("TEMP").unwrap())).unwrap();
    assert!(!crate::source_io::within(&scratch, &root));
    let outputs = PathBuf::from(std::env::var_os("UNTURNED_AGENT_OUTPUTS").unwrap());
    let prefix =
        std::env::var("UNTURNED_CURVE_LAYOUT_PREFIX").expect("Explicit NEW metadata probe prefix");
    assert!(
        !prefix.is_empty()
            && prefix.len() <= 128
            && prefix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    );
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
    let mut clips = Vec::new();
    for path in [1953, 1954] {
        let key = (0, path);
        let identity = reader.identity(key).unwrap();
        assert_eq!(identity.class_id, 74);
        let (file, index) = source.bundle.locate(key).unwrap();
        clips.push(serde_json::json!({"identity":identity,"metadata":metadata(&source.bundle.collection.serialized_files()[file].file,index)}));
    }
    let core_source =
        crate::source_io::fingerprint(&root, "Bundles/core.masterbundle", 117_317_144).unwrap();
    assert_eq!(core_source.bytes, 117_317_144);
    assert_eq!(
        core_source.sha256,
        "a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf"
    );
    let copied = snapshot(&root, &scratch, &core_source).unwrap();
    let core = BundleReader::open(copied.path(), &scratch).unwrap();
    let mut seen = BTreeSet::new();
    let mut references = Vec::new();
    for loaded in core.collection.serialized_files() {
        for (index, object) in loaded.file.objects.iter().enumerate() {
            if object.class_id == 74
                && seen.insert((loaded.path.clone(), object.serialized_type_index))
            {
                let tree = loaded.file.object_type_tree(index).unwrap();
                references.push(
                    serde_json::json!({"file":loaded.path,"metadata":metadata(&loaded.file,index),
                    "logical_fingerprint":fingerprint_tree(tree).unwrap()}),
                );
            }
        }
    }
    let after =
        crate::source_io::fingerprint(&root, "Bundles/core.masterbundle", 117_317_144).unwrap();
    assert_eq!(after.bytes, core_source.bytes);
    assert_eq!(after.sha256, core_source.sha256);
    for expected in &sources {
        let after =
            crate::source_io::fingerprint(&root, &expected.path, 128 * 1024 * 1024).unwrap();
        assert_eq!(after.bytes, expected.bytes);
        assert_eq!(after.sha256, expected.sha256);
    }
    let report = serde_json::json!({"task":"CONTENT-011","sources":sources,"core_source":core_source,
        "sources_unchanged":true,"numeric_parser_calls":0,"clips":clips,"references":references});
    let output = outputs.join(format!("{prefix}.json"));
    crate::source_io::save_json_new(&report, &root, &output, 2 * 1024 * 1024).unwrap();
    eprintln!(
        "C011 metadata-only class74 layout bridge: {} reference types; {}",
        seen.len(),
        output.display()
    );
}
