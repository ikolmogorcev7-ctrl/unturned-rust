use super::*;
use crate::{
    item_particles::Bundle,
    renderer::{Attachment, GroundShape},
};
use glam::Quat;
use native_assets::source::sha256;
use serde_json::{Value, json};

include!("../../character_capture/item_particles/demo.rs");

fn sample() -> (GroundModels, ParticleBank) {
    let dir = tempfile::tempdir().unwrap();
    let mut doc = document();
    let entry = &mut doc["models"][0]["models"]["item"];
    entry["anchor"] = json!("Item/Puff");
    entry["path"] = json!("demo/Item.prefab");
    entry["offset_native"] = json!([0., 0., -0.1]);
    doc["visibility"]["ground"]["layer"] = json!(13);
    let bytes = serde_json::to_vec(&doc).unwrap();
    std::fs::write(dir.path().join("steam.json"), &bytes).unwrap();
    std::fs::write(dir.path().join("steam.rgba"), [9; 8]).unwrap();
    let bank = ParticleBank::load(Some(Bundle {
        root: dir.path(),
        json_sha256: &sha256(&bytes),
        rgba_sha256: &sha256(&[9; 8]),
    }))
    .unwrap()
    .unwrap();
    let mut models = GroundModels::default();
    models
        .extend(
            &[GroundShape {
                kind: 7,
                shape: Attachment {
                    vertices: vec![[0.; 3], [0.2, 0., 0.3], [0., 0.15, 0.3]],
                    indices: vec![0, 1, 2],
                    uv: vec![],
                    colors: vec![[255; 4]; 3],
                },
            }],
            &[],
        )
        .unwrap();
    models.particles = Some(vec![GroundAnchor {
        kind: 7,
        asset_guid: ASSET.into(),
        prefab: "demo/item.prefab".into(),
        model_guid: ITEM.into(),
        root: 1,
        anchor: "Item/Puff".into(),
        node: 2,
        model_offset: Vec3::ZERO,
    }]);
    (models, bank)
}

fn drop_at(id: ItemId, x: f32) -> GroundItem {
    GroundItem {
        id,
        kind: 7,
        position: [x, 0., -2.],
        rotation: Quat::IDENTITY,
    }
}

fn camera() -> WorldView {
    WorldView {
        vp: Mat4::perspective_rh(65_f32.to_radians(), 1., 0.05, 300.),
        eye: Vec3::ZERO,
        extent: [500, 500],
        light: Light {
            toward_light: Vec3::Y,
            ambient: Vec3::ONE,
            direct: Vec3::ZERO,
        },
    }
}

#[test]
fn markers_must_agree_with_the_page_and_bank() {
    let (mut models, bank) = sample();
    let list = models.particles.take().unwrap();
    assert!(
        GroundSteam::install(&models, Some(&bank))
            .unwrap()
            .is_none()
    );
    models.particles = Some(list.clone());
    assert!(GroundSteam::install(&models, None).is_err());
    GroundSteam::install(&models, Some(&bank)).unwrap().unwrap();
    for change in 0..10 {
        let mut rows = list.clone();
        let a = &mut rows[0];
        match change {
            0 => a.kind = 8,
            1 => a.model_guid = HELD.into(),
            2 => a.asset_guid = ITEM.into(),
            3 => a.prefab = "other/item.prefab".into(),
            4 => a.node = -2,
            5 => a.root = -1,
            6 => a.anchor = "Item/Other".into(),
            7 => a.model_offset = Vec3::NAN,
            8 => rows.clear(),
            _ => rows.push(rows[0].clone()),
        }
        models.particles = Some(rows);
        assert!(
            GroundSteam::install(&models, Some(&bank)).is_err(),
            "{change}"
        );
    }
}

#[test]
fn presentation_gap_keeps_keys_and_resumes_at_the_next_frame() {
    let (models, bank) = sample();
    let mut s = GroundSteam::install(&models, Some(&bank)).unwrap().unwrap();
    let a = drop_at(1, 0.);
    s.update(&[a], Vec3::ZERO, None, true, 30.).unwrap();
    let key = s.live[0].key;
    let elapsed = s.emitters.get(key).unwrap().elapsed();
    s.update(&[a], Vec3::ZERO, None, false, 41.).unwrap();
    assert_eq!(s.emitters.get(key).unwrap().elapsed(), elapsed);
    for bad in [40., f64::NAN, f64::INFINITY] {
        assert!(s.update(&[a], Vec3::ZERO, None, false, bad).is_err());
    }
    s.update(&[a], Vec3::ZERO, None, false, 41.016).unwrap();
    assert!((s.emitters.get(key).unwrap().elapsed() - elapsed - 0.016).abs() < 1e-6);
}

#[test]
fn two_instances_time_visibility_pickup_and_new_lifetime() {
    let (models, bank) = sample();
    let mut s = GroundSteam::install(&models, Some(&bank)).unwrap().unwrap();
    let a = drop_at(5, -0.5);
    let b = drop_at(7, 0.5);
    s.update(&[a, b], Vec3::ZERO, None, true, 30.).unwrap();
    let key = s.live[0].key;
    let start = s.emitters.get(key).unwrap().elapsed();
    assert_eq!(start, 4.);
    let at = |s: &mut GroundSteam, item| {
        s.project([item].into_iter(), camera(), &[], 0.)
            .unwrap()
            .to_vec()
    };
    let left = at(&mut s, a);
    assert!(!left.is_empty());
    assert_ne!(left, at(&mut s, b));
    assert!(
        s.project([].into_iter(), camera(), &[], 0.)
            .unwrap()
            .is_empty()
    );
    s.update(&[b, a], Vec3::ZERO, None, true, 30.).unwrap();
    assert_eq!(left, at(&mut s, a));
    let far = drop_at(5, 20.);
    s.update(&[far, b], Vec3::ZERO, None, true, 30.2).unwrap();
    assert!(at(&mut s, far).is_empty());
    s.update(&[a, b], Vec3::ZERO, None, true, 30.5).unwrap();
    assert_eq!(s.emitters.get(key).unwrap().elapsed(), start + 0.5);
    assert_ne!(left, at(&mut s, a));
    s.update(&[b], Vec3::ZERO, None, true, 30.5).unwrap();
    assert!(s.emitters.get(key).is_none());
    assert!(at(&mut s, a).is_empty());
    s.update(&[b, a], Vec3::ZERO, None, true, 30.7).unwrap();
    assert_eq!(s.live.len(), 2);
    assert_ne!(s.live.iter().find(|l| l.item == a.id).unwrap().key, key);
    assert!(s.update(&[b, a], Vec3::ZERO, None, false, 30.6).is_err());
}

#[test]
fn third_person_is_a_single_depth_sorted_group() {
    let (models, bank) = sample();
    let mut s = GroundSteam::install(&models, Some(&bank)).unwrap().unwrap();
    let near = drop_at(2, 0.);
    let far = GroundItem {
        position: [0., 0., -4.],
        ..drop_at(3, 0.)
    };
    s.update(&[near, far], Vec3::ZERO, None, true, 0.).unwrap();
    let q = |s: &mut GroundSteam, item| {
        s.project([item].into_iter(), camera(), &[], 0.)
            .unwrap()
            .to_vec()
    };
    let (front, back) = (q(&mut s, near), q(&mut s, far));
    assert!(!front.is_empty() && !back.is_empty());
    let held = [[Vertex::default(); 4]; 2];
    let actual = s
        .project([near, far].into_iter(), camera(), &held, 3.)
        .unwrap();
    assert_eq!(actual, [&back[..], &held, &front].concat());
    assert_eq!(
        s.project([].into_iter(), camera(), &held, 0.).unwrap(),
        held
    );
}

#[test]
fn cap_retains_focus_with_stable_keys_and_reuses_space() {
    let (models, bank) = sample();
    let mut s = GroundSteam::install(&models, Some(&bank)).unwrap().unwrap();
    let drops: Vec<_> = (1..=240).map(|id| drop_at(id, id as f32 * 0.1)).collect();
    s.update(&drops, Vec3::ZERO, Some(240), true, 1.).unwrap();
    assert_eq!(s.live.len(), MAX_SOURCES);
    let focus = s.live.iter().find(|l| l.item == 240).unwrap().key;
    let bytes = s.emitters.slot_bytes();
    s.update(&drops, Vec3::X * 24., Some(240), false, 1.1)
        .unwrap();
    assert_eq!(s.live.len(), MAX_SOURCES);
    assert!(s.live.iter().all(|l| l.item > 170));
    assert!(s.emitters.get(focus).is_some());
    assert_eq!(s.emitters.slot_bytes(), bytes);
    assert_eq!(s.nearest.capacity(), MAX_SOURCES * 2);
    s.update(&[], Vec3::ZERO, None, true, 1.2).unwrap();
    assert!(s.live.is_empty());
}
