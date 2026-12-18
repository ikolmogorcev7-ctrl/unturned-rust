#![cfg(feature = "import-bundles")]
//! Explicit, ignored local-source check. Never bundles original payloads in Git/CI.
use native_assets::{bundle::BundleReader, import_map, registry, source};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
    sync::Arc,
};

#[test]
#[ignore = "requires explicitly selected original Tutorial installation and Agent2 runtime"]
fn original_tutorial_retains_authored_channel_presence_and_dimensions() {
    let root = PathBuf::from(
        std::env::var("UNTURNED_ORIGINAL_ROOT").expect("Set explicit original installation root"),
    );
    let scratch = PathBuf::from(std::env::var("TEMP").unwrap());
    let output_root =
        PathBuf::from(std::env::var("UNTURNED_AGENT_OUTPUTS").expect("Use tools/dev.ps1 -Agent2"));
    let input = import_map::load_tutorial(&root.join("Maps/Tutorial")).unwrap();
    let [columns, rows] = input.terrain.dimensions;
    let min = input.terrain.origin;
    let max = [
        min[0] + (columns - 1) as f32 * 4.,
        min[1] + (rows - 1) as f32 * 4.,
    ];
    let mut guids: Vec<_> = input
        .placements
        .objects
        .iter()
        .filter(|p| {
            (min[0]..=max[0]).contains(&p.point[0]) && (min[1]..=max[1]).contains(&p.point[2])
        })
        .map(|p| p.guid.clone().unwrap())
        .collect();
    guids.sort();
    guids.dedup();
    let definitions = registry::resolve_tutorial_definitions(&root, &guids).unwrap();
    let core = root.join("Bundles/core.masterbundle");
    let before = source::fingerprint(&core).unwrap().1;
    assert_eq!(
        before, "a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf",
        "Expected channel availability belongs to the pinned original snapshot"
    );
    let mut reader = BundleReader::open(&core, &scratch).unwrap();
    let mut rows = Vec::new();
    let expected = BTreeMap::from([
        ("Camera_0", 1),
        ("Ladder_Wood_0", 1),
        ("Poster_0", 1),
        ("Table_Wood_0", 1),
        ("Tank_Fuel_0", 1),
        ("Tutorial_0", 2),
    ]);
    assert_eq!(definitions.assets.len(), expected.len());
    for definition in definitions.assets {
        let prefab = reader
            .import_level_object_prefab(
                definition.prefab_path.as_deref().unwrap(),
                definition.rubble_destroy,
            )
            .unwrap();
        assert_eq!(prefab.primitives.len(), expected[definition.name.as_str()]);
        let mut unique = BTreeSet::new();
        let mut counts = BTreeMap::<String, usize>::new();
        for primitive in &prefab.primitives {
            let n = primitive.positions.len();
            assert!(n > 0);
            assert_eq!(primitive.authored.tangents.as_ref().unwrap().dimension, 4);
            let uv0 = primitive.authored.uv0.as_ref().unwrap();
            assert_eq!(uv0.dimension, 2);
            assert!(primitive.authored.uv1.is_none());
            assert!(primitive.authored.colors.is_none());
            assert!(primitive.colors.iter().all(|color| *color == [1.; 4]));
            assert_eq!(primitive.uv.len(), n);
            for (legacy, source) in primitive.uv.iter().zip(uv0.values.as_chunks::<2>().0) {
                assert_eq!(legacy, source);
            }
            assert_eq!(
                primitive.authored.prefab_tangents.is_some(),
                primitive.authored.tangents.is_some() && primitive.normals.is_some()
            );
            for (name, attribute) in [
                ("tangent", primitive.authored.tangents.as_ref()),
                ("uv0", primitive.authored.uv0.as_ref()),
                ("uv1", primitive.authored.uv1.as_ref()),
                ("color", primitive.authored.colors.as_ref()),
            ] {
                if let Some(attribute) = attribute {
                    assert_eq!(attribute.values.len(), n * attribute.dimension);
                    *counts
                        .entry(format!("{name}_dimension{}", attribute.dimension))
                        .or_default() += 1;
                } else {
                    *counts.entry(format!("{name}_absent")).or_default() += 1;
                }
            }
            if let Some(tangents) = &primitive.authored.prefab_tangents {
                assert_eq!(tangents.len(), n);
                let normals = primitive.normals.as_ref().unwrap();
                let raw = primitive.authored.tangents.as_ref().unwrap();
                for (i, (tangent, normal)) in tangents.iter().zip(normals).enumerate() {
                    let dot = (0..3).map(|a| tangent[a] * normal[a]).sum::<f32>();
                    let norm = tangent[..3].iter().map(|v| v * v).sum::<f32>();
                    assert!(dot.abs() < 2e-5);
                    assert!((norm - 1.).abs() < 2e-5);
                    assert_eq!(tangent[3].abs(), raw.values[i * 4 + 3].abs());
                }
                *counts.entry("prefab_tangent_present".into()).or_default() += 1;
            }
            unique.insert(Arc::as_ptr(&primitive.authored) as usize);
        }
        assert_eq!(
            unique.len(),
            1,
            "Material submeshes must share authored arrays"
        );
        rows.push(json!({"asset":definition.name,"guid":definition.guid,"primitives":prefab.primitives.len(),"unique_shared_channel_sets":unique.len(),"channels":counts}));
    }
    let after = source::fingerprint(&core).unwrap().1;
    assert_eq!(before, after);
    let report = json!({"schema":1,"scope":"local_original_intermediate_channels_metadata_only","source_core_sha256":before,"source_unchanged":true,"assets":rows});
    let name = std::env::var("UNTURNED_CHANNEL_REPORT_NAME")
        .unwrap_or_else(|_| "content-003-original-channels.json".into());
    assert!(!name.is_empty() && !name.contains(['/', '\\', ':']) && !name.ends_with(['.', ' ']));
    let path = output_root.join(name);
    let output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap();
    serde_json::to_writer_pretty(output, &report).unwrap();
    eprintln!("Original channel metadata saved to {}", path.display());
}
