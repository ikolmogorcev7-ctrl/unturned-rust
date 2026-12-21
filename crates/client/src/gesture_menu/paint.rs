//! Draw packet encoding for the overlay shader. Coordinates and hit regions
//! use the same physical framebuffer pixels. Colours are linear RGBA.
use super::layout::Rect;
type Ink = [f32; 4];
type Item = [u32; 32];
const GOLD: Ink = [1., 0.53, 0.038, 1.];
const INK: Ink = [0.009, 0.014, 0.021, 0.86];

// Original fixed-width 5x7 pixel alphabet for the ASCII catalog ID contract.
fn rows(ch: u8) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        b'A' => [14, 17, 17, 31, 17, 17, 17],
        b'B' => [30, 17, 17, 30, 17, 17, 30],
        b'C' => [14, 17, 16, 16, 16, 17, 14],
        b'D' => [28, 18, 17, 17, 17, 18, 28],
        b'E' => [31, 16, 16, 30, 16, 16, 31],
        b'F' => [31, 16, 16, 30, 16, 16, 16],
        b'G' => [14, 17, 16, 23, 17, 17, 15],
        b'H' => [17, 17, 17, 31, 17, 17, 17],
        b'I' => [14, 4, 4, 4, 4, 4, 14],
        b'J' => [7, 2, 2, 2, 2, 18, 12],
        b'K' => [17, 18, 20, 24, 20, 18, 17],
        b'L' => [16, 16, 16, 16, 16, 16, 31],
        b'M' => [17, 27, 21, 21, 17, 17, 17],
        b'N' => [17, 25, 25, 21, 19, 19, 17],
        b'O' => [14, 17, 17, 17, 17, 17, 14],
        b'P' => [30, 17, 17, 30, 16, 16, 16],
        b'Q' => [14, 17, 17, 17, 21, 18, 13],
        b'R' => [30, 17, 17, 30, 20, 18, 17],
        b'S' => [15, 16, 16, 14, 1, 1, 30],
        b'T' => [31, 4, 4, 4, 4, 4, 4],
        b'U' => [17, 17, 17, 17, 17, 17, 14],
        b'V' => [17, 17, 17, 17, 17, 10, 4],
        b'W' => [17, 17, 17, 21, 21, 21, 10],
        b'X' => [17, 17, 10, 4, 10, 17, 17],
        b'Y' => [17, 17, 10, 4, 4, 4, 4],
        b'Z' => [31, 1, 2, 4, 8, 16, 31],
        b'0' => [14, 17, 19, 21, 25, 17, 14],
        b'1' => [4, 12, 4, 4, 4, 4, 14],
        b'2' => [14, 17, 1, 6, 8, 16, 31],
        b'3' => [30, 1, 1, 14, 1, 1, 30],
        b'4' => [2, 6, 10, 18, 31, 2, 2],
        b'5' => [31, 16, 16, 30, 1, 1, 30],
        b'6' => [14, 16, 16, 30, 17, 17, 14],
        b'7' => [31, 1, 2, 4, 8, 8, 8],
        b'8' => [14, 17, 17, 14, 17, 17, 14],
        b'9' => [14, 17, 17, 15, 1, 1, 14],
        b'[' => [14, 8, 8, 8, 8, 8, 14],
        b']' => [14, 2, 2, 2, 2, 2, 14],
        b'_' => [0, 0, 0, 0, 0, 0, 31],
        _ => [0; 7],
    }
}

pub(crate) fn packet(
    extent: [f32; 2],
    rect: [f32; 4],
    color: Ink,
    radius: f32,
    scale: f32,
) -> Item {
    let mut item = [0; 32];
    item[..4].copy_from_slice(&rect.map(f32::to_bits));
    item[4..8].copy_from_slice(&color.map(f32::to_bits));
    item[8..12].copy_from_slice(&[extent[0], extent[1], radius, scale].map(f32::to_bits));
    item
}

/// Apply the same translation to solid rectangles and atlas sprites.
pub(crate) fn translate_y(items: &mut [Item], dy: f32) {
    for packet in items {
        packet[1] = (f32::from_bits(packet[1]) + dy).to_bits();
    }
}

// At most two lines, each split into at most three 10-glyph strips.
pub(super) const ITEMS_PER_BUTTON: usize = 7;
pub(super) fn draw(
    dst: &mut Vec<Item>,
    size: [u32; 2],
    buttons: &[Rect],
    names: &[String],
    hover: Option<usize>,
) {
    let extent = size.map(|x| x as f32);
    let [w, h] = extent;
    let r = (h / 240.).clamp(2., 6.);
    dst.push(packet(
        extent,
        [w * 0.5 - r, h * 0.5 - r, r * 2., r * 2.],
        [0.25, 0.9, 0.08, 1.],
        r,
        0.,
    ));
    for (slot, (b, name)) in buttons.iter().zip(names).enumerate() {
        let hot = hover == Some(slot);
        let bg = if hot { GOLD } else { INK };
        let fg = if hot { [0.012, 0.018, 0.024, 1.] } else { GOLD };
        dst.push(packet(
            extent,
            [b.x, b.y, b.width, b.height],
            bg,
            b.height * 0.26,
            0.,
        ));
        fallback_label(dst, extent, b, name, fg);
    }
}

// Keep the SDK panel style and dimensions. Scale about the projected
// center of the target, including when part of the panel leaves the screen.
pub(crate) fn hint(
    dst: &mut Vec<Item>,
    size: [u32; 2],
    hint: crate::interaction::Hint,
    scale: f32,
    theme: Option<&Theme>,
) {
    let extent = size.map(|n| n as f32);
    let [x, y] = hint.center_px;
    let (width, height) = (200. * scale, 50. * scale);
    let rect = Rect {
        x: (x - width * 0.5).round(),
        y: (y - height * 0.5).round(),
        width,
        height,
    };
    if rect.x >= extent[0]
        || rect.y >= extent[1]
        || rect.x + rect.width <= 0.
        || rect.y + rect.height <= 0.
    {
        return;
    }
    let area = [rect.x, rect.y, rect.width, rect.height];
    if let Some(t) = theme {
        dst.push(sprite(extent, area, t.style.buttons[0], WHITE, 9. * scale));
        if let Some(label) = label_sprite(extent, rect, t, hint.label.id, scale) {
            dst.push(label);
            return;
        }
    } else {
        dst.push(packet(extent, area, [0., 0., 0., 0.75], 9. * scale, 0.));
    }
    // Old profiles and minimal, unthemed clients remain usable.
    fallback_label(dst, extent, &rect, hint.label.text, FONT);
}

fn fallback_label(dst: &mut Vec<Item>, extent: [f32; 2], b: &Rect, name: &str, fg: Ink) {
    let lines = name.len().div_ceil(24);
    let length = name.len().div_ceil(lines);
    let fit = (b.width * 0.89 / (6 * length) as f32).min(b.height * 0.54 / (9 * lines - 2) as f32);
    let scale = if fit >= 1. { fit.floor() } else { fit };
    let top = b.y + (b.height - (lines * 9 - 2) as f32 * scale) * 0.5;
    for (row, line) in name.as_bytes().chunks(length).enumerate() {
        let left = b.x + (b.width - (line.len() * 6 - 1) as f32 * scale) * 0.5;
        for (strip, chunk) in line.chunks(10).enumerate() {
            let x = left.round() + strip as f32 * 60. * scale;
            let y = top.round() + row as f32 * 9. * scale;
            let mut cmd = packet(
                extent,
                [x, y, chunk.len() as f32 * 6. * scale, 7. * scale],
                fg,
                0.,
                scale,
            );
            for (i, &c) in chunk.iter().enumerate() {
                let [a, b, c, d, e, f, g] = rows(c);
                cmd[12 + 2 * i] = u32::from_le_bytes([a, b, c, d]);
                cmd[13 + 2 * i] = u32::from_le_bytes([e, f, g, 0]);
            }
            dst.push(cmd);
        }
    }
}

use super::{
    Menu, Target,
    layout::Layout,
    theme::{Region, SIDE, Theme, centered},
};

const FONT: Ink = [1., 0.423, 0., 1.];
const WHITE: Ink = [1.; 4];
pub(crate) fn sprite(
    extent: [f32; 2],
    rect: [f32; 4],
    source: Region,
    tint: Ink,
    border: f32,
) -> Item {
    sliced_sprite(extent, rect, source, tint, border, 9.)
}

pub(crate) fn sliced_sprite(
    extent: [f32; 2],
    rect: [f32; 4],
    source: Region,
    tint: Ink,
    border: f32,
    inset_texels: f32,
) -> Item {
    let [x, y, w, h] = source;
    let uv = [x, y, x + w, y + h].map(|v| v as f32 / SIDE as f32);
    let mut out = packet(extent, rect, tint, 0., if border > 0. { -2. } else { -1. });
    out[12..16].copy_from_slice(&uv.map(f32::to_bits));
    if border > 0. {
        out[16..20].fill(border.to_bits());
        out[20..24].fill((inset_texels / SIDE as f32).to_bits());
    }
    out
}

fn label_sprite(extent: [f32; 2], b: Rect, theme: &Theme, id: &str, scale: f32) -> Option<Item> {
    let label = theme.style.labels.iter().find(|l| l.id == id)?;
    let variant = if scale <= 1. {
        0
    } else if scale <= 1.5 {
        1
    } else {
        2
    };
    let text_scale = scale / [1., 1.5, 2.][variant];
    let region = label.variants[variant];
    let mut rect = centered(
        b,
        region[2] as f32 * text_scale,
        region[3] as f32 * text_scale,
    );
    rect[0] = rect[0].round();
    rect[1] = rect[1].round();
    Some(sprite(extent, rect, region, FONT, 0.))
}

pub(super) fn styled(
    dst: &mut Vec<Item>,
    menu: &Menu,
    layout: &Layout,
    names: &[String],
    theme: &Theme,
) {
    let extent = menu.extent.map(|n| n as f32);
    let style = &theme.style;
    let scale = layout.faces()[0].width / 40.;
    let [w, h] = extent;
    let mid = |size: f32| [(w - size) * 0.5, (h - size) * 0.5, size, size];
    dst.push(packet(
        extent,
        mid(5. * scale),
        [0.01, 0.02, 0.004, 1.],
        2.5 * scale,
        0.,
    ));
    dst.push(packet(
        extent,
        mid(3.5 * scale),
        [0.027, 0.55, 0.0116, 1.],
        1.75 * scale,
        0.,
    ));
    let button = |b: Rect, target: Target| {
        let state = if menu.hover == Some(target) {
            if menu.pressed == Some(target) { 2 } else { 1 }
        } else {
            0
        };
        sprite(
            extent,
            [b.x, b.y, b.width, b.height],
            style.buttons[state],
            WHITE,
            9. * match target {
                Target::Face(_) => scale,
                Target::Gesture(_) => b.height / 30.,
            },
        )
    };
    for (i, &b) in layout.faces().iter().enumerate() {
        dst.push(button(b, Target::Face(i)));
        let square = centered(b, 20. * scale, 20. * scale);
        dst.push(packet(extent, square, theme.swatch, 0., 0.));
        dst.push(sprite(
            extent,
            centered(b, 16. * scale, 16. * scale),
            style.faces[i],
            WHITE,
            0.,
        ));
        if i >= theme.selectable {
            dst.push(sprite(extent, square, style.lock, WHITE, 0.));
        }
    }
    let label_scale = layout.buttons().first().map_or(scale, |b| b.height / 30.);
    for (i, (&b, name)) in layout.buttons().iter().zip(names).enumerate() {
        dst.push(button(b, Target::Gesture(i)));
        if let Some(item) = label_sprite(extent, b, theme, name, label_scale) {
            dst.push(item);
        } else {
            fallback_label(dst, extent, &b, name, GOLD);
        }
    }
    if menu.software_cursor()
        && let Some([x, y]) = menu.cursor
    {
        dst.push(sprite(
            extent,
            [x, y, 20. * scale, 20. * scale],
            style.cursor,
            super::cursor::TINT,
            0.,
        ));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prompt_size_is_independent_of_resolution_and_not_pinned_to_screen_edges() {
        use crate::interaction::{Hint, Label};
        let label = Label {
            id: "open",
            text: "Open [F]",
        };
        let mut out = Vec::with_capacity(3);
        for size in [[1280, 720], [3440, 1440]] {
            for scale in [0.5, 1., 1.5, 2.] {
                out.clear();
                hint(
                    &mut out,
                    size,
                    Hint {
                        item: None,
                        label,
                        center_px: [25., 160.],
                    },
                    scale,
                    None,
                );
                assert_eq!(out.len(), 2);
                let actual = std::array::from_fn(|i| f32::from_bits(out[0][i]));
                assert_eq!(
                    actual,
                    [
                        25. - 100. * scale,
                        (160. - 25. * scale).round(),
                        200. * scale,
                        50. * scale
                    ]
                );
            }
        }
        out.clear();
        hint(
            &mut out,
            [800, 600],
            Hint {
                item: None,
                label,
                center_px: [920., 300.],
            },
            1.,
            None,
        );
        assert!(out.is_empty());
    }
    #[test]
    fn all_catalog_bytes_have_pixels_and_the_longest_id_fits() {
        for c in (b'a'..=b'z').chain(b'0'..=b'9').chain(*b"_") {
            assert!(rows(c).iter().all(|&b| b < 32) && rows(c).iter().any(|&b| b != 0));
        }
        let mut out = Vec::with_capacity(1 + ITEMS_PER_BUTTON);
        let b = Rect {
            x: 50.,
            y: 100.,
            width: 150.,
            height: 30.,
        };
        draw(&mut out, [800, 600], &[b], &["w".repeat(48)], None);
        assert_eq!(out.len(), 1 + ITEMS_PER_BUTTON);
        assert_eq!(out[2][12].to_le_bytes(), [17, 17, 17, 21]);
        assert_eq!(out.last().unwrap()[19].to_le_bytes(), [21, 21, 10, 0]);
        for item in out.iter().skip(2) {
            let get = |i: usize| f32::from_bits(item[i]);
            assert!(get(0) >= b.x && get(0) + get(2) <= b.x + b.width);
            assert!(get(1) >= b.y && get(1) + get(3) <= b.y + b.height);
        }
    }
}
