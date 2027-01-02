//! Give the interactive Windows cursor to the compositor. For captures and
//! other backends keep the themed sprite in the Vulkan overlay.
use super::{Menu, theme::Region};
use winit::{
    event_loop::ActiveEventLoop,
    window::{CursorIcon, CustomCursor, Window},
};

pub(crate) const TINT: [f32; 4] = [1., 0.245, 0.047, 1.];

#[derive(Debug, PartialEq, Eq)]
enum Pointer {
    Hidden,
    Desktop,
    Themed,
}

fn pointer(captured: bool, open: bool, themed: bool, native: bool) -> Pointer {
    if captured {
        Pointer::Hidden
    } else if open && themed {
        if native {
            Pointer::Themed
        } else {
            Pointer::Hidden
        }
    } else {
        Pointer::Desktop
    }
}

impl Menu {
    pub(crate) fn prepare_cursor(&mut self, events: &ActiveEventLoop) {
        if !cfg!(target_os = "windows") {
            return;
        }
        let Some(theme) = &self.theme else { return };
        let edge = (20. * self.scale.unwrap_or(1.)).round() as u16;
        self.native_cursor = pixels(&theme.rgba, theme.width, theme.style.cursor, edge)
            .and_then(|image| CustomCursor::from_rgba(image, edge, edge, 0, 0).ok())
            .map(|source| events.create_custom_cursor(source));
    }

    pub(crate) fn software_cursor(&self) -> bool {
        self.custom_cursor() && self.native_cursor.is_none()
    }

    pub(crate) fn apply_cursor(&self, window: &Window, captured: bool, dashboard: bool) {
        let mode = pointer(
            captured,
            self.is_open() || dashboard,
            self.custom_cursor(),
            self.native_cursor.is_some(),
        );
        match mode {
            Pointer::Hidden => window.set_cursor_visible(false),
            Pointer::Desktop => {
                if self.native_cursor.is_some() {
                    window.set_cursor(CursorIcon::Default);
                }
                window.set_cursor_visible(true);
            }
            Pointer::Themed => {
                if let Some(cursor) = &self.native_cursor {
                    window.set_cursor(cursor.clone());
                }
                window.set_cursor_visible(true);
            }
        }
    }
}

// The overlay multiplies the sampled texture by a linear tint. The desktop
// takes sRGB bytes with straight alpha. The hotspot stays at the upper left.
fn tinted(byte: u8, gain: f32) -> u8 {
    let v = f32::from(byte) / 255.;
    let linear = if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    };
    let out = linear * gain;
    let s = if out <= 0.0031308 {
        12.92 * out
    } else {
        1.055 * out.powf(1. / 2.4) - 0.055
    };
    (s * 255.).round() as u8
}

fn pixels(atlas: &[u8], width: u32, [x, y, w, h]: Region, edge: u16) -> Option<Vec<u8>> {
    if !(1..=40).contains(&edge)
        || [w, h] != [20, 20]
        || x.checked_add(w)? > width
        || width > 8192
        || y.checked_add(h)? > 8192
    {
        return None;
    }
    let side = u32::from(edge);
    let at = |i: u32| (2 * i + 1) * 20 / (2 * side);
    let mut image = Vec::with_capacity((side * side * 4) as usize);
    for row in 0..side {
        for col in 0..side {
            let start = (((y + at(row)) * width + x + at(col)) * 4) as usize;
            let texel = atlas.get(start..start + 4)?;
            for i in 0..3 {
                image.push(tinted(texel[i], TINT[i]));
            }
            image.push(texel[3]);
        }
    }
    image
        .as_chunks::<4>()
        .0
        .iter()
        .any(|p| p[3] != 0)
        .then_some(image)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_one_cursor_is_visible_and_capture_always_wins() {
        for open in [true, false] {
            for themed in [true, false] {
                for native in [true, false] {
                    assert_eq!(pointer(true, open, themed, native), Pointer::Hidden);
                    let os = pointer(false, open, themed, native);
                    let overlay = open && themed && !native;
                    assert_eq!(os == Pointer::Hidden, overlay);
                    assert_eq!(os == Pointer::Themed, open && themed && native);
                }
            }
        }
    }
    #[test]
    fn cursor_uses_theme_stride_hotspot_scale_and_alpha() {
        let mut atlas = vec![0; 32 * 24 * 4];
        let region = [8, 2, 20, 20];
        for y in 2..22 {
            for x in 8..28 {
                let i = (y * 32 + x) * 4;
                atlas[i..i + 4].copy_from_slice(&[255, 255, 255, 128]);
            }
        }
        let i = (2 * 32 + 8) * 4;
        atlas[i..i + 4].copy_from_slice(&[10, 0, 0, 45]);
        for side in [10, 20, 25, 30, 40] {
            let img = pixels(&atlas, 32, region, side).unwrap();
            assert_eq!(img.len(), usize::from(side).pow(2) * 4);
            if side >= 20 {
                assert_eq!(img[..4], [10, 0, 0, 45]);
            }
            assert_eq!(img[img.len() - 4..], [255, 136, 61, 128]);
            assert!(CustomCursor::from_rgba(img, side, side, 0, 0).is_ok());
        }
        assert!(pixels(&atlas[..50], 32, region, 20).is_none());
        assert!(pixels(&atlas, 32, [13, 0, 20, 20], 20).is_none());
        assert!(pixels(&atlas, 32, region, 41).is_none());
        atlas.fill(0);
        assert!(pixels(&atlas, 32, region, 20).is_none());
    }
}
