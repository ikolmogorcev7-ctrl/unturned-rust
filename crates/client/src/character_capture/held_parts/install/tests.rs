use super::*;

impl Package {
    fn install(&self, ids: &[u16]) -> Result<HeldBank> {
        let (path, hash) = self.write_index();
        HeldBank::for_install(&path, &hash, ids)
    }
}

#[test]
fn shared_header_keeps_individual_bindings_and_identical_rest() {
    let mut f = fixture();
    let mut other = f.index["items"][0].clone();
    other["id"] = json!(80);
    other["guid"] = json!("8".repeat(32));
    other["instance_name"] = json!("Other");
    other["actions"][0]["bindings"][0] = Value::Null;
    f.index["items"].as_array_mut().unwrap().push(other);
    let mut p = f.write();
    let full = p.load(None).unwrap();
    let lean = p.install(&[80, 77]).unwrap();
    assert_eq!(lean.usage().files, full.usage().files);
    assert_eq!(lean.usage().clips, 1);
    assert!(lean.usage().retained_bytes < full.usage().retained_bytes);
    let shared = &lean.item(77).unwrap().actions()[0].clip;
    for id in [77, 80] {
        let source = full.item(id).unwrap();
        let item = lean.item(id).unwrap();
        let action = item.action(Action::Use).unwrap();
        assert!(Arc::ptr_eq(shared, &action.clip));
        assert_eq!(action.bindings(), source.actions()[0].bindings());
        assert_eq!(action.track_path(0), source.actions()[0].track_path(0));
        assert_eq!(action.track_path(1), None);
        let mut a = [[0.; 3]; 6];
        let mut b = a;
        source.sample(Action::Rest, 0., &mut a).unwrap();
        item.sample(Action::Rest, 0., &mut b).unwrap();
        assert_eq!(a, b);
        assert!(matches!(
            item.sample(Action::Use, 0., &mut b),
            Err(Error::Unavailable(Action::Use))
        ));
        assert_eq!(a, b);
    }
    p.index["items"][1]["actions"][0]["bindings"][0] = json!(0);
    assert!(p.install(&[77, 80]).is_err());
    assert!(p.install(&[77]).is_ok());
}

#[test]
fn disabled_and_empty_tracks_are_checked_without_becoming_playable() {
    let mut f = fixture();
    f.index["items"][0]["actions"][0]["enabled"] = json!(false);
    let mut p = f.write();
    let bank = p.install(&[77]).unwrap();
    let item = bank.item(77).unwrap();
    assert!(item.action(Action::Use).is_none());
    assert_eq!(item.actions()[0].bindings(), [Some(0)]);
    p.index["items"][0]["actions"][0]["bindings"][0] = Value::Null;
    assert!(p.install(&[77]).is_err());
    let mut f = fixture();
    f.index["items"][0]["actions"][0]["bindings"] = json!([]);
    f.clip["tracks"] = json!([]);
    f.clip["times_s"] = json!([]);
    let p = f.write();
    let mut out = [[42.; 3]; 6];
    let lean = p.install(&[77]).unwrap();
    assert!(lean.sample(77, Action::Use, 2., &mut out).is_err());
    assert_eq!(out, [[42.; 3]; 6]);
    p.load(None)
        .unwrap()
        .sample(77, Action::Use, 2., &mut out)
        .unwrap();
}

#[test]
fn late_corruption_and_second_lod_are_not_skipped() {
    let mut f = fixture();
    f.index["items"][0]["actions"][0]["enabled"] = json!(false);
    f.clip["tracks"][0]["s"]["keys"][2][2][0] = json!(1000);
    let p = f.write();
    assert!(p.install(&[77]).is_err());
    let mut f = fixture();
    f.model["nodes"][3]["mesh"] = json!("f".repeat(32));
    assert!(f.write().install(&[77]).is_err());
    let p = fixture().write();
    let path = p.dir.path().join(format!("clips/{CLIP}.json"));
    let mut bytes = fs::read(&path).unwrap();
    bytes[0] ^= 1;
    fs::write(&path, bytes).unwrap();
    assert!(p.install(&[77]).is_err());
}
