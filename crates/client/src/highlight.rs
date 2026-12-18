//! Presentation state. Input polling and the simulation own interaction eligibility.
//! Presets verified separately from the geometry of the focused section.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Quality {
    #[default]
    Low,
    Medium,
    High,
    Ultra,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Filter {
    pub factor: u32,
    pub passes: u32,
    min_spread: f32,
    spread: f32,
    pub intensity: f32,
}
impl Quality {
    pub fn filter(self) -> Filter {
        let (factor, passes, min_spread, spread) = match self {
            Self::Low => (4, 1, 0.75, 0.),
            Self::Medium => (4, 2, 0.5, 0.25),
            Self::High => (2, 2, 1., 0.5),
            Self::Ultra => (1, 3, 0.5, 0.5),
        };
        Filter {
            factor,
            passes,
            min_spread,
            spread,
            intensity: 0.25,
        }
    }
}
impl Filter {
    pub fn offset(self, index: u32) -> f32 {
        self.min_spread + index as f32 * self.spread
    }
}

#[derive(Default)]
pub(crate) struct Highlight {
    target: Option<usize>,
    pub quality: Quality,
    pub alpha: f32,
}
impl Highlight {
    pub fn update(&mut self, target: Option<usize>, quality: Quality, elapsed: f32) {
        const FADE_SECONDS: f32 = 0.25;
        self.quality = quality;
        if self.target != target || target.is_none() {
            self.alpha = 0.;
            self.target = target;
        }
        if target.is_some() {
            self.alpha = (self.alpha + elapsed.max(0.) / FADE_SECONDS).min(1.);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_keeps_phase_replacement_restarts_and_loss_is_immediate() {
        let mut h = Highlight::default();
        for n in 1..=20 {
            h.update(Some(4), Quality::Low, 1. / 60.);
            assert!((h.alpha - (n as f32 / 15.).min(1.)).abs() < 1e-6);
        }
        h.update(Some(8), Quality::High, 0.125);
        assert_eq!(h.alpha, 0.5);
        h.update(Some(8), Quality::High, 0.);
        assert_eq!(h.alpha, 0.5);
        h.update(None, Quality::High, 0.125);
        assert_eq!(h.alpha, 0.);
        h.update(Some(8), Quality::High, 0.0625);
        assert_eq!(h.alpha, 0.25);
    }
    #[test]
    fn filter_spreads_are_in_reduced_texels() {
        for (q, factor, offsets) in [
            (Quality::Low, 4, vec![0.75]),
            (Quality::Medium, 4, vec![0.5, 0.75]),
            (Quality::High, 2, vec![1., 1.5]),
            (Quality::Ultra, 1, vec![0.5, 1., 1.5]),
        ] {
            let f = q.filter();
            assert_eq!(f.factor, factor);
            assert_eq!(f.intensity, 0.25);
            assert_eq!(
                (0..f.passes).map(|i| f.offset(i)).collect::<Vec<_>>(),
                offsets
            );
        }
    }
}
