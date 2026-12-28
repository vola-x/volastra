//! A drawing's revisions in the editor: New Revision, the
//! revision table, clouds and marks, and what Imbrex says of the drawing's
//! releases. Geometry and which row a cloud belongs to are
//! `cad_drawing::revisions`'; the panels are
//! `drawing_revision_views`. No GPUI.
//!
//! A drawing outside Imbrex has its revisions typed. In Imbrex its releases
//! are its revisions: the app gives them to the drawing
//! (`AppState::drawing_revisions_heard`) as it is told of them, which is no
//! change to the drawing, and only the next one's text is typed.

use crate::app_state::AppState;
use crate::drawing_edit::{DrawingEditor, Field, InputEntry, Sel, Tool, ToolInput};
use crate::pdm_docs::drawing_doc;
use crate::pdm_worker::Apply;
use cad_drawing::geom::{self, Bounds, P2};
use cad_drawing::layout;
use cad_drawing::model::{AnnId, AnnKind, Drawing, Placement, SheetId};
use cad_drawing::revisions::{
    Marked, Released, Revision, RevisionCloud, RevisionMark, RevisionOf, RevisionTable, following,
};
use cad_drawing::standard::Standard;
use cad_words::Text;
pub(crate) use cad_words::ui::drawing_revisions as words;
use futures::FutureExt as _;
use pdm_protocol::methods::GetRelease;
use pdm_protocol::{ItemId, Level, OnRelease, Release, ReleaseId, Version, VersionId};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// The width of a table on a sheet with no title block to stand on, mm.
const TABLE_WIDTH: f64 = 180.0;
/// The room between a cloud and what it was asked to go round, mm.
const AROUND: f64 = 4.0;
/// A box or a line smaller than this is a slip of the hand, mm.
const SMALLEST: f64 = 3.0;
/// The room between a mark's middle and the cloud it is put beside, mm.
const BESIDE: f64 = 8.0;

/// What the pointer draws for a revision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Draws {
    Cloud,
    Mark,
}

/// What a revision tool was started for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Making {
    /// New Revision; `Some`: a typed one opened again, by its key.
    Revision(Option<String>),
    Cloud,
    Mark,
}

/// New Revision, Revision Cloud and Revision Mark while they run.
#[derive(Clone, Debug, PartialEq)]
pub struct RevisionTool {
    pub making: Making,
    /// The revision as typed (New Revision).
    pub row: Revision,
    /// The revision its cloud and mark belong to.
    pub of: RevisionOf,
    pub freehand: bool,
    /// A cloud gets a mark beside it.
    pub with_mark: bool,
    /// What the pointer draws now; New Revision draws nothing until asked.
    pub draws: Option<Draws>,
    /// The box or the line under way, in the sheet's millimetres.
    pub stroke: Option<(SheetId, Vec<P2>)>,
    /// Drawn so far, put on the drawing at OK.
    pub made: Vec<(Placement, AnnKind)>,
}

impl RevisionTool {
    pub fn title(&self) -> &'static str {
        match self.making {
            Making::Revision(None) => words::NEW_REVISION.text(),
            Making::Revision(Some(_)) => words::EDIT_REVISION.text(),
            Making::Cloud => words::REVISION_CLOUD.text(),
            Making::Mark => words::REVISION_MARK.text(),
        }
    }

    pub fn command(&self) -> &'static str {
        match self.making {
            Making::Revision(_) => "annotate.new_revision",
            Making::Cloud => "annotate.revision_cloud",
            Making::Mark => "annotate.revision_mark",
        }
    }

    pub fn icon(&self) -> &'static str {
        match self.making {
            Making::Revision(_) => "d-new-revision",
            Making::Cloud => "d-revision-cloud",
            Making::Mark => "d-revision-mark",
        }
    }

    /// Esc: what it draws put away, New Revision's typing kept; whether
    /// there was anything.
    pub fn stops_drawing(&mut self) -> bool {
        if self.stroke.take().is_some() {
            return true;
        }
        matches!(self.making, Making::Revision(_)) && self.draws.take().is_some()
    }

    /// What the next press does.
    pub fn step(&self) -> Option<&'static str> {
        Some(match self.draws? {
            Draws::Mark => words::CLICK_WHERE_THE_MARK_GOES.text(),
            Draws::Cloud if self.freehand => words::DRAW_ROUND_WHAT_CHANGED.text(),
            Draws::Cloud => words::DRAG_A_BOX_OR_SELECT.text(),
        })
    }

    /// The clouds and marks drawn, as its rows name them.
    pub fn made_names(&self) -> Vec<String> {
        let (mut c, mut m) = (0, 0);
        self.made
            .iter()
            .map(|(_, k)| match k {
                AnnKind::RevisionCloud(_) => {
                    c += 1;
                    words::cloud_n(c).to_string()
                }
                _ => {
                    m += 1;
                    words::mark_n(m).to_string()
                }
            })
            .collect()
    }

    /// The box round what it goes round (Revision Cloud).
    pub fn inputs(&self) -> Vec<ToolInput> {
        if self.making != Making::Cloud {
            return Vec::new();
        }
        let drawn = self
            .made
            .iter()
            .any(|(_, k)| matches!(k, AnnKind::RevisionCloud(_)));
        vec![ToolInput {
            id: "around",
            title: words::AROUND.text(),
            entries: if drawn {
                vec![InputEntry::new(words::AN_OUTLINE.text())]
            } else {
                Vec::new()
            },
            active: true,
            waiting: self.step().unwrap_or_default().to_owned(),
            idle: "",
        }]
    }
}

/// One of a revision's typed fields.
pub const FORM: [&str; 4] = ["label", "description", "date", "approved"];

fn part<'a>(r: &'a mut Revision, which: &str) -> &'a mut String {
    match which {
        "label" => &mut r.label,
        "date" => &mut r.date,
        "approved" => &mut r.approved,
        _ => &mut r.description,
    }
}

/// "C, Four holes, was three": a revision in a menu.
pub fn revision_said(r: &Revision) -> String {
    if r.description.trim().is_empty() {
        r.label.clone()
    } else {
        words::label_description(&r.description, &r.label).to_string()
    }
}

impl DrawingEditor {
    pub fn revision_tool(&self) -> Option<&RevisionTool> {
        match &self.tool {
            Some(Tool::Revision(t)) => Some(t),
            _ => None,
        }
    }

    pub fn revision_tool_mut(&mut self) -> Option<&mut RevisionTool> {
        match &mut self.tool {
            Some(Tool::Revision(t)) => Some(t),
            _ => None,
        }
    }

    /// Why New Revision cannot be used, if it cannot.
    pub fn no_new_revision(&self) -> Option<cad_words::Msg> {
        self.imbrex
            .then_some(words::RELEASE_THE_DRAWING_TO_MAKE_A_REVISION)
    }

    /// `annotate.new_revision`: the next revision to type; `edit`: a typed
    /// one again.
    pub fn start_revision(&mut self, edit: Option<&str>) -> Result<(), Text> {
        if let Some(why) = self.no_new_revision() {
            return Err(why.into());
        }
        let revs = &self.drawing.revisions;
        let (making, row) = match edit {
            Some(k) => {
                let row = revs
                    .typed
                    .iter()
                    .find(|r| r.key == k)
                    .cloned()
                    .ok_or(Text::from(words::THAT_REVISION_IS_GONE))?;
                (Making::Revision(Some(k.to_owned())), row)
            }
            None => (
                Making::Revision(None),
                Revision {
                    key: revs.next_key(),
                    label: self
                        .revision_after()
                        .map_or_else(|| cad_drawing::revisions::FIRST.into(), |l| following(&l)),
                    date: self.system.date.clone(),
                    ..Revision::default()
                },
            ),
        };
        let of = RevisionOf::Row(row.key.clone());
        self.start(Tool::Revision(Box::new(RevisionTool {
            making,
            row,
            of,
            freehand: false,
            with_mark: true,
            draws: None,
            stroke: None,
            made: Vec::new(),
        })));
        // straight to what changed
        self.edit_revision_form("description");
        Ok(())
    }

    /// The revision the next follows: the newest, else the one typed in a
    /// title block; none: the next is the first.
    pub fn revision_after(&self) -> Option<String> {
        let d = &self.drawing;
        d.revisions.latest().map(|r| r.label.clone()).or_else(|| {
            d.sheets
                .iter()
                .find_map(|s| s.fields.get("revision"))
                .filter(|v| !v.contains("{{") && !v.trim().is_empty())
                .cloned()
        })
    }

    pub fn edit_revision_form(&mut self, which: &'static str) {
        let Some(t) = self.revision_tool_mut() else {
            return;
        };
        let text = part(&mut t.row, which).clone();
        self.begin_edit(Field::RevisionForm(which), text);
    }

    /// What is typed in a field of New Revision's: no change to the drawing
    /// until OK.
    pub(crate) fn set_revision_form(&mut self, which: &str, text: &str) {
        if let Some(t) = self.revision_tool_mut() {
            *part(&mut t.row, which) = text.trim().to_owned();
        }
    }

    pub fn revision_form(&self, which: &str) -> String {
        self.revision_tool()
            .map(|t| part(&mut t.row.clone(), which).clone())
            .unwrap_or_default()
    }

    /// `annotate.revision_cloud` and `annotate.revision_mark`: round what is
    /// selected, or drawn.
    pub fn start_revision_marks(&mut self, draws: Draws) {
        let round = self.selection_box();
        self.start(Tool::Revision(Box::new(RevisionTool {
            making: match draws {
                Draws::Cloud => Making::Cloud,
                Draws::Mark => Making::Mark,
            },
            row: Revision::default(),
            of: self.drawing.revisions.current(),
            freehand: false,
            with_mark: true,
            draws: Some(draws),
            stroke: None,
            made: Vec::new(),
        })));
        if let (Draws::Cloud, Some((sheet, b))) = (draws, round) {
            self.add_cloud(sheet, b.corners().to_vec());
        }
    }

    /// The box round what is selected, with room, on its sheet.
    fn selection_box(&self) -> Option<(SheetId, Bounds)> {
        let mut out: Option<(SheetId, Bounds)> = None;
        for s in &self.selection {
            let Some((sheet, b)) = self.box_of(*s) else {
                continue;
            };
            match &mut out {
                Some((at, all)) if *at == sheet => *all = all.union(&b),
                None => out = Some((sheet, b)),
                _ => {}
            }
        }
        out.map(|(s, b)| (s, b.inflate(AROUND)))
    }

    fn box_of(&self, s: Sel) -> Option<(SheetId, Bounds)> {
        let l = self.layout();
        let (sheet, b) = match s {
            Sel::View(v) => l.views.get(&v).map(|i| (i.sheet, i.bounds))?,
            Sel::Ann(a) => l.annotations.get(&a).map(|i| (i.sheet, i.bounds))?,
            Sel::Edge(v, i) => {
                let info = l.views.get(&v)?;
                let projections = self.projections();
                let r = projections.get(v)?;
                let c = r.curves.get(i as usize)?;
                (
                    info.sheet,
                    info.xform.bounds_to_sheet(&geom::curve_bounds(&c.curve)),
                )
            }
            _ => return None,
        };
        (!b.is_empty()).then_some((sheet, b))
    }

    // ------------------------------------------------------------ drawing

    /// Whether a press draws rather than clicks.
    pub fn stroking(&self) -> bool {
        self.revision_tool().is_some_and(|t| t.stroke.is_some())
    }

    /// A press on the canvas while a revision's cloud is drawn.
    pub fn stroke_start(&mut self, p: P2) {
        let Some(sheet) = self.sheet_near(p) else {
            return;
        };
        let at = self.to_local(sheet, p);
        if let Some(t) = self.revision_tool_mut()
            && t.draws == Some(Draws::Cloud)
        {
            t.stroke = Some((sheet, vec![at]));
        }
    }

    pub fn stroke_to(&mut self, p: P2) {
        self.cursor = Some(p);
        let Some((sheet, _)) = self.revision_tool().and_then(|t| t.stroke.as_ref()) else {
            return;
        };
        let at = self.to_local(*sheet, p);
        let Some(t) = self.revision_tool_mut() else {
            return;
        };
        let free = t.freehand;
        if let Some((_, line)) = &mut t.stroke {
            if !free {
                line.truncate(1);
                line.push(at);
            } else if line.last().is_none_or(|l| geom::dist(*l, at) >= 1.0) {
                line.push(at);
            }
        }
    }

    /// The button is up: a box or a line becomes a cloud. A press that did
    /// not move is a click ([`DrawingEditor::click`]).
    pub fn stroke_end(&mut self, p: P2) {
        self.stroke_to(p);
        let Some(t) = self.revision_tool_mut() else {
            return;
        };
        let free = t.freehand;
        let Some((sheet, line)) = t.stroke.take() else {
            return;
        };
        let b = Bounds::of(line.iter().copied());
        let [w, h] = b.size();
        if line.len() < 2 || w < SMALLEST || h < SMALLEST {
            return;
        }
        self.add_cloud(sheet, if free { line } else { b.corners().to_vec() });
    }

    /// What is under a click taken out of a stroke: the cloud goes round it.
    pub(crate) fn click_revision(&mut self, p: P2) {
        let Some(t) = self.revision_tool_mut() else {
            return;
        };
        t.stroke = None;
        match t.draws {
            None => {}
            Some(Draws::Mark) => {
                let Some(sheet) = self.sheet_near(p) else {
                    return;
                };
                let at = self.to_local(sheet, p);
                self.add_mark(sheet, at);
                // a mark on its own is put down by its click
                if self
                    .revision_tool()
                    .is_some_and(|t| t.making == Making::Mark)
                {
                    self.finish_revision();
                }
            }
            Some(Draws::Cloud) => {
                let under = self.select_under(p).and_then(|s| self.box_of(s));
                match under {
                    Some((sheet, b)) => self.add_cloud(sheet, b.inflate(AROUND).corners().to_vec()),
                    None => self.say(words::DRAG_A_BOX_OR_SELECT, false),
                }
            }
        }
    }

    /// Where something at `s` (sheet mm) goes: the view under it, which it
    /// then moves with, else the sheet.
    fn place_at(&self, sheet: SheetId, s: P2) -> Placement {
        let o = self.drawing.sheet_origin(sheet);
        match self.view_at(geom::add(s, o)) {
            Some(v) => Placement::View(v),
            None => Placement::Sheet(sheet),
        }
    }

    fn add_cloud(&mut self, sheet: SheetId, outline: Vec<P2>) {
        let b = Bounds::of(outline.iter().copied());
        let place = self.place_at(sheet, b.center());
        let d = &self.drawing;
        let kept = outline
            .iter()
            .map(|p| layout::from_sheet(d, place, *p))
            .collect();
        // beside its upper right corner, or its left on the sheet's edge
        let wide = d.sheet(sheet).map_or(f64::MAX, |s| s.size()[0]);
        let x = if b.max[0] + 2.0 * BESIDE < wide {
            b.max[0] + BESIDE
        } else {
            b.min[0] - BESIDE
        };
        let beside = layout::from_sheet(d, place, [x, b.min[1]]);
        let Some(t) = self.revision_tool_mut() else {
            return;
        };
        // Revision Cloud makes one: another box is that one drawn again
        if t.making == Making::Cloud {
            t.made.clear();
        }
        let of = t.of.clone();
        t.made.push((
            place,
            AnnKind::RevisionCloud(RevisionCloud {
                of: of.clone(),
                outline: kept,
            }),
        ));
        if t.with_mark {
            t.made.push((
                place,
                AnnKind::RevisionMark(RevisionMark { of, at: beside }),
            ));
        }
    }

    fn add_mark(&mut self, sheet: SheetId, at: P2) {
        let place = self.place_at(sheet, at);
        let at = layout::from_sheet(&self.drawing, place, at);
        if let Some(t) = self.revision_tool_mut() {
            let of = t.of.clone();
            t.made
                .push((place, AnnKind::RevisionMark(RevisionMark { of, at })));
        }
    }

    /// The Mark switch: the cloud drawn already gains or loses its mark.
    pub fn set_cloud_mark(&mut self, on: bool) {
        let Some(t) = self.revision_tool_mut() else {
            return;
        };
        t.with_mark = on;
        if t.making != Making::Cloud {
            return;
        }
        let Some((place, AnnKind::RevisionCloud(c))) = t.made.first().cloned() else {
            return;
        };
        t.made.clear();
        let d = &self.drawing;
        let sheet = match place {
            Placement::Sheet(s) => Some(s),
            Placement::View(v) => d.view(v).map(|v| v.sheet),
        };
        let outline: Vec<P2> = c
            .outline
            .iter()
            .map(|p| layout::to_sheet(d, place, *p))
            .collect();
        if let Some(s) = sheet {
            self.add_cloud(s, outline);
        }
    }

    /// The revision its clouds and marks belong to, picked in the menu.
    pub fn set_revision_of(&mut self, of: RevisionOf) {
        let Some(t) = self.revision_tool_mut() else {
            return;
        };
        t.of = of.clone();
        for (_, k) in &mut t.made {
            match k {
                AnnKind::RevisionCloud(c) => c.of = of.clone(),
                AnnKind::RevisionMark(m) => m.of = of.clone(),
                _ => {}
            }
        }
    }

    /// OK: the revision typed and what was drawn go on the drawing, one step
    /// of Undo.
    pub fn finish_revision(&mut self) {
        let Some(t) = self.revision_tool().cloned() else {
            return;
        };
        let shown = self.drawing.revisions.marked;
        let mut made = Vec::new();
        match &t.making {
            Making::Revision(again) => {
                if t.row.label.is_empty() {
                    self.say(words::TYPE_THE_REVISION, true);
                    return;
                }
                let taken = self
                    .drawing
                    .revisions
                    .rows()
                    .any(|r| r.label == t.row.label && Some(&r.key) != again.as_ref());
                if taken {
                    self.say(words::there_is_a_revision_label(&t.row.label), true);
                    return;
                }
                let table = if again.is_none() && !self.has_revision_table() {
                    self.current_sheet().and_then(|s| self.table_for(s))
                } else {
                    None
                };
                let label = match again {
                    Some(_) => words::EDIT_REVISION.text(),
                    None => words::NEW_REVISION.text(),
                };
                self.change(label, |d| {
                    // a copy outside Imbrex carries on by hand
                    d.revisions.leave_imbrex();
                    let key = t.row.key.clone();
                    match d.revisions.typed.iter_mut().find(|r| r.key == key) {
                        Some(r) => *r = t.row.clone(),
                        None => d.revisions.typed.push(t.row.clone()),
                    }
                    // REV follows the newest from here on, over a letter
                    // typed in a title block
                    for s in &mut d.sheets {
                        s.fields.remove("revision");
                    }
                    if let Some((s, table)) = table {
                        d.add_annotation(Placement::Sheet(s), AnnKind::RevisionTable(table));
                    }
                    for (place, kind) in t.made.clone() {
                        d.add_annotation(place, kind);
                    }
                });
            }
            Making::Cloud | Making::Mark => {
                if !t.made.is_empty() {
                    self.change(t.title(), |d| {
                        for (place, kind) in t.made.clone() {
                            made.push(d.add_annotation(place, kind));
                        }
                        // drawn to be seen
                        if shown == Marked::None {
                            d.revisions.marked = Marked::Latest;
                        }
                        if !d.revisions.shows(&t.of) {
                            d.revisions.marked = Marked::All;
                        }
                    });
                }
            }
        }
        self.tool = None;
        self.hover_pick = None;
        self.selection = made.first().map(|a| Sel::Ann(*a)).into_iter().collect();
    }

    // --------------------------------------------------------------- table

    fn has_revision_table(&self) -> bool {
        self.drawing
            .annotations
            .iter()
            .any(|a| matches!(a.kind, AnnKind::RevisionTable(_)))
    }

    /// Where a sheet's revision table goes: above the title block growing
    /// up (ISO), or the upper right corner growing down (ASME), beside a
    /// bill of materials that has the corner.
    fn table_for(&self, sheet: SheetId) -> Option<(SheetId, RevisionTable)> {
        let d = &self.drawing;
        let size = d.sheet(sheet)?.size();
        let f = d.sheet_format(sheet);
        let border = f
            .as_ref()
            .map(|f| f.border)
            .filter(|b| !b.is_empty())
            .unwrap_or(Bounds::new([10.0, 10.0], [size[0] - 10.0, size[1] - 10.0]));
        let block = f.as_ref().and_then(|f| {
            f.blocks
                .iter()
                .find(|b| b.anchor.fractions() == [1.0, 1.0] && !b.bounds.is_empty())
                .map(|b| b.bounds)
        });
        let up = d.settings.standard == Standard::Iso;
        let width = block
            .map_or(TABLE_WIDTH, |b| b.size()[0])
            .clamp(120.0, border.size()[0].max(120.0));
        let mut at = match (up, block) {
            (true, Some(b)) => [b.max[0], b.min[1]],
            (true, None) => border.max,
            (false, _) => [border.max[0], border.min[1]],
        };
        for a in &d.annotations {
            if let AnnKind::Bom(_) = a.kind
                && let Some(i) = self.layout().annotations.get(&a.id)
                && i.sheet == sheet
                && !up
                && i.bounds.max[0] > at[0] - width
                && i.bounds.min[1] < at[1] + 20.0
            {
                at[0] = (i.bounds.min[0] - 5.0).max(border.min[0] + width);
            }
        }
        Some((
            sheet,
            RevisionTable {
                at,
                width,
                up,
                rows: None,
                prototypes: false,
                next_row: true,
            },
        ))
    }

    /// `annotate.revision_table`: on the sheet showing, selected.
    pub fn add_revision_table(&mut self) -> Result<(), Text> {
        let sheet = self
            .current_sheet()
            .ok_or(Text::from(words::ADD_A_SHEET_FIRST))?;
        if let Some(a) = self.drawing.annotations.iter().find(|a| {
            matches!(a.kind, AnnKind::RevisionTable(_)) && a.placement == Placement::Sheet(sheet)
        }) {
            self.selection = vec![Sel::Ann(a.id)];
            return Err(words::THIS_SHEET_HAS_A_REVISION_TABLE.into());
        }
        let (sheet, table) = self
            .table_for(sheet)
            .ok_or(Text::from(words::ADD_A_SHEET_FIRST))?;
        let mut made = None;
        self.change(words::REVISION_TABLE.text(), |d| {
            made = Some(d.add_annotation(Placement::Sheet(sheet), AnnKind::RevisionTable(table)));
        });
        self.selection = made.map(Sel::Ann).into_iter().collect();
        Ok(())
    }

    /// `drawing.set {"target": "revision", "prop", "value", "ann"?}`: the
    /// table's settings, which clouds the sheets show, a cloud's or a mark's
    /// revision, the running tool's choices and a typed revision taken out.
    pub fn set_revision(&mut self, args: &Value) -> Result<(), Text> {
        let ann = args
            .get("ann")
            .and_then(Value::as_u64)
            .map(|a| AnnId(a as u32));
        let value = args.get("value").cloned().unwrap_or(Value::Null);
        let said = value.as_str();
        let on = value.as_bool();
        let table = |s: &mut Self, f: &dyn Fn(&mut RevisionTable)| {
            s.change(words::REVISION_TABLE.text(), |d| {
                if let Some(AnnKind::RevisionTable(t)) =
                    ann.and_then(|a| d.annotation_mut(a)).map(|a| &mut a.kind)
                {
                    f(t);
                }
            });
        };
        let nothing = || Err(Text::from(words::NOTHING_OF_THE_REVISIONS_BY_THAT_NAME));
        match args.get("prop").and_then(Value::as_str) {
            // all (null), or how many of the newest
            Some("rows") => table(self, &|t| t.rows = value.as_u64().map(|n| n as u32)),
            Some("prototypes") => table(self, &|t| t.prototypes = on.unwrap_or(!t.prototypes)),
            Some("next_row") => table(self, &|t| t.next_row = on.unwrap_or(!t.next_row)),
            Some("shown") => {
                let m = match said {
                    Some("latest") => Marked::Latest,
                    Some("all") => Marked::All,
                    Some("none") => Marked::None,
                    _ => return nothing(),
                };
                self.change(words::SHOW_REVISIONS.text(), |d| d.revisions.marked = m);
            }
            // a row's key; none: the revision being worked on
            Some("of") => {
                let of = match said {
                    Some(k) => RevisionOf::Row(k.to_owned()),
                    None => {
                        RevisionOf::After(self.drawing.revisions.latest().map(|r| r.key.clone()))
                    }
                };
                match ann {
                    None => self.set_revision_of(of),
                    Some(a) => self.change(words::CHANGE_REVISION.text(), |d| {
                        match d.annotation_mut(a).map(|a| &mut a.kind) {
                            Some(AnnKind::RevisionCloud(c)) => c.of = of.clone(),
                            Some(AnnKind::RevisionMark(m)) => m.of = of.clone(),
                            _ => {}
                        }
                        if !d.revisions.shows(&of) {
                            d.revisions.marked = Marked::All;
                        }
                    }),
                }
            }
            Some("freehand") => {
                if let Some(t) = self.revision_tool_mut() {
                    t.freehand = on.unwrap_or(!t.freehand);
                }
            }
            Some("mark") => {
                let now = self.revision_tool().is_some_and(|t| t.with_mark);
                self.set_cloud_mark(on.unwrap_or(!now));
            }
            Some("draw") => {
                if let Some(t) = self.revision_tool_mut() {
                    let to = match said {
                        Some("mark") => Draws::Mark,
                        _ => Draws::Cloud,
                    };
                    // pressed again, it stops drawing
                    t.draws = (t.draws != Some(to)).then_some(to);
                }
            }
            Some("drop") => {
                if let (Some(t), Some(i)) = (self.revision_tool_mut(), value.as_u64())
                    && (i as usize) < t.made.len()
                {
                    t.made.remove(i as usize);
                }
            }
            Some("remove") => {
                let key = said.unwrap_or_default().to_owned();
                self.change(words::DELETE_REVISION.text(), |d| remove_revision(d, &key));
            }
            _ => return nothing(),
        }
        Ok(())
    }

    /// What the running tool shows: what is drawn so far, laid out by the
    /// code that lays out what it makes, and the box or line under way.
    pub(crate) fn preview_revision(&self, out: &mut crate::drawing_edit::Preview) {
        let Some(t) = self.revision_tool() else {
            return;
        };
        let mut show = |place: Placement, kind: AnnKind| {
            if let Some((sheet, items, _)) = self.trial_revision(place, kind, t) {
                out.items.extend(items.into_iter().map(|i| (sheet, i)));
            }
        };
        for (place, kind) in &t.made {
            show(*place, kind.clone());
        }
        if let Some((sheet, line)) = &t.stroke
            && line.len() > 1
        {
            let b = Bounds::of(line.iter().copied());
            let outline = if t.freehand {
                line.clone()
            } else {
                b.corners().to_vec()
            };
            if b.size()[0] >= SMALLEST && b.size()[1] >= SMALLEST {
                show(
                    Placement::Sheet(*sheet),
                    AnnKind::RevisionCloud(RevisionCloud {
                        of: t.of.clone(),
                        outline,
                    }),
                );
            }
        }
        if t.draws == Some(Draws::Mark)
            && let Some(p) = self.cursor
            && let Some(sheet) = self.sheet_near(p)
        {
            show(
                Placement::Sheet(sheet),
                AnnKind::RevisionMark(RevisionMark {
                    of: t.of.clone(),
                    at: self.to_local(sheet, p),
                }),
            );
        }
    }

    /// `kind` laid out as it will be once the tool's revision is there and
    /// shown.
    fn trial_revision(
        &self,
        place: Placement,
        kind: AnnKind,
        t: &RevisionTool,
    ) -> Option<(SheetId, Vec<cad_drawing::display::Item>, layout::AnnInfo)> {
        let mut revs = self.drawing.revisions.clone();
        revs.marked = Marked::All;
        if let Making::Revision(None) = t.making {
            revs.typed.push(t.row.clone());
        }
        self.trial_layout_with(place, kind, Some(&revs))
    }
}

/// A typed revision taken out, its clouds and marks with it.
fn remove_revision(d: &mut Drawing, key: &str) {
    d.revisions.typed.retain(|r| r.key != key);
    let gone = RevisionOf::Row(key.to_owned());
    d.annotations.retain(|a| match &a.kind {
        AnnKind::RevisionCloud(c) => c.of != gone,
        AnnKind::RevisionMark(m) => m.of != gone,
        _ => true,
    });
}

// ---------------------------------------------------------------- Imbrex

/// The releases heard of, by id: a release does not change once it is made.
#[derive(Clone, Debug, Default)]
pub struct Heard {
    pub releases: HashMap<ReleaseId, Release>,
    /// Asked for and not answered.
    pub asked: HashSet<ReleaseId>,
    /// The releases an output's item was read again for.
    read_for: HashSet<ReleaseId>,
}

/// What a drawing's folder in the cache keeps of its revisions beside it
/// ([`KEPT`]), for a time with no server: a version's own release was made
/// after its file.
#[derive(serde::Serialize, serde::Deserialize)]
struct Kept {
    version: VersionId,
    released: Released,
}

const KEPT: &str = "revisions.json";

fn kept_beside(path: &Path, version: VersionId) -> Option<Released> {
    let text = std::fs::read(path.with_file_name(KEPT)).ok()?;
    let k: Kept = serde_json::from_slice(&text).ok()?;
    (k.version == version).then_some(k.released)
}

/// Not kept is no loss: Imbrex says it again.
fn keep_beside(path: &Path, version: VersionId, released: &Released) {
    let k = Kept {
        version,
        released: released.clone(),
    };
    if let Ok(text) = serde_json::to_vec(&k) {
        let _ = std::fs::write(path.with_file_name(KEPT), text);
    }
}

/// An item's releases as its drawing's revisions at `version`: those the
/// version is built on, and its own (`label`: what it is shown released as).
fn released_of(
    item: ItemId,
    version: VersionId,
    label: Option<String>,
    versions: &[Version],
    heard: &HashMap<ReleaseId, Release>,
) -> Released {
    let by_id: HashMap<VersionId, &Version> = versions.iter().map(|v| (v.id, v)).collect();
    // back along its parents, no more steps than there are versions
    let mut back: HashSet<VersionId> = HashSet::new();
    let mut at = Some(version);
    while let Some(v) = at.filter(|v| back.insert(*v)) {
        at = by_id.get(&v).and_then(|v| v.parent);
    }
    let mut rows: Vec<Revision> = crate::pdm_releases::releases(versions)
        .into_iter()
        .filter(|r| back.contains(&r.version.id))
        .map(|r| {
            let rel = heard.get(&r.revision.release);
            let line = rel.and_then(|x| x.lines.iter().find(|l| l.item == item));
            Revision {
                key: r.revision.release.0.to_string(),
                label: r.revision.label.clone(),
                description: line
                    .and_then(|l| l.message.clone())
                    .or_else(|| rel.map(|x| x.message.clone()))
                    .unwrap_or_default(),
                date: crate::pdm_time::iso_day(r.revision.at),
                approved: rel
                    .map(|x| match x.approvals.last() {
                        Some(a) => a.by.name.clone(),
                        None => x.submitted_by.name.clone(),
                    })
                    .unwrap_or_default(),
                prototype: r.revision.level == Level::Prototype,
            }
        })
        .collect();
    rows.reverse();
    Released { rows, label }
}

impl AppState {
    /// Each open drawing's releases as Imbrex last said, given to it: no
    /// change to it, no step of its Undo. Called when its item, a release or
    /// the drawing itself has come.
    pub(crate) fn drawing_revisions_heard(&mut self) {
        let mut want: Vec<ReleaseId> = Vec::new();
        for i in 0..self.drawings.len() {
            let Some((item, version, release)) = self.drawing_version(i) else {
                self.drawings[i].imbrex = false;
                continue;
            };
            let label = match release {
                Some(release) => self
                    .pdm
                    .details
                    .get(&item)
                    .and_then(|d| d.revisions.iter().find(|r| r.release == release))
                    .map(|r| r.label.clone()),
                None => self
                    .pdm_revision(drawing_doc(self.drawings[i].id))
                    .map(|r| r.label),
            };
            self.drawings[i].imbrex = true;
            let heard = &self.pdm.revisions_heard;
            // with the item not read yet, what the file last knew stays; one
            // that knew nothing is a draft
            let known = self
                .pdm
                .details
                .get(&item)
                .filter(|d| d.version(version).is_some());
            let now = match known {
                Some(d) => {
                    want.extend(
                        crate::pdm_releases::releases(&d.versions)
                            .iter()
                            .map(|r| r.revision.release)
                            .filter(|r| {
                                !heard.releases.contains_key(r) && !heard.asked.contains(r)
                            }),
                    );
                    let mut now = released_of(item, version, label, &d.versions, &heard.releases);
                    // none made after the release the output is of
                    if let Some(at) =
                        release.and_then(|r| now.rows.iter().position(|x| x.key == r.0.to_string()))
                    {
                        now.rows.truncate(at + 1);
                    }
                    now
                }
                None => self.drawings[i]
                    .path
                    .as_deref()
                    .and_then(|p| kept_beside(p, version))
                    .or_else(|| self.drawings[i].drawing.revisions.released.clone())
                    .unwrap_or_default(),
            };
            let whole = known.is_some_and(|d| {
                crate::pdm_releases::releases(&d.versions)
                    .iter()
                    .all(|r| heard.releases.contains_key(&r.revision.release))
            });
            let e = &mut self.drawings[i];
            if e.drawing.revisions.released.as_ref() != Some(&now) {
                if whole
                    && release.is_none()
                    && let Some(p) = &e.path
                {
                    keep_beside(p, version, &now);
                }
                e.drawing.revisions.released = Some(now);
                e.relayout();
            }
        }
        want.sort_by_key(|r| r.0);
        want.dedup();
        for release in want {
            self.pdm_ask_release(release);
        }
    }

    /// The version in Imbrex the drawing at `i` is: its item's as open here,
    /// or the one an output is being made of, with the release it is for
    /// (its file is opened apart, and is no working copy of the item).
    fn drawing_version(&self, i: usize) -> Option<(ItemId, VersionId, Option<ReleaseId>)> {
        let e = &self.drawings[i];
        if let Some(l) = self.pdm_link(drawing_doc(e.id)) {
            return Some((l.item, l.version, None));
        }
        let m = self.pdm.queue.making.as_ref()?;
        let same = crate::files::same_path(m.path.as_deref()?, e.path.as_deref()?);
        same.then_some((m.output.item, m.output.version, Some(m.output.release)))
    }

    /// Whether the drawing at `i`, opened for an output of `release`, says
    /// that release: its row read, with who approved it and what changed.
    pub(crate) fn drawing_release_read(&mut self, i: usize, release: ReleaseId) -> bool {
        let key = release.0.to_string();
        let said = self.drawings[i]
            .drawing
            .revisions
            .released
            .as_ref()
            .is_some_and(|r| r.label.is_some() && r.rows.iter().any(|r| r.key == key));
        if said && self.pdm.revisions_heard.releases.contains_key(&release) {
            return true;
        }
        // the item not read here, or before the release was made: read once
        if let Some((item, ..)) = self.drawing_version(i) {
            let known = self
                .pdm
                .details
                .get(&item)
                .is_some_and(|d| d.revisions.iter().any(|r| r.release == release));
            if known {
                self.drawing_revisions_heard();
            } else if self.pdm.revisions_heard.read_for.insert(release) {
                self.pdm_load_item(item);
            }
        }
        false
    }

    fn pdm_ask_release(&mut self, release: ReleaseId) {
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        self.pdm.revisions_heard.asked.insert(release);
        w.with_client(
            move |c| {
                async move {
                    let got = c.call::<GetRelease>(&OnRelease { release }).await;
                    Box::new(move |s: &mut AppState| {
                        // one that failed is asked for again with the next
                        // that is heard
                        s.pdm.revisions_heard.asked.remove(&release);
                        if let Ok(r) = got {
                            s.pdm.revisions_heard.releases.insert(release, r);
                            s.drawing_revisions_heard();
                        }
                    }) as Apply
                }
                .boxed()
            },
            move |s| {
                s.pdm.revisions_heard.asked.remove(&release);
            },
        );
    }
}
