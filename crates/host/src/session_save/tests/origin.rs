use super::*;

#[test]
fn v3_submit_cannot_relabel_live_or_restored_state() {
    let dir = tempfile::tempdir().unwrap();
    let sim = Simulator::new(1).unwrap();
    let a = serde_json::to_vec(&flask_profile()).unwrap();
    let mut b = a.clone();
    b.push(b' ');
    let correct = Sha256::digest(&a).into();
    let wrong = Sha256::digest(&b).into();
    let valid = dir.path().join("valid");
    let new = dir.path().join("wrong");
    let mut writer = Writer::default();
    let game = open(None, false, &a, &sim, None).unwrap().0;
    submit(&mut writer, valid.clone(), &game, correct, None).unwrap();
    writer.finish().unwrap();
    let initial = std::fs::read(&valid).unwrap();
    let loaded = open(Some(&valid), true, &a, &sim, None).unwrap().0;
    let mut plan = crate::outputs::Plan::default();
    plan.check(Some(&valid), Some(&valid), &[]).unwrap();
    let mut replace = Writer::from_plan(plan);
    let mut faults = Vec::new();
    for (state, path, output) in [(&game, &new, &mut writer), (&loaded, &valid, &mut replace)] {
        if submit(output, path.clone(), state, wrong, None).is_ok() {
            faults.push((
                output.finish().is_ok(),
                open(Some(path), true, &b, &sim, None).is_ok(),
            ));
        }
    }
    assert!(
        faults.is_empty(),
        "incorrect v3 digest wrote/reopened {faults:?}"
    );
    assert!(!new.exists());
    assert_eq!(initial, std::fs::read(&valid).unwrap());
    submit(&mut replace, valid.clone(), &loaded, correct, None).unwrap();
    replace.finish().unwrap();
    assert!(open(Some(&valid), true, &a, &sim, None).is_ok());
    assert!(open(Some(&valid), true, &b, &sim, None).is_err());
}
