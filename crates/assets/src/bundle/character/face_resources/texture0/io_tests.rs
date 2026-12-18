use super::super::fixtures as chains;
use super::*;
use sha2::{Digest, Sha256};
use std::{fs, io::Write};

fn formatted() -> [String; 2] {
    super::super::REQUEST_KEYS.map(|k| format!("Assets/Test/{k}"))
}
fn collection(entries: &[chains::Entry<'_>]) -> AssetCollection {
    chains::collection(vec![(
        "root.assets",
        chains::file(
            &[
                (142, 1, chains::bundle(entries).0),
                (28, 2, vec![1, 2]),
                (21, 3, vec![3, 4]),
            ],
            &[],
        ),
    )])
}
#[test]
fn chain_refusals_precede_selected_texture_stage() {
    let keys = formatted();
    let folded = keys[0].to_ascii_lowercase();
    let cases = [
        vec![],
        vec![chains::Entry::new(&keys[0], 0, 0)],
        vec![chains::Entry::new(&keys[0], -1, 2)],
        vec![chains::Entry::new(&keys[0], 0, 3)],
        vec![chains::Entry::new(&keys[0], 0, 99)],
        vec![chains::Entry::new(&keys[0], 1, 2)],
        vec![
            chains::Entry::new(&keys[0], 0, 2),
            chains::Entry::new(&keys[0], 0, 2),
        ],
        vec![
            chains::Entry::new(&keys[0], 0, 2),
            chains::Entry::new(&folded, 0, 2),
        ],
        vec![chains::Entry {
            preload_index: 1,
            preload_size: 1,
            ..chains::Entry::new(&keys[0], 0, 2)
        }],
    ];
    for entries in cases {
        let c = collection(&entries);
        let inspection = super::super::inspect(&c, &keys).unwrap();
        let mut texture_stage_calls = 0;
        if select(&c, &inspection.requests, false).is_ok() {
            texture_stage_calls += 1;
        }
        assert_eq!(texture_stage_calls, 0);
    }
    let c = collection(&[chains::Entry::new(&keys[0], 0, 2)]);
    let mut inspection = super::super::inspect(&c, &keys).unwrap();
    assert!(select(&c, &inspection.requests, false).is_ok());
    assert!(select(&c, &inspection.requests, true).is_err()); // Synthetic input never passes original pins.
    inspection.requests[0]
        .target
        .as_mut()
        .unwrap()
        .object_sha256 = "0".repeat(64);
    assert!(
        select(&c, &inspection.requests, false)
            .unwrap_err_text()
            .contains("identity")
    );
}
#[test]
fn ambiguous_serialized_names_cannot_enter_reference_index_for_texture0() {
    for names in [
        ["a/shared.assets", "b/SHARED.ASSETS"],
        ["b/SHARED.ASSETS", "a/shared.assets"],
    ] {
        let files = names.map(|name| unity_rs_core::loader::LoadedSerializedFile {
            path: name.into(),
            file: chains::file(&[(28, 2, vec![1, 2])], &[]),
        });
        let mut index_calls = 0;
        if super::super::source::admit_names(
            &files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
        )
        .is_ok()
        {
            index_calls += 1;
            let mut c = AssetCollection::from_loaded_parts(files.into(), Vec::new());
            c.rebuild_reference_index(Default::default()).unwrap();
        }
        assert_eq!(index_calls, 0);
    }
}
trait ErrText {
    fn unwrap_err_text(self) -> String;
}
impl<T> ErrText for Result<T, String> {
    fn unwrap_err_text(self) -> String {
        self.err().expect("refusal")
    }
}

#[test]
fn current_fingerprint_cannot_be_substituted_after_source_change() {
    let owner = tempfile::tempdir().unwrap();
    let root = source_io::plain_directory(owner.path()).unwrap();
    let scratch = tempfile::tempdir().unwrap();
    fs::create_dir(root.join("Bundles")).unwrap();
    fs::write(root.join("Bundles/MasterBundle.dat"), b"known").unwrap();
    let expected =
        source_io::fingerprint(&root, "Bundles/MasterBundle.dat", super::super::MAX_CONFIG)
            .unwrap();
    fs::write(root.join("Bundles/MasterBundle.dat"), b"other").unwrap();
    assert!(super::super::verified_config(&root, &expected).is_err());
    let nested = root.join("scratch");
    fs::create_dir(&nested).unwrap();
    assert!(audit_original_face0_texture0_metadata(&root, &nested).is_err());
    assert!(read_original_face0_texture0(&root, &nested).is_err());
    assert!(
        write_original_face0_texture0_metadata(&root, scratch.path(), &root.join("inside.json"))
            .is_err()
    );
}
#[test]
fn report_publication_is_bounded_create_new_without_partial() {
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let path = output.path().join("report.json");
    let large = vec![0u8; 128 * 1024];
    assert!(source_io::save_json_new(&large, root.path(), &path, 128 * 1024).is_err());
    assert!(!path.exists());
    assert_eq!(fs::read_dir(output.path()).unwrap().count(), 0);
    source_io::save_json_new(&"small", root.path(), &path, 128 * 1024).unwrap();
    assert!(source_io::save_json_new(&"replace", root.path(), &path, 128 * 1024).is_err());
}

#[test]
#[ignore = "Explicit fresh metadata then TWO admitted pixel imports; pixels stay own D only"]
fn original_texture0_repeat() {
    assert_eq!(std::env::var("UNTURNED_TEXTURE0_ORIGINAL").unwrap(), "1");
    let root = source_io::plain_directory(Path::new(
        &std::env::var_os("UNTURNED_TEXTURE0_INSTALLATION").unwrap(),
    ))
    .unwrap();
    let output = source_io::plain_directory(Path::new(
        &std::env::var_os("UNTURNED_AGENT_OUTPUTS").unwrap(),
    ))
    .unwrap();
    let scratch = tempfile::tempdir_in(std::env::var_os("UNTURNED_AGENT_CACHE").unwrap()).unwrap();
    let prefix = std::env::var("UNTURNED_TEXTURE0_PREFIX").unwrap();
    assert!(
        prefix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    );
    let before = [
        source_io::fingerprint(&root, "Bundles/MasterBundle.dat", super::super::MAX_CONFIG)
            .unwrap(),
        source_io::fingerprint(&root, "Bundles/core.masterbundle", super::super::MAX_CORE).unwrap(),
    ];
    let meta = write_original_face0_texture0_metadata(
        &root,
        scratch.path(),
        &output.join(format!("{prefix}-metadata.json")),
    )
    .unwrap();
    assert_eq!(meta.report.pixel_status, "PixelNotAttempted");
    let a = read_original_face0_texture0(&root, scratch.path()).unwrap();
    let first_hash = format!("{:x}", Sha256::digest(a.rgba8()));
    source_io::save_json_new(
        a.report(),
        &root,
        &output.join(format!("{prefix}-a.json")),
        128 * 1024,
    )
    .unwrap();
    let b = read_original_face0_texture0(&root, scratch.path()).unwrap();
    assert_eq!((a.width(), a.height()), (b.width(), b.height()));
    assert_eq!(first_hash, format!("{:x}", Sha256::digest(b.rgba8())));
    assert_eq!(first_hash, format!("{:x}", Sha256::digest(a.rgba8())));
    assert_eq!(
        serde_json::to_value(&meta.report.raw).unwrap(),
        serde_json::to_value(&a.report().raw).unwrap()
    );
    source_io::save_json_new(
        b.report(),
        &root,
        &output.join(format!("{prefix}-b.json")),
        128 * 1024,
    )
    .unwrap();
    let report_bytes = fs::read(output.join(format!("{prefix}-a.json"))).unwrap();
    assert_eq!(
        report_bytes,
        fs::read(output.join(format!("{prefix}-b.json"))).unwrap()
    );
    let mut rgba = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output.join(format!("{prefix}-mip0.rgba8")))
        .unwrap();
    rgba.write_all(a.rgba8()).unwrap();
    drop(rgba);
    drop(b);
    assert_eq!(first_hash, format!("{:x}", Sha256::digest(a.rgba8())));
    for (expected, limit) in before
        .iter()
        .zip([super::super::MAX_CONFIG, super::super::MAX_CORE])
    {
        let after = source_io::fingerprint(&root, &expected.path, limit).unwrap();
        assert_eq!(expected.bytes, after.bytes);
        assert_eq!(expected.sha256, after.sha256);
    }
    println!(
        "CONTENT016 ORIGINAL PIXELS PASS dimensions={}x{},rgba_bytes={},rgba_sha256={},report_bytes={},report_sha256={:x}",
        a.width(),
        a.height(),
        a.rgba8().len(),
        first_hash,
        report_bytes.len(),
        Sha256::digest(report_bytes)
    );
}
