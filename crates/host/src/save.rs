//! A single writer owns an immutable snapshot. The final path is never opened
//! for truncation. Old raw World v1 JSON is migrated on the next save.
use crate::outputs::Slot;
use native_engine::World;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
    thread::{self, JoinHandle},
};
use tempfile::NamedTempFile;

#[cfg(test)]
pub(crate) mod interrupt;

pub(crate) const MAX_SAVE: u64 = 64 << 20;
const MAX_ENTRIES: usize = 262_144;
const FORMAT: u32 = 2;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    avatar: Option<LocalPlayer>,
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
/// The standalone sandbox has no inventory profile. Games with a ruleset
/// use session_save, which includes inventory, drops and active commands.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalPlayer {
    pub player: native_engine::Player,
    pub desired: native_engine::PlayerStance,
    pub life: native_engine::life::Life,
    pub gestures: native_engine::gestures::HeldActions,
    pub yaw: f32,
    pub pitch: f32,
}
impl LocalPlayer {
    fn check(&self, tick: u64) -> io::Result<()> {
        if !self.life.valid_at(tick) {
            return Err(invalid("invalid local player clock"));
        }
        if !self.yaw.is_finite() || !self.pitch.is_finite() || !self.player.valid_for_restore(0) {
            return Err(invalid("invalid local player"));
        }
        Ok(())
    }
}
pub(crate) fn digest(world: &impl Serialize) -> io::Result<String> {
    let mut sha = Sha256::new();
    serde_json::to_writer(&mut sha, world)?;
    Ok(format!("{:x}", sha.finalize()))
}

pub fn load(path: &Path) -> io::Result<World> {
    load_local(path).map(|p| p.0)
}

pub fn load_local(path: &Path) -> io::Result<(World, Option<LocalPlayer>)> {
    let bytes = read_bounded(path, MAX_SAVE)?;
    if let Ok(archive) = serde_json::from_slice::<Envelope>(&bytes) {
        validate(&archive.world)?;
        let valid = match &archive.avatar {
            Some(data) => {
                data.check(archive.world.tick)?;
                archive.format == 3 && archive.sha256 == digest(&(&archive.world, data))?
            }
            None => archive.format == FORMAT && archive.sha256 == digest(&archive.world)?,
        };
        if !valid {
            return Err(invalid("unknown or damaged world archive"));
        }
        return Ok((archive.world, archive.avatar));
    }
    let old: World = serde_json::from_slice(&bytes)?;
    validate(&old)?;
    Ok((old, None))
}

/// Named temporary file and destination are siblings on the same filesystem.
fn publish(
    slot: &mut Slot,
    path: &Path,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temp = NamedTempFile::new_in(parent)?;
    write(temp.as_file_mut())?;
    temp.as_file_mut().sync_all()?;
    #[cfg(test)]
    interrupt::stop("synced");
    slot.publish(path, temp)?;
    #[cfg(unix)]
    File::open(parent)?.sync_all()?;
    Ok(())
}
fn store(slot: &mut Slot, path: &Path, world: World) -> io::Result<()> {
    validate(&world)?;
    let archive = Envelope {
        avatar: None,
        format: FORMAT,
        sha256: digest(&world)?,
        world,
    };
    save_json(slot, path, &archive)
}
pub(crate) fn save_json(slot: &mut Slot, path: &Path, archive: &impl Serialize) -> io::Result<()> {
    publish(slot, path, |file| write_json(file, archive))
}

fn write_json(file: &mut File, archive: &impl Serialize) -> io::Result<()> {
    #[cfg(test)]
    let mut writer = io::BufWriter::new(interrupt::sink(file));
    #[cfg(not(test))]
    let mut writer = io::BufWriter::new(&mut *file);
    serde_json::to_writer(&mut writer, archive)?;
    writer.flush()?;
    drop(writer);
    if file.metadata()?.len() > MAX_SAVE {
        return Err(invalid("world archive exceeds byte limit"));
    }
    Ok(())
}

/// Verify the actual staged bytes with the same reader as a subsequent
/// open. Release the snapshot before rebuilding any runtime indexes.
pub(crate) fn save_checked(
    slot: &mut Slot,
    path: &Path,
    archive: impl Serialize,
    check: impl FnOnce(io::BufReader<&mut File>) -> io::Result<()>,
) -> io::Result<()> {
    publish(slot, path, |file| {
        write_json(file, &archive)?;
        drop(archive);
        file.rewind()?;
        check(io::BufReader::new(file))
    })
}

/// One in-flight write per owner. The next request returns WouldBlock while
/// the previous one is running. Completion or shutdown observes the I/O result.
#[derive(Default)]
pub struct Writer {
    slot: Slot,
    worker: Option<JoinHandle<(Slot, io::Result<()>)>>,
}
impl Writer {
    pub fn from_plan(plan: crate::outputs::Plan) -> Self {
        Self {
            slot: plan.slot,
            worker: None,
        }
    }
    pub fn busy(&self) -> bool {
        self.worker.as_ref().is_some_and(|job| !job.is_finished())
    }
    pub fn submit_local(
        &mut self,
        path: PathBuf,
        world: World,
        data: LocalPlayer,
    ) -> io::Result<()> {
        self.job(move |slot| {
            validate(&world)?;
            data.check(world.tick)?;
            let sha256 = digest(&(&world, &data))?;
            save_json(
                slot,
                &path,
                &Envelope {
                    world,
                    avatar: Some(data),
                    format: 3,
                    sha256,
                },
            )
        })
    }
    pub fn submit(&mut self, path: PathBuf, world: World) -> io::Result<()> {
        self.job(move |slot| store(slot, &path, world))
    }
    pub(crate) fn job(
        &mut self,
        job: impl FnOnce(&mut Slot) -> io::Result<()> + Send + 'static,
    ) -> io::Result<()> {
        if self.busy() {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        self.finish()?;
        // A failed spawn must not turn a planned replacement into a new file.
        // Keep only the authorized token until we can join the actual worker.
        let mut slot = self.slot.clone();
        self.worker = Some(
            thread::Builder::new()
                .name("world-save".into())
                .spawn(move || {
                    let result = job(&mut slot);
                    (slot, result)
                })?,
        );
        Ok(())
    }
    pub fn finish(&mut self) -> io::Result<()> {
        if let Some(worker) = self.worker.take() {
            let (slot, result) = worker
                .join()
                .map_err(|_| io::Error::other("save worker failed"))?;
            // A write can even fail after publication (directory sync).
            // Preserve the writer's own version without trusting a new read.
            self.slot = slot;
            result?;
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
        let mut plan = crate::outputs::Plan::default();
        plan.check(Some(&path), Some(&path), &[]).unwrap();
        let mut worker = Writer::from_plan(plan);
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
    fn simultaneous_new_and_resumed_saves_never_overwrite_another_writer() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("slot");
        for first in [true, false] {
            let prepare = || {
                let mut plan = crate::outputs::Plan::default();
                plan.check(Some(&p), (!first).then_some(p.as_path()), &[])
                    .unwrap();
                Writer::from_plan(plan)
            };
            let mut a = prepare();
            let mut b = prepare();
            let mut w = World::demo(1, 1);
            w.tick = 10;
            a.submit(p.clone(), w.clone()).unwrap();
            a.finish().unwrap();
            w.tick = 20;
            b.submit(p.clone(), w.clone()).unwrap();
            assert!(b.finish().is_err());
            assert_eq!(load(&p).unwrap().tick, 10);
            a.submit(p.clone(), w).unwrap();
            a.finish().unwrap();
            assert_eq!(load(&p).unwrap().tick, 20);
        }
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
            publish(&mut Slot::default(), &p, |tmp| {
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

#[cfg(test)]
mod retry {
    use super::*;
    use crate::outputs::Plan;

    #[test]
    fn retry_after_io_error_may_replace_only_the_previously_authorized_version() {
        for intervening in [false, true] {
            let d = tempfile::tempdir().unwrap();
            let path = d.path().join("old");
            let mut original = Writer::default();
            let world = World::demo(42, 0);
            original.submit(path.clone(), world.clone()).unwrap();
            original.finish().unwrap();
            let authorized = || {
                let mut plan = Plan::default();
                plan.check(Some(&path), Some(&path), &[]).unwrap();
                Writer::from_plan(plan)
            };
            let mut first = authorized();
            let target = path.clone();
            first
                .job(move |slot| {
                    publish(slot, &target, |tmp| {
                        tmp.write_all(b"first byte")?;
                        Err(io::Error::other("simulated device error"))
                    })
                })
                .unwrap();
            assert!(
                first
                    .finish()
                    .unwrap_err()
                    .to_string()
                    .contains("simulated device error")
            );
            if intervening {
                let mut second = authorized();
                let mut next = world.clone();
                next.tick = 12;
                second.submit(path.clone(), next).unwrap();
                second.finish().unwrap();
            }
            let before = std::fs::read(&path).unwrap();
            let mut last = world;
            last.tick = 13;
            first.submit(path.clone(), last).unwrap();
            let result = first.finish();
            if intervening {
                assert!(result.unwrap_err().to_string().contains("slot changed"));
                assert_eq!(std::fs::read(&path).unwrap(), before);
            } else {
                result.unwrap();
                assert_ne!(std::fs::read(&path).unwrap(), before);
            }
        }
    }
}
