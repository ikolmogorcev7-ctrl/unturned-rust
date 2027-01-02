//! PlayerLifeUI.updateHotbar and SleekHotbarEntry. A sparse row with the
//! original unrotated footprint, laid out only when the HUD changes.
use super::*;

fn row(size: [f32; 2], scale: f32, dimensions: impl Iterator<Item = Size>) -> ([f32; 2], f32) {
    let (width, height) = dimensions.fold((0., 0_f32), |(w, h), [x, y]| {
        (w + 25. * x as f32 + 5., h.max(y as f32 * 25.))
    });
    let width = (width - 5.).max(0.);
    let s = scale
        .min((size[0] - 20.).max(1.) / width.max(1.))
        .min(size[1] / (height + 120.));
    (
        [(size[0] - width * s) * 0.5, size[1] - (90. + height) * s],
        s,
    )
}
impl Canvas<'_> {
    pub(super) fn hotbar(&mut self, p: &Panel) {
        let keys = p.visible_keys();
        let bindings = || {
            keys.bindings().filter_map(|(key, id)| {
                let i = p.state.item(id)?;
                Some((key, i, &p.catalog[&i.kind]))
            })
        };
        let ([mut x, y], s) = row(
            self.size,
            self.s,
            bindings().map(|(_, _, e)| e.definition.size),
        );
        for (key, item, e) in bindings() {
            let active = p.held() == Some(item.id);
            let [w, h] = e.definition.size.map(|n| n as f32 * 25. * s);
            let opacity = if active { 0.75 } else { 0.5 };
            let b = rect(x, y, w, h);
            if let Some(art) = self.art {
                self.image(b, art.hud_region(item.kind), [1., 1., 1., opacity]);
            } else {
                self.icon(b, e, 0, opacity);
            }
            let mut ink = GOLD;
            if !active {
                ink[3] = 0.75;
            }
            self.shaded(
                rect(x + w - 50. * s, y, 50. * s, 16. * s),
                key,
                ink,
                s / self.s,
                1.,
            );
            if active && let Some(n) = e.quality(item) {
                self.shaded(
                    rect(x + w * 0.5 - 25. * s, y + h, 50. * s, 16. * s),
                    &format!("{n}%"),
                    column::quality(n),
                    s / self.s,
                    0.5,
                );
            }
            x += w + 5. * s;
        }
    }
}

#[test]
fn sparse_row_uses_the_tallest_entry_and_no_empty_slots() {
    let sizes = [[1, 1], [1, 1], [1, 2], [2, 1], [2, 1], [2, 2]];
    let ([x, y], s) = row([3440., 1440.], 1., sizes.into_iter());
    assert_eq!((x, y, s), (1595., 1300., 1.));
}
