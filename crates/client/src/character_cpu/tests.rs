use super::*;
use std::io::ErrorKind;

struct UnexpectedRead;

impl Read for UnexpectedRead {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        panic!("reader called for a length outside the cache budget")
    }
}

#[test]
fn size_gate_runs_before_payload_read() {
    for len in [
        0,
        HEADER_BYTES - 1,
        character::MAX_FILE_BYTES as u64 + 1,
        u64::MAX,
    ] {
        assert!(
            read_cache(UnexpectedRead, len, None)
                .err()
                .unwrap()
                .contains("length")
        );
    }
    let file = tempfile::NamedTempFile::new().unwrap();
    file.as_file()
        .set_len(character::MAX_FILE_BYTES as u64 + 1)
        .unwrap();
    assert!(load(file.path(), None).err().unwrap().contains("length"));
}

#[test]
fn changed_handle_length_is_rejected_before_decode() {
    let bytes = [0; HEADER_BYTES as usize + 1];
    let truncated = read_cache(&bytes[..47], HEADER_BYTES, None).err().unwrap();
    assert!(truncated.contains("Reading character cache"));
    let grown = read_cache(bytes.as_slice(), HEADER_BYTES, None)
        .err()
        .unwrap();
    assert!(grown.contains("grew"));
}

#[test]
fn eof_probe_retries_an_interrupted_read() {
    let payload = vec![0; HEADER_BYTES as usize];
    let mut body = Cursor::new(payload);
    let mut interrupted = false;
    struct Reader<F>(F);
    impl<F: FnMut(&mut [u8]) -> io::Result<usize>> Read for Reader<F> {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            (self.0)(out)
        }
    }
    let reader = Reader(|out: &mut [u8]| {
        if body.position() == HEADER_BYTES && !interrupted {
            interrupted = true;
            return Err(ErrorKind::Interrupted.into());
        }
        body.read(out)
    });
    let expected_error = character::from_bytes(&[0; HEADER_BYTES as usize], None)
        .err()
        .unwrap();
    assert_eq!(
        read_cache(reader, HEADER_BYTES, None).err(),
        Some(expected_error)
    );
    assert!(interrupted);
}

#[test]
fn valid_key_and_frame_parsers_preserve_exact_values() {
    let bytes = std::array::from_fn(|i| (8 * i) as u8);
    assert_eq!(parse_generation(&hex(&bytes)), Ok(bytes));
    for (text, expected) in [
        ("255", &[255][..]),
        ("0,255", &[0, 255][..]),
        ("0,0", &[0, 0][..]),
    ] {
        let frame: FrameNodes = text.parse().unwrap();
        assert_eq!(&frame.nodes[..frame.len], expected);
    }
}

#[test]
fn reporting_cap_includes_newline_and_publishes_only_complete_metadata() {
    let mut output = Vec::new();
    // Two JSON quotation marks plus one newline.
    write_report(&"a".repeat(MAX_REPORT_BYTES - 3), &mut output).unwrap();
    assert_eq!(output.len(), MAX_REPORT_BYTES);
    assert_eq!(output.last(), Some(&b'\n'));
    output.clear();
    let err = write_report(&"a".repeat(MAX_REPORT_BYTES - 2), &mut output).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::WriteZero);
    assert!(output.is_empty());
}
