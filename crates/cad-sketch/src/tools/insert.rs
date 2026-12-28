//! Insert Sketch Entity: a sketch entity template picked in the pane (the
//! app lists them and reads the one picked, giving the tool its copy,
//! [`SketchTool::take_template`]) follows the pointer, a click puts a copy
//! of it down, and the tool stays for another. Rotation, Scale and the
//! template's variables are its fields: each variable starts at the
//! template's value and, typed, is this copy's, its curves worked out again
//! at once ([`crate::template::place`]).

use super::{
    Field, FieldKind, Pane, PaneList, PaneSwitch, SketchTool, ToolContext, ToolEvent, ToolOutput,
};
use crate::template::{Placed, place};
use cad_protocol::sketch::{EntitySource, Geometry, Point2, SketchOp, TemplateCopy};
use cad_words::sketch::tools_insert as words;
use std::collections::BTreeMap;

#[derive(Default)]
pub struct InsertTool {
    copy: Option<TemplateCopy>,
    /// The texts typed for its variables, by name.
    values: BTreeMap<String, String>,
    placed: Option<Placed>,
    angle: f64,
    scale: Option<f64>,
    /// The copy goes down with its scale the solver's (Resize freely).
    free_scale: bool,
    cursor: Option<Point2>,
    refused: Option<cad_words::Text>,
    /// A value was just typed: Enter keeps it, the tool staying; Enter
    /// again finishes.
    typed: bool,
}

impl InsertTool {
    pub fn new() -> Self {
        Self::default()
    }

    fn scale(&self) -> f64 {
        self.scale.unwrap_or(1.0)
    }

    /// Each variable's value now: typed, else the template's.
    fn value_of(&self, name: &str) -> Option<f64> {
        let copy = self.copy.as_ref()?;
        let text_of = |n: &str| -> Option<String> {
            self.values.get(n).cloned().or_else(|| {
                copy.variables
                    .iter()
                    .find(|v| v.name == n)
                    .map(|v| v.text.clone())
            })
        };
        cad_core::expr::eval_variable(name, &text_of).ok()
    }

    /// Its curves placed with its origin at `p`, turned and scaled.
    fn at(&self, p: Point2) -> Vec<Geometry> {
        let Some(placed) = &self.placed else {
            return vec![];
        };
        let (s, c) = self.angle.to_radians().sin_cos();
        let k = self.scale();
        let to = |q: Point2| -> Point2 {
            [
                p[0] + k * (c * q[0] - s * q[1]),
                p[1] + k * (s * q[0] + c * q[1]),
            ]
        };
        placed
            .local
            .iter()
            .map(|g| g.placed(to, self.angle, k))
            .collect()
    }

    fn fields(&self) -> Vec<Field> {
        let p = self.cursor.unwrap_or([0.0, 0.0]);
        let mut out = vec![
            Field {
                label: words::ROTATION,
                kind: FieldKind::Angle,
                value: self.angle,
                locked: self.angle != 0.0,
                at: p,
            },
            Field {
                label: words::SCALE,
                kind: FieldKind::Factor,
                value: self.scale(),
                locked: self.scale.is_some(),
                at: p,
            },
        ];
        if let Some(copy) = &self.copy {
            for v in &copy.variables {
                out.push(Field {
                    label: super::label_of(&v.name),
                    kind: if v.text.contains('°') || v.text.contains("deg") {
                        FieldKind::Angle
                    } else {
                        FieldKind::Length
                    },
                    value: self.value_of(&v.name).unwrap_or(0.0),
                    locked: self.values.contains_key(&v.name),
                    at: p,
                });
            }
        }
        out
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        let mut out = ToolOutput {
            hint: match (&self.refused, &self.copy) {
                (Some(why), _) => why.clone(),
                (None, None) => words::PICK_A_TEMPLATE_IN_THE_PANE.into(),
                (None, Some(c)) => words::click_to_put_name_down_tab(&c.name),
            },
            fields: self.fields(),
            ..Default::default()
        };
        if let Some(p) = self.cursor {
            for g in self.at(p) {
                out.preview.push(super::Preview::Geometry {
                    geometry: g,
                    construction: ctx.construction,
                });
            }
            if self.placed.is_some() {
                out.preview.push(super::Preview::Vertex(p));
            }
        }
        out
    }

    /// A copy put down where the pointer is: its origin there, one entity.
    fn put_down(&mut self, ctx: &ToolContext<'_>) -> ToolOutput {
        let (Some(p), Some(copy), Some(placed)) = (self.cursor, &self.copy, &self.placed) else {
            let mut out = self.output(ctx);
            if self.copy.is_none() {
                out.hint = words::PICK_A_TEMPLATE_IN_THE_PANE_2.into();
            }
            return out;
        };
        let source = EntitySource::Template {
            name: copy.name.clone(),
            key: copy.key(),
            values: self.values.clone(),
        };
        let op = SketchOp::AddEntity {
            source,
            local: placed.local.clone(),
            bounds: placed.bounds,
            at: p,
            rotation: self.angle,
            scale: self.scale(),
            free_scale: self.free_scale,
            copy: Some(Box::new(copy.clone())),
            construction: placed.construction.clone(),
        };
        let mut out = self.output(ctx);
        out.commit = vec![op];
        out.commit_name = words::INSERT_SKETCH_ENTITY;
        out
    }

    /// A field typed: Rotation, Scale, else a variable's value of its own,
    /// its curves worked out again.
    fn set_field(&mut self, event: ToolEvent) {
        let ToolEvent::SetField { index, value } = event else {
            return;
        };
        match index {
            0 => self.angle = value.unwrap_or(0.0),
            1 => match value {
                Some(k) if k.is_finite() && k > 0.0 => self.scale = Some(k),
                Some(_) => self.refused = Some(words::ITS_SCALE_MUST_BE_MORE_THAN.into()),
                None => self.scale = None,
            },
            _ => {
                let name = self
                    .copy
                    .as_ref()
                    .and_then(|c| c.variables.get(index - 2))
                    .map(|v| v.name.clone());
                if let Some(name) = name {
                    let was = self.values.get(&name).cloned();
                    match value {
                        Some(v) => self.values.insert(name.clone(), format!("{v}")),
                        None => self.values.remove(&name),
                    };
                    self.again(&name, was);
                }
            }
        }
    }

    /// Its curves worked out again for the values now; one that does not
    /// solve is put back and said.
    fn again(&mut self, name: &str, was: Option<String>) {
        let Some(copy) = &self.copy else { return };
        match place(copy, &self.values) {
            Ok(p) => {
                self.placed = Some(p);
                self.refused = None;
            }
            Err(why) => {
                match was {
                    Some(w) => self.values.insert(name.to_owned(), w),
                    None => self.values.remove(name),
                };
                self.refused = Some(why);
            }
        }
    }
}

impl SketchTool for InsertTool {
    fn id(&self) -> &'static str {
        "sketch.insert_entity"
    }

    fn handle(&mut self, event: ToolEvent, ctx: &ToolContext<'_>) -> ToolOutput {
        let typed = std::mem::take(&mut self.typed);
        match event {
            ToolEvent::Move(p) => self.cursor = Some(p),
            ToolEvent::Click(p) => {
                self.cursor = Some(p);
                return self.put_down(ctx);
            }
            // Enter on a value just typed keeps it
            ToolEvent::Confirm if typed => {}
            ToolEvent::SetField { .. } => {
                self.typed = true;
                self.set_field(event);
            }
            ToolEvent::Confirm | ToolEvent::Finish | ToolEvent::Cancel => {
                return ToolOutput {
                    done: true,
                    ..Default::default()
                };
            }
        }
        self.output(ctx)
    }

    /// Its pane is open: Esc leaves it.
    fn busy(&self) -> bool {
        true
    }

    fn template(&self) -> Option<&TemplateCopy> {
        self.copy.as_ref()
    }

    fn may_move(&self) -> bool {
        true
    }

    fn take_template(&mut self, copy: TemplateCopy) -> bool {
        self.values.clear();
        self.refused = None;
        match place(&copy, &self.values) {
            Ok(p) => {
                self.placed = Some(p);
                self.copy = Some(copy);
            }
            Err(why) => {
                self.placed = None;
                self.copy = None;
                self.refused = Some(why);
            }
        }
        true
    }

    fn pane(&self) -> Option<Pane> {
        Some(Pane {
            title: words::INSERT_SKETCH_ENTITY.text(),
            icon: "sketch-entity",
            editing: false,
            boxes: vec![],
            switches: vec![PaneSwitch {
                id: RESIZE_FREELY.0,
                label: RESIZE_FREELY.1.text(),
                on: self.free_scale,
            }],
            text: None,
            changed: None,
            choices: vec![],
            warning: self.refused.clone(),
            note: self.free_scale.then(|| RESIZE_NOTE.into()),
            list: Some(PaneList {
                picked: self
                    .copy
                    .as_ref()
                    .filter(|c| c.shared.is_none() && !c.in_part)
                    .map(|c| c.name.clone()),
                picked_part: self
                    .copy
                    .as_ref()
                    .filter(|c| c.in_part)
                    .map(|c| c.uid.clone()),
                picked_entry: self
                    .copy
                    .as_ref()
                    .and_then(|c| c.shared.as_ref())
                    .map(|s| s.entry.clone()),
            }),
            groups: vec![],
            click: None,
            tab: None,
        })
    }

    fn fields_idle(&self) -> bool {
        true
    }

    fn option(&mut self, name: &str, value: &str) -> bool {
        match name {
            n if n == RESIZE_FREELY.0 => {
                self.free_scale = switched(self.free_scale, value);
                true
            }
            _ => false,
        }
    }
}

/// The switch that makes a template's copy resize:
/// its id and label, in Insert's pane and a placed copy's.
pub const RESIZE_FREELY: (&str, cad_words::Msg) = ("free_scale", words::RESIZE_FREELY);

/// What the pane says under it while it is on.
pub const RESIZE_NOTE: cad_words::Msg = words::DRAG_A_BOX_POINT_TO_RESIZE;

/// A switch's new state from what the app sends: "toggle" flips it, "on"
/// and "off" set it.
pub fn switched(now: bool, value: &str) -> bool {
    match value {
        "on" => true,
        "off" => false,
        _ => !now,
    }
}
