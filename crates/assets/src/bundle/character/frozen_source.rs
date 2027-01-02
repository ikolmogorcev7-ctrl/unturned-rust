//! Immutable Source through the public core API; no private field replacement.
use super::*;
use std::io;
use unity_rs_core::source::Source;
const MAX_FROZEN: u64 = 128 * 1024 * 1024;
struct Frozen(Vec<u8>);
pub(super) fn validate_source_sizes(sources: &[crate::cache::SourceFile]) -> ImportResult<()> {
    let mut total = 0;
    for source in sources {
        charge_before_read(&mut total, source.bytes, MAX_FROZEN, MAX_FROZEN, || Ok(()))?;
    }
    Ok(())
}
impl Source for Frozen {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn read_exact_at(&self, offset: u64, output: &mut [u8]) -> io::Result<()> {
        let start = usize::try_from(offset)
            .map_err(|_| io::Error::other("Frozen source offset overflow"))?;
        let end = start
            .checked_add(output.len())
            .ok_or_else(|| io::Error::other("Frozen source range overflow"))?;
        let source = self.0.get(start..end).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Frozen source range exceeds bytes",
            )
        })?;
        output.copy_from_slice(source);
        Ok(())
    }
}
pub(super) fn freeze(
    path: &Path,
    expected: &crate::cache::SourceFile,
    used: &mut u64,
) -> ImportResult<Region> {
    charge_before_read(used, expected.bytes, MAX_FROZEN, MAX_FROZEN, || {
        let mut input = fs::File::open(path).map_err(text_error)?;
        if input.metadata().map_err(text_error)?.len() != expected.bytes {
            return Err("Frozen source length differs before allocation".into());
        }
        let length = usize::try_from(expected.bytes).map_err(text_error)?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(length).map_err(text_error)?;
        bytes.resize(length, 0);
        input.read_exact(&mut bytes).map_err(text_error)?;
        let mut extra = [0];
        if input.read(&mut extra).map_err(text_error)? != 0
            || format!("{:x}", Sha256::digest(&bytes)) != expected.sha256
        {
            return Err("Frozen bytes differ from source fingerprint".into());
        }
        Region::new(Arc::new(Frozen(bytes)), 0, expected.bytes).map_err(text_error)
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decoder_region_is_immutable_after_backing_file_mutation() {
        let owner = tempfile::tempdir().unwrap();
        let root = crate::source_io::plain_directory(owner.path()).unwrap();
        // Keep a separate temporary owner alive for source storage.
        let file = tempfile::NamedTempFile::new_in(&root).unwrap();
        fs::write(file.path(), b"checked").unwrap();
        let expected = crate::cache::SourceFile {
            path: "unused".into(),
            bytes: 7,
            sha256: format!("{:x}", Sha256::digest(b"checked")),
        };
        let region = freeze(file.path(), &expected, &mut 0).unwrap();
        fs::write(file.path(), b"changed").unwrap();
        let mut actual = [0; 7];
        region.cursor().read_exact(&mut actual).unwrap();
        assert_eq!(&actual, b"checked");
        assert!(region.subregion(6, 2).is_err());
    }
    #[test]
    fn aggregate_budget_blocks_before_open_or_allocation() {
        let mut used = MAX_FROZEN;
        let expected = crate::cache::SourceFile {
            path: "unused".into(),
            bytes: 1,
            sha256: "0".repeat(64),
        };
        assert!(
            freeze(
                Path::new("missing-file-must-not-open"),
                &expected,
                &mut used
            )
            .unwrap_err()
            .contains("budget")
        );
        assert_eq!(used, MAX_FROZEN);
        let large = crate::cache::SourceFile {
            path: "unused".into(),
            bytes: MAX_FROZEN,
            sha256: "0".repeat(64),
        };
        assert!(validate_source_sizes(&[large, expected]).is_err());
    }
}
