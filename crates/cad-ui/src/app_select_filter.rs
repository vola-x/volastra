//! The selection filter (selection modes): what a click, the hover and a box
//! take, points, edges, faces and bodies, any of them together. A filter on
//! what the view already finds, not a picker of its own: the model's set
//! narrowed by it (`OpenDocument::view_takes`, `Picks::filtered`), the
//! Curves' editor's likewise (`Editor::filter`). A face stands for its body
//! while Bodies is on and Faces is not: clicked, it selects the body as its
//! Outliner row does (`select_body`), hovered, it lights the body whole as a
//! tool taking bodies does. The tree is not filtered. The session's, per
//! part, never the file's.
//!
//! The same everywhere a click selects (Features mode and Freeform now): a part's model, a running
//! tool's boxes (narrowed to it, never widened: `Picks::narrowed`), a sketch and a 3D sketch
//! (next), an assembly, a face standing for its component under Bodies
//! (`face_stands_for_component`). Each place has its kinds (`filter_place`): the filter set is
//! narrowed to them (`Filter::within`), every kind the place has where that leaves none, and a kind
//! the place has none of is greyed in the pane and its key refused. Where it applies, its pane
//! shows and its keys work, one rule (`select_filter_applies`). Reference geometry goes with the
//! kind it looks like, a plane with Faces, an axis with Edges, a point or the origin with Points
//! (`Picks::filtered`, the one table).
//!
//! A sketch has every kind too:
//! its points and curves (`Editor::filter`), and the model's faces, bodies and
//! groups, to project or to make an Intersection Curve of, picked as the model
//! picks them (`app_sketch_picks`). It opens taking its points and curves, as
//! it always did, so a click beside a curve does not take the face behind it;
//! the model's kinds come on when the filter is set to them there
//! (`Editor::filter_set`), and faces while Project Geometry waits
//! (`sketch_usual`). The switches lit are always what a click takes.
//!
//! The selection changed to another kind (Alt and the
//! filter's number): each face, edge or vertex selected becomes those of the
//! kind it touches on its body (the engine's `shape.related`), or its body
//! whole; in an assembly its component's, or the component whole, a
//! component whole its every element of the kind; in a sketch its curves'
//! points or its points' curves (`Editor::selection_to`); what is no body's
//! element stays where the filter takes it as that kind and goes otherwise
//! (`change_selection_to`). The filter is not changed.
//! A child module of `app_state`.

use super::*;
use cad_protocol::methods::shape as psh;
use cad_tools::{Filter, FilterKind};
use cad_words::ui::app_select_filter as words;

/// The command that takes only `kind` (1 to 4), and the one turning it on
/// or off beside the others (Shift with it).
pub fn commands_of(kind: FilterKind) -> (&'static str, &'static str) {
    match kind {
        FilterKind::Points => ("selection.points_only", "selection.toggle_points"),
        FilterKind::Edges => ("selection.edges_only", "selection.toggle_edges"),
        FilterKind::Faces => ("selection.faces_only", "selection.toggle_faces"),
        FilterKind::Bodies => ("selection.bodies_only", "selection.toggle_bodies"),
    }
}

/// The command that changes the selection to `kind` (Alt with its number).
pub fn to_command_of(kind: FilterKind) -> &'static str {
    match kind {
        FilterKind::Points => "selection.to_points",
        FilterKind::Edges => "selection.to_edges",
        FilterKind::Faces => "selection.to_faces",
        FilterKind::Bodies => "selection.to_bodies",
    }
}

/// The kinds a relation or a dimension relates in a sketch, and those a sketch
/// takes until its filter is set to others: its points and
/// curves, and in a 3D sketch the faces it holds curves to.
pub fn sketch_place(space: bool) -> Filter {
    Filter {
        points: true,
        edges: true,
        faces: space,
        ..Filter::NONE
    }
}

/// What a sketch's editor picks by (`Editor::filter`) where the filter in
/// effect is `f`: `Filter::ALL` where that takes every kind the sketch has of
/// its own, so the sketch picks as it always did; Bodies, of which it has none,
/// where it takes none of them (Faces, Bodies or Groups alone).
pub fn sketch_filter(f: Filter, space: bool) -> Filter {
    let own = sketch_place(space);
    if f.covers(own) {
        Filter::ALL
    } else if FilterKind::ALL.into_iter().any(|k| f.of(k) && own.of(k)) {
        f
    } else {
        Filter::only(FilterKind::Bodies)
    }
}

/// The sentence a kind's key says where nothing there is of that kind (points
/// while Intersection Curve waits): one whole sentence a kind.
pub fn unable_here(kind: FilterKind) -> cad_words::Msg {
    match kind {
        FilterKind::Points => words::UNABLE_TO_SELECT_POINTS_HERE,
        FilterKind::Edges => words::UNABLE_TO_SELECT_EDGES_HERE,
        FilterKind::Faces => words::UNABLE_TO_SELECT_FACES_HERE,
        FilterKind::Bodies => words::UNABLE_TO_SELECT_BODIES_HERE,
    }
}

/// The kind a body's element is: a vertex Points, an edge Edges, a face
/// Faces.
fn kind_of_element(element: &ElementName) -> Option<FilterKind> {
    Some(match element.parse()?.0 {
        ElementKind::Vertex => FilterKind::Points,
        ElementKind::Edge => FilterKind::Edges,
        ElementKind::Face => FilterKind::Faces,
    })
}

/// The kind of element a filter kind is: Points a vertex, Edges an edge,
/// Faces a face; Bodies none.
fn element_kind_of(kind: FilterKind) -> Option<ElementKind> {
    Some(match kind {
        FilterKind::Points => ElementKind::Vertex,
        FilterKind::Edges => ElementKind::Edge,
        FilterKind::Faces => ElementKind::Face,
        FilterKind::Bodies => return None,
    })
}

/// The engine's relation that changes elements to `kind`.
fn relation_to(kind: FilterKind) -> Option<psh::Relation> {
    Some(match kind {
        FilterKind::Points => psh::Relation::Vertices,
        FilterKind::Edges => psh::Relation::Edges,
        FilterKind::Faces => psh::Relation::Faces,
        FilterKind::Bodies => return None,
    })
}

impl OpenDocument {
    /// The selection filter's kinds where a click selects now, each on that
    /// the place has anything of (the filter works the same everywhere a
    /// click selects): a part's model, an algorithmic part's too, every kind
    /// and groups; a running tool, the kinds its boxes taking clicks take
    /// (`FeatureTool::kinds`); a sketch, every kind (`sketch_kinds`); an
    /// assembly, every kind, Bodies its components, or a component pattern's
    /// box's (`assembly_place`). `None` where the filter does not apply:
    /// while a sketch's plane is chosen, which only a plane or a flat face
    /// can be.
    pub fn filter_place(&self) -> Option<Filter> {
        match self.mode {
            Mode::Picking { .. } => None,
            Mode::Sketch(_) => Some(self.sketch_kinds()),
            Mode::Model => Some(match (&self.feature_tool, &self.state.assembly) {
                (Some(t), None) => t.kinds(),
                (_, Some(_)) => self.assembly_place(),
                // Freeform's Curves with a relation or a tool armed: as a
                // 3D sketch, the pointer going to them
                (None, None) if self.curves_armed() => sketch_place(true),
                (None, None) => Filter::EVERY,
            }),
        }
    }

    /// The kinds a click in the open sketch can take now:
    /// every kind and groups, its own points and curves and the model's faces
    /// and bodies; the elements and bodies Project Geometry projects while it
    /// waits, the faces and bodies Intersection Curve crosses, and what a
    /// relation or a dimension relates while one is armed (`sketch_place`).
    fn sketch_kinds(&self) -> Filter {
        use crate::sketch_edit::EditMode;
        match self.editor.as_ref().map(|e| (&e.mode, e.space.is_some())) {
            Some((EditMode::Relation { .. } | EditMode::Dimension { .. }, space)) => {
                sketch_place(space)
            }
            Some((EditMode::Intersect { .. }, _)) => Filter {
                faces: true,
                bodies: true,
                ..Filter::NONE
            },
            Some((EditMode::Project, _)) => Filter::ALL,
            _ => Filter::EVERY,
        }
    }

    /// The kinds the open sketch takes until its filter is set to another
    /// (`Editor::filter_set`): its own (`sketch_place`), and a face too for
    /// Project Geometry, all of its edges. `None` once it is set, or where
    /// every kind the place has is taken (Intersection Curve).
    fn sketch_usual(&self) -> Option<Filter> {
        use crate::sketch_edit::EditMode;
        let e = self
            .editor
            .as_ref()
            .filter(|e| matches!(self.mode, Mode::Sketch(_)) && !e.filter_set)?;
        match e.mode {
            EditMode::Select => Some(sketch_place(e.space.is_some())),
            EditMode::Project => Some(sketch_place(true)),
            _ => None,
        }
    }

    /// Whether the selection filter applies: the one rule for the filter in
    /// effect (`filter_in_effect`), its pane
    /// (`part_panels::free_select_pane_shows`) and its keys
    /// (`When::SelectFilter`), where there is a place to filter
    /// (`filter_place`).
    pub fn select_filter_applies(&self) -> bool {
        self.filter_place().is_some()
    }

    /// Whether the filter takes `item` as `kind`, as `Picks::filtered` takes
    /// it in the view: a sketch's point as a point, its curve as an edge, its
    /// region as a face, a sketch whole as an edge or a point, a body whole as
    /// a body; a plane as a face, an axis as an edge, a reference point or the
    /// origin as a point.
    /// Whether the filter takes `item` as no kind at all (a feature's row):
    /// no filter leaves it out, and no change of kind changes it.
    fn of_no_kind(&self, item: &SelectionItem) -> bool {
        FilterKind::ALL.into_iter().all(|k| !self.taken_as(item, k))
    }

    fn taken_as(&self, item: &SelectionItem, kind: FilterKind) -> bool {
        match &item.element {
            // a sketch's region (`RegionN`), its point (`StartN`, `EndN`),
            // its curve (`GeoN`)
            Some(e) if e.as_str().starts_with("Region") => kind == FilterKind::Faces,
            Some(e) if cad_protocol::sketch::GeoRef::of_element(e).is_some() => {
                kind == FilterKind::Points
            }
            Some(e) if e.as_str().starts_with("Geo") => kind == FilterKind::Edges,
            Some(e) => kind_of_element(e) == Some(kind),
            None if self.body_by_name(&item.object).is_some() => kind == FilterKind::Bodies,
            None if self.is_sketch(&item.object) => {
                matches!(kind, FilterKind::Edges | FilterKind::Points)
            }
            None => {
                let Some(part) = self.state.part.as_ref() else {
                    return false;
                };
                let o = &item.object;
                match kind {
                    FilterKind::Faces => part.planes.iter().any(|p| &p.name == o),
                    FilterKind::Edges => part.axes.iter().any(|a| &a.name == o),
                    FilterKind::Points => part.points.iter().any(|p| &p.name == o),
                    FilterKind::Bodies => false,
                }
            }
        }
    }

    /// The body a face of the view stands for under the selection filter
    /// (Bodies on, Faces off; no tool running, a sketch open or not), else
    /// `None`: the face is itself, or nothing.
    pub fn face_stands_for_body(
        &self,
        object: &ObjectName,
        element: &ElementName,
    ) -> Option<ObjectName> {
        if self.feature_tool.is_some() || matches!(self.mode, Mode::Picking { .. }) {
            return None;
        }
        let taken = self
            .view_takes()
            .check(&self.model_element(object, element)?);
        matches!(taken, Ok(cad_tools::Taken::Body))
            .then(|| self.body_of_face(object, element).cloned())
            .flatten()
    }

    /// The component a face of an assembly's view stands for under the
    /// selection filter (Bodies on, Faces off), as a face stands for its
    /// body in a part: clicked, it selects the component
    /// whole as its row does, and the Mate tool takes it whole; hovered, it
    /// lights whole. `None` outside an assembly's model, or where the face
    /// is itself.
    pub fn face_stands_for_component(
        &self,
        object: &ObjectName,
        element: &ElementName,
    ) -> Option<ObjectName> {
        let a = self.state.assembly.as_ref()?;
        if !matches!(self.mode, Mode::Model) || a.component(object).is_none() {
            return None;
        }
        let taken = self
            .view_takes()
            .check(&self.model_element(object, element)?);
        matches!(taken, Ok(cad_tools::Taken::Body)).then(|| object.clone())
    }

    /// The kinds an assembly's clicks take now: a component pattern's box
    /// taking clicks, those its set takes (its direction's edges and faces,
    /// its components'), as a part's tool's boxes; else every kind, Bodies
    /// its components, the Mate tool's too, whose box takes every kind.
    fn assembly_place(&self) -> Filter {
        let pattern = self.assembly.as_ref().and_then(|v| v.pattern.as_ref());
        pattern
            .and_then(|t| t.contract().inputs.get(t.active))
            .map_or(Filter::ALL, |i| i.set.kinds())
    }

    /// The filter in effect: the one set narrowed to the place's kinds,
    /// every kind the place has where that leaves none (`Filter::within`:
    /// no place is left taking nothing), where it applies
    /// (`select_filter_applies`); elsewhere every kind. `select_filter`
    /// keeps what was set, for every place.
    pub fn filter_in_effect(&self) -> Filter {
        match self.filter_place() {
            Some(here) => self
                .select_filter
                .within(self.sketch_usual().unwrap_or(here)),
            None => Filter::ALL,
        }
    }

    /// The filter in effect in the part's model, whatever runs now: what a
    /// selection made there was made under (a face standing for its body
    /// with Bodies alone).
    pub fn model_filter(&self) -> Filter {
        self.select_filter.within(Filter::EVERY)
    }

    /// What the open sketch's editor picks by (`Editor::filter`): the
    /// filter in effect, or `Filter::ALL` where it takes every kind the
    /// sketch has, so the sketch picks as it always did; the Curves' in
    /// Freeform, the model's filter in effect.
    pub fn editor_filter(&self) -> Filter {
        if self.curves_session.is_some() {
            return self.filter_in_effect();
        }
        match self.mode {
            Mode::Sketch(_) => sketch_filter(
                self.filter_in_effect(),
                self.editor.as_ref().is_some_and(|e| e.space.is_some()),
            ),
            _ => Filter::ALL,
        }
    }

    /// The open sketch's editor picking by the filter in effect as its mode
    /// now has it (`editor_filter`): Project Geometry takes faces where
    /// selecting does not.
    pub(super) fn follow_filter(&mut self) {
        if !matches!(self.mode, Mode::Sketch(_)) {
            return;
        }
        let filter = self.editor_filter();
        if let Some(e) = self.editor.as_mut() {
            e.filter = filter;
        }
    }

    /// The filter set, the open sketch's or the Curves' editor following it.
    /// A gesture starts anew after it: the same gesture
    /// again on what it took would widen, where under another filter its
    /// first level takes another kind (⌘ on an edge: the body's edges with
    /// Edges alone, its faces with every kind).
    fn set_select_filter(&mut self, f: Filter) {
        self.select_filter = f;
        self.gestures.forget();
        let filter = self.editor_filter();
        if let Some(e) = self.editor.as_mut() {
            if e.filter != filter {
                e.hover = None;
            }
            e.filter = filter;
            e.gestures.forget();
        }
    }
}

impl AppState {
    /// Why a click at (`x`, `y`) of a `w` x `h` view took nothing, where the
    /// selection filter left out what is there: said, as a filter set a while
    /// ago looks like a model that no longer answers.
    pub(crate) fn left_out(&self, x: f64, y: f64, w: f64, h: f64) -> Option<cad_words::Text> {
        let d = self.active()?;
        let every = match (&d.feature_tool, &d.state.assembly) {
            _ if d.filter_in_effect() == d.filter_place()? => return None,
            (Some(t), _) => t.view_takes_in(Filter::EVERY),
            (_, Some(_)) => crate::picks::Picks::ASSEMBLY,
            _ if matches!(d.mode, Mode::Model) => crate::picks::Picks::MODEL,
            _ => return None,
        };
        let item = match self.model_pick_in(every, x, y, w, h)? {
            ModelPick::Element(object, element) => SelectionItem {
                object,
                element: Some(element),
            },
            ModelPick::Object(object) => SelectionItem {
                object,
                element: None,
            },
        };
        let kind = FilterKind::ALL
            .into_iter()
            .find(|k| d.taken_as(&item, *k))?;
        let key = self.key_label("selection.every_kind");
        Some(match (kind, &key) {
            (FilterKind::Points, Some(k)) => words::points_are_off_k(k).into(),
            (FilterKind::Edges, Some(k)) => words::edges_are_off_k(k).into(),
            (FilterKind::Faces, Some(k)) => words::faces_are_off_k(k).into(),
            (FilterKind::Bodies, Some(k)) => words::bodies_are_off_k(k).into(),
            (FilterKind::Points, None) => words::POINTS_ARE_OFF.into(),
            (FilterKind::Edges, None) => words::EDGES_ARE_OFF.into(),
            (FilterKind::Faces, None) => words::FACES_ARE_OFF.into(),
            (FilterKind::Bodies, None) => words::BODIES_ARE_OFF.into(),
        })
    }

    /// The selection filter's commands; `None` for any other.
    pub(super) fn select_filter_command(
        &mut self,
        id: &str,
    ) -> Option<Result<(), cad_words::Text>> {
        if let Some(kind) = FilterKind::ALL
            .into_iter()
            .find(|k| to_command_of(*k) == id)
        {
            return Some(self.change_selection_to(kind));
        }
        let kind = FilterKind::ALL.into_iter().find_map(|k| {
            let (only, toggle) = commands_of(k);
            (id == only)
                .then_some((k, false))
                .or((id == toggle).then_some((k, true)))
        });
        // what changes is the filter in effect here, as the pane shows it: the kinds this place has as it now has them,
        // the others as they were set, for the places that have them; a
        // kind this place has none of is refused, as its switch is greyed
        let d = self.active()?;
        let here = d.filter_place().unwrap_or(Filter::EVERY);
        let set = d.select_filter;
        let now = d.filter_in_effect();
        // a sketch taking its usual kinds (`sketch_usual`): one of them
        // changed, the others stay as they were set, for the model; any other
        // turned on is the filter set, and what a click takes from then on
        let usual = d.sketch_usual();
        let groups = matches!(id, "selection.groups_only" | "selection.toggle_groups");
        let theirs = usual.filter(|u| kind.is_some_and(|(k, _)| u.of(k)));
        let place = theirs.unwrap_or(here);
        let sets = usual.is_some() && theirs.is_none();
        if let Some((k, _)) = kind
            && !here.of(k)
        {
            return Some(Err(unable_here(k).into()));
        }
        if groups && !here.groups {
            return Some(Err(words::UNABLE_TO_SELECT_GROUPS_HERE.into()));
        }
        let want = match (id, kind) {
            ("selection.every_kind", _) => Filter::ALL,
            // groups: alone, or beside the kinds on
            ("selection.groups_only", _) => Filter::GROUPS,
            ("selection.toggle_groups", _) => match now.toggled_groups() {
                Some(f) => set.changed_within(place, f),
                None => {
                    return Some(Err(words::TURN_ON_ANOTHER_SELECTION_FILTER.into()));
                }
            },
            (_, Some((k, false))) => Filter::only(k),
            (_, Some((k, true))) => match now.toggled(k) {
                Some(f) => set.changed_within(place, f),
                None => {
                    return Some(Err(words::TURN_ON_ANOTHER_SELECTION_FILTER.into()));
                }
            },
            _ => return None,
        };
        let d = self.active_mut()?;
        if sets && let Some(e) = d.editor.as_mut() {
            e.filter_set = true;
        }
        d.set_select_filter(want);
        d.hover_element = None;
        d.tool_hover = None;
        d.group_hover = None;
        // found again where the pointer rests, if it is in the view
        self.hover_stale = true;
        Some(Ok(()))
    }

    /// The selection changed to `kind`: each face, edge or
    /// vertex of a body selected becomes those of `kind` it touches on its
    /// body (a face its edges or vertices, an edge its faces or ends, a
    /// vertex its edges or faces), or for Bodies its body whole, as its
    /// Outliner row selects it; what is no body's element stays where the
    /// filter takes it as `kind` (`taken_as`: a sketch's curve as an edge,
    /// a plane as a face) and goes otherwise, but what is of no kind of the
    /// filter's (a feature's row) stays: it has nothing to change to, and
    /// dropped, a feature selected in the tree came to nothing selected,
    /// silently. The engine's answer comes off the
    /// UI thread (`shape.related`, a job per change) and replaces the
    /// selection only if it is still what was changed; an engine that cannot
    /// say (the mock) leaves those elements as they were.
    fn change_selection_to(&mut self, kind: FilterKind) -> Result<(), cad_words::Text> {
        let Some(d) = self.active() else {
            return Ok(());
        };
        // a running tool's boxes hold its picks; the selection waits
        if d.feature_tool.is_some() || self.mate_tool().is_some() || self.pattern_tool().is_some() {
            return Err(FINISH_FIRST.into());
        }
        // a sketch's own selection: its curves' points,
        // its points' curves; what it picked of the model as in the model
        // (below), the model's edges and vertices among the
        // sketch's own picks too where the kind is no sketch's
        if matches!(d.mode, Mode::Sketch(_)) {
            let Some(d) = self.active_mut() else {
                return Ok(());
            };
            let Some(e) = d.editor.as_mut() else {
                return Ok(());
            };
            let model =
                |e: &crate::sketch_edit::Editor| (d.selection.items.iter()).any(|i| !lit_for(e, i));
            if matches!(kind, FilterKind::Faces | FilterKind::Bodies) {
                if d.selection.items.is_empty() {
                    return Err(match e.selection.is_empty() {
                        true => words::SELECT_SOMETHING_TO_CHANGE.into(),
                        false => words::THE_SKETCH_S_CURVES_AND_POINTS_HAVE.into(),
                    });
                }
                e.selection.clear();
                e.seen.clear();
            } else {
                let picked = model(e);
                if e.selection.is_empty() && !picked {
                    return Err(words::SELECT_SOMETHING_TO_CHANGE.into());
                }
                e.selection_to(kind);
                self.after_sketch_input();
                if !picked {
                    return Ok(());
                }
            }
        }
        let Some(d) = self.active() else {
            return Ok(());
        };
        let at = d.selection.items.clone();
        if at.is_empty() {
            return Err(words::SELECT_SOMETHING_TO_CHANGE.into());
        }
        // what stays, in order, and what the engine changes, by object
        let mut kept: Vec<SelectionItem> = vec![];
        let mut ask: Vec<(ObjectName, Vec<ElementName>)> = vec![];
        let mut bodies: Vec<ObjectName> = vec![];
        for item in &at {
            // what only lights the open sketch's own pick stays its light
            if d.editor.as_ref().is_some_and(|e| lit_for(e, item)) {
                kept.push(item.clone());
                continue;
            }
            // an assembly's component: whole for Bodies,
            // else its elements of the kind, those of an element selected
            // as the engine relates them on its part
            if let Some(a) = d.state.assembly.as_ref()
                && a.component(&item.object).is_some()
            {
                let of = |e: ElementName| SelectionItem {
                    object: item.object.clone(),
                    element: Some(e),
                };
                match (&item.element, element_kind_of(kind)) {
                    (_, None) => kept.push(SelectionItem {
                        object: item.object.clone(),
                        element: None,
                    }),
                    (None, Some(k)) => {
                        kept.extend(d.component_elements(&item.object, k).into_iter().map(of))
                    }
                    (Some(e), _) if kind_of_element(e) == Some(kind) => kept.push(item.clone()),
                    (Some(e), _) => match ask.iter_mut().find(|(o, _)| *o == item.object) {
                        Some((_, elements)) => elements.push(e.clone()),
                        None => ask.push((item.object.clone(), vec![e.clone()])),
                    },
                }
                continue;
            }
            let body = item
                .element
                .as_ref()
                .and_then(|e| Some((e, d.body_of_element(&item.object, e)?)));
            match (body, kind) {
                (Some((_, body)), FilterKind::Bodies) => {
                    if !bodies.contains(body) {
                        bodies.push(body.clone());
                    }
                }
                (Some((e, _)), _) if kind_of_element(e) == Some(kind) => kept.push(item.clone()),
                (Some((e, _)), _) => match ask.iter_mut().find(|(o, _)| *o == item.object) {
                    Some((_, elements)) => elements.push(e.clone()),
                    None => ask.push((item.object.clone(), vec![e.clone()])),
                },
                (None, _) if d.taken_as(item, kind) || d.of_no_kind(item) => {
                    kept.push(item.clone())
                }
                (None, _) => {}
            }
        }
        for body in &bodies {
            let faces: Vec<SelectionItem> = d
                .faces_of_body(body)
                .map(|(object, element)| SelectionItem {
                    object: object.clone(),
                    element: Some(element.clone()),
                })
                .collect();
            kept.extend(faces);
        }
        let doc = d.id;
        let Some(relation) = relation_to(kind).filter(|_| !ask.is_empty()) else {
            self.selection_as(doc, at, kept);
            return Ok(());
        };
        self.worker
            .submit_as(crate::busy::Task::Background, move |k| {
                let mut items = kept;
                for (object, elements) in ask {
                    let params = psh::RelatedParams {
                        doc,
                        object: object.clone(),
                        elements: elements.clone(),
                        relation,
                        beside: None,
                    };
                    let answer = block(k.shape_related(params))
                        .map(|r| r.elements)
                        .unwrap_or(elements);
                    items.extend(answer.into_iter().map(|e| SelectionItem {
                        object: object.clone(),
                        element: Some(e),
                    }));
                }
                KernelReply::SelectionAs { doc, at, items }
            });
        Ok(())
    }

    /// The selection replaced by `items`, each once, if it is still `at`:
    /// what a change to another kind came to (`change_selection_to`).
    pub(crate) fn selection_as(
        &mut self,
        doc: DocId,
        at: Vec<SelectionItem>,
        items: Vec<SelectionItem>,
    ) {
        let Some(d) = self.active_mut().filter(|d| d.id == doc) else {
            return;
        };
        if d.selection.items != at {
            return;
        }
        let mut seen: HashSet<SelectionItem> = HashSet::new();
        d.selection.items = items
            .into_iter()
            .filter(|i| seen.insert(i.clone()))
            .collect();
        d.selection.anchor = None;
        d.selection.anchor_body = false;
        d.why = None;
        if d.is_free() {
            self.curves_follow_selection();
        }
        self.measure_selection(doc);
        self.ask_element_ids(doc);
    }

    /// A body selected whole, as its Outliner row selects it: all its faces
    /// shown in the view (the body itself where the mock kernel shows no
    /// shapes); with `extend`, added to the selection, or taken out of it
    /// when it all is already.
    pub(crate) fn select_body(
        &mut self,
        body: ObjectName,
        extend: bool,
    ) -> Result<(), cad_words::Text> {
        let solids = self.kernel_solids;
        let Some(d) = self.active_mut() else {
            return Ok(());
        };
        let faces: Vec<SelectionItem> = d
            .faces_of_body(&body)
            .map(|(object, element)| SelectionItem {
                object: object.clone(),
                element: Some(element.clone()),
            })
            .collect();
        // the mock kernel shows no shapes: the body itself, so its row selects and X deletes it
        let faces = match faces.is_empty() {
            true if !solids && d.body_by_name(&body).is_some() => {
                vec![SelectionItem {
                    object: body.clone(),
                    element: None,
                }]
            }
            true => return Err(words::THAT_BODY_IS_NOT_SHOWN.into()),
            false => faces,
        };
        d.why = None;
        // Shift or ⌘: added to what is selected, or taken out of
        // it when it all is already; asked of sets, as a body of
        // hundreds of faces onto a selection of thousands was a
        // search of the selection per face
        if extend {
            let had: HashSet<&SelectionItem> = d.selection.items.iter().collect();
            if faces.iter().all(|f| had.contains(f)) {
                let theirs: HashSet<&SelectionItem> = faces.iter().collect();
                d.selection.items.retain(|i| !theirs.contains(i));
            } else {
                let new: Vec<SelectionItem> =
                    faces.into_iter().filter(|f| !had.contains(f)).collect();
                d.selection.items.extend(new);
            }
        } else {
            d.selection.items = faces;
        }
        // where a Shift-click's range of bodies starts
        d.selection.anchor = Some(body);
        d.selection.anchor_body = true;
        Ok(())
    }

    /// A Shift-click on a body's row in the Outliner: every
    /// body listed from the last one clicked to it, their faces in place of
    /// what was selected, the anchor where it was; a plain click where the
    /// last row clicked was not a body listed there. A hidden body in the
    /// span has no faces shown and is left out.
    /// Shift-click on a row inside a group: every row inside
    /// a group from the last one clicked alone or with ⌘ to this one, each
    /// as its click selects it (a body all its faces, as its row lights), the
    /// first kept for the next. With that row no longer selected, a click.
    pub(crate) fn select_member_range(&mut self, to: SelectionItem) -> Result<(), cad_words::Text> {
        let rows: Vec<(SelectionItem, bool)> = crate::feature_tree::outliner_rows(self)
            .into_iter()
            .filter(|r| r.member)
            .filter_map(|r| {
                let item = SelectionItem {
                    object: r.object?,
                    element: r.element,
                };
                Some((item, r.selected))
            })
            .collect();
        let solids = self.kernel_solids;
        let Some(d) = self.active_mut() else {
            return Ok(());
        };
        // the list's brain: from a row still selected
        let order: Vec<SelectionItem> = rows.iter().map(|(i, _)| i.clone()).collect();
        let selected: Vec<SelectionItem> = rows
            .iter()
            .filter(|(_, on)| *on)
            .map(|(i, _)| i.clone())
            .collect();
        let picked = cad_core::rows::pick(
            &order,
            &selected,
            d.pane.member_anchor.as_ref(),
            &to,
            cad_core::rows::Click::Range,
        );
        if picked.rows.len() == 1 && picked.anchor.as_ref() == Some(&to) {
            // no row to range from: this one alone, ranged from next
            d.why = None;
            d.selection.clear();
        }
        d.pane.member_anchor = picked.anchor;
        let span: Vec<(SelectionItem, bool)> =
            picked.rows.into_iter().map(|i| (i, false)).collect();
        self.select_member_items(&span, solids)
    }

    /// Rows inside a group selected, in place of the selection, each as its
    /// click selects it: one pass, a set of what is taken.
    fn select_member_items(
        &mut self,
        rows: &[(SelectionItem, bool)],
        solids: bool,
    ) -> Result<(), cad_words::Text> {
        let Some(d) = self.active_mut() else {
            return Ok(());
        };
        let mut seen: HashSet<SelectionItem> = HashSet::new();
        let mut items = Vec::new();
        for (item, _) in rows {
            let body = item.element.is_none() && d.body_by_name(&item.object).is_some();
            let before = items.len();
            if body {
                for (object, element) in d.faces_of_body(&item.object) {
                    let face = SelectionItem {
                        object: object.clone(),
                        element: Some(element.clone()),
                    };
                    if seen.insert(face.clone()) {
                        items.push(face);
                    }
                }
            }
            // anything else, and a body the mock kernel shows no faces of
            if (!body || (items.len() == before && !solids)) && seen.insert(item.clone()) {
                items.push(item.clone());
            }
        }
        d.why = None;
        d.selection.items = items;
        let doc = d.id;
        self.curves_follow_selection();
        self.measure_selection(doc);
        Ok(())
    }

    pub(crate) fn select_body_range(&mut self, body: ObjectName) -> Result<(), cad_words::Text> {
        let rows: Vec<(ObjectName, bool)> = crate::feature_tree::outliner_rows(self)
            .into_iter()
            .filter(|r| r.body && r.group.is_none() && !r.member)
            .filter_map(|r| Some((r.object?, r.selected)))
            .collect();
        let solids = self.kernel_solids;
        let Some(d) = self.active_mut() else {
            return Ok(());
        };
        // the list's brain: from a body still selected, the
        // last one clicked alone or with ⌘; else a plain click
        let order: Vec<ObjectName> = rows.iter().map(|(b, _)| b.clone()).collect();
        let selected: Vec<ObjectName> = rows
            .iter()
            .filter(|(_, on)| *on)
            .map(|(b, _)| b.clone())
            .collect();
        let anchor = d
            .selection
            .anchor
            .clone()
            .filter(|_| d.selection.anchor_body);
        let picked = cad_core::rows::pick(
            &order,
            &selected,
            anchor.as_ref(),
            &body,
            cad_core::rows::Click::Range,
        );
        if picked.rows.len() == 1 && picked.anchor.as_ref() == Some(&body) {
            return self.select_body(body, false);
        }
        let span = picked.rows;
        // one pass, a set of what is taken: a range over hundreds of
        // bodies stays within a click's budget
        let mut seen: HashSet<SelectionItem> = HashSet::new();
        let mut items = Vec::new();
        for b in &span {
            let before = items.len();
            for (object, element) in d.faces_of_body(b) {
                let item = SelectionItem {
                    object: object.clone(),
                    element: Some(element.clone()),
                };
                if seen.insert(item.clone()) {
                    items.push(item);
                }
            }
            // the mock kernel shows no shapes: the body itself (as above)
            if items.len() == before && !solids && d.body_by_name(b).is_some() {
                items.push(SelectionItem {
                    object: b.clone(),
                    element: None,
                });
            }
        }
        d.why = None;
        d.selection.items = items;
        Ok(())
    }
}
