//! A single disk worker prepares immutable collision windows. At most one
//! request is outstanding and at most one speculative window is retained.
//! Only a real region transition waits for a missing result. Speculation
//! cannot advance the world clock or replace a validated generation.
use crate::save::{invalid, read_bounded};
use crossbeam_channel::{Receiver, Sender, bounded};
use native_engine::{
    Obstacles, RegionCoordinate as Key,
    regions::{Centers, GUARD, Region, Window},
    simulation::{Scene, Session},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
    sync::Arc,
    thread::{self, JoinHandle},
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    key: Key,
    sha256: [u8; 32],
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    schema: u8,
    regions: Vec<Entry>,
}
#[derive(Default, Debug, Clone, Copy)]
pub struct Stats {
    pub reads: u64,
    pub hits: u64,
    pub evictions: u64,
    pub resident: usize,
}
/// All completed work observed so far, including failed and discarded
/// requests. Call finish() for final totals including an unread prediction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Work {
    pub requests: u64,
    pub failures: u64,
    pub attempted_files: u64,
    pub read_files: u64,
    pub read_bytes: u64,
}

// A proposal borrows the last accepted snapshot. Even a completely prepared
// wrong prediction cannot evict a file from the active player's cache.
#[derive(Default)]
struct Cache {
    live: BTreeMap<Key, Arc<Region>>,
    stats: Stats,
}

struct Reader {
    base: Obstacles,
    root: PathBuf,
    index: BTreeMap<Key, [u8; 32]>,
    work: Work,
}
impl Reader {
    fn open(path: &Path, base: Obstacles) -> io::Result<(Self, [u8; 32])> {
        let bytes = read_bounded(path, 1 << 20)?;
        let index: Index = serde_json::from_slice(&bytes)?;
        if index.schema != 1
            || index.regions.len() > 4096
            || index.regions.iter().any(|e| !e.key.valid())
            || index.regions.windows(2).any(|p| p[0].key >= p[1].key)
        {
            return Err(invalid("invalid region index"));
        }
        let root = path
            .canonicalize()?
            .parent()
            .ok_or_else(|| invalid("missing region directory"))?
            .to_path_buf();
        Ok((
            Self {
                base,
                root,
                index: index
                    .regions
                    .into_iter()
                    .map(|e| (e.key, e.sha256))
                    .collect(),
                work: Work::default(),
            },
            Sha256::digest(bytes).into(),
        ))
    }
    fn load(&mut self, key: Key, hash: [u8; 32]) -> io::Result<Region> {
        self.work.attempted_files += 1;
        let path = self.root.join(format!("{}-{}.json", key.x, key.y));
        if path.canonicalize()?.parent() != Some(self.root.as_path()) {
            return Err(invalid("region outside directory"));
        }
        let data = read_bounded(&path, 128 << 10)?;
        self.work.read_files += 1;
        self.work.read_bytes += data.len() as u64;
        if <[u8; 32]>::from(Sha256::digest(&data)) != hash {
            return Err(invalid("bad region digest"));
        }
        let r: Region = serde_json::from_slice(&data)?;
        if r.key != key || !r.valid() {
            return Err(invalid("bad region bounds or identity"));
        }
        Ok(r)
    }
    fn prepare(&mut self, centers: Centers, accepted: &Cache) -> io::Result<(Window, Arc<Cache>)> {
        let mut next = BTreeMap::new();
        let mut stats = accepted.stats;
        for &center in centers.keys() {
            for x in center.x.saturating_sub(GUARD)
                ..=center
                    .x
                    .saturating_add(GUARD)
                    .min(native_engine::WORLD_SIZE - 1)
            {
                for y in center.y.saturating_sub(GUARD)
                    ..=center
                        .y
                        .saturating_add(GUARD)
                        .min(native_engine::WORLD_SIZE - 1)
                {
                    let key = Key { x, y };
                    if next.contains_key(&key) {
                        continue;
                    }
                    let Some(&hash) = self.index.get(&key) else {
                        continue;
                    };
                    let region = if let Some(r) = accepted.live.get(&key) {
                        stats.hits += 1;
                        Arc::clone(r)
                    } else {
                        stats.reads += 1;
                        Arc::new(self.load(key, hash).map_err(|error| {
                            io::Error::new(
                                error.kind(),
                                format!("region {}-{}.json: {error}", key.x, key.y),
                            )
                        })?)
                    };
                    next.insert(key, region);
                }
            }
        }
        let window = Window::around(centers, &self.base, next.values().map(AsRef::as_ref))
            .ok_or_else(|| invalid("bad region window"))?;
        stats.evictions += accepted
            .live
            .keys()
            .filter(|k| !next.contains_key(k))
            .count() as u64;
        stats.resident = next.len();
        Ok((window, Arc::new(Cache { live: next, stats })))
    }
}
struct Reply {
    result: io::Result<(Window, Arc<Cache>)>,
    work: Work,
}
pub struct Stream {
    digest: [u8; 32],
    tx: Option<Sender<(Centers, Arc<Cache>)>>,
    rx: Receiver<Reply>,
    worker: Option<JoinHandle<Work>>,
    current: Option<Window>,
    requested: Option<Centers>,
    accepted: Arc<Cache>,
    work: Work,
}
impl Stream {
    pub fn open(path: &Path, base: Obstacles) -> io::Result<Self> {
        let (mut reader, digest) = Reader::open(path, base)?;
        let (tx, requests) = bounded::<(Centers, Arc<Cache>)>(1);
        let (results, rx) = bounded(1);
        let worker = thread::Builder::new()
            .name("region-loader".into())
            .spawn(move || {
                for (key, accepted) in requests {
                    reader.work.requests += 1;
                    let result = reader.prepare(key, &accepted);
                    if result.is_err() {
                        reader.work.failures += 1;
                    }
                    if results
                        .send(Reply {
                            result,
                            work: reader.work,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
                reader.work
            })?;
        Ok(Self {
            digest,
            tx: Some(tx),
            rx,
            worker: Some(worker),
            current: None,
            requested: None,
            accepted: Arc::default(),
            work: Work::default(),
        })
    }
    pub fn digest(&self) -> [u8; 32] {
        self.digest
    }
    /// Only accepted windows contribute to these cache statistics.
    pub fn stats(&self) -> Stats {
        self.accepted.stats
    }
    pub fn work(&self) -> Work {
        self.work
    }

    fn observe(&mut self, reply: Reply, adopt: bool) -> io::Result<()> {
        self.requested = None;
        self.work = reply.work;
        if adopt {
            let (window, cache) = reply.result?;
            self.current = Some(window);
            self.accepted = cache;
        }
        Ok(())
    }

    fn wait_for_transition(&mut self, center: Centers) -> io::Result<()> {
        let reply = self
            .rx
            .recv()
            .map_err(|_| invalid("region worker stopped"))?;
        self.observe(reply, self.requested == Some(center))
    }
    fn request(&mut self, key: Centers) -> io::Result<()> {
        self.tx
            .as_ref()
            .ok_or_else(|| invalid("stream stopped"))?
            .try_send((key, Arc::clone(&self.accepted)))
            .map_err(|_| invalid("region queue unavailable"))?;
        self.requested = Some(key);
        Ok(())
    }
    pub fn prepare(&mut self, pos: [f32; 3], velocity: [f32; 3]) -> io::Result<&Window> {
        self.prepare_players(&[(pos, velocity)])
    }

    /// Build one ordered union. A late read or a failed lookahead cannot
    /// replace an earlier valid generation for just some of the players.
    pub fn prepare_players(&mut self, players: &[([f32; 3], [f32; 3])]) -> io::Result<&Window> {
        let mut keys = [Key { x: 0, y: 0 }; native_engine::simulation::MAX_PLAYERS];
        let mut ahead = keys;
        if players.is_empty() || players.len() > keys.len() {
            return Err(invalid("invalid region player count"));
        }
        for (i, &(pos, v)) in players.iter().enumerate() {
            let here = Key::checked(pos).ok_or_else(|| invalid("region outside world"))?;
            keys[i] = here;
            ahead[i] = Key::checked(std::array::from_fn(|axis| pos[axis] + v[axis]))
                .filter(|&next| next.distance(here) == 1)
                .unwrap_or(here);
        }
        let union = |all: &[Key]| {
            Centers::from_keys(all[..players.len()].iter().copied())
                .ok_or_else(|| invalid("invalid region set"))
        };
        let center = union(&keys)?;
        let ahead = union(&ahead)?;
        if self.current.as_ref().is_none_or(|w| w.centers() != center) {
            if self.requested.is_some() {
                self.wait_for_transition(center)?;
            }
            if self.current.as_ref().is_none_or(|w| w.centers() != center) {
                self.request(center)?;
                self.wait_for_transition(center)?;
            }
        } else if ahead != center && self.requested.is_some_and(|target| target != ahead) {
            // A reversal should not block an ordinary tick. Keep a matching
            // result or any in-flight request, drain only a stale ready one.
            match self.rx.try_recv() {
                Ok(reply) => self.observe(reply, false)?,
                Err(crossbeam_channel::TryRecvError::Empty) => {}
                Err(crossbeam_channel::TryRecvError::Disconnected) => {
                    return Err(invalid("region worker stopped"));
                }
            }
        }
        // A one-second lookahead is only a hint. Stale results are discarded.
        if self.requested.is_none() && ahead != center {
            self.request(ahead)?;
        }
        self.current
            .as_ref()
            .ok_or_else(|| invalid("missing current region"))
    }
    pub fn finish(&mut self) -> io::Result<()> {
        // A single outstanding request always has room for its single reply.
        self.tx.take();
        if let Some(worker) = self.worker.take() {
            self.work = worker
                .join()
                .map_err(|_| invalid("region worker panicked"))?;
            // No speculative window or cache goes live during shutdown.
            let _ = self.rx.try_recv();
            self.requested = None;
        }
        Ok(())
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

pub(crate) fn at_tick(tick: u64, error: io::Error) -> io::Error {
    io::Error::new(
        error.kind(),
        format!("Tick {tick} region preparation: {error}"),
    )
}

pub fn scene<'a>(
    stream: Option<&'a mut Stream>,
    game: &Session,
    command: native_engine::simulation::Command,
) -> io::Result<Scene<'a>> {
    let Some(s) = stream else {
        return Ok(Scene::default());
    };
    let (position, velocity) = game.region_request(command);
    Ok(Scene {
        regions: Some(
            s.prepare(position, velocity)
                .map_err(|error| at_tick(game.world().tick.saturating_add(1), error))?,
        ),
        ..Scene::default()
    })
}

#[cfg(test)]
mod tests;
