//! The Powerline shapes prompts are built from: arrows, rounded ends and
//! slants. They have to meet the background beside them exactly, and a font
//! draws them at its own height, which is rarely the row's. So, as terminals
//! do, they are drawn to fit the cell instead.

use super::metrics::Metrics;

/// A step along an outline, in pixels from the cell's top left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    Move(f32, f32),
    Line(f32, f32),
    /// Two control points, then the end.
    Curve([f32; 6]),
}

/// How far a flat side reaches into its neighbour, which has the same colour.
/// Without it, a hairline shows where they meet part-way through a pixel.
const TUCK: f32 = 0.5;

pub fn is_shape(ch: char) -> bool {
    ('\u{e0b0}'..='\u{e0bf}').contains(&ch)
}

/// The outline to fill for a character, if it is one of the shapes.
pub fn outline(ch: char, m: &Metrics) -> Option<Vec<Step>> {
    if !is_shape(ch) {
        return None;
    }
    let (w, h) = (m.cell_w, m.line_h);
    // Thin shapes are bands, a little wider as most of each is on a slant.
    let band = (m.underline_thickness * 1.4).min(w / 3.0);
    let points = |points: &[(f32, f32)]| {
        let step = |(i, &(x, y))| match i {
            0 => Step::Move(x, y),
            _ => Step::Line(x, y),
        };
        points.iter().enumerate().map(step).collect::<Vec<_>>()
    };
    let rising = [(0.0, h), (w - band, 0.0), (w, 0.0), (band, h)];
    let falling = [(0.0, 0.0), (band, 0.0), (w, h), (w - band, h)];
    Some(match ch {
        '\u{e0b0}' => points(&[(-TUCK, 0.0), (0.0, 0.0), (w, h / 2.0), (0.0, h), (-TUCK, h)]),
        '\u{e0b1}' => points(&chevron(w, h, band)),
        '\u{e0b2}' => mirror(outline('\u{e0b0}', m)?, w),
        '\u{e0b3}' => mirror(outline('\u{e0b1}', m)?, w),
        '\u{e0b4}' => {
            let mut steps = points(&[(-TUCK, 0.0), (0.0, 0.0)]);
            steps.extend(bulge(w, 0.0, h));
            steps.push(Step::Line(-TUCK, h));
            steps
        }
        '\u{e0b5}' => {
            let mut steps = points(&[(0.0, 0.0)]);
            steps.extend(bulge(w, 0.0, h));
            steps.push(Step::Line(0.0, h - band));
            steps.extend(bulge(w - band, h - band, band));
            steps
        }
        '\u{e0b6}' => mirror(outline('\u{e0b4}', m)?, w),
        '\u{e0b7}' => mirror(outline('\u{e0b5}', m)?, w),
        '\u{e0b8}' => points(&[(-TUCK, 0.0), (0.0, 0.0), (w, h), (-TUCK, h)]),
        '\u{e0b9}' | '\u{e0bf}' => points(&falling),
        '\u{e0ba}' => mirror(outline('\u{e0b8}', m)?, w),
        '\u{e0bb}' | '\u{e0bd}' => points(&rising),
        '\u{e0bc}' => points(&[(-TUCK, 0.0), (w, 0.0), (0.0, h), (-TUCK, h)]),
        '\u{e0be}' => mirror(outline('\u{e0bc}', m)?, w),
        _ => return None,
    })
}

fn chevron(w: f32, h: f32, band: f32) -> [(f32, f32); 6] {
    [
        (0.0, 0.0),
        (band, 0.0),
        (w, h / 2.0),
        (band, h),
        (0.0, h),
        (w - band, h / 2.0),
    ]
}

/// Half an ellipse down (or up) the left side of the cell, out to `reach`.
fn bulge(reach: f32, from: f32, to: f32) -> [Step; 2] {
    // The usual control distance for a quarter circle.
    const K: f32 = 0.5523;
    let (middle, half) = ((from + to) / 2.0, (to - from) / 2.0);
    [
        Step::Curve([reach * K, from, reach, middle - half * K, reach, middle]),
        Step::Curve([reach, middle + half * K, reach * K, to, 0.0, to]),
    ]
}

fn mirror(steps: Vec<Step>, w: f32) -> Vec<Step> {
    let flip = |step| match step {
        Step::Move(x, y) => Step::Move(w - x, y),
        Step::Line(x, y) => Step::Line(w - x, y),
        Step::Curve([a, b, c, d, x, y]) => Step::Curve([w - a, b, w - c, d, w - x, y]),
    };
    steps.into_iter().map(flip).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::assets;
    use crate::render::metrics::from_font;

    #[test]
    fn shapes_are_exactly_as_tall_as_the_row() {
        for line_height in [1.0, 1.2, 1.6] {
            let m = from_font(assets::regular(), 14.0, line_height).unwrap();
            for ch in '\u{e0b0}'..='\u{e0bf}' {
                let ends: Vec<(f32, f32)> = outline(ch, &m)
                    .unwrap()
                    .into_iter()
                    .map(|step| match step {
                        Step::Move(x, y) | Step::Line(x, y) => (x, y),
                        Step::Curve([.., x, y]) => (x, y),
                    })
                    .collect();
                let low = ends.iter().map(|e| e.1).fold(f32::MAX, f32::min);
                let high = ends.iter().map(|e| e.1).fold(f32::MIN, f32::max);
                assert_eq!((low, high), (0.0, m.line_h), "{ch:?}");
                let inside = -TUCK..=m.cell_w + TUCK;
                assert!(ends.iter().all(|e| inside.contains(&e.0)), "{ch:?}");
            }
        }
        let m = from_font(assets::regular(), 14.0, 1.2).unwrap();
        assert_eq!(outline('a', &m), None);
        assert_eq!(outline('\u{e0a0}', &m), None);
    }
}
