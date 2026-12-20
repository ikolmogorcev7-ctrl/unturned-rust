//! A single writer owns an immutable snapshot. The final path is never opened
//! for truncation. Old raw World v1 JSON is migrated on the next save.
use native_engine::World;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    thread::{self, JoinHandle},
};
use tempfile::NamedTempFile;

pub(crate) const MAX_SAVE: u64 = 64 << 20;
const MAX_ENTRIES: usize = 262_144;
const FORMAT: u32 = 2;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    format: u32,
    sha256: String,
    world: World,
}

pub(crate) fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub(crate) fn validate(world: &World) -> io::Result<()> {
    if world.bodies.len() > MAX_ENTRIES || world.obstacles.len() > MAX_ENTRIES {
        return Err(invalid("world count exceeds save limit"));
    }
    world.validate().map_err(io::Error::other)
}

pub fn read_bounded(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let f = File::open(path)?;
    let meta = f.metadata()?;
    if !meta.is_file() || meta.len() > limit {
        return Err(invalid("invalid input length"));
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(usize::try_from(meta.len()).map_err(io::Error::other)?)
        .map_err(io::Error::other)?;
    f.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != meta.len() {
        return Err(invalid("input changed while reading"));
    }
    Ok(bytes)
}
fn digest(world: &World) -> io::Result<String> {
    let mut sha = Sha256::new();
    serde_json::to_writer(&mut sha, world)?;
    Ok(format!("{:x}", sha.finalize()))
}

pub fn load(path: &Path) -> io::Result<World> {
    let bytes = read_bounded(path, MAX_SAVE)?;
    if let Ok(archive) = serde_json::from_slice::<Envelope>(&bytes) {
        validate(&archive.world)?;
        if archive.format != FORMAT || archive.sha256 != digest(&archive.world)? {
            return Err(invalid("unknown or damaged world archive"));
        }
        return Ok(archive.world);
    }
    let old: World = serde_json::from_slice(&bytes)?;
    validate(&old)?;
    Ok(old)
}

/// Named temporary file and destination are siblings on the same filesystem.
fn publish(path: &Path, write: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temp = NamedTempFile::new_in(parent)?;
    write(temp.as_file_mut())?;
    temp.as_file_mut().sync_all()?;
    temp.persist(path).map_err(|e| e.error)?;
    #[cfg(unix)]
    File::open(parent)?.sync_all()?;
    Ok(())
}
fn store(path: &Path, world: World) -> io::Result<()> {
    validate(&world)?;
    let archive = Envelope {
        format: FORMAT,
        sha256: digest(&world)?,
        world,
    };
    save_json(path, &archive)
}
pub(crate) fn save_json(path: &Path, archive: &impl Serialize) -> io::Result<()> {
    publish(path, |file| {
        let mut writer = io::BufWriter::new(file);
        serde_json::to_writer(&mut writer, archive)?;
        writer.flush()?;
        if writer.get_ref().metadata()?.len() > MAX_SAVE {
            return Err(invalid("world archive exceeds byte limit"));
        }
        Ok(())
    })
}

/// One in-flight write per owner. The next request returns WouldBlock while
/// the previous one is running. Completion or shutdown observes the I/O result.
#[derive(Default)]
pub struct Writer {
    worker: Option<JoinHandle<io::Result<()>>>,
}
impl Writer {
    pub fn submit(&mut self, path: PathBuf, world: World) -> io::Result<()> {
        self.job(move || store(&path, world))
    }
    pub(crate) fn job(
        &mut self,
        job: impl FnOnce() -> io::Result<()> + Send + 'static,
    ) -> io::Result<()> {
        if self.worker.as_ref().is_some_and(|job| !job.is_finished()) {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        self.finish()?;
        self.worker = Some(
            thread::Builder::new()
                .name("world-save".into())
                .spawn(job)?,
        );
        Ok(())
    }
    pub fn finish(&mut self) -> io::Result<()> {
        if let Some(worker) = self.worker.take() {
            worker
                .join()
                .map_err(|_| io::Error::other("save worker failed"))??;
        }
        Ok(())
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_snapshot_migrates_and_corruption_is_detected() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("save.json");
        let w = World::demo(37, 4);
        std::fs::write(&path, w.to_json().unwrap()).unwrap();
        let mut worker = Writer::default();
        worker.submit(path.clone(), load(&path).unwrap()).unwrap();
        worker.finish().unwrap();
        assert_eq!(load(&path).unwrap(), w);
        let mut archive: Envelope = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(archive.format, FORMAT);
        archive.world.tick += 1;
        std::fs::write(&path, serde_json::to_vec(&archive).unwrap()).unwrap();
        assert!(load(&path).is_err());
        archive.world.tick -= 1;
        archive.format += 1;
        std::fs::write(&path, serde_json::to_vec(&archive).unwrap()).unwrap();
        assert!(load(&path).is_err());
        std::fs::write(&path, b"{").unwrap();
        assert!(load(&path).is_err());
    }
    #[test]
    fn interrupted_write_and_worker_errors_preserve_last_good_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("state");
        let w = World::demo(55, 32);
        let mut writer = Writer::default();
        writer.submit(p.clone(), w.clone()).unwrap();
        drop(writer);
        assert!(
            publish(&p, |tmp| {
                tmp.write_all(b"partial")?;
                Err(io::ErrorKind::Interrupted.into())
            })
            .is_err()
        );
        assert_eq!(load(&p).unwrap(), w);
        let mut bad = w.clone();
        bad.bodies[0].position[0] = f32::NAN;
        let mut writer = Writer::default();
        writer.submit(p.clone(), bad).unwrap();
        assert!(writer.finish().is_err());
        assert_eq!(load(&p).unwrap(), w);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        assert!(read_bounded(&p, 2).is_err());
    }
}
