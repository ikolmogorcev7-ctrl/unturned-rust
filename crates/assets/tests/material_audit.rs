#![cfg(feature = "import-bundles")]
use std::{fs, process::Command};

#[test]
fn cli_refuses_source_output_and_overwrite_before_parsing_a_bundle() {
    let source = tempfile::tempdir().unwrap();
    let runtime = tempfile::tempdir().unwrap();
    let original = source.path().join("original.dat");
    fs::write(&original, b"original bytes").unwrap();
    let output = runtime.path().join("report.json");
    fs::write(&output, b"existing report").unwrap();
    for path in [&original, &output] {
        let result = Command::new(env!("CARGO_BIN_EXE_native-assets"))
            .arg("audit-tutorial")
            .arg(source.path())
            .arg("--scratch")
            .arg(runtime.path())
            .arg("--output")
            .arg(path)
            .output()
            .unwrap();
        assert!(!result.status.success());
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(
            error.contains("Output must be outside") || error.contains("Output already exists"),
            "{error}"
        );
    }
    assert_eq!(fs::read(original).unwrap(), b"original bytes");
    assert_eq!(fs::read(output).unwrap(), b"existing report");
    assert_eq!(fs::read_dir(runtime.path()).unwrap().count(), 1);
}
