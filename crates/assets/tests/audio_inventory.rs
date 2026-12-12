#![cfg(feature = "import-bundles")]
use std::{fs, process::Command};
#[test]
fn cli_refuses_existing_or_source_output_without_changing_originals() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("source");
    let scratch = temp.path().join("scratch");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&scratch).unwrap();
    let output = temp.path().join("existing.json");
    fs::write(&output, b"keep").unwrap();
    for path in [&output, &root.join("new.json")] {
        let result = Command::new(env!("CARGO_BIN_EXE_native-assets"))
            .arg("audit-movement-audio")
            .arg(&root)
            .arg("--scratch")
            .arg(&scratch)
            .arg("--output")
            .arg(path)
            .arg("--decode-one")
            .output()
            .unwrap();
        assert!(!result.status.success());
    }
    assert_eq!(fs::read(&output).unwrap(), b"keep");
    assert!(!root.join("new.json").exists());
}
