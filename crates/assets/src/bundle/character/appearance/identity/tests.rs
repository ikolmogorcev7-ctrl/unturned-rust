use super::*;
use crate::bundle::character::appearance::fixtures;
use std::{
    cell::Cell,
    io,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use unity_rs_core::{material::read_material, source::Source};

fn one(class: i32, path: i64, payload: &[u8]) -> BundleReader {
    fixtures::bundle(vec![(
        "resources.assets".into(),
        fixtures::file(class, path, payload),
    )])
}
fn material_bundle() -> BundleReader {
    one(
        21,
        11,
        &fixtures::material(&fixtures::MaterialSpec::default()).0,
    )
}

#[test]
fn public_saved_prefix_reader_runs_only_after_full_context_and_source_hash_gate() {
    let bundle = material_bundle();
    let file = &bundle.collection.serialized_files()[0].file;
    let expected = fixtures::identity(file, 0, "resources.assets");
    let calls = Cell::new(0);
    let mut r = IdentityReader::new(&bundle).unwrap();
    let (evidence, material) = r
        .read((0, 11), 21, Some(&expected), |file, index| {
            calls.set(calls.get() + 1);
            read_material(file, index, fixtures::material_limits())
                .map_err(|e| AppearanceError::Invalid(e.to_string()))
        })
        .unwrap();
    assert_eq!(calls.get(), 1);
    assert_eq!(evidence.identity(), &expected);
    assert_eq!(material.name, "HandwrittenMaterial");
    assert_eq!(r.counters().material_reader_calls, 1);
    assert_eq!(r.counters().hashed_object_bytes, expected.object_bytes);
    assert_eq!(evidence.context().serialized_type_class_id, 21);
    assert!(evidence.context().old_type_hash.is_some());
    assert!(!evidence.context().type_tree_enabled);
    assert!(!evidence.context().type_tree_present);
}

#[test]
fn wrong_expected_sha_size_and_class_never_reach_reader_callback() {
    for changed in 0..3 {
        let bundle = material_bundle();
        let mut expected = fixtures::identity(
            &bundle.collection.serialized_files()[0].file,
            0,
            "resources.assets",
        );
        match changed {
            0 => expected.object_sha256 = "f".repeat(64),
            1 => expected.object_bytes += 1,
            _ => expected.class_id = 28,
        }
        let calls = Cell::new(0);
        let mut r = IdentityReader::new(&bundle).unwrap();
        let result = r.read((0, 11), 21, Some(&expected), |_, _| {
            calls.set(calls.get() + 1);
            Ok(())
        });
        assert!(matches!(result, Err(AppearanceError::Invalid(_))));
        assert_eq!(calls.get(), 0);
        if changed != 0 {
            assert_eq!(r.counters().hashed_object_bytes, 0);
        }
    }
}

#[test]
fn context_version_endian_platform_class_script_and_missing_typehash_stop_before_hash() {
    for changed in 0..9 {
        let mut file = fixtures::file(21, 11, b"not read");
        match changed {
            0 => file.unity_version.full_version = "2022.3.61f1".into(),
            1 => file.header.endianness = 1,
            2 => file.target_platform = 18,
            3 => file.types[0].class_id = 48,
            4 => file.types[0].script_type_index = 0,
            5 => file.types[0].script_id = Some([0; 16]),
            6 => file.types[0].old_type_hash = None,
            7 => file.type_tree_enabled = true,
            _ => file.objects[0].byte_start = u64::MAX,
        }
        let bundle = fixtures::bundle(vec![("resources.assets".into(), file)]);
        let calls = Cell::new(0);
        let mut r = IdentityReader::new(&bundle).unwrap();
        let result = r.read((0, 11), 21, None, |_, _| {
            calls.set(calls.get() + 1);
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(calls.get(), 0);
        assert_eq!(r.counters().hashed_object_bytes, 0);
    }
}

#[test]
fn stripped_type_flag_is_preserved_as_saved_prefix_metadata_not_full_layout_proof() {
    let mut file = fixtures::file(21, 11, b"identity only");
    file.types[0].is_stripped_type = true;
    let bundle = fixtures::bundle(vec![("resources.assets".into(), file)]);
    let mut r = IdentityReader::new(&bundle).unwrap();
    let evidence = r.object((0, 11), 21, None).unwrap();
    assert!(evidence.context().is_stripped_type);
}

#[test]
fn scoped_positive_and_negative_pathids_and_external_aliases_keep_full_identity() {
    let local = fixtures::scoped_file(
        &[(21, -7, vec![1, 2, 3])],
        &["library/globalgamemanagers.assets"],
    );
    let external = fixtures::file(21, -7, &[4, 5, 6]);
    let bundle = fixtures::bundle(vec![
        ("resources.assets".into(), local),
        ("globalgamemanagers.assets".into(), external),
    ]);
    let mut r = IdentityReader::new(&bundle).unwrap();
    let a = r.resolve(0, fixtures::ptr(0, -7), 21).unwrap();
    let b = r.resolve(0, fixtures::ptr(1, -7), 21).unwrap();
    let alias = r.resolve(1, fixtures::ptr(0, -7), 21).unwrap();
    assert_eq!(a.status, ReferenceStatus::Resolved);
    assert_eq!(a.raw.path_id, -7);
    assert_eq!(a.identity().unwrap().serialized_file, "resources.assets");
    assert_eq!(
        b.identity().unwrap().serialized_file,
        "globalgamemanagers.assets"
    );
    assert_ne!(a.identity(), b.identity());
    assert_eq!(b.target, alias.target);
    assert_eq!(r.counters().unique_materials, 2);
    assert_eq!(r.counters().hashed_object_bytes, 6);
    assert_eq!(r.counters().alias_hits, 1);
}

#[test]
fn cached_aliases_must_still_match_every_expected_identity_field() {
    let bundle = material_bundle();
    let mut r = IdentityReader::new(&bundle).unwrap();
    let first = r.object((0, 11), 21, None).unwrap();
    let before = r.counters().hashed_object_bytes;
    let again = r.bind(first.identity()).unwrap();
    assert_eq!(first, again);
    assert_eq!(r.counters().hashed_object_bytes, before);
    let mut conflict = first.identity().clone();
    conflict.object_sha256 = "f".repeat(64);
    let calls = Cell::new(0);
    assert!(matches!(
        r.read((0, 11), 21, Some(&conflict), |_, _| {
            calls.set(calls.get() + 1);
            Ok(())
        }),
        Err(AppearanceError::Invalid(_))
    ));
    assert_eq!(calls.get(), 0);
    assert_eq!(r.counters().hashed_object_bytes, before);
    conflict = first.identity().clone();
    conflict.object_bytes += 1;
    assert!(r.bind(&conflict).is_err());
    assert_eq!(r.counters().unique_materials, 1);
}

#[test]
fn authored_null_missing_negative_fileid_and_wrong_class_are_distinct_without_hashes() {
    let file = fixtures::scoped_file(&[(28, -7, vec![0; 4]), (21, 3, vec![1; 4])], &[]);
    let bundle = fixtures::bundle(vec![("resources.assets".into(), file)]);
    let mut r = IdentityReader::new(&bundle).unwrap();
    for (file, path, status) in [
        (0, 0, ReferenceStatus::AuthoredNull),
        (-1, -7, ReferenceStatus::InvalidReference),
        (1, -7, ReferenceStatus::UnresolvedExternal),
        (0, 999, ReferenceStatus::UnresolvedReference),
        (0, 3, ReferenceStatus::WrongClass),
    ] {
        let reference = r.resolve(0, fixtures::ptr(file, path), 28).unwrap();
        assert_eq!(reference.status, status);
        assert_eq!(reference.raw.path_id, path);
        assert!(reference.target.is_none());
        if status == ReferenceStatus::WrongClass {
            assert_eq!(reference.observed_class, Some(21));
        }
    }
    assert_eq!(r.counters().hashed_object_bytes, 0);
    assert_eq!(r.counters().reader_calls, 0);
}

#[test]
fn missing_external_source_is_not_opened_and_unknown_target_context_is_visible() {
    let file = fixtures::scoped_file(&[(21, 11, vec![1; 4])], &["never-open/unknown.assets"]);
    let bundle = fixtures::bundle(vec![("resources.assets".into(), file)]);
    let mut r = IdentityReader::new(&bundle).unwrap();
    assert_eq!(
        r.resolve(0, fixtures::ptr(1, 7), 28).unwrap().status,
        ReferenceStatus::UnresolvedExternal
    );
    assert_eq!(r.counters().hashed_object_bytes, 0);
    let mut file = fixtures::file(28, 7, b"not pixels");
    file.target_platform = 18;
    let bundle = fixtures::bundle(vec![("resources.assets".into(), file)]);
    let mut r = IdentityReader::new(&bundle).unwrap();
    assert_eq!(
        r.resolve(0, fixtures::ptr(0, 7), 28).unwrap().status,
        ReferenceStatus::UnsupportedContext
    );
    assert_eq!(r.counters().hashed_object_bytes, 0);
}

#[test]
fn duplicate_scoped_headers_and_duplicate_or_unauthorized_source_files_do_not_choose_first() {
    let mut file = fixtures::file(21, 11, b"data");
    file.objects.push(file.objects[0].clone());
    let bundle = fixtures::bundle(vec![("resources.assets".into(), file)]);
    let mut r = IdentityReader::new(&bundle).unwrap();
    assert_eq!(
        r.resolve(0, fixtures::ptr(0, 11), 21).unwrap().status,
        ReferenceStatus::AmbiguousReference
    );
    assert_eq!(r.counters().hashed_object_bytes, 0);
    let bundle = fixtures::bundle(vec![
        ("resources.assets".into(), fixtures::file(21, 11, b"a")),
        ("resources.assets".into(), fixtures::file(21, 11, b"b")),
    ]);
    assert!(matches!(
        IdentityReader::new(&bundle),
        Err(AppearanceError::Invalid(_))
    ));
    let bundle = fixtures::bundle(vec![(
        "outside.assets".into(),
        fixtures::file(21, 11, b"a"),
    )]);
    assert!(matches!(
        IdentityReader::new(&bundle),
        Err(AppearanceError::Unsupported(_))
    ));
}

#[test]
fn inventory_reordering_does_not_change_source_object_evidence_or_reference_meaning() {
    let run = |reversed: bool| {
        let a = fixtures::scoped_file(&[(21, 11, vec![1; 4])], &["globalgamemanagers.assets"]);
        let b = fixtures::file(28, -9, b"texture OBJECT bytes only");
        let mut files = vec![
            ("resources.assets".into(), a),
            ("globalgamemanagers.assets".into(), b),
        ];
        if reversed {
            files.swap(0, 1);
        }
        let bundle = fixtures::bundle(files);
        let mut r = IdentityReader::new(&bundle).unwrap();
        r.resolve(usize::from(reversed), fixtures::ptr(1, -9), 28)
            .unwrap()
    };
    let a = run(false);
    let b = run(true);
    assert_eq!(a, b);
    assert_ne!(a.key(), b.key());
    assert_eq!(
        serde_json::to_vec(&a).unwrap(),
        serde_json::to_vec(&b).unwrap()
    );
}

#[test]
fn class_byte_total_hash_material_bytes_and_unique_caps_precede_hash_or_callback() {
    for (class, over) in [
        (21, 256 * 1024 + 1),
        (48, 4 * MIB + 1),
        (28, 16 * MIB + 1),
        (137, 64 * 1024 + 1),
    ] {
        let mut file = fixtures::file(class, 11, b"unread");
        file.objects[0].byte_size = over;
        let bundle = fixtures::bundle(vec![("resources.assets".into(), file)]);
        let mut r = IdentityReader::new(&bundle).unwrap();
        assert!(matches!(
            r.object((0, 11), class, None),
            Err(AppearanceError::Budget(_))
        ));
        assert_eq!(r.counters().hashed_object_bytes, 0);
    }
    for material in [false, true] {
        let bundle = material_bundle();
        let mut r = IdentityReader::new(&bundle).unwrap();
        if material {
            r.reserved_material_hash = MAX_MATERIAL_HASH;
        } else {
            r.reserved_hash = MAX_HASH;
        }
        let calls = Cell::new(0);
        assert!(matches!(
            r.read((0, 11), 21, None, |_, _| {
                calls.set(1);
                Ok(())
            }),
            Err(AppearanceError::Budget(_))
        ));
        assert_eq!(calls.get(), 0);
        assert_eq!(r.counters().hashed_object_bytes, 0);
    }
    for (class, cap) in [(21, 8), (28, 32), (48, 8), (137, 2)] {
        let objects = (1..=cap + 1)
            .map(|i| (class, i, vec![7; 4]))
            .collect::<Vec<_>>();
        let bundle = fixtures::bundle(vec![(
            "resources.assets".into(),
            fixtures::scoped_file(&objects, &[]),
        )]);
        let mut r = IdentityReader::new(&bundle).unwrap();
        for i in 1..=cap {
            r.object((0, i), class, None).unwrap();
        }
        let before = r.counters().hashed_object_bytes;
        assert!(matches!(
            r.object((0, cap + 1), class, None),
            Err(AppearanceError::Budget(_))
        ));
        assert_eq!(r.counters().hashed_object_bytes, before);
    }
}

#[test]
fn texture_null_and_alias_occurrences_count_separately_and_no_numeric_reader_is_available() {
    let bundle = one(28, 9, b"texture OBJECT, not external encoded pixels");
    let mut r = IdentityReader::new(&bundle).unwrap();
    for _ in 0..64 {
        assert_eq!(
            r.resolve(0, fixtures::ptr(0, 0), 28).unwrap().status,
            ReferenceStatus::AuthoredNull
        );
    }
    assert!(matches!(
        r.resolve(0, fixtures::ptr(0, 9), 28),
        Err(AppearanceError::Budget(_))
    ));
    assert_eq!(r.counters().texture_reference_calls, 64);
    assert_eq!(r.counters().unique_textures, 0);
    assert_eq!(r.counters().hashed_object_bytes, 0);
    let mut r = IdentityReader::new(&bundle).unwrap();
    let calls = Cell::new(0);
    for class in [28, 48, 43] {
        assert!(matches!(
            r.read((0, 9), class, None, |_, _| {
                calls.set(calls.get() + 1);
                Ok(())
            }),
            Err(AppearanceError::Unsupported(_))
        ));
    }
    assert_eq!(calls.get(), 0);
    assert_eq!(r.counters().reader_calls, 0);
}

struct Counted {
    bytes: Vec<u8>,
    maximum: Arc<AtomicUsize>,
}
impl Source for Counted {
    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }
    fn read_exact_at(&self, offset: u64, output: &mut [u8]) -> io::Result<()> {
        self.maximum.fetch_max(output.len(), Ordering::Relaxed);
        let start = usize::try_from(offset).map_err(|_| io::Error::other("Test offset"))?;
        let end = start
            .checked_add(output.len())
            .ok_or_else(|| io::Error::other("Test end"))?;
        let bytes = self
            .bytes
            .get(start..end)
            .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "Test source bounds"))?;
        output.copy_from_slice(bytes);
        Ok(())
    }
}
#[test]
fn source_region_hash_is_streamed_in_at_most64k_chunks_without_payload_copy() {
    let bytes = vec![0xa7; 3 * 65536 + 17];
    let expected = format!("{:x}", Sha256::digest(&bytes));
    let length = bytes.len() as u64;
    let maximum = Arc::new(AtomicUsize::new(0));
    let source = Counted {
        bytes,
        maximum: maximum.clone(),
    };
    let region = Region::new(Arc::new(source), 0, length).unwrap();
    let mut counters = IdentityCounters::default();
    assert_eq!(hash_region(&region, 48, &mut counters).unwrap(), expected);
    assert!(maximum.load(Ordering::Relaxed) <= 65536);
    assert_eq!(counters.hashed_object_bytes, length);
    assert_eq!(counters.material_hashed_object_bytes, 0);
    assert_eq!(counters.reader_calls, 0);
}
