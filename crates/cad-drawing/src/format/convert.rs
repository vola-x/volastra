//! A sheet template's sheet content made format marks:
//! its title block is drawn with the sheet's sketch (lines, rectangles,
//! relations, Automode Dimension) and its fixed words are notes; what a
//! drawing draws for the sheet has them as lines and text
//! ([`crate::template::flatten`]).

use super::def::{Align, HAlign, MarkKind, VAlign, Weight};
use crate::geom::{self, P2};
use crate::model::{AnnId, AnnKind, Drawing, NoteAlign};
use crate::style::role;
use cad_protocol::sketch::Geometry;

/// How finely a curve with no mark of its own (an ellipse, a spline) is
/// laid down as a polyline, mm.
const TOL: f64 = 0.02;

/// A sheet sketch's curve (sheet millimetres, y up) as a format mark
/// (sheet millimetres, y down); none for a point.
pub fn mark_from_curve(g: &Geometry) -> Option<MarkKind> {
    let p = |q: P2| [q[0], -q[1]];
    Some(match g {
        Geometry::Point { .. } => return None,
        Geometry::Line { start, end } => MarkKind::Line {
            from: p(*start),
            to: p(*end),
            weight: Weight::Thin,
        },
        Geometry::Circle { center, radius } => MarkKind::Circle {
            centre: p(*center),
            radius: *radius,
            weight: Weight::Thin,
            filled: false,
        },
        // counter-clockwise in the sketch's y-up frame is counter-clockwise
        // as seen, as a mark's angles are
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => {
            let sweep = geom::sweep(*start_angle, *end_angle);
            MarkKind::Arc {
                centre: p(*center),
                radius: *radius,
                start: start_angle.to_degrees(),
                sweep: sweep.to_degrees(),
                weight: Weight::Thin,
            }
        }
        other => {
            let c = crate::sketches::curve(other)?;
            let pts: Vec<P2> = geom::flatten(&c, TOL).into_iter().map(p).collect();
            let closed = pts.len() > 2 && geom::dist(pts[0], pts[pts.len() - 1]) < 1e-9;
            let mut points = pts;
            if closed {
                points.pop();
            }
            MarkKind::Polyline {
                points,
                closed,
                weight: Weight::Thin,
                filled: false,
            }
        }
    })
}

impl Drawing {
    /// A note on a sheet as format text: its words, where its box's
    /// top-left corner is, at the height it is drawn. None for what is not
    /// a note on a sheet, or one with a leader to the model.
    /// A sheet note with no leader as format marks: its text, in the note's
    /// alignment and its style's case, and the box round it where the note
    /// has a border. A centred or right-aligned note keeps its centre or
    /// right edge where the note had it, so a value longer than the
    /// template's stays centred in its cell.
    pub fn note_as_format_text(&self, a: AnnId) -> Vec<MarkKind> {
        let Some(ann) = self.annotation(a) else {
            return Vec::new();
        };
        if !matches!(ann.placement, crate::model::Placement::Sheet(_)) || !ann.anchors().is_empty()
        {
            return Vec::new();
        }
        let AnnKind::Note(n) = &ann.kind else {
            return Vec::new();
        };
        let fs = self.styles.font(n.style.as_deref().unwrap_or(role::TEXT));
        let height = n.height.unwrap_or(fs.height);
        let text = match fs.case {
            crate::style::TextCase::Upper => upper_outside_variables(&n.text),
            crate::style::TextCase::AsTyped => n.text.clone(),
        };
        let f = crate::text::font();
        let size = f.size_for_cap_height(height);
        // as the note is laid out: lines in the widest one's width
        let widest = text
            .split('\n')
            .map(|l| f.width(l, size))
            .fold(0.0, f64::max);
        let (h, x) = match n.align {
            NoteAlign::Left => (HAlign::Left, n.at[0]),
            NoteAlign::Center => (HAlign::Centre, n.at[0] + widest / 2.0),
            NoteAlign::Right => (HAlign::Right, n.at[0] + widest),
        };
        let mut out = vec![MarkKind::Text {
            at: [x, n.at[1]],
            text: text.clone(),
            height,
            align: Align { h, v: VAlign::Top },
            angle: 0.0,
        }];
        if n.border {
            let lines = text.split('\n').count().max(1) as f64;
            let tall = height + (lines - 1.0) * height * 1.6 + f.descent(size);
            let pad = 1.2;
            out.push(MarkKind::Rect {
                min: [n.at[0] - pad, n.at[1] - pad],
                max: [n.at[0] + widest.max(10.0) + pad, n.at[1] + tall + pad],
                weight: Weight::Thin,
                filled: false,
            });
        }
        out
    }
}

/// Upper case but `{{variables}}`, whose names are as typed.
fn upper_outside_variables(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("{{") {
        out.push_str(&rest[..i].to_uppercase());
        match rest[i..].find("}}") {
            Some(j) => {
                out.push_str(&rest[i..i + j + 2]);
                rest = &rest[i + j + 2..];
            }
            None => {
                out.push_str(&rest[i..]);
                rest = "";
            }
        }
    }
    out.push_str(&rest.to_uppercase());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_come_over_y_flipped_and_angles_as_seen() {
        let l = mark_from_curve(&Geometry::Line {
            start: [10.0, -20.0],
            end: [30.0, -20.0],
        })
        .unwrap();
        assert_eq!(l.points(), vec![[10.0, 20.0], [30.0, 20.0]]);
        // a quarter arc from 0° to 90° in the sketch (counter-clockwise, y
        // up) is the same quarter as seen on the sheet
        let MarkKind::Arc { start, sweep, .. } = mark_from_curve(&Geometry::Arc {
            center: [0.0, 0.0],
            radius: 5.0,
            start_angle: 0.0,
            end_angle: std::f64::consts::FRAC_PI_2,
        })
        .unwrap() else {
            panic!()
        };
        assert!((start - 0.0).abs() < 1e-9 && (sweep - 90.0).abs() < 1e-9);
        assert!(mark_from_curve(&Geometry::Point { at: [1.0, 1.0] }).is_none());
        let e = mark_from_curve(&Geometry::Ellipse {
            center: [50.0, -50.0],
            major_radius: 10.0,
            minor_radius: 5.0,
            angle: 0.0,
        })
        .unwrap();
        assert!(
            matches!(e, MarkKind::Polyline { closed: true, .. }),
            "{e:?}"
        );
    }

    #[test]
    fn a_note_keeps_its_alignment_case_and_border() {
        use crate::model::{Annotation, Note, NoteAlign, Placement};
        use crate::standard::{Orientation, Paper, Standard};
        let mut d = Drawing::new("T", "k", Standard::Iso);
        let s = d.add_sheet(Paper::A3, Orientation::Landscape, None);
        let id = d.new_ann_id();
        d.annotations.push(Annotation {
            id,
            placement: Placement::Sheet(s),
            kind: AnnKind::Note(Note {
                at: [100.0, 50.0],
                text: "made by {{company}}".into(),
                leaders: Vec::new(),
                border: true,
                style: None,
                align: NoteAlign::Center,
                height: Some(3.5),
                corner: None,
                hide_leaders: false,
            }),
            line: None,
            name: None,
            hidden: false,
            locked: false,
        });
        let marks = d.note_as_format_text(id);
        assert_eq!(marks.len(), 2, "its text and its box");
        let MarkKind::Text { at, align, .. } = &marks[0] else {
            panic!("{marks:?}")
        };
        assert_eq!(align.h, HAlign::Centre);
        assert!(at[0] > 100.0, "its centre, not its left: {at:?}");
        let MarkKind::Rect { min, .. } = &marks[1] else {
            panic!("{marks:?}")
        };
        assert!(min[0] < 100.0 && min[1] < 50.0);
        assert_eq!(
            upper_outside_variables("made by {{company}}"),
            "MADE BY {{company}}"
        );
    }
}
