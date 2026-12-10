use native_assets::{
    source::{self, SourceKind},
    workshop::{self, Options},
};
use std::{collections::BTreeMap, fs, path::Path, process::Command};

const GUID: &str = "0123456789abcdef0123456789abcdef";
fn options(workers: u16) -> Options {
    Options {
        source_kind: SourceKind::Workshop,
        source_version: Some("synthetic-v1".into()),
        workers,
        ..Default::default()
    }
}
fn write(root: &Path, path: &str, bytes: impl AsRef<[u8]>) {
    let target = root.join(path);
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(target, bytes).unwrap();
}
fn definition(root: &Path, id: &str, guid: &str) {
    write(root, &format!("{id}/Object.meta"), b"");
    write(
        root,
        &format!("{id}/Bundles/Level.asset"),
        format!(
            "Metadata\n{{\nGUID {guid}\nType SDG.Unturned.LevelAsset, Assembly-CSharp\n}}\nAsset\n{{\nID 9\n}}\n"
        ),
    );
}
fn map(root: &Path, id: &str, config: &str) {
    write(root, &format!("{id}/Map.meta"), b"");
    write(root, &format!("{id}/Map/Level.dat"), [0, 255, 1]);
    write(root, &format!("{id}/Map/Config.json"), config);
}
fn snapshot(root: &Path) -> BTreeMap<String, String> {
    let mut pending = vec![root.to_path_buf()];
    let mut files = BTreeMap::new();
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                files.insert(
                    path.strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                    source::sha256(&fs::read(path).unwrap()),
                );
            }
        }
    }
    files
}

#[test]
fn real_cli_and_library_reports_are_identical_across_workers_and_preserve_sources() {
    let root = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    definition(root.path(), "222", GUID);
    for id in ["111", "333"] {
        map(
            root.path(),
            id,
            &format!(
                r#"{{"Version":"1.0","RequiredWorkshopFileIds":[222],"Asset":{{"GUID":"{GUID}"}}}}"#
            ),
        );
    }
    write(
        root.path(),
        "222/Bundles/MasterBundle.dat",
        "Asset_Bundle_Name data.masterbundle\nAsset_Prefix assets/test\nMaster_Bundle_Version 6\n",
    );
    write(
        root.path(),
        "222/Bundles/data.masterbundle",
        b"UnityFS\0SYNTHETIC_RAW_CONTAINER_MUST_NOT_LEAK",
    );
    write(
        root.path(),
        "222/not-a-map.json",
        r#"{"RequiredWorkshopFileIds":[999],"Asset":{"GUID":"1123456789abcdef0123456789abcdef"}}"#,
    );
    write(
        root.path(),
        "222/unknown.dll",
        b"MZ_SYNTHETIC_EXECUTABLE_MUST_NOT_RUN_OR_LEAK",
    );
    let before = snapshot(root.path());
    let mut expected = None;
    for workers in [1, 2, 4] {
        let output = out.path().join(format!("report-{workers}.json"));
        let report = workshop::inventory_to(root.path(), &output, options(workers)).unwrap();
        assert_eq!(report.root_status, "present");
        assert_eq!(report.manifest.roots.len(), 3);
        assert!(!report.has_errors(), "{:?}", report.manifest.diagnostics);
        assert_eq!(report.sources_verified_unchanged, Some(true));
        assert!(report.steam_child_dependencies.contains("unknown"));
        let bytes = fs::read(output).unwrap();
        if let Some(expected) = &expected {
            assert_eq!(&bytes, expected);
        } else {
            expected = Some(bytes.clone());
        }
        let text = String::from_utf8(bytes).unwrap();
        assert!(!text.contains("SYNTHETIC_RAW"));
        assert!(!text.contains("SYNTHETIC_EXECUTABLE"));
        assert!(!text.contains("missing:item:999"));
    }
    assert_eq!(snapshot(root.path()), before);
    let cli_output = out.path().join("cli.json");
    let cli = Command::new(env!("CARGO_BIN_EXE_native-assets"))
        .arg("workshop")
        .arg(root.path())
        .args([
            "--source-kind",
            "workshop",
            "--source-version",
            "synthetic-v1",
            "--workers",
            "4",
            "--strict",
            "--output",
        ])
        .arg(&cli_output)
        .output()
        .unwrap();
    assert!(
        cli.status.success(),
        "{}",
        String::from_utf8_lossy(&cli.stderr)
    );
    assert_eq!(fs::read(cli_output).unwrap(), expected.unwrap());
}

#[test]
fn missing_item_guid_and_cycles_stay_visible() {
    let root = tempfile::tempdir().unwrap();
    map(
        root.path(),
        "111",
        &format!(r#"{{"RequiredWorkshopFileIds":[111,999],"Asset":{{"GUID":"{GUID}"}}}}"#),
    );
    let report = workshop::inventory(root.path(), options(2)).unwrap();
    assert!(report.has_errors());
    assert!(
        report
            .manifest
            .nodes
            .iter()
            .any(|n| n.id == "missing:item:999")
    );
    assert!(
        report
            .manifest
            .nodes
            .iter()
            .any(|n| n.id == format!("missing:guid:{GUID}"))
    );
    assert!(
        report
            .manifest
            .diagnostics
            .iter()
            .any(|d| d.starts_with("cycle reference:"))
    );
}

#[test]
fn duplicate_item_ids_and_guids_do_not_choose_a_winner() {
    let root = tempfile::tempdir().unwrap();
    definition(root.path(), "222", GUID);
    definition(root.path(), "0222", GUID);
    map(
        root.path(),
        "111",
        &format!(r#"{{"RequiredWorkshopFileIds":[222],"Asset":{{"GUID":"{GUID}"}}}}"#),
    );
    let report = workshop::inventory(root.path(), options(4)).unwrap();
    assert_eq!(report.conflicts.len(), 2);
    assert!(report.has_errors());
    let owner = report
        .manifest
        .nodes
        .iter()
        .find(|n| n.id == "workshop:item:111:111")
        .unwrap();
    assert!(
        !owner
            .references
            .iter()
            .any(|r| r.slot.starts_with("required_item/"))
    );
}

#[test]
fn missing_and_empty_roots_and_unverified_identity_are_distinct() {
    let root = tempfile::tempdir().unwrap();
    let missing = root.path().join("not-installed/304930");
    let report = workshop::inventory(&missing, options(1)).unwrap();
    assert_eq!(report.root_status, "not_found");
    assert!(report.has_errors());
    assert_eq!(report.sources_verified_unchanged, None);
    assert!(!missing.exists());
    let empty = workshop::inventory(root.path(), options(2)).unwrap();
    assert_eq!(empty.root_status, "empty");
    assert!(!empty.has_errors());
    assert!(workshop::inventory(root.path(), Options::default()).is_err());
    definition(root.path(), "18446744073709551615", GUID);
    let report = workshop::inventory(root.path(), options(1)).unwrap();
    assert!(report.identity_evidence.contains("not_verified_with_steam"));
    assert!(
        serde_json::to_string(&report)
            .unwrap()
            .contains("18446744073709551615")
    );
}

#[test]
fn traversal_and_output_overwrites_are_refused_and_bundle_missing_is_visible() {
    let root = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    definition(root.path(), "111", GUID);
    write(
        root.path(),
        "111/Bundles/MasterBundle.dat",
        "Asset_Bundle_Name ../../outside.masterbundle\nAsset_Prefix assets/test\nMaster_Bundle_Version 6\n",
    );
    let original = snapshot(root.path());
    let report = workshop::inventory(root.path(), options(1)).unwrap();
    assert!(report.has_errors());
    assert!(
        workshop::inventory_to(root.path(), &root.path().join("new.json"), options(1)).is_err()
    );
    let output = out.path().join("keep.json");
    fs::write(&output, "keep").unwrap();
    assert!(workshop::inventory_to(root.path(), &output, options(2)).is_err());
    assert_eq!(fs::read(&output).unwrap(), b"keep");
    assert_eq!(snapshot(root.path()), original);
    write(
        root.path(),
        "111/Bundles/MasterBundle.dat",
        "Asset_Bundle_Name absent.masterbundle\nAsset_Prefix assets/test\nMaster_Bundle_Version 6\n",
    );
    let report = workshop::inventory(root.path(), options(2)).unwrap();
    assert!(
        report
            .manifest
            .nodes
            .iter()
            .any(|n| n.id.starts_with("missing:file:"))
    );
}

#[test]
fn file_entry_text_hash_graph_and_publication_budgets_are_enforced() {
    let root = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    definition(root.path(), "111", GUID);
    for mutate in 0..8 {
        let mut opts = options(1);
        match mutate {
            0 => opts.limits.max_packages = 0,
            1 => opts.limits.max_files = 0,
            2 => opts.limits.max_entries = 1,
            3 => opts.limits.max_file_bytes = 1,
            4 => opts.limits.max_total_bytes = 1,
            5 => opts.limits.max_metadata_bytes = 1,
            6 => opts.limits.max_graph_nodes = 0,
            _ => opts.limits.max_report_bytes = 16,
        };
        let output = out.path().join(format!("budget{mutate}.json"));
        assert!(
            workshop::inventory_to(root.path(), &output, opts).is_err(),
            "budget case {mutate}"
        );
        assert!(!output.exists());
    }
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 0);
}

#[test]
fn a_second_empty_map_directory_prevents_guessing_config_dependencies() {
    let root = tempfile::tempdir().unwrap();
    map(root.path(), "111", r#"{"RequiredWorkshopFileIds":[999]}"#);
    fs::create_dir(root.path().join("111/SecondEmptyMap")).unwrap();
    let report = workshop::inventory(root.path(), options(1)).unwrap();
    assert!(
        !report
            .manifest
            .nodes
            .iter()
            .any(|n| n.id == "missing:item:999")
    );
    assert!(report.manifest.nodes.iter().any(|n| {
        n.diagnostics
            .iter()
            .any(|d| d.contains("exactly one child"))
    }));
}

#[test]
fn empty_dependency_packages_and_invalid_guid_providers_are_not_validated() {
    let root = tempfile::tempdir().unwrap();
    map(
        root.path(),
        "111",
        &format!(r#"{{"RequiredWorkshopFileIds":[222],"Asset":{{"GUID":"{GUID}"}}}}"#),
    );
    write(root.path(), "222/Object.meta", b"");
    let report = workshop::inventory(root.path(), options(1)).unwrap();
    let owner = report
        .manifest
        .nodes
        .iter()
        .find(|n| n.id == "workshop:item:111:111")
        .unwrap();
    assert_eq!(
        owner.status,
        native_assets::dependency_graph::Status::Unresolved
    );
    assert!(
        owner
            .diagnostics
            .iter()
            .any(|d| d.contains("no valid asset definitions"))
    );
    definition(root.path(), "222", GUID);
    write(
        root.path(),
        "222/Bundles/Level.asset",
        format!(
            "Metadata\n{{\nGUID {GUID}\nGUID {GUID}\nType SDG.Unturned.LevelAsset, Assembly-CSharp\n}}\nAsset\n{{\n}}\n"
        ),
    );
    let report = workshop::inventory(root.path(), options(2)).unwrap();
    let config = report
        .manifest
        .nodes
        .iter()
        .find(|n| n.id.ends_with("111/Map/Config.json"))
        .unwrap();
    assert_eq!(
        config.status,
        native_assets::dependency_graph::Status::Unresolved
    );
}

#[cfg(unix)]
#[test]
fn case_variant_container_files_remain_ambiguous_without_repeating_candidates() {
    let root = tempfile::tempdir().unwrap();
    definition(root.path(), "111", GUID);
    write(
        root.path(),
        "111/Bundles/MasterBundle.dat",
        "Asset_Bundle_Name A.masterbundle\nAsset_Prefix assets/test\nMaster_Bundle_Version 6\n",
    );
    write(root.path(), "111/Bundles/A.masterbundle", b"SYNTHETIC_A");
    write(root.path(), "111/Bundles/a.masterbundle", b"SYNTHETIC_B");
    let report = workshop::inventory(root.path(), options(2)).unwrap();
    assert!(report.has_errors());
    let config = report
        .manifest
        .nodes
        .iter()
        .find(|n| n.id.ends_with("MasterBundle.dat"))
        .unwrap();
    assert!(
        config
            .diagnostics
            .iter()
            .any(|d| d.contains("2 candidates; see source paths"))
    );
    assert!(
        !config
            .references
            .iter()
            .any(|r| r.slot.starts_with("file/"))
    );
    assert!(
        config
            .diagnostics
            .iter()
            .all(|d| !d.contains("workshop:file:"))
    );
}

#[cfg(unix)]
#[test]
fn links_in_roots_parents_or_discovered_entries_are_refused() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    definition(root.path(), "111", GUID);
    symlink(outside.path(), root.path().join("111/link")).unwrap();
    assert!(workshop::inventory(root.path(), options(1)).is_err());
    let wrapper = tempfile::tempdir().unwrap();
    symlink(root.path(), wrapper.path().join("link")).unwrap();
    assert!(workshop::inventory(&wrapper.path().join("link"), options(1)).is_err());
    assert!(workshop::inventory(&wrapper.path().join("link/missing"), options(1)).is_err());
}
