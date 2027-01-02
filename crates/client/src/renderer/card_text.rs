//! Plain UTF-8 card text in logical UI units. No tag parsing, positioning,
//! character substitution, resource access or allocation.
use std::ops::Range;

// CONTENT-071, measured before the advance to the next pen position.
const WIDTH_EPSILON: f64 = 0.0001;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    /// Absolute bytes of the stripped text, including spaces but not CR/LF.
    pub bytes: Range<usize>,
    /// End of the last non-space glyph, without the following gap.
    pub width: f32,
}

impl Line {
    pub const EMPTY: Self = Self {
        bytes: 0..0,
        width: 0.,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Parameters,
    Unsupported { byte: usize, ch: char },
    Metric { byte: usize },
    Capacity { byte: usize },
    LineRange,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "card text: {self:?}")
    }
}

impl std::error::Error for Error {}

/// Use the raw font data. Advances exclude spacing. The pair callback
/// returns the first glyph's advance delta, or zero for an unlisted pair.
/// Both callbacks must be stable across wrapping and drawing.
pub struct Metrics<A, K> {
    pub point_size: f32,
    /// Normal spacing in hundredths of an em.
    pub spacing: f32,
    pub advance: A,
    pub pair: K,
}

#[derive(Clone, Copy)]
struct Scale {
    unit: f64,
    gap: f64,
}

#[derive(Default)]
struct Pen {
    previous: Option<char>,
    end: f64,
}

impl<A, K> Metrics<A, K>
where
    A: Fn(char) -> Option<f32>,
    K: Fn(char, char) -> f32,
{
    fn scale(&self, size: f32) -> Result<Scale, Error> {
        if ![size, self.point_size, self.spacing]
            .into_iter()
            .all(f32::is_finite)
            || size <= 0.
            || self.point_size <= 0.
            || self.spacing < 0.
        {
            return Err(Error::Parameters);
        }
        Ok(Scale {
            unit: f64::from(size) / f64::from(self.point_size),
            gap: f64::from(size) * f64::from(self.spacing) * 0.01,
        })
    }

    // Apply the preceding pair only when its right character is known.
    // The current character's own pair never contributes to its fit test.
    fn step(&self, pen: &mut Pen, scale: Scale, byte: usize, ch: char) -> Result<f32, Error> {
        let advance = (self.advance)(ch).ok_or(Error::Unsupported { byte, ch })?;
        let x = match pen.previous {
            Some(left) => pen.end + f64::from((self.pair)(left, ch)) * scale.unit + scale.gap,
            None => 0.,
        };
        let end = x + f64::from(advance) * scale.unit;
        if !advance.is_finite()
            || advance <= 0.
            || !x.is_finite()
            || x < 0.
            || end > f64::from(f32::MAX)
        {
            return Err(Error::Metric { byte });
        }
        pen.previous = Some(ch);
        pen.end = end;
        Ok(x as f32)
    }

    /// Return the number of initialized lines. Only use out[..count] on
    /// success. On any failure discard the scratch contents. Width may be
    /// zero. The first unbreakable glyph still makes progress.
    ///
    /// Empty input gives one empty line. CR, LF and CRLF terminate a line,
    /// including empty ones. A terminal separator adds no extra line.
    pub fn layout(
        &self,
        text: &str,
        size: f32,
        width: f32,
        out: &mut [Line],
    ) -> Result<usize, Error> {
        let scale = self.scale(size)?;
        if !width.is_finite() || width < 0. {
            return Err(Error::Parameters);
        }
        let limit = f64::from(width) + WIDTH_EPSILON;
        let mut start = 0;
        let mut count = 0;
        loop {
            let slot = out.get_mut(count).ok_or(Error::Capacity { byte: start })?;
            let (line, next) = self.row(text, start, scale, limit)?;
            *slot = line;
            count += 1;
            if next == text.len() {
                return Ok(count);
            }
            start = next;
        }
    }

    fn row(
        &self,
        text: &str,
        start: usize,
        scale: Scale,
        limit: f64,
    ) -> Result<(Line, usize), Error> {
        let mut pen = Pen::default();
        let mut width = 0.;
        let mut last_break = None;
        for (i, ch) in text[start..].char_indices() {
            let byte = start + i;
            let next = byte + ch.len_utf8();
            if matches!(ch, '\r' | '\n') {
                let crlf = ch == '\r' && text[next..].starts_with('\n');
                return Ok((
                    Line {
                        bytes: start..byte,
                        width,
                    },
                    next + usize::from(crlf),
                ));
            }
            self.step(&mut pen, scale, byte, ch)?;
            if ch != ' ' {
                if pen.end > limit && byte > start {
                    // Only the unfinished word can be revisited. A word
                    // longer than the line splits at a character boundary.
                    let (end, width) = last_break.unwrap_or((byte, width));
                    return Ok((
                        Line {
                            bytes: start..end,
                            width,
                        },
                        end,
                    ));
                }
                width = pen.end as f32;
            }
            if matches!(ch, ' ' | '-') {
                last_break = Some((next, width));
            }
        }
        Ok((
            Line {
                bytes: start..text.len(),
                width,
            },
            text.len(),
        ))
    }

    /// Visit (absolute byte, character, pen X) in line order, including
    /// spaces. Use the same input, size and metrics as a successful layout.
    pub fn visit(
        &self,
        text: &str,
        line: &Line,
        size: f32,
        mut emit: impl FnMut(usize, char, f32),
    ) -> Result<(), Error> {
        let scale = self.scale(size)?;
        let part = text.get(line.bytes.clone()).ok_or(Error::LineRange)?;
        let mut pen = Pen::default();
        for (i, ch) in part.char_indices() {
            if matches!(ch, '\r' | '\n') {
                return Err(Error::LineRange);
            }
            let byte = line.bytes.start + i;
            let x = self.step(&mut pen, scale, byte, ch)?;
            emit(byte, ch, x);
        }
        Ok(())
    }
}
