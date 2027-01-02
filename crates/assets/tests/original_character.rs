#![cfg(feature = "import-bundles")]
use native_assets::bundle::character::write_original_character_audit;
use std::path::PathBuf;
#[test]
#[ignore = "Explicit original installation and isolated Agent2 runtime required"]
fn original_character_bounded_repeat_and_source_preservation() {
    let root = PathBuf::from(std::env::var_os("UNTURNED_ORIGINAL_ROOT").expect("Explicit source"));
    let scratch = PathBuf::from(std::env::var_os("TEMP").expect("tools/dev.ps1 -Agent2"));
    let output = PathBuf::from(std::env::var_os("UNTURNED_AGENT_OUTPUTS").unwrap());
    let prefix = std::env::var("UNTURNED_CHARACTER_REPORT_PREFIX")
        .unwrap_or_else(|_| "content-008-character".into());
    assert!(
        !prefix.is_empty() && !prefix.contains(['/', '\\', ':']) && !prefix.ends_with(['.', ' '])
    );
    let first = output.join(format!("{prefix}-v1.json"));
    let second = output.join(format!("{prefix}-v2.json"));
    let a = write_original_character_audit(&root, &scratch, &first).unwrap();
    let b = write_original_character_audit(&root, &scratch, &second).unwrap();
    assert!(a.sources_verified_unchanged && b.sources_verified_unchanged);
    assert_eq!(a.skins.len(), 2);
    assert_eq!(a.clips.len(), 2);
    assert_eq!(a.nodes.len(), 30);
    for (skin, vertices) in a.skins.iter().zip([464, 188]) {
        assert_eq!(skin.bone_palette.len(), 16);
        let evidence = skin
            .evidence
            .as_ref()
            .expect("Original numeric skin evidence");
        assert_eq!(evidence.vertex_count, Some(vertices));
        assert_eq!(evidence.bind_pose_count, Some(16));
        assert_eq!(evidence.skin_record_count, Some(vertices));
        assert_eq!(
            evidence.status,
            native_assets::bundle::character::skin::SkinStatus::Unsupported
        );
        assert!(skin.blocker.is_none());
        assert_eq!(evidence.statistics.invalid_bone_indices, 0);
        assert_eq!(evidence.statistics.invalid_weight_values, 0);
        assert!(skin.root_bone.is_none());
        assert!(skin.root_bone_status.starts_with("unavailable:"));
    }
    assert_eq!(a.skins[0].bone_palette, a.skins[1].bone_palette);
    for clip in &a.clips {
        assert_eq!(clip.observed_name_matches, Some(true));
        let evidence = clip.evidence.as_ref().expect("Original animation metadata");
        assert_eq!(evidence.sample_rate.value, Some(30.));
        assert_eq!(evidence.length_seconds, Some(1.));
        assert_eq!(evidence.compressed.value, Some(false));
        assert!(!evidence.decoded_animation);
        assert!(clip.blocker.is_none());
    }
    assert_eq!(
        std::fs::read(first).unwrap(),
        std::fs::read(second).unwrap()
    );
    eprintln!(
        "Original character: {}nodes/{}meshes/{}clips, blockers={:?}",
        a.nodes.len(),
        a.skins.len(),
        a.clips.len(),
        a.blockers
    );
}
