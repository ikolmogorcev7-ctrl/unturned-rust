use super::*;
use sha2::{Digest, Sha256};

fn definitions(count: usize) -> (tempfile::TempDir, registry::DefinitionSources) {
    let dir = tempfile::tempdir().unwrap();
    let bundles = dir.path().join("Bundles");
    fs::create_dir_all(bundles.join("Objects")).unwrap();
    fs::create_dir_all(bundles.join("Assets/Landscapes/Materials")).unwrap();
    fs::write(
        bundles.join("MasterBundle.dat"),
        "Asset_Bundle_Name core.masterbundle\nAsset_Prefix Assets/CoreMasterBundle\n",
    )
    .unwrap();
    let mut guids = Vec::new();
    for i in 1..=count {
        let guid = format!("{i:032X}");
        let path = bundles.join(format!("Objects/{:04}.dat", count - i));
        fs::write(path, format!("GUID {guid}\nType Large\nID {i}\n")).unwrap();
        guids.push(guid);
    }
    guids.reverse();
    let registry = registry::resolve_tutorial_sources(dir.path(), &guids).unwrap();
    (dir, registry)
}

#[test]
fn reverse_paths_keep_their_guid_and_only_one_recheck() {
    for count in [100, 1000] {
        let (dir, registry) = definitions(count);
        let root = plain_directory(dir.path()).unwrap();
        assert_eq!(registry.scanned_definitions, count);
        let mut sources = vec![registry.config];
        let mut pairs = Sha256::new();
        for (i, (definition, source)) in registry.by_guid.into_values().enumerate() {
            assert_eq!(definition.guid, format!("{:032x}", i + 1));
            assert_eq!(
                source.path,
                format!("Bundles/Objects/{:04}.dat", count - i - 1)
            );
            pairs.update(format!(
                "{} {} {} {}\n",
                definition.guid, source.path, source.bytes, source.sha256
            ));
            sources.push(source);
        }
        let mut calls = 0;
        verify_sources(&mut sources, |path, limit| {
            calls += 1;
            crate::source_io::fingerprint(&root, path, limit)
        })
        .unwrap();
        assert_eq!(calls, count + 1);
        assert!(sources.windows(2).all(|p| p[0].path < p[1].path));
        eprintln!("n={count} recheck={calls} pairs={:x}", pairs.finalize());
    }
}

#[test]
fn rejects_changed_definition_and_config_even_at_the_same_length() {
    for config in [false, true] {
        let (dir, resolved) = definitions(1);
        let root = plain_directory(dir.path()).unwrap();
        let (_, definition) = resolved.by_guid.into_values().next().unwrap();
        let mut sources = vec![definition, resolved.config];
        let path = sources[usize::from(config)].path.clone();
        let mut bytes = fs::read(root.join(&path)).unwrap();
        bytes[0] ^= 1;
        fs::write(root.join(&path), bytes).unwrap();
        let error = verify_sources(&mut sources, |name, limit| {
            crate::source_io::fingerprint(&root, name, limit)
        })
        .unwrap_err();
        assert!(error.contains(&path));
    }
}

#[test]
fn shared_sources_are_checked_once_and_conflicting_records_fail() {
    let (dir, resolved) = definitions(1);
    let root = plain_directory(dir.path()).unwrap();
    let mut sources = vec![resolved.config.clone(), resolved.config];
    let mut calls = 0;
    verify_sources(&mut sources, |path, limit| {
        calls += 1;
        assert_eq!(limit, fs::metadata(root.join(path)).unwrap().len());
        crate::source_io::fingerprint(&root, path, limit)
    })
    .unwrap();
    assert_eq!(calls, 1);
    let mut changed = sources[0].clone();
    changed.bytes += 1;
    sources.push(changed);
    assert!(verify_sources(&mut sources, |_, _| unreachable!()).is_err());
}

#[test]
fn refuses_traversal_and_source_outputs_before_opening_content() {
    let temp = tempfile::tempdir().unwrap();
    let root = plain_directory(temp.path()).unwrap();
    fs::write(root.join("source.dat"), "preserve").unwrap();
    for rel in [
        "../source.dat",
        "/source.dat",
        "a/../../source.dat",
        "a\\b",
        "C:foo",
        "./source.dat",
        "a//b",
    ] {
        assert!(checked_input(&root, rel).is_err(), "{rel}");
    }
    assert!(checked_output(&root, &root.join("new.json")).is_err());
    assert!(audit_tutorial(&root, &root, &root.join("source.dat"), "fixture", 1).is_err());
    assert_eq!(fs::read(root.join("source.dat")).unwrap(), b"preserve");
}
#[test]
fn refuses_existing_output_and_checks_source_fingerprint() {
    let source = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let root = plain_directory(source.path()).unwrap();
    assert_eq!(plain_directory(&root).unwrap(), root);
    fs::write(root.join("a.dat"), "hello").unwrap();
    let before = fingerprint(&root, "a.dat").unwrap();
    assert_eq!(before.bytes, 5);
    assert_eq!(before.sha256, format!("{:x}", Sha256::digest(b"hello")));
    fs::write(out.path().join("audit.json"), "keep").unwrap();
    assert!(checked_output(&root, &out.path().join("audit.json")).is_err());
    assert_eq!(fs::read(out.path().join("audit.json")).unwrap(), b"keep");
}
#[test]
fn publishes_metadata_atomically_and_never_replaces_a_report() {
    let source = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let root = plain_directory(source.path()).unwrap();
    let output = out.path().join("audit.json");
    let report = TutorialAudit {
        schema: 1,
        scope: "fixture",
        sdk_revision: SDK_REVISION,
        source_version: "fixture".into(),
        version_evidence: "fixture",
        rights_status: "fixture",
        sources_verified_unchanged: true,
        sources: vec![],
        manifest: Manifest {
            schema: 1,
            roots: vec![],
            nodes: vec![],
            diagnostics: vec![],
        },
    };
    let canonical_output = checked_output(&root, &output).unwrap();
    save_new(&report, &root, &canonical_output).unwrap();
    let before = fs::read(&output).unwrap();
    assert!(save_new(&report, &root, &output).is_err());
    assert_eq!(fs::read(&output).unwrap(), before);
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 1);
    assert!(checked_output(&root, &out.path().join("audit.json:stream")).is_err());
}
#[cfg(unix)]
#[test]
fn refuses_symlink_roots_parents_inputs_and_outputs() {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("root");
    let outside = temp.path().join("outside");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&outside).unwrap();
    symlink(&outside, root.join("link")).unwrap();
    let root = plain_directory(&root).unwrap();
    assert!(checked_input(&root, "link").is_err());
    assert!(plain_directory(&root.join("link")).is_err());
    assert!(checked_output(&root, &root.join("link/a.json")).is_err());
}
