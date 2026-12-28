//! Drawing symbols in the editor: Geometric Tolerance,
//! Datum Feature, Weld Symbol and Surface Finish, each picked onto what it
//! is about and then put down, and the changes made to a placed one. What a
//! symbol says and how it is drawn are `cad_drawing::symbols`'; the
//! panels are `drawing_symbol_views`. No GPUI.

use crate::drawing_edit::{DrawingEditor, Field, InputEntry, Sel, Tool, ToolInput};
use cad_drawing::geom::{self, P2};
use cad_drawing::layout;
use cad_drawing::model::{AnchorAt, AnnId, AnnKind, Placement, Tip};
use cad_drawing::pick::{self, ModelPick, PickKind};
use cad_drawing::symbols::{
    self, Characteristic, Contour, Datums, Finish, Form, Lay, Limit, Made, Modified, Modifier, On,
    Row, Symbol, Tolerance, Weld, WeldKind, What, Zone,
};
use cad_protocol::methods::drawing::Curve2;
use cad_words::Text;
pub(crate) use cad_words::ui::drawing_symbols as words;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// How far past an edge's end its extension line can be picked, sheet mm.
const REACH: f64 = 30.0;

/// The cell of a tolerance frame whose choices the panel shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    pub row: usize,
    pub is: CellKind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CellKind {
    #[default]
    Characteristic,
    Tolerance,
    /// First, second or third (0 to 2).
    Datum(usize),
}

/// A symbol being made, or put on something else.
#[derive(Clone, Debug, PartialEq)]
pub struct SymbolTool {
    pub what: What,
    pub form: Option<Form>,
    /// What it is on, and that thing's name for its box.
    pub on: Option<(Placement, On, String)>,
    /// Where it was put down, as `Symbol::at`; none: it follows the pointer.
    pub at: Option<P2>,
    /// The placed one being attached to something else.
    pub again: Option<AnnId>,
    more: Vec<Tip>,
}

impl SymbolTool {
    pub fn title(&self) -> &'static str {
        match self.what {
            What::Tolerance(_) => words::GEOMETRIC_TOLERANCE,
            What::Datum { .. } => words::DATUM_FEATURE,
            What::Weld(_) => words::WELD_SYMBOL,
            What::Finish(_) => words::SURFACE_FINISH,
        }
        .text()
    }

    pub fn command(&self) -> &'static str {
        command_of(&self.what)
    }

    pub fn icon(&self) -> &'static str {
        icon_of(&self.what)
    }

    /// What the next click does.
    pub fn step(&self) -> &'static str {
        match (&self.on, self.at, &self.what) {
            (None, _, What::Weld(_)) => words::CLICK_THE_JOINT.text(),
            (None, _, What::Datum { .. }) => words::CLICK_AN_EDGE_A_SIZE_OR_A_FRAME.text(),
            (None, ..) => words::CLICK_AN_EDGE_A_SIZE_OR_A_POINT.text(),
            (Some(_), None, _) => words::CLICK_WHERE_IT_GOES.text(),
            (Some(_), Some(_), _) => words::CLICK_TO_MOVE_IT.text(),
        }
    }

    pub fn inputs(&self) -> Vec<ToolInput> {
        vec![ToolInput {
            id: "on",
            title: match self.what {
                What::Weld(_) => words::JOINT,
                What::Finish(_) => words::SURFACE,
                _ => words::ATTACHED_TO,
            }
            .text(),
            entries: self
                .on
                .iter()
                .map(|(_, _, name)| InputEntry::new(name.clone()))
                .collect(),
            active: self.on.is_none(),
            waiting: self.step().to_owned(),
            idle: "",
        }]
    }

    /// What it was on let go, to pick again.
    pub fn unpick(&mut self) {
        self.on = None;
        self.at = None;
    }

    fn symbol(&self, what: What, on: On, at: P2) -> Symbol {
        Symbol {
            what,
            on,
            more: self.more.clone(),
            at,
            form: self.form,
        }
    }
}

pub fn icon_of(w: &What) -> &'static str {
    match w {
        What::Tolerance(_) => "d-tolerance",
        What::Datum { .. } => "d-datum",
        What::Weld(_) => "d-weld",
        What::Finish(_) => "d-surface-finish",
    }
}

pub fn command_of(w: &What) -> &'static str {
    match w {
        What::Tolerance(_) => "annotate.geometric_tolerance",
        What::Datum { .. } => "annotate.datum_feature",
        What::Weld(_) => "annotate.weld_symbol",
        What::Finish(_) => "annotate.surface_finish",
    }
}

/// A word a command gives for one of a kind (`"total_runout"`), as the file
/// writes it.
fn of_word<T: DeserializeOwned>(v: &Value) -> Option<T> {
    serde_json::from_value(v.clone()).ok()
}

impl DrawingEditor {
    pub fn symbol_tool(&self) -> Option<&SymbolTool> {
        match &self.tool {
            Some(Tool::Symbol(t)) => Some(t),
            _ => None,
        }
    }

    fn symbol_tool_mut(&mut self) -> Option<&mut SymbolTool> {
        match &mut self.tool {
            Some(Tool::Symbol(t)) => Some(t),
            _ => None,
        }
    }

    /// The symbol a panel is about: the running tool's, or a placed one.
    pub fn symbol_what(&self, ann: Option<AnnId>) -> Option<(&What, Option<Form>)> {
        match ann {
            None => self.symbol_tool().map(|t| (&t.what, t.form)),
            Some(a) => match &self.drawing.annotation(a)?.kind {
                AnnKind::Symbol(s) => Some((&s.what, s.form)),
                _ => None,
            },
        }
    }

    pub fn symbol_form(&self, own: Option<Form>) -> Form {
        own.unwrap_or(Form::of(self.drawing.settings.standard))
    }

    /// The tool's symbol with what is being typed in it.
    pub(crate) fn symbol_typed(&self) -> Option<What> {
        let mut what = self.symbol_tool()?.what.clone();
        if let Some(e) = &self.editing
            && let Field::Symbol(None, name) = &e.target
            && let Some(t) = what.text_mut(name)
        {
            *t = e.text.trim().to_owned();
        }
        Some(what)
    }

    /// `annotate.weld_symbol` and the other three. `attach`: a placed one of
    /// that kind, to put on something else.
    pub fn start_symbol(&mut self, command: &str, attach: Option<AnnId>) -> Result<(), Text> {
        let again = attach.and_then(|a| match &self.drawing.annotation(a)?.kind {
            AnnKind::Symbol(s) => Some((a, s.clone())),
            _ => None,
        });
        // what is selected is what it goes on
        let picked = if again.is_none() {
            self.selection
                .iter()
                .find_map(|s| self.symbol_on_selected(command, *s))
        } else {
            None
        };
        let tool = match again {
            Some((a, s)) => SymbolTool {
                what: s.what,
                form: s.form,
                on: None,
                at: None,
                again: Some(a),
                more: s.more,
            },
            None => SymbolTool {
                what: match command {
                    "annotate.weld_symbol" => What::Weld(Weld::default()),
                    "annotate.surface_finish" => What::Finish(Finish::default()),
                    "annotate.datum_feature" => What::Datum {
                        letter: symbols::next_datum(&self.drawing),
                    },
                    _ => What::Tolerance(Tolerance::default()),
                },
                form: None,
                on: None,
                at: None,
                again: None,
                more: Vec::new(),
            },
        };
        self.symbol_cell = Cell::default();
        self.start(Tool::Symbol(Box::new(tool)));
        if let Some(on) = picked {
            self.symbol_goes_on(on);
        }
        Ok(())
    }

    fn symbol_on_selected(&self, command: &str, s: Sel) -> Option<(Placement, On, String)> {
        match s {
            Sel::Edge(v, i) => {
                let m = pick::curve_pick(&self.drawing, self.layout(), &self.projections(), v, i)?;
                Some(self.on_edge(&m, None))
            }
            Sel::Ann(a) => {
                let what = match command {
                    "annotate.weld_symbol" => return None,
                    "annotate.datum_feature" => What::Datum {
                        letter: String::new(),
                    },
                    _ => What::Finish(Finish::default()),
                };
                self.on_annotation(&what, a)
            }
            _ => None,
        }
    }

    fn on_annotation(&self, what: &What, a: AnnId) -> Option<(Placement, On, String)> {
        let x = self.drawing.annotation(a)?;
        what.goes_on(&x.kind).then(|| {
            (
                x.placement,
                On::Annotation(a),
                self.row_label(cad_drawing::outline::Item::Ann(a)),
            )
        })
    }

    /// On an edge where `m` picked it, or at `at` (sheet mm) on its
    /// extension line.
    fn on_edge(&self, m: &ModelPick, at: Option<P2>) -> (Placement, On, String) {
        let place = Placement::View(m.view);
        let tip = Tip::Model {
            anchor: Self::anchor_of(m),
            at: layout::from_sheet(&self.drawing, place, at.unwrap_or(m.point)),
            bend: None,
        };
        let name = self.pick_name(m);
        let name = if at.is_some() {
            words::extension_of_name(&name).to_string()
        } else {
            name
        };
        (place, On::Tip(tip), name)
    }

    /// What a click at `p` attaches the running symbol to, and the model
    /// geometry to light for it.
    pub(crate) fn symbol_under(
        &self,
        p: P2,
    ) -> Option<((Placement, On, String), Option<ModelPick>)> {
        let what = &self.symbol_tool()?.what;
        let ann = match self.select_under(p) {
            Some(Sel::Ann(a)) => self.on_annotation(what, a).map(|on| (a, on)),
            _ => None,
        };
        // a size's text over the model's lines is the size
        if let Some((a, on)) = &ann
            && let Some(i) = self.layout().annotations.get(a)
            && i.text_box
                .is_some_and(|b| b.contains(self.to_local(i.sheet, p)))
        {
            return Some((on.clone(), None));
        }
        if let Some(m) = self.edge_under(p) {
            return Some((self.on_edge(&m, None), Some(m)));
        }
        if let Some((_, on)) = ann {
            return Some((on, None));
        }
        if !matches!(what, What::Weld(_))
            && let Some((m, at)) = self.extension_under(p)
        {
            return Some((self.on_edge(&m, Some(at)), Some(m)));
        }
        // a face, by a point on it; a datum is a line's or a size's
        if matches!(what, What::Datum { .. }) {
            return None;
        }
        let v = self.view_at(p)?;
        let place = Placement::View(v);
        let sheet = self.drawing.view(v)?.sheet;
        let at = layout::from_sheet(&self.drawing, place, self.to_local(sheet, p));
        Some((
            (
                place,
                On::Tip(Tip::Free { at, bend: None }),
                words::a_point_in_view(&self.drawing.view(v)?.name).to_string(),
            ),
            None,
        ))
    }

    /// The edge under `p`: a small circle's centre is nearer the pointer
    /// than its line, and a symbol goes on the line.
    pub(crate) fn edge_under(&self, p: P2) -> Option<ModelPick> {
        let (sheet, mut m) = self.model_under(p)?;
        match m.kind {
            PickKind::Edge => {}
            PickKind::Centre => {
                m.kind = PickKind::Edge;
                m.at = AnchorAt::Whole;
                m.point = self.to_local(sheet, p);
            }
            PickKind::Vertex => return None,
        }
        Some(m)
    }

    /// The straight edge whose extension line is under `p`, and the point on
    /// it (sheet mm).
    fn extension_under(&self, p: P2) -> Option<(ModelPick, P2)> {
        let sheet = self.sheet_near(p)?;
        let at = self.to_local(sheet, p);
        let reach = self.reach();
        let projections = self.projections();
        let near = self
            .layout()
            .views
            .iter()
            .filter(|(_, i)| i.sheet == sheet && i.bounds.inflate(REACH).contains(at))
            .filter_map(|(v, i)| Some((*v, i, projections.get(*v)?)));
        let (_, v, i, on) = near
            .flat_map(|(v, info, r)| {
                r.curves
                    .iter()
                    .enumerate()
                    .map(move |(i, c)| (v, info, i, c))
            })
            .filter(|(.., c)| c.visible && c.source.is_some())
            .filter_map(|(v, info, i, c)| {
                let Curve2::Line { start, end } = c.curve else {
                    return None;
                };
                let (a, b) = (info.xform.to_sheet(start), info.xform.to_sheet(end));
                let u = geom::norm(geom::sub(b, a));
                let along = geom::dot(geom::sub(at, a), u);
                let l = geom::dist(a, b);
                let past = if along < 0.0 { -along } else { along - l };
                let on = geom::add(a, geom::mul(u, along));
                (l > 1e-6 && past > 0.0 && past < REACH && geom::dist(on, at) < reach)
                    .then_some((past, v, i, on))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))?;
        let m = pick::curve_pick(&self.drawing, self.layout(), &projections, v, i as u32)?;
        Some((m, on))
    }

    fn symbol_goes_on(&mut self, on: (Placement, On, String)) {
        if let Some(t) = self.symbol_tool_mut() {
            // under or after a size it has a place of its own
            t.at = match (&on.1, &t.what) {
                (On::Annotation(_), What::Tolerance(_) | What::Finish(_)) => Some([0.0, 0.0]),
                _ => None,
            };
            t.on = Some(on);
        }
        self.hover_pick = None;
        self.hover = None;
    }

    /// `at` as `Symbol::at` keeps it, from the canvas.
    fn symbol_at(&self, place: Placement, on: &On, what: &What, p: P2) -> Option<P2> {
        let d = &self.drawing;
        let sheet = match place {
            Placement::View(v) => d.view(v)?.sheet,
            Placement::Sheet(s) => s,
        };
        let local = self.to_local(sheet, p);
        Some(match on {
            On::Tip(_) => layout::from_sheet(d, place, local),
            On::Annotation(a) => {
                let host = self.layout().annotations.get(a)?;
                let h = d.styles.default_dim().text_height;
                geom::sub(local, symbols::home(what, host, h))
            }
        })
    }

    pub(crate) fn click_symbol(&mut self, p: P2) {
        let Some(t) = self.symbol_tool() else { return };
        match t.on.clone() {
            None => match self.symbol_under(p) {
                Some((on, _)) => self.symbol_goes_on(on),
                None => {
                    let what = &t.what;
                    let step = match what {
                        What::Weld(_) => words::CLICK_THE_JOINT,
                        What::Datum { .. } => words::CLICK_AN_EDGE_A_SIZE_OR_A_FRAME,
                        _ => words::CLICK_AN_EDGE_A_SIZE_OR_A_POINT,
                    };
                    self.say(step, false);
                }
            },
            // put down; a click after that puts it elsewhere
            Some((place, on, _)) => {
                let at = self.symbol_at(place, &on, &t.what.clone(), p);
                if let Some(t) = self.symbol_tool_mut() {
                    t.at = at.or(t.at);
                }
            }
        }
    }

    /// Esc: the last click taken back, what is set kept.
    pub(crate) fn symbol_steps_back(&mut self) -> bool {
        let Some(t) = self.symbol_tool_mut() else {
            return false;
        };
        if t.on.is_none() {
            return false;
        }
        t.unpick();
        true
    }

    /// OK: the symbol goes on the drawing, one step of Undo.
    pub fn finish_symbol(&mut self) {
        let Some(t) = self.symbol_tool().cloned() else {
            return;
        };
        let (Some((place, on, _)), Some(at)) = (t.on.clone(), t.at) else {
            // nothing picked: put down, as every tool
            self.tool = None;
            self.hover_pick = None;
            return;
        };
        let s = t.symbol(t.what.clone(), on, at);
        let mut made = t.again;
        self.change(t.title(), |d| match t.again {
            Some(a) => {
                if let Some(x) = d.annotation_mut(a) {
                    x.placement = place;
                    x.kind = AnnKind::Symbol(s);
                }
            }
            None => made = Some(d.add_annotation(place, AnnKind::Symbol(s))),
        });
        self.tool = None;
        self.hover_pick = None;
        if let Some(a) = made {
            self.queue_refs(a);
            self.selection = vec![Sel::Ann(a)];
        }
    }

    /// The symbol as it will be, laid out by the code that lays out the
    /// placed one; before it is on anything, an edge's extension line.
    pub(crate) fn preview_symbol(&self, out: &mut crate::drawing_edit::Preview) {
        let Some(t) = self.symbol_tool() else { return };
        let Some((place, on, _)) = &t.on else {
            if let Some(p) = self.cursor
                && let Some((m, at)) = self
                    .hover_pick
                    .as_ref()
                    .and_then(|_| self.extension_under(p))
                && self.model_under(p).is_none()
                && let Some(Curve2::Line { start, end }) = m.curve
                && let Some(i) = self.layout().views.get(&m.view)
            {
                let (a, b) = (i.xform.to_sheet(start), i.xform.to_sheet(end));
                let near = if geom::dist(a, at) < geom::dist(b, at) {
                    a
                } else {
                    b
                };
                out.lines.push((i.sheet, vec![near, at]));
            }
            return;
        };
        let Some(what) = self.symbol_typed() else {
            return;
        };
        let at = match t.at {
            Some(at) => Some(at),
            None => self
                .cursor
                .and_then(|p| self.symbol_at(*place, on, &what, p)),
        };
        if let Some(at) = at
            && let Some((sheet, items, _)) =
                self.trial_layout(*place, AnnKind::Symbol(t.symbol(what, on.clone(), at)))
        {
            out.items.extend(items.into_iter().map(|i| (sheet, i)));
        }
    }

    /// A field of a symbol's, committed.
    pub(crate) fn set_symbol_text(&mut self, name: &str, text: &str) {
        if let Some(t) = self.symbol_tool_mut()
            && let Some(x) = t.what.text_mut(name)
        {
            *x = text.trim().to_owned();
        }
    }

    pub fn symbol_text(&self, ann: Option<AnnId>, name: &str) -> String {
        self.symbol_what(ann)
            .and_then(|(w, _)| w.clone().text_mut(name).cloned())
            .unwrap_or_default()
    }

    /// `drawing.set {"target": "symbol", "prop", "value", "ann"?, …}`: what
    /// the running tool's symbol, or a placed one, says.
    pub fn set_symbol(&mut self, args: &Value) -> Result<(), Text> {
        let nothing = || Err(Text::from(words::A_SYMBOL_HAS_NOTHING_BY_THAT_NAME));
        let ann = args
            .get("ann")
            .and_then(Value::as_u64)
            .map(|a| AnnId(a as u32));
        let Some(prop) = args.get("prop").and_then(Value::as_str) else {
            return nothing();
        };
        // which cell the panel is open at changes nothing of the drawing
        if prop == "cell" {
            let row = args.get("row").and_then(Value::as_u64).unwrap_or(0) as usize;
            let is = match args.get("value").and_then(Value::as_str) {
                Some("characteristic") => CellKind::Characteristic,
                Some("tolerance") => CellKind::Tolerance,
                Some("datum") => CellKind::Datum(
                    args.get("datum")
                        .and_then(Value::as_u64)
                        .unwrap_or(0)
                        .min(2) as usize,
                ),
                _ => return nothing(),
            };
            self.symbol_cell = Cell { row, is };
            return Ok(());
        }
        let standard = Form::of(self.drawing.settings.standard);
        let Some((what, own)) = self.symbol_what(ann) else {
            return nothing();
        };
        let (mut what, mut own) = (what.clone(), own);
        if prop == "form" {
            let Some(f) = args.get("value").and_then(of_word::<Form>) else {
                return nothing();
            };
            own = (f != standard).then_some(f);
            what.fit(f);
        } else if change(&mut what, own.unwrap_or(standard), prop, args).is_none() {
            return nothing();
        }
        match ann {
            None => {
                if let Some(t) = self.symbol_tool_mut() {
                    t.what = what;
                    t.form = own;
                }
            }
            Some(a) => self.change(words::CHANGE_SYMBOL.text(), |d| {
                if let Some(AnnKind::Symbol(s)) = d.annotation_mut(a).map(|x| &mut x.kind) {
                    s.what = what;
                    s.form = own;
                }
            }),
        }
        // a row added is the one open; one taken out leaves the last
        let rows = match self.symbol_what(ann).map(|w| w.0) {
            Some(What::Tolerance(t)) => t.rows.len(),
            // a weld's two sides
            Some(What::Weld(_)) => 2,
            _ => 1,
        };
        if prop == "add_row" {
            self.symbol_cell = Cell {
                row: rows - 1,
                is: CellKind::Characteristic,
            };
        }
        self.symbol_cell.row = self.symbol_cell.row.min(rows.saturating_sub(1));
        Ok(())
    }
}

/// One change to what a symbol says; `None`: it has nothing by that name.
fn change(what: &mut What, form: Form, prop: &str, args: &Value) -> Option<()> {
    let value = args.get("value").cloned().unwrap_or(Value::Null);
    let on = value.as_bool();
    let n = |k: &str| args.get(k).and_then(Value::as_u64).map(|n| n as usize);
    let flip = |b: &mut bool| *b = on.unwrap_or(!*b);
    match what {
        What::Tolerance(t) => {
            if prop == "add_row" {
                // as the last: its characteristic, zone and datums
                let last = t.rows.last().cloned().unwrap_or_default();
                t.rows.push(Row {
                    value: String::new(),
                    modifiers: Vec::new(),
                    ..last
                });
                return Some(());
            }
            let i = n("row").unwrap_or(0);
            if prop == "remove_row" {
                if t.rows.len() < 2 || i >= t.rows.len() {
                    return None;
                }
                t.rows.remove(i);
                return Some(());
            }
            let r = t.rows.get_mut(i)?;
            match prop {
                "characteristic" => {
                    r.set_characteristic(of_word::<Characteristic>(&value)?, form);
                }
                "zone" => r.zone = of_word::<Zone>(&value)?,
                "modifier" => {
                    let m = of_word::<Modifier>(&value)?;
                    let list = match n("datum") {
                        Some(k) => &mut r.datums.get_mut(k)?.modifiers,
                        None => &mut r.modifiers,
                    };
                    match list.iter().position(|x| x.is == m) {
                        Some(k) => {
                            list.remove(k);
                        }
                        None => {
                            // maximum and least material exclude each other
                            let not = match m {
                                Modifier::Maximum => Some(Modifier::Least),
                                Modifier::Least => Some(Modifier::Maximum),
                                _ => None,
                            };
                            list.retain(|x| Some(x.is) != not);
                            list.push(Modified {
                                is: m,
                                amount: String::new(),
                            });
                        }
                    }
                }
                "datum" => {
                    let k = n("datum")?;
                    set_datum(&mut r.datums, k, value.as_str().unwrap_or_default())?;
                }
                _ => return None,
            }
        }
        What::Datum { .. } => return None,
        What::Weld(w) => match prop {
            "leg" => flip(&mut w.leg),
            "round" => flip(&mut w.round),
            "site" => flip(&mut w.site),
            "process" => w.process = value.as_str()?.to_owned(),
            "kind" | "contour" => {
                let s = symbols::side_mut(w, args.get("side")?.as_str()?)?;
                if prop == "kind" {
                    s.kind = of_word::<WeldKind>(&value)?;
                } else {
                    s.contour = of_word::<Contour>(&value)?;
                }
            }
            _ => return None,
        },
        What::Finish(f) => match prop {
            "made" => f.made = of_word::<Made>(&value)?,
            "lay" => f.lay = of_word::<Lay>(&value)?,
            "sixteen" => flip(&mut f.sixteen),
            "around" => flip(&mut f.around),
            "second" => {
                let want = on.unwrap_or(f.second.is_none());
                f.second = want.then(|| {
                    f.second.clone().unwrap_or(Limit {
                        parameter: "Rz".into(),
                        value: "6.3".into(),
                    })
                });
            }
            "parameter" => {
                let p = value.as_str()?;
                let l = match n("limit").unwrap_or(0) {
                    0 => &mut f.limit,
                    _ => f.second.as_mut()?,
                };
                if !["Ra", "Rz", "Rt"].contains(&p) {
                    return None;
                }
                l.parameter = p.to_owned();
            }
            _ => return None,
        },
    }
    Some(())
}

/// A datum put in its cell; none in one takes those after it too.
fn set_datum(datums: &mut Datums, k: usize, letter: &str) -> Option<()> {
    let d = datums.get_mut(k)?;
    d.letter = letter.trim().to_owned();
    if d.letter.is_empty() {
        for d in &mut datums[k..] {
            *d = Default::default();
        }
    }
    Some(())
}
