//! Two native players and absolute files. No device or presentation.
use super::*;
use crate::{
    animation_set::{HandBase, Hold, OverlayClip, OverlayRole, RequiredStance},
    character_cpu::ClipFile,
    resources::Cache,
};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

const WALK: [f32; 7] = [0., 1., 0., 0., 0., 0., 0.];

fn descriptor(path: &Path, bytes: &[u8]) -> OverlayClip {
    OverlayClip {
        id: "fixture".into(),
        file: ClipFile {
            path: path.to_owned(),
            sha256: Some(Sha256::digest(bytes).into()),
        },
        roots: vec![0],
        role: OverlayRole::Gesture(None),
    }
}

fn base(cache: &PositionOnlyCharacterCache, reversed: bool) -> [Vec<u8>; 7] {
    let mut files = cycles(cache);
    let mut tracks = json!([
        {"node":0,"channel":"tx","keys":[[0,0,0,0],[4,2,0,0],[8,0,0,0]]},
        {"node":1,"channel":"ty","keys":[[0,1,0,0],[8,1,0,0]]}
    ]);
    if reversed {
        tracks.as_array_mut().unwrap().reverse();
    }
    // The engine sorts channels within a clip. Change the first appearance
    // of each target across cycles so the two layouts really differ.
    files[0] = cycle(cache, json!([tracks[0]]));
    files[1] = cycle(cache, json!([tracks[1]]));
    files
}

fn once(cache: &PositionOnlyCharacterCache) -> Vec<u8> {
    once_clip(
        cache,
        json!([
            {"node":0,"channel":"tx","keys":[[0,1,0,0],[8,9,0,0]]},
            {"node":1,"channel":"ty","keys":[[0,2,0,0],[8,6,0,0]]}
        ]),
    )
}

#[test]
fn shared_actions_match_independent_bindings_and_survive_source_drop() {
    let cache = checked(world_fixture());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pose.json");
    let file = once(&cache);
    fs::write(&path, &file).unwrap();
    let rows = [descriptor(&path, &file), descriptor(&path, &file)];
    let masks = [
        vec![true, false, false, false],
        vec![false, true, false, false],
    ];
    let mut owner = Cache::new(1 << 20);
    let make = || select_for_ground(&cache, 3, 0, &base(&cache, false)).unwrap();
    let (mut a, mut b, mut left, mut right) = (make(), make(), make(), make());
    let expected = [8, 8];
    for mesh in [&mut left, &mut right] {
        assert_eq!(
            ground_player(mesh)
                .bind_gestures(&cache, &[&file, &file], &[&masks[0], &masks[1]])
                .unwrap(),
            expected
        );
    }
    assert_eq!(
        a.install_overlays_cached(&cache, &rows, &masks, &mut owner)
            .unwrap(),
        expected
    );
    assert_eq!(
        b.install_overlays_cached(&cache, &rows, &masks, &mut owner)
            .unwrap(),
        expected
    );
    assert_eq!((owner.stats().prepares, owner.stats().hits), (2, 2));
    fs::remove_file(&path).unwrap();
    let before = owner.stats();
    for i in 0..100 {
        assert_eq!(b.install_overlays_from(&a).unwrap(), expected);
        let x = (0, i % 9, 0.25);
        let y = (1, (i + 3) % 9, 0.75);
        a.sample_gesture(i, 0.5, WALK, x).unwrap();
        left.sample_gesture(i, 0.5, WALK, x).unwrap();
        b.sample_gesture(i + 4, 0.25, WALK, y).unwrap();
        right.sample_gesture(i + 4, 0.25, WALK, y).unwrap();
        for (m, reference) in [(&a, &left), (&b, &right)] {
            assert_eq!(m.positions().unwrap(), reference.positions().unwrap());
            assert_eq!(m.overlay_phase(), reference.overlay_phase());
            for n in 0..4 {
                assert_eq!(
                    m.joint_in_mesh(n).unwrap().to_cols(),
                    reference.joint_in_mesh(n).unwrap().to_cols()
                );
            }
        }
    }
    assert_eq!(before, owner.stats());
    drop(a);
    assert_eq!(owner.clear_unused(), 0);
    b.sample_gesture(201, 0., WALK, (0, 3, 0.5)).unwrap();
    drop(b);
    assert_eq!(owner.clear_unused(), 2);
    assert_eq!(owner.stats().bytes, 0);
}

#[test]
fn identity_covers_role_fade_mask_and_order_even_when_input_bytes_match() {
    let cache = checked(world_fixture());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pose.json");
    let file = once(&cache);
    fs::write(&path, &file).unwrap();
    let roles = [
        OverlayRole::Gesture(None),
        OverlayRole::Hands,
        OverlayRole::Action {
            hands: None,
            base: HandBase::Idle,
        },
        OverlayRole::Action {
            hands: None,
            base: HandBase::Motion,
        },
        OverlayRole::Action {
            hands: Some(1),
            base: HandBase::Motion,
        },
    ];
    let mut rows: Vec<_> = roles
        .into_iter()
        .map(|role| OverlayClip {
            role,
            ..descriptor(&path, &file)
        })
        .collect();
    let mut masks = vec![vec![true, false, false, false]; rows.len()];
    let mut owner = Cache::new(1 << 20);
    let mut a = select_for_ground(&cache, 3, 0, &base(&cache, false)).unwrap();
    let mut b = select_for_ground(&cache, 3, 0, &base(&cache, true)).unwrap();
    a.install_overlays_cached(&cache, &rows, &masks, &mut owner)
        .unwrap();
    assert_eq!(owner.stats().entries, 5);
    b.install_overlays_cached(&cache, &rows, &masks, &mut owner)
        .unwrap();
    assert_eq!(owner.stats().entries, 10);
    b.sample_gesture(4, 1., WALK, (1, 1, 0.)).unwrap();
    let pose = b.positions().unwrap().to_vec();
    let revision = b.revision().unwrap();
    let phase = b.overlay_phase();
    assert!(b.install_overlays_from(&a).is_err());
    let mut changed = world_fixture();
    changed.provenance.graph[0] ^= 1;
    let alternate = checked(changed);
    let mut target = select_for_ground(&alternate, 3, 0, &base(&alternate, false)).unwrap();
    let rev = target.revision().unwrap();
    assert!(target.install_overlays_from(&a).is_err());
    assert_eq!(target.revision().unwrap(), rev);
    assert!(
        b.install_overlays_from(&target)
            .unwrap_err()
            .contains("Missing")
    );
    assert_eq!(b.overlay_phase(), phase);
    let other = checked(identity_fixture());
    assert!(
        b.install_overlays_cached(&other, &rows, &masks, &mut owner)
            .is_err()
    );
    assert_eq!(b.revision().unwrap(), revision);
    assert_eq!(b.positions().unwrap(), pose);

    masks[0][1] = true;
    a.install_overlays_cached(&cache, &rows, &masks, &mut owner)
        .unwrap();
    assert_eq!(owner.stats().entries, 11);
    let hold = Hold {
        fade_ticks: 4,
        stance: None,
        level_view: false,
    };
    rows[0].role = OverlayRole::Gesture(Some(hold));
    assert!(
        a.install_overlays_cached(&cache, &rows, &masks, &mut owner)
            .unwrap_err()
            .contains("playback")
    );
    let file = base(&cache, false)[0].clone();
    fs::write(&path, &file).unwrap();
    let start = owner.stats().entries;
    for h in [
        hold,
        Hold {
            fade_ticks: 5,
            ..hold
        },
        Hold {
            stance: Some(RequiredStance::Stand),
            ..hold
        },
        Hold {
            level_view: true,
            ..hold
        },
    ] {
        let looped = OverlayClip {
            role: OverlayRole::Gesture(Some(h)),
            ..descriptor(&path, &file)
        };
        a.install_overlays_cached(&cache, &[looped], &masks[..1], &mut owner)
            .unwrap();
    }
    assert_eq!(owner.stats().entries, start + 4);
}

#[test]
fn failed_reload_keeps_published_pose_and_can_retry() {
    let cache = checked(world_fixture());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pose.json");
    let file = once(&cache);
    fs::write(&path, &file).unwrap();
    let mut rows = [descriptor(&path, &file)];
    let masks = [vec![true, false, false, false]];
    let mut mesh = select_for_ground(&cache, 3, 0, &base(&cache, false)).unwrap();
    let mut owner = Cache::new(1 << 20);
    mesh.install_overlays_cached(&cache, &rows, &masks, &mut owner)
        .unwrap();
    mesh.sample_gesture(3, 0.5, WALK, (0, 4, 0.75)).unwrap();
    let pose = mesh.positions().unwrap().to_vec();
    let rev = mesh.revision().unwrap();
    let phase = mesh.overlay_phase();
    let cost = owner.stats().bytes;
    let staging = owner.stats().staging_peak;
    let mut small = Cache::with_staging(cost - 1, staging);
    assert!(
        mesh.install_overlays_cached(&cache, &rows, &masks, &mut small)
            .is_err()
    );
    assert_eq!(small.stats().bytes, 0);
    assert_eq!(small.stats().prepares, 1);
    // Fitting the retained pose is independent of being able to decode it.
    let mut transient = Cache::with_staging(cost, staging - 1);
    assert!(
        mesh.install_overlays_cached(&cache, &rows, &masks, &mut transient)
            .unwrap_err()
            .contains("staging")
    );
    assert_eq!(transient.stats().prepares, 0);
    assert_eq!(transient.stats().bytes, 0);
    let mut broken = file.clone();
    broken[0] ^= 1;
    fs::write(&path, &broken).unwrap();
    assert!(
        mesh.install_overlays_cached(&cache, &rows, &masks, &mut owner)
            .unwrap_err()
            .contains("SHA-256")
    );
    fs::write(&path, &file).unwrap();
    let bin = dir.path().join("pose.bin");
    fs::write(&bin, &file).unwrap();
    rows[0].file.path = bin;
    assert!(
        mesh.install_overlays_cached(&cache, &rows, &masks, &mut owner)
            .unwrap_err()
            .contains("encoding")
    );
    rows[0].file.path = dir.path().join("missing");
    assert!(
        mesh.install_overlays_cached(&cache, &rows, &masks, &mut owner)
            .is_err()
    );
    rows[0].file.path = path.clone();
    assert!(
        mesh.install_overlays_cached(&cache, &rows, &[vec![true; 4]], &mut owner)
            .is_err()
    );
    assert_eq!(mesh.positions().unwrap(), pose);
    assert_eq!(mesh.revision().unwrap(), rev);
    assert_eq!(mesh.overlay_phase(), phase);
    mesh.sample_gesture(5, 0.25, WALK, (0, 7, 0.75)).unwrap();
    rows[0].file.sha256 = None;
    mesh.install_overlays_cached(&cache, &rows, &masks, &mut owner)
        .unwrap();
    assert_eq!(owner.stats().hits, 1);
    fs::write(&path, b"{}").unwrap();
    assert!(
        mesh.install_overlays_cached(&cache, &rows, &masks, &mut owner)
            .is_err()
    );
    fs::write(&path, &file).unwrap();
    let mut exact = Cache::with_staging(cost, staging);
    mesh.install_overlays_cached(&cache, &rows, &masks, &mut exact)
        .unwrap();
    assert_eq!(exact.stats().bytes, cost);
    assert_eq!(exact.stats().staging_peak, staging);
}

#[test]
fn identical_packed_hits_still_debit_every_input_byte() {
    let cache = checked(world_fixture());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pose.bin");
    let mut raw = b"RIGACT01".to_vec();
    raw.extend(cache.generation());
    raw.extend(1023u32.to_le_bytes());
    raw.extend(2u16.to_le_bytes());
    raw.extend(0u16.to_le_bytes());
    raw.extend(2048u32.to_le_bytes());
    for node in [0u8, 1] {
        raw.extend([node, 1]);
        raw.extend(1024u16.to_le_bytes());
        for i in 0..1024 {
            raw.extend((i as f32).to_le_bytes());
            raw.extend([0; 36]);
        }
    }
    fs::write(&path, &raw).unwrap();
    let n = crate::character_cpu::bridge::clip::packed::BANK_BYTES / raw.len();
    assert!(n < crate::animation_set::MAX_OVERLAYS);
    let rows: Vec<_> = (0..=n)
        .map(|i| OverlayClip {
            id: format!("alias{i}"),
            ..descriptor(&path, &raw)
        })
        .collect();
    let masks = vec![vec![true, true, false, false]; rows.len()];
    let mut mesh = select_for_ground(&cache, 3, 0, &base(&cache, false)).unwrap();
    let mut owner = Cache::new(1 << 20);
    assert_eq!(
        mesh.install_overlays_cached(&cache, &rows[..n], &masks[..n], &mut owner)
            .unwrap(),
        vec![1023; n]
    );
    assert_eq!(owner.stats().prepares, 1);
    assert_eq!(owner.stats().hits, n as u64 - 1);
    assert!(
        mesh.install_overlays_cached(&cache, &rows, &masks, &mut owner)
            .unwrap_err()
            .contains("file length")
    );
    assert_eq!(owner.stats().prepares, 1);
    mesh.sample_gesture(4, 0., WALK, (n - 1, 2, 0.)).unwrap();
}
