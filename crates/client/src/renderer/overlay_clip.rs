//! Two scroll views on one inventory card. Keep these ranges with the exact
//! overlay list that produced them. Rebuild both on layout or owner changes.
use std::ops::Range;

// Description and actions. Each can add one clipped batch and one gap.
const VIEWS: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    TooManyViews,
    InvalidRect,
    PacketRange,
    PacketOrder,
    PortraitOverlap,
    Extent,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "overlay clip: {self:?}")
    }
}

impl std::error::Error for Error {}

#[derive(Default, Debug)]
struct View {
    packets: Range<usize>,
    edges: [f32; 4],
}

#[derive(Default, Debug)]
pub struct Clips {
    views: [View; VIEWS],
    count: usize,
}

impl Clips {
    /// Record list.len() before and after emitting content, including shadows
    /// and excluding scrollbars. Rect is [left, top, width, height] in physical
    /// pixels. Supply only the page shift applied to those packets (zero for
    /// the detached card). Scrolling moves content inside the fixed rect.
    pub fn push(&mut self, packets: Range<usize>, rect: [f32; 4], dy: f32) -> Result<(), Error> {
        if self.count == VIEWS {
            return Err(Error::TooManyViews);
        }
        if packets.start > packets.end {
            return Err(Error::PacketRange);
        }
        if self.count > 0 && self.views[self.count - 1].packets.end > packets.start {
            return Err(Error::PacketOrder);
        }
        let [x, y, w, h] = rect;
        // Match translate_y followed by Rect::contains, including f32 rounding.
        let top = y + dy;
        let edges = [x, top, x + w, top + h];
        if w < 0. || h < 0. || !edges.into_iter().all(f32::is_finite) {
            return Err(Error::InvalidRect);
        }
        self.views[self.count] = View { packets, edges };
        self.count += 1;
        Ok(())
    }

    /// Validate before recording. Use the actual target extent and the
    /// portrait triangle range from the same list, even if it has no steam.
    /// No packet reads, so the caller must discard stale ranges on list.clear().
    pub fn prepare(
        &self,
        len: usize,
        extent: [u32; 2],
        portrait: Option<Range<usize>>,
    ) -> Result<Plan, Error> {
        // Both offset and offset + extent must fit signed scissor coordinates.
        if extent.into_iter().any(|e| e > i32::MAX as u32) {
            return Err(Error::Extent);
        }
        if let Some(p) = &portrait
            && (p.is_empty() || p.end > len)
        {
            return Err(Error::PacketRange);
        }
        let mut plan = Plan::default();
        let mut cursor = 0;
        for view in &self.views[..self.count] {
            let r = &view.packets;
            if r.end > len {
                return Err(Error::PacketRange);
            }
            if r.is_empty() {
                continue;
            }
            if let Some(p) = &portrait
                && r.start < p.end
                && p.start < r.end
            {
                return Err(Error::PortraitOverlap);
            }
            plan.append(cursor..r.start, Clip::Full);
            plan.append(r.clone(), scissor(view.edges, extent));
            cursor = r.end;
        }
        plan.append(cursor..len, Clip::Full);
        if extent.contains(&0) {
            plan = Plan::default();
            plan.append(0..len, Clip::Skip);
        }
        Ok(plan)
    }
}

/// Mask at the centre of each pixel. [a, b) contains i+0.5 exactly for
/// ceil(a-0.5) <= i < ceil(b-0.5). Widen before subtracting near half ties.
fn scissor([left, top, right, bottom]: [f32; 4], [w, h]: [u32; 2]) -> Clip {
    let edge = |v: f32, limit: u32| (f64::from(v) - 0.5).ceil().clamp(0., f64::from(limit)) as u32;
    let (x, y) = (edge(left, w), edge(top, h));
    let (end_x, end_y) = (edge(right, w), edge(bottom, h));
    if x >= end_x || y >= end_y {
        Clip::Skip
    } else if (x, y, end_x, end_y) == (0, 0, w, h) {
        Clip::Full
    } else {
        Clip::Scissor {
            offset: [x as i32, y as i32],
            extent: [end_x - x, end_y - y],
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
pub enum Clip {
    #[default]
    Full,
    Scissor {
        offset: [i32; 2],
        extent: [u32; 2],
    },
    Skip,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Batch {
    pub packets: Range<usize>,
    pub clip: Clip,
}

#[derive(Debug, Default)]
pub struct Plan {
    batches: [Batch; 2 * VIEWS + 1],
    count: usize,
}

impl Plan {
    fn append(&mut self, packets: Range<usize>, clip: Clip) {
        if packets.is_empty() {
            return;
        }
        if self.count > 0 && self.batches[self.count - 1].clip == clip {
            self.batches[self.count - 1].packets.end = packets.end;
        } else {
            self.batches[self.count] = Batch { packets, clip };
            self.count += 1;
        }
    }

    /// Exact partition in painter's order. Skip draws entirely for Skip.
    /// Set scissor on batch boundaries and restore full on exit, including
    /// a clipped last batch. Preserve original absolute packet indices.
    pub fn batches(&self) -> &[Batch] {
        &self.batches[..self.count]
    }
}
