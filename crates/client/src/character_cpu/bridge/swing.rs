//! Explicit diagnostic motion on one non-root node. No clip lookup or game pose.
use super::{Affine, Candidate, NativeRigDefinition, PositionOnlyCharacterCache, Result, native};
use glam::{Quat, Vec3};
use native_engine::animation_curve::{ScalarHermiteCurve, ScalarHermiteKey};
use serde_json::{Value, json};
use std::str::FromStr;

#[derive(Clone, Copy, Debug)]
pub(crate) struct SwingSpec {
    node: u8,
    axis: u8,
    degrees: f32,
    peak_ticks: u16,
}

impl FromStr for SwingSpec {
    type Err = &'static str;

    fn from_str(raw: &str) -> std::result::Result<Self, Self::Err> {
        const INVALID: &str =
            "Expected NODE,x|y|z,DEGREES,PEAK_TICKS (0..255, nonzero ±180°, 1..30000 ticks)";
        if raw.len() > 48 {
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
    definition: NativeRigDefinition,
    pub(super) candidate: Candidate,
    spec: SwingSpec,
    curve: ScalarHermiteCurve,
    rest: Affine,
    translation_rotation: Affine,
    scale: [f32; 3],
    last: Sample,
    reused: u64,
}

#[derive(Debug, Default)]
struct Sample {
    ticks: u64,
    alpha: f32,
    angle: f32,
}

impl Swing {
    pub(super) fn new(
        spec: SwingSpec,
        cache: &PositionOnlyCharacterCache,
        definition: NativeRigDefinition,
        candidate: Candidate,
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
            definition,
            candidate,
            spec,
            curve,
            translation_rotation,
            scale: source.scale_bits.map(f32::from_bits),
            last: Sample::default(),
            reused: 0,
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

    pub(super) fn sample(&mut self, ticks: u64, alpha: f32) -> Result<()> {
        if !(0.0..=1.0).contains(&alpha) {
            return Err("Pose interpolation fraction outside 0..1".into());
        }
        // The camera samples the previous and current completed simulation
        // ticks. Reduce in integers before converting, including after long runs.
        let peak = u64::from(self.spec.peak_ticks);
        let phase = if ticks == 0 {
            0.
        } else {
            let previous = (ticks - 1) % (2 * peak);
            ((previous as f64 + f64::from(alpha)) / peak as f64) as f32
        };
        let angle = self
            .curve
            .sample(phase)
            .map_err(|error| error.to_string())?;
        if angle == self.last.angle {
            // Same local transform, including a redraw following resize.
            self.reused += 1;
        } else {
            let index = usize::from(self.spec.node);
            let next = self.local_at(angle)?;
            let previous = std::mem::replace(&mut self.definition.locals[index], next);
            if let Err(error) = self.candidate.deform(&self.definition) {
                self.definition.locals[index] = previous;
                return Err(error);
            }
        }
        self.last = Sample {
            ticks,
            alpha,
            angle,
        };
        Ok(())
    }

    pub(super) fn report(&self) -> Value {
        let axis = ["x", "y", "z"][usize::from(self.spec.axis)];
        json!({
            "node": self.spec.node, "axis": axis,
            "peak_degrees": self.spec.degrees, "peak_ticks": self.spec.peak_ticks,
            "completed_ticks": self.last.ticks, "alpha": self.last.alpha,
            "angle_degrees": self.last.angle, "reused_samples": self.reused,
            "evaluated_skins": self.candidate.outputs.len(),
            "boxed_state_bytes": std::mem::size_of::<Self>(),
            "curve_key_logical_bytes": std::mem::size_of_val(self.curve.keys()),
        })
    }
}
