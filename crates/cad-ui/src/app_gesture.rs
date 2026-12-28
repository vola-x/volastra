//! The selection grammar in a part's model: a click in the view selects what the gesture its keys
//! make takes (`cad_tools::gesture`, the one table), in Features mode and in Freeform alike, with
//! no tool running, and in an assembly's model, ⌘ taking a component whole (the grammar works the
//! same everywhere a click selects). The view says the gesture, whether Shift adds, the click count
//! and the face beside an edge (`selection.set`'s `gesture`, `extend`, `clicks`, `beside`); here
//! each level's set is worked out, the app's own (a body's faces, the faces a feature made, a
//! sketch's curves) at once and the engine's (`shape.related`: runs, rims, loops, smooth faces,
//! alike) in one job off the UI thread, which passes over the levels that take nothing more as it
//! goes. While keys are held over the view, the hover lights what the click would take
//! (`gesture_hover`): the same walk read without making it (`gesture::would_take`), the engine's
//! levels asked one at a time off the UI thread and kept until the shape is built again
//! (`OpenDocument::gesture_cache`), which the click reads too, so the two never disagree. In a
//! running tool, a gesture takes its set into the box clicks go into (`box_gesture`): the first
//! level only, for a box never widens; what the box does not hold goes in, and a set it holds whole
//! comes out. A child module of `app_state`.

use super::*;
use cad_protocol::methods::shape as psh;
use cad_protocol::sketch::GeoId;
use cad_tools::gesture::{self, Keys, Place, Press, Start, Takes, Thing, Walked};

/// An engine level of an element, as the cache keeps its answer: the
/// element, the level and the face beside an edge (a loop's side).
pub(crate) type GestureKey = (ObjectName, ElementName, Takes, Option<ElementName>);

/// The cache's key for level `takes` of `on`, `beside` an edge.
fn key_of(on: &SelectionItem, takes: Takes, beside: &Option<ElementName>) -> Option<GestureKey> {
    Some((
        on.object.clone(),
        on.element.clone()?,
        takes,
        beside.clone().filter(|_| takes == Takes::FaceLoop),
    ))
}

/// The engine's answer for level `takes` of `on`: what it takes, or
/// nothing where the engine cannot say (the mock).
fn ask_level(
    k: &KernelClient,
    doc: DocId,
    on: &SelectionItem,
    takes: Takes,
    beside: &Option<ElementName>,
) -> Vec<SelectionItem> {
    let (Some(relation), Some(element)) = (relation_of(takes), on.element.clone()) else {
        return vec![];
    };
    let params = psh::RelatedParams {
        doc,
        object: on.object.clone(),
        elements: vec![element],
        relation,
        beside: beside.clone().filter(|_| takes == Takes::FaceLoop),
    };
    block(k.shape_related(params))
        .map(|r| {
            r.elements
                .into_iter()
                .map(|e| SelectionItem {
                    object: on.object.clone(),
                    element: Some(e),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The engine's relation for a level it works out.
fn relation_of(takes: Takes) -> Option<psh::Relation> {
    Some(match takes {
        Takes::EdgeRun => psh::Relation::Run,
        Takes::Rim => psh::Relation::Rim,
        Takes::FaceLoop => psh::Relation::Loop,
        Takes::SmoothFaces => psh::Relation::Smooth,
        Takes::AlikeEdges | Takes::AlikeFaces => psh::Relation::Alike,
        _ => return None,
    })
}

/// A click's arguments on `item`, as the view sends them: an element of an
/// object, or the object whole (a sketch); the view's, so the selection
/// filter in effect narrows what a box takes of it.
fn args_of(item: &SelectionItem) -> Value {
    match &item.element {
        Some(e) => serde_json::json!({
            "object": item.object.as_str(),
            "element": e.as_str(),
            "view": true,
        }),
        None => serde_json::json!({ "object": item.object.as_str(), "view": true }),
    }
}

/// The running tool's contract, to change what its boxes hold.
fn box_contract(s: &mut AppState) -> Option<&mut crate::tool_model::OnContract> {
    s.active_mut()
        .and_then(|d| d.feature_tool.as_mut())
        .and_then(|t| t.contract.as_mut())
}

/// A gesture's set as a box takes it: the one clicked where the engine
/// could say nothing (the mock), and the one clicked always in it, first.
fn box_entries(on: &SelectionItem, mut set: Vec<SelectionItem>) -> Vec<SelectionItem> {
    if set.is_empty() {
        return vec![on.clone()];
    }
    if set.iter().all(|i| i.element.is_some()) && !set.contains(on) {
        set.insert(0, on.clone());
    }
    set
}

impl OpenDocument {
    /// What a model item is, as the grammar tells things apart: a face, an
    /// edge or a vertex of a body, a sketch's curve (`Geo`) or point
    /// (`Start`, `End`), or something whole (a plane, a sketch).
    pub fn gesture_thing(&self, item: &SelectionItem) -> Thing {
        let Some(element) = item.element.as_ref() else {
            return Thing::Other;
        };
        if is_sketch_element(element) {
            return match element.as_str().starts_with("Geo") {
                true => Thing::Curve,
                false => Thing::Point,
            };
        }
        match element.parse() {
            Some((ElementKind::Face, _)) => Thing::Face,
            Some((ElementKind::Edge, _)) => Thing::Edge,
            Some((ElementKind::Vertex, _)) => Thing::Vertex,
            None => Thing::Other,
        }
    }

    /// What level `takes` of `on` holds where it is known now: the app's own
    /// levels, and the engine's it has answered (`gesture_cache`); `None`
    /// for an engine level not answered yet.
    pub fn gesture_known(
        &self,
        takes: Takes,
        on: &SelectionItem,
        beside: &Option<ElementName>,
    ) -> Option<Vec<SelectionItem>> {
        if !takes.engine() {
            return self.gesture_set(takes, on);
        }
        self.gesture_cache.get(&key_of(on, takes, beside)?).cloned()
    }

    /// What a gesture's first level takes of `on` for a tool's box, where it is known now: a body's elements of the
    /// kind clicked (a box takes what it takes, never by the selection
    /// filter), a sketch whole (a box of curves takes its curves, a box of
    /// sketches the sketch), else as the selection's levels; `None` only for
    /// an engine level not answered yet. A body not known is no set (the one
    /// clicked), never a level to ask the engine for: asked, its empty answer
    /// asked again at once, the hover asked for it without end.
    pub(crate) fn box_set(&self, takes: Takes, on: &SelectionItem) -> Option<Vec<SelectionItem>> {
        match takes {
            Takes::Body => Some(
                on.element
                    .as_ref()
                    .and_then(|e| Some((e.parse()?.0, self.body_of_element(&on.object, e)?)))
                    .map(|(kind, body)| {
                        self.elements_of_body(&on.object, body, kind)
                            .into_iter()
                            .map(|e| SelectionItem {
                                object: on.object.clone(),
                                element: Some(e),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            ),
            Takes::Sketch => Some(vec![SelectionItem {
                object: on.object.clone(),
                element: None,
            }]),
            _ => self.gesture_known(takes, on, &None),
        }
    }

    /// How many picks the running tool holds, in every box.
    fn tool_picks(&self) -> usize {
        self.feature_tool
            .as_ref()
            .and_then(|t| t.contract.as_ref())
            .map(|c| c.tool.inputs.iter().map(|i| c.inputs.of(i.id).len()).sum())
            .unwrap_or(0)
    }

    /// Items to light for `items`: a sketch whole as its curves.
    fn lit_items(&self, items: Vec<SelectionItem>) -> Vec<SelectionItem> {
        let mut out = vec![];
        for item in items {
            match (&item.element, self.sketches.get(&item.object)) {
                (None, Some((state, _))) => out.extend(
                    state
                        .geometry
                        .iter()
                        .filter(|g| {
                            !g.construction
                                && !matches!(
                                    g.geometry,
                                    cad_protocol::sketch::Geometry::Point { .. }
                                )
                        })
                        .map(|g| SelectionItem {
                            object: item.object.clone(),
                            element: Some(ElementName(format!("Geo{}", g.id.0))),
                        }),
                ),
                _ => out.push(item),
            }
        }
        out
    }

    /// Whether a gesture in the view applies now: a part's model or an
    /// assembly's, no tool running: neither a feature's
    /// nor the Mate's or a component pattern's, nothing going in; and in an
    /// open sketch, on the model's faces it picks, its own
    /// curves' gestures being its editor's.
    fn gestures_apply(&self) -> bool {
        (matches!(self.mode, Mode::Model) || self.sketch_picks_model())
            && self.feature_tool.is_none()
            && self
                .assembly
                .as_ref()
                .is_none_or(|v| v.mate.is_none() && v.pattern.is_none() && v.placing.is_none())
    }

    /// What ⌘ takes of a component's face, edge or vertex in an assembly: the component whole, as its row selects it, where
    /// the selection filter takes bodies; else its every element of the kind
    /// clicked, as a part's body's where the filter takes no bodies (a
    /// gesture never takes a kind the filter leaves out).
    fn component_set(&self, on: &SelectionItem) -> Vec<SelectionItem> {
        let kind = on.element.as_ref().and_then(|e| e.parse()).map(|(k, _)| k);
        let whole = SelectionItem {
            object: on.object.clone(),
            element: None,
        };
        let Some(kind) = kind.filter(|_| !self.filter_in_effect().bodies) else {
            return vec![whole];
        };
        self.component_elements(&on.object, kind)
            .into_iter()
            .map(|e| SelectionItem {
                object: on.object.clone(),
                element: Some(e),
            })
            .collect()
    }

    /// Every face, edge or vertex of an assembly's component, as its mesh
    /// numbers them; none where its mesh is not here yet.
    pub(crate) fn component_elements(
        &self,
        component: &ObjectName,
        kind: ElementKind,
    ) -> Vec<ElementName> {
        let (Some(a), Some(v)) = (self.state.assembly.as_ref(), self.assembly.as_ref()) else {
            return vec![];
        };
        let Some(shape) = a
            .component(component)
            .and_then(|c| v.meshes.get(&crate::assembly_edit::mesh_key(c)))
        else {
            return vec![];
        };
        let r = &shape.result;
        match kind {
            ElementKind::Face => r.faces.iter().map(|f| f.element.clone()).collect(),
            ElementKind::Edge => r.edges.iter().map(|e| e.element.clone()).collect(),
            ElementKind::Vertex => (1..=r.vertex_count)
                .map(|i| ElementName::new(ElementKind::Vertex, i))
                .collect(),
        }
    }

    /// What level `takes` of `on` holds, where the app knows it (every level
    /// but the engine's, [`Takes::engine`], which are `None`).
    pub fn gesture_set(&self, takes: Takes, on: &SelectionItem) -> Option<Vec<SelectionItem>> {
        if takes.engine() {
            return None;
        }
        let element = on.element.as_ref();
        let item = |(object, element): &(ObjectName, ElementName)| SelectionItem {
            object: object.clone(),
            element: Some(element.clone()),
        };
        Some(match takes {
            Takes::Itself => vec![on.clone()],
            // in an assembly, its component
            Takes::Body if self.state.assembly.is_some() => self.component_set(on),
            // a body selected is all its faces, as its Outliner row selects
            // it; where the selection filter takes no faces or bodies, all
            // its elements of the kind clicked (a gesture never takes a kind
            // the filter leaves out)
            Takes::Body => {
                let Some(body) = element.and_then(|e| self.body_of_element(&on.object, e)) else {
                    return Some(vec![]);
                };
                let filter = self.filter_in_effect();
                let kind = element.and_then(|e| e.parse()).map(|(k, _)| k);
                match kind {
                    Some(ElementKind::Edge | ElementKind::Vertex)
                        if !filter.faces && !filter.bodies =>
                    {
                        let kind = kind.unwrap_or(ElementKind::Edge);
                        self.elements_of_body(&on.object, body, kind)
                            .into_iter()
                            .map(|e| SelectionItem {
                                object: on.object.clone(),
                                element: Some(e),
                            })
                            .collect()
                    }
                    _ => self.faces_of_body(body).map(item).collect(),
                }
            }
            Takes::FeatureFaces => element
                .and_then(|e| self.maker_of(&on.object, e))
                .map(|m| {
                    self.faces_made_by(m)
                        .filter(|(o, _)| *o == on.object)
                        .map(item)
                        .collect()
                })
                .unwrap_or_default(),
            Takes::Sketch => vec![SelectionItem {
                object: on.object.clone(),
                element: None,
            }],
            Takes::CurvesToFork | Takes::CurvesJoined | Takes::AlikeCurves => {
                self.sketch_curves_set(takes, on)
            }
            _ => vec![],
        })
    }

    /// Every element of `kind` of `body` on `object`, by the engine's counts
    /// of each body's (`body_elements`: a body's elements are numbered on
    /// from the bodies before it); none where the counts are not known.
    pub fn elements_of_body(
        &self,
        object: &ObjectName,
        body: &ObjectName,
        kind: ElementKind,
    ) -> Vec<ElementName> {
        let Some(counts) = self.body_elements.get(object) else {
            return vec![];
        };
        let mut before = 0;
        for b in counts {
            let n = match kind {
                ElementKind::Face => b.faces,
                ElementKind::Edge => b.edges,
                ElementKind::Vertex => b.vertices,
            };
            if b.body.as_ref() == Some(body) {
                return (before + 1..=before + n)
                    .map(|i| ElementName::new(kind, i))
                    .collect();
            }
            before += n;
        }
        vec![]
    }

    /// A shown sketch's curves a level takes of curve `on` (`Geo<n>`): a
    /// sketch's own by its geometry, a 3D sketch's and the Curves' where
    /// they are in space (construction left out, and the Curves' hidden).
    fn sketch_curves_set(&self, takes: Takes, on: &SelectionItem) -> Vec<SelectionItem> {
        let Some(geo) = on
            .element
            .as_ref()
            .and_then(|e| e.as_str().strip_prefix("Geo"))
            .and_then(|d| d.parse::<i32>().ok())
        else {
            return vec![];
        };
        let Some((state, _)) = self.sketches.get(&on.object) else {
            return vec![];
        };
        let item = |g: i64| SelectionItem {
            object: on.object.clone(),
            element: Some(ElementName(format!("Geo{g}"))),
        };
        if let Some(space) = state.space.as_deref() {
            let Ok(start) = usize::try_from(geo) else {
                return vec![];
            };
            let curves = self.free_curves() == Some(&on.object);
            let takes_curve = |i: usize| {
                state.geometry.get(i).is_some_and(|g| !g.construction)
                    && !(curves && self.curve_hidden(GeoId(i as i32)))
            };
            let run = match takes {
                Takes::CurvesToFork => cad_sketch::select::space_run(
                    &space.geometry,
                    start,
                    cad_sketch::select::SpaceRun::ToFork,
                    takes_curve,
                ),
                Takes::CurvesJoined => cad_sketch::select::space_run(
                    &space.geometry,
                    start,
                    cad_sketch::select::SpaceRun::Joined,
                    takes_curve,
                ),
                _ => cad_sketch::select::space_alike(&space.geometry, start, takes_curve),
            };
            return run.into_iter().map(|i| item(i as i64)).collect();
        }
        let model = cad_sketch::SketchModel::new(state.clone());
        let ids = match takes {
            Takes::CurvesToFork => cad_sketch::select::run(&model, GeoId(geo)),
            Takes::CurvesJoined => cad_sketch::select::chain(&model, GeoId(geo)),
            _ => cad_sketch::select::alike(&model, GeoId(geo)),
        };
        ids.into_iter().map(|g| item(i64::from(g.0))).collect()
    }
}

impl AppState {
    /// `selection.set`'s gesture, where it applies (`gestures_apply`): a
    /// view's click on an element of a part's or an assembly's model, no
    /// tool running; Shift (`extend`) adds.
    pub(super) fn gesture_of(
        &self,
        args: &Value,
        object: &Option<ObjectName>,
        element: &Option<ElementName>,
    ) -> Option<(SelectionItem, Press)> {
        let gesture = gesture::Gesture::parse(args.get("gesture")?.as_str()?)?;
        let d = self.active()?;
        if !d.gestures_apply() {
            return None;
        }
        let on = SelectionItem {
            object: object.clone()?,
            element: Some(element.clone()?),
        };
        let adds = args.get("extend").and_then(Value::as_bool).unwrap_or(false);
        Some((on, Press { gesture, adds }))
    }

    /// A click's gesture on `on` (click `clicks` of a quick run of them):
    /// the selection after it, at once where the app knows every level it may
    /// reach, else when the engine has answered (`gesture_took`).
    pub(super) fn gesture_select(
        &mut self,
        on: SelectionItem,
        press: Press,
        clicks: usize,
        beside: Option<ElementName>,
    ) {
        let Some(d) = self.active_mut() else { return };
        d.why = None;
        let thing = d.gesture_thing(&on);
        // a double-click acts on what its first click found
        let now = d.selection.items.clone();
        if let Some(prior) = d.gestures.begin(clicks, &on, &now) {
            d.selection.items = prior;
        }
        let at = d.selection.items.clone();
        let start = d.gestures.start(press, Place::Model, &on, &at);
        let levels = gesture::levels(thing, press.gesture);
        let from = match start {
            Start::First => 0,
            Start::Past(level) => level + 1,
        };
        let doc = d.id;
        let beside = beside.filter(|_| thing == Thing::Edge);
        // every level it may reach known (the app's, the engine's answered
        // for the hover): at once
        if let Walked::Took(..) | Walked::Past = gesture::walk_known(levels, start, &on, &at, |t| {
            d.gesture_known(t, &on, &beside)
        }) {
            let took = gesture::walk(levels, start, &on, &at, |t| {
                d.gesture_known(t, &on, &beside).unwrap_or_default()
            });
            self.gesture_took(doc, at, press, took);
            return;
        }
        // what is known now, for the job to read in turn
        let known: Vec<(Takes, Vec<SelectionItem>)> = levels
            .iter()
            .skip(from)
            .filter_map(|t| Some((*t, d.gesture_known(*t, &on, &beside)?)))
            .collect();
        self.worker
            .submit_as(crate::busy::Task::Background, move |k| {
                let mut learned = vec![];
                let took = gesture::walk(levels, start, &on, &at, |t| {
                    if let Some((_, set)) = known.iter().find(|(k, _)| *k == t) {
                        return set.clone();
                    }
                    // an engine that cannot say (the mock) takes nothing here:
                    // the walk passes the level, and from the first takes the
                    // one clicked
                    let set = ask_level(k, doc, &on, t, &beside);
                    if let Some(key) = key_of(&on, t, &beside) {
                        learned.push((key, set.clone()));
                    }
                    set
                });
                KernelReply::GestureTook {
                    doc,
                    at,
                    press,
                    took,
                    learned,
                }
            });
    }

    /// The engine's answers, kept for the hover and the next click; the
    /// hover's set worked out again where one was waited for.
    pub(crate) fn gesture_learned(
        &mut self,
        doc: DocId,
        learned: Vec<(GestureKey, Vec<SelectionItem>)>,
    ) {
        let Some(d) = self.doc_mut(doc) else { return };
        for (key, set) in learned {
            d.gesture_asked.remove(&key);
            d.gesture_cache.insert(key, set);
        }
        self.box_hover_for = None;
        self.refresh_hover_set();
    }

    /// [`Self::gesture_hover`] from where the pointer is: the face beside
    /// an edge found only while a gesture that may take a loop is held.
    pub fn gesture_hover_at(&mut self, keys: Keys, x: f64, y: f64, w: f64, h: f64) -> bool {
        let edge = self.active().and_then(|d| {
            let (object, element) = d.hover_element.as_ref()?;
            matches!(element.parse(), Some((ElementKind::Edge, _))).then(|| object.clone())
        });
        let beside = match edge {
            Some(object) if gesture::press(keys).gesture == gesture::Gesture::Chain => self
                .face_under(x, y, w, h)
                .filter(|(o, _)| *o == object)
                .map(|(_, face)| face),
            _ => None,
        };
        self.gesture_hover(keys, beside)
    }

    /// The keys held over the view and the face beside the edge under the
    /// pointer, as the view says them as the pointer moves or a key is
    /// pressed or let go: the hover's gesture set worked
    /// out again. Whether what is lit changed.
    pub fn gesture_hover(&mut self, keys: Keys, beside: Option<ElementName>) -> bool {
        self.held_keys = keys;
        self.hover_beside = beside;
        self.refresh_hover_set()
    }

    /// What a click with the keys held would take of the hover, lit as the
    /// hover is: nothing with no key but Shift, over nothing, or where a
    /// gesture does not apply; an engine level not answered yet asked for,
    /// once, and nothing lit until it comes. Whether what is lit changed.
    pub(crate) fn refresh_hover_set(&mut self) -> bool {
        if self
            .active()
            .and_then(|d| d.feature_tool.as_ref())
            .is_some_and(|t| t.contract.is_some())
        {
            return self.refresh_box_hover();
        }
        let keys = self.held_keys;
        let beside = self.hover_beside.clone();
        let Some(d) = self.active_mut() else {
            return false;
        };
        let press = gesture::press(keys);
        let hover = d.hover_element.clone();
        let mut ask = None;
        let set = match &hover {
            Some((object, element))
                if press.gesture != gesture::Gesture::One && d.gestures_apply() =>
            {
                let on = SelectionItem {
                    object: object.clone(),
                    element: Some(element.clone()),
                };
                let thing = d.gesture_thing(&on);
                let beside = beside.filter(|_| thing == Thing::Edge);
                let walked = gesture::would_take(
                    &d.gestures,
                    press,
                    Place::Model,
                    thing,
                    &on,
                    &d.selection.items,
                    |t| d.gesture_known(t, &on, &beside),
                );
                match walked {
                    Walked::Took(_, set) => set,
                    Walked::Past => vec![],
                    Walked::Unknown(takes) => {
                        // only the engine's levels are asked: an app's level
                        // asked would be answered empty and asked again
                        ask = key_of(&on, takes, &beside)
                            .filter(|_| takes.engine())
                            .map(|key| (on, takes, beside, key));
                        vec![]
                    }
                }
            }
            _ => vec![],
        };
        let changed = d.hover_set != set || d.hover_set_for != hover;
        d.hover_set = set;
        d.hover_set_for = hover;
        if let Some((on, takes, beside, key)) = ask
            && d.gesture_asked.insert(key.clone())
        {
            let doc = d.id;
            self.worker
                .submit_as(crate::busy::Task::Background, move |k| {
                    let set = ask_level(k, doc, &on, takes, &beside);
                    KernelReply::GestureLevel { doc, key, set }
                });
        }
        changed
    }

    /// What a gesture took, put into the selection as Shift says
    /// (`gesture::apply`) and kept for the same gesture again. Dropped where
    /// the selection changed since it was asked (another click came first), or
    /// a tool started; nothing more to take leaves the selection as it is.
    pub(crate) fn gesture_took(
        &mut self,
        doc: DocId,
        at: Vec<SelectionItem>,
        press: Press,
        took: Option<(usize, Vec<SelectionItem>)>,
    ) {
        let Some(d) = self
            .active_mut()
            .filter(|d| d.id == doc && d.feature_tool.is_none())
        else {
            return;
        };
        if d.selection.items != at {
            return;
        }
        let Some((level, set)) = took else { return };
        let next = gesture::apply(&at, &set, press.adds);
        if !press.adds {
            d.selection.quiet.clear();
        }
        d.selection.items = next;
        d.selection.anchor = None;
        d.selection.anchor_body = false;
        d.gestures.took(press.gesture, level, set);
        if d.is_free() {
            self.curves_follow_selection();
        }
        self.measure_selection(doc);
        self.ask_element_ids(doc);
        // the keys still held: the hover lights what the same click takes now
        self.refresh_hover_set();
    }

    /// The element a click with a gesture in a running tool is on, and the
    /// gesture's first level, where it takes more than the one thing
    /// (`selection.set`'s `gesture`, as the view sends it) and the box the
    /// one clicked goes into takes more than one pick: a box of one
    /// (Revolve's axis) takes the one clicked, whatever the keys.
    fn box_press(&mut self, args: &Value) -> Option<(SelectionItem, Takes)> {
        let gesture = gesture::Gesture::parse(args.get("gesture")?.as_str()?)?;
        if gesture == gesture::Gesture::One {
            return None;
        }
        let on = SelectionItem {
            object: ObjectName::from(args.get("object")?.as_str()?),
            element: Some(ElementName(args.get("element")?.as_str()?.to_owned())),
        };
        let d = self.active()?;
        let takes = *gesture::levels(d.gesture_thing(&on), gesture).first()?;
        if takes == Takes::Itself {
            return None;
        }
        let Clicked::Toggled { input, .. } = self.click_would(&args_of(&on)) else {
            return None;
        };
        let d = self.active()?;
        let t = d.feature_tool.as_ref()?;
        let c = t.contract.as_ref()?;
        let o = crate::tool_bind::options_of(t);
        let many = c.tool.input(&o, input)?.count.most() != Some(1);
        many.then_some((on, takes))
    }

    /// A click with a gesture in a running tool on its contract: the set the gesture's first level stands for, into
    /// the box clicks go into (`take_set`), the app's own at once, the
    /// engine's from what it said before or asked off the UI thread. `false`
    /// where it is an ordinary click: one thing, or a box of one.
    pub(super) fn box_gesture(&mut self, args: &Value) -> bool {
        let Some((on, takes)) = self.box_press(args) else {
            return false;
        };
        let Some(d) = self.active() else {
            return false;
        };
        match d.box_set(takes, &on) {
            Some(set) => self.take_set(&on, set),
            None if !takes.engine() => self.take_set(&on, vec![]),
            None => {
                let doc = d.id;
                let Some(key) = key_of(&on, takes, &None) else {
                    return false;
                };
                self.worker
                    .submit_as(crate::busy::Task::Background, move |k| {
                        let set = ask_level(k, doc, &on, takes, &None);
                        KernelReply::BoxSet { doc, on, key, set }
                    });
            }
        }
        true
    }

    /// What a gesture's set does in the box a click on `on` goes into, asked
    /// of each entry as a click would be, nothing changed
    /// (`click_would`): the entries it would put in and those the box holds
    /// already, each pick once (the faces of a body a box takes whole, one
    /// body; a curve of the Curves joined to others, once).
    fn box_would(
        &mut self,
        on: &SelectionItem,
        set: &[SelectionItem],
    ) -> (Vec<SelectionItem>, Vec<SelectionItem>) {
        use crate::tool_model::Toggled;
        let into = match self.click_would(&args_of(on)) {
            Clicked::Toggled { input, .. } => input,
            _ => return (vec![], vec![]),
        };
        let set: Vec<SelectionItem> = match self.active() {
            Some(d) => set
                .iter()
                .map(|i| SelectionItem {
                    object: i.object.clone(),
                    element: i.element.as_ref().map(|e| d.joined_as_one(&i.object, e)),
                })
                .collect(),
            None => return (vec![], vec![]),
        };
        let (mut ins, mut outs, mut seen) = (vec![], vec![], vec![]);
        for item in set {
            match self.click_would(&args_of(&item)) {
                Clicked::Toggled {
                    input,
                    toggled,
                    pick,
                } if input == into && !seen.contains(&pick.at) => {
                    seen.push(pick.at);
                    match toggled {
                        Toggled::In => ins.push(item),
                        Toggled::Out => outs.push(item),
                        _ => {}
                    }
                }
                Clicked::Curves => ins.push(item),
                _ => {}
            }
        }
        (ins, outs)
    }

    /// A gesture's set into the box a click on `on` goes into: what the box does not hold goes in, after what it
    /// holds; where it holds all of it, all of it comes out. A gesture in a
    /// box never widens. The tool builds once, when all of it is in, and the
    /// box's rows read as one curve where the set's touch, for the first
    /// put in is the row the rest join to while they go in.
    pub(crate) fn take_set(&mut self, on: &SelectionItem, set: Vec<SelectionItem>) {
        let set = box_entries(on, set);
        let (ins, outs) = self.box_would(on, &set);
        let (items, adding) = match ins.is_empty() {
            true => (outs, false),
            false => (ins, true),
        };
        let Some(before) = box_contract(self).map(|c| c.selected.clone()) else {
            return;
        };
        let mut first = before.is_some();
        self.held_edits = Some(false);
        for item in items {
            let clicked = self.contract_click(&args_of(&item), false);
            if adding
                && !first
                && let Clicked::Toggled {
                    input,
                    toggled: crate::tool_model::Toggled::In,
                    pick,
                } = clicked
                && let Some(c) = box_contract(self)
            {
                c.selected = Some((input, pick.at));
                first = true;
            }
        }
        // what was selected before, as it was
        if before.is_none()
            && let Some(c) = box_contract(self)
        {
            c.selected = None;
        }
        if self.held_edits.take() == Some(true) {
            self.flush_feature();
        }
        self.box_hover_for = None;
        self.refresh_hover_set();
    }

    /// The hover's set while a tool on its contract runs:
    /// what a click with the keys held would put into the box clicks go into,
    /// or take out of it, as `take_set` would; an engine level asked once.
    /// Worked out again only when the hover, the keys or the tool's picks
    /// change, for each entry is asked as a click would be.
    fn refresh_box_hover(&mut self) -> bool {
        let press = gesture::press(self.held_keys);
        let Some(d) = self.active() else {
            return false;
        };
        let hover = d.hover_element.clone();
        let memo = (hover.clone(), press, d.tool_picks());
        if self.box_hover_for.as_ref() == Some(&memo) {
            return false;
        }
        self.box_hover_for = Some(memo);
        let mut ask = None;
        let set = match &hover {
            Some((object, element)) if press.gesture != gesture::Gesture::One => {
                let args = serde_json::json!({
                    "object": object.as_str(),
                    "element": element.as_str(),
                    "gesture": press.gesture.id(),
                });
                match self.box_press(&args) {
                    Some((on, takes)) => match self.active().and_then(|d| d.box_set(takes, &on)) {
                        Some(set) => {
                            let set = box_entries(&on, set);
                            let (ins, outs) = self.box_would(&on, &set);
                            let lit = if ins.is_empty() { outs } else { ins };
                            self.active().map(|d| d.lit_items(lit)).unwrap_or_default()
                        }
                        None => {
                            ask = key_of(&on, takes, &None)
                                .filter(|_| takes.engine())
                                .map(|key| (on, takes, key));
                            vec![]
                        }
                    },
                    None => vec![],
                }
            }
            _ => vec![],
        };
        let Some(d) = self.active_mut() else {
            return false;
        };
        let changed = d.hover_set != set || d.hover_set_for != hover;
        d.hover_set = set;
        d.hover_set_for = hover;
        if let Some((on, takes, key)) = ask
            && d.gesture_asked.insert(key.clone())
        {
            let doc = d.id;
            self.worker
                .submit_as(crate::busy::Task::Background, move |k| {
                    let set = ask_level(k, doc, &on, takes, &None);
                    KernelReply::GestureLevel { doc, key, set }
                });
        }
        changed
    }
}
