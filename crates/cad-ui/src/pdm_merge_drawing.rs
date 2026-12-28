//! A drawing's branches merged: by sheet and by view, in the merge's own
//! columns, each branch's sheet over them. The merge is `cad_drawing::merge`'s,
//! no engine's, worked out off the UI thread at each answer. The drawing open
//! is not touched until Finish Merge, which makes it one step of Undo, so
//! Cancel has nothing to take back. A drawing's sheets are the merge's tabs, as
//! a part's configurations are.

use crate::app_state::{AppState, KernelReply};
use crate::busy::Task;
use crate::drawing_edit::{DrawingEditor, SavedView};
use crate::pdm_docs::{as_drawing, drawing_doc};
use crate::pdm_merge::{Files, Finished, Merging, Which};
use cad_core::ids::{ConfigurationId, DocId};
use cad_drawing::layout::{Layout, System};
use cad_drawing::merge::{Made, Merge};
use cad_drawing::model::{AnnId, Drawing, ModelId, SheetId, ViewId};
use cad_protocol::merge::{Change, DrawingField as F, Side, Unit, Values, What};
use cad_render::SheetCamera;
use cad_words::ui::pdm_merge as words;
use pdm_protocol::VersionId;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

/// A version of the drawing laid out, to show beside the others.
pub struct Laid {
    pub drawing: Drawing,
    pub layout: Layout,
    /// Tells one laid out from another: the picture of it is made once.
    pub number: u64,
}

/// What a merge is made from, read once.
pub struct Versions {
    merge: Merge,
    base: Laid,
    ours: Laid,
    theirs: Laid,
    /// Their views' lines as the files keep them, in the merge's numbers.
    lines: Vec<SavedView>,
    refs: BTreeMap<String, cad_drawing::layout::RefInfo>,
    system: System,
}

/// A drawing's merge as it stands.
#[derive(Default)]
pub struct Drawn {
    pub(crate) from: Option<Arc<Versions>>,
    pub(crate) now: Option<Laid>,
    /// Where the three sheets are seen from, together; none: each whole.
    pub(crate) camera: Cell<Option<SheetCamera>>,
}

/// The answer to one ask ([`KernelReply::MergeDrawn`]).
pub struct Answered {
    from: Arc<Versions>,
    made: Made,
    layout: Layout,
    number: u64,
}

/// What an open drawing gives its merge.
struct Open {
    drawing: Drawing,
    lines: Vec<SavedView>,
    refs: BTreeMap<String, cad_drawing::layout::RefInfo>,
    system: System,
}

fn read(path: &Path) -> Result<(Drawing, Vec<SavedView>), cad_words::Text> {
    use crate::files::section;
    let mut file = cad_files::read(path).map_err(|e| e.text())?;
    let drawing = file.app.remove(section::DRAWING).unwrap_or_default();
    let mut drawing: crate::drawing_files::DrawingFile = serde_json::from_value(drawing)
        .map_err(|_| cad_words::ui::drawing_files::ITS_DRAWING_IS_NOT_ONE_THIS)?;
    let views = (file.app.remove(section::DRAWING_VIEWS))
        .and_then(|v| serde_json::from_value::<crate::drawing_files::ViewsFile>(v).ok())
        .map(|f| f.views)
        .unwrap_or_default();
    // saved before Precision applied, as an open of it reads it
    let version = (file.app.remove(section::FILE))
        .and_then(|v| serde_json::from_value::<crate::files::FileSection>(v).ok())
        .map_or(0, |f| f.version);
    if version < 2 {
        drawing.drawing.upgrade_precision();
    }
    // its parts' files as this computer has them, as the open drawing's are
    let mut drawing = drawing.drawing;
    for l in &mut drawing.models {
        let there = crate::drawing_files::locate(l.path.as_deref(), l.rel.as_deref(), path);
        if let Some(p) = there {
            (l.path, l.rel) = (Some(p.display().to_string()), None);
        }
    }
    Ok((drawing, views))
}

impl Versions {
    fn read(
        open: Open,
        files: &Files,
        note: (String, String),
        through: &[Vec<String>; 2],
    ) -> Result<Versions, cad_words::Text> {
        let (base, base_lines) = read(&files.base)?;
        let (theirs, their_lines) = read(&files.theirs)?;
        let through = [&through[0][..], &through[1][..]];
        let mut merge = Merge::open(open.drawing, base, theirs, note, through);
        let as_here = |lines: Vec<SavedView>, here: &dyn Fn(u32) -> u32| -> Vec<SavedView> {
            lines
                .into_iter()
                .map(|mut l| {
                    l.key.model = ModelId(here(l.key.model.0));
                    l
                })
                .collect()
        };
        let base_lines = as_here(base_lines, &|id| merge.of_base(id));
        let their_lines = as_here(their_lines, &|id| merge.of_theirs(id));
        let laid = |d: &Drawing, lines: &[SavedView], refs, number| Laid {
            drawing: d.clone(),
            layout: DrawingEditor::laid(d.clone(), lines.to_vec(), refs, open.system.clone()),
            number,
        };
        let none = BTreeMap::new;
        let base = laid(&merge.base, &base_lines, none(), 1);
        let ours = laid(&merge.ours, &open.lines, open.refs.clone(), 2);
        let theirs = laid(&merge.theirs, &their_lines, none(), 3);
        merge.seen_at([&base, &ours, &theirs].map(|l| {
            let views = l.layout.views.iter().filter(|(_, i)| i.ready);
            views.map(|(id, i)| (*id, i.bounds.center())).collect()
        }));
        Ok(Versions {
            base,
            ours,
            theirs,
            lines: open.lines.into_iter().chain(their_lines).collect(),
            refs: open.refs,
            system: open.system,
            merge,
        })
    }
}

impl Drawn {
    pub(crate) fn laid(&self, which: Option<Which>) -> Option<&Laid> {
        let from = self.from.as_deref();
        match which {
            None => self.now.as_ref(),
            Some(Which::Base) => from.map(|v| &v.base),
            Some(Which::Side(Side::Ours)) => from.map(|v| &v.ours),
            Some(Which::Side(Side::Theirs)) => from.map(|v| &v.theirs),
        }
    }
}

impl Merging {
    /// The sheet the columns show.
    pub(crate) fn sheet(&self) -> Option<SheetId> {
        self.tab.map(|id| SheetId(id.0 as u32))
    }

    /// The views coloured, as a part's features are: the conflict the arrows
    /// are at, the others not resolved, and the new ones.
    pub(crate) fn marked_views(&self) -> [Vec<ViewId>; 3] {
        let mut out: [Vec<ViewId>; 3] = Default::default();
        for r in &self.rows {
            let What::View { view, .. } = &r.what else {
                continue;
            };
            let open = r.conflict.as_ref().is_some_and(|c| !c.answered);
            let i = match (open, r.change) {
                (true, _) if self.current.as_ref() == Some(&r.key) => 0,
                (true, _) => 1,
                (_, Some(Change::Added)) => 2,
                _ => continue,
            };
            out[i].push(ViewId(*view));
        }
        out
    }
}

impl AppState {
    /// The drawing as answered so far, asked for.
    pub(crate) fn merge_draw(&mut self, doc: DocId) {
        let Some(e) = as_drawing(doc).and_then(|id| self.drawing_by_id(id)) else {
            return;
        };
        let Some(m) = e.merging.as_deref_mut() else {
            return;
        };
        let (Some(files), Some(drawn)) = (m.files.clone(), m.drawing.as_ref()) else {
            return;
        };
        let from = drawn.from.clone();
        m.began = true;
        m.asked += 1;
        let asked = m.asked;
        let answers = m.answers.clone();
        let note = (m.theirs.version.0.to_string(), m.theirs.branch.clone());
        let through = m.through.clone();
        let from = from.ok_or_else(|| Open {
            drawing: e.drawing.clone(),
            lines: e.saved_views(),
            refs: e.refs.clone(),
            system: e.system.clone(),
        });
        self.worker.submit_as(Task::Background, move |_| {
            let from = match from {
                Ok(from) => Ok(from),
                Err(open) => Versions::read(open, &files, note, &through).map(Arc::new),
            };
            let result = from.map(|from| {
                let made = from.merge.answered(&answers);
                let layout = DrawingEditor::laid(
                    made.drawing.clone(),
                    from.lines.clone(),
                    from.refs.clone(),
                    from.system.clone(),
                );
                Box::new(Answered {
                    from,
                    made,
                    layout,
                    number: 3 + asked,
                })
            });
            KernelReply::MergeDrawn { doc, asked, result }
        });
    }

    pub(crate) fn merge_drawn(
        &mut self,
        doc: DocId,
        asked: u64,
        result: Result<Box<Answered>, cad_words::Text>,
    ) {
        let Some(m) = self.merge_of_mut(doc) else {
            return;
        };
        m.answered = asked;
        let a = match result {
            Ok(a) => *a,
            // never begun: nothing to go back to
            Err(why) if asked == 1 => return self.merge_never_began(doc, why),
            Err(why) => {
                m.refused = Some(why);
                return;
            }
        };
        m.refused = None;
        // a later answer is on its way: its drawing is the one to show
        if asked != m.asked {
            return;
        }
        let first = m.rows.is_empty() && m.others.is_empty();
        (m.rows, m.others) = (a.made.rows, a.made.others);
        // one sheet needs no tabs
        let sheets = a.made.sheets;
        let known = |id: ConfigurationId| sheets.iter().any(|s| s.id == id);
        if first || m.tab.is_none_or(|id| !known(id)) {
            // the first that asks something, else that changed
            let asks = |ask: bool| {
                m.rows
                    .iter()
                    .filter(|r| {
                        if ask {
                            r.conflict.is_some()
                        } else {
                            !crate::pdm_merge_rows::unchanged(r)
                        }
                    })
                    .find_map(crate::pdm_merge_configurations::own_to)
                    .filter(|id| known(*id))
            };
            m.tab = asks(true)
                .or_else(|| asks(false))
                .or(sheets.first().map(|s| s.id));
        }
        m.shown_in = m.tab;
        m.configurations = if sheets.len() > 1 { sheets } else { vec![] };
        if let Some(d) = m.drawing.as_mut() {
            d.from = Some(a.from);
            d.now = Some(Laid {
                drawing: a.made.drawing,
                layout: a.layout,
                number: a.number,
            });
        }
        m.left = m.open().len();
        m.settle_current();
        let files = m.version_files();
        self.merge_versions_wanted(&files);
    }

    /// Cancel, or Finish Merge (`keep`), in a drawing: the merge becomes one
    /// step of its Undo.
    pub(crate) fn merge_draw_end(&mut self, doc: DocId, keep: bool) -> Result<(), cad_words::Text> {
        let made = |m: &Merging| {
            let d = m.drawing.as_deref()?;
            Some((d.from.clone()?, d.now.as_ref()?.drawing.clone()))
        };
        let made = self.merge_of(doc).and_then(made);
        if keep && made.is_none() {
            return Err(words::STILL_BUILDING.into());
        }
        let Some(m) = self.merge_take(doc) else {
            return Ok(());
        };
        self.merge_over(doc);
        let (Some((from, drawing)), true) = (made, keep) else {
            if m.took {
                self.merge_unlock(doc);
            }
            return Ok(());
        };
        let Some(e) = as_drawing(doc).and_then(|id| self.drawing_by_id(id)) else {
            return Ok(());
        };
        // a step's name stays English
        let name = format!("Merge {}", m.theirs.branch);
        e.take_merge(&name, drawing, from.lines.clone());
        e.merged = Some(Box::new(Finished {
            version: m.theirs.version,
            answers: m.answers,
            left: m.left,
            clean: m.clean,
            took: m.took,
            looks: Default::default(),
            failed_before: Default::default(),
            fails_in: vec![],
            tab: m.tab,
            with: m.with,
        }));
        self.flush_drawings();
        Ok(())
    }

    /// Back to Merge in a drawing: the step taken back, and the merge as it was
    /// answered.
    pub(crate) fn merge_draw_back(&mut self, doc: DocId) -> Result<(), cad_words::Text> {
        let kept = as_drawing(doc)
            .and_then(|id| self.drawing_by_id(id))
            .and_then(|e| {
                let kept = e.merged.take()?;
                e.undo();
                Some((kept, e.modified))
            });
        let Some((kept, modified)) = kept else {
            return Ok(());
        };
        self.flush_drawings();
        self.merge_start(doc, kept.version, kept.answers)?;
        if let Some(m) = self.merge_of_mut(doc) {
            // unless it was saved with the merge in it
            m.clean = kept.clean && !modified;
            (m.back, m.took, m.tab, m.with) = (true, kept.took, kept.tab, kept.with);
        }
        Ok(())
    }

    /// The version merged into a drawing last, and its branch.
    pub(crate) fn merge_draw_last(&self, doc: DocId) -> Option<(VersionId, String)> {
        let n = self.pdm_drawing(doc)?.drawing.merged.last()?;
        let version = VersionId(uuid::Uuid::parse_str(&n.version).ok()?);
        Some((version, n.branch.clone()))
    }

    /// Every open document a merge can run in.
    pub(crate) fn merge_docs(&self) -> Vec<DocId> {
        (self.documents.iter().map(|d| d.id))
            .chain(self.drawings.iter().map(|d| drawing_doc(d.id)))
            .collect()
    }

    /// What a setting of a sheet, a view or the drawing is called, and what it
    /// is in the common version and in each branch; none where that is nothing
    /// to read.
    pub(crate) fn merge_drawing_setting(
        &self,
        m: &Merging,
        u: &Unit,
        (field, name): (F, Option<&str>),
        values: &Values,
    ) -> (String, Option<[String; 3]>) {
        let said = |v: &Option<String>| {
            let v = v.as_deref()?;
            Some(match field {
                F::Hidden | F::Locked => crate::pdm_merge_rows::on_off(v == "true"),
                F::Version | F::Configuration => {
                    use cad_protocol::merge::AssemblyField as A;
                    let as_a_components = if field == F::Version {
                        A::Version
                    } else {
                        A::Configuration
                    };
                    let units = self.units_of_item(m.item);
                    self.merge_assembly_value(as_a_components, Some(v), units)
                }
                _ if v.is_empty() => words::NONE.text().to_owned(),
                _ => v.to_owned(),
            })
        };
        let three = [&values.base, &values.ours, &values.theirs];
        match field {
            F::Added => {
                let of = |side, ids: &Option<String>| {
                    let ids = ids.as_deref().unwrap_or_default().split(' ');
                    let ids: Vec<AnnId> = ids.filter_map(|n| n.parse().ok()).map(AnnId).collect();
                    match &ids[..] {
                        [] => words::NONE.text().to_owned(),
                        // more would not fit: how many
                        [_, _, _, _, ..] => ids.len().to_string(),
                        _ => {
                            let said = ids.iter().filter_map(|id| merge_said(m, side, *id));
                            cad_words::and_list(&said.collect::<Vec<_>>())
                        }
                    }
                };
                let ours = of(Side::Ours, &values.ours);
                let theirs = of(Side::Theirs, &values.theirs);
                let label = words::DIMENSIONS_AND_NOTES_ADDED.text().into();
                (label, Some([String::new(), ours, theirs]))
            }
            F::Placed => self.merge_placed(m, u),
            _ => {
                let label = match name {
                    Some(name) => name.to_owned(),
                    None => field_word(field).text().into(),
                };
                let texts = three.map(said);
                let none = || words::NONE.text().to_owned();
                let any = texts.iter().any(Option::is_some);
                (label, any.then(|| texts.map(|t| t.unwrap_or_else(none))))
            }
        }
    }

    /// A dimension or a note that both had: "Dimension 42", and what each
    /// branch made of it.
    fn merge_placed(&self, m: &Merging, u: &Unit) -> (String, Option<[String; 3]>) {
        let id = (u.key.strip_prefix("placed/"))
            .and_then(|n| n.parse().ok())
            .map(AnnId)
            .unwrap_or_default();
        let drawn = m.drawing.as_deref();
        let text = |which: Which| -> Option<String> {
            let laid = drawn?.laid(Some(which))?;
            laid.drawing.annotation(id)?;
            Some(
                laid.layout
                    .annotations
                    .get(&id)?
                    .text
                    .clone()
                    .unwrap_or_default(),
            )
        };
        let kind = drawn
            .and_then(|d| d.laid(Some(Which::Base))?.drawing.annotation(id))
            .map(|a| a.name.clone().unwrap_or_else(|| a.kind_name().to_owned()))
            .unwrap_or_default();
        let base = text(Which::Base).unwrap_or_default();
        let label = if base.is_empty() {
            kind
        } else {
            words::kind_and_text(&kind, &base).to_string()
        };
        let of = |side: Side, by: bool| match text(Which::Side(side)) {
            None => words::DELETED.text().to_owned(),
            Some(_) if !by => words::NOT_CHANGED.text().to_owned(),
            Some(now) if now != base && !now.is_empty() => now,
            Some(_) => words::CHANGED.text().to_owned(),
        };
        let (ours, theirs) = (of(Side::Ours, u.ours), of(Side::Theirs, u.theirs));
        (label, Some([String::new(), ours, theirs]))
    }
}

/// What annotation `id` is as `side` has it: what a dimension or a note says,
/// "Balloon 2", "Bill of Materials".
fn merge_said(m: &Merging, side: Side, id: AnnId) -> Option<String> {
    use cad_drawing::model::AnnKind as K;
    let laid = m.drawing.as_deref()?.laid(Some(Which::Side(side)))?;
    let a = laid.drawing.annotation(id)?;
    let text = laid
        .layout
        .annotations
        .get(&id)
        .and_then(|i| i.text.clone());
    let kind = a.kind_name();
    Some(match (text.filter(|t| !t.is_empty()), &a.kind) {
        (Some(t), K::Dimension(_) | K::Note(_)) => t,
        (Some(t), K::Balloon(_)) => words::kind_and_text(&kind, &t).to_string(),
        _ => kind.to_owned(),
    })
}

fn field_word(f: F) -> cad_words::Msg {
    match f {
        F::Name => words::NAME,
        F::Paper => words::PAPER,
        F::Scale => words::SCALE,
        F::Template => words::SHEET_TEMPLATE,
        F::TitleBlock => words::TITLE_BLOCK,
        F::Sheet => words::SHEET,
        F::Model => words::MODEL,
        F::Direction => words::DIRECTION,
        F::CutLine => words::CUT_LINE,
        F::DetailCircle => words::DETAIL_CIRCLE,
        F::Position => words::POSITION,
        F::Rotation => words::ROTATION,
        F::HiddenLines => words::HIDDEN_LINES,
        F::TangentEdges => words::TANGENT_EDGES,
        F::Label => words::LABEL,
        F::Components => words::COMPONENTS_SHOWN,
        F::Styles => words::STYLES,
        F::Sketch => words::SKETCH,
        F::DisplayState => words::DISPLAY_STATE,
        F::ExplodedView => words::EXPLODED_VIEW,
        F::Hidden => words::HIDDEN,
        F::Locked => words::LOCKED,
        F::Placed | F::Added => words::DIMENSIONS_AND_NOTES_ADDED,
        F::Standard => words::STANDARD,
        F::Projection => words::PROJECTION,
        F::Units => words::UNITS,
        F::MassUnits => words::MASS_UNITS,
        F::Precision => words::DECIMALS,
        F::AnglePrecision => words::DECIMALS_OF_ANGLES,
        F::DimensionText => words::DIMENSION_TEXT,
        F::Version => words::VERSION,
        F::Configuration => words::CONFIGURATION,
        F::Properties => words::PROPERTIES,
    }
}
