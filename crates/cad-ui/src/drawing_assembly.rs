//! Drawings of assemblies in the editor: a bill of materials placed on the sheet, balloons put on
//! components, and components hidden in a view with H (or shown back as
//! ghosts with Shift+H, and H on a ghost shows it). GPUI-free; what the
//! drawing holds is `cad_drawing::model` (`Bom`, `Balloon`,
//! `View::hidden_parts`, `View::ghosts`), what it shows `layout`.

use crate::drawing_edit::{DrawingEditor, Sel, Tool};
use cad_core::ids::{ElementName, ObjectName};
use cad_drawing::display::{Item, Owner};
use cad_drawing::geom::{self, Bounds, P2};
use cad_drawing::model::{
    AnnId, AnnKind, Balloon, Bom, ModelId, Placement, SheetId, ViewId, ViewKind,
};
use cad_drawing::snap::Guide;
use cad_words::ui::drawing_assembly as words;

/// How far in from the sheet's top-right corner a new BOM hangs (mm),
/// inside the border.
const BOM_INSET: f64 = 10.0;

/// How a component gets hidden in an assembly's view: Hidden Lines on its
/// line, by its key where it has one (the keymap's, so a remapped key
/// shows).
fn how_to_hide(hide_key: Option<String>) -> String {
    match hide_key {
        Some(k) => words::pick_a_components_line_and_press(&k).to_string(),
        None => words::PICK_A_COMPONENTS_LINE_THEN_HIDDEN.text().into(),
    }
}

/// The view panel's line when a view hides no component.
pub(crate) fn none_hidden(hide_key: Option<String>) -> String {
    words::none_hide_key_here(&how_to_hide(hide_key)).to_string()
}

impl DrawingEditor {
    /// The assembly model the drawing shows: the one new views are of, or
    /// the first.
    pub fn assembly_model(&self) -> Option<ModelId> {
        let assembly = |m: ModelId| {
            self.drawing
                .model(m)
                .is_some_and(|l| l.assembly)
                .then_some(m)
        };
        self.view_model.and_then(assembly).or_else(|| {
            self.drawing
                .models
                .iter()
                .find(|l| l.assembly)
                .map(|l| l.id)
        })
    }

    /// Whether the drawing shows an assembly (its BOM and Balloon tools).
    pub fn has_assembly(&self) -> bool {
        self.drawing.models.iter().any(|l| l.assembly)
    }

    /// `annotate.bom`: a bill of materials of the assembly, at the top
    /// right of the sheet the user is on; selected.
    pub fn add_bom(&mut self) -> Result<(), cad_words::Text> {
        let model = self
            .assembly_model()
            .ok_or(cad_words::Text::from(words::A_BILL_OF_MATERIALS_LISTS_AN))?;
        let sheet = self
            .current_sheet()
            .ok_or(cad_words::Text::from(words::ADD_A_SHEET_FOR_THE_BILL))?;
        let size = self
            .drawing
            .sheet(sheet)
            .map(|s| s.size())
            .ok_or(cad_words::Text::from(words::THAT_SHEET_IS_GONE))?;
        let at = [size[0] - BOM_INSET, BOM_INSET];
        let mut made = None;
        self.change(words::BILL_OF_MATERIALS.text(), |d| {
            made = Some(d.add_annotation(
                Placement::Sheet(sheet),
                AnnKind::Bom(Bom {
                    model,
                    at,
                    stands: false,
                    cells: Default::default(),
                    expanded: Default::default(),
                    columns: Default::default(),
                    rows_per_column: None,
                }),
            ));
        });
        if let Some(a) = made {
            self.selection = vec![Sel::Ann(a)];
            let (by, per_column, fits) = self.bom_place(sheet, a);
            if let Some(AnnKind::Bom(b)) = self.drawing.annotation_mut(a).map(|x| &mut x.kind) {
                b.rows_per_column = per_column;
            }
            self.move_annotation(a, by);
            self.settle_boms(&[a]);
            self.relayout();
            if !fits {
                self.say(words::NO_ROOM_FOR_THE_BILL_OF, false);
            }
        }
        Ok(())
    }

    /// Where a new BOM goes and how many rows are under each other: a list
    /// with no free space for it in one goes on beside itself, in as few
    /// stretches as find some. With no space however it
    /// is laid, it is as few as stand inside the border, at the top right,
    /// and the last is false.
    fn bom_place(&self, sheet: SheetId, a: AnnId) -> (P2, Option<u32>, bool) {
        /// More stretches than this read as no table.
        const MOST: usize = 8;
        let stay = ([0.0, 0.0], None, false);
        let Some(AnnKind::Bom(bom)) = self.drawing.annotation(a).map(|x| &x.kind) else {
            return stay;
        };
        let Some(format) = self.drawing.sheet_format(sheet) else {
            return stay;
        };
        let mut bom = bom.clone();
        let mut inside = None;
        let mut rows = 0usize;
        for n in 1..=MOST {
            bom.rows_per_column = (n > 1).then(|| rows.div_ceil(n).max(1) as u32);
            let (listed, table, _) = cad_drawing::bom::laid_out(&self.drawing, &bom, bom.at);
            rows = listed.len();
            let rel = Bounds::new(geom::sub(table.min, bom.at), geom::sub(table.max, bom.at));
            if let Some(by) = self.table_room(sheet, a, rel, &[]) {
                return (by, bom.rows_per_column, true);
            }
            if inside.is_none() && rel.size()[1] <= format.border.size()[1] {
                inside = Some(bom.rows_per_column);
            }
            if rows <= n {
                break;
            }
        }
        (stay.0, inside.flatten(), false)
    }

    /// The bills of materials among `anns`, where a move left them: one with
    /// no room for a row under it, on the frame's foot or the title block,
    /// stands there, and a row it gains goes up and not off the sheet; any other hangs from its head. None of them moves.
    pub(crate) fn settle_boms(&mut self, anns: &[AnnId]) {
        for &ann in anns {
            let Some(a) = self.drawing.annotation(ann) else {
                continue;
            };
            let (AnnKind::Bom(bom), Placement::Sheet(sheet)) = (&a.kind, a.placement) else {
                continue;
            };
            let Some(format) = self.drawing.sheet_format(sheet) else {
                continue;
            };
            let (_, table, _) = cad_drawing::bom::laid_out(&self.drawing, bom, bom.at);
            let row = table.rows[1] - table.rows[0];
            let block = format.title_block;
            let over = !block.is_empty()
                && table.min[0] < block.max[0]
                && table.max[0] > block.min[0]
                && table.min[1] < block.min[1];
            let floor = if over {
                block.min[1]
            } else {
                format.border.max[1]
            };
            let stands = floor - table.max[1] < row;
            if let Some(AnnKind::Bom(b)) = self.drawing.annotation_mut(ann).map(|x| &mut x.kind) {
                b.stands = stands;
                b.at[1] = if stands { table.max[1] } else { table.min[1] };
            }
        }
    }

    /// A table hangs from its right corner: one on the left of its sheet
    /// whose width changed from what it was (`was`) keeps its left edge, or
    /// it would grow off the paper.
    pub(crate) fn keep_table_left(&mut self, ann: AnnId, was: Option<Bounds>) {
        let width = match self.drawing.annotation(ann).map(|a| a.placement) {
            Some(Placement::Sheet(s)) => self.drawing.sheet(s).map(|s| s.size()[0]),
            _ => None,
        };
        let now = self.layout().annotations.get(&ann).map(|i| i.bounds);
        if let (Some(was), Some(now), Some(width)) = (was, now, width)
            && was.center()[0] < width / 2.0
        {
            self.move_annotation(ann, [was.min[0] - now.min[0], 0.0]);
            self.relayout();
        }
    }

    /// Where a table hangs from: its corner on the sheet.
    fn table_at(kind: &AnnKind) -> Option<P2> {
        match kind {
            AnnKind::Bom(b) => Some(b.at),
            AnnKind::BendTable(t) => Some(t.at),
            AnnKind::RevisionTable(t) => Some(t.at),
            _ => None,
        }
    }

    /// A table's box as laid out, from the corner it hangs from.
    pub(crate) fn table_extent(&self, ann: AnnId) -> Option<Bounds> {
        let at = Self::table_at(&self.drawing.annotation(ann)?.kind)?;
        let b = self.layout().annotations.get(&ann)?.bounds;
        (!b.is_empty()).then(|| Bounds::new(geom::sub(b.min, at), geom::sub(b.max, at)))
    }

    /// How far a new table at the sheet's top right moves to lie on nothing:
    /// not at all, else into the border's other corners or over the title
    /// block, else the first place from the top right down with room for it;
    /// none where there is none (it landed on the views).
    /// `rel`: its box from the corner it hangs from. `first`: where its top
    /// left corner is tried before any of those.
    pub(crate) fn table_room(
        &self,
        sheet: SheetId,
        ann: AnnId,
        rel: Bounds,
        first: &[P2],
    ) -> Option<P2> {
        /// The space left between it and what is beside it, mm.
        const GAP: f64 = 2.0;
        /// How finely the sheet is looked over, mm.
        const STEP: f64 = 5.0;
        let format = self.drawing.sheet_format(sheet)?;
        let frame = format.border;
        let at = Self::table_at(&self.drawing.annotation(ann)?.kind)?;
        let [w, h] = rel.size();
        let taken: Vec<Bounds> = self
            .layout()
            .views
            .values()
            .filter(|v| v.sheet == sheet)
            .map(|v| v.bounds)
            .chain(
                self.layout()
                    .annotations
                    .iter()
                    .filter(|(a, i)| **a != ann && i.sheet == sheet)
                    .map(|(_, i)| i.bounds),
            )
            .chain([format.title_block])
            .filter(|b| !b.is_empty())
            .collect();
        // by its top-left corner; touching the title block is not on it
        let free = |p: P2| {
            let mine = Bounds::new(p, geom::add(p, [w, h]));
            mine.min[0] >= frame.min[0] - 1e-6
                && mine.min[1] >= frame.min[1] - 1e-6
                && mine.max[0] <= frame.max[0] + 1e-6
                && mine.max[1] <= frame.max[1] + 1e-6
                && !taken.iter().any(|b| b.intersects(&mine.inflate(GAP)))
        };
        let (left, top) = (frame.min[0], frame.min[1]);
        let (right, bottom) = (frame.max[0] - w, frame.max[1] - h);
        let corners = [
            [right, top],
            [left, top],
            [left, bottom],
            [right, format.title_block.min[1] - h - GAP - STEP],
        ];
        let down = |k: usize| top + k as f64 * STEP;
        let across = |k: usize| right - k as f64 * STEP;
        let rows = ((bottom - top) / STEP).max(0.0) as usize;
        let columns = ((right - left) / STEP).max(0.0) as usize;
        (first.iter().copied())
            .chain(corners)
            .chain((0..=rows).flat_map(|r| (0..=columns).map(move |c| [across(c), down(r)])))
            .find(|p| free(*p))
            .map(|p| geom::sub(p, geom::add(at, rel.min)))
    }

    /// How much further a table dragged by `delta` goes for its edges to lie
    /// on the border's, the title block's or another table's, where one is
    /// within `tol`, and the lines to show it by. `rel`: its box from its
    /// corner, the drawing as the drag began.
    pub(crate) fn table_snap(
        &self,
        ann: AnnId,
        rel: Bounds,
        delta: P2,
        tol: f64,
    ) -> (P2, Vec<Guide>) {
        let none = ([0.0, 0.0], vec![]);
        let Some(a) = self.drawing.annotation(ann) else {
            return none;
        };
        let (Some(at), Placement::Sheet(sheet)) = (Self::table_at(&a.kind), a.placement) else {
            return none;
        };
        let Some(format) = self.drawing.sheet_format(sheet) else {
            return none;
        };
        let at = geom::add(at, delta);
        let mine = Bounds::new(geom::add(rel.min, at), geom::add(rel.max, at));
        let others: Vec<Bounds> = [format.border, format.title_block]
            .into_iter()
            .chain(
                self.drawing
                    .annotations
                    .iter()
                    .filter(|o| o.id != ann && Self::table_at(&o.kind).is_some())
                    .filter_map(|o| self.layout().annotations.get(&o.id))
                    .filter(|i| i.sheet == sheet)
                    .map(|i| i.bounds),
            )
            .filter(|b| b.size()[0] > 1e-6 && b.size()[1] > 1e-6)
            .collect();
        let mut by = [0.0, 0.0];
        let mut hits: Vec<(usize, f64, Bounds)> = vec![];
        for axis in 0..2 {
            let best = others
                .iter()
                .flat_map(|o| [(o.min[axis], *o), (o.max[axis], *o)])
                .flat_map(|(t, o)| [mine.min[axis], mine.max[axis]].map(|m| (t - m, t, o)))
                .filter(|(d, ..)| d.abs() <= tol)
                .min_by(|x, y| x.0.abs().total_cmp(&y.0.abs()));
            if let Some((d, t, o)) = best {
                by[axis] = d;
                hits.push((axis, t, o));
            }
        }
        let moved = Bounds::new(geom::add(mine.min, by), geom::add(mine.max, by));
        let guides = hits
            .into_iter()
            .map(|(axis, t, o)| {
                let all = moved.union(&o);
                let end = |v: f64| if axis == 0 { [t, v] } else { [v, t] };
                Guide {
                    a: end(all.min[1 - axis]),
                    b: end(all.max[1 - axis]),
                }
            })
            .collect();
        (by, guides)
    }

    /// The component a view's line belongs to, and the element of its
    /// part the line draws.
    pub fn curve_component(&self, view: ViewId, curve: u32) -> Option<(ObjectName, ElementName)> {
        let v = self.source_view(view);
        let p = self.view_projections_of(v)?;
        let c = p.curves.get(curve as usize)?;
        Some((c.component.clone()?, c.source.clone()?))
    }

    /// The component a view's ghost line is of.
    pub fn ghost_component(&self, view: ViewId, curve: u32) -> Option<ObjectName> {
        self.ghost_projections()
            .get(&view)?
            .curves
            .get(curve as usize)?
            .component
            .clone()
    }

    /// A detail's lines are its parent's: where hiding happens.
    fn source_view(&self, view: ViewId) -> ViewId {
        let mut id = view;
        for _ in 0..32 {
            match self.drawing.view(id).map(|v| &v.kind) {
                Some(ViewKind::Detail { parent, .. }) => id = *parent,
                _ => break,
            }
        }
        id
    }

    fn view_projections_of(
        &self,
        view: ViewId,
    ) -> Option<&cad_protocol::methods::drawing::ProjectResult> {
        self.projections().get(view)
    }

    pub(crate) fn component_display(&self, view: ViewId, c: &ObjectName) -> String {
        self.drawing
            .view(view)
            .and_then(|v| self.drawing.model(v.model))
            .and_then(|m| m.components.iter().find(|x| &x.name == c))
            .map(|x| x.display.clone())
            .unwrap_or_else(|| c.to_string())
    }

    /// H on components' lines in assembly views: each hides in its view;
    /// on ghosts, each shows again. Whether the selection had
    /// any (else H toggles hidden lines).
    pub fn hide_parts_of_selection(&mut self) -> bool {
        let mut hide: Vec<(ViewId, ObjectName)> = Vec::new();
        let mut show: Vec<(ViewId, ObjectName)> = Vec::new();
        for s in self.selection.clone() {
            match s {
                Sel::Edge(v, c) => {
                    if let Some((comp, _)) = self.curve_component(v, c) {
                        let v = self.source_view(v);
                        if !hide.contains(&(v, comp.clone())) {
                            hide.push((v, comp));
                        }
                    }
                }
                Sel::Ghost(v, c) => {
                    if let Some(comp) = self.ghost_component(v, c)
                        && !show.contains(&(v, comp.clone()))
                    {
                        show.push((v, comp));
                    }
                }
                _ => {}
            }
        }
        if hide.is_empty() && show.is_empty() {
            return false;
        }
        let names: Vec<String> = hide
            .iter()
            .chain(&show)
            .map(|(v, c)| self.component_display(*v, c))
            .collect();
        let label = match (hide.is_empty(), names.as_slice()) {
            (false, [one]) => words::hide_one(&one).to_string(),
            (true, [one]) => words::show_one(&one).to_string(),
            (false, _) => words::HIDE_COMPONENTS.text().to_owned(),
            (true, _) => words::SHOW_COMPONENTS.text().to_owned(),
        };
        self.change(&label, |d| {
            for (v, c) in &hide {
                if let Some(view) = d.view_mut(*v)
                    && !view.hidden_parts.contains(c)
                {
                    view.hidden_parts.push(c.clone());
                }
            }
            for (v, c) in &show {
                if let Some(view) = d.view_mut(*v) {
                    view.hidden_parts.retain(|x| x != c);
                }
            }
        });
        self.selection.clear();
        true
    }

    /// Shift+H: the hidden components of the selected views (or of every
    /// view hiding some) show as ghosts, or stop showing. `hide_key` is
    /// Hidden Lines' key here, for the sentence when none is hidden.
    pub fn toggle_ghosts(&mut self, hide_key: Option<String>) -> Result<(), cad_words::Text> {
        let picked: Vec<ViewId> = self
            .selection
            .iter()
            .filter_map(|s| match s {
                Sel::View(v) | Sel::Edge(v, _) | Sel::Ghost(v, _) => Some(self.source_view(*v)),
                _ => None,
            })
            .collect();
        let targets: Vec<ViewId> = self
            .drawing
            .views
            .iter()
            .filter(|v| !v.hidden_parts.is_empty())
            .filter(|v| picked.is_empty() || picked.contains(&v.id))
            .map(|v| v.id)
            .collect();
        if targets.is_empty() {
            return Err(words::no_component_is_hidden_hide_key(&how_to_hide(
                hide_key,
            )));
        }
        let on = targets
            .iter()
            .any(|v| self.drawing.view(*v).is_some_and(|x| !x.ghosts));
        self.change(
            if on {
                words::SHOW_HIDDEN_COMPONENTS.text()
            } else {
                words::HIDE_GHOSTS.text()
            },
            |d| {
                for v in &targets {
                    if let Some(x) = d.view_mut(*v) {
                        x.ghosts = on;
                    }
                }
            },
        );
        Ok(())
    }

    /// A section of an assembly's components: those it
    /// cuts (its regions'), then those it leaves whole, in the assembly's
    /// order. Empty for any other view.
    pub fn section_parts(&self, view: ViewId) -> Vec<SectionPart> {
        let d = &self.drawing;
        let Some(v) = d.view(view) else {
            return Vec::new();
        };
        if !matches!(v.kind, ViewKind::Section { .. })
            || !d.model(v.model).is_some_and(|m| m.assembly)
        {
            return Vec::new();
        }
        let above = d.uncut_above(view);
        let mut names: Vec<ObjectName> = self
            .view_projections_of(view)
            .map(|p| p.regions.iter().filter_map(|r| r.body.clone()).collect())
            .unwrap_or_default();
        names.extend(v.uncut_parts.iter().cloned());
        names.extend(above.iter().cloned());
        let order = |c: &ObjectName| {
            d.model(v.model)
                .and_then(|m| m.components.iter().position(|x| &x.name == c))
                .unwrap_or(usize::MAX)
        };
        names.sort_by(|a, b| order(a).cmp(&order(b)).then(a.cmp(b)));
        names.dedup();
        names
            .into_iter()
            .map(|name| SectionPart {
                display: self.component_display(view, &name),
                cut: !v.uncut_parts.contains(&name) && !above.contains(&name),
                whole_above: above.contains(&name),
                hatch: v.part_hatches.get(name.as_str()).cloned(),
                name,
            })
            .collect()
    }

    /// Whether a section leaves `component` whole, or cuts it again; one
    /// a section it is a section of leaves whole stays so here.
    pub fn set_part_cut(
        &mut self,
        view: ViewId,
        component: &ObjectName,
        cut: bool,
    ) -> Result<(), cad_words::Text> {
        let v = self
            .drawing
            .view(view)
            .ok_or(cad_words::Text::from(words::THAT_VIEW_IS_GONE))?;
        if !matches!(v.kind, ViewKind::Section { .. }) {
            return Err(words::ONLY_A_SECTION_VIEW_CUTS_COMPONENTS.into());
        }
        let name = self.component_display(view, component);
        if cut && self.drawing.uncut_above(view).contains(component) {
            return Err(words::name_is_left_whole_in_the(&name));
        }
        if cut != v.uncut_parts.contains(component) {
            return Ok(());
        }
        let label = if cut {
            words::cut_name(&name).to_string()
        } else {
            words::exclude_name_from_section(&name).to_string()
        };
        self.change(&label, |d| {
            if let Some(x) = d.view_mut(view) {
                if cut {
                    x.uncut_parts.retain(|c| c != component);
                } else {
                    x.uncut_parts.push(component.clone());
                    x.uncut_parts.sort();
                }
            }
        });
        Ok(())
    }

    /// `drawing.exclude_from_section` on the selection: the components
    /// whose lines are picked in section views, each left whole there, or
    /// all cut again when every one of them already is whole.
    pub fn exclude_selection_from_section(&mut self) -> Result<(), cad_words::Text> {
        let mut picked: Vec<(ViewId, ObjectName)> = Vec::new();
        for s in &self.selection {
            if let Sel::Edge(v, c) = *s
                && let Some((comp, _)) = self.curve_component(v, c)
            {
                let v = self.source_view(v);
                if matches!(
                    self.drawing.view(v).map(|x| &x.kind),
                    Some(ViewKind::Section { .. })
                ) && !picked.contains(&(v, comp.clone()))
                {
                    picked.push((v, comp));
                }
            }
        }
        if picked.is_empty() {
            return Err(words::SELECT_A_COMPONENTS_LINE_IN_A.into());
        }
        let cut = picked.iter().all(|(v, c)| {
            self.drawing
                .view(*v)
                .is_some_and(|x| x.uncut_parts.contains(c))
        });
        let names: Vec<String> = picked
            .iter()
            .map(|(v, c)| self.component_display(*v, c))
            .collect();
        let label = match (cut, names.as_slice()) {
            (true, [one]) => words::cut_one(&one).to_string(),
            (false, [one]) => words::exclude_one_from_section(&one).to_string(),
            (true, _) => words::CUT_COMPONENTS.text().to_owned(),
            (false, _) => words::EXCLUDE_COMPONENTS_FROM_SECTION.text().to_owned(),
        };
        self.change(&label, |d| {
            for (v, c) in &picked {
                if let Some(x) = d.view_mut(*v) {
                    if cut {
                        x.uncut_parts.retain(|u| u != c);
                    } else if !x.uncut_parts.contains(c) {
                        x.uncut_parts.push(c.clone());
                        x.uncut_parts.sort();
                    }
                }
            }
        });
        self.selection.clear();
        Ok(())
    }

    /// A component's own hatch style in a section, or none to take the
    /// view's again.
    pub fn set_part_hatch(
        &mut self,
        view: ViewId,
        component: &ObjectName,
        style: Option<String>,
    ) -> Result<(), cad_words::Text> {
        let v = self
            .drawing
            .view(view)
            .ok_or(cad_words::Text::from(words::THAT_VIEW_IS_GONE))?;
        if !matches!(v.kind, ViewKind::Section { .. }) {
            return Err(words::ONLY_A_SECTION_VIEW_HATCHES_COMPONENTS.into());
        }
        if let Some(n) = &style
            && !self
                .drawing
                .styles
                .has(cad_drawing::style::StyleKind::Hatch, n)
        {
            return Err(words::there_is_no_hatch_style_n(&n));
        }
        if v.part_hatches.get(component.as_str()) == style.as_ref() {
            return Ok(());
        }
        let name = self.component_display(view, component);
        self.change(&words::hatch_name(&name).to_string(), |d| {
            if let Some(x) = d.view_mut(view) {
                match &style {
                    Some(n) => {
                        x.part_hatches.insert(component.0.clone(), n.clone());
                    }
                    None => {
                        x.part_hatches.remove(component.as_str());
                    }
                }
            }
        });
        Ok(())
    }

    /// `annotate.balloon`: the Balloon tool, taking a component's line
    /// selected before it starts, else waiting for one.
    pub fn start_balloon(&mut self) -> Result<(), cad_words::Text> {
        if !self.has_assembly() {
            return Err(words::BALLOONS_NUMBER_AN_ASSEMBLYS_PARTS_THIS.into());
        }
        let first = self.selection.iter().find_map(|s| match s {
            Sel::Edge(v, c) => {
                let (comp, element) = self.curve_component(*v, *c)?;
                let tip = self
                    .view_projections_of(self.source_view(*v))?
                    .curves
                    .get(*c as usize)
                    .map(|cv| halfway(&geom::flatten(&cv.curve, 0.05)))?;
                Some((*v, comp, Some(element), tip))
            }
            _ => None,
        });
        self.selection.clear();
        self.tool = Some(Tool::Balloon { pick: first });
        Ok(())
    }

    /// Whether a view is of an assembly, whose parts balloons number.
    pub(crate) fn of_assembly(&self, v: ViewId) -> bool {
        self.drawing
            .view(v)
            .and_then(|v| self.drawing.model(v.model))
            .is_some_and(|m| !m.components.is_empty())
    }

    /// The view Auto Balloon goes round: the one selected or with a line of
    /// it selected, else the sheet's only one of an assembly.
    fn view_to_balloon(&self) -> Option<ViewId> {
        let picked = self.selection.iter().find_map(|s| match s {
            Sel::View(v) | Sel::Edge(v, _) => Some(*v),
            _ => None,
        });
        if picked.is_some() {
            return picked.filter(|v| self.of_assembly(*v));
        }
        let sheet = self.current_sheet()?;
        let mut all = self
            .drawing
            .views_on(sheet)
            .map(|v| v.id)
            .filter(|v| self.of_assembly(*v));
        let only = all.next()?;
        all.next().is_none().then_some(only)
    }

    /// `annotate.auto_balloon`: balloons round the view selected, or the
    /// sheet's only one; with several and none selected it waits for a click
    /// on one.
    pub fn auto_balloon(&mut self) -> Result<(), cad_words::Text> {
        if !self.has_assembly() {
            return Err(words::BALLOONS_NUMBER_AN_ASSEMBLYS_PARTS_THIS.into());
        }
        match self.view_to_balloon() {
            Some(view) => self.balloon_view(view),
            None => {
                self.start(Tool::AutoBalloon);
                Ok(())
            }
        }
    }

    /// A click while Auto Balloon waits for its view; refused, it waits on.
    pub(crate) fn click_auto_balloon(&mut self, p: P2) {
        let done = match self.view_at(p).filter(|v| self.of_assembly(*v)) {
            Some(view) => self.balloon_view(view),
            None => {
                self.say(words::CLICK_THE_VIEW_TO_BALLOON, false);
                return;
            }
        };
        if let Err(why) = done {
            self.say(why, true);
        }
    }

    /// A balloon round the view for each item of the bill of materials with a
    /// line showing in it and no balloon on its sheet yet, one step.
    fn balloon_view(&mut self, view: ViewId) -> Result<(), cad_words::Text> {
        let info = self
            .layout()
            .views
            .get(&view)
            .cloned()
            .ok_or(cad_words::Text::from(words::CLICK_THE_VIEW_TO_BALLOON))?;
        let v = self
            .drawing
            .view(view)
            .ok_or(cad_words::Text::from(words::CLICK_THE_VIEW_TO_BALLOON))?;
        let components = self
            .drawing
            .model(v.model)
            .map(|m| m.components.clone())
            .unwrap_or_default();
        let items = cad_drawing::bom::items(&components);
        let item = |name: &ObjectName| {
            components
                .iter()
                .position(|c| &c.name == name)
                .map(|i| items[i].clone())
        };
        // what this sheet has numbered of this assembly
        let mut done: Vec<String> = self
            .drawing
            .annotations
            .iter()
            .filter_map(|a| match (&a.kind, a.placement) {
                (AnnKind::Balloon(b), Placement::View(on)) => {
                    let on = self.drawing.view(on)?;
                    (on.sheet == info.sheet && on.model == v.model)
                        .then(|| item(&b.component))
                        .flatten()
                }
                _ => None,
            })
            .collect();
        // a detail shows what is inside its circle
        let circle = match v.kind {
            ViewKind::Detail { center, radius, .. } => Some((center, radius)),
            _ => None,
        };
        /// How many points of an item's lines are looked at: enough to end a
        /// leader near the view's edge, on an assembly of any size.
        const POINTS: usize = 400;
        /// How many of the parts not seen the status bar names.
        const NAMED: usize = 3;
        let projection = self
            .view_projections_of(self.source_view(view))
            .ok_or(cad_words::Text::from(words::CLICK_THE_VIEW_TO_BALLOON))?;
        let mut lines: std::collections::BTreeMap<String, Vec<(usize, f64)>> = Default::default();
        for (k, c) in projection.curves.iter().enumerate() {
            let Some(key) = c.component.as_ref().filter(|_| c.visible).and_then(item) else {
                continue;
            };
            let (a, b) = geom::curve_ends(&c.curve);
            let size = geom::curve_bounds(&c.curve).size();
            let long = geom::dist(a, b).max(size[0]).max(size[1]) * info.xform.scale;
            lines.entry(key).or_default().push((k, long));
        }
        // in the bill's order
        let mut wanted: Vec<(String, Vec<(P2, usize)>)> = vec![];
        let mut unseen: Vec<String> = vec![];
        for (c, key) in components.iter().zip(items.iter().cloned()) {
            if done.contains(&key) {
                continue;
            }
            done.push(key.clone());
            let mut of = lines.remove(&key).unwrap_or_default();
            // its longest lines, where an arrow is not lost in a corner
            of.sort_by(|a, b| b.1.total_cmp(&a.1));
            let least = of.first().map_or(0.0, |x| (x.1 * 0.2).min(5.0));
            of.retain(|x| x.1 >= least);
            of.truncate(POINTS);
            let each = (POINTS / of.len().max(1)).clamp(1, 24);
            let points: Vec<(P2, usize)> = of
                .iter()
                .flat_map(|(k, _)| {
                    let curve = &projection.curves[*k].curve;
                    let line = geom::flatten(curve, 0.05 / info.xform.scale.max(1e-9));
                    (0..each).map(move |i| (along(&line, (i as f64 + 0.5) / each as f64), *k))
                })
                .filter(|(p, _)| circle.is_none_or(|(o, r)| geom::dist(*p, o) < r * 0.95))
                .collect();
            if points.is_empty() {
                // one body of a part by its own name: its part's is every
                // other body's too
                unseen.push(match (&c.body, c.display.rsplit_once('<')) {
                    (Some(_), Some((name, _))) => name.to_owned(),
                    _ => c.label.clone(),
                });
            } else {
                wanted.push((c.name.to_string(), points));
            }
        }
        if wanted.is_empty() {
            return Err(if unseen.is_empty() {
                words::EVERY_PART_HAS_A_BALLOON.into()
            } else {
                words::NO_OTHER_PART_SHOWS_IN_THIS_VIEW.into()
            });
        }
        let format = self.drawing.sheet_format(info.sheet);
        let frame = format.as_ref().map_or(
            Bounds::new([f64::MIN, f64::MIN], [f64::MAX, f64::MAX]),
            |f| f.border,
        );
        let taken: Vec<Bounds> = self
            .layout()
            .views
            .iter()
            .filter(|(k, i)| **k != view && i.sheet == info.sheet)
            .map(|(_, i)| i.bounds)
            .chain(
                self.layout()
                    .annotations
                    .values()
                    .filter(|i| i.sheet == info.sheet)
                    .map(|i| i.bounds),
            )
            .chain(format.map(|f| f.title_block))
            // the views' labels, this one's too, and their section letters
            .chain(
                self.layout()
                    .sheet(info.sheet)
                    .into_iter()
                    .flat_map(|s| &s.items)
                    .filter(|i| {
                        matches!(i, Item::Text(_))
                            && matches!(i.owner(), Owner::Label(_) | Owner::Callout(_))
                    })
                    .map(Item::bounds),
            )
            .filter(|b| !b.is_empty())
            .collect();
        let height = self
            .drawing
            .styles
            .font(cad_drawing::style::role::TEXT)
            .height;
        let on_sheet: Vec<Vec<P2>> = wanted
            .iter()
            .map(|(_, p)| p.iter().map(|(p, _)| info.xform.to_sheet(*p)).collect())
            .collect();
        // a balloon is 3.2 text heights across (`layout`)
        let placed = cad_drawing::balloons::place(
            &on_sheet,
            &info.bounds,
            &frame,
            &taken,
            height * 3.2 + cad_drawing::balloons::BETWEEN,
        );
        let balloons: Vec<Balloon> = placed
            .into_iter()
            .zip(&wanted)
            .zip(&on_sheet)
            .filter_map(|(((tip, at), (_, points)), sheet)| {
                let k = sheet.iter().position(|p| *p == tip)?;
                let curve = &projection.curves[points[k].1];
                Some(info.balloon(
                    // the component whose line it is, of several alike
                    curve.component.clone()?,
                    curve.source.clone(),
                    points[k].0,
                    at,
                ))
            })
            .collect();
        let count = balloons.len();
        let mut made = vec![];
        self.change(words::AUTO_BALLOON.text(), |d| {
            made = balloons
                .into_iter()
                .map(|b| d.add_annotation(Placement::View(view), AnnKind::Balloon(b)))
                .collect();
        });
        self.tool = None;
        self.selection = made.into_iter().map(Sel::Ann).collect();
        if unseen.is_empty() {
            self.say(words::added_count_balloons(&count), false);
        } else if unseen.len() > NAMED {
            let named = unseen[..NAMED].join(cad_words::app::LIST_SEPARATOR.text());
            self.say(
                words::added_count_balloons_many_unseen(
                    &count,
                    &(unseen.len() - NAMED),
                    &named,
                    &unseen.len(),
                ),
                false,
            );
        } else {
            self.say(
                words::added_count_balloons_unseen(
                    &count,
                    &unseen.join(cad_words::app::LIST_SEPARATOR.text()),
                    &unseen.len(),
                ),
                false,
            );
        }
        Ok(())
    }

    /// A click with the Balloon tool: on a component first, then where
    /// its circle goes. The tool stays on for the next.
    pub(crate) fn click_balloon(&mut self, p: P2) {
        let Some(Tool::Balloon { pick }) = self.tool.clone() else {
            return;
        };
        match pick {
            None => {
                let Some((_, m)) = self.model_under_pub(p) else {
                    self.say_pub(words::CLICK_A_COMPONENTS_EDGE_IN_A, false);
                    return;
                };
                let Some(comp) = m.component.clone() else {
                    self.say_pub(words::THAT_IS_NO_COMPONENT_OF_AN, false);
                    return;
                };
                let Some(info) = self.layout().views.get(&m.view) else {
                    return;
                };
                let tip = info.xform.to_view(m.point);
                self.tool = Some(Tool::Balloon {
                    pick: Some((m.view, comp, Some(m.element.clone()), tip)),
                });
            }
            Some((view, comp, element, tip)) => {
                let Some(info) = self.layout().views.get(&view) else {
                    self.tool = Some(Tool::Balloon { pick: None });
                    return;
                };
                let at = self.to_local(info.sheet, p);
                let balloon = info.balloon(comp, element, tip, at);
                let mut made = None;
                self.change(words::BALLOON.text(), |d| {
                    made = Some(d.add_annotation(Placement::View(view), AnnKind::Balloon(balloon)));
                });
                self.tool = Some(Tool::Balloon { pick: None });
                if let Some(a) = made {
                    self.selection = vec![Sel::Ann(a)];
                }
            }
        }
    }

    /// The balloon about to be placed with the pointer at `p`, laid out
    /// as it will be: its sheet and display items.
    pub fn balloon_preview(&self, p: P2) -> Option<(SheetId, Vec<Item>)> {
        let Some(Tool::Balloon {
            pick: Some((view, comp, element, tip)),
        }) = &self.tool
        else {
            return None;
        };
        let info = self.layout().views.get(view)?;
        let at = self.to_local(info.sheet, p);
        let balloon = info.balloon(comp.clone(), element.clone(), *tip, at);
        let (sheet, items, _) =
            self.trial_layout(Placement::View(*view), AnnKind::Balloon(balloon))?;
        Some((sheet, items))
    }

    /// What the Balloon tool says to do next.
    pub fn balloon_step(&self) -> Option<String> {
        let Some(Tool::Balloon { pick }) = &self.tool else {
            return None;
        };
        Some(match pick {
            None => words::CLICK_A_COMPONENTS_EDGE_IN_A_2.text().into(),
            Some((view, comp, ..)) => {
                words::click_where_the_balloon_for_comp(&self.component_display(*view, comp))
                    .to_string()
            }
        })
    }
}

/// A component as a section of an assembly shows it (the view panel's
/// rows).
#[derive(Clone, Debug, PartialEq)]
pub struct SectionPart {
    pub name: ObjectName,
    /// As the tree names it (`Pin<2>`).
    pub display: String,
    /// The section cuts it (else it is left whole).
    pub cut: bool,
    /// Left whole by a section this one is a section of, so whole here.
    pub whole_above: bool,
    /// Its own hatch style, over the view's.
    pub hatch: Option<String>,
}

/// The point halfway along a polyline: where a balloon on a whole edge
/// points.
fn halfway(pts: &[P2]) -> P2 {
    along(pts, 0.5)
}

/// The point a share of the way along a polyline.
fn along(pts: &[P2], share: f64) -> P2 {
    let mut left = geom::polyline_length(pts) * share;
    for w in pts.windows(2) {
        let l = geom::dist(w[0], w[1]);
        if l >= left && l > 0.0 {
            return geom::lerp(w[0], w[1], left / l);
        }
        left -= l;
    }
    pts.last().copied().unwrap_or([0.0, 0.0])
}

#[cfg(test)]
mod tests {
    use crate::drawing_edit::{DrawingEditor, DrawingId, ModelDoc, Sel, Tool};
    use cad_core::ids::{DocId, ObjectName};
    use cad_drawing::geom;
    use cad_drawing::model::{AnnKind, ComponentInfo, Drawing, ViewKind};
    use cad_drawing::standard::{Orientation, Paper, Standard};
    use cad_protocol::methods::drawing::{
        Curve2, EdgeClass, ProjectResult, ProjectedCurve, SectionRegion,
    };
    use std::collections::BTreeMap;

    fn comp(name: &str, part: &str) -> ComponentInfo {
        ComponentInfo {
            name: name.into(),
            part: part.into(),
            label: name.into(),
            display: format!("{name}<1>"),
            properties: Default::default(),
            ..Default::default()
        }
    }

    /// An assembly drawing: one front view, the plate and a pin.
    fn editor() -> (DrawingEditor, cad_drawing::model::ViewId) {
        let mut d = Drawing::new("Hinge Drawing", "k", Standard::Iso);
        let m = d.add_model("Hinge", "Assembly".into());
        let link = d.models.iter_mut().find(|l| l.id == m).unwrap();
        link.assembly = true;
        link.components = vec![comp("Plate", "plate"), comp("Pin", "pin")];
        let s = d.add_sheet(Paper::A3, Orientation::Landscape, None);
        let v = d.add_view(
            s,
            m,
            ViewKind::Model {
                orient: cad_drawing::model::Orient::Front,
            },
            [150.0, 150.0],
        );
        let mut models = BTreeMap::new();
        models.insert(
            m,
            ModelDoc {
                doc: DocId(1),
                object: "Assembly".into(),
                generation: 0,
                missing: false,
            },
        );
        let mut e = DrawingEditor::new(DrawingId(1), d, models, Default::default());
        let line = |a: [f64; 2], b: [f64; 2], c: &str, src: &str| ProjectedCurve {
            curve: Curve2::Line { start: a, end: b },
            visible: true,
            class: EdgeClass::Sharp,
            source: Some(cad_core::ids::ElementName(src.into())),
            component: Some(ObjectName::from(c)),
            edge_on: false,
        };
        let result = ProjectResult {
            hidden_left_out: false,
            revision: "r".into(),
            curves: vec![
                line([0.0, 0.0], [100.0, 0.0], "Plate", "Edge1"),
                line([20.0, 10.0], [20.0, 50.0], "Pin", "Edge2"),
            ],
            points: vec![],
            regions: vec![],
            bends: Vec::new(),
            bounds: [[0.0, 0.0], [100.0, 50.0]],
        };
        let requests = e.take_requests();
        for r in requests {
            if let crate::drawing_edit::Request::Project {
                key, generation, ..
            } = r
            {
                e.on_projected(key, generation, result.clone());
            }
        }
        (e, v)
    }

    #[test]
    fn a_bom_goes_top_right_and_lists_the_parts() {
        let (mut e, _) = editor();
        e.add_bom().unwrap();
        let bom = e
            .drawing
            .annotations
            .iter()
            .find_map(|a| match &a.kind {
                AnnKind::Bom(b) => Some(b.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(bom.at, [410.0, 10.0]);
        let a = e.drawing.annotations[0].id;
        let info = &e.layout().annotations[&a];
        assert_eq!(info.text.as_deref(), Some("2 parts"));
        // its lines' half widths aside, nothing past its corner
        assert!(info.bounds.max[0] <= 410.0 + 0.5);
    }

    /// Put on the frame's foot, a part added to the assembly added its
    /// row under the frame.
    #[test]
    fn a_bom_on_the_foot_of_its_sheet_grows_up() {
        let (mut e, _) = editor();
        e.add_bom().unwrap();
        let a = e.drawing.annotations[0].id;
        let bom = |e: &DrawingEditor| match &e.drawing.annotation(a).unwrap().kind {
            AnnKind::Bom(b) => b.clone(),
            _ => unreachable!(),
        };
        let bounds = |e: &DrawingEditor| e.layout().annotations[&a].bounds;
        let sheet = e.drawing.sheets[0].id;
        e.drawing.sheets[0].template = Some("iso".into());
        e.relayout();
        let border = e.drawing.sheet_format(sheet).unwrap().border;
        assert!(!bom(&e).stands, "at the top it hangs");
        // down to the lower left corner, clear of the title block
        let was = bounds(&e);
        e.move_annotation(a, [border.min[0] - was.min[0], border.max[1] - was.max[1]]);
        e.settle_boms(&[a]);
        e.relayout();
        let put = bounds(&e);
        assert!((put.max[1] - border.max[1]).abs() < 1e-9 && bom(&e).stands);
        let mut more = e.drawing.models[0].components[0].clone();
        more.name = "Bracket".into();
        more.part = "uid-bracket".into();
        e.drawing.models[0].components.push(more);
        e.relayout();
        let grown = bounds(&e);
        assert!((grown.max[1] - put.max[1]).abs() < 1e-9, "its foot stays");
        assert!(grown.min[1] < put.min[1] - 1.0, "the row went in above");
        // back up the sheet it hangs, where it was put
        e.move_annotation(a, [0.0, -100.0]);
        e.settle_boms(&[a]);
        e.relayout();
        assert!(!bom(&e).stands);
        assert!((bounds(&e).min[1] - (grown.min[1] - 100.0)).abs() < 1e-9);
    }

    #[test]
    fn h_hides_a_component_in_its_view_and_on_a_ghost_shows_it() {
        let (mut e, v) = editor();
        e.selection = vec![Sel::Edge(v, 1)];
        assert!(e.hide_parts_of_selection());
        assert_eq!(
            e.drawing.view(v).unwrap().hidden_parts,
            vec![ObjectName::from("Pin")]
        );
        assert_eq!(e.undo_label(), Some("Hide Pin<1>"));
        // the view asks again without the pin, and for its ghosts once on
        let asked: Vec<_> = e.take_requests();
        assert!(asked.iter().any(|r| matches!(r,
            crate::drawing_edit::Request::Project { hide, only, .. }
                if hide == &vec![ObjectName::from("Pin")] && only.is_empty())));
        e.toggle_ghosts(None).unwrap();
        assert!(e.drawing.view(v).unwrap().ghosts);
        let asked: Vec<_> = e.take_requests();
        let ghost = asked
            .into_iter()
            .find_map(|r| match r {
                crate::drawing_edit::Request::Project {
                    key,
                    generation,
                    only,
                    ..
                } if !only.is_empty() => Some((key, generation)),
                _ => None,
            })
            .unwrap();
        let pin_only = ProjectResult {
            hidden_left_out: false,
            revision: "g".into(),
            curves: vec![ProjectedCurve {
                curve: Curve2::Line {
                    start: [20.0, 10.0],
                    end: [20.0, 50.0],
                },
                visible: true,
                class: EdgeClass::Sharp,
                source: Some(cad_core::ids::ElementName("Edge2".into())),
                component: Some("Pin".into()),
                edge_on: false,
            }],
            points: vec![],
            regions: vec![],
            bends: Vec::new(),
            bounds: [[20.0, 10.0], [20.0, 50.0]],
        };
        e.on_projected(ghost.0, ghost.1, pin_only);
        assert_eq!(e.ghost_component(v, 0), Some(ObjectName::from("Pin")));
        e.selection = vec![Sel::Ghost(v, 0)];
        assert!(e.hide_parts_of_selection());
        assert!(e.drawing.view(v).unwrap().hidden_parts.is_empty());
        // nothing of a component picked: H is the hidden lines' key
        e.selection.clear();
        assert!(!e.hide_parts_of_selection());
    }

    /// A section of the assembly's front view, its regions the plate's and
    /// the pin's, and the pin's line in it.
    fn section(
        e: &mut DrawingEditor,
        front: cad_drawing::model::ViewId,
    ) -> cad_drawing::model::ViewId {
        let sheet = e.drawing.view(front).unwrap().sheet;
        let m = e.drawing.view(front).unwrap().model;
        let sec = e.drawing.add_view(
            sheet,
            m,
            ViewKind::Section {
                parent: front,
                a: [-10.0, 30.0],
                b: [110.0, 30.0],
                flip: false,
            },
            [150.0, 60.0],
        );
        let square = |x0: f64, x1: f64| {
            vec![
                Curve2::Line {
                    start: [x0, 0.0],
                    end: [x1, 0.0],
                },
                Curve2::Line {
                    start: [x1, 0.0],
                    end: [x1, 10.0],
                },
                Curve2::Line {
                    start: [x1, 10.0],
                    end: [x0, 10.0],
                },
                Curve2::Line {
                    start: [x0, 10.0],
                    end: [x0, 0.0],
                },
            ]
        };
        let cut = ProjectResult {
            hidden_left_out: false,
            revision: "s".into(),
            curves: vec![ProjectedCurve {
                curve: Curve2::Line {
                    start: [20.0, 0.0],
                    end: [20.0, 10.0],
                },
                visible: true,
                class: EdgeClass::Sharp,
                source: Some(cad_core::ids::ElementName("Edge3".into())),
                component: Some("Pin".into()),
                edge_on: false,
            }],
            points: vec![],
            regions: vec![
                SectionRegion {
                    loops: vec![square(0.0, 15.0)],
                    body: Some("Plate".into()),
                    nth: None,
                },
                SectionRegion {
                    loops: vec![square(15.0, 25.0)],
                    body: Some("Pin".into()),
                    nth: None,
                },
            ],
            bends: vec![],
            bounds: [[0.0, 0.0], [25.0, 10.0]],
        };
        e.pump();
        for r in e.take_requests() {
            if let crate::drawing_edit::Request::Project {
                key,
                generation,
                section: Some(_),
                ..
            } = r
            {
                e.on_projected(key, generation, cut.clone());
            }
        }
        sec
    }

    #[test]
    fn a_section_leaves_a_component_whole_and_hatches_one_its_own_way() {
        let (mut e, front) = editor();
        let sec = section(&mut e, front);
        let parts = e.section_parts(sec);
        assert_eq!(
            parts
                .iter()
                .map(|p| (p.display.as_str(), p.cut))
                .collect::<Vec<_>>(),
            vec![("Plate<1>", true), ("Pin<1>", true)]
        );
        // the pin's line picked: left whole, the section asked for again
        e.selection = vec![Sel::Edge(sec, 0)];
        e.exclude_selection_from_section().unwrap();
        assert_eq!(e.undo_label(), Some("Exclude Pin<1> from Section"));
        assert_eq!(
            e.drawing.view(sec).unwrap().uncut_parts,
            vec![ObjectName::from("Pin")]
        );
        let asked = e.take_requests();
        assert!(asked.iter().any(|r| matches!(r,
            crate::drawing_edit::Request::Project { section: Some(s), .. }
                if s.uncut == vec![ObjectName::from("Pin")])));
        // a section of it leaves the pin whole too, and will not cut it
        let sheet = e.drawing.view(sec).unwrap().sheet;
        let m = e.drawing.view(sec).unwrap().model;
        let sub = e.drawing.add_view(
            sheet,
            m,
            ViewKind::Section {
                parent: sec,
                a: [5.0, -5.0],
                b: [5.0, 15.0],
                flip: false,
            },
            [300.0, 60.0],
        );
        assert_eq!(
            e.drawing.section_cut(sub).unwrap().uncut,
            vec![ObjectName::from("Pin")]
        );
        assert!(e.set_part_cut(sub, &ObjectName::from("Pin"), true).is_err());
        // cut again from its row
        e.set_part_cut(sec, &ObjectName::from("Pin"), true).unwrap();
        assert!(e.drawing.view(sec).unwrap().uncut_parts.is_empty());
        // the plate in a hatch of its own; the pin keeps the view's, turned
        // by its place in the assembly
        let mine = e
            .drawing
            .styles
            .add(cad_drawing::style::StyleKind::Hatch, None, None);
        e.set_part_hatch(sec, &ObjectName::from("Plate"), Some(mine.clone()))
            .unwrap();
        assert_eq!(
            e.section_parts(sec)[0].hatch.as_deref(),
            Some(mine.as_str())
        );
        assert!(
            e.set_part_hatch(sec, &ObjectName::from("Plate"), Some("Nothing".into()))
                .is_err()
        );
        // deleting the style takes the component back to the view's
        e.drawing
            .clear_style(cad_drawing::style::StyleKind::Hatch, &mine);
        assert!(e.drawing.view(sec).unwrap().part_hatches.is_empty());
    }

    #[test]
    fn a_component_hatches_alike_in_every_section_by_its_place_in_the_assembly() {
        let (mut e, front) = editor();
        let sec = section(&mut e, front);
        // the assembly's order, not the order the regions came in: the pin
        // (second) turned by the alternate angle wherever it is first
        let angle_of = |e: &DrawingEditor| -> Vec<f64> {
            e.layout()
                .sheets
                .iter()
                .flat_map(|sh| &sh.items)
                .filter_map(|it| match it {
                    cad_drawing::display::Item::Stroke(s)
                        if s.owner == cad_drawing::display::Owner::View(sec)
                            && s.ink == cad_drawing::display::Ink::Thin
                            && s.points.len() == 2 =>
                    {
                        let [a, b] = [s.points[0], s.points[1]];
                        Some(((b[1] - a[1]).atan2(b[0] - a[0]).to_degrees() + 360.0) % 180.0)
                    }
                    _ => None,
                })
                .collect()
        };
        let before = angle_of(&e);
        assert!(
            before
                .iter()
                .any(|a| (a - 45.0).abs() < 1.0 || (a - 135.0).abs() < 1.0)
        );
        let link = e.drawing.models.iter_mut().find(|l| l.assembly).unwrap();
        link.components.reverse();
        e.relayout();
        let after = angle_of(&e);
        assert_ne!(before, after, "the hatch follows the assembly's order");
    }

    #[test]
    #[ignore = "draft: an assembly's lines are dimensioned through their components; this changes at its hardening"]
    fn dimensions_do_not_attach_to_an_assemblys_lines_yet() {
        let (mut e, v) = editor();
        let info = e.layout().views[&v].clone();
        let s = e.drawing.sheets[0].id;
        let on_pin = e.to_canvas(s, info.xform.to_sheet([20.0, 30.0]));
        e.start_dimension(crate::drawing_edit::DimMode::Smart);
        e.click(on_pin, false, 1);
        assert!(matches!(&e.tool, Some(Tool::Dimension { picks, .. }) if picks.is_empty()));
        assert!(
            e.messages
                .iter()
                .any(|(m, error)| *error && m.contains("assembly"))
        );
    }

    #[test]
    fn a_balloon_takes_a_component_then_a_place_and_says_its_number() {
        let (mut e, v) = editor();
        e.selection = vec![Sel::Edge(v, 1)];
        e.start_balloon().unwrap();
        assert!(matches!(&e.tool, Some(Tool::Balloon { pick: Some(_) })));
        let info = e.layout().views[&v].clone();
        let at = info.xform.to_sheet([60.0, 80.0]);
        let s = e.drawing.sheets[0].id;
        e.click_balloon(e.to_canvas(s, at));
        let a = e
            .drawing
            .annotations
            .iter()
            .find(|a| matches!(a.kind, AnnKind::Balloon(_)))
            .unwrap()
            .id;
        assert_eq!(e.layout().annotations[&a].text.as_deref(), Some("2"));
        assert!(!e.layout().annotations[&a].lost);
        // its leader points at the middle of the pin's edge
        let tip = e.layout().annotations[&a].leaders[0].0;
        assert!(
            geom::dist(tip, info.xform.to_sheet([20.0, 30.0])) < 1e-6,
            "{tip:?}"
        );
        // the tool stays on, waiting for the next
        assert!(matches!(&e.tool, Some(Tool::Balloon { pick: None })));
        // a component the assembly lost: its balloon dangles
        if let Some(l) = e.drawing.models.first_mut() {
            l.components.retain(|c| c.name.0 != "Pin");
        }
        e.relayout();
        assert!(e.layout().annotations[&a].lost);
    }
}
