//! Locate the depth-tested portrait while the dashboard builds its packet list.
//! This module does not own the list, the emitter clock or the command buffer.
use native_client::{
    inspect_projection::Camera as Inspect,
    item_billboards::{Camera, Projection},
    item_emitters::MAX_OUTPUT,
};
use std::ops::Range;

type Packet = [u32; 32];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    PacketOrder,
    MultipleRuns,
    Viewport,
    StaleList,
    Camera,
    TooManyQuads,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "portrait particles: {self:?}")
    }
}
impl std::error::Error for Error {}

pub const PAGE_TRIANGLE: u32 = (-8f32).to_bits();
pub(super) fn triangle(p: &Packet) -> bool {
    p[11] == (-3f32).to_bits() || p[11] == PAGE_TRIANGLE
}
fn square(p: &Packet) -> [u32; 4] {
    [p[0], p[1], p[8], p[9]]
}

#[derive(Default, Debug)]
enum State {
    #[default]
    Empty,
    Mesh {
        range: Range<usize>,
        square: [u32; 4],
    },
    Invalid(Error),
}

/// Start a new Run on every list clear. Keep it with that exact list and
/// its Inspect camera on cached frames. Report every triangle in push order.
/// Other UI packets may be omitted, since indices are absolute in the list.
#[derive(Default, Debug)]
pub struct Run {
    state: State,
    next: usize,
}

impl Run {
    /// Call before list.push, before the page-wide translate_y. No early
    /// return from painting is needed. The first fault survives until finish.
    pub fn observe(&mut self, index: usize, packet: &Packet) {
        if matches!(self.state, State::Invalid(_)) {
            return;
        }
        if index < self.next || index == usize::MAX {
            self.state = State::Invalid(Error::PacketOrder);
            return;
        }
        self.next = index + 1;
        if !triangle(packet) {
            return;
        }
        let area = square(packet);
        match &mut self.state {
            State::Empty => {
                self.state = State::Mesh {
                    range: index..self.next,
                    square: area,
                }
            }
            State::Mesh { range, .. } if range.end != index => {
                self.state = State::Invalid(Error::MultipleRuns)
            }
            State::Mesh { square, .. } if *square != area => {
                self.state = State::Invalid(Error::Viewport)
            }
            State::Mesh { range, .. } => range.end = self.next,
            State::Invalid(_) => unreachable!(),
        }
    }

    /// Reserve these indices for depth-tested triangles even if the entire
    /// viewport is outside the framebuffer. Call only after finish succeeds.
    pub fn triangles(&self) -> Option<Range<usize>> {
        match &self.state {
            State::Mesh { range, .. } => Some(range.clone()),
            _ => None,
        }
    }

    /// Finalize before upload or command recording. Only appends and one
    /// uniform page shift are allowed after emission. Inspect the two ends
    /// and adjacent tags in O(1), without rescanning or copying mesh packets.
    pub fn finish(
        &self,
        items: &[Packet],
        inspect: &Inspect,
        dy: f32,
        extent: [u32; 2],
    ) -> Result<Option<Placement>, Error> {
        let (range, area) = match &self.state {
            State::Invalid(e) => return Err(*e),
            State::Empty => return Ok(None),
            State::Mesh { range, square } => (range, *square),
        };
        if self.next > items.len()
            || range
                .start
                .checked_sub(1)
                .is_some_and(|i| triangle(&items[i]))
            || items.get(range.end).is_some_and(triangle)
        {
            return Err(Error::StaleList);
        }
        let mut viewport = inspect.square();
        if area != viewport.map(f32::to_bits) {
            return Err(Error::Viewport);
        }
        viewport[1] += dy;
        let [x, y, w, h] = viewport;
        if !viewport.into_iter().all(f32::is_finite)
            || w != h
            || w <= 0.
            || !(x + w).is_finite()
            || !(y + h).is_finite()
        {
            return Err(Error::Viewport);
        }
        for i in [range.start, range.end - 1] {
            if !triangle(&items[i]) || square(&items[i]) != viewport.map(f32::to_bits) {
                return Err(Error::StaleList);
            }
        }
        // The entire square drives projection. The final window scissor
        // only decides whether there is any work, even at negative origins.
        if extent.contains(&0)
            || x >= extent[0] as f32
            || y >= extent[1] as f32
            || x + w <= 0.
            || y + h <= 0.
        {
            return Ok(None);
        }
        let camera = Camera::new(inspect.wgsl_matrix(), Projection::Perspective, [w, h])
            .map_err(|_| Error::Camera)?;
        Ok(Some(Placement {
            range: range.clone(),
            viewport,
            camera,
        }))
    }
}

/// Valid for this overlay only. Keep the existing viewport, scissor and
/// depth through the last triangle and the optional particle draw.
#[derive(Debug)]
pub struct Placement {
    range: Range<usize>,
    viewport: [f32; 4],
    camera: Camera,
}

impl Placement {
    pub fn triangles(&self) -> Range<usize> {
        self.range.clone()
    }
    pub fn viewport(&self) -> [f32; 4] {
        self.viewport
    }
    pub fn camera(&self) -> &Camera {
        &self.camera
    }

    /// Supply the actual portrait prefix length. Insert before packet n
    /// (after drawing n-1), including n == list.len(). Restore UI state
    /// after the draw, even when the mesh is the last run.
    pub fn after(&self, quads: usize) -> Result<Option<usize>, Error> {
        if quads > MAX_OUTPUT {
            return Err(Error::TooManyQuads);
        }
        Ok((quads != 0).then_some(self.range.end))
    }
}
