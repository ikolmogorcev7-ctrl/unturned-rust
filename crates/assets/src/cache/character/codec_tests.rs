use super::super::model_tests::fixture;
use super::*;

fn encode(dimension: u8) -> Vec<u8> {
    let cache = PositionOnlyCharacterCache::try_new(fixture(dimension)).unwrap();
    let mut bytes = Vec::new();
    write_to(&cache, &mut bytes).unwrap();
    bytes
}

/// A deliberately independent envelope builder lets malformed payloads pass
/// integrity verification, so structural rejection is tested after that gate.
fn envelope(payload: &[u8]) -> Vec<u8> {
    let mut hasher = Sha256::new();
    hasher.update(b"unturned.position-only-character-cache/v1\0");
    hasher.update(1u32.to_le_bytes());
    hasher.update(payload);
    let mut bytes = b"UPOSCHR1".to_vec();
    bytes.extend(1u32.to_le_bytes());
    bytes.extend(u32::try_from(payload.len()).unwrap().to_le_bytes());
    bytes.extend(hasher.finalize());
    bytes.extend(payload);
    bytes
}

fn encode_unchecked(input: &CacheInput) -> Vec<u8> {
    let mut output = BoundedWriter::new(Vec::new(), MAX_FILE_BYTES - HEADER_BYTES);
    encode_payload(input, &mut output).unwrap();
    envelope(&output.inner)
}

fn resign(bytes: &mut Vec<u8>) {
    *bytes = envelope(&bytes[HEADER_BYTES..]);
}

fn set_word(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn word_at(bytes: &[u8], offset: usize) -> usize {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize
}

fn rejected(bytes: &[u8]) -> String {
    from_bytes(bytes, None)
        .err()
        .expect("Invalid wire was admitted")
}

fn reservations(kind: Collection) -> usize {
    RESERVATIONS.with(|stats| stats.get()[kind as usize])
}

fn all_reservations() -> usize {
    RESERVATIONS.with(|stats| stats.get().iter().sum())
}

/// Offset discovery is separate from the decoder and uses only wire widths.
struct Offsets {
    sources: usize,
    source_string: usize,
    nodes: usize,
    skins: usize,
    palette: usize,
    binds: usize,
    positions: usize,
    dimension: usize,
    weights: usize,
    slots: usize,
    indices: usize,
    submeshes: usize,
}

impl Offsets {
    fn find(bytes: &[u8]) -> Self {
        fn skip_string(bytes: &[u8], position: &mut usize) {
            *position += 4 + word_at(bytes, *position);
        }
        fn skip_identity(bytes: &[u8], position: &mut usize) {
            skip_string(bytes, position);
            *position += 52;
        }
        fn skip_vector(bytes: &[u8], position: &mut usize, width: usize) -> usize {
            let start = *position;
            *position += 4 + word_at(bytes, start) * width;
            start
        }
        let mut position = HEADER_BYTES + 100;
        let sources = position;
        let source_string = position + 4;
        position += 4;
        for _ in 0..word_at(bytes, sources) {
            skip_string(bytes, &mut position);
            position += 40;
        }
        let nodes = position;
        position += 4;
        for _ in 0..word_at(bytes, nodes) {
            skip_identity(bytes, &mut position);
            skip_identity(bytes, &mut position);
            position += 44;
        }
        let skins = position;
        position += 4;
        skip_identity(bytes, &mut position);
        skip_identity(bytes, &mut position);
        position += 8;
        let palette = skip_vector(bytes, &mut position, 4);
        let binds = skip_vector(bytes, &mut position, 64);
        let positions = skip_vector(bytes, &mut position, 12);
        let dimension = position;
        position += 1;
        let weights = skip_vector(bytes, &mut position, 4);
        let slots = skip_vector(bytes, &mut position, 4);
        position += 4;
        let indices = skip_vector(bytes, &mut position, 4);
        let submeshes = skip_vector(bytes, &mut position, 36);
        assert_eq!(position, bytes.len());
        Self {
            sources,
            source_string,
            nodes,
            skins,
            palette,
            binds,
            positions,
            dimension,
            weights,
            slots,
            indices,
            submeshes,
        }
    }
}

#[test]
fn canonical_n2_n4_roundtrip_preserves_every_identity_order_and_signed_zero() {
    for dimension in [2, 4] {
        let expected = fixture(dimension);
        let bytes = encode(dimension);
        let cache = from_bytes(&bytes, None).unwrap();
        assert!(cache.data() == &expected);
        let generation = *cache.generation();
        assert!(from_bytes(&bytes, Some(generation)).is_ok());
        assert_eq!(cache.data().skins[0].positions_bits[0][0], 0x8000_0000);
        assert_eq!(cache.data().skins[0].bind_rows_bits[0][12], 0x8000_0000);
        let mut repeated = Vec::new();
        write_to(&cache, &mut repeated).unwrap();
        assert_eq!(repeated, bytes);
        assert_eq!(
            cache.data().skins[0].weight_bits.len(),
            3 * usize::from(dimension)
        );
    }
}

#[test]
fn independently_computed_golden_sha_and_little_endian_framing() {
    // Independent .NET BinaryWriter + SHA256 computation, using explicit wire
    // fields rather than this encoder: payload1197/file1245, N2 fixture.
    let golden = [
        0xb9, 0x70, 0x9e, 0x84, 0x74, 0x39, 0x76, 0xf3, 0xd0, 0x81, 0x30, 0x27, 0x98, 0x20, 0x57,
        0xf0, 0xb7, 0xf2, 0x73, 0xf8, 0x51, 0xb8, 0x82, 0x1f, 0x6a, 0x9b, 0x80, 0x19, 0x03, 0xad,
        0x4f, 0xaa,
    ];
    let bytes = encode(2);
    assert_eq!(bytes.len(), 1245);
    assert_eq!(&bytes[..8], b"UPOSCHR1");
    assert_eq!(&bytes[8..12], &[1, 0, 0, 0]);
    assert_eq!(&bytes[12..16], &[0xad, 4, 0, 0]);
    assert_eq!(&bytes[16..48], &golden);
    let offsets = Offsets::find(&bytes);
    assert_eq!(word_at(&bytes, offsets.palette), 2);
    assert_eq!(
        &bytes[offsets.positions + 4..offsets.positions + 8],
        &[0, 0, 0, 0x80]
    );
    assert_eq!(
        &bytes[offsets.indices + 4..offsets.indices + 16],
        &[2, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0]
    );
}

#[test]
fn malformed_headers_hashes_expected_keys_and_size_reject_before_reservation() {
    let bytes = encode(2);
    let mut variants = Vec::new();
    let mut bad = bytes.clone();
    bad[0] ^= 1;
    variants.push(bad);
    let mut bad = bytes.clone();
    set_word(&mut bad, 8, 2);
    variants.push(bad);
    let mut bad = bytes.clone();
    set_word(&mut bad, 12, u32::MAX);
    variants.push(bad);
    let mut bad = bytes.clone();
    bad[16] ^= 1;
    variants.push(bad);
    let mut bad = bytes.clone();
    bad[HEADER_BYTES + 4] ^= 1;
    variants.push(bad);
    let mut bad = bytes.clone();
    bad.push(0);
    variants.push(bad);
    variants.push(vec![0; MAX_FILE_BYTES + 1]);
    for bad in variants {
        rejected(&bad);
        assert_eq!(all_reservations(), 0);
    }
    assert!(from_bytes(&bytes, Some([0; 32])).is_err());
    assert_eq!(all_reservations(), 0);
    for end in 0..bytes.len() {
        rejected(&bytes[..end]);
        assert_eq!(all_reservations(), 0);
    }
}

#[test]
fn freshly_hashed_truncations_and_trailing_payload_still_reject() {
    let bytes = encode(2);
    let payload = &bytes[HEADER_BYTES..];
    for end in 0..payload.len() {
        rejected(&envelope(&payload[..end]));
    }
    let mut extra = payload.to_vec();
    extra.push(0);
    assert!(rejected(&envelope(&extra)).contains("trailing"));
}

#[test]
fn unknown_tags_and_influence_dimensions_reject_after_a_valid_hash() {
    let original = encode(2);
    for index in 0..4 {
        for tag in [0, 2, 255] {
            let mut bad = original.clone();
            bad[HEADER_BYTES + index] = tag;
            resign(&mut bad);
            assert!(rejected(&bad).contains("tags"));
            assert_eq!(all_reservations(), 0);
        }
    }
    let offsets = Offsets::find(&original);
    for dimension in [0, 1, 3, 5, 255] {
        let mut bad = original.clone();
        bad[offsets.dimension] = dimension;
        resign(&mut bad);
        assert!(rejected(&bad).contains("dimension"));
        assert_eq!(reservations(Collection::Weights), 0);
        assert_eq!(reservations(Collection::Slots), 0);
    }
}

#[test]
fn untrusted_counts_reject_before_the_corresponding_payload_reservation() {
    let bytes = encode(2);
    let o = Offsets::find(&bytes);
    for (offset, kind) in [
        (o.sources, Collection::Sources),
        (o.nodes, Collection::Nodes),
        (o.skins, Collection::Skins),
        (o.palette, Collection::Palette),
        (o.binds, Collection::Binds),
        (o.positions, Collection::Positions),
        (o.weights, Collection::Weights),
        (o.slots, Collection::Slots),
        (o.indices, Collection::Indices),
        (o.submeshes, Collection::Submeshes),
    ] {
        for count in [0, u32::MAX] {
            let mut bad = bytes.clone();
            set_word(&mut bad, offset, count);
            resign(&mut bad);
            assert!(rejected(&bad).contains("count"));
            assert_eq!(reservations(kind), 0);
        }
    }
    // The oversized third skin is rejected at its count, without its payload.
    let mut third_skin = bytes;
    set_word(&mut third_skin, o.skins, 3);
    third_skin.truncate(o.skins + 4);
    resign(&mut third_skin);
    assert!(rejected(&third_skin).contains("count"));
    assert_eq!(reservations(Collection::Skins), 0);
    assert_eq!(reservations(Collection::Positions), 0);
}

#[test]
fn huge_in_range_counts_need_their_minimum_wire_bytes_before_reserving() {
    let bytes = encode(2);
    let o = Offsets::find(&bytes);
    for (offset, count, kind) in [
        (o.nodes, MAX_NODES, Collection::Nodes),
        (o.skins, MAX_SKINS, Collection::Skins),
        (o.palette, MAX_PALETTE, Collection::Palette),
        (o.positions, MAX_VERTICES, Collection::Positions),
        (o.indices, MAX_INDICES, Collection::Indices),
    ] {
        let mut bad = bytes.clone();
        set_word(&mut bad, offset, count as u32);
        resign(&mut bad);
        assert!(rejected(&bad).contains("remaining wire"));
        assert_eq!(reservations(kind), 0);
    }
    // Even the first outer container cannot reserve from a tiny forged file.
    let mut tiny = bytes[..o.sources + 4].to_vec();
    set_word(&mut tiny, o.sources, MAX_SOURCES as u32);
    resign(&mut tiny);
    assert!(rejected(&tiny).contains("remaining wire"));
    assert_eq!(all_reservations(), 0);
}

#[test]
fn nested_count_relationships_reject_before_allocation() {
    let bytes = encode(4);
    let o = Offsets::find(&bytes);
    for (offset, count, kind) in [
        (o.binds, 1, Collection::Binds),
        (o.binds, 3, Collection::Binds),
        (o.weights, 6, Collection::Weights),
        (o.weights, 11, Collection::Weights),
        (o.slots, 13, Collection::Slots),
        (o.indices, 4, Collection::Indices),
    ] {
        let mut bad = bytes.clone();
        set_word(&mut bad, offset, count);
        resign(&mut bad);
        rejected(&bad);
        assert_eq!(reservations(kind), 0);
    }
}

#[test]
fn oversized_source_index_count_rejects_before_triangle_reservation() {
    for dimension in [2, 4] {
        let mut bytes = encode(dimension);
        let offsets = Offsets::find(&bytes);
        // The scalar source count immediately precedes the triangle Vec count.
        set_word(&mut bytes, offsets.indices - 4, u32::MAX);
        resign(&mut bytes);
        assert!(rejected(&bytes).contains("source index count outside bounds"));
        // Reach the scalar guard after complete influences, then stop before
        // reserving or decoding any flat triangle or submesh payload.
        assert_eq!(reservations(Collection::Slots), 1);
        assert_eq!(reservations(Collection::Indices), 0);
        assert_eq!(reservations(Collection::Submeshes), 0);
    }
}

#[test]
fn strings_are_utf8_length_bounded_and_share_one_capacity_ledger() {
    let bytes = encode(2);
    let o = Offsets::find(&bytes);
    for count in [0, MAX_STRING as u32 + 1, u32::MAX] {
        let mut bad = bytes.clone();
        set_word(&mut bad, o.source_string, count);
        resign(&mut bad);
        assert!(rejected(&bad).contains("string length"));
        assert_eq!(reservations(Collection::Strings), 0);
    }
    let mut bad_utf8 = bytes;
    bad_utf8[o.source_string + 4] = 0xff;
    resign(&mut bad_utf8);
    assert!(rejected(&bad_utf8).contains("UTF-8"));
    assert_eq!(reservations(Collection::Strings), 0);

    // Exactly 65537 declared string bytes across source + graph identities.
    // Model semantics are intentionally deferred; the decoder must stop first.
    let mut input = fixture(2);
    input.sources[0].path = "a".into();
    let mut node = input.nodes[1].clone();
    node.transform.serialized_file = "x".repeat(MAX_STRING);
    node.owner.serialized_file = "x".repeat(MAX_STRING);
    input.nodes = vec![node; 32];
    let forged = encode_unchecked(&input);
    assert!(rejected(&forged).contains("string capacity budget"));
    assert_eq!(reservations(Collection::Strings), 64);
    assert_eq!(reservations(Collection::Skins), 0);
}

#[test]
fn shared_geometry_numeric_and_owned_ledgers_reject_before_reservation() {
    for kind in [Collection::Positions, Collection::Indices] {
        RESERVATIONS.with(|stats| stats.set([0; COLLECTION_COUNT]));
        let mut ledger = Ledger {
            vertices: MAX_TOTAL_VERTICES - 2,
            indices: MAX_TOTAL_INDICES - 2,
            ..Ledger::default()
        };
        assert!(ledger.vector::<u32>(3, 4, kind).is_err());
        assert_eq!(reservations(kind), 0);
    }
    for (numeric, owned) in [(MAX_NUMERIC_BYTES - 1, 0), (0, MAX_OWNED_BYTES - 1)] {
        RESERVATIONS.with(|stats| stats.set([0; COLLECTION_COUNT]));
        let mut ledger = Ledger {
            numeric,
            owned,
            ..Ledger::default()
        };
        assert!(ledger.vector::<u32>(1, 4, Collection::Weights).is_err());
        assert_eq!(all_reservations(), 0);
    }
    RESERVATIONS.with(|stats| stats.set([0; COLLECTION_COUNT]));
    let mut ledger = Ledger {
        strings: MAX_STRING_BYTES,
        ..Ledger::default()
    };
    assert!(ledger.string("x").is_err());
    assert_eq!(all_reservations(), 0);
    assert!(product(usize::MAX, 4).is_err());
}

#[test]
fn valid_hash_does_not_bypass_model_reference_cycle_float_or_identity_validation() {
    type Mutation = fn(&mut CacheInput);
    let mutations: &[Mutation] = &[
        |input| input.nodes[1].parent = Some(0),
        |input| input.nodes[0].parent = Some(256),
        |input| input.nodes[0].transform.class_id = 1,
        |input| input.nodes[0].transform.path_id = 0,
        |input| input.nodes[0].translation_bits[0] = f32::NAN.to_bits(),
        |input| input.nodes[0].rotation_bits = [0; 4],
        |input| input.skins[0].renderer_node = 3,
        |input| input.skins[0].root_bone_node = 3,
        |input| input.skins[0].palette_nodes[0] = 3,
        |input| input.skins[0].bind_rows_bits[0][15] = 0,
        |input| input.skins[0].positions_bits[0][0] = f32::INFINITY.to_bits(),
        |input| input.skins[0].weight_bits[0] = f32::NAN.to_bits(),
        |input| input.skins[0].palette_slots[0] = 2,
        |input| input.skins[0].triangle_indices[0] = 3,
        |input| input.skins[0].submeshes[0].topology = -1,
        |input| input.skins[0].submeshes[0].output_start = 1,
        |input| input.skins[0].submeshes[0].first_byte = 1,
    ];
    for mutate in mutations {
        let mut input = fixture(2);
        mutate(&mut input);
        rejected(&encode_unchecked(&input));
    }
    for dimension in [2, 4] {
        let mut input = fixture(dimension);
        input.skins[0].weight_bits[0] = 1.0f32.to_bits();
        input.skins[0].weight_bits[1] = 0;
        input.skins[0].palette_slots[1] = 2;
        rejected(&encode_unchecked(&input));
    }
}

#[test]
fn writer_handles_short_writes_interruption_zero_and_actual_errors() {
    struct ShortWriter {
        bytes: Vec<u8>,
        interrupted: bool,
    }
    impl Write for ShortWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if !self.interrupted {
                self.interrupted = true;
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            let count = bytes.len().min(3);
            self.bytes.extend_from_slice(&bytes[..count]);
            Ok(count)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    struct FailAfter {
        bytes: Vec<u8>,
        remaining: usize,
        zero: bool,
    }
    impl Write for FailAfter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if self.remaining == 0 {
                return if self.zero {
                    Ok(0)
                } else {
                    Err(std::io::Error::other("sentinel caller write error"))
                };
            }
            let count = bytes.len().min(self.remaining);
            self.bytes.extend_from_slice(&bytes[..count]);
            self.remaining -= count;
            Ok(count)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let cache = PositionOnlyCharacterCache::try_new(fixture(2)).unwrap();
    let mut short = ShortWriter {
        bytes: Vec::new(),
        interrupted: false,
    };
    write_to(&cache, &mut short).unwrap();
    assert_eq!(short.bytes, encode(2));
    for remaining in [0, 1, 47, 48, 101, 1000] {
        let mut failure = FailAfter {
            bytes: Vec::new(),
            remaining,
            zero: false,
        };
        let error = write_to(&cache, &mut failure).unwrap_err();
        assert!(error.contains("sentinel caller write error"));
        assert_eq!(failure.bytes, short.bytes[..remaining]);
    }
    let mut zero = FailAfter {
        bytes: Vec::new(),
        remaining: 49,
        zero: true,
    };
    assert!(write_to(&cache, &mut zero).is_err());
    assert_eq!(zero.bytes, short.bytes[..49]);
}

#[test]
fn bounded_writer_checks_its_limit_before_emitting_the_next_bytes() {
    let mut writer = BoundedWriter::new(Vec::new(), 4);
    writer.send(&[1, 2, 3]).unwrap();
    assert!(writer.send(&[4, 5]).is_err());
    assert_eq!(writer.bytes, 3);
    assert_eq!(writer.inner, [1, 2, 3]);
}
