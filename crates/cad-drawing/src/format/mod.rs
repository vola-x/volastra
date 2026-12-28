//! Sheet looks: the border, zones, title block, projection symbol, logo
//! and fixed text a sheet draws,
//! as a definition. Sheet templates ([`crate::template`]) hold them: a
//! template's sheet has one of its own, and what a drawing draws for a
//! sheet is its template's sheet made one definition.
//!
//! - [`def`]: a definition, fitting any paper (a border by margins, zones
//!   along it, blocks of marks held to its corners).
//! - [`builtin`]: the app's ISO and ANSI, as definitions.
//! - [`resolve`]: a definition laid on one sheet, for the layout to draw
//!   and the editor to pick in.
//! - [`edit`]: what a template's editing does to a definition.
//! - [`file`]: template files (`.vola-template`), read and written.
//! - [`convert`]: a template sheet's sketch curves and notes made marks.
//!
//! A format declares fields (name, label, default); a field is a sheet
//! variable every text on the sheet can use, and fields that are really
//! model properties default to `{{name}}` of that property, so most fill
//! themselves. The sheet stores only its field values.

pub mod builtin;
pub mod convert;
pub mod def;
pub mod edit;
pub mod file;
pub mod resolve;

#[cfg(test)]
mod legacy;

pub use builtin::{
    BUILTIN, build, builtin, builtin_following, default_for, field_names, general_tolerance,
    is_builtin, title,
};
pub use def::{
    Align, Anchor, Block, Border, FieldDef, FormatDef, Frame, HAlign, Margins, Mark, MarkId,
    MarkKind, VAlign, Weight, ZoneStart, Zones,
};
pub use resolve::{BlockXform, Field, Format, Part, Piece, PlacedBlock, Run, Shape, text_runs};

use crate::geom::{Bounds, P2};
use crate::standard::Projection;

/// A drawing's edits to a linked format's field, from before a drawing
/// kept copies of the formats it changes (Edit Sheet Format's Label,
/// Default and Height). Still read, and folded into the
/// drawing's own copy the first time the format is changed now
/// ([`crate::model::Drawing::edit_format`]).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FieldOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    /// Value capital height, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
}

impl Format {
    /// The format with a drawing's edits to its fields.
    pub fn with(
        mut self,
        edits: Option<&std::collections::BTreeMap<String, FieldOverride>>,
    ) -> Format {
        let Some(edits) = edits else { return self };
        for f in &mut self.fields {
            if let Some(o) = edits.get(&f.name) {
                if let Some(l) = &o.label {
                    f.label = l.clone();
                }
                if let Some(d) = &o.default {
                    f.default = d.clone();
                }
                if let Some(h) = o.height {
                    f.height = h;
                }
            }
        }
        self
    }
}

impl FormatDef {
    /// Folds a drawing's older field edits into the definition.
    pub fn apply_field_edits(&mut self, edits: &std::collections::BTreeMap<String, FieldOverride>) {
        for (name, o) in edits {
            if let Some(f) = self.field_mut(name) {
                if let Some(l) = &o.label {
                    f.label = l.clone();
                }
                if let Some(d) = &o.default {
                    f.default = d.clone();
                }
                if let Some(h) = o.height {
                    f.height = h;
                }
            }
        }
    }
}

/// The projection symbol's lines in a box: a truncated cone seen from the
/// side and from its end (ISO 128-30 / ASME Y14.3). Third angle puts the
/// end view on the left, first angle on the right.
pub fn symbol_lines(cell: Bounds, projection: Projection) -> (Vec<[P2; 2]>, Vec<(P2, f64)>) {
    let c = cell.center();
    let h = cell.size()[1] * 0.55;
    let (r_big, r_small) = (h / 2.0, h / 4.0);
    let gap = h * 0.35;
    let cone_w = h * 0.9;
    let total = 2.0 * r_big + gap + cone_w;
    let left = c[0] - total / 2.0;
    let (circle_x, cone_x) = match projection {
        Projection::Third => (left + r_big, left + 2.0 * r_big + gap),
        Projection::First => (left + cone_w + gap + r_big, left),
    };
    // The cone: its small end faces the end view in third angle.
    let (xa, xb) = (cone_x, cone_x + cone_w);
    let small_left = matches!(projection, Projection::Third);
    let (ra, rb) = if small_left {
        (r_small, r_big)
    } else {
        (r_big, r_small)
    };
    let lines = vec![
        [[xa, c[1] - ra], [xb, c[1] - rb]],
        [[xa, c[1] + ra], [xb, c[1] + rb]],
        [[xa, c[1] - ra], [xa, c[1] + ra]],
        [[xb, c[1] - rb], [xb, c[1] + rb]],
    ];
    let circles = vec![([circle_x, c[1]], r_big), ([circle_x, c[1]], r_small)];
    (lines, circles)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::standard::{Orientation, Paper};

    fn strokes(f: &Format, weight: Weight) -> Vec<Vec<P2>> {
        let mut out: Vec<Vec<P2>> = f
            .pieces
            .iter()
            .filter_map(|p| match &p.shape {
                Shape::Stroke {
                    points, weight: w, ..
                } if *w == weight => Some(points.clone()),
                _ => None,
            })
            .collect();
        sort_rounded(&mut out);
        out
    }

    /// Sorted by coordinates to a micrometre, so float noise between two
    /// ways of working a point out cannot reorder them.
    fn sort_rounded(v: &mut [Vec<P2>]) {
        let key = |l: &Vec<P2>| -> Vec<i64> {
            l.iter()
                .flat_map(|p| [(p[0] * 1e3).round() as i64, (p[1] * 1e3).round() as i64])
                .collect()
        };
        v.sort_by_key(key);
    }

    fn texts(f: &Format) -> Vec<(String, P2)> {
        let mut out: Vec<(String, P2)> = f
            .pieces
            .iter()
            .filter_map(|p| match &p.shape {
                Shape::Text { text, at, .. } => Some((text.clone(), *at)),
                _ => None,
            })
            .collect();
        out.sort_by(|a, b| a.partial_cmp(b).unwrap());
        out
    }

    fn close(a: &[Vec<P2>], b: &[Vec<P2>]) -> bool {
        a.len() == b.len()
            && a.iter().zip(b).all(|(x, y)| {
                x.len() == y.len()
                    && x.iter()
                        .zip(y)
                        .all(|(p, q)| crate::geom::dist(*p, *q) < 1e-9)
            })
    }

    /// The definitions draw what the code drew before them, on every
    /// paper either way up and on narrow custom paper: the same border,
    /// ticks, cell lines, zone labels, fields (in the same order, so a
    /// field's index on a sheet is the same) and symbol.
    #[test]
    fn the_built_ins_draw_as_they_did_on_every_paper() {
        let mut sizes: Vec<P2> = Vec::new();
        for p in Paper::ALL {
            let [w, h] = p.landscape();
            sizes.push([w, h]);
            sizes.push([h, w]);
        }
        sizes.extend([[150.0, 120.0], [120.0, 300.0], [2000.0, 400.0]]);
        for id in ["iso", "ansi"] {
            for size in &sizes {
                for proj in [Projection::First, Projection::Third] {
                    let old = legacy::build(id, *size, proj).unwrap();
                    let new = build(id, *size, proj).unwrap();
                    let what = format!("{id} {size:?}");
                    assert_eq!(new.border, old.border, "{what}");
                    assert!(new.framed);
                    // the border is one closed thick stroke, the title
                    // block's outline the other thick ones
                    let b = old.border;
                    let mut thick_old: Vec<Vec<P2>> =
                        old.thick.iter().map(|l| l.to_vec()).collect();
                    thick_old.push(vec![
                        b.min,
                        [b.max[0], b.min[1]],
                        b.max,
                        [b.min[0], b.max[1]],
                        b.min,
                    ]);
                    sort_rounded(&mut thick_old);
                    assert!(close(&strokes(&new, Weight::Thick), &thick_old), "{what}");
                    let mut thin_old: Vec<Vec<P2>> = old.lines.iter().map(|l| l.to_vec()).collect();
                    sort_rounded(&mut thin_old);
                    assert!(close(&strokes(&new, Weight::Thin), &thin_old), "{what}");
                    assert!(old.labels.iter().all(|l| l.height == 2.5));
                    let mut labels_old: Vec<(String, P2)> =
                        old.labels.iter().map(|l| (l.text.clone(), l.at)).collect();
                    labels_old.sort_by(|a, b| a.partial_cmp(b).unwrap());
                    let labels_new = texts(&new);
                    assert_eq!(labels_new.len(), labels_old.len(), "{what}");
                    for (a, b) in labels_new.iter().zip(&labels_old) {
                        assert_eq!(a.0, b.0, "{what}");
                        assert!(crate::geom::dist(a.1, b.1) < 1e-9, "{what}");
                    }
                    assert_eq!(new.fields.len(), old.fields.len(), "{what}");
                    for (a, b) in new.fields.iter().zip(&old.fields) {
                        assert_eq!(
                            (&a.name, &a.label, &a.default),
                            (&b.name, &b.label, &b.default)
                        );
                        assert!(crate::geom::dist(a.cell.min, b.cell.min) < 1e-9, "{what}");
                        assert!(crate::geom::dist(a.cell.max, b.cell.max) < 1e-9, "{what}");
                        assert_eq!(a.height, b.height);
                    }
                    let (sn, pn) = new.symbol.unwrap();
                    let (so, po) = old.symbol.unwrap();
                    assert_eq!(pn, po);
                    assert!(crate::geom::dist(sn.min, so.min) < 1e-9, "{what}");
                    assert!(crate::geom::dist(sn.max, so.max) < 1e-9, "{what}");
                    let (tn, to) = (new.title_block, old.title_block);
                    assert!(
                        crate::geom::dist(tn.min, to.min) < 1e-9,
                        "{what} {tn:?} {to:?}"
                    );
                    assert!(crate::geom::dist(tn.max, to.max) < 1e-9, "{what}");
                }
            }
        }
    }

    #[test]
    fn iso_a3_has_a_filing_margin_and_a_title_block() {
        let f = build("iso", [420.0, 297.0], Projection::First).unwrap();
        assert_eq!(f.border.min, [20.0, 10.0]);
        assert_eq!(f.border.max, [410.0, 287.0]);
        assert!((f.title_block.size()[0] - 180.0).abs() < 1e-9);
        assert_eq!(f.fields.len(), field_names("iso").len());
        assert!(f.symbol.is_some());
        let names: Vec<&str> = f.fields.iter().map(|x| x.name.as_str()).collect();
        assert!(names.contains(&"part_number") && names.contains(&"scale"));
        // fields sit inside the title block
        for x in &f.fields {
            assert!(f.title_block.inflate(1e-6).contains(x.cell.min));
            assert!(f.title_block.inflate(1e-6).contains(x.cell.max));
        }
        // zones: 8 across, 6 down on A3
        let labels = texts(&f);
        assert!(labels.iter().any(|l| l.0 == "8"));
        assert!(labels.iter().any(|l| l.0 == "F"));
        assert!(build("nope", [1.0, 1.0], Projection::First).is_none());
        // views go above the title block, inside the border
        let room = f.room();
        assert_eq!(room.min, f.border.min);
        assert!((room.max[1] - f.title_block.min[1]).abs() < 1e-9);
        assert_eq!(room.max[0], f.border.max[0]);
    }

    #[test]
    fn each_standard_states_its_own_general_tolerance() {
        let tolerance = |id| {
            build(id, [420.0, 297.0], Projection::First)
                .unwrap()
                .fields
                .into_iter()
                .find(|f| f.name == "tolerance")
                .unwrap()
                .default
        };
        assert_eq!(tolerance("iso"), "ISO 2768-m");
        assert!(!tolerance("ansi").contains("ISO"), "{}", tolerance("ansi"));
    }

    #[test]
    fn small_paper_narrows_the_title_block() {
        let f = build("iso", [210.0, 297.0], Projection::First).unwrap();
        assert!(f.title_block.size()[0] <= 180.0);
        assert!(f.title_block.min[0] >= f.border.min[0] - 1e-9);
        // narrower still: squeezed across, never past the border
        let f = build("iso", [150.0, 120.0], Projection::First).unwrap();
        assert!((f.title_block.size()[0] - f.border.size()[0]).abs() < 1e-9);
        let b = &f.blocks[0];
        assert!(b.xform.kx < 1.0);
        assert!((b.xform.to_block(b.xform.to_sheet([-30.0, -4.0]))[0] + 30.0).abs() < 1e-9);
    }

    #[test]
    fn a_block_keeps_to_its_corner_on_any_paper() {
        let mut def = FormatDef::blank("Mine");
        let id = def.next();
        let m = def.next();
        def.blocks.push(Block {
            id,
            name: "Stamp".into(),
            frame: Frame::Paper,
            anchor: Anchor::BottomLeft,
            offset: [0.0, 0.0],
            keep_clear: false,
            fit_width: false,
            loose: false,
            marks: vec![Mark {
                id: m,
                kind: MarkKind::Text {
                    at: [5.0, -3.0],
                    text: "DO NOT SCALE".into(),
                    height: 2.5,
                    align: Align::default(),
                    angle: 0.0,
                },
            }],
        });
        for p in [Paper::A4, Paper::A0, Paper::Letter] {
            for o in [Orientation::Landscape, Orientation::Portrait] {
                let [w, h] = p.landscape();
                let size = match o {
                    Orientation::Landscape => [w.max(h), w.min(h)],
                    Orientation::Portrait => [w.min(h), w.max(h)],
                };
                let f = def.resolve("mine", size, Projection::First);
                let at = f
                    .pieces
                    .iter()
                    .find_map(|x| match &x.shape {
                        Shape::Text { at, .. } => Some(*at),
                        _ => None,
                    })
                    .unwrap();
                assert_eq!(at, [5.0, size[1] - 3.0], "{p:?} {o:?}");
                assert_eq!(f.part_at(at, 0.5), Some(Part::Mark(m)));
            }
        }
        // nothing keeps views away: the room is the border's
        let f = def.resolve("mine", [420.0, 297.0], Projection::First);
        assert_eq!(f.room(), f.border);
        assert_eq!(f.title_block.size(), [0.0, 0.0]);
    }

    #[test]
    fn asme_zones_count_from_the_bottom_right() {
        let mut def = builtin("ansi").unwrap();
        def.zones.as_mut().unwrap().start = ZoneStart::BottomRight;
        let f = def.resolve("ansi", [431.8, 279.4], Projection::Third);
        // the top-left zone is the highest number and the last letter
        let tl = [f.border.min[0] + 1.0, f.border.min[1] + 1.0];
        let br = [f.border.max[0] - 1.0, f.border.max[1] - 1.0];
        assert_eq!(f.zone_at(&def, br).as_deref(), Some("A1"));
        let z = f.zone_at(&def, tl).unwrap();
        assert!(z.ends_with('8') && z.starts_with('E'), "{z}");
        let iso = builtin("iso").unwrap();
        let fi = iso.resolve("iso", [420.0, 297.0], Projection::First);
        assert_eq!(
            fi.zone_at(&iso, [fi.border.min[0] + 1.0, fi.border.min[1] + 1.0])
                .as_deref(),
            Some("A1")
        );
        assert_eq!(fi.zone_at(&iso, [5.0, 5.0]), None);
    }

    #[test]
    fn centring_marks_run_from_the_edge_into_the_border() {
        let mut def = builtin("iso").unwrap();
        def.border.as_mut().unwrap().centring_marks = true;
        let f = def.resolve("iso", [420.0, 297.0], Projection::First);
        let marks: Vec<&Piece> = f.pieces.iter().filter(|p| p.part == Part::Border).collect();
        assert_eq!(marks.len(), 5);
        let Shape::Stroke { points, .. } = &marks[1].shape else {
            panic!()
        };
        assert_eq!(points[0], [215.0, 0.0]);
        assert_eq!(points[1], [215.0, 15.0]);
    }

    #[test]
    fn text_sits_on_its_point_as_aligned() {
        let at = [100.0, 50.0];
        let left = text_runs("AB", at, 3.5, Align::default(), 0.0);
        assert_eq!(left[0].origin, at);
        let right = text_runs(
            "AB",
            at,
            3.5,
            Align {
                h: HAlign::Right,
                v: VAlign::Baseline,
            },
            0.0,
        );
        let w = crate::text::font().width("AB", right[0].size);
        assert!((right[0].origin[0] - (at[0] - w)).abs() < 1e-9);
        // two lines from the top: the first's caps start at the point, the
        // second a pitch below
        let two = text_runs(
            "A\nB",
            at,
            2.5,
            Align {
                h: HAlign::Left,
                v: VAlign::Top,
            },
            0.0,
        );
        let cap = crate::text::font().cap_height(two[0].size);
        assert!((two[0].origin[1] - (at[1] + cap)).abs() < 1e-9);
        assert!((two[1].origin[1] - two[0].origin[1] - 4.0).abs() < 1e-9);
        // turned a quarter, it reads upwards
        let up = text_runs("A", at, 2.5, Align::default(), 90.0);
        assert!(up[0].dir[0].abs() < 1e-12 && (up[0].dir[1] + 1.0).abs() < 1e-12);
    }

    #[test]
    fn a_picture_keeps_its_proportions_in_its_box() {
        let b = resolve::fit_aspect(Bounds::new([0.0, 0.0], [40.0, 10.0]), 2.0);
        assert_eq!(b, Bounds::new([10.0, 0.0], [30.0, 10.0]));
        let b = resolve::fit_aspect(Bounds::new([0.0, 0.0], [10.0, 40.0]), 2.0);
        assert_eq!(b, Bounds::new([0.0, 17.5], [10.0, 22.5]));
    }

    #[test]
    fn picking_prefers_a_line_then_text_then_a_cell() {
        let f = build("iso", [420.0, 297.0], Projection::First).unwrap();
        let title = &f.fields[0];
        // inside the cell, away from its lines: the field
        let inside = [title.cell.min[0] + 30.0, title.cell.center()[1]];
        assert_eq!(f.part_at(inside, 0.5), Some(Part::Mark(title.mark)));
        // on the line between TITLE and PART NO.: that line
        let on = [title.cell.max[0], title.cell.center()[1]];
        match f.part_at(on, 0.5) {
            Some(Part::Mark(m)) => assert_ne!(m, title.mark),
            other => panic!("{other:?}"),
        }
        // on the border, away from the title block: the border
        assert_eq!(f.part_at([100.0, 10.0], 0.5), Some(Part::Border));
        // a zone label
        assert_eq!(
            f.part_at([f.border.min[0] - 5.0, 33.0], 1.0),
            Some(Part::Zones)
        );
        // a box round the title block takes all of its marks
        let all = f.parts_in(&f.title_block.inflate(1.0), false);
        let marks = builtin("iso").unwrap().blocks[0].marks.len();
        assert_eq!(marks, 27);
        assert_eq!(all.len(), marks, "{all:?}");
        // crossing its top edge takes only what touches it
        let strip = Bounds::new(
            [f.title_block.min[0] - 1.0, f.title_block.min[1] - 1.0],
            [f.title_block.max[0] + 1.0, f.title_block.min[1] + 0.5],
        );
        let crossed = f.parts_in(&strip, true);
        assert!(
            crossed.len() > 1 && crossed.len() < all.len(),
            "{crossed:?}"
        );
        // wholly inside it: the block's top line alone
        let inside = f.parts_in(&strip, false);
        assert_eq!(inside.len(), 1, "{inside:?}");
        assert!(crossed.contains(&inside[0]));
        let snaps = f.snap_points();
        assert!(
            snaps
                .iter()
                .any(|p| crate::geom::dist(*p, f.title_block.min) < 1e-9)
        );
        assert!(
            snaps
                .iter()
                .any(|p| crate::geom::dist(*p, f.border.center()) < 1e-9)
        );
    }
}

/// A user's format through the whole path: copied into a drawing, laid
/// out with the sheet's values, and written to every export.
#[cfg(test)]
mod laid_out {
    use super::*;
    use crate::display::{Item, Owner};
    use crate::layout::System;
    use crate::layout::{Input, layout};
    use crate::library::{Source, TemplateEntry};
    use crate::model::Drawing;
    use crate::picture::Picture;
    use crate::standard::{Orientation, Paper, Standard};
    use crate::template::{DrawingTemplate, Fit, SheetRole};
    use std::collections::BTreeMap;

    fn acme() -> FormatDef {
        let mut def = builtin("iso").unwrap();
        def.title = "Acme".into();
        let size = [420.0, 297.0];
        // a logo in the title block's top-left cell, centred text in the
        // margin, a field of its own
        def.add(
            size,
            MarkKind::Picture {
                min: [232.0, 256.0],
                max: [252.0, 266.0],
                picture: Picture::from_png(crate::picture::tests::png(16, 8, true)).unwrap(),
                keep_aspect: true,
            },
            None,
        )
        .unwrap();
        def.add(
            size,
            MarkKind::Text {
                at: [215.0, 292.0],
                text: "SHEET {{sheet_number}} OF {{sheet_count}}".into(),
                height: 2.5,
                align: Align::CENTRE,
                angle: 0.0,
            },
            None,
        )
        .unwrap();
        def.add(
            size,
            MarkKind::Field(FieldDef {
                name: "project".into(),
                label: "PROJECT".into(),
                default: "{{company}} works".into(),
                min: [300.0, 200.0],
                max: [380.0, 210.0],
                height: 2.5,
                label_height: 1.8,
                align: HAlign::Centre,
                show_label: false,
            }),
            None,
        )
        .unwrap();
        def
    }

    /// A template of one sheet for `paper`, landscape, drawing `def`.
    fn template(def: FormatDef, paper: Paper, path: &str) -> TemplateEntry {
        let mut t = DrawingTemplate::new("Acme", Standard::Iso);
        let id = t.add_sheet(
            Fit::new(paper, Orientation::Landscape, SheetRole::First),
            &crate::template::SheetFrom::Border,
        );
        t.drawing.sheet_mut(id).unwrap().own = Some(Box::new(def));
        TemplateEntry::new(
            t,
            Source::File {
                path: path.into(),
                name: "Acme".into(),
            },
        )
    }

    fn lay(d: &Drawing) -> crate::layout::Layout {
        layout(&Input {
            ghosts: &Default::default(),
            drawing: d,
            projections: &BTreeMap::new(),
            refs: &BTreeMap::new(),
            system: System {
                date: "2026-10-11".into(),
                time: "12:00".into(),
                file_name: "x.vola".into(),
            },
        })
    }

    #[test]
    fn a_users_format_is_drawn_and_exported_with_its_logo() {
        let mut d = Drawing::new("D", "k", Standard::Iso);
        d.variables.push(crate::model::Variable {
            name: "company".into(),
            value: "Acme".into(),
            description: String::new(),
        });
        let s = d.add_sheet(Paper::A3, Orientation::Landscape, None);
        d.add_sheet(Paper::A3, Orientation::Landscape, None);
        let entry = template(acme(), Paper::A3, "/f/Acme.vola-template");
        assert!(entry.problems.is_empty(), "{:?}", entry.problems);
        assert!(d.use_template(s, &entry));
        let l = lay(&d);
        let sheet = &l.sheets[0];
        let texts: Vec<&str> = sheet
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Text(t) if matches!(t.owner, Owner::Format(_)) => Some(t.text.as_str()),
                _ => None,
            })
            .collect();
        assert!(texts.contains(&"SHEET 1 OF 2"), "{texts:?}");
        assert!(texts.contains(&"Acme works"), "{texts:?}");
        assert!(!texts.contains(&"PROJECT"), "its label is not shown");
        // the field's value centred in its cell
        let value = sheet
            .items
            .iter()
            .find_map(|i| match i {
                Item::Text(t) if t.text == "Acme works" => Some(t.bounds()),
                _ => None,
            })
            .unwrap();
        assert!((value.center()[0] - 340.0).abs() < 0.5, "{value:?}");
        // the logo, kept to its 2:1 in its 20 by 10 box
        let pic = sheet
            .items
            .iter()
            .find_map(|i| match i {
                Item::Picture(p) => Some(p),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            pic.rect,
            crate::geom::Bounds::new([232.0, 256.0], [252.0, 266.0])
        );
        assert!(l.problems.is_empty(), "{:?}", l.problems);

        let opts = crate::export::ExportOptions::default();
        let svg = crate::export::svg(sheet, &opts);
        assert!(svg.contains("xmlns:xlink"));
        assert!(svg.contains(&format!(
            "data:image/png;base64,{}",
            pic.picture.to_base64()
        )));
        let pdf = crate::export::pdf(&l.sheets, &opts, "D");
        let text = String::from_utf8_lossy(&pdf);
        assert_eq!(
            text.matches("/Subtype /Image").count(),
            2,
            "the picture and its mask"
        );
        assert!(text.contains("/SMask"));
        assert!(text.contains("/XObject << /Im1"));
        // the second sheet has no format, so no picture to name
        assert_eq!(text.matches("/XObject <<").count(), 1);
        let dxf = crate::export::dxf(&l.sheets, &opts);
        assert!(!dxf.contains("IMAGE"));
        // a sheet with no picture writes no xlink
        assert!(!crate::export::svg(&l.sheets[1], &opts).contains("xlink"));
    }

    #[test]
    fn a_drawing_with_the_copy_draws_without_the_file() {
        let mut d = Drawing::new("D", "k", Standard::Iso);
        let s = d.add_sheet(Paper::A2, Orientation::Landscape, None);
        assert!(d.use_template(s, &template(acme(), Paper::A2, "/gone")));
        // through the drawing's own file and back: the copy goes with it
        let text = serde_json::to_string(&d).unwrap();
        let back: Drawing = serde_json::from_str(&text).unwrap();
        assert_eq!(back, d);
        let f = back.sheet_format(s).unwrap();
        assert!(f.fields.iter().any(|x| x.name == "project"));
        assert!(
            f.pieces
                .iter()
                .any(|p| matches!(p.shape, Shape::Picture { .. }))
        );
        // a drawing saved before templates read as it was: its sheet's
        // format is its template
        let mut old: serde_json::Value = serde_json::to_value(&d).unwrap();
        old.as_object_mut().unwrap().remove("templates");
        let sheet = &mut old["sheets"][0];
        sheet.as_object_mut().unwrap().remove("template");
        sheet["format"] = "iso".into();
        let old: Drawing = serde_json::from_value(old).unwrap();
        assert!(old.templates.is_empty());
        assert_eq!(old.sheets[0].template.as_deref(), Some("iso"));
        assert!(
            old.sheet_format(s)
                .unwrap()
                .fields
                .iter()
                .any(|x| x.name == "title")
        );
    }
}
