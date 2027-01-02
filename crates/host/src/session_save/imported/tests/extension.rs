use super::*;
use std::fs;

fn extended() -> Vec<u8> {
    let mut p: serde_json::Value = serde_json::from_slice(&profile()).unwrap();
    let mut rule = p["catalog"][0].clone();
    rule["definition"]["id"] = json!(338);
    rule["definition"]["flask"]["clean_water"] = json!(17);
    p["catalog"].as_array_mut().unwrap().push(rule);
    serde_json::to_vec(&p).unwrap()
}

fn pose() -> View {
    let mut view = controls();
    let mut start = [0; BlendPhase::CAPACITY];
    start[0] = BlendPhase::UNIT;
    view.motion = Some(MotionPhase {
        preview: Some([4; 32]),
        body: BlendPhase {
            slots: 1,
            start,
            target: 0,
            duration: 0,
            remaining: 0,
        },
        hands: None,
        sway: None,
        held: None,
    });
    view
}

#[test]
fn copied_scene_keeps_state_and_view_and_honors_the_adapter_before_publish() {
    let original = binding();
    let extended = Binding::new([1; 32], [3; 32], extended());
    let dir = tempfile::tempdir().unwrap();
    let [a, b] = ["src", "dst"].map(|n| dir.path().join(n));
    let game = setup();
    checkpoint(&a, &game, pose()).unwrap();
    let before = fs::read(&a).unwrap();
    assert!(extended.open(&a).is_err());
    let mut checked = false;
    let err = original
        .migrate_to(&extended, &a, &b, [4; 32], |seat, view| {
            checked = true;
            assert_eq!(view, pose());
            assert_eq!(seat.world.tick, game.world().tick);
            Err(invalid("adapter rejected test pose"))
        })
        .unwrap_err();
    assert!(checked && err.to_string().contains("adapter rejected test pose"));
    assert!(!b.exists());
    assert_eq!(fs::read(&a).unwrap(), before);
    let status = original
        .migrate_to(&extended, &a, &b, [4; 32], |_, v| {
            assert_eq!(v, pose());
            Ok(())
        })
        .unwrap();
    assert_eq!((status.tick, status.schema, status.added), (0, 4, 1));
    let out = fs::read(&b).unwrap();
    let [old, new] =
        [&before, &out].map(|s| serde_json::from_slice::<serde_json::Value>(s).unwrap());
    for key in ["state", "view"] {
        assert_eq!(old["session"][key], new["session"][key]);
    }
    assert!(original.open(&b).is_err());
    assert_eq!(extended.open(&b).unwrap().1, pose());
    for path in [&a, &b] {
        assert!(
            original
                .migrate_to(&extended, &a, path, [4; 32], |_, _| panic!())
                .is_err()
        );
    }
    assert_eq!(fs::read(&a).unwrap(), before);
    assert_eq!(fs::read(&b).unwrap(), out);
}

#[test]
fn changing_the_map_or_the_saved_preview_cannot_create_a_new_slot() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b] = ["src", "dst"].map(|n| dir.path().join(n));
    let game = setup();
    for view in [controls(), pose()] {
        let has_preview = view.motion.is_some();
        checkpoint(&a, &game, view).unwrap();
        let before = fs::read(&a).unwrap();
        for (map, preview) in [(0, 4), (1, 3), (1, 4)] {
            if has_preview && map == 1 && preview == 4 {
                continue;
            }
            let next = Binding::new([map; 32], [3; 32], extended());
            assert!(
                binding()
                    .migrate_to(&next, &a, &b, [preview; 32], |_, _| panic!())
                    .is_err()
            );
            assert_eq!(before, fs::read(&a).unwrap());
            assert!(!b.exists());
        }
    }
}
