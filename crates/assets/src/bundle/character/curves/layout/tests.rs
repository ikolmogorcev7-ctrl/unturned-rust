use super::*;
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use unity_rs_core::{serialized::TypeTreeNode, source::Source};

struct Counted {
    bytes: Vec<u8>,
    reads: AtomicUsize,
}
impl Source for Counted {
    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }
    fn read_exact_at(&self, offset: u64, output: &mut [u8]) -> io::Result<()> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        let start = usize::try_from(offset).map_err(|_| io::Error::other("offset"))?;
        let end = start
            .checked_add(output.len())
            .ok_or_else(|| io::Error::other("range"))?;
        output.copy_from_slice(
            self.bytes
                .get(start..end)
                .ok_or_else(|| io::Error::other("short"))?,
        );
        Ok(())
    }
}
fn source(bytes: &[u8]) -> (Arc<Counted>, Region, String) {
    let source = Arc::new(Counted {
        bytes: bytes.to_vec(),
        reads: AtomicUsize::new(0),
    });
    let region = Region::new(source.clone(), 0, bytes.len() as u64).unwrap();
    (source, region, format!("{:x}", Sha256::digest(bytes)))
}
fn context<'a>(proof: &'a LayoutProof, sha: &'a str, size: u64) -> ClipContext<'a> {
    ClipContext {
        unity_version: "2022.3.62f3",
        serialized_version: 22,
        endianness: 0,
        target_platform: 19,
        class_id: 74,
        serialized_type_class_id: 74,
        object_byte_start: 4,
        object_bytes: size,
        expected_sha256: sha,
        old_type_hash: Some(TYPE_HASH),
        is_stripped_type: false,
        script_type_index: -1,
        script_id: None,
        type_tree_enabled: false,
        layout_proof: proof,
    }
}
fn tree(count: usize) -> TypeTree {
    TypeTree {
        nodes: (0..count)
            .map(|index| TypeTreeNode {
                type_name: "float".into(),
                field_name: "value".into(),
                byte_size: 4,
                index: index as i32,
                type_flags: 0,
                version: 1,
                meta_flags: 0,
                level: 0,
                type_string_offset: None,
                name_string_offset: None,
                reference_type_hash: 0,
            })
            .collect(),
        string_buffer: vec![],
    }
}

#[test]
fn all_unknown_type_contexts_stop_before_source_read_and_parser() {
    let proof = known_layout_proof();
    let (source, region, sha) = source(b"handwritten source");
    let original = context(&proof, &sha, region.len());
    let calls = AtomicUsize::new(0);
    let mut variants = Vec::new();
    let mut c = original;
    c.unity_version = "2022.3.61f1";
    variants.push(c);
    let mut c = original;
    c.serialized_version = 21;
    variants.push(c);
    let mut c = original;
    c.endianness = 1;
    variants.push(c);
    let mut c = original;
    c.target_platform = -2;
    variants.push(c);
    let mut c = original;
    c.class_id = 43;
    variants.push(c);
    let mut c = original;
    c.serialized_type_class_id = 137;
    variants.push(c);
    let mut c = original;
    c.old_type_hash = None;
    variants.push(c);
    let mut c = original;
    c.old_type_hash = Some([0; 16]);
    variants.push(c);
    let mut c = original;
    c.is_stripped_type = true;
    variants.push(c);
    let mut c = original;
    c.script_type_index = 0;
    variants.push(c);
    let mut c = original;
    c.script_id = Some([0; 16]);
    variants.push(c);
    for candidate in variants {
        let mut budget = GateBudget::default();
        assert!(matches!(
            read_bound_clip(
                candidate,
                &region,
                GateLimits::default(),
                &mut budget,
                || {
                    calls.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            ),
            Err(LayoutError::Unsupported(_))
        ));
        assert_eq!(budget, GateBudget::default());
    }
    assert_eq!(source.reads.load(Ordering::SeqCst), 0);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn malformed_hash_span_and_limits_are_rejected_before_io() {
    let proof = known_layout_proof();
    let (source, region, sha) = source(b"checked");
    let original = context(&proof, &sha, region.len());
    let mut variants = Vec::new();
    let mut c = original;
    c.expected_sha256 = "short";
    variants.push(c);
    let mut c = original;
    c.expected_sha256 = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    variants.push(c);
    let mut c = original;
    c.object_byte_start = 1;
    variants.push(c);
    let mut c = original;
    c.object_byte_start = u64::MAX - 3;
    variants.push(c);
    let mut c = original;
    c.object_bytes = 0;
    variants.push(c);
    let mut c = original;
    c.object_bytes += 1;
    variants.push(c);
    for candidate in variants {
        assert!(
            read_bound_clip::<()>(
                candidate,
                &region,
                GateLimits::default(),
                &mut GateBudget::default(),
                || panic!("parser must not run")
            )
            .is_err()
        );
    }
    for cap in [0, 1, MAX_OBJECT + 1] {
        assert!(matches!(
            read_bound_clip::<()>(
                original,
                &region,
                GateLimits {
                    maximum_object_bytes: cap
                },
                &mut GateBudget::default(),
                || panic!("parser must not run")
            ),
            Err(LayoutError::Budget(_))
        ));
    }
    assert_eq!(source.reads.load(Ordering::SeqCst), 0);
}

#[test]
fn wrong_sha_reads_bounded_source_but_never_enters_parser() {
    let proof = known_layout_proof();
    let (source, region, _) = source(b"actual immutable bytes");
    let expected = "0".repeat(64);
    let mut budget = GateBudget::default();
    let result = read_bound_clip::<()>(
        context(&proof, &expected, region.len()),
        &region,
        GateLimits::default(),
        &mut budget,
        || panic!("SHA failure must not parse"),
    );
    assert!(matches!(result, Err(LayoutError::Invalid(_))));
    assert_eq!(source.reads.load(Ordering::SeqCst), 1);
    assert_eq!(
        budget,
        GateBudget {
            hashed_objects: 1,
            hashed_bytes: region.len()
        }
    );
}

#[test]
fn valid_hash_admits_exactly_one_callback_and_propagates_parser_failure() {
    let proof = known_layout_proof();
    // Not a clip. A correct hash proves admission, not binary/keyframe validity;
    // public typed parser fixtures in the capture tests cover the latter.
    let (source, region, sha) = source(b"correct SHA malformed clip fixture");
    let calls = AtomicUsize::new(0);
    let result: Result<()> = read_bound_clip(
        context(&proof, &sha, region.len()),
        &region,
        GateLimits::default(),
        &mut GateBudget::default(),
        || {
            calls.fetch_add(1, Ordering::SeqCst);
            Err("typed parser rejects malformed source".into())
        },
    );
    assert_eq!(
        result,
        Err(LayoutError::Invalid(
            "typed parser rejects malformed source".into()
        ))
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(source.reads.load(Ordering::SeqCst), 1);
}

#[test]
fn two_clip_pass_charges_total_before_third_read_or_callback() {
    let proof = known_layout_proof();
    let bytes = vec![3; MAX_OBJECT as usize];
    let (source, region, sha) = source(&bytes);
    let calls = AtomicUsize::new(0);
    let mut budget = GateBudget::default();
    for expected in [1, 2] {
        assert_eq!(
            read_bound_clip(
                context(&proof, &sha, region.len()),
                &region,
                GateLimits::default(),
                &mut budget,
                || { Ok(calls.fetch_add(1, Ordering::SeqCst) + 1) }
            )
            .unwrap(),
            expected
        );
    }
    let reads = source.reads.load(Ordering::SeqCst);
    assert!(matches!(
        read_bound_clip::<()>(
            context(&proof, &sha, region.len()),
            &region,
            GateLimits::default(),
            &mut budget,
            || panic!("third parser")
        ),
        Err(LayoutError::Budget(_))
    ));
    assert_eq!(source.reads.load(Ordering::SeqCst), reads);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        budget,
        GateBudget {
            hashed_objects: 2,
            hashed_bytes: MAX_SOURCE_BYTES
        }
    );
}

#[test]
fn aggregate_bytes_and_counter_overflow_stop_before_first_read() {
    let proof = known_layout_proof();
    let (source, region, sha) = source(b"two bytes or more");
    for mut budget in [
        GateBudget {
            hashed_objects: 0,
            hashed_bytes: MAX_SOURCE_BYTES - region.len() + 1,
        },
        GateBudget {
            hashed_objects: 0,
            hashed_bytes: u64::MAX,
        },
        GateBudget {
            hashed_objects: u64::MAX,
            hashed_bytes: 0,
        },
    ] {
        let before = budget;
        assert!(matches!(
            read_bound_clip::<()>(
                context(&proof, &sha, region.len()),
                &region,
                GateLimits::default(),
                &mut budget,
                || panic!("budget callback")
            ),
            Err(LayoutError::Budget(_))
        ));
        assert_eq!(budget, before);
    }
    assert_eq!(source.reads.load(Ordering::SeqCst), 0);
}

#[test]
fn arbitrary_fingerprint_string_is_not_layout_authorization() {
    let mut proof = known_layout_proof();
    proof.fingerprint = "0".repeat(64);
    let (source, region, sha) = source(b"source");
    assert!(matches!(
        read_bound_clip::<()>(
            context(&proof, &sha, region.len()),
            &region,
            GateLimits::default(),
            &mut GateBudget::default(),
            || panic!("unverified map")
        ),
        Err(LayoutError::Unsupported(_))
    ));
    assert_eq!(source.reads.load(Ordering::SeqCst), 0);
}

#[test]
fn full_node_count_alone_does_not_verify_map_and_hashing_is_bounded() {
    assert!(matches!(
        verify_layout_tree(&tree(1)),
        Err(LayoutError::Unsupported(_))
    ));
    assert!(matches!(
        verify_layout_tree(&tree(529)),
        Err(LayoutError::Unsupported(_))
    ));
    let mut large = tree(529);
    large.string_buffer.resize(64 * 1024 + 1, 0);
    assert!(matches!(
        verify_layout_tree(&large),
        Err(LayoutError::Budget(_))
    ));
    let mut large = tree(529);
    large.nodes[0].field_name = "x".repeat(129);
    assert!(matches!(
        verify_layout_tree(&large),
        Err(LayoutError::Budget(_))
    ));
    let mut large = tree(529);
    large.nodes[0].level = 65;
    assert!(matches!(
        verify_layout_tree(&large),
        Err(LayoutError::Budget(_))
    ));
}
