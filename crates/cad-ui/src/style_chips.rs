//! Small live previews of styles: a line at its width and dash, a hatch's
//! pattern at its angle, a dimension's arrows, a font's "Aa". The Styles tab
//! shows one before every style's name, so a style reads at a glance, and the
//! style panel's line type list shows a line for each type. Paper millimetres
//! scale to a few screen pixels: the chip is a picture of the style, not to
//! scale.

use crate::kit::c;
use cad_drawing::style::{Arrow, Dim, Font, Hatch, HatchPattern, Line, LineType, TextCase};
use cad_theme::Rgba;
use cad_words::ui::style_chips as words;
use gpui::{
    Bounds, IntoElement, ParentElement, PathBuilder, Pixels, Point, Styled, Window, canvas, div,
    point, px,
};

/// Screen pixels per paper millimetre in a chip.
const PX_PER_MM: f32 = 1.8;

fn stroke(window: &mut Window, width: f32, color: Rgba, pts: &[Point<Pixels>]) {
    let mut p = PathBuilder::stroke(px(width));
    let Some(first) = pts.first() else { return };
    p.move_to(*first);
    for q in &pts[1..] {
        p.line_to(*q);
    }
    if let Ok(path) = p.build() {
        window.paint_path(path, c(color));
    }
}

fn fill(window: &mut Window, color: Rgba, pts: &[Point<Pixels>]) {
    let mut p = PathBuilder::fill();
    let Some(first) = pts.first() else { return };
    p.move_to(*first);
    for q in &pts[1..] {
        p.line_to(*q);
    }
    p.close();
    if let Ok(path) = p.build() {
        window.paint_path(path, c(color));
    }
}

/// How thick a line of `width` mm draws in a chip.
fn chip_width(width: f64) -> f32 {
    (width as f32 * 2.6).clamp(0.8, 3.0)
}

/// A dashed run from `x0` to `x1` at height `y` (in `b`), the pattern in
/// chip pixels; dots stay at least as long as the line is thick.
fn dashed(
    window: &mut Window,
    b: Bounds<Pixels>,
    (x0, x1, y): (f32, f32, f32),
    w: f32,
    color: Rgba,
    pattern: Option<Vec<f32>>,
) {
    let at = |x: f32| point(b.origin.x + px(x), b.origin.y + px(y));
    let Some(pattern) = pattern.filter(|p| p.iter().sum::<f32>() > 0.5) else {
        stroke(window, w, color, &[at(x0), at(x1)]);
        return;
    };
    let mut x = x0;
    let mut i = 0;
    while x < x1 {
        let len = pattern[i % pattern.len()];
        if i % 2 == 0 {
            let len = len.max(1.0);
            stroke(window, w, color, &[at(x), at((x + len).min(x1))]);
        }
        x += len.max(0.5);
        i += 1;
    }
}

/// A line type drawn small: ISO 128's proportions do not survive 20
/// pixels (a chain's dot vanishes into its gaps), so chips draw each type
/// schematically, opened up for thick lines so the gaps stay open.
fn schematic(t: LineType, w: f32) -> Option<Vec<f32>> {
    let k = (w / 1.2).max(1.0);
    let p: &[f32] = match t {
        LineType::Continuous => return None,
        LineType::Dashed => &[4.5, 2.0],
        LineType::Chain => &[7.0, 2.0, 1.0, 2.0],
        LineType::DoubleChain => &[6.0, 1.8, 1.0, 1.8, 1.0, 1.8],
        LineType::Dotted => &[1.0, 2.0],
    };
    Some(p.iter().map(|v| v * k).collect())
}

/// A line style: its line across a 20 × 10 chip.
pub fn line(l: &Line, color: Rgba) -> impl IntoElement {
    let (w, t) = (chip_width(l.width), l.line_type);
    // in its own colour when it has one
    let color = match l.rgb() {
        Some([r, g, b]) => Rgba {
            r: f32::from(r) / 255.0,
            g: f32::from(g) / 255.0,
            b: f32::from(b) / 255.0,
            a: 1.0,
        },
        None => color,
    };
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            dashed(window, b, (1.0, 19.0, 5.0), w, color, schematic(t, w));
        },
    )
    .w(px(20.))
    .h(px(10.))
    .flex_none()
}

/// A line type alone, for the line type list: a longer run so a chain's
/// dot shows.
pub fn line_type(t: LineType, color: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            dashed(window, b, (1.0, 35.0, 5.0), 1.2, color, schematic(t, 1.2));
        },
    )
    .w(px(36.))
    .h(px(10.))
    .flex_none()
}

/// The part of the line through `o` along `d` inside the square
/// `[lo, hi]²`, if any.
fn clip(o: (f32, f32), d: (f32, f32), lo: f32, hi: f32) -> Option<((f32, f32), (f32, f32))> {
    let (mut t0, mut t1) = (f32::NEG_INFINITY, f32::INFINITY);
    for (p, v) in [(o.0, d.0), (o.1, d.1)] {
        if v.abs() < 1e-6 {
            if p < lo || p > hi {
                return None;
            }
            continue;
        }
        let (a, b) = ((lo - p) / v, (hi - p) / v);
        t0 = t0.max(a.min(b));
        t1 = t1.min(a.max(b));
    }
    (t1 > t0).then_some((
        (o.0 + d.0 * t0, o.1 + d.1 * t0),
        (o.0 + d.0 * t1, o.1 + d.1 * t1),
    ))
}

/// A hatch style: its pattern in a 16 × 16 square, at its angle.
pub fn hatch(h: &Hatch, color: Rgba, frame: Rgba) -> impl IntoElement {
    let (pattern, angle, spacing) = (h.pattern, h.angle, h.spacing);
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let at = |x: f32, y: f32| point(b.origin.x + px(x), b.origin.y + px(y));
            let (lo, hi) = (1.0, 15.0);
            match pattern {
                HatchPattern::Solid => {
                    fill(
                        window,
                        color,
                        &[at(lo, lo), at(hi, lo), at(hi, hi), at(lo, hi)],
                    );
                }
                HatchPattern::None => {}
                HatchPattern::Lines | HatchPattern::Cross => {
                    let gap = (spacing as f32 * PX_PER_MM).clamp(2.6, 6.0);
                    let mut angles = vec![angle as f32];
                    if pattern == HatchPattern::Cross {
                        angles.push(angle as f32 + 90.0);
                    }
                    for a in angles {
                        // y is down on screen: an angle counts anticlockwise
                        let r = a.to_radians();
                        let d = (r.cos(), -r.sin());
                        let n = (-d.1, d.0);
                        for k in -6..=6 {
                            let o = (8.0 + n.0 * gap * k as f32, 8.0 + n.1 * gap * k as f32);
                            if let Some((p, q)) = clip(o, d, lo, hi) {
                                stroke(window, 0.7, color, &[at(p.0, p.1), at(q.0, q.1)]);
                            }
                        }
                    }
                }
            }
            let r = [
                at(0.5, 0.5),
                at(15.5, 0.5),
                at(15.5, 15.5),
                at(0.5, 15.5),
                at(0.5, 0.5),
            ];
            stroke(window, 0.6, frame, &r);
        },
    )
    .w(px(16.))
    .h(px(16.))
    .flex_none()
}

/// An arrowhead at `tip`, pointing along `dir` (±1 in x).
fn arrow(
    window: &mut Window,
    b: Bounds<Pixels>,
    kind: Arrow,
    tip: f32,
    dir: f32,
    y: f32,
    color: Rgba,
) {
    let at = |x: f32, y: f32| point(b.origin.x + px(x), b.origin.y + px(y));
    let (l, h) = (4.0, 1.7);
    match kind {
        Arrow::Filled => fill(
            window,
            color,
            &[
                at(tip, y),
                at(tip - dir * l, y - h),
                at(tip - dir * l, y + h),
            ],
        ),
        Arrow::Open => stroke(
            window,
            0.8,
            color,
            &[
                at(tip - dir * l, y - h),
                at(tip, y),
                at(tip - dir * l, y + h),
            ],
        ),
        Arrow::Tick => stroke(
            window,
            1.1,
            color,
            &[at(tip - 2.4, y + 2.4), at(tip + 2.4, y - 2.4)],
        ),
        Arrow::Dot => {
            let k = 1.4;
            fill(
                window,
                color,
                &[
                    at(tip - k, y),
                    at(tip, y - k),
                    at(tip + k, y),
                    at(tip, y + k),
                ],
            );
        }
    }
}

/// A dimension style: extension lines and a dimension line with its
/// arrows, in a 20 × 10 chip.
pub fn dimension(d: &Dim, color: Rgba) -> impl IntoElement {
    let kind = d.arrow;
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let at = |x: f32, y: f32| point(b.origin.x + px(x), b.origin.y + px(y));
            let y = 4.0;
            stroke(window, 0.7, color, &[at(1.5, 1.0), at(1.5, 9.5)]);
            stroke(window, 0.7, color, &[at(18.5, 1.0), at(18.5, 9.5)]);
            stroke(window, 0.8, color, &[at(1.5, y), at(18.5, y)]);
            arrow(window, b, kind, 1.5, -1.0, y, color);
            arrow(window, b, kind, 18.5, 1.0, y, color);
        },
    )
    .w(px(20.))
    .h(px(10.))
    .flex_none()
}

/// A font style: "Aa" in its case.
pub fn font(f: &Font, color: Rgba) -> impl IntoElement {
    let text = match f.case {
        TextCase::Upper => words::AA.text(),
        _ => words::AA_2.text(),
    };
    div()
        .w(px(20.))
        .flex_none()
        .flex()
        .justify_center()
        .text_size(px(11.))
        .line_height(px(11.))
        .text_color(c(color))
        .child(text)
}
