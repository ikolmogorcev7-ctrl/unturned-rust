use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn tool() -> Command {
    Command::new(env!("CARGO_BIN_EXE_native-assets"))
}
fn json(output: &Output) -> serde_json::Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|e| {
        panic!(
            "{e}: stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}
fn inspect(path: &Path, workers: &str) -> Output {
    tool()
        .arg("inspect")
        .arg(path)
        .args(["--workers", workers])
        .output()
        .unwrap()
}

#[test]
fn recursive_inventory_is_identical_across_workers_and_preserves_input_bytes() {
    let temp = tempfile::tempdir().unwrap();
    fs::create_dir(temp.path().join("nested")).unwrap();
    let a = temp.path().join("z source & name.dat");
    let b = temp.path().join("nested").join("a.DAT");
    let original_a = "Type Item\nID 42\nGUID 0123456789abcdef0123456789abcdef\nName Sample item\n";
    let original_b = "type Object\nid 7\nFlag\n";
    fs::write(&a, original_a).unwrap();
    fs::write(&b, original_b).unwrap();
    fs::write(temp.path().join("unrelated.txt"), "not metadata").unwrap();
    let one = inspect(temp.path(), "1");
    let four = inspect(temp.path(), "4");
    assert!(
        one.status.success(),
        "{}",
        String::from_utf8_lossy(&one.stderr)
    );
    assert!(four.status.success());
    assert_eq!(one.stdout, four.stdout);
    let report = json(&one);
    assert_eq!(report["files"], 2);
    assert_eq!(report["parsed"], 2);
    assert_eq!(report["records"][0]["path"], "nested/a.DAT");
    assert_eq!(report["records"][0]["asset_type"], "Object");
    assert_eq!(report["records"][1]["id"], "42");
    assert_eq!(report["records"][1]["name"], "Sample item");
    assert_eq!(fs::read_to_string(a).unwrap(), original_a);
    assert_eq!(fs::read_to_string(b).unwrap(), original_b);
}

#[test]
fn binary_map_dat_is_skipped_and_utf8_bom_text_is_parsed() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("map.dat"), [0, 1, 255, 0, 8]).unwrap();
    fs::write(
        temp.path().join("object.dat"),
        "\u{feff}Type Object\nName Тест\n",
    )
    .unwrap();
    let output = inspect(temp.path(), "2");
    assert!(output.status.success());
    let report = json(&output);
    assert_eq!(report["skipped_binary"], 1);
    assert_eq!(report["parsed"], 1);
    assert_eq!(report["records"][1]["name"], "Тест");
}

#[test]
fn sdk_v2_metadata_is_extracted_and_unity_yaml_is_not_treated_as_dat() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("sdk.asset"), "Metadata\n{\nGUID 0123456789abcdef0123456789abcdef\nType SDG.Unturned.ItemAsset\n}\nAsset\n{\nID 42\nName Sample\n}\n").unwrap();
    fs::write(temp.path().join("unity.asset"), "%YAML 1.1\n%TAG !u! tag:unity3d.com,2011:\n--- !u!21 &2100000\nMaterial:\n  m_Name: Material\n").unwrap();
    fs::write(
        temp.path().join("unknown.asset"),
        "Name Unknown asset format\n",
    )
    .unwrap();
    let output = inspect(temp.path(), "4");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = json(&output);
    assert_eq!(report["files"], 3);
    assert_eq!(report["parsed"], 1);
    assert_eq!(report["skipped_unsupported_asset"], 2);
    assert_eq!(report["records"][0]["asset_type"], "SDG.Unturned.ItemAsset");
    assert_eq!(report["records"][0]["id"], "42");
    assert_eq!(report["records"][0]["name"], "Sample");
}

#[test]
fn sdk_recovery_is_visible_and_strict_inventory_fails_on_duplicate_keys() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("duplicate.dat");
    fs::write(&source, "ID 1\nid 2\n").unwrap();
    let output = inspect(&source, "1");
    assert!(output.status.success());
    let report = json(&output);
    assert_eq!(report["with_diagnostics"], 1);
    assert_eq!(report["records"][0]["id"], "2");
    assert!(
        !report["records"][0]["diagnostics"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let strict = tool()
        .arg("inspect")
        .arg(&source)
        .arg("--strict")
        .output()
        .unwrap();
    assert_eq!(strict.status.code(), Some(1));
    assert_eq!(json(&strict), report);
}

#[test]
fn reports_never_replace_inputs_or_existing_files() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source.dat");
    let report = temp.path().join("report.json");
    fs::write(&source, "ID 10\n").unwrap();
    for path in [&source, &report] {
        if path == &report {
            fs::write(path, "keep this report").unwrap();
        }
        let output = tool()
            .arg("inspect")
            .arg(&source)
            .arg("--report")
            .arg(path)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
    }
    assert_eq!(fs::read_to_string(&source).unwrap(), "ID 10\n");
    assert_eq!(fs::read_to_string(&report).unwrap(), "keep this report");
    let new_report = temp.path().join("new report.json");
    let output = tool()
        .arg("inspect")
        .arg(&source)
        .arg("--report")
        .arg(&new_report)
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&fs::read(new_report).unwrap()).unwrap(),
        json(&output)
    );
}

#[test]
fn oversize_files_and_bad_cli_fail_and_dump_exposes_tree() {
    let temp = tempfile::tempdir().unwrap();
    let large = temp.path().join("too large.dat");
    fs::File::create(&large)
        .unwrap()
        .set_len(8 * 1024 * 1024 + 1)
        .unwrap();
    let output = inspect(&large, "1");
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(json(&output)["errors"], 1);
    for workers in ["0", "65"] {
        let output = inspect(&large, workers);
        assert_eq!(output.status.code(), Some(2));
    }
    let source = temp.path().join("tree.dat");
    fs::write(&source, "Type Item\nFlag\n").unwrap();
    let output = tool().arg("dump").arg(&source).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let tree = json(&output);
    assert!(tree.get("document").is_some());
    assert_eq!(tree["diagnostics"], serde_json::json!([]));
}

#[cfg(unix)]
#[test]
fn symlinks_are_not_followed_even_when_they_form_a_loop() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source.dat");
    fs::write(&source, "ID 5\n").unwrap();
    std::os::unix::fs::symlink(temp.path(), temp.path().join("loop")).unwrap();
    std::os::unix::fs::symlink(&source, temp.path().join("alias.dat")).unwrap();
    let output = inspect(temp.path(), "2");
    assert!(output.status.success());
    let report = json(&output);
    assert_eq!(report["files"], 1);
    assert_eq!(report["skipped_links"], 2);
    let output = inspect(&temp.path().join("loop"), "2");
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn provenance_is_explicit_and_numeric_directories_do_not_imply_workshop_ownership() {
    let temp = tempfile::tempdir().unwrap();
    let numeric_directory = temp.path().join("1234567890");
    fs::create_dir(&numeric_directory).unwrap();
    fs::write(numeric_directory.join("item.dat"), "Type Item\nID 42\n").unwrap();

    let undeclared = inspect(&numeric_directory, "1");
    assert!(undeclared.status.success());
    let undeclared = json(&undeclared);
    assert_eq!(undeclared["schema"], 2);
    assert_eq!(undeclared["origin"]["kind"], "unknown");
    assert!(undeclared["origin"]["workshop_id"].is_null());

    let declared = tool()
        .arg("inspect")
        .arg(&numeric_directory)
        .args([
            "--source-kind",
            "workshop",
            "--workshop-id",
            "9876543210",
            "--source-version",
            "caller revision 17",
        ])
        .output()
        .unwrap();
    assert!(declared.status.success());
    let declared = json(&declared);
    assert_eq!(declared["origin"]["kind"], "workshop");
    assert_eq!(declared["origin"]["workshop_id"], 9_876_543_210_u64);
    assert_eq!(declared["origin"]["version"], "caller revision 17");
    assert_eq!(
        declared["origin"]["identity_evidence"],
        "caller_supplied_not_verified_with_steam"
    );
    assert_eq!(declared["origin"]["rights_status"], "not_assessed");

    for kind in ["sdk", "original"] {
        let output = tool()
            .arg("inspect")
            .arg(&numeric_directory)
            .args(["--source-kind", kind, "--source-version", "pinned-version"])
            .output()
            .unwrap();
        assert!(output.status.success());
        let report = json(&output);
        assert_eq!(report["origin"]["kind"], kind);
        assert_eq!(report["origin"]["version"], "pinned-version");
        assert!(report["origin"]["workshop_id"].is_null());
    }
}

#[test]
fn workshop_id_must_match_the_declared_source_kind() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("item.dat"), "Type Item\n").unwrap();
    for args in [
        vec!["--source-kind", "workshop"],
        vec!["--source-kind", "unknown", "--workshop-id", "42"],
        vec!["--source-kind", "sdk", "--workshop-id", "42"],
        vec!["--source-kind", "original", "--workshop-id", "42"],
        vec!["--source-kind", "workshop", "--workshop-id", "0"],
    ] {
        let output = tool()
            .arg("inspect")
            .arg(temp.path())
            .args(&args)
            .output()
            .unwrap();
        assert!(!output.status.success(), "arguments: {args:?}");
        assert!(output.stdout.is_empty());
        assert!(!output.stderr.is_empty());
    }
}

#[test]
fn content_hash_tracks_exact_bytes_without_mutating_the_source() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("hash.dat");
    fs::write(&path, b"abc").unwrap();
    let original = inspect(&path, "1");
    assert!(original.status.success());
    let original = json(&original);
    assert_eq!(
        original["records"][0]["sha256"],
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(original["records"][0]["bytes"], 3);
    assert_eq!(fs::read(&path).unwrap(), b"abc");

    fs::write(&path, b"abcd").unwrap();
    let modified = inspect(&path, "4");
    assert!(modified.status.success());
    let modified = json(&modified);
    assert_eq!(
        modified["records"][0]["sha256"],
        "88d4266fd4e6338d13b845fcf289579d209c897823b9217da3e161936f031589"
    );
    assert_ne!(
        modified["records"][0]["sha256"],
        original["records"][0]["sha256"]
    );
    assert_eq!(modified["records"][0]["bytes"], 4);
    assert_eq!(fs::read(&path).unwrap(), b"abcd");
}

#[test]
fn guid_spelling_is_canonicalized_and_collisions_are_deterministic_and_strict() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(
        temp.path().join("a.dat"),
        "Type Item\nID 1\nGUID 01234567-89AB-CDEF-0123-456789ABCDEF\n",
    )
    .unwrap();
    fs::write(
        temp.path().join("b.dat"),
        "Type Item\nID 2\nGUID 0123456789abcdef0123456789abcdef\n",
    )
    .unwrap();
    let one = inspect(temp.path(), "1");
    let four = inspect(temp.path(), "4");
    assert!(one.status.success());
    assert!(four.status.success());
    assert_eq!(one.stdout, four.stdout);
    let report = json(&one);
    for record in report["records"].as_array().unwrap() {
        assert_eq!(record["canonical_guid"], "0123456789abcdef0123456789abcdef");
        assert_eq!(record["identity_status"], "guid");
    }
    assert_eq!(
        report["records"][0]["guid"],
        "01234567-89AB-CDEF-0123-456789ABCDEF"
    );
    assert_eq!(
        report["identity_conflicts"],
        serde_json::json!([{
            "guid": "0123456789abcdef0123456789abcdef",
            "paths": ["a.dat", "b.dat"]
        }])
    );
    let strict = tool()
        .arg("inspect")
        .arg(temp.path())
        .arg("--strict")
        .output()
        .unwrap();
    assert_eq!(strict.status.code(), Some(1));
    assert_eq!(json(&strict), report);
}

#[test]
fn invalid_and_missing_guids_remain_visible_without_fabricated_identity() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(
        temp.path().join("invalid.dat"),
        "Type Item\nGUID not-a-guid\n",
    )
    .unwrap();
    fs::write(temp.path().join("missing.dat"), "Type Item\nID 7\n").unwrap();
    let output = inspect(temp.path(), "2");
    assert!(output.status.success());
    let report = json(&output);
    assert_eq!(report["records"][0]["identity_status"], "invalid_guid");
    assert!(report["records"][0]["canonical_guid"].is_null());
    assert_eq!(report["records"][0]["status"], "parsed_with_diagnostics");
    assert_eq!(
        report["records"][1]["identity_status"],
        "unresolved_missing_guid"
    );
    assert!(report["records"][1]["canonical_guid"].is_null());
    assert_eq!(report["identity_conflicts"], serde_json::json!([]));
}

#[test]
fn containers_and_dlls_are_fingerprinted_without_becoming_parsed_resources() {
    let temp = tempfile::tempdir().unwrap();
    let samples: [(&str, &[u8], &str, &str); 5] = [
        (
            "a.masterbundle",
            b"UnityFS\0payload",
            "unsupported_container",
            "unity_fs",
        ),
        (
            "b.unity3d",
            b"UnityRaw\0payload",
            "unsupported_container",
            "unity_raw",
        ),
        (
            "c.unity3d",
            b"UnityWeb\0payload",
            "unsupported_container",
            "unity_web",
        ),
        (
            "d.masterbundle",
            b"unknown payload",
            "unsupported_container",
            "unknown_bundle",
        ),
        (
            "plugin.dll",
            b"MZnot executable code",
            "unsupported_executable",
            "pe_dll_candidate",
        ),
    ];
    for (name, bytes, _, _) in samples {
        fs::write(temp.path().join(name), bytes).unwrap();
    }
    fs::write(temp.path().join("texture.png"), b"not an imported texture").unwrap();
    fs::write(temp.path().join("readme.txt"), b"other input").unwrap();
    let output = inspect(temp.path(), "4");
    assert!(output.status.success());
    let report = json(&output);
    assert_eq!(report["files"], 5);
    assert_eq!(report["parsed"], 0);
    assert_eq!(report["unsupported_containers"], 4);
    assert_eq!(report["unsupported_executables"], 1);
    assert_eq!(
        report["other_files"],
        serde_json::json!(["readme.txt", "texture.png"])
    );
    for (record, (name, bytes, status, format)) in
        report["records"].as_array().unwrap().iter().zip(samples)
    {
        assert_eq!(record["path"], name);
        assert_eq!(record["status"], status);
        assert_eq!(record["format"], format);
        assert_eq!(record["bytes"], bytes.len());
        assert_eq!(record["sha256"].as_str().unwrap().len(), 64);
        assert_eq!(record["nodes"], 0);
        assert_eq!(fs::read(temp.path().join(name)).unwrap(), bytes);
    }
}

#[test]
fn empty_sdk_guid_is_not_accepted_as_asset_identity() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("empty.dat");
    for raw in [
        "00000000000000000000000000000000",
        "00000000-0000-0000-0000-000000000000",
    ] {
        let source = format!("Type Item\nGUID {raw}\n");
        fs::write(&path, &source).unwrap();
        let output = tool()
            .arg("inspect")
            .arg(&path)
            .arg("--strict")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        let report = json(&output);
        assert_eq!(report["records"][0]["identity_status"], "invalid_guid");
        assert!(report["records"][0]["canonical_guid"].is_null());
        assert_eq!(fs::read_to_string(&path).unwrap(), source);
    }
}

#[test]
fn bundle_references_are_reported_but_unsafe_paths_are_never_resolved() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("bundle.dat");
    for reference in [
        "../outside.unity3d",
        "/absolute.unity3d",
        "C:/outside.masterbundle",
    ] {
        let original = format!("Asset_Bundle_Name {reference}\n");
        fs::write(&path, &original).unwrap();
        let output = inspect(&path, "1");
        assert!(output.status.success());
        let report = json(&output);
        let record = &report["records"][0];
        assert_eq!(record["bundle_references"], serde_json::json!([reference]));
        assert_eq!(record["status"], "parsed_with_diagnostics");
        assert!(
            record["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d.as_str().unwrap().contains("will not be resolved"))
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        let strict = tool()
            .arg("inspect")
            .arg(&path)
            .arg("--strict")
            .output()
            .unwrap();
        assert_eq!(strict.status.code(), Some(1));
    }
    fs::write(
        &path,
        "Asset_Bundle_Name relative/not-installed.masterbundle\n",
    )
    .unwrap();
    let output = inspect(&path, "1");
    assert!(output.status.success());
    let report = json(&output);
    assert_eq!(report["records"][0]["status"], "parsed");
    assert_eq!(report["records"][0]["diagnostics"], serde_json::json!([]));
}

#[test]
fn maximum_supported_nesting_can_be_dumped_by_the_real_process() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("deep.dat");
    fs::write(
        &path,
        format!("root\n{}{}", "[\n".repeat(128), "]\n".repeat(128)),
    )
    .unwrap();
    let output = tool().arg("dump").arg(&path).output().unwrap();
    assert!(
        output.status.success(),
        "status {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    // serde_json's reader has its own default JSON depth limit. The process
    // must safely serialize this valid DAT depth; this does not assert that a
    // default JSON reader accepts its tagged, more deeply nested output tree.
    let tree = String::from_utf8(output.stdout).expect("dump emits UTF-8");
    assert!(tree.starts_with('{'));
    assert!(tree.trim_end().ends_with('}'));
    assert!(tree.contains("\"document\""));
    assert_eq!(tree.matches("\"kind\": \"list\"").count(), 128);
    assert!(tree.contains("\"diagnostics\": []"));
}

#[test]
fn damaged_metadata_keeps_parser_diagnostics_without_granting_identity() {
    let dir = tempfile::tempdir().unwrap();
    let run = |workers: &str| {
        tool()
            .arg("inspect")
            .arg(dir.path())
            .args(["--strict", "--workers", workers])
            .output()
            .unwrap()
    };
    fs::write(dir.path().join("unity.asset"), "%YAML 1.1\n--- !u!21\n").unwrap();
    fs::write(dir.path().join("unknown.asset"), "Name Unknown\n").unwrap();
    assert!(run("1").status.success());
    fs::write(dir.path().join("sdk.asset"),"Metadata\n{\nGUID 0123456789abcdef0123456789abcdef\nguid\nType Test\n}\nAsset\n{\nID 42\n}\n").unwrap();
    let first = run("1");
    assert_eq!(first.status.code(), Some(1));
    let report = json(&first);
    assert_eq!(report, json(&run("4")));
    assert_eq!(report["skipped_unsupported_asset"], 2);
    assert_eq!(report["with_diagnostics"], 1);
    let sdk = &report["records"][0];
    assert!(
        sdk["diagnostics"]
            .to_string()
            .to_lowercase()
            .contains("duplicate"),
        "{sdk}"
    );
    assert!(sdk["canonical_guid"].is_null() && sdk["guid"].is_null());
}
