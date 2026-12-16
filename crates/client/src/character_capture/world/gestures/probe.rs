//! Optional end-to-end comparison using a local pinned descriptor.
//! Recheck membership by walking each skin influence up to a selected root.
use super::super::{Args, character_cpu, inputs::Inputs};
use super::*;
use clap::Parser;
use glam::Vec3;
use native_assets::cache::character::SkinInput;

fn affected(skin: &SkinInput, parents: &[Option<u32>], roots: &[u8]) -> Vec<bool> {
    let n = usize::from(skin.influence_dimension);
    skin.palette_slots
        .chunks_exact(n)
        .zip(skin.weight_bits.chunks_exact(n))
        .map(|(ids, weights)| {
            ids.iter().zip(weights).any(|(&id, &bits)| {
                if f32::from_bits(bits) == 0. {
                    return false;
                }
                let mut cursor = Some(skin.palette_nodes[id as usize]);
                while let Some(node) = cursor {
                    if roots.contains(&(node as u8)) {
                        return true;
                    }
                    cursor = parents[node as usize];
                }
                false
            })
        })
        .collect()
}

fn movement(a: &[[f32; 3]], b: &[[f32; 3]], selected: &[bool]) -> f32 {
    a.iter()
        .zip(b)
        .zip(selected)
        .filter(|(_, s)| **s)
        .map(|((a, b), _)| Vec3::from_array(*a).distance(Vec3::from_array(*b)))
        .fold(0., f32::max)
}

#[test]
#[ignore = "requires a pinned two-gesture ground preview with wave active at tick 30"]
fn compare_with_uninterrupted_gait() {
    let path = std::env::var("UNTURNED_GROUND_PREVIEW").unwrap();
    let key = std::env::var("UNTURNED_GROUND_SHA256").unwrap();
    let args = Args::try_parse_from([
        "client",
        "--character-live",
        "--player-view",
        "right",
        "--character-preview",
        &path,
        "--character-preview-sha256",
        &key,
    ])
    .unwrap();
    let input = Inputs::resolve(&args).unwrap();
    let cache = character_cpu::load(&input.positions, Some(input.generation)).unwrap();
    let (files, roots) = input.gestures.unwrap();
    let specs = legacy(files, roots);
    let parents: Vec<_> = cache.data().nodes.iter().map(|n| n.parent).collect();
    let clips = input.ground.unwrap();
    for (ordinal, skin) in cache.data().skins.iter().enumerate() {
        let masks = [
            affected(skin, &parents, &roots),
            affected(skin, &parents, &roots[1..2]),
        ];
        for mask in &masks {
            assert!(mask.contains(&true) && mask.contains(&false));
        }
        let create = || character_cpu::prepare_ground(&cache, input.root, ordinal, &clips).unwrap();
        let mut plain = create();
        let mut layered = create();
        let mut controls =
            PoseControls::prepare(&cache, &mut layered, &specs, None, &[], &[]).unwrap();
        assert!(controls.layer.duration(WAVE) > 30);
        for slot in [1, 2] {
            let mut weights = [0.; 7];
            weights[slot] = 1.;
            controls.layer.reset();
            controls.press(KeyCode::KeyG, 0).unwrap();
            let end = 30 + u64::from(controls.layer.duration(SALUTE));
            assert!(end <= 3600);
            let mut jump = 0.;
            let mut normal = 0.;
            let mut changed = [false; 2];
            for eighth in (0..=end * 8 + 4)
                .step_by(4)
                .chain([239, 241, end * 8 - 1, end * 8 + 1])
                .collect::<std::collections::BTreeSet<_>>()
            {
                let t = eighth.div_ceil(8);
                let a = if eighth % 8 == 0 {
                    1.
                } else {
                    (eighth % 8) as f32 / 8.
                };
                plain.sample_ground(t, a, weights).unwrap();
                if eighth == 240 {
                    let before = layered.positions().unwrap().to_vec();
                    controls.sample(&mut layered, t, a, weights, false).unwrap();
                    normal = movement(&before, layered.positions().unwrap(), &masks[SALUTE]);
                    controls.press(KeyCode::KeyJ, 30).unwrap();
                    controls.sample(&mut layered, t, a, weights, false).unwrap();
                    jump = movement(&before, layered.positions().unwrap(), &masks[SALUTE]);
                }
                if eighth == 248 {
                    controls.layer.stop(WAVE, 31).unwrap();
                }
                controls.sample(&mut layered, t, a, weights, false).unwrap();
                let base = plain.positions().unwrap();
                let pose = layered.positions().unwrap();
                if eighth > end * 8 {
                    assert_eq!(base, pose);
                    continue;
                }
                let id = if eighth < 240 { WAVE } else { SALUTE };
                for ((p, q), &enabled) in base.iter().zip(pose).zip(&masks[id]) {
                    if enabled {
                        changed[id] |= p != q;
                    } else {
                        assert_eq!(p, q, "unselected vertex at eighth {eighth}");
                    }
                }
            }
            assert_eq!(changed, [true, true]);
            println!(
                "gesture_probe {}",
                serde_json::json!({
                    "mesh":ordinal,"ground_slot":slot,"switch_m":jump,"uninterrupted_m":normal,
                    "unchanged_vertices":masks.each_ref().map(|m|m.iter().filter(|v|!**v).count())
                })
            );
        }
    }
}
