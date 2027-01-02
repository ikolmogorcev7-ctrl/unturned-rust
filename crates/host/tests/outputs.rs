use std::{fs, process::Command};

#[test]
fn rules_survive_even_when_given_as_a_hard_link() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("rules");
    fs::write(&p, b"{}").unwrap();
    let alias = d.path().join("second");
    fs::hard_link(&p, &alias).unwrap();
    for flag in ["--save", "--checkpoint"] {
        for target in [&p, &alias] {
            let result = Command::new(env!("CARGO_BIN_EXE_native-host"))
                .arg("--rules")
                .arg(&p)
                .arg(flag)
                .arg(target)
                .output()
                .unwrap();
            assert!(!result.status.success());
            assert!(String::from_utf8_lossy(&result.stderr).contains("conflicts with input"));
            assert_eq!(fs::read(target).unwrap(), b"{}");
        }
    }
}

#[test]
fn different_files_with_equal_uppercase_names_are_never_the_same_slot() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("Stra\u{df}e.json");
    let other = dir.path().join("STRASSE.json");
    fs::write(&first, b"loaded").unwrap();
    if other.exists() {
        return;
    } // A file system may fold both names.
    fs::write(&other, b"unrelated").unwrap();
    assert_eq!(
        first.to_str().unwrap().to_uppercase(),
        other.to_str().unwrap().to_uppercase()
    );
    let mut plan = native_host::outputs::Plan::default();
    assert!(plan.check(Some(&other), Some(&first), &[]).is_err());
    assert_eq!(fs::read(first).unwrap(), b"loaded");
    assert_eq!(fs::read(other).unwrap(), b"unrelated");
}
