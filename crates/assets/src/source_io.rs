//! Shared bounded read-only source paths and create-new metadata publication.
use crate::{cache::SourceFile, import_map::is_link};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};

pub(crate) fn plain_directory(path: &Path) -> Result<PathBuf, String> {
    let absolute = std::path::absolute(path).map_err(|e| e.to_string())?;
    if absolute
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err("Parent traversal is refused".into());
    }
    for ancestor in absolute.ancestors() {
        let meta =
            fs::symlink_metadata(ancestor).map_err(|e| format!("{}: {e}", ancestor.display()))?;
        if is_link(&meta) {
            return Err(format!("Link/reparse path refused: {}", ancestor.display()));
        }
    }
    if !fs::metadata(&absolute).map_err(|e| e.to_string())?.is_dir() {
        return Err("Select a regular directory".into());
    }
    fs::canonicalize(absolute).map_err(|e| e.to_string())
}

/// Validate existing parents even when the caller's explicit Workshop root is absent.
pub(crate) fn selected_directory(path: &Path) -> Result<(PathBuf, bool), String> {
    let absolute = std::path::absolute(path).map_err(|e| e.to_string())?;
    if absolute
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err("Parent traversal is refused".into());
    }
    match fs::symlink_metadata(&absolute) {
        Ok(_) => return plain_directory(&absolute).map(|p| (p, true)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    let mut existing = absolute.as_path();
    let mut suffix = Vec::new();
    loop {
        match fs::symlink_metadata(existing) {
            Ok(_) => break,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                suffix.push(
                    existing
                        .file_name()
                        .ok_or("Missing root has no directory component")?
                        .to_os_string(),
                );
                existing = existing.parent().ok_or("Missing source parent")?;
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    let mut result = plain_directory(existing)?;
    for part in suffix.into_iter().rev() {
        if part.to_string_lossy().contains([':', '/', '\\']) {
            return Err("Invalid missing root component".into());
        }
        result.push(part);
    }
    Ok((result, false))
}

pub(crate) fn checked_input(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let mut path = root.to_path_buf();
    for part in relative.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.contains(['\\', ':']) {
            return Err("Invalid relative source reference".into());
        }
        path.push(part);
        if is_link(&fs::symlink_metadata(&path).map_err(|e| e.to_string())?) {
            return Err("Source reference traverses a link/reparse point".into());
        }
    }
    let path = fs::canonicalize(path).map_err(|e| e.to_string())?;
    if !within(&path, root) {
        return Err("Source escaped selected root".into());
    }
    Ok(path)
}

pub(crate) fn fingerprint(root: &Path, relative: &str, limit: u64) -> Result<SourceFile, String> {
    let path = checked_input(root, relative)?;
    let mut file = fs::File::open(&path).map_err(|e| e.to_string())?;
    let before = file.metadata().map_err(|e| e.to_string())?;
    if !before.is_file() || before.len() > limit {
        return Err(format!(
            "Source exceeds regular-file/{limit} byte budget: {relative}"
        ));
    }
    let mut buffer = [0; 64 * 1024];
    let mut bytes = 0u64;
    let mut hasher = Sha256::new();
    loop {
        let n = Read::by_ref(&mut file)
            .take(limit.saturating_add(1).saturating_sub(bytes))
            .read(&mut buffer)
            .map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        hasher.update(&buffer[..n]);
        if bytes > limit {
            return Err("Source grew beyond byte budget".into());
        }
    }
    let after = file.metadata().map_err(|e| e.to_string())?;
    checked_input(root, relative)?;
    if bytes != before.len()
        || after.len() != before.len()
        || after.modified().ok() != before.modified().ok()
    {
        return Err("Source changed while hashing".into());
    }
    Ok(SourceFile {
        path: relative.into(),
        bytes,
        sha256: format!("{:x}", hasher.finalize()),
    })
}

pub(crate) fn checked_output(root: &Path, output: &Path) -> Result<PathBuf, String> {
    // Windows absolute-path normalization can erase ambiguous filename suffixes.
    // Validate the caller's spelling before asking the platform to normalize it.
    let requested = output
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("Output needs a UTF-8 filename")?;
    if output
        .components()
        .any(|c| matches!(c, Component::ParentDir))
        || requested.contains([':', '/', '\\'])
        || requested.ends_with(['.', ' '])
    {
        return Err("Output filename/path contains an ambiguous spelling".into());
    }
    let absolute = std::path::absolute(output).map_err(|e| e.to_string())?;
    let parent = plain_directory(absolute.parent().ok_or("Output needs a parent directory")?)?;
    let name = absolute.file_name().ok_or("Output needs a filename")?;
    let text = name.to_str().ok_or("Output filename must be UTF-8")?;
    if text.contains([':', '/', '\\']) || text.ends_with(['.', ' ']) {
        return Err("Output filename contains an ambiguous path/stream suffix".into());
    }
    let output = parent.join(name);
    if within(&output, root) {
        return Err("Output must be outside the source root".into());
    }
    match fs::symlink_metadata(&output) {
        Ok(_) => return Err("Output already exists; overwrite is refused".into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    Ok(output)
}

pub(crate) fn within(path: &Path, root: &Path) -> bool {
    #[cfg(windows)]
    {
        path.components()
            .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
            .collect::<Vec<_>>()
            .starts_with(
                &root
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
                    .collect::<Vec<_>>(),
            )
    }
    #[cfg(not(windows))]
    {
        path.starts_with(root)
    }
}

pub(crate) fn save_json_new<T: Serialize>(
    report: &T,
    root: &Path,
    path: &Path,
    limit: usize,
) -> Result<(), String> {
    save_new_with(root, path, limit, |writer| {
        serde_json::to_writer_pretty(&mut *writer, report).map_err(|e| e.to_string())?;
        writer.write_all(b"\n").map_err(|e| e.to_string())
    })
}

/// Publish one bounded stream outside the source root, using a same-directory
/// temporary file and create-new persistence. The caller supplies canonical root.
/// No final file is exposed on emitter/flush/sync/limit/collision errors. This
/// retains the existing plain-path checks, not protection against arbitrary
/// concurrent replacement of an already checked parent directory.
pub(crate) fn save_new_with(
    root: &Path,
    path: &Path,
    limit: usize,
    emit: impl FnOnce(&mut dyn Write) -> Result<(), String>,
) -> Result<(), String> {
    let output = checked_output(root, path)?;
    let mut temp = tempfile::NamedTempFile::new_in(output.parent().ok_or("Missing output parent")?)
        .map_err(|e| e.to_string())?;
    let mut writer = LimitedWriter {
        inner: &mut temp,
        remaining: limit,
    };
    emit(&mut writer)?;
    writer.flush().map_err(|e| e.to_string())?;
    temp.as_file().sync_all().map_err(|e| e.to_string())?;
    checked_output(root, &output)?;
    temp.persist_noclobber(output).map_err(|e| e.to_string())?;
    Ok(())
}

struct LimitedWriter<W> {
    inner: W,
    remaining: usize,
}
impl<W: Write> Write for LimitedWriter<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.remaining {
            return Err(io::Error::other("Stream exceeds publication byte budget"));
        }
        let written = self.inner.write(bytes)?;
        self.remaining -= written;
        Ok(written)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_publication_never_leaves_partial_or_overwrites() {
        let source = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let root = plain_directory(source.path()).unwrap();
        let output = target.path().join("report.json");
        assert!(save_json_new(&vec!["too large"; 100], &root, &output, 16).is_err());
        assert!(!output.exists());
        assert_eq!(fs::read_dir(target.path()).unwrap().count(), 0);
        save_json_new(&vec!["ok"], &root, &output, 128).unwrap();
        let before = fs::read(&output).unwrap();
        assert!(save_json_new(&vec!["replace"], &root, &output, 128).is_err());
        assert_eq!(fs::read(output).unwrap(), before);
    }

    #[test]
    fn binary_publication_preserves_exact_bytes_and_json_keeps_pretty_lf() {
        let source = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let root = plain_directory(source.path()).unwrap();
        let output = target.path().join("cache.bin");
        let bytes = [0, 1, 2, 255];
        save_new_with(&root, &output, bytes.len(), |w| {
            w.write_all(&bytes).map_err(|e| e.to_string())
        })
        .unwrap();
        assert_eq!(fs::read(output).unwrap(), bytes);
        let json = target.path().join("report.json");
        save_json_new(&vec!["ok"], &root, &json, 128).unwrap();
        assert_eq!(fs::read(json).unwrap(), b"[\n  \"ok\"\n]\n");
    }

    #[test]
    fn partial_callback_and_limit_errors_remove_temporary_files() {
        let source = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let root = plain_directory(source.path()).unwrap();
        let output = target.path().join("cache.bin");
        for fail_callback in [false, true] {
            let result = save_new_with(&root, &output, 3, |w| {
                w.write_all(b"ab").map_err(|e| e.to_string())?;
                if fail_callback {
                    return Err("deliberate emitter failure".into());
                }
                w.write_all(b"cd").map_err(|e| e.to_string())
            });
            assert!(result.is_err());
            assert!(!output.exists());
            assert_eq!(fs::read_dir(target.path()).unwrap().count(), 0);
        }
    }

    #[test]
    fn destination_collision_during_emit_preserves_new_sentinel() {
        let source = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let root = plain_directory(source.path()).unwrap();
        let output = target.path().join("cache.bin");
        assert!(
            save_new_with(&root, &output, 16, |w| {
                w.write_all(b"candidate").map_err(|e| e.to_string())?;
                fs::write(&output, b"sentinel").map_err(|e| e.to_string())
            })
            .is_err()
        );
        assert_eq!(fs::read(&output).unwrap(), b"sentinel");
        assert_eq!(fs::read_dir(target.path()).unwrap().count(), 1);
        let mut called = false;
        assert!(
            save_new_with(&root, &output, 16, |_| {
                called = true;
                Ok(())
            })
            .is_err()
        );
        assert!(!called);
        assert_eq!(fs::read(output).unwrap(), b"sentinel");
    }

    #[test]
    fn source_root_and_ambiguous_names_reject_before_emitter() {
        let source = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let root = plain_directory(source.path()).unwrap();
        for path in [
            root.join("new.bin"),
            target.path().join("bad.bin:stream"),
            target.path().join("trailing."),
        ] {
            let mut called = false;
            assert!(
                save_new_with(&root, &path, 8, |_| {
                    called = true;
                    Ok(())
                })
                .is_err()
            );
            assert!(!called);
        }
        assert_eq!(fs::read_dir(source.path()).unwrap().count(), 0);
        assert_eq!(fs::read_dir(target.path()).unwrap().count(), 0);
    }
}
