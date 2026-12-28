//! Flat patterns on a drawing: a sheet metal
//! body laid flat as a view of its own, its bend lines noted, and a bend
//! table listing them. GPUI-free; what the drawing holds is
//! `cad_drawing::model` (`ViewKind::Flat`, `BendTable`), what it shows
//! `layout`, the engine's flat `drawing.project`'s with `flat`.

use crate::drawing_edit::{DrawingEditor, Sel, Tool};
use cad_core::ids::ObjectName;
use cad_drawing::geom;
use cad_drawing::model::{AnnKind, BendTable, Placement, ViewId, ViewKind};
use cad_words::ui::drawing_flat as words;

/// How far under a flat pattern's label a new bend table hangs (sheet mm).
const UNDER_LABEL: f64 = 14.0;
/// How far from the flat pattern beside or over it.
const BESIDE: f64 = 6.0;

impl DrawingEditor {
    /// `drawing.flat_view` on `body` (its lasting `Body::id`): the flat
    /// follows the pointer until a click puts it down.
    pub fn start_flat_view(&mut self, body: ObjectName) {
        self.selection.clear();
        self.start(Tool::FlatView { body });
        self.pump();
    }

    /// The drawing's flat pattern views.
    pub fn flat_views(&self) -> Vec<ViewId> {
        self.drawing
            .views
            .iter()
            .filter(|v| matches!(v.kind, ViewKind::Flat { .. }))
            .map(|v| v.id)
            .collect()
    }

    /// The flat pattern view a bend table is for: the one selected, else
    /// the only one on the sheet in front, else the drawing's only one.
    fn flat_view_for_table(&self) -> Result<ViewId, cad_words::Text> {
        let flats = self.flat_views();
        if flats.is_empty() {
            return Err(words::ADD_A_FLAT_PATTERN_VIEW_FIRST.into());
        }
        if let Some(v) = self.selection.iter().find_map(|s| match s {
            Sel::View(v) | Sel::Edge(v, _) if flats.contains(v) => Some(*v),
            _ => None,
        }) {
            return Ok(v);
        }
        let on_sheet: Vec<ViewId> = self
            .current_sheet()
            .map(|s| {
                flats
                    .iter()
                    .copied()
                    .filter(|v| self.drawing.view(*v).is_some_and(|x| x.sheet == s))
                    .collect()
            })
            .unwrap_or_default();
        match (on_sheet.as_slice(), flats.as_slice()) {
            ([one], _) | (_, [one]) => Ok(*one),
            _ => Err(words::SELECT_THE_FLAT_PATTERN_VIEW_WHOSE.into()),
        }
    }

    /// `annotate.bend_table`: a table of a flat pattern view's bends under
    /// its label, else beside or over the view, else where the sheet has room
    /// for it; selected. The view tags its bend lines from
    /// then on.
    pub fn add_bend_table(&mut self) -> Result<(), cad_words::Text> {
        let view = self.flat_view_for_table()?;
        let name = self
            .drawing
            .view(view)
            .map(|v| v.name.clone())
            .unwrap_or_default();
        if self
            .drawing
            .annotations
            .iter()
            .any(|a| matches!(&a.kind, AnnKind::BendTable(t) if t.view == view))
        {
            return Err(words::name_s_bends_are_listed_already(&name));
        }
        let info = self
            .layout()
            .views
            .get(&view)
            .cloned()
            .ok_or(cad_words::Text::from(words::THAT_VIEW_IS_NOT_LAID_OUT))?;
        let size = self
            .drawing
            .sheet(info.sheet)
            .map(|s| s.size())
            .ok_or(cad_words::Text::from(words::THAT_SHEET_IS_GONE))?;
        // under the view and its label, inside the sheet
        let at = [
            info.bounds.min[0].clamp(10.0, (size[0] - 60.0).max(10.0)),
            (info.bounds.max[1] + UNDER_LABEL).clamp(10.0, (size[1] - 20.0).max(10.0)),
        ];
        let mut made = None;
        self.change(words::BEND_TABLE.text(), |d| {
            made = Some(d.add_annotation(
                Placement::Sheet(info.sheet),
                AnnKind::BendTable(BendTable { view, at }),
            ));
        });
        if let Some(a) = made {
            self.selection = vec![Sel::Ann(a)];
            self.relayout();
            if let Some(rel) = self.table_extent(a) {
                let ([w, h], b) = (rel.size(), info.bounds);
                let near = [
                    geom::add(at, rel.min),
                    [b.max[0] + BESIDE, b.min[1]],
                    [b.min[0] - BESIDE - w, b.min[1]],
                    [b.min[0], b.min[1] - BESIDE - h],
                ];
                match self.table_room(info.sheet, a, rel, &near) {
                    Some(by) => {
                        self.move_annotation(a, by);
                        self.relayout();
                    }
                    None => self.say(words::NO_ROOM_FOR_THE_BEND_TABLE, false),
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::drawing_edit::{DrawingEditor, DrawingId, ModelDoc, Request, Sel, Tool};
    use cad_core::ids::{DocId, ObjectName};
    use cad_drawing::display::{Item, Owner};
    use cad_drawing::model::{AnnKind, Drawing, ViewKind};
    use cad_drawing::standard::{Orientation, Paper, Standard};
    use cad_protocol::methods::drawing::{
        Curve2, EdgeClass, FlatBendLine, ProjectResult, ProjectedCurve,
    };
    use std::collections::BTreeMap;

    /// A drawing of a part with one sheet metal body.
    fn editor() -> DrawingEditor {
        let mut d = Drawing::new("Bracket Drawing", "k", Standard::Iso);
        let m = d.add_model("Bracket", "Part".into());
        d.add_sheet(Paper::A3, Orientation::Landscape, None);
        let mut models = BTreeMap::new();
        models.insert(
            m,
            ModelDoc {
                doc: DocId(1),
                object: "Part".into(),
                generation: 0,
                missing: false,
            },
        );
        DrawingEditor::new(DrawingId(1), d, models, Default::default())
    }

    /// The L's flat: 100 by 30, one bend up across it at x = 55; its lines
    /// named in order as the engine names them, the bend's after them.
    fn flat() -> ProjectResult {
        let n = std::cell::Cell::new(0);
        let line = |a: [f64; 2], b: [f64; 2]| ProjectedCurve {
            curve: Curve2::Line { start: a, end: b },
            visible: true,
            class: EdgeClass::Sharp,
            source: {
                n.set(n.get() + 1);
                Some(cad_core::ids::ElementName::new(
                    cad_core::ids::ElementKind::Edge,
                    n.get(),
                ))
            },
            component: None,
            edge_on: false,
        };
        ProjectResult {
            hidden_left_out: false,
            revision: "flat-1".into(),
            curves: vec![
                line([0.0, 0.0], [100.0, 0.0]),
                line([100.0, 0.0], [100.0, 30.0]),
                line([100.0, 30.0], [0.0, 30.0]),
                line([0.0, 30.0], [0.0, 0.0]),
            ],
            points: vec![],
            regions: vec![],
            bends: vec![FlatBendLine {
                bend: 7,
                from: [55.0, 0.0],
                to: [55.0, 30.0],
                up: true,
                angle: 90.0,
                radius: 3.0,
                allowance: 5.5,
                deduction: Some(4.0),
                k: 0.4,
            }],
            bounds: [[0.0, 0.0], [100.0, 30.0]],
        }
    }

    /// Answers every flat asked for with the L's.
    fn answer(e: &mut DrawingEditor) {
        for r in e.take_requests() {
            if let Request::Project {
                key,
                generation,
                flat: Some(_),
                ..
            } = r
            {
                e.on_projected(key, generation, flat());
            }
        }
    }

    fn texts(e: &DrawingEditor) -> Vec<String> {
        e.layout()
            .sheets
            .iter()
            .flat_map(|s| &s.items)
            .filter_map(|i| match i {
                Item::Text(t) => Some(t.text.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_flat_pattern_view_is_placed_noted_and_its_bends_tabled() {
        let mut e = editor();
        e.start_flat_view(ObjectName::from("Base-Flange1"));
        // the tool asks for the flat to preview it
        let asked = e.take_requests();
        assert!(asked.iter().any(|r| matches!(r,
            Request::Project { flat: Some(b), .. } if b.as_str() == "Base-Flange1")));
        for r in asked {
            if let Request::Project {
                key, generation, ..
            } = r
            {
                e.on_projected(key, generation, flat());
            }
        }
        let canvas = e.drawing.sheet_origin(e.drawing.sheets[0].id);
        e.click([canvas[0] + 150.0, canvas[1] + 100.0], false, 1);
        assert_eq!(e.tool, None);
        let v = e.flat_views()[0];
        assert_eq!(e.selection, vec![Sel::View(v)]);
        assert_eq!(e.undo_label(), Some("Flat Pattern View"));
        assert!(matches!(&e.drawing.view(v).unwrap().kind,
            ViewKind::Flat { body } if body.as_str() == "Base-Flange1"));
        e.pump();
        answer(&mut e);
        // its middle where it was clicked, labelled, its bend line noted
        let b = e.layout().views[&v].bounds;
        assert!((b.center()[0] - 150.0).abs() < 1.0, "{b:?}");
        let t = texts(&e);
        assert!(t.contains(&"FLAT PATTERN".to_owned()), "{t:?}");
        assert!(t.contains(&"UP 90° R3".to_owned()), "{t:?}");
        // the bend line in the standard's bend line style
        let up = e.drawing.styles.line(cad_drawing::style::role::BEND_UP);
        assert!(e.layout().sheets.iter().flat_map(|s| &s.items).any(|i| matches!(i,
            Item::Stroke(s) if s.owner == Owner::View(v) && s.width == up.width && s.points.len() == 2)));

        // a bend table under it: the line says its tag, the table the rest
        e.add_bend_table().unwrap();
        assert_eq!(e.undo_label(), Some("Bend Table"));
        let a = e.drawing.annotations[0].id;
        assert!(matches!(&e.drawing.annotations[0].kind, AnnKind::BendTable(t) if t.view == v));
        assert_eq!(e.layout().annotations[&a].text.as_deref(), Some("1 bend"));
        let t = texts(&e);
        assert!(!t.contains(&"UP 90° R3".to_owned()), "{t:?}");
        for cell in ["A", "TAG", "UP", "90°", "3", "0.4"] {
            assert!(t.contains(&cell.to_owned()), "{cell} in {t:?}");
        }
        assert!(e.layout().annotations[&a].bounds.min[1] > b.max[1]);
        // one a view
        assert!(
            e.add_bend_table()
                .unwrap_err()
                .contains("There is already a bend table for")
        );
        // a dimension from its bend line to its end:
        // references asked of the body laid flat, the bend line named after
        // the outline's lines
        e.selection.clear();
        e.take_requests();
        e.start_dimension(crate::drawing_edit::DimMode::Smart);
        let at = |x: f64, y: f64| [canvas[0] + 100.0 + x, canvas[1] + 115.0 - y];
        e.click(at(55.0, 15.0), false, 1);
        e.click(at(100.0, 15.0), false, 1);
        e.click(at(77.0, 40.0), false, 1);
        let asked = e.take_requests();
        let Some(Request::AddRefs { flat, elements, .. }) =
            asked.iter().find(|r| matches!(r, Request::AddRefs { .. }))
        else {
            panic!("no references asked: {asked:?} {:?}", e.messages);
        };
        assert_eq!(flat.as_ref().map(|b| b.as_str()), Some("Base-Flange1"));
        let names: Vec<&str> = elements.iter().map(|(_, n)| n.as_str()).collect();
        assert_eq!(names, ["Edge5", "Edge2"]);
    }

    #[test]
    fn nothing_projects_or_cuts_from_a_flat_and_a_table_needs_one() {
        let mut e = editor();
        assert!(
            e.add_bend_table()
                .unwrap_err()
                .contains("Flat Pattern view first")
        );
        let s = e.drawing.sheets[0].id;
        let m = e.drawing.models[0].id;
        // as a drawing saved before bend lines had styles
        e.drawing
            .styles
            .lines
            .retain(|l| !l.name.starts_with("Bend lines"));
        let v = e.drawing.add_view(
            s,
            m,
            ViewKind::Flat {
                body: "Base-Flange1".into(),
            },
            [100.0, 100.0],
        );
        e.selection = vec![Sel::View(v)];
        e.start(Tool::Projected {
            parent: None,
            aligned: true,
        });
        assert!(matches!(e.tool, Some(Tool::Projected { parent: None, .. })));
        // a drawing from before bend lines gets their styles with its flat
        assert!(e.drawing.styles.has(
            cad_drawing::style::StyleKind::Line,
            cad_drawing::style::role::BEND_DOWN
        ));
    }
}
