use super::*;
use std::cell::Cell;

// Independent writers, never a second parser or captured original payload.
fn serialized(tree: bool, payload: Option<&[u8]>) -> Vec<u8> {
    let mut m = b"2022.3.62f3\0".to_vec();
    m.extend(19_i32.to_le_bytes());
    m.push(u8::from(tree));
    let has_type = tree || payload.is_some();
    m.extend(i32::from(has_type).to_le_bytes());
    if has_type {
        m.extend(28_i32.to_le_bytes());
        m.push(0);
        m.extend((-1_i16).to_le_bytes());
        m.extend([0; 16]);
        if tree {
            let strings = b"X\0field\0";
            m.extend(1_i32.to_le_bytes());
            m.extend((strings.len() as i32).to_le_bytes());
            m.extend(1_u16.to_le_bytes());
            m.extend([0, 0]);
            m.extend(0_u32.to_le_bytes());
            m.extend(2_u32.to_le_bytes());
            m.extend(0_i32.to_le_bytes());
            m.extend(0_i32.to_le_bytes());
            m.extend(0_i32.to_le_bytes());
            m.extend(0_u64.to_le_bytes());
            m.extend(strings);
            m.extend(0_i32.to_le_bytes()); // Type dependencies.
        }
    }
    m.extend(i32::from(payload.is_some()).to_le_bytes());
    if let Some(bytes) = payload {
        m.resize((48 + m.len()).next_multiple_of(4) - 48, 0);
        m.extend(7_i64.to_le_bytes());
        m.extend(0_i64.to_le_bytes());
        m.extend((bytes.len() as u32).to_le_bytes());
        m.extend(0_i32.to_le_bytes());
    }
    for _ in 0..3 {
        m.extend(0_i32.to_le_bytes());
    } // Script/external/reference type counts.
    m.push(0);
    let start = (48 + m.len()).next_multiple_of(16);
    let payload = payload.unwrap_or(&[]);
    let mut out = header(
        m.len() as u32,
        start as u64 + payload.len() as u64,
        start as u64,
    );
    out.extend(m);
    out.resize(start, 0);
    out.extend(payload);
    out
}
fn header(metadata: u32, length: u64, data: u64) -> Vec<u8> {
    let mut out = vec![0; 48];
    out[8..12].copy_from_slice(&22_u32.to_be_bytes());
    out[20..24].copy_from_slice(&metadata.to_be_bytes());
    out[24..32].copy_from_slice(&(length as i64).to_be_bytes());
    out[32..40].copy_from_slice(&(data as i64).to_be_bytes());
    out
}
fn stored_bundle(entries: &[(&str, u32, &[u8])]) -> Vec<u8> {
    let mut payload = Vec::new();
    let mut directory = Vec::new();
    for &(name, flags, bytes) in entries {
        directory.extend((payload.len() as i64).to_be_bytes());
        directory.extend((bytes.len() as i64).to_be_bytes());
        directory.extend(flags.to_be_bytes());
        directory.extend(name.as_bytes());
        directory.push(0);
        payload.extend_from_slice(bytes);
    }
    let mut info = vec![0; 16];
    info.extend(1_i32.to_be_bytes());
    info.extend((payload.len() as u32).to_be_bytes());
    info.extend((payload.len() as u32).to_be_bytes());
    info.extend(0_u16.to_be_bytes());
    info.extend((entries.len() as i32).to_be_bytes());
    info.extend(directory);
    let mut out = b"UnityFS\0".to_vec();
    out.extend(8_u32.to_be_bytes());
    out.extend(b"5.x.x\0");
    out.extend(b"2022.3.62f3\0");
    let size_position = out.len();
    out.extend(0_i64.to_be_bytes());
    out.extend((info.len() as u32).to_be_bytes());
    out.extend((info.len() as u32).to_be_bytes());
    out.extend(0x40_u32.to_be_bytes());
    out.resize(out.len().next_multiple_of(16), 0);
    out.extend(info);
    out.extend(payload);
    let size = out.len() as i64;
    out[size_position..size_position + 8].copy_from_slice(&size.to_be_bytes());
    out
}
fn frozen(name: &str, bytes: Vec<u8>) -> FrozenEntry {
    FrozenEntry {
        path: name.into(),
        region: immutable(bytes).unwrap(),
    }
}
fn public_parse(region: Region, options: SerializedOpenOptions) -> Result<SerializedFile, String> {
    SerializedFile::open_with_options(region, options).map_err(error)
}
fn loaded(name: &str) -> LoadedSerializedFile {
    LoadedSerializedFile {
        path: name.into(),
        file: SerializedFile::open(immutable(serialized(false, None)).unwrap()).unwrap(),
    }
}
fn install(bytes: &[u8]) -> (tempfile::TempDir, tempfile::TempDir, SourceFile) {
    let root = tempfile::tempdir().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("Bundles")).unwrap();
    fs::write(root.path().join("Bundles/core.masterbundle"), bytes).unwrap();
    let source = SourceFile {
        path: "Bundles/core.masterbundle".into(),
        bytes: bytes.len() as u64,
        sha256: format!("{:x}", Sha256::digest(bytes)),
    };
    (root, scratch, source)
}

#[test]
fn portable_duplicate_names_refuse_before_index_callback_in_both_orders() {
    for names in [
        ["a/shared.assets", "b/SHARED.ASSETS"],
        ["b/SHARED.ASSETS", "a/shared.assets"],
        ["a\\shared.assets", "b/SHARED.ASSETS"],
    ] {
        let calls = Cell::new(0);
        let result = before_index(names.into_iter().map(loaded).collect(), |_| {
            calls.set(calls.get() + 1);
            Ok(())
        });
        assert!(result.unwrap_err().contains("Duplicate portable"));
        assert_eq!(calls.get(), 0);
    }
    let mut called = false;
    before_index(
        vec![loaded("a/one.assets"), loaded("b\\two.assets")],
        |_| {
            called = true;
            Ok(())
        },
    )
    .unwrap();
    assert!(called);
}
#[test]
fn names_have_explicit_count_length_and_portable_path_admission() {
    assert!(admit_names(&[]).is_err());
    assert!(admit_names(&["a", "b", "c", "d", "e"]).is_err());
    let maximum = "a".repeat(MAX_PATH);
    assert!(admit_names(&[&maximum]).is_ok());
    assert!(admit_names(&[&(maximum + "a")]).is_err());
    for name in [
        "../a",
        "a/../b",
        "a//b",
        "a\\\\b",
        "a.",
        "a ",
        "x:y",
        "a\0b",
        "тест.assets",
    ] {
        assert!(admit_names(&[name]).is_err(), "Accepted {name:?}");
    }
}
#[test]
fn aggregate_frozen_cap_and_single_cap_are_checked_before_any_copy() {
    let calls = Cell::new(0);
    before_copies(&[MAX_FROZEN / 4; 4], || {
        calls.set(calls.get() + 1);
        Ok(())
    })
    .unwrap();
    assert_eq!(calls.get(), 1);
    for sizes in [
        vec![MAX_FROZEN, 1],
        vec![MAX_FROZEN + 1],
        vec![u64::MAX],
        vec![1; 5],
        vec![],
    ] {
        assert!(
            before_copies(&sizes, || {
                calls.set(calls.get() + 1);
                Ok(())
            })
            .is_err()
        );
    }
    assert_eq!(calls.get(), 1);
    let message = before_copies(&[MAX_FROZEN + 1], || Ok(())).unwrap_err();
    assert!(
        message.contains(&(MAX_FROZEN + 1).to_string())
            && message.contains(&MAX_FROZEN.to_string())
    );
}
#[test]
fn stored_source_uses_immutable_serialized_regions_and_no_resource_index() {
    let raw = serialized(false, Some(b"opaque synthetic class28"));
    let bytes = stored_bundle(&[
        ("a.assets", 4, &raw),
        ("a.resS", 0, b"not a serialized file"),
    ]);
    let (root, scratch, fingerprint) = install(&bytes);
    let opened = open(root.path(), scratch.path(), &fingerprint).unwrap();
    assert_eq!(opened.collection.serialized_files().len(), 1);
    assert_eq!(opened.collection.resources().len(), 0);
    assert_eq!(opened.stats.serialized_parser_calls, 1);
    assert_eq!(opened.stats.header_reader_calls, 1);
    assert_eq!(opened.stats.frozen_serialized_bytes, raw.len() as u64);
    assert_eq!(opened.stats.verified_entry_digests, 1);
    assert_eq!(opened.stats.resource_entries_not_materialized, 1);
    assert_eq!(opened.stats.reference_index_entries, 2);
    assert!(
        opened.stats.compressed_snapshot_dropped_before_parsing
            && opened.stats.frozen_before_first_parser
    );
    assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 0);
    fs::write(
        root.path().join("Bundles/core.masterbundle"),
        b"changed after open",
    )
    .unwrap();
    let file = &opened.collection.serialized_files()[0].file;
    let mut payload = vec![0; file.objects[0].byte_size as usize];
    file.object_region(0)
        .unwrap()
        .cursor()
        .read_exact(&mut payload)
        .unwrap();
    assert_eq!(payload, b"opaque synthetic class28");
    assert_eq!(file.region().len(), raw.len() as u64);
}
#[test]
fn duplicate_serialized_entries_reject_independent_of_bundle_entry_order() {
    let raw = serialized(false, None);
    for names in [
        ["a/shared.assets", "b/SHARED.ASSETS"],
        ["b/SHARED.ASSETS", "a/shared.assets"],
    ] {
        let bytes = stored_bundle(&[(names[0], 4, &raw), (names[1], 4, &raw)]);
        let (root, scratch, fingerprint) = install(&bytes);
        let err = match open(root.path(), scratch.path(), &fingerprint) {
            Ok(_) => panic!("duplicate source admitted"),
            Err(e) => e,
        };
        assert!(err.contains("Duplicate portable"));
        assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 0);
    }
}
#[test]
fn source_hash_size_path_and_missing_serialized_layout_are_refused() {
    let raw = serialized(false, None);
    let bytes = stored_bundle(&[("a.assets", 4, &raw)]);
    let (root, scratch, fingerprint) = install(&bytes);
    let mut wrong = fingerprint.clone();
    wrong.sha256 = "0".repeat(64);
    assert!(open(root.path(), scratch.path(), &wrong).is_err());
    wrong = fingerprint.clone();
    wrong.bytes += 1;
    assert!(open(root.path(), scratch.path(), &wrong).is_err());
    wrong = fingerprint.clone();
    wrong.path = "Bundles/other.masterbundle".into();
    assert!(open(root.path(), scratch.path(), &wrong).is_err());
    wrong = fingerprint;
    wrong.bytes = MAX_COMPRESSED + 1;
    let err = match open(
        Path::new("missing-root-no-I/O"),
        Path::new("missing-scratch"),
        &wrong,
    ) {
        Ok(_) => panic!("budget admitted"),
        Err(e) => e,
    };
    assert!(err.contains("before source read"));
    let bytes = stored_bundle(&[("a.resS", 0, b"opaque")]);
    let (root, scratch, source) = install(&bytes);
    assert!(open(root.path(), scratch.path(), &source).is_err());
}
#[test]
fn unknown_last_header_prevents_first_serialized_parser() {
    for (offset, replacement) in [(8, 23_u32.to_be_bytes().to_vec()), (16, vec![1])] {
        let first = serialized(false, None);
        let mut last = serialized(false, None);
        last[offset..offset + replacement.len()].copy_from_slice(&replacement);
        let mut stats = SourceStats::default();
        let calls = Cell::new(0);
        let err = parse_frozen(
            vec![frozen("a.assets", first), frozen("b.assets", last)],
            &mut stats,
            |r, o| {
                calls.set(calls.get() + 1);
                public_parse(r, o)
            },
        )
        .unwrap_err();
        assert!(err.contains("layout"));
        assert_eq!(calls.get(), 0);
        assert_eq!(stats.serialized_parser_calls, 0);
    }
}
struct HeaderOnly {
    bytes: Vec<u8>,
    len: u64,
}
impl Source for HeaderOnly {
    fn len(&self) -> u64 {
        self.len
    }
    fn read_exact_at(&self, offset: u64, out: &mut [u8]) -> io::Result<()> {
        let start = usize::try_from(offset).map_err(io::Error::other)?;
        let end = start
            .checked_add(out.len())
            .ok_or_else(|| io::Error::other("header range"))?;
        let source = self.bytes.get(start..end).ok_or_else(|| {
            io::Error::other("test must not read metadata before aggregate preflight")
        })?;
        out.copy_from_slice(source);
        Ok(())
    }
}
fn virtual_metadata(name: &str, size: u32) -> FrozenEntry {
    let len = 48 + u64::from(size);
    let bytes = header(size, len, len);
    FrozenEntry {
        path: name.into(),
        region: Region::new(Arc::new(HeaderOnly { bytes, len }), 0, len).unwrap(),
    }
}
#[test]
fn all_header_metadata_bytes_are_admitted_before_first_parser_exact_cap_and_plus_one() {
    for (last_size, expected_calls) in [(0, 1), (1, 0)] {
        let mut stats = SourceStats::default();
        let calls = Cell::new(0);
        let result = parse_frozen(
            vec![
                virtual_metadata("a.assets", MAX_METADATA as u32),
                virtual_metadata("b.assets", last_size),
            ],
            &mut stats,
            |_, _| {
                calls.set(calls.get() + 1);
                Err("test parser reached after preflight".into())
            },
        );
        assert!(result.is_err());
        assert_eq!(calls.get(), expected_calls);
        assert_eq!(stats.header_reader_calls, 2);
    }
}
#[test]
fn remaining_joint_tt_strings_nodes_and_objects_reach_each_public_parser() {
    let mut stats = SourceStats::default();
    let mut observed = Vec::new();
    let files = parse_frozen(
        vec![
            frozen("a.assets", serialized(true, Some(b"x"))),
            frozen("b.assets", serialized(false, Some(b"y"))),
        ],
        &mut stats,
        |region, options| {
            observed.push(options.limits);
            public_parse(region, options)
        },
    )
    .unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(stats.objects, 2);
    assert_eq!(stats.type_tree_nodes, 1);
    assert_eq!(stats.raw_tt_string_bytes, 8);
    assert_eq!(stats.resolved_tt_string_bytes, 6);
    assert_eq!(
        observed[0].maximum_types + observed[0].maximum_reference_types,
        4096
    );
    assert_eq!(
        observed[0].maximum_total_string_buffer_bytes
            + observed[0].maximum_resolved_type_tree_string_bytes,
        MAX_TT_STRINGS
    );
    assert_eq!(observed[1].maximum_objects, MAX_OBJECTS - 1);
    assert_eq!(observed[1].maximum_total_type_tree_nodes, MAX_NODES - 1);
    assert_eq!(
        observed[1].maximum_total_string_buffer_bytes
            + observed[1].maximum_resolved_type_tree_string_bytes,
        MAX_TT_STRINGS - 14
    );
    assert!(stats.observations[0].type_tree_node_capacity >= 1);
}
#[test]
fn wrong_platform_and_declared_unity_version_are_not_replaced_by_bundle_hint() {
    let mut bytes = serialized(false, None);
    bytes[60..64].copy_from_slice(&20_i32.to_le_bytes());
    let mut stats = SourceStats::default();
    assert!(parse_frozen(vec![frozen("a.assets", bytes)], &mut stats, public_parse).is_err());
    let mut bytes = serialized(false, None);
    bytes[50] = b'1';
    let mut stats = SourceStats::default();
    assert!(parse_frozen(vec![frozen("a.assets", bytes)], &mut stats, public_parse).is_err());
}
#[test]
fn spool_hashes_only_exact_serialized_ranges_despite_short_writes() {
    struct Partial(Vec<u8>);
    impl Write for Partial {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let n = bytes.len().min(3);
            self.0.extend_from_slice(&bytes[..n]);
            Ok(n)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let plans = [
        EntryPlan {
            path: "a.assets".into(),
            offset: 2,
            size: 4,
        },
        EntryPlan {
            path: "b.assets".into(),
            offset: 9,
            size: 3,
        },
    ];
    let mut spool = Spool {
        output: Partial(Vec::new()),
        plans: &plans,
        hashes: vec![Sha256::new(), Sha256::new()],
        written: 0,
    };
    spool.write_all(b"0123456789abcdef").unwrap();
    assert_eq!(spool.output.0, b"0123456789abcdef");
    let hashes: Vec<_> = spool
        .hashes
        .into_iter()
        .map(|h| <[u8; 32]>::from(h.finalize()))
        .collect();
    assert_eq!(
        hashes,
        vec![
            <[u8; 32]>::from(Sha256::digest(b"2345")),
            <[u8; 32]>::from(Sha256::digest(b"9ab"))
        ]
    );
}
