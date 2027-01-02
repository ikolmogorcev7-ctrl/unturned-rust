//! One checked index moves with the cache. Only the worker loads or evicts.
//! An idle owner can reuse a resident entry without a thread round trip.
//! A Lease pins its model and all reachable parts until dropped.
//! Keep leases through presentation (including pending frames and portraits).
#[path = "cache/seed.rs"]
mod seed;
use super::{
    Error, HeldBank, HeldItem, Result,
    load::{Budget, Catalog, Pool, RETAINED_LIMIT, allocate},
    manifest::Table,
};
pub(crate) use seed::Seed;
use std::{
    mem::size_of,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError},
    },
    thread::{self, JoinHandle},
};

#[derive(Clone)]
pub struct Lease {
    item: Arc<HeldItem>,
    generation: Arc<str>,
}
impl Lease {
    pub fn item(&self) -> &HeldItem {
        &self.item
    }
    pub fn generation(&self) -> &str {
        &self.generation
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub budget: usize,
    /// Catalog, generation key and preallocated lookup tables.
    pub fixed_bytes: usize,
    /// Fixed bytes plus unique resident allocations. Excludes temporary
    /// decoding, worker stack, allocator headers and consumer-owned outputs.
    pub resident_bytes: usize,
    pub high_water_bytes: usize,
    /// Maximum simultaneous charge for published data and the decoded
    /// candidate, including candidates rejected before publication.
    pub peak_with_candidate: usize,
    /// Conservative serialized input plus candidate peak. An RGBA file
    /// adopted by the candidate can appear in both parts of this bound.
    pub staging_peak: usize,
    pub peak_with_input: usize,
    pub items: usize,
    pub pinned: usize,
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
    /// Successfully authenticated files (including the index).
    pub files: u64,
    pub bytes_read: u64,
    /// JSON decode attempts, including the index. Raw RGBA needs no decoder.
    pub decodes: u64,
}

struct Entry {
    item: Arc<HeldItem>,
    last: u64,
}

pub struct HeldCache {
    catalog: Catalog,
    pool: Pool,
    entries: Vec<Option<Entry>>,
    generation: Arc<str>,
    stats: Stats,
    clock: u64,
}

impl HeldBank {
    /// Synchronous construction for tools and the worker only. As with load,
    /// the package root must be stable and the digest from a trusted source.
    pub fn open_cache(index: &Path, sha256: &str, budget: usize) -> Result<HeldCache> {
        if budget > RETAINED_LIMIT {
            return Err(Error::CacheBudget {
                limit: RETAINED_LIMIT,
                needed: budget,
            });
        }
        let catalog = Catalog::open(index, sha256)?;
        let pool = Pool::new(&catalog.index)?;
        HeldCache::from_checked(catalog, pool, sha256, budget)
    }
}
impl HeldCache {
    fn from_checked(catalog: Catalog, pool: Pool, sha256: &str, budget: usize) -> Result<Self> {
        let mut entries = allocate(catalog.index.items.len())?;
        entries.resize_with(catalog.index.items.len(), || None);
        let mut cache = HeldCache {
            stats: Stats {
                budget,
                files: 1,
                decodes: 1,
                bytes_read: catalog.usage.bytes_read as u64,
                ..Stats::default()
            },
            catalog,
            pool,
            entries,
            generation: Arc::from(sha256),
            clock: 0,
        };
        let fixed = cache.fixed_cost()?;
        cache.stats.fixed_bytes = fixed;
        cache.stats.staging_peak = cache.catalog.usage.largest_read;
        cache.stats.peak_with_input = fixed.saturating_add(cache.stats.staging_peak);
        cache.publish(fixed);
        Ok(cache)
    }
}

const ARC_HEADER: usize = 2 * size_of::<usize>();
fn table_cost<T>(b: &mut Budget, t: &Table<T>, fields: impl Fn(&T) -> usize) -> Result<()> {
    b.vec(&t.0)?;
    for (key, value) in &t.0 {
        b.charge(key.capacity() + fields(value))?;
    }
    Ok(())
}
fn optional(s: &Option<String>) -> usize {
    s.as_ref().map_or(0, String::capacity)
}
fn capacity<T>(v: &Vec<T>) -> usize {
    v.capacity() * size_of::<T>()
}

impl HeldCache {
    // All lengths here are bounded by the authenticated index, manifest
    // limits and decoder caps. Account spare capacity, not serialized length.
    fn fixed_cost(&self) -> Result<usize> {
        let mut b = Budget(0, Some(self.stats.budget));
        b.charge(
            size_of::<Self>() + ARC_HEADER + self.generation.len() + self.catalog.root.capacity(),
        )?;
        let p = &self.pool;
        b.vec(&self.entries)?;
        b.vec(&p.meshes)?;
        b.vec(&p.materials)?;
        b.vec(&p.textures)?;
        b.vec(&p.models)?;
        b.vec(&p.clips)?;
        let h = &self.catalog.index;
        b.charge(h.catalog_sha256.capacity())?;
        b.vec(&h.items.0)?;
        for i in h.items.iter() {
            for field in [
                &i.guid,
                &i.r#type,
                &i.kind,
                &i.model,
                &i.instance_name,
                &i.animation_source,
                &i.animation_path_id,
            ] {
                b.charge(field.capacity())?;
            }
            b.vec(&i.actions.0)?;
            for a in i.actions.iter() {
                b.charge(a.clip.capacity())?;
                b.vec(&a.bindings.0)?;
            }
        }
        for t in [&h.models, &h.meshes, &h.clips] {
            table_cost(&mut b, t, |x| {
                x.file.capacity()
                    + x.sha256.capacity()
                    + x.source_sha256.capacity()
                    + optional(&x.guid)
                    + optional(&x.path_id)
            })?;
        }
        table_cost(&mut b, &h.textures, |x| {
            x.file.capacity() + x.sha256.capacity() + x.source_sha256.capacity()
        })?;
        table_cost(&mut b, &h.materials, |x| {
            x.shader.capacity()
                + x.source_sha256.capacity()
                + optional(&x.texture)
                + x.forward.as_ref().map_or(0, |f| {
                    f.shader_id.capacity()
                        + f.shader_sha256.capacity()
                        + f.keywords[0].capacity()
                        + f.source_sha256.capacity()
                })
        })?;
        Ok(b.0)
    }
    pub fn generation(&self) -> &str {
        &self.generation
    }
    pub fn stats(&self) -> Stats {
        Stats {
            pinned: self
                .entries
                .iter()
                .flatten()
                .filter(|e| Arc::strong_count(&e.item) > 1)
                .count(),
            ..self.stats
        }
    }
    fn publish(&mut self, bytes: usize) {
        self.stats.resident_bytes = bytes;
        self.stats.peak_with_candidate = self.stats.peak_with_candidate.max(bytes);
        self.stats.high_water_bytes = self.stats.high_water_bytes.max(bytes);
    }

    fn index_of(&self, id: u16) -> Result<usize> {
        self.catalog
            .index
            .items
            .binary_search_by_key(&id, |x| x.id)
            .map_err(|_| Error::MissingItem(id))
    }

    fn advance(&mut self) -> Result<()> {
        self.clock = self
            .clock
            .checked_add(1)
            .ok_or(Error::Invalid("held request sequence exhausted"))?;
        Ok(())
    }

    // Only the hit may advance the clock here. A worker miss is charged once.
    fn resident(&mut self, i: usize) -> Result<Option<Lease>> {
        if self.entries[i].is_none() {
            return Ok(None);
        }
        self.advance()?;
        let e = self.entries[i].as_mut().expect("checked resident entry");
        e.last = self.clock;
        self.stats.hits = self.stats.hits.saturating_add(1);
        Ok(Some(Lease {
            item: e.item.clone(),
            generation: self.generation.clone(),
        }))
    }

    /// Synchronous, including potentially slow disk access. Use HeldLoader
    /// from a frame loop. Failure never replaces a leased definition.
    pub fn request(&mut self, id: u16) -> Result<Lease> {
        let i = self.index_of(id)?;
        if let Some(lease) = self.resident(i)? {
            return Ok(lease);
        }
        self.advance()?;
        self.stats.misses = self.stats.misses.saturating_add(1);
        // Keep the last working set until a validated replacement exists.
        // Staging is bounded independently by the same byte ceiling minus
        // fixed storage. Loader borrows the tables, it never clones the index.
        let mut l = self.pool.loader(&self.catalog);
        l.budget = Budget(self.stats.fixed_bytes, Some(self.stats.budget));
        let result = l
            .item(&self.catalog.index.items[i])
            .and_then(|item| l.budget.shared(item));
        self.stats.files = self.stats.files.saturating_add(l.usage.files as u64);
        self.stats.bytes_read = self
            .stats
            .bytes_read
            .saturating_add(l.usage.bytes_read as u64);
        self.stats.decodes = self.stats.decodes.saturating_add(l.decodes as u64);
        let added = l.budget.0 - self.stats.fixed_bytes;
        let staging = added.saturating_add(l.usage.largest_read);
        self.stats.staging_peak = self.stats.staging_peak.max(staging);
        self.stats.peak_with_input = self
            .stats
            .peak_with_input
            .max(self.stats.resident_bytes.saturating_add(staging));
        self.stats.peak_with_candidate = self
            .stats
            .peak_with_candidate
            .max(self.stats.resident_bytes.saturating_add(added));
        let item = match result {
            Ok(item) => item,
            Err(e) => {
                // Also discard dependencies inserted before a failed check.
                self.sweep();
                return Err(e);
            }
        };
        let mut needed = self.stats.resident_bytes.saturating_add(added);
        if needed > self.stats.budget {
            // The candidate holds strong references while we sweep. LOD1-only
            // validation data can be freed before dropping any usable item.
            self.sweep();
            needed = self.stats.resident_bytes + item_cost(&item);
            let plan = self.plan(needed, self.stats.budget);
            let Ok(victims) = plan else {
                drop(item);
                self.sweep();
                return Err(Error::CacheBudget {
                    limit: self.stats.budget,
                    needed,
                });
            };
            for victim in victims {
                self.remove(victim);
            }
            self.sweep();
            needed = self.stats.resident_bytes + item_cost(&item);
            debug_assert!(needed <= self.stats.budget);
        }
        self.entries[i] = Some(Entry {
            item: item.clone(),
            last: self.clock,
        });
        self.stats.items += 1;
        self.publish(needed);
        Ok(Lease {
            item,
            generation: self.generation.clone(),
        })
    }
    fn remove(&mut self, k: usize) {
        self.entries[k] = None;
        self.stats.items -= 1;
        self.stats.evictions = self.stats.evictions.saturating_add(1);
    }
    /// Drop unused entries. A consumer may also have cloned a mesh, material
    /// or texture Arc from a part. Keep charging those until actually free.
    pub fn trim(&mut self) {
        for k in 0..self.entries.len() {
            if self.entries[k]
                .as_ref()
                .is_some_and(|e| Arc::strong_count(&e.item) == 1)
            {
                self.remove(k);
            }
        }
        self.sweep();
    }

    // Only on pressure, trim or a failed load. Release parents before leaves.
    // The dependency slots are unique by preflight, even for shared subtrees.
    fn sweep(&mut self) {
        let mut bytes = self.stats.fixed_bytes;
        for e in self.entries.iter().flatten() {
            bytes += item_cost(&e.item);
        }
        let p = &mut self.pool;
        bytes += retain(&mut p.models, models_heap);
        for slot in &mut p.clips {
            if let Some((c, n)) = slot {
                if Arc::get_mut(c).is_some() {
                    *slot = None;
                } else {
                    bytes += *n;
                }
            }
        }
        bytes += retain(&mut p.meshes, meshes_heap);
        bytes += retain(&mut p.materials, |m| m.shader.capacity());
        bytes += retain(&mut p.textures, |t| capacity(&t.rgba));
        self.stats.resident_bytes = bytes;
    }
}

fn models_heap(m: &super::Model) -> usize {
    capacity(&m.parts)
        + capacity(&m.nodes)
        + m.nodes.iter().map(|n| n.name.capacity()).sum::<usize>()
        + m.anchor.as_ref().map_or(0, |a| {
            ARC_HEADER
                + size_of_val(&**a)
                + a.model_guid.capacity()
                + a.prefab_path.capacity()
                + capacity(&a.chain)
        })
}
fn meshes_heap(m: &super::Mesh) -> usize {
    capacity(&m.vertices)
        + capacity(&m.indices)
        + capacity(&m.uv)
        + m.colors_unorm8.as_ref().map_or(0, capacity)
}

// Simulate only reference releases. The pool owns one reference to each
// dependency. A candidate, another item, or an external handle may own more.
// Weak references are conservative pins, just like Arc::get_mut in sweep.
#[derive(Default)]
struct Releases(std::collections::HashMap<*const (), usize>);
impl Releases {
    fn last<T>(&mut self, value: &Arc<T>) -> bool {
        let n = self.0.entry(Arc::as_ptr(value).cast()).or_default();
        *n += 1;
        Arc::weak_count(value) == 0 && Arc::strong_count(value) == *n + 1
    }
}
fn cost<T>(_: &T, heap: usize) -> usize {
    ARC_HEADER + size_of::<T>() + heap
}

impl HeldCache {
    fn plan(&self, mut needed: usize, limit: usize) -> std::result::Result<Vec<usize>, ()> {
        if needed <= limit {
            return Ok(Vec::new());
        }
        let mut order: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let e = e.as_ref()?;
                (Arc::strong_count(&e.item) == 1 && Arc::weak_count(&e.item) == 0)
                    .then_some((e.last, i))
            })
            .collect();
        order.sort_unstable();
        let mut refs = Releases::default();
        let mut victims = Vec::new();
        for (_, index) in order {
            let item = &self.entries[index].as_ref().unwrap().item;
            victims.push(index);
            needed -= item_cost(item);
            let model = &item.model;
            if refs.last(model) {
                needed -= cost(model.as_ref(), models_heap(model));
                for part in &model.parts {
                    if refs.last(&part.mesh) {
                        needed -= cost(part.mesh.as_ref(), meshes_heap(&part.mesh));
                    }
                    let material = &part.material;
                    if refs.last(material) {
                        needed -= cost(material.as_ref(), material.shader.capacity());
                        if let Some(texture) = &material.texture
                            && refs.last(texture)
                        {
                            needed -= cost(texture.as_ref(), capacity(&texture.rgba));
                        }
                    }
                }
            }
            for a in &item.actions {
                if refs.last(&a.clip) {
                    let (_, bytes) = self
                        .pool
                        .clips
                        .iter()
                        .flatten()
                        .find(|(clip, _)| Arc::ptr_eq(clip, &a.clip))
                        .ok_or(())?;
                    needed -= bytes;
                }
            }
            if needed <= limit {
                return Ok(victims);
            }
        }
        Err(())
    }
}

fn item_cost(item: &HeldItem) -> usize {
    ARC_HEADER
        + size_of::<HeldItem>()
        + item.guid.capacity()
        + item.instance_name.capacity()
        + capacity(&item.actions)
        + item
            .actions
            .iter()
            .map(|a| capacity(&a.bindings))
            .sum::<usize>()
}
fn retain<T>(slots: &mut [Option<Arc<T>>], heap: impl Fn(&T) -> usize) -> usize {
    let mut total = 0;
    for slot in slots {
        if let Some(p) = slot {
            if Arc::get_mut(p).is_some() {
                *slot = None;
            } else {
                total += ARC_HEADER + size_of::<T>() + heap(p);
            }
        }
    }
    total
}

/// One outstanding command including an unread reply. Coalesce obsolete
/// selections on the caller side, and check the returned ID before switching.
/// Shutdown and Drop both join the worker. Destroy it outside the frame loop.
pub struct HeldLoader {
    worker: Option<Worker>,
    busy: bool,
    cache: Owner,
}
// A command transfers the only owner, even on a failed open or request.
// No lock, snapshot or second set of pins on the presentation thread.
type Owner = Option<Box<HeldCache>>;
struct Worker {
    tx: SyncSender<(Command, Owner)>,
    rx: Receiver<(Result<Reply>, Owner)>,
    handle: JoinHandle<()>,
}
enum Command {
    Open(PathBuf, String, usize),
    Request(u16),
    Trim,
}
pub enum Reply {
    Opened(Stats),
    Ready(Lease, Stats),
    Trimmed(Stats),
}

fn process(cache: &mut Owner, cmd: Command) -> Result<Reply> {
    if let Command::Open(path, hash, budget) = cmd {
        if cache.as_ref().is_some_and(|c| c.stats().pinned != 0) {
            return Err(Error::InUse);
        }
        let next = HeldBank::open_cache(&path, &hash, budget)?;
        if let Some(old) = cache {
            // Only reclaim dangling entries. A failed open must preserve
            // every reusable handle, including all its decoded dependencies.
            old.sweep();
            if old
                .plan(old.stats.resident_bytes, old.stats.fixed_bytes)
                .is_err()
            {
                return Err(Error::InUse);
            }
        }
        let reply = Reply::Opened(next.stats());
        *cache = Some(Box::new(next));
        return Ok(reply);
    }
    let current = cache
        .as_mut()
        .ok_or(Error::Invalid("held catalog not opened"))?;
    if let Command::Request(id) = cmd {
        let lease = current.request(id)?;
        Ok(Reply::Ready(lease, current.stats()))
    } else {
        current.trim();
        Ok(Reply::Trimmed(current.stats()))
    }
}

impl HeldLoader {
    pub fn spawn() -> Result<Self> {
        let (tx, commands) = mpsc::sync_channel(1);
        let (replies, rx) = mpsc::sync_channel(1);
        let handle = thread::Builder::new()
            .name("held-loader".into())
            .spawn(move || {
                while let Ok((cmd, mut cache)) = commands.recv() {
                    let result = process(&mut cache, cmd);
                    if replies.send((result, cache)).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            worker: Some(Worker { tx, rx, handle }),
            busy: false,
            cache: None,
        })
    }
    pub fn busy(&self) -> bool {
        self.busy
    }
    fn send(&mut self, cmd: Command) -> Result<()> {
        if self.busy {
            return Err(Error::Busy);
        }
        let worker = self.worker.as_ref().ok_or(Error::Stopped)?;
        if let Err(error) = worker.tx.try_send((cmd, self.cache.take())) {
            let (reason, (_, owner)) = match error {
                TrySendError::Full(message) => (Error::Busy, message),
                TrySendError::Disconnected(message) => (Error::Stopped, message),
            };
            self.cache = owner;
            return Err(reason);
        }
        self.busy = true;
        Ok(())
    }
    /// Reopen is transactional. Release leases and borrowed dependencies
    /// before replacing a generation. Invalid inputs leave the old one usable.
    pub fn try_open(&mut self, index: PathBuf, sha256: String, budget: usize) -> Result<()> {
        self.send(Command::Open(index, sha256, budget))
    }
    /// A miss does not submit work or affect LRU order. Use only when idle.
    pub(crate) fn try_resident(&mut self, id: u16) -> Result<Option<Lease>> {
        if self.busy {
            return Err(Error::Busy);
        }
        let Some(cache) = &mut self.cache else {
            return Ok(None);
        };
        let index = cache.index_of(id)?;
        cache.resident(index)
    }

    #[cfg(test)]
    pub(crate) fn idle_stats(&self) -> Option<Stats> {
        self.cache.as_ref().map(|cache| cache.stats())
    }

    pub fn try_request(&mut self, id: u16) -> Result<()> {
        self.send(Command::Request(id))
    }
    pub fn try_trim(&mut self) -> Result<()> {
        self.send(Command::Trim)
    }

    /// Never wait for I/O. Both errors and replies consume the pending command.
    pub fn poll(&mut self) -> Result<Option<Reply>> {
        let worker = self.worker.as_ref().ok_or(Error::Stopped)?;
        let result = match worker.rx.try_recv() {
            Ok((reply, owner)) => {
                self.cache = owner;
                reply.map(Some)
            }
            Err(TryRecvError::Empty) => return Ok(None),
            Err(TryRecvError::Disconnected) => Err(Error::Stopped),
        };
        self.busy = false;
        result
    }
    /// Wait for termination, reporting a worker panic as Stopped.
    pub fn shutdown(mut self) -> Result<()> {
        self.finish()
    }

    fn finish(&mut self) -> Result<()> {
        let Some(Worker { tx, rx, handle }) = self.worker.take() else {
            return Ok(());
        };
        // Wake a receiver waiting for work and disconnect the reply queue
        // before waiting, even if a command or unread reply is pending.
        drop(tx);
        drop(rx);
        handle.join().map_err(|_| Error::Stopped)
    }
}

impl Drop for HeldLoader {
    fn drop(&mut self) {
        // Never propagate a worker panic while the caller is unwinding.
        let _ = self.finish();
    }
}

#[test]
fn drop_disconnects_a_full_reply_queue_before_join() {
    use std::time::{Duration, Instant};

    let (tx, commands) = mpsc::sync_channel(1);
    let (replies, rx) = mpsc::sync_channel(1);
    let (exited, done) = mpsc::channel();
    // Leave an unread error queued. Observe both disconnections from the
    // worker, with a deadline so an incorrect join order cannot hang CI.
    assert!(replies.send((Err(Error::MissingItem(7)), None)).is_ok());
    let handle = thread::spawn(move || {
        let timeout = Duration::from_secs(10);
        assert!(matches!(
            commands.recv_timeout(timeout),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        let start = Instant::now();
        while let Err(TrySendError::Full(_)) = replies.try_send((Err(Error::Stopped), None)) {
            assert!(start.elapsed() < timeout);
            thread::yield_now();
        }
        exited.send(()).unwrap();
    });
    drop(HeldLoader {
        worker: Some(Worker { tx, rx, handle }),
        busy: true,
        cache: None,
    });
    done.try_recv()
        .expect("Drop returned before the worker exited");
}

#[test]
fn rejected_send_keeps_the_same_resident_owner() {
    let (tx, commands) = mpsc::sync_channel(1);
    let (_replies, rx) = mpsc::sync_channel(1);
    assert!(tx.try_send((Command::Trim, None)).is_ok());
    let mut loader = HeldLoader {
        worker: Some(Worker {
            tx,
            rx,
            handle: thread::spawn(|| {}),
        }),
        busy: false,
        cache: Some(Box::new(super::tests::warm_cache())),
    };
    let original = std::ptr::from_ref(loader.cache.as_deref().unwrap());
    assert!(matches!(loader.try_request(77), Err(Error::Busy)));
    assert_eq!(
        original,
        std::ptr::from_ref(loader.cache.as_deref().unwrap())
    );
    drop(commands);
    assert!(matches!(loader.try_trim(), Err(Error::Stopped)));
    assert_eq!(
        original,
        std::ptr::from_ref(loader.cache.as_deref().unwrap())
    );
    assert_eq!(loader.try_resident(77).unwrap().unwrap().item().id, 77);
    loader.shutdown().unwrap();
}
