use super::fixtures::{Entry, bundle, bundle_with, collection, file, set_i32};
use super::{Outcome, REQUEST_KEYS, inspect, inspect_with, metadata_limits, preload_valid};
use sha2::{Digest, Sha256};
use std::cell::Cell;
use unity_rs_core::serialized::{ContainerMetadataReadLimits, ObjectReference};

fn formatted() -> [String; 2] {
    REQUEST_KEYS.map(|key| format!("Assets/Handwritten/{key}"))
}

fn with_entries(entries: &[Entry<'_>]) -> unity_rs_core::loader::AssetCollection {
    collection(vec![(
        "handwritten.assets",
        file(
            &[
                (142, 41, bundle(entries).0),
                (28, 501, b"opaque synthetic texture A".to_vec()),
                (28, 502, b"opaque synthetic texture B".to_vec()),
                (21, 503, b"opaque wrong class".to_vec()),
            ],
            &[],
        ),
    )])
}

#[test]
fn handwritten_class142_uses_public_reader_and_retains_source_entry_order() {
    let keys = formatted();
    let entries = [
        Entry {
            preload_index: 1,
            preload_size: 0,
            ..Entry::new(&keys[1], -7, 0)
        },
        Entry {
            preload_size: 1,
            ..Entry::new(&keys[0], 0, -501)
        },
    ];
    let preload = [ObjectReference {
        file_id: 0,
        path_id: 501,
    }];
    let payload = bundle_with(&entries, &preload, &["external dependency"]).0;
    let source = file(&[(142, 41, payload)], &[]);
    let metadata = source
        .read_asset_bundle_metadata(0, metadata_limits())
        .unwrap();
    assert_eq!(metadata.object_name, "handwritten bundle");
    assert_eq!(metadata.name, "handwritten core");
    assert_eq!(metadata.preload_table, preload);
    assert_eq!(metadata.dependencies, ["external dependency"]);
    assert_eq!(metadata.container.len(), 2);
    assert_eq!(metadata.container[0].key, keys[1]);
    assert_eq!(metadata.container[0].asset.file_id, -7);
    assert_eq!(metadata.container[0].asset.path_id, 0);
    assert_eq!(metadata.container[0].preload_index, 1);
    assert_eq!(metadata.container[1].key, keys[0]);
    assert_eq!(metadata.container[1].asset.path_id, -501);
    assert_eq!(metadata.container[1].preload_size, 1);
}

#[test]
fn missing_requests_keep_fixed_order_and_do_not_use_basename_or_suffix_aliases() {
    let keys = formatted();
    let source = with_entries(&[
        Entry::new("Texture.png", 0, 501),
        Entry::new("Other/Items/Faces/0/Emission.png", 0, 502),
    ]);
    let inspected = inspect(&source, &keys).unwrap();
    for (index, request) in inspected.requests.iter().enumerate() {
        assert_eq!(request.requested_key, REQUEST_KEYS[index]);
        assert_eq!(request.formatted_key, keys[index]);
        assert_eq!(request.outcome, Outcome::MissingContainer);
        assert!(request.occurrences.is_empty());
        assert!(request.target.is_none());
    }
}

#[test]
fn unique_local_targets_hash_source_bytes_without_texture_decode() {
    let keys = formatted();
    let source = with_entries(&[Entry::new(&keys[0], 0, 501), Entry::new(&keys[1], 0, 502)]);
    let inspected = inspect(&source, &keys).unwrap();
    for (index, payload) in [
        b"opaque synthetic texture A".as_slice(),
        b"opaque synthetic texture B".as_slice(),
    ]
    .into_iter()
    .enumerate()
    {
        let request = &inspected.requests[index];
        assert_eq!(request.outcome, Outcome::UniqueTexture2D);
        let target = request.target.as_ref().unwrap();
        assert_eq!(target.serialized_file, "handwritten.assets");
        assert_eq!(target.class_id, 28);
        assert_eq!(target.path_id, (501 + index).to_string());
        assert_eq!(target.object_bytes, payload.len() as u64);
        assert_eq!(
            target.object_sha256,
            format!("{:x}", Sha256::digest(payload))
        );
        let occurrence = &request.occurrences[0];
        assert_eq!(occurrence.raw_key, keys[index]);
        assert_eq!(occurrence.ordinal, index);
        assert_eq!(occurrence.raw_file_id, 0);
        assert_eq!(occurrence.raw_path_id, (501 + index) as i64);
        assert_eq!(occurrence.class142.class_id, 142);
        assert_eq!(occurrence.class142.path_id, "41");
    }
}

#[test]
fn null_negative_local_external_and_wrong_class_remain_distinct() {
    let keys = formatted();
    for (file_id, path_id, expected) in [
        (0, 0, Outcome::NullReference),
        (1, 0, Outcome::NullReference),
        (-1, 501, Outcome::InvalidNegativeFileId),
        (-1, 0, Outcome::InvalidNegativeFileId),
        (0, 999, Outcome::UnresolvedLocal),
        (1, 501, Outcome::UnresolvedExternal),
        (0, 503, Outcome::WrongClass),
    ] {
        let source = with_entries(&[Entry::new(&keys[0], file_id, path_id)]);
        let inspected = inspect(&source, &keys).unwrap();
        let request = &inspected.requests[0];
        assert_eq!(request.outcome, expected, "PPtr({file_id},{path_id})");
        assert!(request.target.is_none());
        assert_eq!(request.occurrences[0].raw_file_id, file_id);
        assert_eq!(request.occurrences[0].raw_path_id, path_id);
        assert_eq!(request.occurrences[0].outcome, expected);
        assert_eq!(inspected.requests[1].outcome, Outcome::MissingContainer);
    }
}

#[test]
fn admitted_external_portable_alias_resolves_and_container_order_does_not_pick_requests() {
    let keys = formatted();
    for reverse in [false, true] {
        let mut entries = [Entry::new(&keys[0], 1, 701), Entry::new(&keys[1], 0, 502)];
        if reverse {
            entries.reverse();
        }
        let source = collection(vec![
            (
                "root.assets",
                file(
                    &[(142, 41, bundle(&entries).0), (28, 502, vec![1, 2, 3])],
                    &["archive:/other/Textures.Assets"],
                ),
            ),
            (
                "admitted/tExTuReS.aSsEtS",
                file(&[(28, 701, vec![4, 5, 6, 7])], &[]),
            ),
        ]);
        let inspected = inspect(&source, &keys).unwrap();
        assert_eq!(inspected.requests[0].requested_key, REQUEST_KEYS[0]);
        assert_eq!(inspected.requests[1].requested_key, REQUEST_KEYS[1]);
        assert_eq!(inspected.requests[0].outcome, Outcome::UniqueTexture2D);
        let target = inspected.requests[0].target.as_ref().unwrap();
        assert_eq!(target.serialized_file, "admitted/tExTuReS.aSsEtS");
        assert_eq!(target.path_id, "701");
        assert_eq!(target.object_bytes, 4);
        assert_eq!(
            inspected.requests[0].occurrences[0].ordinal,
            usize::from(reverse)
        );
        assert_eq!(inspected.requests[1].outcome, Outcome::UniqueTexture2D);
    }
}

#[test]
fn missing_admitted_external_file_and_missing_external_object_are_unresolved_external() {
    let keys = formatted();
    for include_file in [false, true] {
        let first = file(
            &[(142, 41, bundle(&[Entry::new(&keys[0], 1, 701)]).0)],
            &["external.assets"],
        );
        let mut files = vec![("root.assets", first)];
        if include_file {
            files.push(("external.assets", file(&[(28, 702, vec![0])], &[])));
        }
        let inspected = inspect(&collection(files), &keys).unwrap();
        assert_eq!(inspected.requests[0].outcome, Outcome::UnresolvedExternal);
        assert!(inspected.requests[0].target.is_none());
    }
}

#[test]
fn same_target_different_target_mixed_and_folded_duplicates_never_select_first() {
    let keys = formatted();
    let folded = keys[0].to_ascii_uppercase();
    for (second_key, second_target) in [
        (keys[0].as_str(), 501),
        (keys[0].as_str(), 502),
        (keys[0].as_str(), 0),
        (folded.as_str(), 501),
    ] {
        for reverse in [false, true] {
            let mut entries = [
                Entry::new(&keys[0], 0, 501),
                Entry::new(second_key, 0, second_target),
            ];
            if reverse {
                entries.reverse();
            }
            let inspected = inspect(&with_entries(&entries), &keys).unwrap();
            let request = &inspected.requests[0];
            assert_eq!(request.outcome, Outcome::Duplicate);
            assert!(request.target.is_none());
            assert_eq!(request.occurrences.len(), 2);
            for (ordinal, occurrence) in request.occurrences.iter().enumerate() {
                assert_eq!(occurrence.ordinal, ordinal);
                assert_eq!(occurrence.raw_key, entries[ordinal].key);
                assert_eq!(occurrence.raw_path_id, entries[ordinal].path_id);
            }
        }
    }
}

#[test]
fn duplicates_across_separate_class142_objects_are_retained_before_deduplication() {
    let keys = formatted();
    let payload = bundle(&[Entry::new(&keys[0], 0, 501)]).0;
    let source = collection(vec![(
        "root.assets",
        file(
            &[
                (142, 41, payload.clone()),
                (142, 42, payload),
                (28, 501, vec![8]),
            ],
            &[],
        ),
    )]);
    let inspected = inspect(&source, &keys).unwrap();
    let request = &inspected.requests[0];
    assert_eq!(request.outcome, Outcome::Duplicate);
    assert_eq!(request.occurrences.len(), 2);
    assert_eq!(request.occurrences[0].class142.path_id, "41");
    assert_eq!(request.occurrences[1].class142.path_id, "42");
    assert!(request.target.is_none());
}

#[test]
fn preload_ranges_require_checked_addition_and_membership_even_for_resolved_texture() {
    let keys = formatted();
    assert!(preload_valid(0, 0, 0));
    assert!(preload_valid(1, 0, 1));
    assert!(!preload_valid(usize::MAX, 1, usize::MAX));
    for (index, size) in [(0, 1), (1, 0), (i32::MAX, i32::MAX)] {
        let source = with_entries(&[Entry {
            preload_index: index,
            preload_size: size,
            ..Entry::new(&keys[0], 0, 501)
        }]);
        let inspected = inspect(&source, &keys).unwrap();
        assert_eq!(inspected.requests[0].outcome, Outcome::InvalidPreloadRange);
        assert_eq!(
            inspected.requests[0].occurrences[0].preload_index,
            index as usize
        );
        assert_eq!(
            inspected.requests[0].occurrences[0].preload_size,
            size as usize
        );
        assert!(inspected.requests[0].target.is_none());
    }
}

#[test]
fn negative_preload_fields_are_raw_public_parser_errors() {
    let keys = formatted();
    for (index, size) in [(-1, 0), (0, -1)] {
        let source = with_entries(&[Entry {
            preload_index: index,
            preload_size: size,
            ..Entry::new(&keys[0], 0, 501)
        }]);
        let error = inspect(&source, &keys)
            .err()
            .expect("negative signed preload rejected");
        assert!(error.contains("preload"), "{error}");
    }
}

#[test]
fn raw_declared_transient_counts_and_string_lengths_reject_before_corresponding_decode() {
    let keys = formatted();
    let (payload, offsets) = bundle(&[Entry::new(&keys[0], 0, 501)]);
    let limits = metadata_limits();
    for (offset, value, field) in [
        (
            offsets.preload_count,
            limits.maximum_preload_references + 1,
            "preload table",
        ),
        (
            offsets.container_count,
            limits.maximum_container_entries + 1,
            "container",
        ),
        (
            offsets.dependency_count,
            limits.maximum_dependencies + 1,
            "dependencies",
        ),
        (
            offsets.object_name,
            limits.maximum_string_bytes + 1,
            "m_Name",
        ),
        (
            offsets.keys[0],
            limits.maximum_string_bytes + 1,
            "container key",
        ),
    ] {
        let mut corrupted = payload.clone();
        set_i32(&mut corrupted, offset, value.try_into().unwrap());
        let source = file(&[(142, 41, corrupted)], &[]);
        let error = source
            .read_asset_bundle_metadata(0, limits)
            .unwrap_err()
            .to_string();
        assert!(error.contains(field), "{field}: {error}");
        assert!(error.contains("exceeding limit"), "{field}: {error}");
        // A declared oversized count/length has no matching enormous backing
        // payload. The pinned public reader checks its cap before reserve or
        // string decode; a truncation/EOF error would not prove that ordering.
    }
}

#[test]
fn public_reader_checks_minimum_payload_storage_below_the_count_cap() {
    let keys = formatted();
    let (payload, offsets) = bundle(&[Entry::new(&keys[0], 0, 501)]);
    for (offset, field) in [
        (offsets.preload_count, "preload table"),
        (offsets.container_count, "container"),
        (offsets.dependency_count, "dependencies"),
    ] {
        let mut corrupted = payload.clone();
        set_i32(&mut corrupted, offset, 4096);
        let source = file(&[(142, 41, corrupted)], &[]);
        let error = source
            .read_asset_bundle_metadata(0, metadata_limits())
            .unwrap_err()
            .to_string();
        assert!(error.contains(field), "{field}: {error}");
        assert!(
            error.contains("beyond the bounded payload"),
            "{field}: {error}"
        );
    }
}

#[test]
fn public_transient_limits_accept_exact_counts_and_reject_plus_one() {
    let keys = formatted();
    let entries = [Entry::new(&keys[0], 0, 501), Entry::new(&keys[1], 0, 502)];
    let preload = [ObjectReference {
        file_id: 0,
        path_id: 501,
    }; 2];
    let dependencies = ["dependency one", "dependency two"];
    let (payload, offsets) = bundle_with(&entries, &preload, &dependencies);
    let limits = ContainerMetadataReadLimits {
        maximum_preload_references: 2,
        maximum_container_entries: 2,
        maximum_dependencies: 2,
        ..metadata_limits()
    };
    let source = file(&[(142, 41, payload.clone())], &[]);
    let metadata = source.read_asset_bundle_metadata(0, limits).unwrap();
    assert_eq!(metadata.preload_table.len(), 2);
    assert_eq!(metadata.container.len(), 2);
    assert_eq!(metadata.dependencies.len(), 2);
    for offset in [
        offsets.preload_count,
        offsets.container_count,
        offsets.dependency_count,
    ] {
        let mut corrupted = payload.clone();
        set_i32(&mut corrupted, offset, 3);
        let source = file(&[(142, 41, corrupted)], &[]);
        let error = source
            .read_asset_bundle_metadata(0, limits)
            .unwrap_err()
            .to_string();
        assert!(error.contains("exceeding limit 2"), "{error}");
    }
}

#[test]
fn public_string_limits_count_the_effective_name_copy_and_accept_exact_budget() {
    let keys = formatted();
    let (payload, _) = bundle(&[Entry::new(&keys[0], 0, 501)]);
    let total = "handwritten bundle".len() + 2 * "handwritten core".len() + keys[0].len();
    let exact = ContainerMetadataReadLimits {
        maximum_total_string_bytes: total,
        ..metadata_limits()
    };
    let source = file(&[(142, 41, payload)], &[]);
    source.read_asset_bundle_metadata(0, exact).unwrap();
    let error = source
        .read_asset_bundle_metadata(
            0,
            ContainerMetadataReadLimits {
                maximum_total_string_bytes: total - 1,
                ..exact
            },
        )
        .unwrap_err()
        .to_string();
    assert!(error.contains("string"), "{error}");
    assert!(error.contains("limit"), "{error}");
}

#[test]
fn selected_occurrence_retention_has_an_exact_limit_and_plus_one_is_not_truncation() {
    let keys = formatted();
    let mut entries = vec![Entry::new(&keys[0], 0, 501); 8];
    let exact = inspect(&with_entries(&entries), &keys).unwrap();
    assert_eq!(exact.requests[0].outcome, Outcome::Duplicate);
    assert_eq!(exact.requests[0].occurrences.len(), 8);
    entries.push(Entry::new(&keys[0], 0, 502));
    assert!(inspect(&with_entries(&entries), &keys).is_err());
}

#[test]
fn oversized_last_class142_blocks_the_first_public_class142_reader() {
    let keys = formatted();
    let source = collection(vec![(
        "root.assets",
        file(
            &[
                (142, 41, bundle(&[Entry::new(&keys[0], 0, 501)]).0),
                (28, 501, vec![1, 2, 3]),
                (142, 42, vec![0; 16 * 1024 * 1024 + 1]),
            ],
            &[],
        ),
    )]);
    let calls = Cell::new(0);
    let error = inspect_with(&source, &keys, || calls.set(calls.get() + 1))
        .err()
        .expect("late oversized object rejected during all-object admission");
    assert!(!error.is_empty());
    assert_eq!(
        calls.get(),
        0,
        "first reader must await admission of all class142 objects"
    );
    // SerializedFile::open already parsed header/object-table metadata above;
    // this asserts zero class142 reader calls, not zero source I/O.
}

#[test]
fn fifth_class142_blocks_all_readers_before_parsing_the_first_payload() {
    let keys = formatted();
    let objects = (0..5)
        .map(|index| (142, 41 + index, vec![0]))
        .collect::<Vec<_>>();
    let source = collection(vec![("root.assets", file(&objects, &[]))]);
    let calls = Cell::new(0);
    assert!(inspect_with(&source, &keys, || calls.set(calls.get() + 1)).is_err());
    assert_eq!(calls.get(), 0);
}

#[test]
fn duplicate_portable_basenames_reject_before_reader_or_target_hash_in_both_orders() {
    use std::{
        io,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };
    use unity_rs_core::{
        scene::resolve_object_reference,
        serialized::SerializedFile,
        source::{Region, Source},
    };

    struct CountTargetPayload {
        bytes: Vec<u8>,
        payload_start: u64,
        reads: Arc<AtomicUsize>,
    }
    impl Source for CountTargetPayload {
        fn len(&self) -> u64 {
            self.bytes.len() as u64
        }
        fn read_exact_at(&self, offset: u64, output: &mut [u8]) -> io::Result<()> {
            if offset.saturating_add(output.len() as u64) > self.payload_start {
                self.reads.fetch_add(1, Ordering::SeqCst);
            }
            let start = usize::try_from(offset).map_err(io::Error::other)?;
            let end = start
                .checked_add(output.len())
                .ok_or_else(|| io::Error::other("fixture read overflow"))?;
            let bytes = self
                .bytes
                .get(start..end)
                .ok_or_else(|| io::Error::from(io::ErrorKind::UnexpectedEof))?;
            output.copy_from_slice(bytes);
            Ok(())
        }
    }
    fn counted_target(value: u8) -> (SerializedFile, Arc<AtomicUsize>) {
        let bytes = super::fixtures::file_bytes(&[(28, 501, vec![value; 3])], &[]);
        let preview = SerializedFile::open(Region::from_bytes(bytes.clone())).unwrap();
        let payload_start = preview.object_region(0).unwrap().source_offset();
        let reads = Arc::new(AtomicUsize::new(0));
        let length = bytes.len() as u64;
        let source = Arc::new(CountTargetPayload {
            bytes,
            payload_start,
            reads: reads.clone(),
        });
        let file = SerializedFile::open(Region::new(source, 0, length).unwrap()).unwrap();
        assert_eq!(
            reads.load(Ordering::SeqCst),
            0,
            "metadata parsing is separate from target payload reads"
        );
        (file, reads)
    }

    let keys = formatted();
    for reverse in [false, true] {
        let root = file(
            &[(142, 41, bundle(&[Entry::new(&keys[0], 1, 501)]).0)],
            &["archive:/shared.assets"],
        );
        let (target_a, reads_a) = counted_target(10);
        let (target_b, reads_b) = counted_target(20);
        let mut targets = [("a/shared.assets", target_a), ("b/SHARED.ASSETS", target_b)];
        if reverse {
            targets.reverse();
        }
        let expected_first_name = targets[0].0;
        let mut files = vec![("root.assets", root)];
        files.extend(targets);
        let source = collection(files);

        // Deliberately bypass production admission only to demonstrate the
        // public resolver's first-basename-match ambiguity in this fixture.
        let public_first = resolve_object_reference(
            &source,
            0,
            ObjectReference {
                file_id: 1,
                path_id: 501,
            },
        )
        .unwrap()
        .expect("both candidate files contain a positive class28/path501");
        assert_eq!(public_first.file_index, 1);
        assert_eq!(
            source.serialized_files()[public_first.file_index].path,
            expected_first_name
        );
        assert_eq!(public_first.object.class_id, 28);
        assert_eq!(public_first.object.path_id, 501);

        let calls = Cell::new(0);
        let error = inspect_with(&source, &keys, || calls.set(calls.get() + 1))
            .err()
            .expect("portable basename ambiguity must refuse, never select first target");
        assert!(
            error.contains("Duplicate portable ASCII-fold serialized basename"),
            "{error}"
        );
        assert_eq!(calls.get(), 0);
        assert_eq!(
            reads_a.load(Ordering::SeqCst),
            0,
            "no target A hash/payload read"
        );
        assert_eq!(
            reads_b.load(Ordering::SeqCst),
            0,
            "no target B hash/payload read"
        );
    }
}

#[test]
fn selected_raw_key_accepts_exact_1024_bytes_and_rejects_plus_one_before_retain() {
    let mut keys = formatted();
    keys[0] = "A".repeat(1024);
    let exact = inspect(&with_entries(&[Entry::new(&keys[0], 0, 501)]), &keys).unwrap();
    assert_eq!(exact.requests[0].outcome, Outcome::UniqueTexture2D);
    assert_eq!(exact.requests[0].occurrences[0].raw_key, keys[0]);
    assert_eq!(exact.requests[0].occurrences[0].raw_key.len(), 1024);
    assert_eq!(exact.requests[0].target.as_ref().unwrap().path_id, "501");

    keys[0].push('A');
    let error = inspect(&with_entries(&[Entry::new(&keys[0], 0, 501)]), &keys)
        .err()
        .expect("1025-byte matching raw key cannot be silently retained or truncated");
    assert!(
        error.contains("Selected face match/key cap before retain"),
        "{error}"
    );
}
