//! An instance belongs to a model lifetime, not a camera or an item ID.
//! Installation resolves asset paths. Simulation and collection only use values.
use glam::{DVec3, Mat4, Quat, Vec2, Vec3};
use std::fmt;
#[path = "item_particles/profile.rs"]
mod profile;
pub use profile::{Bundle, GroundRecipe, ParticleBank};
#[cfg(test)]
#[path = "item_particles/tests.rs"]
mod tests;

pub const LIMIT: usize = 10;

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Json(serde_json::Error),
    Digest,
    Path,
    Limit,
    Profile,
    Binding,
    Input,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "item particles: {self:?}")
    }
}
impl std::error::Error for Error {}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}
type Result<T> = std::result::Result<T, Error>;
fn check(value: bool, error: Error) -> Result<()> {
    if value { Ok(()) } else { Err(error) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Ground,
    Inventory,
    First,
    Third,
    Inspect,
}

/// Item uses the Effect GameObject PathID. For an animated Equipable use the
/// particle_anchor and its immediate parent from the authenticated model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Node {
    Item(i64),
    Equip { parent: u8, node: u8 },
}

/// Independent identity from the actual model. Never infer it from the
/// display name, warmth, action or the shared animation instance name.
#[derive(Clone, Copy, Debug)]
pub struct Source<'a> {
    pub id: u16,
    pub asset_guid: &'a str,
    pub model_guid: &'a str,
    pub anchor: &'a str,
    pub node: Node,
    pub view: View,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Forces {
    /// Rotation product of the node hierarchy, before any scale.
    pub world_rotation: Quat,
    /// External field in world m/s², before the profile multiplier.
    pub external_world: Vec3,
}
impl Forces {
    fn validate(self) -> Result<()> {
        check(
            self.world_rotation.is_finite()
                && self.world_rotation.is_normalized()
                && self.external_world.is_finite()
                && self.external_world.abs().max_element() <= 1e4,
            Error::Input,
        )
    }
}

/// Camera inclusion, model state and LOD are independent of elapsed time.
#[derive(Clone, Copy, Debug)]
pub struct Visibility {
    pub model_active: bool,
    pub camera_open: bool,
    pub layer_mask: u32,
    pub lod: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct Lod {
    pub reference_native: Vec3,
    pub group_size: f32,
    pub lod0: f32,
    pub lod1: f32,
}
impl Lod {
    /// Effective relative height includes the caller's LOD bias.
    /// No assumption about tie-breaking exactly on either LOD boundary.
    pub fn eligible(self, effective_height: f32) -> Result<Option<bool>> {
        check(
            effective_height.is_finite() && effective_height >= 0.,
            Error::Input,
        )?;
        Ok(
            (effective_height != self.lod0 && effective_height != self.lod1)
                .then_some(effective_height > self.lod0),
        )
    }
}

/// View plane data before lighting and camera-dependent screen-size limits.
/// Positive source roll and UV flip are separate from the signed node pose.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Billboard {
    pub center_world: Vec3,
    pub size: Vec2,
    pub roll_rad: f32,
    pub flip_x: bool,
    pub rgba: [f32; 4],
}

#[derive(Clone, Copy, Debug)]
struct Rules {
    length: f64,
    speed: f64,
    limit: usize,
    lifetime: [f64; 2],
    rate: [f64; 2],
    radius: f64,
    size: f64,
    acceleration: [f64; 2],
    external: f64,
    angle: [f64; 2],
    spin: [f64; 2],
    flip: f64,
    rgb: [f32; 3],
    curve: [[f64; 4]; 3],
    alpha: [(u16, f64); 5],
}
impl Rules {
    fn appearance(&self, t: f64) -> (f32, f32) {
        let t = t.clamp(0., 1.);
        let i = usize::from(t > self.curve[1][0]);
        let [a, x, _, outgoing] = self.curve[i];
        let [b, y, incoming, _] = self.curve[i + 1];
        // Unweighted Hermite in normalized lifetime units.
        let dt = b - a;
        let u = (t - a) / dt;
        let v = 1. - u;
        let shape = x * v * v * (1. + 2. * u)
            + y * u * u * (1. + 2. * v)
            + dt * u * v * (v * outgoing - u * incoming);
        let time = t * f64::from(u16::MAX);
        let i = self.alpha[1..].partition_point(|&(k, _)| f64::from(k) < time);
        let (start, lo) = self.alpha[i];
        let (end, hi) = self.alpha[i + 1];
        let w = (time - f64::from(start)) / f64::from(end - start);
        (
            (shape.max(0.) * self.size) as f32,
            (lo + (hi - lo) * w) as f32,
        )
    }
}

// SplitMix64 for repeatable test and native seeds. No claim about the
// sequence used by the original runtime. Only births consume random values.
struct Random(u64);
impl Random {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut v = self.0;
        v = (v ^ (v >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        v = (v ^ (v >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((v ^ (v >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn between(&mut self, [a, b]: [f64; 2]) -> f64 {
        a + (b - a) * self.unit()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Particle {
    birth: f64,
    lifetime: f64,
    position: DVec3,
    velocity: DVec3,
    up: f64,
    angle: f64,
    spin: f64,
    flip: bool,
}
impl Particle {
    fn new(birth: f64, r: &Rules, rng: &mut Random) -> Self {
        let radius = r.radius * rng.unit().sqrt();
        let (s, c) = (std::f64::consts::TAU * rng.unit()).sin_cos();
        Self {
            birth,
            lifetime: rng.between(r.lifetime),
            position: DVec3::new(c, s, 0.) * radius,
            velocity: DVec3::ZERO,
            up: rng.between(r.acceleration),
            angle: rng.between(r.angle),
            spin: rng.between(r.spin),
            flip: rng.unit() < r.flip,
        }
    }
    fn alive(self, now: f64) -> bool {
        now < self.birth + self.lifetime
    }
    fn integrate(&mut self, dt: f64, forces: Forces, rules: &Rules) {
        let world = DVec3::Y * self.up + forces.external_world.as_dvec3() * rules.external;
        // A world vector needs rotation only. No inversion of the scaled pose.
        let a = forces.world_rotation.as_dquat().conjugate() * world;
        self.position += (self.velocity + a * (0.5 * dt)) * dt;
        self.velocity += a * dt;
    }
}

pub struct Instance {
    rules: Rules,
    lod: Lod,
    layer: u8,
    rate: f64,
    rng: Random,
    now: f64,
    correction: f64,
    next: u64,
    particles: [Particle; LIMIT],
    count: usize,
}
impl Instance {
    fn new(
        rules: Rules,
        lod: Lod,
        layer: u8,
        prewarm: bool,
        seed: u64,
        forces: Forces,
    ) -> Result<Self> {
        forces.validate()?;
        let mut rng = Random(seed);
        let mut state = Self {
            rules,
            lod,
            layer,
            rate: rng.between(rules.rate),
            rng,
            now: 0.,
            correction: 0.,
            next: 1,
            particles: [Particle::default(); LIMIT],
            count: 0,
        };
        if prewarm {
            state.step(rules.length, forces)?
        }
        Ok(state)
    }
    pub fn lod(&self) -> Lod {
        self.lod
    }
    pub fn alive(&self) -> usize {
        self.count
    }
    pub fn elapsed(&self) -> f64 {
        self.now
    }
    pub fn eligible(&self, v: Visibility) -> bool {
        v.camera_open && v.model_active && v.lod == 0 && v.layer_mask & (1u32 << self.layer) != 0
    }

    /// The caller decides whether a hidden instance progresses. One update
    /// uses constant world fields and rotation. Split larger steps explicitly.
    pub fn advance(&mut self, seconds: f64, time_scale: f64, forces: Forces) -> Result<()> {
        check(
            seconds.is_finite() && seconds >= 0. && time_scale.is_finite() && time_scale >= 0.,
            Error::Input,
        )?;
        forces.validate()?;
        self.step(seconds * time_scale * self.rules.speed, forces)
    }
    fn step(&mut self, dt: f64, forces: Forces) -> Result<()> {
        if dt == 0. {
            return Ok(());
        }
        // Compensate fractional frame accumulation. Bounded event work:
        // at most 10 seconds at 10 births/second, plus one boundary.
        let delta = dt - self.correction;
        let end = self.now + delta;
        check(
            (0. ..=10.).contains(&dt) && end <= f64::from(u32::MAX),
            Error::Limit,
        )?;
        self.correction = (end - self.now) - delta;
        loop {
            let birth = self.next as f64 / self.rate;
            if birth > end {
                break;
            }
            self.expire(birth);
            if self.count < self.rules.limit {
                self.particles[self.count] = Particle::new(birth, &self.rules, &mut self.rng);
                self.count += 1;
            }
            self.next += 1;
        }
        self.expire(end);
        for p in &mut self.particles[..self.count] {
            p.integrate(end - self.now.max(p.birth), forces, &self.rules);
        }
        self.now = end;
        Ok(())
    }
    fn expire(&mut self, now: f64) {
        let mut n = 0;
        for i in 0..self.count {
            if self.particles[i].alive(now) {
                if n != i {
                    self.particles[n] = self.particles[i]
                }
                n += 1;
            }
        }
        self.count = n;
    }

    /// The complete native transform already includes the emitter offset.
    /// Read only the returned prefix. Fully transparent or flat quads are
    /// skipped without shortening their simulated lifetime.
    pub fn collect(
        &self,
        world_from_node: Mat4,
        visibility: Visibility,
        out: &mut [Billboard; LIMIT],
    ) -> Result<usize> {
        if !self.eligible(visibility) {
            return Ok(0);
        }
        let m = world_from_node;
        check(
            m.is_finite()
                && m.to_cols_array().iter().all(|v| v.abs() <= 1e12)
                && m.row(3).to_array() == [0., 0., 0., 1.],
            Error::Input,
        )?;
        let axes = Vec2::new(m.x_axis.truncate().length(), m.y_axis.truncate().length());
        if axes.min_element() == 0. {
            return Ok(0);
        }
        let [r, g, b] = self.rules.rgb;
        let mut n = 0;
        for p in &self.particles[..self.count] {
            let age = self.now - p.birth;
            let (size, a) = self.rules.appearance(age / p.lifetime);
            if size > 0. && a > 0. {
                out[n] = Billboard {
                    center_world: m.transform_point3(p.position.as_vec3()),
                    size: axes * size,
                    roll_rad: (p.angle + p.spin * age) as f32,
                    flip_x: p.flip,
                    rgba: [r, g, b, a],
                };
                n += 1;
            }
        }
        Ok(n)
    }
}

const _: () = assert!(std::mem::size_of::<Instance>() <= 2048);
