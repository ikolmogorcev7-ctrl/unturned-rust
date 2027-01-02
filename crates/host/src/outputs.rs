//! Validate all destinations before starting a device, worker or simulation.
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

fn location(path: &Path) -> io::Result<PathBuf> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::other("missing file name"))?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let parent = parent.canonicalize()?;
    #[cfg(windows)]
    {
        let text = name
            .to_str()
            .ok_or_else(|| io::Error::other("invalid output name"))?;
        if text.contains(':') || text.ends_with(['.', ' ']) {
            return Err(io::Error::other("ambiguous Windows file name"));
        }
        Ok(parent.join(text.to_uppercase()))
    }
    #[cfg(not(windows))]
    Ok(parent.join(name))
}

#[derive(Default)]
pub struct Plan {
    outputs: Vec<PathBuf>,
    pub(crate) slot: Slot,
}
impl Plan {
    /// The only mutable inputs are an explicitly resumed slot of the same kind.
    pub fn check(
        &mut self,
        path: Option<&Path>,
        slot: Option<&Path>,
        inputs: &[Option<&Path>],
    ) -> io::Result<()> {
        let Some(path) = path else { return Ok(()) };
        let key = location(path)?;
        if self.outputs.contains(&key) {
            return Err(io::Error::other(format!(
                "conflicting outputs at {}",
                path.display()
            )));
        }
        match fs::symlink_metadata(path) {
            Ok(m) => {
                if !m.is_file() || m.is_symlink() {
                    return Err(io::Error::other(format!(
                        "refusing to overwrite {}",
                        path.display()
                    )));
                }
                for input in inputs.iter().flatten() {
                    if same_file::is_same_file(input, path)? {
                        return Err(io::Error::other(format!(
                            "output conflicts with input {}",
                            input.display()
                        )));
                    }
                }
                let authorized = match slot {
                    Some(input) if location(input)? == key => same_file::is_same_file(input, path)?,
                    _ => false,
                };
                if !authorized {
                    return Err(io::Error::other(format!(
                        "refusing to overwrite an unrelated file {}",
                        path.display()
                    )));
                }
                self.slot = Slot::existing(path)?;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
        self.outputs.push(key);
        Ok(())
    }
}

pub fn report(path: &Path, text: &str) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(text.as_bytes())?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(path).map_err(|e| e.error)?;
    Ok(())
}

/// Remember the authorized file, not just its name. New destinations use
/// atomic no-replace. A publisher may subsequently replace its own version.
#[derive(Clone, Default)]
pub(crate) struct Slot(Option<Version>);
#[derive(Clone)]
struct Version {
    path: PathBuf,
    digest: [u8; 32],
}
impl Version {
    fn checked(path: &Path, file: &mut fs::File) -> io::Result<Self> {
        use sha2::{Digest, Sha256};
        use std::io::{Read, Seek};
        file.rewind()?;
        let mut sha = Sha256::new();
        if io::copy(&mut file.take(crate::save::MAX_SAVE + 1), &mut sha)? > crate::save::MAX_SAVE {
            return Err(io::Error::other("save slot exceeds byte limit"));
        }
        Ok(Self {
            path: path.to_owned(),
            digest: sha.finalize().into(),
        })
    }
}
/// Serialize publication while allowing an interrupted writer to release
/// the lock automatically. Windows cannot rename over an open destination.
#[cfg(windows)]
fn lock(path: &Path) -> io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    let mut name = path.as_os_str().to_os_string();
    name.push(".native-write-lock");
    const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x04000000;
    fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .open(name)
}
#[cfg(not(windows))]
fn lock(path: &Path) -> io::Result<fs::File> {
    let file = fs::File::open(path)?;
    fs2::FileExt::try_lock_exclusive(&file)?;
    Ok(file)
}
impl Slot {
    pub(crate) fn existing(path: &Path) -> io::Result<Self> {
        Ok(Self(Some(Version::checked(
            path,
            &mut fs::File::open(path)?,
        )?)))
    }
    pub(crate) fn publish(
        &mut self,
        path: &Path,
        mut temp: tempfile::NamedTempFile,
    ) -> io::Result<()> {
        let next = Version::checked(path, temp.as_file_mut())?;
        if let Some(previous) = self.0.as_ref().filter(|v| v.path == path) {
            let _guard = lock(path)?;
            let m = fs::symlink_metadata(path)?;
            if !m.is_file()
                || m.is_symlink()
                || Version::checked(path, &mut fs::File::open(path)?)?.digest != previous.digest
            {
                return Err(io::Error::other("save slot changed during play"));
            }
            #[cfg(test)]
            crate::save::interrupt::stop("locked");
            temp.persist(path).map_err(|e| e.error)?;
        } else {
            temp.persist_noclobber(path).map_err(|e| e.error)?;
        }
        #[cfg(test)]
        crate::save::interrupt::stop("published");
        self.0 = Some(next);
        Ok(())
    }
}
