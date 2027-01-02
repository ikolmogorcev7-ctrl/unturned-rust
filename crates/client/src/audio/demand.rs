//! One ordered stream for movement and item commands. Only its worker touches
//! disk or mutates the LRU. The audio thread sees a ready immutable clip.
use super::{
    interactions::index::{BLOCK, Index},
    mixer::{Command, PcmClip},
};
use crate::resources::Cache;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering::Relaxed},
        mpsc::{self, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

pub(super) const DEFAULT_BYTES: usize = 16 << 20;
const IDLE: Duration = Duration::from_secs(5);

pub(super) struct Ready(pub Command, pub Option<Arc<PcmClip>>);

#[derive(Default)]
struct Counters {
    resident: AtomicU64,
    peak: AtomicU64,
    transient_peak: AtomicU64,
    misses: AtomicU64,
    hits: AtomicU64,
    evictions: AtomicU64,
    failed: AtomicU64,
    overflow: AtomicU64,
}

#[derive(Clone, Debug, serde::Serialize)]
pub(crate) struct Report {
    pub resident: u64,
    pub peak: u64,
    pub peak_with_candidate: u64,
    pub budget: usize,
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
    pub failed: u64,
    pub overflow: u64,
}

impl Counters {
    fn observe(&self, cache: &Cache) {
        let s = cache.stats();
        self.resident.store(s.bytes as u64, Relaxed);
        self.peak.store(s.high_water_bytes as u64, Relaxed);
        self.transient_peak
            .store(s.peak_with_candidate as u64, Relaxed);
        self.misses.store(s.misses, Relaxed);
        self.hits.store(s.hits, Relaxed);
        self.evictions.store(s.evictions, Relaxed);
    }
}
pub(super) struct Worker {
    input: Option<SyncSender<Command>>,
    thread: Option<thread::JoinHandle<()>>,
    stats: Arc<Counters>,
    budget: usize,
    // This second owner outlives the device stream, including if the worker
    // terminates early. Only the worker ever locks it. Arc::get_mut prevents
    // eviction during pending packets, active playback, rejection and stop.
    _keep: Arc<Mutex<Cache>>,
}

impl Worker {
    pub(super) fn start(
        mut index: Index,
        offset: usize,
        mut output: rtrb::Producer<Ready>,
        budget: usize,
    ) -> Result<Self, String> {
        let (tx, rx) = mpsc::sync_channel(super::backend::COMMAND_CAPACITY);
        let stats = Arc::new(Counters::default());
        let s = stats.clone();
        let cache = Arc::new(Mutex::new(Cache::with_staging(
            budget,
            budget.saturating_add(BLOCK),
        )));
        let owner = cache.clone();
        let thread = thread::Builder::new()
            .name("item-audio".into())
            .spawn(move || {
                let mut cache = owner.lock().expect("single worker owns sound cache");
                let mut last_request = Instant::now();
                let mut last_check = last_request;
                loop {
                    let cmd = rx.recv_timeout(IDLE);
                    let now = Instant::now();
                    if now.duration_since(last_check) >= IDLE {
                        last_check = now;
                        if now.duration_since(last_request) >= IDLE {
                            cache.clear_unused();
                            s.observe(&cache);
                        }
                    }
                    let cmd = match cmd {
                        Ok(cmd) => cmd,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    };
                    if output.slots() == 0 {
                        s.overflow.fetch_add(1, Relaxed);
                        continue;
                    }
                    let clip = match cmd {
                        Command::Play(play) if usize::from(play.clip.0) >= offset => {
                            last_request = now;
                            let loaded = index.get(&mut cache, usize::from(play.clip.0) - offset);
                            s.observe(&cache);
                            match loaded {
                                Ok(value) => Some(value),
                                Err(_) => {
                                    s.failed.fetch_add(1, Relaxed);
                                    continue;
                                }
                            }
                        }
                        _ => None,
                    };
                    if output.push(Ready(cmd, clip)).is_err() {
                        s.overflow.fetch_add(1, Relaxed);
                    }
                }
            })
            .map_err(|e| format!("Item audio worker: {e}"))?;
        Ok(Self {
            input: Some(tx),
            thread: Some(thread),
            stats,
            budget,
            _keep: cache,
        })
    }
    pub(super) fn push(&self, cmd: Command) -> bool {
        self.input
            .as_ref()
            .is_some_and(|tx| tx.try_send(cmd).is_ok())
    }
    pub(super) fn report(&self) -> Report {
        let s = &self.stats;
        Report {
            resident: s.resident.load(Relaxed),
            peak: s.peak.load(Relaxed),
            peak_with_candidate: s.transient_peak.load(Relaxed),
            budget: self.budget,
            hits: s.hits.load(Relaxed),
            misses: s.misses.load(Relaxed),
            evictions: s.evictions.load(Relaxed),
            failed: s.failed.load(Relaxed),
            overflow: s.overflow.load(Relaxed),
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        drop(self.input.take());
        if let Some(worker) = self.thread.take() {
            let _ = worker.join();
        }
    }
}
