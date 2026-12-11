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
