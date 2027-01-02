use crate::card_text::{Error, Line, Metrics};
use std::cell::Cell;

fn fixed() -> Metrics<impl Fn(char) -> Option<f32>, impl Fn(char, char) -> f32> {
    Metrics {
        point_size: 10.,
        spacing: 0.,
        advance: |ch| Some(if ch == ' ' { 1. } else { 2. }),
        pair: |_, _| 0.,
    }
}

fn check(text: &str, width: f32, expected: &[(&str, f32)]) {
    let mut buf = [const { Line::EMPTY }; 12];
    let face = fixed();
    let n = face.layout(text, 10., width, &mut buf).unwrap();
    assert_eq!(n, expected.len());
    for (line, &(part, length)) in buf[..n].iter().zip(expected) {
        assert_eq!(&text[line.bytes.clone()], part);
        assert_eq!(line.width, length);
    }
}

#[test]
fn hard_breaks_empty_rows_and_last_separator() {
    check("", 0., &[("", 0.)]);
    check("\n", 0., &[("", 0.)]);
    check(
        "a\r\n\r\n  \nb\rc\n",
        4.,
        &[("a", 2.), ("", 0.), ("  ", 0.), ("b", 2.), ("c", 2.)],
    );
    check("\n\nx\n\n", 2., &[("", 0.), ("", 0.), ("x", 2.), ("", 0.)]);
    let mut out = [const { Line::EMPTY }; 3];
    assert_eq!(fixed().layout("è\r\n\na", 10., 8., &mut out), Ok(3));
    assert_eq!(out.map(|l| l.bytes), [0..2, 4..4, 5..6]);
}

#[test]
fn retain_spaces_and_hyphens_trim_only_the_alignment_width() {
    check(" a  b   ", 6., &[(" a  ", 3.), ("b   ", 2.)]);
    check("  a  ", 5., &[("  a  ", 4.)]);
    check("ab   c", 4., &[("ab   ", 4.), ("c", 2.)]);
    check("a-b-cd", 7., &[("a-", 4.), ("b-", 4.), ("cd", 4.)]);
    check("a b-cd", 8., &[("a b-", 7.), ("cd", 4.)]);
    check("a-b", 6., &[("a-b", 6.)]);
    check("a-b", 4., &[("a-", 4.), ("b", 2.)]);
}

#[test]
fn forced_wrap_makes_progress_on_scalar_boundaries() {
    check("ℝèя", 0., &[("ℝ", 2.), ("è", 2.), ("я", 2.)]);
    check(
        "abcdefg",
        5.,
        &[("ab", 4.), ("cd", 4.), ("ef", 4.), ("g", 2.)],
    );
    check("a abcde", 6., &[("a ", 2.), ("abc", 6.), ("de", 4.)]);
    check("a  b", 1., &[("a  ", 2.), ("b", 2.)]);
}

#[test]
fn pair_on_the_left_gap_once_and_absolute_utf8_positions() {
    let face = Metrics {
        point_size: 100.,
        spacing: 2.,
        advance: |c| Some(if c == ' ' { 10. } else { 50. }),
        pair: |a, b| match (a, b) {
            ('è', 'Z') => -7.,
            ('Z', ' ') => -1.,
            (' ', 'è') => 2.,
            _ => 0.,
        },
    };
    let text = "a\nèZ èZ  ";
    let mut out = [const { Line::EMPTY }; 3];
    // At 20: advance 10, space 2, gap 0.4. The first Z starts at
    // 10 - 1.4 + 0.4 = 9. On the same row the next è starts at 22.
    assert_eq!(face.layout(text, 20., 41., &mut out), Ok(2));
    assert_eq!(out[1].width, 41.);
    let mut seen = Vec::new();
    face.visit(text, &out[1], 20., |i, c, x| seen.push((i, c, x)))
        .unwrap();
    assert_eq!(
        seen,
        [
            (2, 'è', 0.),
            (4, 'Z', 9.),
            (5, ' ', 19.2),
            (6, 'è', 22.),
            (8, 'Z', 31.),
            (9, ' ', 41.2),
            (10, ' ', 43.6)
        ]
    );
    assert_eq!(face.layout(text, 20., 40., &mut out), Ok(3));
    assert_eq!(out[1].bytes, 2..6);
    assert_eq!(out[2].bytes, 6..11);
    assert_eq!([out[1].width, out[2].width], [19., 19.]);
    face.visit(text, &out[2], 20., |i, _, x| {
        if i == 6 {
            assert_eq!(x, 0.)
        }
    })
    .unwrap();
    assert_eq!(face.layout(text, 10., 20.5, &mut out), Ok(2));
    assert_eq!(out[1].width, 20.5);
}

#[test]
fn exact_fit_epsilon_and_pair_direction() {
    let mut out = [const { Line::EMPTY }; 3];
    for (w, n) in [(4., 1), (3.99991, 1), (3.99989, 2)] {
        assert_eq!(fixed().layout("xx", 10., w, &mut out), Ok(n));
    }
    let face = Metrics {
        point_size: 10.,
        spacing: 0.,
        advance: |_| Some(2.),
        pair: |a, b| match (a, b) {
            ('a', 'b') => -1.,
            ('b', 'a') => 1.,
            _ => 0.,
        },
    };
    assert_eq!(face.layout("ab", 10., 3., &mut out), Ok(1));
    assert_eq!(out[0].width, 3.);
    assert_eq!(face.layout("ba", 10., 4., &mut out), Ok(2));
    assert_eq!(out[0].width, 2.);
    assert_eq!(out[1].width, 2.);
    // The pair of b with the next glyph cannot make b itself overflow.
    assert_eq!(face.layout("aba", 10., 3., &mut out), Ok(2));
    assert_eq!(out[0].bytes, 0..2);
}

#[test]
fn invalid_metrics_missing_glyph_capacity_and_invalid_slices() {
    let mut out = [const { Line::EMPTY }; 2];
    let mut face = fixed();
    assert_eq!(
        face.layout("", 10., 1., &mut []),
        Err(Error::Capacity { byte: 0 })
    );
    assert_eq!(
        face.layout("èxy", 10., 2., &mut out),
        Err(Error::Capacity { byte: 3 })
    );
    assert_eq!(
        face.layout("a\n\nb", 10., 20., &mut out),
        Err(Error::Capacity { byte: 3 })
    );
    let missing = Metrics {
        point_size: 1.,
        spacing: 0.,
        advance: |c| (c != '?').then_some(1.),
        pair: |_, _| 0.,
    };
    assert_eq!(
        missing.layout("è?", 1., 3., &mut out),
        Err(Error::Unsupported { byte: 2, ch: '?' })
    );
    for r in [1..2, 0..9, 2..3] {
        let bad = Line {
            bytes: r,
            width: 0.,
        };
        assert_eq!(
            face.visit("è\n", &bad, 10., |_, _, _| panic!()),
            Err(Error::LineRange)
        );
    }
    for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1., 0.] {
        assert_eq!(face.layout("a", v, 1., &mut out), Err(Error::Parameters));
        face.point_size = v;
        assert_eq!(face.layout("", 10., 1., &mut out), Err(Error::Parameters));
        face.point_size = 10.;
        if v != 0. {
            assert_eq!(face.layout("a", 10., v, &mut out), Err(Error::Parameters));
            face.spacing = v;
            assert_eq!(face.layout("a", 10., 1., &mut out), Err(Error::Parameters));
            face.spacing = 0.;
        }
        let m = Metrics {
            point_size: 10.,
            spacing: 0.,
            advance: |_| Some(v),
            pair: |_, _| 0.,
        };
        assert_eq!(
            m.layout("a", 10., 1., &mut out),
            Err(Error::Metric { byte: 0 })
        );
    }
    for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -5.] {
        let m = Metrics {
            point_size: 10.,
            spacing: 0.,
            advance: |_| Some(2.),
            pair: |_, _| v,
        };
        assert_eq!(
            m.layout("èa", 10., 4., &mut out),
            Err(Error::Metric { byte: 2 })
        );
    }
    face.point_size = f32::MIN_POSITIVE;
    assert_eq!(
        face.layout("a", f32::MAX, 1., &mut out),
        Err(Error::Metric { byte: 0 })
    );
}

#[test]
fn callbacks_stay_linear_on_long_partial_words() {
    let n = Cell::new(0);
    let pairs = Cell::new(0);
    let face = Metrics {
        point_size: 1.,
        spacing: 0.,
        advance: |_| {
            n.set(n.get() + 1);
            Some(1.)
        },
        pair: |_, _| {
            pairs.set(pairs.get() + 1);
            0.
        },
    };
    let text = "abc defghijklmnopqrstuvwxyz ".repeat(128);
    let mut out = [const { Line::EMPTY }; 512];
    let count = face.layout(&text, 1., 25., &mut out).unwrap();
    assert!(n.get() <= 2 * text.len() && pairs.get() <= n.get());
    n.set(0);
    pairs.set(0);
    let mut next = 0;
    for line in &out[..count] {
        assert_eq!(line.bytes.start, next);
        face.visit(&text, line, 1., |byte, _, _| {
            assert_eq!(byte, next);
            next += 1;
        })
        .unwrap();
    }
    assert_eq!(next, text.len());
    assert_eq!(n.get(), next);
    assert_eq!(pairs.get(), next - count);
}
// An independent, synthetic face at size 100. Its packed steps below already
// contain 0.12 at size 12, like distance.rs. Pass the original advances.
#[test]
fn spacing_once_changes_the_break_without_changing_ui_scale() {
    let text = "zz z";
    let face = Metrics {
        point_size: 100.,
        spacing: 1.,
        advance: |c| Some(if c == ' ' { 25. } else { 50. }),
        pair: |_, _| 0.,
    };
    let mut lines = [const { Line::EMPTY }; 2];
    let packed = [6.12_f32, 6.12, 3.12, 6.12];
    let width = packed.iter().sum::<f32>() - 0.12;
    assert!((width - 21.36).abs() < 0.00001);
    assert_eq!(face.layout(text, 12., 21.36, &mut lines), Ok(1));
    assert!((lines[0].width - width).abs() < 0.00001);
    for ui_scale in [1., 1.25] {
        let mut positions = [0.; 4];
        face.visit(text, &lines[0], 12., |i, _, x| positions[i] = x * ui_scale)
            .unwrap();
        for (x, expected) in positions.into_iter().zip([0., 6.12, 12.24, 15.36]) {
            assert!((x - expected * ui_scale).abs() < 0.00001);
        }
    }
    assert_eq!(face.layout(text, 12., 21.2, &mut lines), Ok(2));
    assert_eq!(lines[0].bytes, 0..3);
    assert_eq!(lines[0].width, 12.12);
    assert_eq!(lines[1].bytes, 3..4);
    assert_eq!(lines[1].width, 6.);
}
