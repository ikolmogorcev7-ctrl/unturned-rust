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
