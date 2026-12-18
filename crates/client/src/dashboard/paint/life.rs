//! PlayerLifeUI.cs:681–887 and 2064–2175 (SDK c8f74c43).
//! Regions share the dashboard atlas. No textures are created during play.
use super::*;
use native_engine::life::{Temperature, Vitals};

const BARS: [(&str, [u8; 3]); 6] = [
    ("life_health", [191, 31, 31]),
    ("life_food", [171, 128, 25]),
    ("life_water", [50, 152, 200]),
    ("life_virus", [31, 135, 31]),
    ("life_stamina", [220, 180, 19]),
    ("life_oxygen", [180, 180, 180]),
];
const STATUS: [&str; 7] = [
    "life_bleeding",
    "life_broken",
    "life_starved",
    "life_dehydrated",
    "life_infected",
    "life_drowned",
    "life_asphyxiatingstatus",
];

const TEMPERATURES: [(Temperature, &str); 6] = [
    (Temperature::Warm, "life_warm"),
    (Temperature::Cold, "life_cold"),
    (Temperature::Covered, "life_covered"),
    (Temperature::Freezing, "life_freezing"),
    (Temperature::Burning, "life_burning"),
    (Temperature::Acid, "life_acid"),
];

pub(in crate::dashboard) fn validate(
    regions: &BTreeMap<String, Region>,
    heating_items: bool,
) -> Result<(), &'static str> {
    if regions.keys().any(|k| k.starts_with("life_")) {
        for (name, n) in BARS
            .iter()
            .map(|(k, _)| (*k, 20))
            .chain(STATUS.map(|k| (k, 40)))
        {
            if regions.get(name).is_none_or(|r| r[2..] != [n, n]) {
                return Err(name);
            }
        }
    }
    // A previous profile can contain all the original bars and no temperature art.
    if heating_items || TEMPERATURES.iter().any(|(_, k)| regions.contains_key(*k)) {
        for (_, name) in TEMPERATURES {
            if regions.get(name).is_none_or(|r| r[2..] != [40, 40]) {
                return Err(name);
            }
        }
    }
    Ok(())
}

fn bounds([width, height]: [f32; 2], s: f32) -> Rect {
    rect(
        10. * s,
        height - 190. * s,
        ((width - 20. * s) * 0.2).round(),
        180. * s,
    )
}

fn track(panel: Rect, s: f32, i: usize) -> Rect {
    rect(
        panel.x + 30. * s,
        panel.y + (10. + 30. * i as f32) * s,
        (panel.width - 40. * s).max(0.),
        10. * s,
    )
}

fn visible(status: Vitals) -> [bool; 7] {
    [
        status.bleeding,
        status.broken,
        status.food == 0,
        status.water == 0,
        status.immunity == 0,
        status.oxygen == 0,
        status.oxygen > 0 && status.asphyxiating,
    ]
}

// Temperatures share one slot between injuries and hunger. Missing legacy
// regions are skipped without leaving a gap or indexing a missing key.
fn icons(stats: Vitals) -> impl Iterator<Item = &'static str> {
    let v = visible(stats);
    let temperature = TEMPERATURES
        .into_iter()
        .find_map(|(t, key)| (t == stats.temperature).then_some(key));
    let active = |i: usize| v[i].then_some(STATUS[i]);
    [
        active(0),
        active(1),
        temperature,
        active(2),
        active(3),
        active(4),
        active(5),
        active(6),
    ]
    .into_iter()
    .flatten()
}

impl Canvas<'_> {
    pub(super) fn life(&mut self, stats: Vitals) {
        let Some(model) = self.art else {
            return;
        };
        let s = self.s;
        let panel = bounds(self.size, s);
        self.panel(panel, false);
        let values = [
            stats.health,
            stats.food,
            stats.water,
            stats.immunity,
            stats.stamina,
            stats.oxygen,
        ];
        for (i, ((name, rgb), value)) in BARS.into_iter().zip(values).enumerate() {
            let b = track(panel, s, i);
            self.image(
                rect(panel.x + 5. * s, b.y - 5. * s, 20. * s, 20. * s),
                model.region(name),
                WHITE,
            );
            let mut ink = portrait::ink(rgb);
            if value < 100 {
                ink[3] = 0.5;
                self.fill(b, ink, 0.);
            }
            if value > 0 {
                ink[3] = 1.;
                self.fill(
                    Rect {
                        width: (b.width * f32::from(value) / 100.).round(),
                        ..b
                    },
                    ink,
                    0.,
                );
            }
            // GlazierUtils_uGUI.GetCharacterSpacing: 10 hundredths of an em.
            self.shaded_run(
                b,
                &format!("{value}%"),
                WHITE,
                1.,
                0.5,
                TextStyle {
                    tracking: 12. * 0.10 * s,
                    ..Default::default()
                },
            );
        }
        let mut x = panel.x;
        for name in icons(stats) {
            if let Some(region) = model.optional_region(name) {
                let r = rect(x, panel.y - 60. * s, 50. * s, 50. * s);
                self.panel(r, false);
                self.image(inset(r, 5. * s), region, WHITE);
                x += 60. * s;
            }
        }
        if stats.health == 0 {
            let b = center(rect(0., 0., self.size[0], self.size[1]), 280. * s, 50. * s);
            self.panel(b, false);
            self.title(b, "Respawn [Enter]", WHITE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_scale_and_bottom_left_anchor() {
        let b = bounds([3440., 1440.], 1.);
        assert_eq!(area(b), [10., 1250., 684., 180.]);
        assert_eq!(area(track(b, 1., 0)), [40., 1260., 644., 10.]);
        assert_eq!(area(track(b, 1., 5)), [40., 1410., 644., 10.]);
        let b = bounds([1920., 1080.], 1.);
        assert_eq!(area(b), [10., 890., 380., 180.]);
        assert_eq!(area(track(b, 1., 1)), [40., 930., 340., 10.]);
    }

    #[test]
    fn no_status_duplicates_or_incomplete_atlases() {
        let mut v = Vitals::default();
        assert_eq!(visible(v), [false; 7]);
        v.asphyxiating = true;
        v.oxygen = 0;
        assert_eq!(visible(v), [false, false, false, false, false, true, false]);
        let mut atlas = BTreeMap::new();
        assert!(validate(&atlas, false).is_ok());
        assert!(validate(&atlas, true).is_err());
        atlas.insert("life_health".into(), [1, 515, 20, 20]);
        assert!(validate(&atlas, false).is_err());
    }

    #[test]
    fn one_temperature_between_injuries_and_hunger() {
        let mut atlas = BTreeMap::new();
        for (name, _) in BARS {
            atlas.insert(name.to_owned(), [1, 515, 20, 20]);
        }
        for name in STATUS {
            atlas.insert(name.to_owned(), [1, 515, 40, 40]);
        }
        assert!(validate(&atlas, false).is_ok());
        assert!(validate(&atlas, true).is_err());
        let mut v = Vitals {
            bleeding: true,
            broken: true,
            food: 0,
            ..Default::default()
        };
        assert_eq!(
            icons(v).collect::<Vec<_>>(),
            ["life_bleeding", "life_broken", "life_starved"]
        );
        for (temperature, name) in TEMPERATURES {
            v.temperature = temperature;
            assert_eq!(
                icons(v).collect::<Vec<_>>(),
                ["life_bleeding", "life_broken", name, "life_starved"]
            );
            atlas.insert(name.to_owned(), [1, 515, 40, 40]);
        }
        assert!(validate(&atlas, true).is_ok());
        atlas.remove("life_cold");
        assert_eq!(validate(&atlas, false), Err("life_cold"));
    }
}
