//! Physical gesture slots. U3 SDK c8f74c43, PlayerLifeUI.cs:1897–2048 and
//! Customization.cs:14–18. See LICENSE.txt, THIRDPARTYNOTICES.txt and
//! docs/agents/agent-3/GPU-040.md. Fitting and custom grids are native policy.

const BUTTON: [f32; 2] = [150.0, 30.0];
const FACE: f32 = 40.0;
const RING: usize = 16;
// The outer ring starts half a slot clockwise. Its furthest centre is 235 px out.
const FACE_SPAN: f32 = 2.0 * 235.0 + FACE;
const GAP: f32 = 10.0;
const MARGIN: f32 = 4.0;
const MIN_SCALE: f32 = 12.0 / BUTTON[1];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rect {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

impl Rect {
    /// Include the top and left edges. Both drawing and picking use physical pixels.
    pub(crate) fn contains(self, [x, y]: [f32; 2]) -> bool {
        let right = self.x + self.width;
        let bottom = self.y + self.height;
        right.is_finite()
            && bottom.is_finite()
            && self.x <= x
            && x < right
            && self.y <= y
            && y < bottom
    }
}

#[derive(Debug)]
pub(crate) struct Layout {
    buttons: Vec<Rect>,
    faces: Vec<Rect>,
}

impl Layout {
    /// Rebuild on changes to physical extent, ordered IDs or face availability.
    pub(crate) fn new(extent: [u32; 2], gestures: &[&str], faces: usize) -> Option<Self> {
        Self::scaled(extent, gestures, faces, 1.)
    }

    pub(crate) fn scaled(
        extent: [u32; 2],
        gestures: &[&str],
        faces: usize,
        requested: f32,
    ) -> Option<Self> {
        if !(0.5..=2.).contains(&requested) {
            return None;
        }
        // Keep at least quarter-pixel precision near the centre, even for the
        // narrowest gap (one reference pixel between adjacent face boxes).
        if extent.iter().any(|&side| side == 0 || side > 1 << 22)
            || (faces != 0 && faces != 2 * RING)
            || gestures.iter().any(|id| id.trim().is_empty())
        {
            return None;
        }
        let mut buttons = Vec::new();
        let mut slots = Vec::new();
        if gestures.is_empty() && faces == 0 {
            return Some(Self {
                buttons,
                faces: slots,
            });
        }

        let center = extent.map(|side| side as f32 * 0.5);
        let available = center.map(|half| 2.0 * (half - MARGIN));
        let span = if faces == 0 { 0.0 } else { FACE_SPAN };
        let grid = if gestures.iter().all(|id| standard(id).is_some()) {
            None
        } else {
            Some(Grid::best(available, span, gestures.len())?)
        };
        let scale = match &grid {
            Some(grid) => grid.scale,
            None => fit(available, [span.max(320.0), span.max(190.0)]),
        }
        .min(requested);
        if scale < MIN_SCALE || !unique(gestures)? {
            return None;
        }

        let rect = |[dx, dy]: [f32; 2], [w, h]: [f32; 2]| Rect {
            x: center[0] + (dx - w * 0.5) * scale,
            y: center[1] + (dy - h * 0.5) * scale,
            width: w * scale,
            height: h * scale,
        };
        buttons.try_reserve_exact(gestures.len()).ok()?;
        slots.try_reserve_exact(faces).ok()?;
        for (i, id) in gestures.iter().enumerate() {
            let offset = match &grid {
                Some(grid) => grid.offset(i),
                None => standard(id)?,
            };
            buttons.push(rect(offset, BUTTON));
        }
        for i in 0..faces {
            slots.push(rect(face_offset(i), [FACE; 2]));
        }
        Some(Self {
            buttons,
            faces: slots,
        })
    }

    pub(crate) fn buttons(&self) -> &[Rect] {
        &self.buttons
    }

    pub(crate) fn faces(&self) -> &[Rect] {
        &self.faces
    }
}

fn unique(ids: &[&str]) -> Option<bool> {
    let mut keys = Vec::new();
    keys.try_reserve_exact(ids.len()).ok()?;
    keys.extend_from_slice(ids);
    keys.sort_unstable();
    Some(keys.windows(2).all(|pair| pair[0] != pair[1]))
}

fn standard(id: &str) -> Option<[f32; 2]> {
    Some(match id {
        "wave" => [0.0, -40.0],
        "salute" => [0.0, 40.0],
        "point" => [85.0, 0.0],
        "facepalm" => [85.0, -80.0],
        "surrender" => [-85.0, 0.0],
        "rest" => [-85.0, 80.0],
        "t_pose" => [85.0, 80.0],
        _ => return None,
    })
}

fn face_offset(index: usize) -> [f32; 2] {
    let (shift, radius) = if index < RING {
        (0.0, 210.0)
    } else {
        (0.5, 240.0)
    };
    let step = std::f32::consts::TAU / RING as f32;
    let (y, x) = (((index % RING) as f32 + shift) * step).sin_cos();
    // The SDK truncates each centre offset before placing the square.
    [(x * radius).trunc(), (y * radius).trunc()]
}

fn fit([w, h]: [f32; 2], span: [f32; 2]) -> f32 {
    (w / span[0]).min(h / span[1])
}

/// Two equal areas keep the cursor centre and optional rings clear.
/// Evaluate both orientations so narrow windows can use the space above and below.
struct Grid {
    per_side: usize,
    columns: usize,
    origins: [[f32; 2]; 2],
    scale: f32,
}

impl Grid {
    fn best(available: [f32; 2], span: f32, count: usize) -> Option<Self> {
        let per_side = count.div_ceil(2);
        let inset = span * 0.5 + GAP;
        let mut best = None;
        for columns in 1..=per_side {
            let w = columns as f32 * (BUTTON[0] + GAP) - GAP;
            if w * MIN_SCALE > available[0] {
                break;
            }
            let h = per_side.div_ceil(columns) as f32 * (BUTTON[1] + GAP) - GAP;
            let across = fit(available, [2.0 * (inset + w), h.max(span)]);
            let down = fit(available, [w.max(span), 2.0 * (inset + h)]);
            let scale = across.max(down);
            if best.as_ref().is_none_or(|grid: &Self| scale > grid.scale) {
                let origins = if across >= down {
                    [[-inset - w, -h * 0.5], [inset, -h * 0.5]]
                } else {
                    [[-w * 0.5, -inset - h], [-w * 0.5, inset]]
                };
                best = Some(Self {
                    per_side,
                    columns,
                    origins,
                    scale,
                });
            }
        }
        best
    }

    fn offset(&self, index: usize) -> [f32; 2] {
        let [x, y] = self.origins[index / self.per_side];
        let cell = index % self.per_side;
        [
            x + (cell % self.columns) as f32 * (BUTTON[0] + GAP) + BUTTON[0] * 0.5,
            y + (cell / self.columns) as f32 * (BUTTON[1] + GAP) + BUTTON[1] * 0.5,
        ]
    }
}
