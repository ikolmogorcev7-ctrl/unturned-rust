//! Read-only witness adapter. The identity cache has its own serialized-byte
//! budget; it is separate from the builder graph budget and is not an RSS cap.
use super::*;
use sha2::{Digest, Sha256};
use unity_rs_core::error::Error as UnityError;

const MAX_CACHE_ENTRIES: usize = MAX_LINKS + MAX_NODES;

pub(super) struct ReaderSource<'a> {
    reader: &'a BundleReader,
    limits: WitnessLimits,
    identities: BTreeMap<Key, WitnessObject>,
    cache_bytes: usize,
    hashed: u64,
}

impl<'a> ReaderSource<'a> {
    pub(super) fn new(reader: &'a BundleReader, limits: WitnessLimits) -> Self {
        Self {
            reader,
            limits,
            identities: BTreeMap::new(),
            cache_bytes: 0,
            hashed: 0,
        }
    }
}

impl WitnessSource for ReaderSource<'_> {
    fn object(&mut self, key: Key) -> ReadResult<WitnessObject> {
        if let Some(identity) = self.identities.get(&key) {
            return Ok(identity.clone());
        }
        if self.identities.len() >= MAX_CACHE_ENTRIES {
            return Err(ReadError::Budget(
                "Witness identity cache exceeds20480entries before insertion".into(),
            ));
        }
        let reader = self.reader;
        let (file_index, object_index) = reader.locate(key).map_err(ReadError::Data)?;
        let loaded = &reader.collection.serialized_files()[file_index];
        let header = &loaded.file.objects[object_index];
        let mut identity = WitnessObject {
            serialized_file: loaded.path.clone(),
            path_id: header.path_id.to_string(),
            class_id: header.class_id,
            object_bytes: header.byte_size,
            object_sha256: None,
            status: WitnessStatus::Resolved,
            diagnostic: None,
        };
        if header.byte_size > MAX_HASH_OBJECT {
            identity.status = WitnessStatus::Unsupported;
            identity.diagnostic = Some("Source object exceeds2MiB individual witness hash scope; identity has no object hash".into());
        } else {
            // u64 aggregate preflight precedes region creation and all source I/O.
            check_hash_budget(self.hashed, header.byte_size, self.limits.hashed_bytes)?;
            let region = loaded
                .file
                .object_region(object_index)
                .map_err(|error| ReadError::Data(error.to_string()))?;
            if region.len() != header.byte_size {
                return Err(ReadError::Data(
                    "Witness object region length differs from source header".into(),
                ));
            }
            identity.object_sha256 = Some(hash_stream(
                &mut region.cursor(),
                header.byte_size,
                &mut self.hashed,
                self.limits.hashed_bytes,
            )?);
        }
        let next_bytes = cache_total(self.cache_bytes, &identity, self.limits.metadata_bytes)?;
        // Both caps were checked before the extra retained clone/map insertion.
        self.identities.insert(key, identity.clone());
        self.cache_bytes = next_bytes;
        Ok(identity)
    }

    fn tree(&mut self, key: Key) -> ReadResult<TypeValue> {
        let (file_index, object_index) = self.reader.locate(key).map_err(ReadError::Data)?;
        let file = &self.reader.collection.serialized_files()[file_index].file;
        if file.objects[object_index].byte_size > MAX_NODE_OBJECT {
            return Err(ReadError::Budget(
                "Witness tree object exceeds64KiB before TypeTree allocation".into(),
            ));
        }
        file.read_type_tree_value_with_limits(
            object_index,
            TypeTreeReadLimits {
                maximum_depth: 16,
                maximum_values: 32_768,
                maximum_array_elements: 4096,
                maximum_string_bytes: 1024,
                maximum_byte_array_bytes: 4096,
                maximum_typeless_bytes: 4096,
                maximum_materialized_bytes: 2 * 1024 * 1024,
            },
        )
        .map_err(tree_error)
    }

    fn resolve(&mut self, source: usize, pointer: ObjectReference) -> ImportResult<Key> {
        self.reader.surface_reference(source, pointer)
    }

    fn hashed_bytes(&self) -> u64 {
        self.hashed
    }
}

fn check_hash_budget(used: u64, bytes: u64, limit: u64) -> ReadResult<()> {
    used.checked_add(bytes)
        .filter(|total| *total <= limit.min(MAX_HASH))
        .ok_or_else(|| {
            ReadError::Budget(
                "Witness aggregate hashed bytes exceed configured budget before I/O".into(),
            )
        })?;
    Ok(())
}

/// Hash exactly the already-bounded Region length. Report successfully received
/// bytes even if a later read fails, so a failed attempt cannot reset work usage.
fn hash_stream(
    input: &mut impl Read,
    expected: u64,
    used: &mut u64,
    limit: u64,
) -> ReadResult<String> {
    check_hash_budget(*used, expected, limit)?;
    let mut hasher = Sha256::new();
    let mut remaining = expected;
    let mut buffer = [0; 64 * 1024];
    while remaining != 0 {
        let count = usize::try_from(remaining.min(buffer.len() as u64))
            .map_err(|_| ReadError::Budget("Witness hash chunk size overflow".into()))?;
        let read = input
            .read(&mut buffer[..count])
            .map_err(|error| ReadError::Data(error.to_string()))?;
        if read == 0 {
            return Err(ReadError::Data(
                "Witness object stream ended before its declared byte length".into(),
            ));
        }
        let read_bytes = u64::try_from(read)
            .map_err(|_| ReadError::Budget("Witness hash byte count does not fitu64".into()))?;
        *used = used
            .checked_add(read_bytes)
            .ok_or_else(|| ReadError::Budget("Witness actual hash byte count overflow".into()))?;
        remaining = remaining.checked_sub(read_bytes).ok_or_else(|| {
            ReadError::Data("Witness stream returned more bytes than requested".into())
        })?;
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn cache_total(previous: usize, identity: &WitnessObject, limit: usize) -> ReadResult<usize> {
    struct Count {
        bytes: usize,
        limit: usize,
    }
    impl Write for Count {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let total = self
                .bytes
                .checked_add(bytes.len())
                .filter(|total| *total <= self.limit)
                .ok_or_else(|| {
                    std::io::Error::other("Witness identity cache serialized-byte budget exceeded")
                })?;
            self.bytes = total;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count {
        bytes: previous,
        limit: limit.min(MAX_METADATA),
    };
    serde_json::to_writer(&mut count, identity)
        .map_err(|error| ReadError::Budget(error.to_string()))?;
    Ok(count.bytes)
}

/// unity-rs-core =0.6.3 represents configured TypeTree limit failures as
/// InvalidData(String), with no separate limit variant. Keep this compatibility
/// classification isolated: known allocation/limit failures abort the builder
/// as Budget, while malformed layout, unsupported metadata and I/O remain Data.
fn tree_error(error: UnityError) -> ReadError {
    match error {
        UnityError::InvalidData(message) if tree_budget_message(&message) => {
            ReadError::Budget(message)
        }
        other => ReadError::Data(other.to_string()),
    }
}

fn tree_budget_message(message: &str) -> bool {
    message.starts_with("object type tree exceeds depth limit ")
        || message.starts_with("object type tree exceeds value limit ")
        || ([
            "array element count ",
            "map entry count ",
            "type tree string byte count ",
            "TypelessData byte count ",
            "type tree byte array length ",
        ]
        .iter()
        .any(|prefix| message.starts_with(prefix))
            && message.contains(" exceeds limit "))
        || (message.contains("materialized type tree bytes to ")
            && (message.contains("above limit ") || message.contains("exceeding limit ")))
        || message.ends_with(" budget overflowed")
        || message == "type tree value count overflowed"
        || message == "TypeTree subtree index size overflowed"
        || message.starts_with("cannot allocate ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{self, Cursor};

    fn identity() -> WitnessObject {
        WitnessObject {
            serialized_file: "CAB-synthetic".into(),
            path_id: "-123".into(),
            class_id: 54,
            object_bytes: 3,
            object_sha256: None,
            status: WitnessStatus::Unsupported,
            diagnostic: Some("not hashed".into()),
        }
    }

    #[test]
    fn aggregate_hash_limit_and_overflow_fail_before_the_first_read() {
        struct NeverRead;
        impl Read for NeverRead {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                panic!("budget failure must precede I/O")
            }
        }
        for (start, expected, limit) in [
            (0, 4, 3),
            (u64::MAX - 1, 2, u64::MAX),
            (MAX_HASH, 1, u64::MAX),
        ] {
            let mut used = start;
            assert!(matches!(
                hash_stream(&mut NeverRead, expected, &mut used, limit),
                Err(ReadError::Budget(_))
            ));
            assert_eq!(used, start);
        }
    }

    #[test]
    fn full_stream_hash_counts_actual_bytes_and_partial_failures_consume_work() {
        let mut used = 1;
        let result = hash_stream(&mut Cursor::new(b"abc"), 3, &mut used, 4);
        assert!(matches!(result, Ok(ref hash) if hash == &format!("{:x}", Sha256::digest(b"abc"))));
        assert_eq!(used, 4);
        let mut truncated = Cursor::new(b"a");
        let mut used = 0;
        assert!(matches!(
            hash_stream(&mut truncated, 3, &mut used, 3),
            Err(ReadError::Data(_))
        ));
        assert_eq!(used, 1);
        struct Broken {
            first: bool,
        }
        impl Read for Broken {
            fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
                if self.first {
                    self.first = false;
                    output[0] = 7;
                    Ok(1)
                } else {
                    Err(io::Error::other("synthetic I/O failure"))
                }
            }
        }
        let mut used = 0;
        assert!(matches!(
            hash_stream(&mut Broken { first: true }, 2, &mut used, 2),
            Err(ReadError::Data(_))
        ));
        assert_eq!(used, 1);
    }

    #[test]
    fn cache_budget_is_serialized_exact_and_failure_does_not_change_previous_usage() {
        let object = identity();
        let exact = serde_json::to_vec(&object).unwrap().len();
        assert!(matches!(cache_total(0, &object, exact), Ok(bytes) if bytes == exact));
        assert!(matches!(
            cache_total(0, &object, exact - 1),
            Err(ReadError::Budget(_))
        ));
        assert!(matches!(
            cache_total(usize::MAX, &object, usize::MAX),
            Err(ReadError::Budget(_))
        ));
        assert_eq!(object.object_sha256, None);
        assert_eq!(object.status, WitnessStatus::Unsupported);
    }

    #[test]
    fn pinned_type_tree_limits_remain_budget_while_bad_layout_and_io_are_data() {
        for message in [
            "object type tree exceeds depth limit 16",
            "object type tree exceeds value limit 32768",
            "array element count 4097 exceeds limit 4096",
            "map entry count 4097 exceeds limit 4096",
            "type tree string byte count 1025 exceeds limit 1024",
            "TypelessData byte count 4097 exceeds limit 4096",
            "type tree byte array length 4097 exceeds limit 4096 (maximum_byte_array_bytes)",
            "type tree value storage raises materialized type tree bytes to 2097153, exceeding limit 2097152",
            "type tree subtree index would raise materialized type tree bytes to 2097153, above limit 2097152",
            "TypeTree subtree index budget overflowed",
            "type tree value count overflowed",
        ] {
            assert!(matches!(
                tree_error(UnityError::InvalidData(message.into())),
                ReadError::Budget(_)
            ));
        }
        for error in [
            UnityError::InvalidData("array element count -1 cannot be negative".into()),
            UnityError::InvalidData("object alignment exceeds its payload".into()),
            UnityError::Unsupported("serialized object has no type tree".into()),
            UnityError::Io(io::Error::other("synthetic")),
        ] {
            assert!(matches!(tree_error(error), ReadError::Data(_)));
        }
    }
}
