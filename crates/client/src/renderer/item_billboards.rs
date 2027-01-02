//! Camera-facing transparent geometry for GPU-061. No emitter ownership,
//! simulation, file access or per-frame heap storage.
use crate::item_particles::Billboard;
use glam::{Mat4, Vec2, Vec3, Vec4};

#[cfg(test)]
#[path = "item_billboards/tests.rs"]
mod tests;

pub const SHADER: &str = include_str!("item_billboards.wgsl");
/// One bounded submission. Larger scenes can submit several ordered batches.
pub const MAX_QUADS: usize = 128;

/// Vertex binding 0, stride 40. Clip coordinates are already projected in
/// WGSL space (+Y up, 0 <= Z <= W). Naga performs the one Vulkan Y flip.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Vertex {
    pub clip: [f32; 4],
    pub uv: [f32; 2],
    /// Linear RGB including the caller's light. Straight linear alpha.
    pub color: [f32; 4],
}
pub type Quad = [Vertex; 4];
const _: () = assert!(std::mem::size_of::<Quad>() == 160);

/// Upload once. Draw the first 6*n indices with vertexOffset = 0.
pub static INDICES: [u16; 6 * MAX_QUADS] = {
    let mut dst = [0; 6 * MAX_QUADS];
    let mut i = 0;
    while i < dst.len() {
        dst[i] = ((i / 6) * 4 + [0, 1, 2, 2, 3, 0][i % 6]) as u16;
        i += 1;
    }
    dst
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Camera,
    Light,
    Particle(usize),
    TooMany,
    Capacity { needed: usize },
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "item billboards: {self:?}")
    }
}
impl std::error::Error for Error {}
type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Projection {
    Perspective,
    Orthographic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// Preserve the submitted stream (CONTENT-063 renderer sort mode 0).
    Submitted,
    /// Optional explicit policy across sources, stable on equal axial depth.
    BackToFront,
}

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    matrix: Mat4,
    kind: Projection,
    scale: Vec2,
    aspect: f32,
    normal: Vec3,
}

impl Camera {
    /// Supply the same centered world-to-clip matrix as the opaque pass,
    /// including roll. For a portrait use wgsl_matrix() and the original
    /// square viewport before scissoring. Orthogonal reflected views are valid:
    /// use their projected centers, keeping winding in screen space.
    pub fn new(clip_from_world: Mat4, projection: Projection, extent: [f32; 2]) -> Result<Self> {
        let m = clip_from_world;
        if !extent.iter().all(|v| (1. ..=65536.).contains(v))
            || !m.to_cols_array().iter().all(|v| v.abs() <= 1e12)
        {
            return Err(Error::Camera);
        }
        let x = m.row(0).truncate();
        let y = m.row(1).truncate();
        let z = m.row(2).truncate();
        let w = m.row(3);
        let unit = |v: Vec3| v.try_normalize().ok_or(Error::Camera);
        let (right, up, forward) = (unit(x)?, unit(y)?, unit(z)?);
        if right.dot(up).abs() > 1e-4
            || right.dot(forward).abs() > 1e-4
            || up.dot(forward).abs() > 1e-4
        {
            return Err(Error::Camera);
        }
        match projection {
            Projection::Perspective => {
                let d = w.truncate();
                // Z = a * W - b, a >= 1, b > 0. No reversed or oblique Z.
                let a = z.length() / d.length();
                if !unit(d)?.abs_diff_eq(forward, 1e-4)
                    || a < 1. - 1e-5
                    || !a.is_finite()
                    || f64::from(a) * f64::from(w.w) <= f64::from(m.w_axis.z)
                {
                    return Err(Error::Camera);
                }
            }
            Projection::Orthographic if w != Vec4::W => return Err(Error::Camera),
            Projection::Orthographic => {}
        }
        Ok(Self {
            matrix: m,
            kind: projection,
            scale: Vec2::new(x.length(), y.length()),
            aspect: extent[0] / extent[1],
            normal: -forward,
        })
    }
}

/// Flat diffuse reference matching the basic client light, not Standard
/// surface shading. Direction is in the same frame as the particle centers.
#[derive(Clone, Copy, Debug)]
pub struct Light {
    pub toward_light: Vec3,
    pub ambient: Vec3,
    pub direct: Vec3,
}
impl Light {
    fn factor(self, normal: Vec3) -> Result<Vec3> {
        if !self.toward_light.is_normalized()
            || !self.toward_light.is_finite()
            || ![self.direct, self.ambient]
                .iter()
                .all(|c| c.is_finite() && c.min_element() >= 0.)
            || (self.direct + self.ambient).max_element() > 65504.
        {
            return Err(Error::Light);
        }
        Ok(self.ambient + self.direct * self.toward_light.dot(normal).clamp(0., 1.))
    }
}

#[derive(Clone, Copy, Default)]
struct Projected {
    center: Vec4,
    u: Vec2,
    v: Vec2,
    source: usize,
}
impl Projected {
    fn corners(&self) -> [Vec2; 4] {
        let c = self.center.truncate().truncate();
        let plus = self.u + self.v;
        let minus = self.u - self.v;
        [c - plus, c + minus, c + plus, c - minus]
    }
    fn overlaps(&self) -> bool {
        // All four corners have the center's Z and W. Separating axes for
        // the viewport and the rotated rectangle in homogeneous XY.
        let c = self.center.truncate().truncate();
        let w = self.center.w;
        let bounds = self.u.abs() + self.v.abs() + Vec2::splat(w);
        if c.abs().cmpge(bounds).any() {
            return false;
        }
        for (edge, other) in [(self.u, self.v), (self.v, self.u)] {
            let axis = edge.perp();
            if c.dot(axis).abs() >= other.dot(axis).abs() + w * (axis.x.abs() + axis.y.abs()) {
                return false;
            }
        }
        let [a, b, _, d] = self.corners();
        (b - a).perp_dot(d - a) > 0.
    }
    fn quad(&self, p: &Billboard, light: Vec3) -> Quad {
        let [l, r] = if p.flip_x { [1., 0.] } else { [0., 1.] };
        // Top-to-bottom RGBA. Flip only UV, preserving geometry and winding.
        let uv = [[l, 1.], [r, 1.], [r, 0.], [l, 0.]];
        let [red, green, blue, a] = p.rgba;
        let color = [red * light.x, green * light.y, blue * light.z, a];
        let corners = self.corners();
        std::array::from_fn(|i| Vertex {
            clip: [corners[i].x, corners[i].y, self.center.z, self.center.w],
            uv: uv[i],
            color,
        })
    }
}

fn project(camera: &Camera, source: usize, p: &Billboard) -> Result<Option<Projected>> {
    if !p.center_world.is_finite()
        || p.center_world.abs().max_element() > 1e12
        || !p.size.is_finite()
        || p.size.min_element() < 0.
        || p.size.max_element() > 1e6
        || !p.roll_rad.is_finite()
        || !p.rgba.iter().all(|x| (0. ..=1.).contains(x))
    {
        return Err(Error::Particle(source));
    }
    let center = camera.matrix * p.center_world.extend(1.);
    if p.rgba[3] == 0.
        || p.size.min_element() == 0.
        || center.w <= 0.
        || center.z < 0.
        || center.z > center.w
    {
        return Ok(None);
    }
    // The v1 profile has max_size 0.5. Bound the largest pre-roll axis
    // to half the viewport height and preserve the original aspect ratio.
    let extent = p.size * camera.scale;
    let diameter = (extent.x * camera.aspect).max(extent.y);
    if diameter == 0. {
        return Ok(None);
    }
    let half = p.size * (0.5 * (center.w / diameter).min(1.));
    let (sin, cos) = p.roll_rad.sin_cos();
    let u = Vec2::new(cos, sin) * half.x * camera.scale;
    let v = Vec2::new(-sin, cos) * half.y * camera.scale;
    let entry = Projected {
        center,
        u,
        v,
        source,
    };
    Ok(entry.overlaps().then_some(entry))
}

/// Returns the number of quads. All validation precedes the first output
/// write. A zero result or an error preserves the complete caller buffer.
pub fn build(
    camera: &Camera,
    light: Light,
    order: Order,
    input: &[Billboard],
    out: &mut [Quad],
) -> Result<usize> {
    if input.len() > MAX_QUADS {
        return Err(Error::TooMany);
    }
    let factor = light.factor(camera.normal)?;
    let mut entries = [Projected::default(); MAX_QUADS];
    let mut n = 0;
    for (i, p) in input.iter().enumerate() {
        if let Some(q) = project(camera, i, p)? {
            entries[n] = q;
            n += 1;
        }
    }
    if n > out.len() {
        return Err(Error::Capacity { needed: n });
    }
    if order == Order::BackToFront {
        let depth = |e: &Projected| match camera.kind {
            Projection::Perspective => e.center.w,
            Projection::Orthographic => e.center.z,
        };
        entries[..n]
            .sort_unstable_by(|a, b| depth(b).total_cmp(&depth(a)).then(a.source.cmp(&b.source)));
    }
    for (dst, e) in out.iter_mut().zip(&entries[..n]) {
        *dst = e.quad(&input[e.source], factor);
    }
    Ok(n)
}
