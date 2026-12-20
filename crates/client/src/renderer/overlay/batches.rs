//! Consecutive runs only. Source indices include skipped panels; instance
//! indices do not. In particular the steam insertion is a *source* boundary.
use super::{Batch, Clip, Packet, Plan, Result};
use crate::renderer::catalog::tag;
use std::ops::Range;

fn mesh(p: &Packet) -> bool {
    p[11] == (-3f32).to_bits()
}

pub(super) struct List<'a> {
    pub items: &'a [Packet],
    parts: &'a [Batch],
    steam: Option<usize>,
    pub visible: usize,
}

#[derive(Debug)]
pub(super) struct Run {
    pub packets: Range<usize>,
    pub clip: Clip,
    pub mesh: bool,
    pub steam: bool,
}

impl<'a> List<'a> {
    pub fn new(
        items: &'a [Packet],
        whole: &'a [Batch; 1],
        plan: Option<&'a Plan>,
        steam: Option<usize>,
    ) -> Result<Self> {
        let parts = plan.map_or(whole.as_slice(), Plan::batches);
        let mut end = 0;
        let mut visible = 0;
        let mut found = steam.is_none();
        for part in parts {
            let r = &part.packets;
            if r.start != end || r.end > items.len() || r.end < end {
                return Err("Stale overlay clip range".into());
            }
            end = r.end;
            if part.clip != Clip::Skip {
                visible += r.len();
                if let Some(at) = steam
                    && at > r.start
                    && at <= end
                    && part.clip == Clip::Full
                    && mesh(&items[at - 1])
                {
                    found = true;
                }
            }
        }
        if end != items.len() || !found {
            return Err("Stale overlay list or steam boundary".into());
        }
        Ok(Self {
            items,
            parts,
            steam,
            visible,
        })
    }

    pub fn spans(&self) -> impl Iterator<Item = &'a [Packet]> + '_ {
        self.parts
            .iter()
            .filter(|b| b.clip != Clip::Skip)
            .map(|b| &self.items[b.packets.clone()])
    }

    pub fn runs(&self, mut emit: impl FnMut(Run) -> Result<()>) -> Result<()> {
        for part in self.parts {
            if part.clip == Clip::Skip {
                continue;
            }
            let mut start = part.packets.start;
            while start < part.packets.end {
                let triangle = mesh(&self.items[start]);
                if triangle && part.clip != Clip::Full {
                    return Err("Clipped Inspect triangle".into());
                }
                let mut end = start + 1;
                // Inspect already checks one common square for the entire mesh.
                let limit = self
                    .steam
                    .filter(|&s| s > start)
                    .map_or(part.packets.end, |s| s.min(part.packets.end));
                while end < limit
                    && mesh(&self.items[end]) == triangle
                    && tag(&self.items[start]) == tag(&self.items[end])
                {
                    end += 1;
                }
                emit(Run {
                    packets: start..end,
                    clip: part.clip,
                    mesh: triangle,
                    steam: self.steam == Some(end),
                })?;
                start = end;
            }
        }
        Ok(())
    }
}

#[derive(Debug)]
pub(super) enum Command<'a> {
    Scissor(Clip),
    BeginMesh([f32; 4]),
    Push(&'a Packet),
    Draw {
        atlas: u16,
        vertices: u32,
        count: u32,
        first: u32,
    },
    Steam,
    Restore,
}

impl List<'_> {
    /// Emit directly to a command buffer, without a second packet vector.
    pub fn commands(&self, mut emit: impl FnMut(Command<'_>) -> Result<()>) -> Result<()> {
        use super::instances::CAPACITY;
        use Command::*;
        let mut active = Clip::Full;
        let mut in_mesh = false;
        let mut cursor = 0;
        self.runs(|run| {
            if in_mesh && !run.mesh {
                emit(Restore)?;
                in_mesh = false;
            }
            if active != run.clip {
                emit(Scissor(run.clip))?;
                active = run.clip;
            }
            let packets = &self.items[run.packets];
            if run.mesh && !in_mesh {
                let p = &packets[0];
                emit(BeginMesh([p[0], p[1], p[8], p[9]].map(f32::from_bits)))?;
                in_mesh = true;
            }
            let vertices = if run.mesh { 3 } else { 4 };
            let n = packets.len().min(CAPACITY - cursor);
            if n > 0 {
                if cursor == 0 {
                    emit(Push(&packets[0]))?;
                }
                emit(Draw {
                    atlas: tag(&packets[0]),
                    vertices,
                    count: n as u32,
                    first: cursor as u32,
                })?;
                cursor += n;
            }
            // No hard UI limit existed. Do not lose or overwrite earlier
            // instances if a future producer exceeds the resident prefix.
            for p in &packets[n..] {
                emit(Push(p))?;
                emit(Draw {
                    atlas: tag(&packets[0]),
                    vertices,
                    count: 1,
                    first: 0,
                })?;
            }
            if run.steam {
                emit(Steam)?;
                emit(Restore)?;
                in_mesh = false;
            }
            Ok(())
        })?;
        if in_mesh || active != Clip::Full {
            emit(Restore)?;
        }
        Ok(())
    }
}
