//! Vision HDR strip. Only Plan metadata and the push block are needed per
//! pass. Node generation and filtering below model the shader for CPU checks.
use super::vision_grade::{Profile, logc_coord, lut_point};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Size,
    Extent,
    Profile,
    Coordinate,
    StripLength,
    Color,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid Vision LUT input: {self:?}")
    }
}

impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    n: u32,
    profile: Profile,
    aspect: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lookup {
    /// Normalized centers in the lower and upper blue tiles.
    pub uv: [[f32; 2]; 2],
    pub weight: f32,
}

impl Plan {
    /// One plan per drawing camera, using its destination extent. A disabled
    /// profile skips both draws. No images or device capabilities are assumed.
    pub fn new(profile: Profile, n: u32, [w, h]: [u32; 2]) -> Result<Option<Self>, Error> {
        if !matches!(n, 32 | 33) {
            return Err(Error::Size);
        }
        if w == 0 || h == 0 {
            return Err(Error::Extent);
        }
        let turns = if profile.enabled {
            profile.degrees / 360.0
        } else {
            0.0
        };
        if !(-180.0..=180.0).contains(&profile.degrees)
            || profile.turns != turns
            || !(0.0..=0.333).contains(&profile.vignette)
            || (!profile.enabled && profile.vignette != 0.0)
        {
            return Err(Error::Profile);
        }
        Ok(profile.enabled.then_some(Self {
            n,
            profile,
            aspect: w as f32 / h as f32,
        }))
    }

    pub fn strip_extent(self) -> [u32; 2] {
        [self.n * self.n, self.n]
    }

    /// Same 16 bytes at offset 0, fragment stage only, for both draws.
    pub fn push(self) -> [f32; 4] {
        [
            self.profile.turns,
            self.profile.vignette,
            self.n as f32,
            self.aspect,
        ]
    }

    /// CPU reference for fs_bake at fragment center (x + 0.5, y + 0.5).
    /// Positive Vulkan viewport. The first stored row is green index zero.
    pub fn node(self, [x, y]: [u32; 2]) -> Result<[f32; 4], Error> {
        if x >= self.n * self.n || y >= self.n {
            return Err(Error::Coordinate);
        }
        let code = [x % self.n, y, x / self.n].map(|i| i as f32 / (self.n - 1) as f32);
        let [r, g, b] = lut_point(code, self.profile.degrees).map_err(|_| Error::Color)?;
        Ok([r, g, b, 1.0])
    }

    /// Map a normalized LogC coordinate to two linear-clamp reads at LOD 0.
    /// Clamp the second tile even when its weight will be zero.
    pub fn lookup(self, code: [f32; 3]) -> Result<Lookup, Error> {
        if !code.into_iter().all(|v| (0.0..=1.0).contains(&v)) {
            return Err(Error::Coordinate);
        }
        let n = self.n as f32;
        let [r, g, b] = code.map(|v| v * (n - 1.0));
        let lo = b.floor();
        let uv = [lo, (lo + 1.0).min(n - 1.0)].map(|tile| {
            let first = tile * n + 0.5;
            let u = (first + r) / (n * n);
            // At width 1089 a rounded center can land just across a tile
            // boundary. Move one representable step inward only on overshoot.
            let x = u * (n * n);
            let u = if x < first {
                f32::from_bits(u.to_bits() + 1)
            } else if x > first + (n - 1.0) {
                f32::from_bits(u.to_bits() - 1)
            } else {
                u
            };
            [u, (g + 0.5) / n]
        });
        Ok(Lookup { uv, weight: b - lo })
    }

    /// CPU model of filtering a caller-provided row-major RGBA strip.
    /// Table alpha does not participate in color or scene coverage.
    pub fn sample(self, strip: &[[f32; 4]], code: [f32; 3]) -> Result<[f32; 3], Error> {
        let [w, h] = self.strip_extent().map(|n| n as usize);
        if strip.len() != w * h {
            return Err(Error::StripLength);
        }
        let tap = self.lookup(code)?;
        let [a, b] = tap.uv.map(|[u, v]| {
            let axis = |t: f32, len: usize| {
                let x = (t * len as f32 - 0.5).clamp(0.0, (len - 1) as f32);
                let lo = x.floor() as usize;
                (lo, (lo + 1).min(len - 1), x - lo as f32)
            };
            let (x0, x1, fx) = axis(u, w);
            let (y0, y1, fy) = axis(v, h);
            let row = |y: usize| {
                let [a, b] = [x0, x1].map(|x| {
                    let [r, g, b, _] = strip[y * w + x];
                    [r, g, b]
                });
                mix(a, b, fx)
            };
            mix(row(y0), row(y1), fy)
        });
        let rgb = mix(a, b, tap.weight);
        if !rgb.into_iter().all(f32::is_finite) {
            return Err(Error::Color);
        }
        Ok(rgb)
    }

    /// CPU model of fs_apply after sampling the scene, without quantization.
    pub fn apply(
        self,
        strip: &[[f32; 4]],
        scene: [f32; 4],
        uv: [f32; 2],
    ) -> Result<[f32; 4], Error> {
        let [r, g, b, alpha] = scene;
        if !scene.into_iter().all(f32::is_finite)
            || r.min(g).min(b) < 0.0
            || !(0.0..=1.0).contains(&alpha)
        {
            return Err(Error::Color);
        }
        let factor = self
            .profile
            .rgb_factor(uv, self.aspect)
            .map_err(|_| Error::Coordinate)?;
        let code = logc_coord([r, g, b].map(|c| c * factor)).map_err(|_| Error::Color)?;
        let [r, g, b] = self.sample(strip, code)?;
        Ok([r, g, b, (1.0 - factor) + alpha * factor])
    }
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| (1.0 - t) * a[i] + t * b[i])
}
