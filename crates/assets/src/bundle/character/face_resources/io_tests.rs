use super::*;

#[test]
fn config_copy_checks_cap_size_and_hash_before_parse() {
    let owner = tempfile::tempdir().unwrap();
    let root = source_io::plain_directory(owner.path()).unwrap();
    fs::write(root.join("input"), b"verified").unwrap();
    let mut expected = source_io::fingerprint(&root, "input", MAX_CONFIG).unwrap();
    assert_eq!(verified_config(&root, &expected).unwrap(), b"verified");
    fs::write(root.join("input"), b"modified").unwrap();
    assert!(
        verified_config(&root, &expected)
            .unwrap_err()
            .contains("fingerprint")
    );
    expected.bytes = MAX_CONFIG + 1;
    expected.path = "does-not-exist".into();
    assert!(
        verified_config(&root, &expected)
            .unwrap_err()
            .contains("cap before read")
    );
    expected.bytes = 1;
    expected.path = "input".into();
    assert!(
        verified_config(&root, &expected)
            .unwrap_err()
            .contains("length")
    );
}

#[test]
fn bounded_publication_is_create_new_and_transactional() {
    let source = tempfile::tempdir().unwrap();
    let root = source_io::plain_directory(source.path()).unwrap();
    let output = tempfile::tempdir().unwrap();
    let path = output.path().join("report.json");
    publish(&root, &path, &vec![0u8; MAX_REPORT]).unwrap_err();
    assert!(!path.exists());
    assert_eq!(fs::read_dir(output.path()).unwrap().count(), 0);
    publish(&root, &path, &"small").unwrap();
    let before = fs::read(&path).unwrap();
    assert!(publish(&root, &path, &"replace").is_err());
    assert_eq!(before, fs::read(&path).unwrap());
    assert!(publish(&root, &root.join("forbidden.json"), &"small").is_err());
    assert!(!root.join("forbidden.json").exists());
}

#[test]
fn report_budget_is_checked_without_full_serde_buffer() {
    let mut count = CountReport(0);
    count.write_all(&vec![0; MAX_REPORT - 1]).unwrap();
    assert!(count.write_all(&[0]).is_err());
    assert!(check_report_size(&vec![0u8; MAX_REPORT]).is_err());
    assert!(check_report_size(&"small").is_ok());
}

#[test]
fn scratch_and_output_paths_are_checked_before_source_open() {
    let install = tempfile::tempdir().unwrap();
    let scratch = install.path().join("scratch");
    fs::create_dir(&scratch).unwrap();
    assert!(
        audit_original_face0_resources(install.path(), &scratch)
            .err()
            .unwrap()
            .contains("outside")
    );
    let output = install.path().join("forbidden.json");
    assert!(
        write_original_face0_resources(install.path(), &scratch, &output)
            .err()
            .unwrap()
            .contains("outside")
    );
    assert!(!output.exists());
    let traversal = install.path().join("..").join("ambiguous");
    assert!(audit_original_face0_resources(&traversal, &scratch).is_err());
}

#[cfg(unix)]
#[test]
fn source_and_output_symlinks_are_refused() {
    use std::os::unix::fs::symlink;
    let install = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let root = source_io::plain_directory(install.path()).unwrap();
    fs::write(outside.path().join("input"), b"x").unwrap();
    symlink(outside.path().join("input"), root.join("linked")).unwrap();
    assert!(source_io::fingerprint(&root, "linked", 64).is_err());
    symlink(outside.path(), root.join("directory-link")).unwrap();
    assert!(source_io::plain_directory(&root.join("directory-link")).is_err());
    symlink(outside.path().join("input"), outside.path().join("output")).unwrap();
    assert!(publish(&root, &outside.path().join("output"), &"small").is_err());
}

#[test]
fn transient_products_and_preload_sums_are_checked() {
    let normal = metadata_limits();
    assert!(transient_envelope(normal).unwrap() <= MAX_TRANSIENT);
    assert!(
        transient_envelope(ContainerMetadataReadLimits {
            maximum_preload_references: usize::MAX,
            ..normal
        })
        .is_err()
    );
    assert!(
        transient_envelope(ContainerMetadataReadLimits {
            maximum_total_string_bytes: MAX_TRANSIENT,
            ..normal
        })
        .is_err()
    );
    assert!(preload_valid(0, 0, 0));
    assert!(preload_valid(3, 2, 5));
    assert!(!preload_valid(3, 3, 5));
    assert!(!preload_valid(usize::MAX, 1, usize::MAX));
}

/// Explicit opt-in; a budget blocker is an observed refusal, not two resolved chains.
#[test]
#[ignore = "Read-only installed core metadata; explicit Agent2 D paths and new prefix required"]
fn original_face0_metadata_repeat() {
    assert_eq!(std::env::var("UNTURNED_FACE0_ORIGINAL").unwrap(), "1");
    let installation = std::env::var_os("UNTURNED_FACE0_INSTALLATION").unwrap();
    let outputs = std::env::var_os("UNTURNED_AGENT_OUTPUTS").unwrap();
    let scratch = std::env::var_os("UNTURNED_AGENT_CACHE").unwrap();
    let prefix = std::env::var("UNTURNED_FACE0_PREFIX").unwrap();
    assert!(
        prefix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    );
    let root = source_io::plain_directory(Path::new(&installation)).unwrap();
    let outputs = source_io::plain_directory(Path::new(&outputs)).unwrap();
    let scratch = tempfile::tempdir_in(scratch).unwrap();
    let before = [
        source_io::fingerprint(&root, "Bundles/MasterBundle.dat", MAX_CONFIG).unwrap(),
        source_io::fingerprint(&root, "Bundles/core.masterbundle", MAX_CORE).unwrap(),
    ];
    let first = write_original_face0_resources(
        &root,
        scratch.path(),
        &outputs.join(format!("{prefix}-a.json")),
    );
    match first {
        Ok(a) => {
            let b = write_original_face0_resources(
                &root,
                scratch.path(),
                &outputs.join(format!("{prefix}-b.json")),
            )
            .unwrap();
            let a_bytes = fs::read(outputs.join(format!("{prefix}-a.json"))).unwrap();
            assert_eq!(
                a_bytes,
                fs::read(outputs.join(format!("{prefix}-b.json"))).unwrap()
            );
            assert_eq!(a.closure_complete(), b.closure_complete());
            println!(
                "CONTENT015 original report repeat bytes={} sha256={:x} closure_complete={}",
                a_bytes.len(),
                Sha256::digest(&a_bytes),
                a.closure_complete()
            );
        }
        Err(blocker) => {
            println!("CONTENT015 ORIGINAL BLOCKED: {blocker}");
            assert!(!outputs.join(format!("{prefix}-a.json")).exists());
            let repeated = audit_original_face0_resources(&root, scratch.path())
                .err()
                .expect("Repeat must preserve refusal");
            assert_eq!(blocker, repeated);
            publish(&root,&outputs.join(format!("{prefix}-blocker.json")),&serde_json::json!({"task":"CONTENT-015","status":"Blocked","reason":blocker,"sources_before":before})).unwrap();
            assert!(
                blocker.contains("budget") || blocker.contains("cap") || blocker.contains("MiB"),
                "Unexpected original failure needs investigation"
            );
        }
    }
    for (expected, limit) in before.iter().zip([MAX_CONFIG, MAX_CORE]) {
        let after = source_io::fingerprint(&root, &expected.path, limit).unwrap();
        assert_eq!(expected.bytes, after.bytes);
        assert_eq!(expected.sha256, after.sha256);
    }
}
