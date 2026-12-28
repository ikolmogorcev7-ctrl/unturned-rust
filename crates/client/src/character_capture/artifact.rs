use super::Result;
use std::{
    fs::{self, DirBuilder},
    io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_STAGE: AtomicU64 = AtomicU64::new(0);

/// Renderer::write_capture uses File::create. Give it a new private directory
/// in the output filesystem, then publish the finished file with create-new semantics.
pub(super) struct StagedPng {
    directory: PathBuf,
    pub staged: PathBuf,
    destination: PathBuf,
}

fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT also covers NTFS junctions.
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

fn output_path(root: &Path, requested: &Path) -> Result<PathBuf> {
    let name = requested.to_str().ok_or("Expected a UTF-8 PNG filename")?;
    let stem = name
        .strip_suffix(".png")
        .ok_or("Expected a .png filename")?;
    // Reject Windows device aliases even on hosts which permit them as filenames.
    let upper = stem.to_ascii_uppercase();
    let reserved = matches!(upper.as_str(), "CON" | "NUL" | "PRN" | "AUX")
        || matches!(
            upper.as_bytes(),
            [b'C', b'O', b'M', b'1'..=b'9'] | [b'L', b'P', b'T', b'1'..=b'9']
        );
    if reserved
        || stem.is_empty()
        || stem.len() > 128
        || !stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        || !root.is_absolute()
    {
        return Err("Supply a simple PNG name under the active agent output directory".into());
    }
    for ancestor in root.ancestors() {
        let metadata = fs::symlink_metadata(ancestor)?;
        if is_link(&metadata) || !metadata.is_dir() {
            return Err(
                "Capture root must be an ordinary directory without linked ancestors".into(),
            );
        }
    }
    let destination = root.canonicalize()?.join(name);
    match fs::symlink_metadata(&destination) {
        Ok(_) => Err("Capture destination already exists".into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(destination),
        Err(error) => Err(error.into()),
    }
}

fn output_root() -> Result<PathBuf> {
    Ok(std::env::var_os("UNTURNED_AGENT_OUTPUTS")
        .ok_or("Run character capture through tools/dev.ps1 -Gpu")?
        .into())
}

pub(crate) fn capture_destination(path: &Path) -> Result<PathBuf> {
    output_path(&output_root()?, path)
}

impl StagedPng {
    pub fn new(path: &Path) -> Result<Self> {
        Self::stage(&output_root()?, path)
    }

    fn stage(root: &Path, path: &Path) -> Result<Self> {
        let destination = output_path(root, path)?;
        let parent = destination.parent().ok_or("Missing capture directory")?;
        let mut builder = DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        // Keep the builder mutable on Windows too: never create missing parents.
        builder.recursive(false);
        for _ in 0..32 {
            let ticket = NEXT_STAGE.fetch_add(1, Ordering::Relaxed);
            let directory = parent.join(format!(
                ".character-capture-{}-{ticket}",
                std::process::id()
            ));
            match builder.create(&directory) {
                Ok(()) => {
                    let staged = directory.join("frame.png");
                    return Ok(Self {
                        directory,
                        staged,
                        destination,
                    });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error.into()),
            }
        }
        Err("Could not reserve a fresh staging directory next to the capture destination".into())
    }

    pub fn publish(&self) -> Result<()> {
        // hard_link fails atomically if another writer already published, and
        // does not expose a partly written destination on any earlier failure.
        fs::hard_link(&self.staged, &self.destination)?;
        Ok(())
    }
}

impl Drop for StagedPng {
    fn drop(&mut self) {
        for result in [
            fs::remove_file(&self.staged),
            fs::remove_dir(&self.directory),
        ] {
            if let Err(error) = result
                && error.kind() != io::ErrorKind::NotFound
            {
                eprintln!("Character capture staging cleanup failed: {error}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_redirects_and_existing_files_before_staging() {
        let root = tempfile::tempdir().unwrap();
        for bad in [
            "nuL.png",
            "COM1.png",
            "Lpt9.png",
            "../bad.png",
            "out/bad.png",
            r"C:\bad.png",
            r"\\host\bad.png",
            "out:bad.png",
            "bad.png.",
            ".png",
            "bad",
            "file.jpg",
            "file.png/",
        ] {
            assert!(
                StagedPng::stage(root.path(), Path::new(bad)).is_err(),
                "{bad}"
            );
        }
        let dest = root.path().join("frame.png");
        fs::write(&dest, b"saved").unwrap();
        assert!(StagedPng::stage(root.path(), Path::new("frame.png")).is_err());
        assert_eq!(fs::read(dest).unwrap(), b"saved");
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[test]
    fn publish_once_and_preserve_a_racing_writer() {
        let root = tempfile::tempdir().unwrap();
        let name = Path::new("frame.png");
        let first = StagedPng::stage(root.path(), name).unwrap();
        let second = StagedPng::stage(root.path(), name).unwrap();
        fs::write(&first.staged, b"first").unwrap();
        fs::write(&second.staged, b"second").unwrap();
        assert!(!root.path().join(name).exists());
        second.publish().unwrap();
        assert!(first.publish().is_err());
        drop((first, second));
        assert_eq!(fs::read(root.path().join(name)).unwrap(), b"second");
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }
}
