//! Dimension, leader and mark geometry on the sheet. Tools draw their
//! previews with the same functions the layout uses, so a preview is
//! exactly the result. Everything here is sheet millimetres (y down).

use crate::display::{Fill, FillRule, Ink, Item, Owner, Stroke, Text};
use crate::geom::{self, Bounds, P2};
use crate::model::{TextAlign, TextPlace};
use crate::style::{self, Arrow};
use crate::text::font;

/// How one dimension is drawn.
#[derive(Clone, Debug)]
pub struct Pen {
    pub dim: style::Dim,
    pub line: style::Line,
    pub ink_line: Ink,
    pub ink_text: Ink,
    pub owner: Owner,
    /// Lost references draw dashed.
    pub dash: Option<Vec<f64>>,
}

impl Pen {
    /// What its style colours it (a lost one stays the lost colour).
    fn rgb(&self) -> Option<[u8; 3]> {
        if self.ink_line == Ink::Lost {
            None
        } else {
            self.line.rgb()
        }
    }

    pub fn em(&self) -> f64 {
        font().size_for_cap_height(self.dim.text_height)
    }

    fn stroke(&self, points: Vec<P2>) -> Item {
        Item::Stroke(Stroke {
            points,
            exact: None,
            width: self.line.width,
            dash: self.dash.clone(),
            ink: self.ink_line,
            owner: self.owner,
            color: self.rgb(),
        })
    }

    fn text(&self, text: &str, origin: P2, dir: P2) -> Item {
        Item::Text(Text {
            text: text.to_owned(),
            origin,
            dir,
            size: self.em(),
            ink: self.ink_text,
            owner: self.owner,
            color: self.rgb(),
        })
    }

    /// An arrowhead with its tip at `tip`, pointing along `dir`.
    pub fn arrow(&self, tip: P2, dir: P2) -> Vec<Item> {
        let d = geom::norm(dir);
        let n = geom::perp(d);
        let l = self.dim.arrow_length;
        let w = self.dim.arrow_width / 2.0;
        let base = geom::sub(tip, geom::mul(d, l));
        let a = geom::add(base, geom::mul(n, w));
        let b = geom::sub(base, geom::mul(n, w));
        match self.dim.arrow {
            Arrow::Filled => vec![Item::Fill(Fill {
                rings: vec![vec![tip, a, b]],
                rule: FillRule::NonZero,
                ink: self.ink_line,
                owner: self.owner,
                color: self.rgb(),
            })],
            Arrow::Open => vec![self.stroke(vec![a, tip, b])],
            Arrow::Tick => {
                let k = geom::mul(geom::norm(geom::add(d, n)), l * 0.5);
                vec![Item::Stroke(Stroke {
                    points: vec![geom::sub(tip, k), geom::add(tip, k)],
                    exact: None,
                    width: self.line.width * 2.0,
                    dash: None,
                    ink: self.ink_line,
                    owner: self.owner,
                    color: self.rgb(),
                })]
            }
            Arrow::Dot => vec![Item::Fill(Fill {
                rings: vec![geom::arc_points(
                    tip,
                    w.max(0.3),
                    0.0,
                    std::f64::consts::TAU,
                    0.02,
                )],
                rule: FillRule::NonZero,
                ink: self.ink_line,
                owner: self.owner,
                color: self.rgb(),
            })],
        }
    }

    /// A dot at a free leader's tip.
    pub fn dot(&self, at: P2) -> Item {
        Item::Fill(Fill {
            rings: vec![geom::arc_points(at, 0.5, 0.0, std::f64::consts::TAU, 0.02)],
            rule: FillRule::NonZero,
            ink: self.ink_line,
            owner: self.owner,
            color: self.rgb(),
        })
    }
}

/// The reading direction for text along `dir`: never upside down; a
/// vertical line reads upward (from the right, ISO 129).
pub fn upright(dir: P2) -> P2 {
    let d = geom::norm(dir);
    if d[0] < -1e-9 || (d[0].abs() <= 1e-9 && d[1] > 0.0) {
        geom::mul(d, -1.0)
    } else {
        d
    }
}

/// A text run centred on `center` (horizontally along `dir`, vertically
/// on half the cap height).
pub fn centred_text(text: &str, center: P2, dir: P2, size: f64) -> (P2, Bounds) {
    let f = font();
    let w = f.width(text, size);
    let up = [dir[1], -dir[0]];
    let origin = geom::sub(
        geom::sub(center, geom::mul(dir, w / 2.0)),
        geom::mul(up, f.cap_height(size) / 2.0),
    );
    let t = Text {
        text: text.into(),
        origin,
        dir,
        size,
        ink: Ink::AnnotationText,
        owner: Owner::None,
        color: None,
    };
    (origin, t.bounds())
}

/// What a dimension drew: its items and the box its text takes.
pub struct Drawn {
    pub items: Vec<Item>,
    pub text_box: Bounds,
}

impl Drawn {
    /// Its value marked as not the model's (an override):
    /// every run of its text underlined, as ISO 129-1 and ASME Y14.5 mark
    /// a value not to scale. The line runs inside the text's box, which
    /// the dimension line already stops short of.
    pub fn underline(&mut self) {
        let f = font();
        let lines: Vec<Item> = self
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Text(t) => Some(t),
                _ => None,
            })
            .map(|t| {
                let w = f.width(&t.text, t.size);
                let down = geom::mul(t.up(), -0.45 * f.descent(t.size));
                let a = geom::add(t.origin, down);
                Item::Stroke(Stroke {
                    points: vec![a, geom::add(a, geom::mul(t.dir, w))],
                    exact: None,
                    width: (t.size * 0.06).max(0.13),
                    dash: None,
                    ink: t.ink,
                    owner: t.owner,
                    color: t.color,
                })
            })
            .collect();
        self.items.extend(lines);
    }
}

/// A linear dimension between sheet points `s1` and `s2`, measured along
/// `dir` (unit), its line through `t` where the text sits.
#[allow(clippy::too_many_arguments)]
pub fn linear(
    pen: &Pen,
    s1: P2,
    s2: P2,
    dir: P2,
    t: P2,
    text: &str,
    arrows_out: bool,
    align: TextAlign,
    place: TextPlace,
) -> Drawn {
    let dir = geom::norm(dir);
    let n = geom::perp(dir);
    let foot = |s: P2| geom::add(s, geom::mul(n, geom::dot(geom::sub(t, s), n)));
    let (d1, d2) = (foot(s1), foot(s2));
    let mut items = Vec::new();
    // Extension lines: a gap off the object, an overshoot past the line.
    // A short one keeps half its length clear rather than vanishing.
    for (s, d) in [(s1, d1), (s2, d2)] {
        let v = geom::sub(d, s);
        let l = geom::len(v);
        if l > 1e-6 {
            let u = geom::mul(v, 1.0 / l);
            let gap = pen.dim.gap.min(l * 0.5);
            items.push(pen.stroke(vec![
                geom::add(s, geom::mul(u, gap)),
                geom::add(d, geom::mul(u, pen.dim.overshoot)),
            ]));
        }
    }
    // Where the text sits along the line.
    let len = geom::dist(d1, d2);
    let along = if len > 1e-9 {
        geom::dot(geom::sub(t, d1), geom::norm(geom::sub(d2, d1)))
    } else {
        0.0
    };
    let u12 = if len > 1e-9 {
        geom::norm(geom::sub(d2, d1))
    } else {
        dir
    };
    let tc = geom::add(d1, geom::mul(u12, along));
    let size = pen.em();
    let f = font();
    let tw = f.width(text, size);
    let tdir = match align {
        TextAlign::Parallel => upright(u12),
        TextAlign::Perpendicular => upright(geom::perp(u12)),
        TextAlign::Horizontal => [1.0, 0.0],
    };
    let text_center = match place {
        TextPlace::Inline => tc,
        // above the line (ISO): clear of it by the gap, however the text
        // is turned
        TextPlace::Offset => {
            let r = upright(u12);
            let up = [r[1], -r[0]];
            let across = geom::dot(tdir, up).abs() * tw / 2.0
                + geom::dot(geom::perp(tdir), up).abs() * f.cap_height(size) / 2.0;
            geom::add(tc, geom::mul(up, pen.dim.gap + across))
        }
    };
    let (origin, text_box) = centred_text(text, text_center, tdir, size);
    // The line runs between the arrows, out to the text when it is outside.
    let lo = along.min(0.0) - if along < 0.0 { tw / 2.0 + 1.0 } else { 0.0 };
    let hi = along.max(len) + if along > len { tw / 2.0 + 1.0 } else { 0.0 };
    let inside_room = len - 2.0 * pen.dim.arrow_length;
    let out = arrows_out || inside_room < 1.0;
    let (mut a, mut b) = (lo, hi);
    if out {
        a = a.min(-pen.dim.arrow_length * 2.0);
        b = b.max(len + pen.dim.arrow_length * 2.0);
    }
    let line = vec![
        geom::add(d1, geom::mul(u12, a)),
        geom::add(d1, geom::mul(u12, b)),
    ];
    if place == TextPlace::Inline {
        for piece in geom::clip_outside_box(&line, &text_box.inflate(0.8)) {
            items.push(pen.stroke(piece));
        }
    } else {
        items.push(pen.stroke(line));
    }
    let k = if out { -1.0 } else { 1.0 };
    items.extend(pen.arrow(d1, geom::mul(u12, -k)));
    items.extend(pen.arrow(d2, geom::mul(u12, k)));
    items.push(pen.text(text, origin, tdir));
    Drawn { items, text_box }
}

/// Lines this close to parallel (sine of the angle between them, about
/// half a degree) take a distance rather than an angle.
pub const PARALLEL_SIN: f64 = 0.0087;

/// How a radius or diameter is drawn: the dimension's own choices.
#[derive(Clone, Copy, Debug, Default)]
pub struct RadialStyle {
    pub diameter: bool,
    /// W: the arrow on the far side of the circle from the text.
    pub far: bool,
    /// F: arrows outside, pointing in.
    pub arrows_out: bool,
    pub align: TextAlign,
    /// An arc's extent on the sheet (start, counter-clockwise sweep in the
    /// sheet's angle sense): the arrow stays on it.
    pub span: Option<(f64, f64)>,
}

/// A radius or diameter dimension of a circle (`c`, `r` on the sheet) with
/// its text at `t`. The line breaks round the text inside the circle;
/// outside, the text sits on a shoulder (horizontal) or along the line
/// (parallel, ISO 129).
pub fn radial(pen: &Pen, c: P2, r: f64, t: P2, text: &str, st: RadialStyle) -> Drawn {
    use std::f64::consts::PI;
    let mut items = Vec::new();
    let to_t = geom::sub(t, c);
    let ang = if geom::len(to_t) < 1e-9 {
        0.0
    } else {
        to_t[1].atan2(to_t[0])
    };
    // where the arrow lands: by the text, or opposite (W); on an arc, the
    // side the arc is on, else its nearer end
    let on_arc = |a: f64| {
        st.span
            .is_none_or(|(s0, sw)| geom::angle_on_arc(a, s0, s0 + sw))
    };
    let mut tip_ang = if st.far { ang + PI } else { ang };
    if !on_arc(tip_ang) {
        if on_arc(tip_ang + PI) {
            tip_ang += PI;
        } else if let Some((s0, sw)) = st.span {
            let (d0, d1) = (
                geom::wrap(tip_ang - s0).min(geom::wrap(s0 - tip_ang)),
                geom::wrap(tip_ang - (s0 + sw)).min(geom::wrap(s0 + sw - tip_ang)),
            );
            tip_ang = if d0 <= d1 { s0 } else { s0 + sw };
        }
    }
    let ud = [tip_ang.cos(), tip_ang.sin()];
    let tip = geom::add(c, geom::mul(ud, r));
    let opposite = geom::sub(c, geom::mul(ud, r));
    let outside = geom::len(to_t) > r;
    let size = pen.em();
    let f = font();
    let tw = f.width(text, size);
    let cap = f.cap_height(size);
    let ext = pen.dim.arrow_length * 2.0;
    // the text and where its line ends
    let (text_center, tdir, run): (P2, P2, Vec<P2>) = if outside {
        match st.align {
            TextAlign::Horizontal => {
                // a shoulder toward the text's side, the text after it
                let side = if to_t[0] >= 0.0 { 1.0 } else { -1.0 };
                let tip_s = geom::add(t, [side * 3.0, 0.0]);
                let center = geom::add(tip_s, [side * (tw / 2.0 + 1.0), -cap / 2.0 - 0.6]);
                (center, [1.0, 0.0], vec![t, tip_s])
            }
            // a radius has no perpendicular: along the line
            TextAlign::Parallel | TextAlign::Perpendicular => {
                // along the line, above it, the line running under the text
                let u = geom::norm(geom::sub(t, c));
                let rd = upright(u);
                let up = [rd[1], -rd[0]];
                let mid = geom::add(t, geom::mul(u, tw / 2.0 + 1.0));
                let center = geom::add(mid, geom::mul(up, pen.dim.gap + cap / 2.0));
                (center, rd, vec![t, geom::add(t, geom::mul(u, tw + 2.0))])
            }
        }
    } else {
        let tdir = match st.align {
            TextAlign::Horizontal => [1.0, 0.0],
            TextAlign::Parallel | TextAlign::Perpendicular => upright(ud),
        };
        (t, tdir, vec![])
    };
    let (origin, text_box) = centred_text(text, text_center, tdir, size);
    let gapped = |items: &mut Vec<Item>, line: Vec<P2>| {
        for piece in geom::clip_outside_box(&line, &text_box.inflate(0.8)) {
            items.push(pen.stroke(piece));
        }
    };
    if outside {
        // from the circle out to the text: through the centre for a
        // diameter, from it for a radius; F leaves the inside out and turns
        // the arrow round
        let from = if st.arrows_out {
            tip
        } else if st.diameter {
            opposite
        } else {
            c
        };
        let mut line = vec![from];
        line.extend(run);
        items.push(pen.stroke(line));
        let into = geom::norm(geom::sub(tip, t));
        if st.arrows_out {
            items.extend(pen.arrow(tip, into));
        } else {
            items.extend(pen.arrow(tip, geom::mul(ud, 1.0)));
            if st.diameter {
                items.extend(pen.arrow(opposite, geom::mul(ud, -1.0)));
            }
        }
    } else {
        // inside: across the circle (diameter) or from its centre, broken
        // round the text; F puts the arrows outside, pointing in
        let a = if st.diameter { opposite } else { c };
        let (a, b) = if st.arrows_out {
            (
                if st.diameter {
                    geom::sub(a, geom::mul(ud, ext))
                } else {
                    a
                },
                geom::add(tip, geom::mul(ud, ext)),
            )
        } else {
            (a, tip)
        };
        gapped(&mut items, vec![a, b]);
        let k = if st.arrows_out { -1.0 } else { 1.0 };
        items.extend(pen.arrow(tip, geom::mul(ud, k)));
        if st.diameter {
            items.extend(pen.arrow(opposite, geom::mul(ud, -k)));
        }
    }
    items.push(pen.text(text, origin, tdir));
    Drawn { items, text_box }
}

/// How an angle is drawn.
#[derive(Clone, Copy, Debug, Default)]
pub struct AngleStyle {
    pub reflex: bool,
    /// The sector fixed when it was placed (which way along each line);
    /// unset: the one the text is in.
    pub sides: Option<[bool; 2]>,
    pub align: TextAlign,
    /// F: arrows outside the arc's ends, pointing in.
    pub arrows_out: bool,
}

/// An angle between two lines (sheet segments) with its text at `t`. The
/// arc spans the sector (fixed at placement, or the one `t` is in), is
/// carried on to text placed outside it, and breaks round text on it.
/// Returns `None` for lines that are (nearly) parallel; else what was
/// drawn, the angle drawn (radians) and the sector's sides.
pub fn angular(
    pen: &Pen,
    l1: [P2; 2],
    l2: [P2; 2],
    t: P2,
    text: &str,
    st: AngleStyle,
) -> Option<(Drawn, f64, [bool; 2])> {
    let v = geom::line_intersection(l1[0], l1[1], l2[0], l2[1])?;
    let (start, sweep, sides) = angle_sector(v, l1, l2, t, st.reflex, st.sides)?;
    let radius = geom::dist(t, v).max(pen.dim.arrow_length * 2.0);
    let ta = geom::sub(t, v);
    let at = ta[1].atan2(ta[0]);
    // the arc: the sector, carried on to the text when it is outside
    let end = start + sweep;
    let (a0, sw) = if geom::angle_on_arc(at, start, end) {
        (start, sweep)
    } else if geom::wrap(start - at) < geom::wrap(at - end) {
        (at, geom::wrap(end - at))
    } else {
        (start, geom::wrap(at - start))
    };
    let tangent = |a: f64| [-a.sin(), a.cos()];
    let size = pen.em();
    let tdir = match st.align {
        TextAlign::Horizontal => [1.0, 0.0],
        TextAlign::Parallel | TextAlign::Perpendicular => upright(tangent(at)),
    };
    let (origin, text_box) = centred_text(text, t, tdir, size);
    let ext = pen.dim.arrow_length * 2.0 / radius;
    let (a0, sw) = if st.arrows_out {
        (a0 - ext, sw + 2.0 * ext)
    } else {
        (a0, sw)
    };
    let pts = geom::arc_points(v, radius, a0, sw, 0.02);
    let mut items = Vec::new();
    for piece in geom::clip_outside_box(&pts, &text_box.inflate(0.8)) {
        items.push(pen.stroke(piece));
    }
    // extension lines from a line's nearer end out to the arc
    for (line, ang) in [(l1, start), (l2, end)] {
        let d = [ang.cos(), ang.sin()];
        let ends = [
            geom::dot(geom::sub(line[0], v), d),
            geom::dot(geom::sub(line[1], v), d),
        ];
        let reach = ends[0].max(ends[1]);
        if reach + 1e-6 < radius {
            let from = reach.max(0.0) + pen.dim.gap.min((radius - reach.max(0.0)) * 0.5);
            items.push(pen.stroke(vec![
                geom::polar(v, from, ang),
                geom::polar(v, radius + pen.dim.overshoot, ang),
            ]));
        }
    }
    let k = if st.arrows_out { -1.0 } else { 1.0 };
    items.extend(pen.arrow(geom::polar(v, radius, start), geom::mul(tangent(start), -k)));
    items.extend(pen.arrow(geom::polar(v, radius, end), geom::mul(tangent(end), k)));
    items.push(pen.text(text, origin, tdir));
    Some((Drawn { items, text_box }, sweep, sides))
}

/// The sector between two lines meeting at `v`: the one fixed by `sides`
/// (which way along each line), else the one holding `t`; the rest of the
/// turn when `reflex`. Start angle and counter-clockwise sweep in the
/// sheet's own angle sense, and the sides it lies between.
pub fn angle_sector(
    v: P2,
    l1: [P2; 2],
    l2: [P2; 2],
    t: P2,
    reflex: bool,
    sides: Option<[bool; 2]>,
) -> Option<(f64, f64, [bool; 2])> {
    let dir = |l: [P2; 2]| {
        let a = geom::sub(l[0], v);
        let b = geom::sub(l[1], v);
        if geom::len(a) > geom::len(b) {
            geom::norm(a)
        } else {
            geom::norm(b)
        }
    };
    let (d1, d2) = (dir(l1), dir(l2));
    if geom::cross(d1, d2).abs() < PARALLEL_SIN {
        return None;
    }
    let ta = geom::sub(t, v);
    let at = ta[1].atan2(ta[0]);
    let pick = |f1: bool, f2: bool| {
        let a = if f1 { d1 } else { geom::mul(d1, -1.0) };
        let b = if f2 { d2 } else { geom::mul(d2, -1.0) };
        let (sa, sb) = (a[1].atan2(a[0]), b[1].atan2(b[0]));
        if geom::sweep(sa, sb) < std::f64::consts::PI {
            (sa, sb)
        } else {
            (sb, sa)
        }
    };
    let chosen = match sides {
        Some([f1, f2]) => Some(([f1, f2], pick(f1, f2))),
        None => [(true, true), (true, false), (false, true), (false, false)]
            .into_iter()
            .map(|(f1, f2)| ([f1, f2], pick(f1, f2)))
            .find(|(_, (s0, e0))| geom::angle_on_arc(at, *s0, *e0)),
    };
    let (sides, (s0, e0)) = chosen?;
    Some(if reflex {
        (e0, geom::sweep(e0, s0), sides)
    } else {
        (s0, geom::sweep(s0, e0), sides)
    })
}

/// Which way Automode Dimension measures two points, from where the text is:
/// pulled more than twice as far sideways as up or down, vertical; the other way
/// round, horizontal; otherwise aligned.
pub fn auto_measure(s1: P2, s2: P2, t: P2) -> crate::model::Measure {
    use crate::model::Measure;
    let d = geom::sub(s2, s1);
    if d[0].abs() < 1e-6 {
        return Measure::Vertical;
    }
    if d[1].abs() < 1e-6 {
        return Measure::Horizontal;
    }
    let m = geom::mid(s1, s2);
    let o = geom::sub(t, m);
    // Outside the points' box sideways means vertical, above or below
    // means horizontal.
    let b = Bounds::new(s1, s2);
    let sideways = (t[0] < b.min[0] || t[0] > b.max[0]) && t[1] >= b.min[1] && t[1] <= b.max[1];
    let over = (t[1] < b.min[1] || t[1] > b.max[1]) && t[0] >= b.min[0] && t[0] <= b.max[0];
    if sideways || o[0].abs() > 2.0 * o[1].abs() && !over {
        Measure::Vertical
    } else if over || o[1].abs() > 2.0 * o[0].abs() {
        Measure::Horizontal
    } else {
        Measure::Aligned
    }
}

/// A shoulder's length, mm (ISO 128-22's leaders end in a short horizontal
/// line at their text).
pub const SHOULDER: f64 = 3.0;

/// Where a leader meets a note's box (`edge`) at `corner`, and where it
/// bends: the given bend, or level with the corner a shoulder out.
pub fn leader_path(edge: &Bounds, corner: crate::model::Corner, bend: Option<P2>) -> (P2, P2) {
    use crate::model::Corner as C;
    let right = matches!(corner, C::TopRight | C::BottomRight);
    let bottom = matches!(corner, C::BottomLeft | C::BottomRight);
    let attach = [
        if right { edge.max[0] } else { edge.min[0] },
        if bottom { edge.max[1] } else { edge.min[1] },
    ];
    let bend = bend.unwrap_or([
        attach[0] + if right { SHOULDER } else { -SHOULDER },
        attach[1],
    ]);
    (attach, bend)
}

/// A leader: from the box's corner along its shoulder to the bend, then to
/// the tip, with an arrow onto model geometry or a dot in space.
pub fn leader(pen: &Pen, attach: P2, bend: P2, tip: P2, arrow: bool) -> Vec<Item> {
    let mut items = vec![pen.stroke(vec![attach, bend, tip])];
    if arrow {
        let from = if geom::dist(bend, tip) > 1e-9 {
            bend
        } else {
            attach
        };
        items.extend(pen.arrow(tip, geom::sub(tip, from)));
    } else {
        items.push(pen.dot(tip));
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Measure;
    use crate::standard::Standard;
    use crate::style::Styles;

    fn pen() -> Pen {
        let s = Styles::for_standard(Standard::Iso);
        let dim = s.default_dim();
        Pen {
            line: s.line(&dim.line),
            dim,
            ink_line: Ink::Annotation,
            ink_text: Ink::AnnotationText,
            owner: Owner::None,
            dash: None,
        }
    }

    #[test]
    fn a_horizontal_dimension_sits_where_its_text_is() {
        let d = linear(
            &pen(),
            [0.0, 0.0],
            [50.0, 10.0],
            [1.0, 0.0],
            [25.0, -20.0],
            "50",
            false,
            TextAlign::Parallel,
            TextPlace::Offset,
        );
        // two extension lines, the dimension line, two arrows, the text
        assert_eq!(d.items.len(), 6);
        let Item::Stroke(line) = &d.items[2] else {
            panic!()
        };
        assert!((line.points[0][1] + 20.0).abs() < 1e-9);
        assert!((line.points[0][0]).abs() < 1e-9 && (line.points[1][0] - 50.0).abs() < 1e-9);
        // ISO text sits above the line
        assert!(d.text_box.center()[1] < -21.0);
        assert!((d.text_box.center()[0] - 25.0).abs() < 0.5);
    }

    #[test]
    fn inline_text_breaks_the_line_and_perpendicular_text_turns() {
        let at = |align, place| {
            linear(
                &pen(),
                [0.0, 0.0],
                [50.0, 0.0],
                [1.0, 0.0],
                [25.0, -20.0],
                "50.00 mm",
                false,
                align,
                place,
            )
        };
        let strokes = |d: &Drawn| {
            d.items
                .iter()
                .filter(|i| matches!(i, Item::Stroke(s) if (s.points[0][1] + 20.0).abs() < 1e-9))
                .count()
        };
        // inline: on the line (centred on its capitals), which is broken
        // round it
        let on_line = |d: &Drawn| d.text_box.min[1] < -20.0 && d.text_box.max[1] > -20.0;
        let d = at(TextAlign::Parallel, TextPlace::Inline);
        assert!(on_line(&d));
        assert_eq!(strokes(&d), 2);
        let wide = d.text_box.size();
        assert!(wide[0] > wide[1]);
        // perpendicular: the text turned across the line
        let d = at(TextAlign::Perpendicular, TextPlace::Inline);
        let tall = d.text_box.size();
        assert!(tall[1] > tall[0]);
        assert!(on_line(&d));
        // offset: above the line, clear of it by the gap, the line whole
        let d = at(TextAlign::Perpendicular, TextPlace::Offset);
        assert!(d.text_box.max[1] < -20.0);
        assert_eq!(strokes(&d), 1);
    }

    #[test]
    fn short_dimensions_put_arrows_outside() {
        let d = linear(
            &pen(),
            [0.0, 0.0],
            [3.0, 0.0],
            [1.0, 0.0],
            [1.5, -10.0],
            "3",
            false,
            TextAlign::Parallel,
            TextPlace::Offset,
        );
        let Item::Stroke(line) = &d.items[2] else {
            panic!()
        };
        assert!(line.points[0][0] < -5.0 && line.points[1][0] > 8.0);
    }

    #[test]
    fn text_never_reads_upside_down() {
        assert_eq!(upright([-1.0, 0.0]), [1.0, 0.0]);
        assert_eq!(upright([0.0, 1.0]), [0.0, -1.0]);
        assert_eq!(upright([0.0, -1.0]), [0.0, -1.0]);
    }

    fn angle(reflex: bool, sides: Option<[bool; 2]>) -> AngleStyle {
        AngleStyle {
            reflex,
            sides,
            align: TextAlign::Horizontal,
            arrows_out: false,
        }
    }

    #[test]
    fn the_cursor_picks_the_angle_sector_until_it_is_placed() {
        let l1 = [[0.0, 0.0], [10.0, 0.0]];
        let l2 = [[0.0, 0.0], [10.0, 10.0]];
        let (_, sweep, sides) =
            angular(&pen(), l1, l2, [8.0, 3.0], "45°", angle(false, None)).unwrap();
        assert!((sweep.to_degrees() - 45.0).abs() < 1e-6);
        let (_, sup, _) = angular(&pen(), l1, l2, [-3.0, 8.0], "135°", angle(false, None)).unwrap();
        assert!((sup.to_degrees() - 135.0).abs() < 1e-6);
        let (_, rx, _) = angular(&pen(), l1, l2, [8.0, 3.0], "315°", angle(true, None)).unwrap();
        assert!((rx.to_degrees() - 315.0).abs() < 1e-6);
        // placed: the text can go anywhere and the angle stays 45°
        let (_, fixed, _) = angular(
            &pen(),
            l1,
            l2,
            [-3.0, 8.0],
            "45°",
            angle(false, Some(sides)),
        )
        .unwrap();
        assert!((fixed.to_degrees() - 45.0).abs() < 1e-6);
        // parallel, and nearly (a quarter of a degree)
        assert!(
            angular(
                &pen(),
                l1,
                [[0.0, 5.0], [10.0, 5.0]],
                [1.0, 1.0],
                "",
                angle(false, None)
            )
            .is_none()
        );
        let tilt = 0.25f64.to_radians();
        let near = [[0.0, 5.0], [10.0 * tilt.cos(), 5.0 + 10.0 * tilt.sin()]];
        assert!(angular(&pen(), l1, near, [1.0, 1.0], "", angle(false, None)).is_none());
    }

    #[test]
    fn the_angle_arc_breaks_round_its_text_and_reaches_text_outside() {
        let l1 = [[0.0, 0.0], [30.0, 0.0]];
        let l2 = [[0.0, 0.0], [30.0, 30.0]];
        // the text on the arc: the arc is in two pieces
        let t = geom::polar([0.0, 0.0], 20.0, 22.5f64.to_radians());
        let (d, _, _) = angular(&pen(), l1, l2, t, "45°", angle(false, None)).unwrap();
        let arcs = d
            .items
            .iter()
            .filter(|i| matches!(i, Item::Stroke(s) if s.points.len() >= 3))
            .count();
        assert_eq!(arcs, 2);
        assert!(!d.items.iter().any(|i| match i {
            Item::Stroke(s) => s.points.iter().any(|p| d.text_box.contains(*p)),
            _ => false,
        }));
        // placed, then its text dragged past the second line: the arc
        // carries on round to it
        let out = geom::polar([0.0, 0.0], 20.0, 70f64.to_radians());
        let (d, sweep, _) =
            angular(&pen(), l1, l2, out, "45°", angle(false, Some([true, true]))).unwrap();
        assert!((sweep.to_degrees() - 45.0).abs() < 1e-6);
        let reach = d
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Stroke(s) if s.points.len() >= 3 => s.points.last().copied(),
                _ => None,
            })
            .map(|p| p[1].atan2(p[0]).to_degrees())
            .fold(f64::MIN, f64::max);
        assert!(
            reach > 50.0,
            "the arc runs past the line to the text: {reach}"
        );
    }

    #[test]
    fn a_leader_bends_into_a_shoulder_at_the_box_corner() {
        use crate::model::Corner;
        let b = Bounds::new([10.0, 10.0], [30.0, 16.0]);
        let (attach, bend) = leader_path(&b, Corner::BottomLeft, None);
        assert_eq!(attach, [10.0, 16.0]);
        assert_eq!(bend, [10.0 - SHOULDER, 16.0], "level, a shoulder out");
        let (attach, bend) = leader_path(&b, Corner::TopRight, Some([40.0, 5.0]));
        assert_eq!((attach, bend), ([30.0, 10.0], [40.0, 5.0]));
        let items = leader(&pen(), attach, bend, [50.0, 0.0], true);
        let Item::Stroke(s) = &items[0] else { panic!() };
        assert_eq!(s.points, vec![attach, bend, [50.0, 0.0]]);
    }

    #[test]
    fn smart_dimension_follows_the_cursor() {
        let (a, b) = ([0.0, 0.0], [40.0, 30.0]);
        assert_eq!(auto_measure(a, b, [20.0, -20.0]), Measure::Horizontal);
        assert_eq!(auto_measure(a, b, [60.0, 15.0]), Measure::Vertical);
        assert_eq!(auto_measure(a, b, [10.0, 25.0]), Measure::Aligned);
        assert_eq!(auto_measure(a, [0.0, 30.0], [5.0, 5.0]), Measure::Vertical);
    }

    #[test]
    fn diameters_outside_have_a_shoulder() {
        let st = RadialStyle {
            diameter: true,
            align: TextAlign::Horizontal,
            ..Default::default()
        };
        let d = radial(&pen(), [0.0, 0.0], 10.0, [20.0, -10.0], "Ø20", st);
        let Item::Stroke(s) = &d.items[0] else {
            panic!()
        };
        assert_eq!(s.points.len(), 3);
        assert!(d.text_box.min[0] > 20.0);
    }

    #[test]
    fn a_radius_inside_breaks_round_its_text_and_stays_on_its_arc() {
        let st = RadialStyle {
            align: TextAlign::Horizontal,
            ..Default::default()
        };
        let d = radial(&pen(), [0.0, 0.0], 20.0, [10.0, 0.0], "R20", st);
        let pieces = d
            .items
            .iter()
            .filter(|i| matches!(i, Item::Stroke(_)))
            .count();
        assert_eq!(pieces, 2, "the line is broken round the text");
        // an arc over the top only (sheet y down: angles -150° to -30°),
        // the text below the centre: the arrow goes to the arc, not into
        // empty space below
        let span = Some(((-150f64).to_radians(), 120f64.to_radians()));
        let st = RadialStyle { span, ..st };
        let d = radial(&pen(), [0.0, 0.0], 20.0, [0.0, 30.0], "R20", st);
        let tips: Vec<P2> = d
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Fill(f) => f.rings[0].first().copied(),
                _ => None,
            })
            .collect();
        assert!(tips.iter().all(|p| p[1] < 0.0), "{tips:?}");
    }

    #[test]
    fn short_extension_lines_keep_a_smaller_gap() {
        // the dimension line 1 mm off the points: the gap (0.625 here)
        // would leave nothing, so it shrinks to half
        let d = linear(
            &pen(),
            [0.0, 0.0],
            [10.0, 0.0],
            [1.0, 0.0],
            [5.0, -1.0],
            "10",
            false,
            TextAlign::Parallel,
            TextPlace::Offset,
        );
        let ext = d
            .items
            .iter()
            .filter(
                |i| matches!(i, Item::Stroke(s) if (s.points[0][0] - s.points[1][0]).abs() < 1e-9),
            )
            .count();
        assert_eq!(ext, 2);
    }
}
