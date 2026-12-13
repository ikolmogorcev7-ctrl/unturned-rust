//! Explicit diagnostic motion on one or two distinct non-root nodes. No clip lookup or game pose.
use super::{Affine, Candidate, NativeRigDefinition, PositionOnlyCharacterCache, Result, native};
use glam::{Quat, Vec3};
use native_engine::animation_curve::{ScalarHermiteCurve, ScalarHermiteKey};
use serde_json::{Value, json};
use std::str::FromStr;

#[derive(Clone, Copy, Debug)]
pub(crate) struct SwingSpec {
    first: TrackSpec,
    second: Option<TrackSpec>,
}

impl FromStr for SwingSpec {
    type Err = &'static str;

    fn from_str(raw: &str) -> std::result::Result<Self, Self::Err> {
        if raw.len() > 2 * TrackSpec::MAX_BYTES + 1 {
            return Err("Expected one track or two tracks separated by /");
        }
        let mut fields = raw.split('/');
        let first = fields.next().unwrap_or_default().parse::<TrackSpec>()?;
        let second = fields.next().map(str::parse::<TrackSpec>).transpose()?;
        if fields.next().is_some() {
            return Err("Expected at most two swing tracks");
        }
        if second.is_some_and(|track| track.node == first.node) {
            return Err("Swing tracks must target distinct nodes");
        }
        Ok(Self { first, second })
    }
}

#[derive(Clone, Copy, Debug)]
struct TrackSpec {
    node: u8,
    axis: u8,
    degrees: f32,
    peak_ticks: u16,
}

impl TrackSpec {
    const MAX_BYTES: usize = 48;
}

impl FromStr for TrackSpec {
    type Err = &'static str;

    fn from_str(raw: &str) -> std::result::Result<Self, Self::Err> {
        const INVALID: &str =
            "Expected NODE,x|y|z,DEGREES,PEAK_TICKS (0..255, nonzero ±180°, 1..30000 ticks)";
        if raw.len() > Self::MAX_BYTES {
            return Err(INVALID);
        }
        let mut fields = raw.split(',');
        let node = fields.next().ok_or(INVALID)?.parse().map_err(|_| INVALID)?;
        let axis = match fields.next() {
            Some("x") => 0,
            Some("y") => 1,
            Some("z") => 2,
            _ => return Err(INVALID),
        };
        let degrees: f32 = fields.next().ok_or(INVALID)?.parse().map_err(|_| INVALID)?;
        let peak_ticks = fields.next().ok_or(INVALID)?.parse().map_err(|_| INVALID)?;
        if fields.next().is_some()
            || !degrees.is_finite()
            || degrees.abs() > 180.
            || degrees.to_radians() * 0.5 == 0.
            || !(1..=30_000).contains(&peak_ticks)
        {
            return Err(INVALID);
        }
        Ok(Self {
            node,
            axis,
            degrees,
            peak_ticks,
        })
    }
}

#[derive(Debug)]
pub(super) struct Swing {
    pub(super) definition: NativeRigDefinition,
    pub(super) candidate: Candidate,
    first: Track,
    second: Option<Track>,
    last: Sample,
    reused: u64,
}

#[derive(Debug)]
struct Track {
    spec: TrackSpec,
    curve: ScalarHermiteCurve,
    rest: Affine,
    translation_rotation: Affine,
    scale: [f32; 3],
}

#[derive(Debug, Default)]
struct Sample {
    ticks: u64,
    alpha: f32,
    angles: [f32; 2],
}

impl Track {
    fn new(
        spec: TrackSpec,
        cache: &PositionOnlyCharacterCache,
        definition: &NativeRigDefinition,
    ) -> Result<Self> {
        let index = usize::from(spec.node);
        let source = cache
            .data()
            .nodes
            .get(index)
            .ok_or("Swing node is outside the skeleton")?;
        if source.parent.is_none() {
            return Err("Swing must target a non-root node".into());
        }
        // Reflect the authored basis once. The extra rotation is in native local
        // axes between R and S, even for signed, nonuniform scale.
        let translation_rotation = native(
            Affine::from_trs(
                source.translation_bits.map(f32::from_bits),
                source.rotation_bits.map(f32::from_bits),
                [1.; 3],
            )
            .and_then(Affine::reflect_z),
            "Swing rest orientation",
        )?;
        let key = |time, value| ScalarHermiteKey {
            time,
            value,
            in_derivative: 0.,
            out_derivative: 0.,
        };
        let curve = ScalarHermiteCurve::try_new(&[key(0., 0.), key(1., spec.degrees), key(2., 0.)])
            .map_err(|err| err.to_string())?;
        Ok(Self {
            rest: definition.locals[index],
            spec,
            curve,
            translation_rotation,
            scale: source.scale_bits.map(f32::from_bits),
        })
    }

    fn local_at(&self, degrees: f32) -> Result<Affine> {
        if degrees == 0. {
            return Ok(self.rest);
        }
        let axis = [Vec3::X, Vec3::Y, Vec3::Z][usize::from(self.spec.axis)];
        let rotation = Quat::from_axis_angle(axis, degrees.to_radians());
        native(
            Affine::from_trs([0.; 3], rotation.to_array(), self.scale)
                .and_then(|motion| self.translation_rotation.compose(motion)),
            "Swing local transform",
        )
    }

    fn angle(&self, ticks: u64, alpha: f32) -> Result<f32> {
        // The camera samples the previous and current completed simulation
        // ticks. Reduce in integers before converting, including after long runs.
        let peak = u64::from(self.spec.peak_ticks);
        let phase = if ticks == 0 {
            0.
        } else {
            let previous = (ticks - 1) % (2 * peak);
            ((previous as f64 + f64::from(alpha)) / peak as f64) as f32
        };
        self.curve.sample(phase).map_err(|error| error.to_string())
    }

    fn report(&self, angle: f32) -> Value {
        let axis = ["x", "y", "z"][usize::from(self.spec.axis)];
        json!({
            "node": self.spec.node, "axis": axis,
            "peak_degrees": self.spec.degrees, "peak_ticks": self.spec.peak_ticks,
            "angle_degrees": angle,
        })
    }
}

impl Swing {
    pub(super) fn new(
        spec: SwingSpec,
        cache: &PositionOnlyCharacterCache,
        definition: NativeRigDefinition,
        candidate: Candidate,
    ) -> Result<Self> {
        let prepare = |track| Track::new(track, cache, &definition);
        Ok(Self {
            first: prepare(spec.first)?,
            second: spec.second.map(prepare).transpose()?,
            definition,
            candidate,
            last: Sample::default(),
            reused: 0,
        })
    }

    pub(super) fn sample(&mut self, ticks: u64, alpha: f32) -> Result<()> {
        if !(0.0..=1.0).contains(&alpha) {
            return Err("Pose interpolation fraction outside 0..1".into());
        }
        // Every track reads the same clock. Finish all fallible local math
        // before touching the definition, independent of hierarchy order.
        let mut next = Sample {
            ticks,
            alpha,
            angles: [0.; 2],
        };
        let mut changes = [None; 2];
        let tracks = std::iter::once(&self.first).chain(self.second.as_ref());
        for (i, track) in tracks.enumerate() {
            let angle = track.angle(ticks, alpha)?;
            next.angles[i] = angle;
            if angle != self.last.angles[i] {
                changes[i] = Some((usize::from(track.spec.node), track.local_at(angle)?));
            }
        }
        if next.angles == self.last.angles {
            self.reused += 1;
        } else {
            // Targets are distinct. A second swap restores their exact old bits
            // if the shared hierarchy or either skin rejected this sample.
            let mut swap_locals = |definition: &mut NativeRigDefinition| {
                for (index, local) in changes.iter_mut().flatten() {
                    std::mem::swap(&mut definition.locals[*index], local);
                }
            };
            swap_locals(&mut self.definition);
            if let Err(error) = self.candidate.deform(&self.definition) {
                swap_locals(&mut self.definition);
                return Err(error);
            }
        }
        self.last = next;
        Ok(())
    }

    pub(super) fn report(&self) -> Value {
        let first = self.first.report(self.last.angles[0]);
        let mut key_bytes = std::mem::size_of_val(self.first.curve.keys());
        let mut report = if let Some(second) = &self.second {
            key_bytes += std::mem::size_of_val(second.curve.keys());
            json!({ "tracks": [first, second.report(self.last.angles[1])] })
        } else {
            // Preserve the single-track diagnostic schema.
            first
        };
        report["completed_ticks"] = json!(self.last.ticks);
        report["alpha"] = json!(self.last.alpha);
        report["reused_samples"] = json!(self.reused);
        report["evaluated_skins"] = json!(self.candidate.outputs.len());
        report["boxed_state_bytes"] = json!(std::mem::size_of::<Self>());
        report["curve_key_logical_bytes"] = json!(key_bytes);
        report
    }
}
