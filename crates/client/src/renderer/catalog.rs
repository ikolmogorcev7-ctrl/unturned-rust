//! One page per independently authored rigid item. The worker owns file I/O,
//! hashing and expansion. Only the renderer creates or retires Vulkan objects.
#[path = "catalog/data.rs"]
mod data;
#[path = "catalog/gpu.rs"]
mod gpu;
#[cfg(test)]
#[path = "catalog/tests.rs"]
mod tests;
use super::{Attachment, Renderer, Result};
use ash::vk;
pub(crate) use data::Index;
use data::{Meta, Page};
use glam::Mat4;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, mpsc},
    thread,
};
const BYTES: usize = 64 << 20;
const LIMIT: usize = 640;
const IN_FLIGHT: usize = 8;
pub(super) const VIRTUAL: u32 = 1 << 31;
// The menu uses integer atlas rectangles. Values beyond its physical
// dimensions identify page-local icons until the frame is assembled.
pub(crate) const REGION: u32 = 1 << 16;
// The last packet word is payload for legacy faces, fonts and tiles.
// Only dedicated shader variants carry a page ID in this word.
pub(crate) use super::portrait_particles::PAGE_TRIANGLE;
pub(super) const PAGE_SPRITE: u32 = (-7f32).to_bits();
pub(super) fn tag(p: &[u32; 32]) -> u16 {
    if matches!(p[11], PAGE_SPRITE | PAGE_TRIANGLE) {
        p[31] as u16
    } else {
        0
    }
}
type Reply = (u16, std::result::Result<Page, String>);
struct Worker {
    tx: mpsc::SyncSender<u16>,
    rx: mpsc::Receiver<Reply>,
}
struct Resident {
    gpu: gpu::Surface,
    shape: Arc<Attachment>,
    last: u64,
}
#[derive(Default)]
struct Demand {
    ids: Vec<u16>,
    set: BTreeSet<u16>,
    bytes: usize,
}
impl Demand {
    fn add(&mut self, m: &Meta) {
        if self.ids.len() < LIMIT && m.charge() <= BYTES - self.bytes && self.set.insert(m.id) {
            self.bytes += m.charge();
            self.ids.push(m.id);
        }
    }
}
pub(super) struct Stream {
    pub entries: Arc<BTreeMap<u16, Meta>>,
    worker: Option<Worker>,
    join: Option<thread::JoinHandle<()>>,
    pending: BTreeSet<u16>,
    failed: BTreeSet<u16>,
    verified: BTreeSet<u16>,
    uploads: u64,
    pause_until: u64,
    pressure: u64,
    wanted: Demand,
    nearest: Vec<(u16, f32)>,
    live: BTreeMap<u16, Resident>,
    bytes: usize,
    high: usize,
    reads: u64,
    evictions: u64,
    completed: u64,
    requests: [Option<u16>; 3],
    poses: [Option<(u16, Mat4)>; 3],
    draws: [std::cell::Cell<u64>; 3],
}
impl Stream {
    pub fn new(mut index: Index) -> Result<Self> {
        let entries = index.entries.clone();
        let (tx, requests) = mpsc::sync_channel(IN_FLIGHT);
        let (send, rx) = mpsc::sync_channel(1);
        let join = thread::Builder::new()
            .name("item-pages".into())
            .spawn(move || {
                while let Ok(id) = requests.recv() {
                    let page = index.read(id).map_err(|e| e.to_string());
                    if send.send((id, page)).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            entries,
            worker: Some(Worker { tx, rx }),
            join: Some(join),
            pending: BTreeSet::new(),
            failed: BTreeSet::new(),
            verified: BTreeSet::new(),
            uploads: 0,
            pause_until: 0,
            pressure: 0,
            wanted: Demand::default(),
            nearest: Vec::new(),
            live: BTreeMap::new(),
            bytes: 0,
            high: 0,
            reads: 0,
            evictions: 0,
            completed: 0,
            requests: [None; 3],
            poses: [None; 3],
            draws: Default::default(),
        })
    }
    fn request(&mut self, id: u16) {
        if let Some(meta) = self.entries.get(&id)
            && !self.failed.contains(&id)
        {
            self.wanted.add(meta);
        }
    }
    fn demand(&mut self, r: &Renderer, items: &mut [[u32; 32]]) {
        self.wanted.ids.clear();
        self.wanted.set.clear();
        self.wanted.bytes = 0;
        for id in self.requests.into_iter().flatten() {
            self.request(id)
        }
        if let Some(plan) = &r.overlay_plan {
            for b in plan.batches() {
                if b.clip != super::overlay_clip::Clip::Skip
                    && let Some(part) = items.get_mut(b.packets.clone())
                {
                    self.icons(part)
                }
            }
        } else {
            self.icons(items)
        }
        if let Some(ground) = &r.ground {
            self.nearest.clear();
            self.nearest.extend(ground.pages());
            self.nearest
                .sort_unstable_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
            for i in 0..self.nearest.len() {
                self.request(self.nearest[i].0)
            }
        }
    }
    fn icons(&mut self, items: &mut [[u32; 32]]) {
        for packet in items {
            if packet[11] == (-1f32).to_bits() {
                let x = f32::from_bits(packet[12]) * 512.;
                if (REGION as f32..(REGION * 2) as f32).contains(&x) {
                    let id = (x - REGION as f32) as u16;
                    if let Some(meta) = self.entries.get(&id) {
                        let [x, y, w, h] = meta.icon;
                        for (dst, n) in packet[12..16].iter_mut().zip([x, y, x + w, y + h]) {
                            *dst = (n as f32 / 512.).to_bits()
                        }
                        packet[11] = PAGE_SPRITE;
                        packet[31] = u32::from(id);
                    }
                }
            }
            let id = tag(packet);
            if id != 0 {
                self.request(id)
            }
        }
    }
    pub fn allocations(&self) -> u32 {
        2 * self.live.len() as u32
    }
    fn prepare(&mut self, r: &Renderer, items: &mut [[u32; 32]]) -> Result<()> {
        self.demand(r, items);
        let serial = r.last_submit + 1;
        let worker = self.worker.as_ref().unwrap();
        for id in &self.wanted.ids {
            if let Some(slot) = self.live.get_mut(id) {
                slot.last = serial
            } else if serial >= self.pause_until
                && self.pending.len() < IN_FLIGHT
                && !self.pending.contains(id)
                && worker.tx.try_send(*id).is_ok()
            {
                self.pending.insert(*id);
            }
        }
        r.ctx.retire_upload(false)?;
        if r.ctx.pending_upload.borrow().is_some() {
            return Ok(());
        }
        // Idle expiry is independent of admission. Only a small bounded
        // number of retired allocations can be destroyed on the same frame.
        let ttl = if serial < self.pause_until { 8 } else { 600 };
        if serial < self.pause_until || serial.is_multiple_of(30) {
            let expired = self
                .live
                .iter()
                .filter(|(_, v)| v.last.saturating_add(ttl) < self.completed)
                .take(8)
                .map(|(&id, _)| id)
                .collect::<Vec<_>>();
            for k in expired {
                self.release(k)
            }
        }
        if serial < self.pause_until {
            return Ok(());
        }
        let worker = self.worker.as_ref().unwrap();
        // Never wait behind a previous upload. Admit at most one new surface a frame.
        while let Ok((id, page)) = worker.rx.try_recv() {
            self.pending.remove(&id);
            self.reads += 1;
            let page = match page {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("Item page {id}: {e}");
                    self.failed.insert(id);
                    continue;
                }
            };
            self.verified.insert(id);
            if !self.wanted.set.contains(&id) {
                continue;
            }
            let m = &self.entries[&id];
            let cost = m.charge();
            let mut victims = Vec::new();
            if self.bytes + cost > BYTES || self.live.len() == LIMIT {
                let mut free = self
                    .live
                    .iter()
                    .filter(|(k, v)| v.last <= self.completed && !self.wanted.set.contains(k))
                    .map(|(&k, v)| (v.last, k))
                    .collect::<Vec<_>>();
                free.sort_unstable();
                let mut retained = self.bytes;
                for (_, k) in free {
                    retained -= self.entries[&k].charge();
                    victims.push(k);
                    if retained + cost <= BYTES && self.live.len() - victims.len() < LIMIT {
                        break;
                    }
                }
                if retained + cost > BYTES || self.live.len() - victims.len() >= LIMIT {
                    break;
                }
            }
            // Allocation is transactional. A rejected candidate cannot destroy the
            // previous working set. The global ledger includes the overlap.
            let Some(gpu) = r
                .ctx
                .ledger
                .optional(gpu::Surface::upload(r, m, &page, self.allocations()).map(Some))?
            else {
                self.pause_until = serial.saturating_add(30);
                self.pressure += 1;
                break;
            };
            for k in victims {
                self.release(k)
            }
            self.uploads += 1;
            self.live.insert(
                id,
                Resident {
                    gpu,
                    shape: page.shape,
                    last: serial,
                },
            );
            self.bytes += cost;
            self.high = self.high.max(self.bytes);
            break;
        }
        Ok(())
    }
    fn release(&mut self, k: u16) {
        let mut v = self.live.remove(&k).unwrap();
        debug_assert!(v.last <= self.completed && !self.wanted.set.contains(&k));
        // SAFETY: the previous texture transfer was polled above and this
        // page's last draw fence has retired. No further draws reference it.
        unsafe {
            v.gpu.image.mark_complete();
        }
        self.bytes -= self.entries[&k].charge();
        self.evictions += 1;
    }
    pub fn completed(&mut self, value: u64) {
        self.completed = value
    }
    fn visible(&self, id: u16, pass: usize) -> Option<&Resident> {
        if !self.wanted.set.contains(&id) {
            return None;
        }
        let v = self.live.get(&id)?;
        self.draws[pass].set(self.draws[pass].get() + 1);
        Some(v)
    }
    pub fn ground(&self, id: u16) -> Option<(vk::Buffer, vk::DescriptorSet)> {
        let g = &self.visible(id, 0)?.gpu;
        Some((g.buffer, g.image.set))
    }
    pub fn atlas(&self, id: u16) -> Option<vk::DescriptorSet> {
        Some(self.visible(id, 2)?.gpu.image.set)
    }
    pub fn held(&self, r: &Renderer) {
        if r.ground_pipeline == vk::Pipeline::null() {
            return;
        }
        for &(id, vp) in self.poses.iter().flatten() {
            if let Some(v) = self.visible(id, 1) {
                v.gpu.held(r, &self.entries[&id], vp)
            }
        }
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        self.worker.take();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
        eprintln!(
            "item_pages definitions={} reads={} unique={} uploads={} pressure={} live={} peak_bytes={} evictions={} failures={} ground={} held={} ui={}",
            self.entries.len(),
            self.reads,
            self.verified.len(),
            self.uploads,
            self.pressure,
            self.live.len(),
            self.high,
            self.evictions,
            self.failed.len(),
            self.draws[0].get(),
            self.draws[1].get(),
            self.draws[2].get()
        );
    }
}
impl Renderer {
    // The rack deliberately changes presentation only. Ordinary map drops
    // are tested separately, without this mode.
    pub(crate) fn catalog_probe(
        &self,
        frame: u64,
        eye: glam::Vec3,
        dir: glam::Vec3,
    ) -> Result<Vec<super::GroundItem>> {
        let s = self.pages.as_deref().ok_or("Missing smoke pages")?;
        let n = s.entries.len();
        let start = ((frame / 80) as usize % n.div_ceil(64)) * 64;
        let right = dir.cross(glam::Vec3::Y).normalize_or_zero();
        let up = right.cross(dir);
        Ok(s.entries
            .keys()
            .skip(start)
            .take(64)
            .enumerate()
            .map(|(i, &kind)| {
                let position = eye
                    + dir * 6.
                    + right * ((i % 8) as f32 - 3.5) * 0.55
                    + up * ((i / 8) as f32 - 3.5) * 0.55;
                super::GroundItem {
                    id: u32::MAX - i as u32,
                    kind,
                    position: position.to_array(),
                    rotation: glam::Quat::IDENTITY,
                }
            })
            .collect())
    }
    pub(crate) fn page_shape(&self, id: u16) -> Option<Arc<Attachment>> {
        Some(self.pages.as_ref()?.live.get(&id)?.shape.clone())
    }
    pub(crate) fn page_poses(&mut self, poses: [Option<(u16, Mat4)>; 3]) {
        self.page_pose_requests(poses.map(|v| v.map(|(id, _)| id)), poses);
    }
    /// A requested mesh can be prefetched before its joint pose is available.
    pub(crate) fn page_pose_requests(
        &mut self,
        requests: [Option<u16>; 3],
        poses: [Option<(u16, Mat4)>; 3],
    ) {
        if let Some(p) = self.pages.as_mut() {
            p.requests = requests;
            p.poses = poses;
        }
    }
    pub(super) fn sync_pages(&mut self) -> Result<()> {
        let Some(mut s) = self.pages.take() else {
            return Ok(());
        };
        let mut items = std::mem::take(&mut self.overlay_items);
        let result = s.prepare(self, &mut items);
        self.overlay_items = items;
        self.pages = Some(s);
        result
    }
}
