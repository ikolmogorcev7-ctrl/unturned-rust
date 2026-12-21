//! Card text uses logical measurements at the face point size. Layout and
//! drawing see the same UTF-8 bytes, including over a style or line break.
use super::*;
use crate::renderer::card_text::Line;
use std::fmt::{self, Write};

// The loader bounds descriptions and warnings to 256 bytes each. A title
// is at most 48 bytes and each generated stat has a short label and number.
const CAP: usize = 256;

pub(super) struct Label {
    bytes: [u8; CAP],
    len: usize,
    italic: [bool; CAP],
    split: usize,
    ink: [Ink; 2],
}

impl Write for Label {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let end = self.len.checked_add(s.len()).ok_or(fmt::Error)?;
        self.bytes
            .get_mut(self.len..end)
            .ok_or(fmt::Error)?
            .copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}

impl Label {
    fn new(ink: Ink) -> Self {
        Self {
            bytes: [0; CAP],
            len: 0,
            italic: [false; CAP],
            split: CAP,
            ink: [ink; 2],
        }
    }
    pub(super) fn plain(args: fmt::Arguments<'_>, ink: Ink) -> Self {
        let mut label = Self::new(ink);
        label.write_fmt(args).expect("bounded card field");
        label
    }
    pub(super) fn stat(name: &str, value: fmt::Arguments<'_>, ink: Ink, tint: Ink) -> Self {
        let mut label = Self::plain(format_args!("{name}{value}"), ink);
        label.split = name.len();
        label.ink[1] = tint;
        label
    }
    pub(super) fn rich(mut text: &str, ink: Ink) -> Self {
        let mut label = Self::new(ink);
        // Only the paired italic tag is supported in catalogue descriptions.
        // Leave incomplete or unrelated markup literal.
        while let Some((before, rest)) = text.split_once("<i>") {
            let Some((inner, after)) = rest.split_once("</i>") else {
                break;
            };
            label.write_str(before).expect("bounded description");
            let start = label.len;
            label.write_str(inner).expect("bounded description");
            label.italic[start..label.len].fill(true);
            text = after;
        }
        label.write_str(text).expect("bounded description");
        label
    }
    fn text(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).expect("whole UTF-8 writes")
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Role {
    Name,
    Hint,
    Action,
    Body,
}

impl Canvas<'_> {
    /// Returns logical row count. The caller adds margins and inter-block gaps.
    pub(super) fn card_label(&mut self, b: Rect, label: &Label, role: Role) -> usize {
        let size = if role == Role::Name { 20. } else { 12. };
        let zoom = size / 12.;
        let text = label.text();
        let metrics = self.font.metrics();
        // One slot per byte guarantees room even if no two glyphs fit.
        let mut rows = [const { Line::EMPTY }; CAP];
        let width = b.width / self.s;
        let Ok(count) = metrics.layout(text, size, width, &mut rows) else {
            return 0;
        };
        let step = self.font.line_step * zoom;
        let block = self.font.line_box * zoom + step * (count - 1) as f32;
        let y = match role {
            Role::Name | Role::Action => (b.height - block * self.s) * 0.5,
            Role::Hint | Role::Body => 0.,
        };
        let baseline = b.y + y + (self.font.line_box * 0.5 + self.font.baseline) * zoom * self.s;
        for (i, line) in rows[..count].iter().enumerate() {
            let x = b.x
                + (width - line.width)
                    * self.s
                    * match role {
                        Role::Body => 0.,
                        Role::Name | Role::Action => 0.5,
                        Role::Hint => 1.,
                    };
            let y = baseline + i as f32 * step * self.s;
            // Each run receives the same pen positions for shadow and ink.
            for shadow in [true, false] {
                if shadow && matches!(role, Role::Hint | Role::Action) {
                    continue;
                }
                let start = self.list.len();
                let shift = if shadow {
                    self.font.shadow_y * zoom * self.s
                } else {
                    0.
                };
                let result = metrics.visit(text, line, size, |byte, ch, pen| {
                    let color = if shadow {
                        [0., 0., 0., 0.75]
                    } else {
                        label.ink[usize::from(byte >= label.split)]
                    };
                    let style = TextStyle {
                        italic: label.italic[byte],
                        ..Default::default()
                    };
                    self.letter(
                        ch,
                        [x + pen * self.s, y + shift],
                        color,
                        zoom * self.s,
                        style,
                    );
                });
                debug_assert!(result.is_ok(), "same validated face and line");
                if shadow {
                    for packet in &mut self.list[start..] {
                        packet[16] = self.font.shadow_expand.to_bits();
                    }
                }
            }
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inline_styles_are_utf8_byte_ranges_and_only_complete_pairs_are_removed() {
        let label = Label::rich("è<i>אב w</i>z<i>é</i>!<i>", WHITE);
        assert_eq!(label.text(), "èאב wzé!<i>");
        for (byte, c) in label.text().char_indices() {
            assert_eq!(label.italic[byte], "אב wé".contains(c));
        }
        let x = Label::stat("è ", format_args!("{}", 9), WHITE, RED);
        assert_eq!(x.split, 3);
        assert_eq!(x.text(), "è 9");
        let mut full = Label::rich(&"Z".repeat(CAP), WHITE);
        assert!(full.write_str("x").is_err());
        assert_eq!(full.text().len(), CAP);
    }
}
