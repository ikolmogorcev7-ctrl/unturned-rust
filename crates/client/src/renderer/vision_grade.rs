//! Vision parameters and reference samples for Post Processing 3.4.0.
//! The caller owns events, random draws, camera selection and scaled time.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Camera {
    Base,
    Viewmodel,
    Scope,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Degrees,
    TimeStep,
    Screen,
    LinearRgb,
    LutCoordinate,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid Vision input: {self:?}")
    }
}

impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VisionGrade {
    enabled: bool,
    degrees: [f32; 3],
    phase_s: f32,
    intensity: f32,
}

/// Skip grading entirely if disabled, even with zero effective shift.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Profile {
    pub enabled: bool,
    /// Stored angle, including draws made on disable.
    pub degrees: f32,
    /// Effective shift, in turns.
    pub turns: f32,
    /// Effective intensity, zero outside Base.
    pub vignette: f32,
}

fn angle(d: f32) -> bool {
    (-180.0..=180.0).contains(&d)
}

impl VisionGrade {
    /// Every notification supplies Base, Viewmodel and Scope in that order.
    /// No notification is inferred from a remaining count or a button change.
    pub fn notify(&mut self, enabled: bool, degrees: [f32; 3]) -> Result<(), Error> {
        if !degrees.into_iter().all(angle) {
            return Err(Error::Degrees);
        }
        self.enabled = enabled;
        self.degrees = degrees;
        if !enabled {
            self.phase_s = 0.0;
        }
        // Even a restart leaves the stored intensity until the next Update.
        Ok(())
    }

    /// One UI update with scaled delta time. Omit the call without a window.
    /// An active update with dt=0 still refreshes the intensity. Preserve
    /// the original f32 additions and single strict wrap, including +180.
    pub fn advance(&mut self, scaled_dt_s: f32) -> Result<(), Error> {
        if !scaled_dt_s.is_finite() || scaled_dt_s < 0.0 {
            return Err(Error::TimeStep);
        }
        if !self.enabled {
            return Ok(());
        }
        let phase = self.phase_s + scaled_dt_s;
        let next = self.degrees.map(|d| {
            let value = d + 2.5 * scaled_dt_s;
            if value > 180.0 { value - 360.0 } else { value }
        });
        // Do not turn a multi-revolution input into a different frame.
        if !phase.is_finite() || !next.into_iter().all(angle) {
            return Err(Error::TimeStep);
        }
        self.degrees = next;
        self.phase_s = phase;
        self.intensity = (phase * 0.25).sin().abs() * 0.333;
        Ok(())
    }

    pub fn phase_s(&self) -> f32 {
        self.phase_s
    }

    pub fn stored_intensity(&self) -> f32 {
        self.intensity
    }

    pub fn profile(&self, camera: Camera) -> Profile {
        let degrees = self.degrees[camera as usize];
        Profile {
            enabled: self.enabled,
            degrees,
            turns: if self.enabled { degrees / 360.0 } else { 0.0 },
            vignette: if self.enabled && camera == Camera::Base {
                self.intensity
            } else {
                0.0
            },
        }
    }
}

impl Profile {
    /// Black, rounded Classic vignette. Screen UV after distortion, width /
    /// height of this pass. Multiply linear RGB before grain and LUT lookup.
    pub fn rgb_factor(&self, uv: [f32; 2], aspect: f32) -> Result<f32, Error> {
        if !uv.into_iter().all(|v| (0.0..=1.0).contains(&v))
            || !aspect.is_finite()
            || aspect <= 0.0
            || !(0.0..=0.333).contains(&self.vignette)
        {
            return Err(Error::Screen);
        }
        let strength = self.vignette * 3.0;
        let x = ((uv[0] - 0.5).abs() * strength * aspect).min(1.0);
        let y = (uv[1] - 0.5) * strength;
        Ok((1.0 - (x * x + y * y)).max(0.0))
    }
}

/// Isolate the hue stage after the nonnegative clamp. Neutral secondary
/// curves and saturation. Preserve HDR value and the package's two epsilon
/// terms, including the small desaturation at zero degrees.
pub fn hue_linear(rgb: [f32; 3], degrees: f32) -> Result<[f32; 3], Error> {
    if !rgb.into_iter().all(|v| v.is_finite() && v >= 0.0) {
        return Err(Error::LinearRgb);
    }
    rotate(rgb.map(f64::from), degrees)
}

fn rotate([r, g, b]: [f64; 3], degrees: f32) -> Result<[f32; 3], Error> {
    if !angle(degrees) {
        return Err(Error::Degrees);
    }
    const EPS: f64 = 0.0001;
    let value = r.max(g).max(b);
    let spread = value - r.min(g).min(b);
    let denom = 6.0 * spread + EPS;
    // At equal maxima the package picks red, then green.
    let hue = if value == r {
        (g - b) / denom
    } else if value == g {
        1.0 / 3.0 + (b - r) / denom
    } else {
        2.0 / 3.0 + (r - g) / denom
    };
    let sector = (hue + f64::from(degrees) / 360.0).rem_euclid(1.0) * 6.0;
    let chroma = value * (spread / (value + EPS));
    let low = value - chroma;
    let mid = low + chroma * (1.0 - (sector % 2.0 - 1.0).abs());
    let result = match sector as u8 {
        1 => [mid, value, low],
        2 => [low, value, mid],
        3 => [low, mid, value],
        4 => [mid, low, value],
        5 => [value, low, mid],
        _ => [value, mid, low],
    };
    Ok(result.map(|v| v as f32))
}

// Fast LogC (USE_PRECISE_LOGC = 0), in both HDR paths.
const A: f64 = 5.555556;
const B: f64 = 0.047996;
const C: f64 = 0.244161;
const D: f64 = 0.386036;

/// Lookup coordinate for nonnegative linear RGB after exposure. Interpolation
/// uses this coordinate and the baked grid, not a hue shift of the pixel.
pub fn logc_coord(rgb: [f32; 3]) -> Result<[f32; 3], Error> {
    if !rgb.into_iter().all(|v| v.is_finite() && v >= 0.0) {
        return Err(Error::LinearRgb);
    }
    Ok(rgb.map(|v| ((A * f64::from(v) + B).log10() * C + D).clamp(0.0, 1.0) as f32))
}

/// One unquantized HDR table sample (default balance, no tonemapper).
/// Provide node indices divided by N-1 for an N-cubed table. Keep negative
/// decoded channels through white balance, clamp just before HSV.
pub fn lut_point(logc: [f32; 3], degrees: f32) -> Result<[f32; 3], Error> {
    if !logc.into_iter().all(|v| (0.0..=1.0).contains(&v)) {
        return Err(Error::LutCoordinate);
    }
    let [r, g, b] = logc.map(|x| (10f64.powf((f64::from(x) - D) / C) - B) / A);
    // Fold the default CAT02 balance into a single derived transform.
    // The rounded D65 coefficients make this slightly non-identity.
    let neutral = [
        [1.000000161252, -3.028844e-8, -1.740379e-8],
        [4.984718e-8, 0.999998834274, 1.107033e-10],
        [2.306444e-7, 1.545515e-6, 1.000006789894],
    ];
    let rgb = neutral.map(|[x, y, z]| (r * x + g * y + b * z).max(0.0));
    rotate(rgb, degrees)
}
