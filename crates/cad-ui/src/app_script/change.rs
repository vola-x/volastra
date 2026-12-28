//! What a script changes in a part, run on the engine: sketches and features
//! made, changed, deleted and moved. Each is one step of the part's Undo,
//! all of it or none: a feature that does not build is taken back, its
//! reason answered (`model.change`, the one command).
//!
//! A pick is said by name (a feature's, a plane's, a body's: what the user
//! sees), by an element's number, or by what to find ("the edges along Z",
//! [`cad_script::elements`]), looked for in the part as the engine has
//! it at that moment.

use super::*;
use cad_core::expr;
use cad_kernel::{KernelClient, KernelError};
use cad_protocol::methods::doc::RecomputeFailure;
use cad_protocol::methods::feature::{OptValue, PickRef, ToolCall};
use cad_protocol::methods::shape::{MeasureParams, ShapePart, TessellateParams};
use cad_protocol::sketch::{
    ConstraintKind, GeoId, GeoRef, SketchOp, SketchState, SpacePlane, SpaceShape,
};
use cad_script::elements::{Candidate, Find, Found, Kind};
use cad_script::sketch::{Drawing, defined, describe, pending_control, poles_of, value};
use cad_sketch::space::Lens;
use cad_tools::{OptKind, Options, ParamKind, Tool};
use serde_json::Map;
use std::collections::BTreeMap;

/// Why something was not done: the sentence, and the engine's own words.
#[derive(Debug)]
pub(crate) struct Refused {
    pub why: String,
    pub detail: Option<String>,
}

impl From<KernelError> for Refused {
    fn from(e: KernelError) -> Self {
        use cad_protocol::envelope::ErrorCode;
        // Stop in the app, or edit.stop (`AppState::script_stop`)
        if e.rpc().is_some_and(|r| r.code == ErrorCode::Stopped) {
            return "It was stopped: nothing was changed".into();
        }
        Refused {
            why: crate::app_state::human_text(&e).english(),
            detail: e.detail(),
        }
    }
}

impl From<String> for Refused {
    fn from(why: String) -> Self {
        Refused { why, detail: None }
    }
}

impl From<&str> for Refused {
    fn from(why: &str) -> Self {
        why.to_owned().into()
    }
}

pub(crate) type Done<T> = Result<T, Refused>;

/// A document as a job works on it: its tree as it was when asked.
pub(crate) struct Ctx {
    pub doc: DocId,
    pub tree: DocumentState,
    pub(super) mesh: ViewMesh,
    /// What else is open, to go into an assembly.
    pub open: Vec<super::assembly::OpenPart>,
    /// Where the app would put a component down beside what is there.
    pub landing: Option<cad_core::assembly::Placement>,
    /// The engine takes an open part's result from its own engine.
    pub publishes: bool,
    /// What uses each configuration of a part: the open
    /// assemblies' components, as "Asm's Pin<2>", and in the PDM what its
    /// where-used says, which keeps one from being deleted as the app does.
    pub users: Vec<ConfigurationUsers>,
    /// The materials and finishes the document sees, which name what its
    /// bodies name by id.
    pub looks: cad_core::materials::Library,
}

/// What uses one configuration of a part ([`Ctx::users`]).
#[derive(Clone, Debug, Default)]
pub(crate) struct ConfigurationUsers {
    pub id: cad_core::ids::ConfigurationId,
    pub open: Vec<String>,
    pub pdm: Vec<String>,
}

/// What a text argument says.
pub(super) fn text<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub(super) fn need<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    text(args, key).ok_or_else(|| format!("{key} is a text"))
}

/// A name, or several.
pub(super) fn names(v: Option<&Value>) -> Result<Vec<String>, String> {
    match v {
        None | Some(Value::Null) => Ok(vec![]),
        Some(Value::String(s)) => Ok(vec![s.trim().to_owned()]),
        Some(Value::Array(list)) => list
            .iter()
            .map(|v| {
                v.as_str()
                    .map(|s| s.trim().to_owned())
                    .ok_or_else(|| format!("{v} is not a name"))
            })
            .collect(),
        Some(v) => Err(format!("{v} is not a name, or a list of them")),
    }
}

impl Ctx {
    pub(super) fn new(doc: DocId, tree: DocumentState, mesh: ViewMesh) -> Ctx {
        Ctx {
            doc,
            tree,
            mesh,
            open: vec![],
            landing: None,
            publishes: false,
            users: vec![],
            looks: cad_core::materials::Library::default(),
        }
    }

    /// Whether what a script names to go in is a part open here.
    pub(super) fn part_named(&self, said: &Value) -> bool {
        self.open.iter().any(|o| {
            o.part
                && (said.as_u64() == Some(u64::from(o.doc.0))
                    || said.as_str().is_some_and(|s| o.label == s.trim()))
        })
    }

    /// What a name selects: a whole thing, or an element of one.
    pub(super) fn item(&self, said: &str) -> Done<Value> {
        let said = said.trim();
        if self.tree.assembly.is_some() {
            return Ok(match said.rsplit_once(':') {
                Some((c, e)) => {
                    json!({ "object": self.component(c)?.name, "element": e.trim() })
                }
                None => json!({ "object": self.component(said)?.name }),
            });
        }
        let p = self.pick_named(said, false)?;
        Ok(match p.element.as_str() {
            "" => json!({ "object": p.object }),
            e => json!({ "object": p.object, "element": e }),
        })
    }

    pub(super) fn part_name(&self) -> Done<ObjectName> {
        Ok(self.part()?.name.clone())
    }

    pub(super) fn is_part(&self, name: &ObjectName) -> bool {
        self.tree.part.as_ref().is_some_and(|p| &p.name == name)
    }

    /// Whether an element named by `object` is the whole part's: the part's
    /// own, or, as the engine names a body's in Freeform, where every body is
    /// the Base's, the Base's or a plane's, axis's or point's made after it.
    pub(super) fn names_whole(&self, object: &ObjectName) -> bool {
        self.tree.part.as_ref().is_some_and(|p| {
            &p.name == object
                || p.mode == cad_core::document::PartMode::Free
                    && (p.base.as_ref() == Some(object)
                        || p.planes.iter().any(|x| &x.name == object)
                        || p.axes.iter().any(|x| &x.name == object)
                        || p.points.iter().any(|x| &x.name == object))
        })
    }

    /// One element of the part, by its number.
    pub(super) async fn named(&self, k: &KernelClient, element: &str) -> Done<Option<Found>> {
        let list: Vec<Candidate> = self
            .elements(k)
            .await?
            .into_iter()
            .filter(|c| c.element.as_str() == element)
            .collect();
        if list.is_empty() {
            return Err(format!("The part has no {element}").into());
        }
        Ok(self.measured(k, list).await?.pop())
    }

    /// The elements of a component `find` means, in its part's own frame.
    pub(super) async fn find_in(
        &self,
        k: &KernelClient,
        component: &ObjectName,
        find: &Find,
    ) -> Done<Vec<Found>> {
        if find.body.is_some() || find.made_by.is_some() {
            return Err(
                "body and made_by find in a part: in an assembly, say what and where".into(),
            );
        }
        let maybe: Vec<Candidate> = self
            .elements_of(k, component.clone())
            .await?
            .into_iter()
            .filter(|c| find.may(c, &|_, _| true))
            .collect();
        let found = self.measured_of(k, component.clone(), maybe).await?;
        Ok(find.choose(found, &|_, _| true))
    }

    fn part(&self) -> Result<&cad_core::document::Part, Refused> {
        self.tree
            .part
            .as_ref()
            .ok_or_else(|| "That is not a part".into())
    }

    /// Everything in the part that has a name: the engine's, and its title. A
    /// standard plane's, an axis's and the origin's are the English ones in
    /// every language, so a script means the same in each.
    fn known(&self) -> Vec<(&ObjectName, &str)> {
        let Some(p) = &self.tree.part else {
            return vec![];
        };
        let mut out: Vec<(&ObjectName, &str)> = vec![];
        out.extend(p.bodies.iter().map(|b| (&b.name, b.label.as_str())));
        out.extend(p.features.iter().map(|f| (&f.name, f.label.as_str())));
        out.extend(p.planes.iter().map(|x| (&x.name, x.kept_label.as_str())));
        out.extend(p.axes.iter().map(|x| (&x.name, x.kept_label.as_str())));
        out.extend(p.points.iter().map(|x| (&x.name, x.kept_label.as_str())));
        out.extend(p.curves.iter().map(|x| (&x.name, x.label.as_str())));
        out.push((&p.name, "Part"));
        // a feature's own sketch, and whatever else has a name
        out.extend(
            self.tree
                .objects
                .values()
                .map(|o| (&o.name, o.label.as_str())),
        );
        out
    }

    /// Refused where another feature, sketch, plane, axis, point or curve
    /// of the part is called `name` already: every call
    /// after naming it would mean two things. `own` is the one being named;
    /// a body is called after the feature that last changed it, so is not
    /// asked.
    pub(super) fn name_free(&self, name: &str, own: Option<&ObjectName>) -> Done<()> {
        let Some(p) = &self.tree.part else {
            return Ok(());
        };
        let name = name.trim();
        let bodies: Vec<&ObjectName> = p.bodies.iter().map(|b| &b.name).collect();
        let taken = self
            .tree
            .objects
            .values()
            .filter(|o| !bodies.contains(&&o.name))
            .map(|o| (&o.name, o.label.as_str()))
            .chain(p.features.iter().map(|f| (&f.name, f.label.as_str())))
            .chain(p.planes.iter().map(|x| (&x.name, x.kept_label.as_str())))
            .chain(p.axes.iter().map(|x| (&x.name, x.kept_label.as_str())))
            .chain(p.points.iter().map(|x| (&x.name, x.kept_label.as_str())))
            .chain(p.curves.iter().map(|x| (&x.name, x.label.as_str())))
            .find(|(n, label)| Some(*n) != own && label.eq_ignore_ascii_case(name));
        match taken {
            Some((_, label)) => Err(format!(
                "Another in this part is called {label}: give this one another name"
            )
            .into()),
            None => Ok(()),
        }
    }

    /// What `said` names: by the name the user sees, else the engine's.
    /// `body` first where a body is meant, whose name is often its feature's.
    fn object(&self, said: &str, body: bool) -> Done<ObjectName> {
        let said = said.trim();
        let known = self.known();
        let bodies = self.tree.part.as_ref().map_or(0, |p| p.bodies.len());
        // a body and the feature that last changed it have one name
        let (first, rest) = known.split_at(bodies);
        let pick = |list: &[(&ObjectName, &str)]| -> Vec<ObjectName> {
            let mut found: Vec<ObjectName> = list
                .iter()
                .filter(|(_, label)| label.eq_ignore_ascii_case(said))
                .map(|(n, _)| (*n).clone())
                .collect();
            found.dedup();
            found
        };
        let by_label = if body {
            [pick(first), pick(rest)]
        } else {
            [pick(rest), pick(first)]
        };
        for found in by_label {
            match found.as_slice() {
                [] => {}
                [one] => return Ok(one.clone()),
                [one, others @ ..] if others.iter().all(|o| o == one) => return Ok(one.clone()),
                several => {
                    return Err(format!(
                        "{} things are called {said}: {}. Name the one meant by one of \
                         these, or give it a name of its own",
                        several.len(),
                        several
                            .iter()
                            .map(ObjectName::as_str)
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                    .into());
                }
            }
        }
        if let Some((n, _)) = known.iter().find(|(n, _)| n.as_str() == said) {
            return Ok((*n).clone());
        }
        Err(format!("Nothing is called {said}").into())
    }

    /// A feature, or a sketch one absorbed.
    pub(super) fn feature(&self, said: &str) -> Done<ObjectName> {
        let p = self.part()?;
        let of = |n: &ObjectName| {
            p.features
                .iter()
                .any(|f| &f.name == n || f.children.contains(n))
                || self
                    .tree
                    .objects
                    .get(n)
                    .is_some_and(|o| o.feature.is_some())
        };
        let found = self.object(said, false)?;
        if of(&found) {
            return Ok(found);
        }
        Err(format!("{said} is not a feature").into())
    }

    /// How many sketches `picks` are of: a sketch whole, its regions and its
    /// curves are each its own.
    fn sketches_in(&self, picks: &[PickRef]) -> usize {
        let is_sketch = |n: &ObjectName| {
            self.tree
                .objects
                .get(n)
                .is_some_and(|o| o.kind == cad_core::document::FeatureKind::Sketch)
        };
        let mut seen: Vec<&ObjectName> = vec![];
        for p in picks.iter().filter(|p| is_sketch(&p.object)) {
            if !seen.contains(&&p.object) {
                seen.push(&p.object);
            }
        }
        seen.len()
    }

    /// A sketch: where a feature and the sketch it absorbed have one name, the
    /// sketch, as only it is one.
    pub(super) fn sketch(&self, said: &str) -> Done<ObjectName> {
        let refused = match self.feature(said) {
            Ok(found) => return Ok(found),
            Err(e) => e,
        };
        let mut sketches: Vec<&ObjectName> = self
            .known()
            .into_iter()
            .filter(|(n, label)| {
                label.eq_ignore_ascii_case(said.trim())
                    && self
                        .tree
                        .objects
                        .get(*n)
                        .is_some_and(|o| o.kind == cad_core::document::FeatureKind::Sketch)
            })
            .map(|(n, _)| n)
            .collect();
        sketches.dedup();
        match sketches.as_slice() {
            [one] => Ok((*one).clone()),
            _ => Err(refused),
        }
    }

    pub(super) fn body(&self, said: &str) -> Done<cad_core::document::Body> {
        let p = self.part()?;
        if self.curve(said).is_some() && !p.bodies.iter().any(|b| b.label == said.trim()) {
            let said = said.trim();
            return Err(format!(
                "{said} is a curve, not a body: name one of its edges or vertices, as \
                 {said}:Edge1 (element.list body=\"{said}\" lists them)"
            )
            .into());
        }
        let found = self.object(said, true)?;
        p.bodies
            .iter()
            .find(|b| b.name == found || b.id == found)
            .cloned()
            .ok_or_else(|| format!("{said} is not a body").into())
    }

    /// What the user calls `name`.
    pub(super) fn called(&self, name: &ObjectName) -> String {
        self.known()
            .into_iter()
            .find(|(n, _)| *n == name)
            .map_or_else(|| name.as_str().to_owned(), |(_, label)| label.to_owned())
    }

    /// What a text comes to: a number with its unit, or an expression of the
    /// document's variables.
    pub(super) fn values(&self, text: &str, angle: bool) -> Result<f64, String> {
        value_in(&self.tree, text, angle)
    }

    /// Every face, edge and vertex of the part as the engine has it now.
    pub(super) async fn elements(&self, k: &KernelClient) -> Done<Vec<Candidate>> {
        let object = self.part()?.name.clone();
        self.elements_of(k, object).await
    }

    async fn elements_of(&self, k: &KernelClient, object: ObjectName) -> Done<Vec<Candidate>> {
        self.elements_as(k, object, Default::default()).await
    }

    /// The elements of `part` of `object`: a curve's are its feature's own
    /// shape (`ShapePart::Tool`), as the app draws it.
    async fn elements_as(
        &self,
        k: &KernelClient,
        object: ObjectName,
        part: ShapePart,
    ) -> Done<Vec<Candidate>> {
        let shape = k
            .shape_tessellate(TessellateParams {
                fineness: self.mesh.fineness,
                fast: None,
                doc: self.doc,
                object,
                linear_deflection: self.mesh.linear,
                angular_deflection: TESSELLATION_DEG,
                part,
                have: None,
            })
            .await?;
        Ok(candidates(&shape))
    }

    /// What `candidates` are, measured in the part.
    async fn measured(&self, k: &KernelClient, list: Vec<Candidate>) -> Done<Vec<Found>> {
        self.measured_of(k, self.part()?.name.clone(), list).await
    }

    async fn measured_of(
        &self,
        k: &KernelClient,
        object: ObjectName,
        list: Vec<Candidate>,
    ) -> Done<Vec<Found>> {
        if list.is_empty() {
            return Ok(vec![]);
        }
        let infos = k
            .shape_measure(MeasureParams {
                doc: self.doc,
                object,
                elements: list.iter().map(|c| c.element.clone()).collect(),
                flat: false,
                section: None,
            })
            .await?
            .elements;
        Ok(list
            .into_iter()
            .zip(infos)
            .map(|(candidate, info)| Found { candidate, info })
            .collect())
    }

    /// A curve of the part (a Projected Curve's, a 3D sketch's in space), by
    /// what the user calls it or the engine's name: no body, its edges and
    /// vertices its own.
    pub(super) fn curve(&self, said: &str) -> Option<ObjectName> {
        let said = said.trim();
        self.tree
            .part
            .as_ref()?
            .curves
            .iter()
            .find(|c| c.label.eq_ignore_ascii_case(said) || c.name.as_str() == said)
            .map(|c| c.name.clone())
    }

    /// The elements of curve `curve` that `find` means, numbered on the
    /// curve as the engine has it (`Edge1` its first edge).
    pub(super) async fn find_curve(
        &self,
        k: &KernelClient,
        curve: &ObjectName,
        find: &Find,
    ) -> Done<Vec<Found>> {
        let mut find = find.clone();
        find.body = None;
        let maybe: Vec<Candidate> = self
            .elements_as(k, curve.clone(), ShapePart::Tool)
            .await?
            .into_iter()
            .filter(|c| find.may(c, &|_, _| true))
            .collect();
        let found = self.measured_of(k, curve.clone(), maybe).await?;
        Ok(find.choose(found, &|_, _| true))
    }

    /// One element of curve `curve`, by its number on it.
    pub(super) async fn curve_element(
        &self,
        k: &KernelClient,
        curve: &ObjectName,
        element: &str,
    ) -> Done<Found> {
        let list: Vec<Candidate> = self
            .elements_as(k, curve.clone(), ShapePart::Tool)
            .await?
            .into_iter()
            .filter(|c| c.element.as_str() == element)
            .collect();
        if list.is_empty() {
            return Err(format!("{} has no {element}", self.called(curve)).into());
        }
        self.measured_of(k, curve.clone(), list)
            .await?
            .pop()
            .ok_or_else(|| format!("{} has no {element}", self.called(curve)).into())
    }

    /// The part's elements `find` means.
    pub(super) async fn find(&self, k: &KernelClient, find: &Find) -> Done<Vec<Found>> {
        // a name nothing has is said, not found nowhere
        if let Some(b) = &find.body {
            self.body(b)?;
        }
        if let Some(f) = &find.made_by {
            self.feature(f)?;
        }
        let body_is = |said: &str, own: &ObjectName| self.body(said).is_ok_and(|b| &b.name == own);
        let maybe: Vec<Candidate> = self
            .elements(k)
            .await?
            .into_iter()
            .filter(|c| find.may(c, &body_is))
            .collect();
        let found = self.measured(k, maybe).await?;
        let by = |said: &str, own: &ObjectName| self.feature(said).is_ok_and(|f| &f == own);
        Ok(find.choose(found, &by))
    }

    /// What an input's argument picks, in the order said. `kinds` is which
    /// of face, edge and vertex the input takes, where a find names none.
    /// What a guide's step names to click into `input`,
    /// read as `feature.make` reads that input's picks.
    pub(super) async fn guide_picks(
        &self,
        k: &KernelClient,
        input: &cad_tools::Input,
        v: &Value,
    ) -> Done<Vec<PickRef>> {
        let kind = kind_of(input.set);
        let body = input.set.looks_for(cad_tools::Kind::Body)
            && !input.set.looks_for(cad_tools::Kind::Feature)
            && !input.set.looks_for(cad_tools::Kind::Sketch);
        self.picks(k, v, kind, body).await
    }

    async fn picks(
        &self,
        k: &KernelClient,
        v: &Value,
        kind: Option<Kind>,
        body: bool,
    ) -> Done<Vec<PickRef>> {
        let list: Vec<&Value> = match v {
            Value::Array(list) => list.iter().collect(),
            v => vec![v],
        };
        let mut out = vec![];
        // the part's elements, once, where a body's is named
        let mut all: Option<Vec<Candidate>> = None;
        for v in list {
            match v {
                Value::String(s) => out.push(self.pick_said(k, s, body, &mut all).await?),
                Value::Object(o) if o.contains_key("object") || o.contains_key("element") => {
                    let mut p = self.pick_object(o, body)?;
                    // an element named with its object (`Curves:Geo2`,
                    // `Loft1:Edge15`) is read as the text alone is, its choice
                    // and the rest laid over it: else it was taken for an
                    // element of the part, which has none of that name
                    if let Some(said) = o.get("element").and_then(Value::as_str)
                        && let Some((_, element)) = said.rsplit_once(':')
                    {
                        if o.contains_key("object") {
                            return Err(format!(
                                "element {said} names its object already: leave out object, \
                                 or give element {} alone",
                                element.trim()
                            )
                            .into());
                        }
                        let named = self.pick_said(k, said, body, &mut all).await?;
                        p.object = named.object;
                        p.element = named.element;
                    }
                    out.push(self.region_named(k, p).await?);
                }
                Value::Object(o) => {
                    let what = o.get("find").unwrap_or(v);
                    // how each of them is met, where its input asks
                    let said = match o.contains_key("find") {
                        true => self.pick_object(
                            &o.iter()
                                .filter(|(k, _)| *k != "find")
                                .map(|(k, v)| (k.clone(), v.clone()))
                                .collect(),
                            body,
                        )?,
                        false => PickRef::default(),
                    };
                    let mut find = Find::read(what)?;
                    find.kind = find.kind.or(kind);
                    let found = self.find(k, &find).await?;
                    if found.is_empty() {
                        return Err(format!("Nothing is found by {what}").into());
                    }
                    let part = self.part()?.name.clone();
                    out.extend(found.into_iter().map(|f| PickRef {
                        object: part.clone(),
                        element: f.candidate.element,
                        ..said.clone()
                    }));
                }
                // one list of picks: a loft's sections in it one after
                // another, never a list inside it
                Value::Array(_) => {
                    return Err(
                        "picks are one list: give each section's curves one after another, \
                         [a, b, c, d], not a list for each"
                            .into(),
                    );
                }
                v => return Err(format!("{v} is not something to pick").into()),
            }
        }
        Ok(out)
    }

    /// A pick by a text (`Edge3`, `Curves:Geo2`, `Loft1:Edge15`, a name), as
    /// a bare string or an object's element says it: refused where it names
    /// a body's element that is not that body's, and a body's element the
    /// part's in Freeform.
    pub(super) async fn pick_said(
        &self,
        k: &KernelClient,
        said: &str,
        body: bool,
        all: &mut Option<Vec<Candidate>>,
    ) -> Done<PickRef> {
        let mut p = self.pick_named(said, body)?;
        self.of_its_body(k, said, &p, all).await?;
        if Kind::of(p.element.as_str()).is_some() {
            p.object = self.owner_of_elements(p.object);
        }
        Ok(p)
    }

    /// Refused where `said` names a body's element (`Block:Edge3`) that is
    /// not that body's: a body's elements are numbered in the part, so
    /// `Mirror:Edge1` read the part's first edge, of another body.
    async fn of_its_body(
        &self,
        k: &KernelClient,
        said: &str,
        p: &PickRef,
        all: &mut Option<Vec<Candidate>>,
    ) -> Done<()> {
        let Some(b) = self
            .tree
            .part
            .as_ref()
            .and_then(|part| part.bodies.iter().find(|b| b.name == p.object))
        else {
            return Ok(());
        };
        if !said.contains(':') || Kind::of(p.element.as_str()).is_none() {
            return Ok(());
        }
        if all.is_none() {
            *all = Some(self.elements(k).await?);
        }
        let all = all.as_deref().unwrap_or_default();
        let Some(c) = all.iter().find(|c| c.element == p.element) else {
            return Ok(());
        };
        if c.body.as_ref() == Some(&b.name) {
            return Ok(());
        }
        let own: Vec<&str> = all
            .iter()
            .filter(|o| o.body.as_ref() == Some(&b.name) && o.kind == c.kind)
            .map(|o| o.element.as_str())
            .take(3)
            .collect();
        let element = p.element.as_str();
        Err(match own.as_slice() {
            [] => format!("{} has no {element}", b.label),
            _ => format!(
                "{element} is not {}'s: elements are numbered across the part, and its own \
                 are {}{} (element.list body=\"{}\")",
                b.label,
                own.join(", "),
                if own.len() == 3 { " and on" } else { "" },
                b.label
            ),
        }
        .into())
    }

    /// A pick by a text: an element of the part (`Edge3`), one of another
    /// object (`Sketch1:Geo0`), or a whole thing by name.
    fn pick_named(&self, said: &str, body: bool) -> Done<PickRef> {
        let said = said.trim();
        if Kind::of(said).is_some() {
            return Ok(PickRef::of(self.part()?.name.clone(), said));
        }
        if let Some((object, element)) = said.rsplit_once(':')
            && !element.trim().is_empty()
        {
            let element = element.trim();
            let object = self.object(object, Kind::of(element).is_some())?;
            return Ok(PickRef::of(object, &sketch_element(element)));
        }
        Ok(PickRef::whole(self.object(said, body)?))
    }

    /// Whose faces, edges and vertices a pick on `object` names. In Freeform a
    /// body's are the part's: the tool that made it folded into the Base and
    /// is gone, and the Base is the one step there, as the feature that last
    /// changed a body is in Features mode.
    fn owner_of_elements(&self, object: ObjectName) -> ObjectName {
        match &self.tree.part {
            Some(p)
                if p.mode == cad_core::document::PartMode::Free
                    && p.bodies.iter().any(|b| b.name == object) =>
            {
                p.name.clone()
            }
            _ => object,
        }
    }

    /// A region picked by a point inside it, named as the app names one
    /// (`region_element`): the engine reads a pick of a
    /// sketch with no element as the whole sketch, its point unread, so two
    /// circles were both extruded and a ring's inner disc gave the ring.
    async fn region_named(&self, k: &KernelClient, mut p: PickRef) -> Done<PickRef> {
        let Some(at) = p.inside.filter(|_| p.element.as_str().is_empty()) else {
            return Ok(p);
        };
        let got = k.sketch_get(self.doc, &p.object).await?;
        p.element = region_at(&got.state, at).ok_or_else(|| {
            format!(
                "No region of {} holds [{}, {}]: sketch.get lists its regions, each with a point inside it",
                self.called(&p.object),
                at[0],
                at[1]
            )
        })?;
        Ok(p)
    }

    fn pick_object(&self, o: &Map<String, Value>, body: bool) -> Done<PickRef> {
        let mut o = o.clone();
        let object = match o.get("object") {
            Some(v) => {
                let said = v.as_str().ok_or("object is a name")?;
                let object = self.object(said, body && !o.contains_key("element"))?;
                if o.contains_key("element") {
                    self.owner_of_elements(object)
                } else {
                    object
                }
            }
            // an element of the part's own
            None => self.part()?.name.clone(),
        };
        o.insert("object".into(), json!(object));
        if let Some(e) = o.get("element").and_then(Value::as_str) {
            o.insert("element".into(), json!(sketch_element(e)));
        }
        let known = [
            "object",
            "element",
            "inside",
            "at",
            "choice",
            "joined",
            "other_face",
        ];
        if let Some(k) = o.keys().find(|k| !known.contains(&k.as_str())) {
            return Err(format!("a pick has {}, not {k}", known.join(", ")).into());
        }
        serde_json::from_value(Value::Object(o)).map_err(|e| format!("a pick: {e}").into())
    }

    /// The call of `tool` the arguments say, over `call` where it changes a
    /// feature there is.
    async fn call(
        &self,
        k: &KernelClient,
        tool: &'static Tool,
        args: &Value,
        mut call: ToolCall,
        expressions: &mut BTreeMap<String, String>,
    ) -> Done<ToolCall> {
        let given = given(args)?;
        // the options first: what else there is goes by them
        let mut options = options_of(tool, &call);
        for (key, v) in &given {
            if let Some(opt) = tool.options.iter().find(|o| o.id == key)
                && !tool.inputs.iter().any(|i| i.id == key)
            {
                // a switch and the value it brings have one name (an
                // extrude's draft): a value turns it on
                let valued = tool.params.iter().any(|p| p.id == key) && !v.is_boolean();
                let set = match valued {
                    true => OptValue::Switch(true),
                    false => option_value(opt, v).map_err(|e| taught(tool, e))?,
                };
                options.set(
                    opt.id,
                    match &set {
                        OptValue::Switch(on) => cad_tools::Value::Switch(*on),
                        OptValue::Choice(c) => cad_tools::Value::Choice(c.clone()),
                    },
                );
                call.options.insert(opt.id.to_owned(), set);
            }
        }
        // whether it merges is asked of what adds: said, it adds, rather than
        // cut where it goes into a body, as it does where neither is said
        let adds = tool
            .options
            .iter()
            .any(|o| o.id == "operation" && matches!(&o.kind, OptKind::OneOf { choices, .. } if choices.iter().any(|c| c.id == "add")));
        if adds && given.contains_key("merge") && !call.options.contains_key("operation") {
            options.set("operation", cad_tools::Value::Choice("add".into()));
            call.options
                .insert("operation".into(), OptValue::Choice("add".into()));
        }
        // an option said that its others leave out is refused, as an input or
        // a value is, never taken and then dropped
        for key in given.keys() {
            if let Some(opt) = tool.options.iter().find(|o| o.id == key)
                && !tool.inputs.iter().any(|i| i.id == key)
                && !tool.options_now(&options).any(|o| o.id == key)
            {
                return Err(taught(tool, not_asked(tool, key, Some(opt.only))));
            }
        }
        let mut said_now: Vec<&str> = vec![];
        for (key, v) in &given {
            if let Some(input) = tool.inputs.iter().find(|i| i.id == key) {
                said_now.push(input.id);
                let Some(now) = tool.input(&options, key) else {
                    // the options it is taken under, where one input has the name
                    let mut alike = tool.inputs.iter().filter(|i| i.id == key);
                    let only = match (alike.next(), alike.next()) {
                        (Some(one), None) => Some(one.only),
                        _ => None,
                    };
                    return Err(taught(tool, not_asked(tool, key, only)));
                };
                let kind = kind_of(now.set);
                let body = now.set.looks_for(cad_tools::Kind::Body)
                    && !now.set.looks_for(cad_tools::Kind::Feature)
                    && !now.set.looks_for(cad_tools::Kind::Sketch);
                let picks = match (is_place(input.id), is_instance(tool, input.id)) {
                    (true, _) => places(&self.part()?.name, v),
                    (_, true) => instances(v),
                    _ => self.picks(k, v, kind, body).await,
                }
                .map_err(|e| Refused {
                    why: format!("{key}: {}", e.why),
                    ..e
                })?;
                let many = u32::try_from(picks.len()).unwrap_or(u32::MAX);
                if now.count.most().is_some_and(|most| many > most) {
                    return Err(format!(
                        "{} takes {}, and {many} were picked",
                        input.label,
                        now.count.most().unwrap_or(0)
                    )
                    .into());
                }
                // what the panel refuses as picked (its contract's rules) is
                // refused here too, not built of the first alone: of the sketches, the engine reads one
                if now.rules.contains(&cad_tools::Rule::SameSketch) && self.sketches_in(&picks) > 1
                {
                    return Err(taught(
                        tool,
                        format!(
                            "{}: {}. Make a feature of each sketch, or draw them in one",
                            input.label,
                            cad_tools::messages::SAME_SKETCH
                        ),
                    ));
                }
                call.inputs.insert(key.clone(), picks);
            } else if let Some(p) = tool
                .params
                .iter()
                .find(|p| p.id == key && !is_switch(tool, key, v))
            {
                if !tool.all_hold(&options, p.only) {
                    return Err(taught(tool, not_asked(tool, key, Some(p.only))));
                }
                let (n, e) = value(v, p.kind == ParamKind::Angle, &|t, a| self.values(t, a))
                    .map_err(|e| taught(tool, format!("{key}: {e}")))?;
                // what the panel's field takes, and no more: a draft of -8
                // was drawn in as 8 is, where its outward switch says the
                // way
                if let Some((least, most)) = p.range
                    && !(least - 1e-9..=most + 1e-9).contains(&n)
                {
                    let way = format!("{key}_outward");
                    let turn = if n < 0.0 && tool.options.iter().any(|o| o.id == way) {
                        format!(": {way}=true draws it outward")
                    } else {
                        String::new()
                    };
                    let unit = match p.kind.unit() {
                        "" => String::new(),
                        "°" => " degrees".to_owned(),
                        u => format!(" {u}"),
                    };
                    return Err(taught(
                        tool,
                        format!("{key} is {least} to {most}{unit}, not {n}{turn}"),
                    ));
                }
                call.params.insert(key.clone(), n);
                match e {
                    Some(e) => expressions.insert(key.clone(), e),
                    None => expressions.remove(key),
                };
            } else if key == REVERSE {
                // turned once the values are settled, below
                if !has_reverse(tool) {
                    return Err(taught(tool, format!("{} has no Reverse", tool.title)));
                }
                v.as_bool()
                    .ok_or_else(|| taught(tool, "reverse is true or false".to_owned()))?;
            } else {
                check_key(tool, key, v, &|t, a| self.values(t, a))
                    .map_err(|e| taught(tool, e.english()))?;
            }
        }
        // one choice for every pick that has one of its own (how a Velar's
        // edges meet the faces beside them), but those it was said of now
        for (key, v) in &given {
            let Some(each) = each_of(tool, key) else {
                continue;
            };
            let choice = each_choice(each, v).map_err(|e| taught(tool, e.english()))?;
            // the tool's own option says it of all that say nothing
            let option = tool.options.iter().any(|o| o.id == key);
            for i in tool.inputs.iter().filter(|i| i.each == Some(*each)) {
                let now = said_now.contains(&i.id);
                for p in call.inputs.get_mut(i.id).into_iter().flatten() {
                    if now && p.choice.is_some() {
                        continue;
                    }
                    let edge = Kind::of(p.element.as_str()) == Some(Kind::Edge);
                    p.choice = (!option && edge).then(|| choice.to_owned());
                }
            }
        }
        // what it does not ask for under its options is not sent, and what
        // it does and was not given is as the tool starts
        let now: Vec<_> = tool.params_now(&options).collect();
        call.params.retain(|id, _| now.iter().any(|p| p.id == id));
        for p in &now {
            call.params.entry(p.id.to_owned()).or_insert(p.default);
        }
        // reverse=true turns the main value, as the panel's Reverse does: its
        // sign is the way (an extrude's distance, or its offset from a
        // surface). A script had no way to say it
        if given.get(REVERSE).and_then(Value::as_bool) == Some(true) {
            for p in now.iter().filter(|p| p.main) {
                if let Some(n) = call.params.get_mut(p.id) {
                    *n = -*n;
                }
                if let Some(e) = expressions.get_mut(p.id) {
                    *e = format!("-({e})");
                }
            }
        }
        expressions.retain(|id, _| call.params.contains_key(id));
        let inputs: Vec<_> = tool.inputs_now(&options).collect();
        call.inputs
            .retain(|id, _| inputs.iter().any(|i| i.id == id));
        for i in inputs {
            let has = call.input(i.id).len();
            if has == 0 && !i.optional && i.count.least() > 0 {
                return Err(taught(
                    tool,
                    format!("{} needs {}: {}", tool.title, i.id, i.prompt),
                ));
            }
        }
        call.options
            .retain(|id, _| tool.options_now(&options).any(|o| o.id == id));
        // a copy past the pattern's end would be left out of nothing
        // without a word
        for i in tool.inputs.iter().filter(|i| is_instance(tool, i.id)) {
            let count = |id: &str| call.param(id).map_or(1, |n| n.round().max(1.0) as u64);
            let has = [count("count"), count("count2")];
            for p in call.input(i.id) {
                let at: Vec<u64> = p
                    .element
                    .as_str()
                    .split(',')
                    .filter_map(|n| n.parse().ok())
                    .collect();
                if let [a, b] = at[..]
                    && (a >= has[0] || b >= has[1])
                {
                    return Err(format!(
                        "There is no copy {}: the pattern has {} along the first direction{}",
                        match b {
                            0 => format!("{}", a + 1),
                            _ => format!("[{}, {}]", a + 1, b + 1),
                        },
                        has[0],
                        match has[1] {
                            1 => String::new(),
                            n => format!(" and {n} along the second"),
                        }
                    )
                    .into());
                }
            }
        }
        Ok(call)
    }
}

/// An input that takes points, not what is there: a Cut's pieces, each by a
/// point on it, as the piece itself is not there before the Cut.
pub(super) fn is_place(input: &str) -> bool {
    input == "pieces"
}

/// Whether input `input` takes a pattern's copies by their places
/// ([`instances`]).
pub(super) fn is_instance(tool: &Tool, input: &str) -> bool {
    tool.inputs
        .iter()
        .any(|i| i.id == input && i.set.looks_for(cad_tools::Kind::Instance))
}

/// A pattern's copies a script names: each by its number
/// along the pattern, the original 1, or [along the first, along the
/// second] with Direction 2,
/// as the panel's "Instance (3, 2)" says them; to the engine its place
/// from 0 in each direction ("i,j"), as a dot clicked sends it. The
/// original is never one.
fn instances(v: &Value) -> Done<Vec<PickRef>> {
    let one = |v: &Value| -> Option<[u64; 2]> {
        match v {
            Value::Number(n) => Some([n.as_u64()?, 1]),
            Value::Array(a) if a.len() == 2 => Some([a[0].as_u64()?, a[1].as_u64()?]),
            _ => None,
        }
    };
    // a list is of copies, so a pair goes in one: [[3, 2]]
    let list: Vec<&Value> = match v {
        Value::Array(a) => a.iter().collect(),
        v => vec![v],
    };
    list.into_iter()
        .map(|v| {
            let [i, j] = one(v).filter(|p| p[0] >= 1 && p[1] >= 1).ok_or_else(|| {
                format!(
                    "{v} is not a copy: each is its number along the pattern (the original is 1), or [first, second] along both directions"
                )
            })?;
            if [i, j] == [1, 1] {
                return Err("The original is not a copy to skip: the copies are 2 and on".into());
            }
            Ok(PickRef::of(ObjectName(String::new()), &format!("{},{}", i - 1, j - 1)))
        })
        .collect()
}

/// The points an input of places ([`is_place`]) is given.
fn places(part: &ObjectName, v: &Value) -> Done<Vec<PickRef>> {
    let point = |v: &Value| -> Option<[f64; 3]> {
        serde_json::from_value(v.get("at").unwrap_or(v).clone()).ok()
    };
    let list: Vec<Option<[f64; 3]>> = match (point(v), v) {
        (Some(p), _) => vec![Some(p)],
        (None, Value::Array(list)) => list.iter().map(point).collect(),
        _ => vec![None],
    };
    list.into_iter()
        .map(|at| {
            let at = at.ok_or("a point on each, [x, y, z], or a list of them")?;
            Ok(PickRef {
                at: Some(at),
                ..PickRef::whole(part.clone())
            })
        })
        .collect()
}

/// A sketch's element as a call names it: a point of a curve, said as in the
/// sketch itself (`Geo0.start`, `Geo0.end`, `Geo0.centre`).
fn sketch_element(said: &str) -> String {
    match said.strip_prefix("Geo").and_then(|s| s.split_once('.')) {
        Some((n, "start")) => format!("Start{n}"),
        Some((n, "end")) => format!("End{n}"),
        Some((n, "centre" | "center")) => format!("Mid{n}"),
        _ => said.to_owned(),
    }
}

/// [`sketch_element`]'s inverse, for what is said back.
pub(super) fn element_said(element: &str) -> String {
    for (prefix, word) in [("Start", "start"), ("End", "end"), ("Mid", "centre")] {
        if let Some(n) = element.strip_prefix(prefix)
            && n.parse::<u32>().is_ok()
        {
            return format!("Geo{n}.{word}");
        }
    }
    element.to_owned()
}

/// A shape's elements, as they are drawn.
pub(super) fn candidates(shape: &TessellatedShape) -> Vec<Candidate> {
    let mut out = vec![];
    let around = |points: &mut dyn Iterator<Item = [f32; 3]>| {
        let mut b: Option<[[f32; 3]; 2]> = None;
        for p in points {
            let b = b.get_or_insert([p, p]);
            for i in 0..3 {
                b[0][i] = b[0][i].min(p[i]);
                b[1][i] = b[1][i].max(p[i]);
            }
        }
        b
    };
    for f in &shape.result.faces {
        let range = f.start as usize..(f.start + f.count) as usize;
        let mut points = shape.indices[range]
            .iter()
            .map(|i| shape.positions[*i as usize]);
        out.push(Candidate {
            element: f.element.clone(),
            kind: Kind::Face,
            body: f.body.clone(),
            bounds: around(&mut points),
        });
    }
    // which body an edge or a vertex is of, by how many each has
    let body_at = |i: usize, count: &dyn Fn(&cad_protocol::methods::shape::BodyElements) -> u32| {
        let mut past = 0usize;
        shape.result.bodies.iter().find_map(|b| {
            past += count(b) as usize;
            (i < past).then(|| b.body.clone()).flatten()
        })
    };
    for (i, e) in shape.result.edges.iter().enumerate() {
        // a seam, and the rest of a rim a seam splits: drawn with its first
        // piece, measured with it, and picked by it
        if e.count == 0 {
            continue;
        }
        let range = e.start as usize..(e.start + e.count) as usize;
        let mut points = shape.edge_positions[range].iter().copied();
        out.push(Candidate {
            element: e.element.clone(),
            kind: Kind::Edge,
            body: body_at(i, &|b| b.edges),
            bounds: around(&mut points),
        });
    }
    for (i, p) in shape.vertex_positions.iter().enumerate() {
        // where a seam meets a rim: no corner of anything
        if p.iter().any(|x| !x.is_finite()) {
            continue;
        }
        out.push(Candidate {
            element: ElementName(format!("Vertex{}", i + 1)),
            kind: Kind::Vertex,
            body: body_at(i, &|b| b.vertices),
            bounds: Some([*p, *p]),
        });
    }
    out
}

/// The one kind of element a set takes, where it takes one.
fn kind_of(set: cad_tools::Picks) -> Option<Kind> {
    use cad_tools::Kind as K;
    let kinds: Vec<Kind> = [
        (K::Face, Kind::Face),
        (K::Edge, Kind::Edge),
        (K::Vertex, Kind::Vertex),
    ]
    .into_iter()
    .filter(|(k, _)| set.looks_for(*k))
    .map(|(_, k)| k)
    .collect();
    match kinds[..] {
        [one] => Some(one),
        _ => None,
    }
}

/// The script's word for a tool's Reverse (`feature.option_reverse`).
pub(super) const REVERSE: &str = "reverse";

/// Whether `tool`'s panel has Reverse: its main value's sign is its way.
pub(super) fn has_reverse(tool: &Tool) -> bool {
    tool.sections.iter().any(|s| {
        s.items.iter().any(
            |i| matches!(i, cad_tools::Item::Action(a) if a.command == "feature.option_reverse"),
        )
    })
}

/// A call's options as the contract reads them.
fn options_of(tool: &Tool, call: &ToolCall) -> Options {
    let mut options = tool.defaults();
    for (id, v) in &call.options {
        options.set(
            id,
            match v {
                OptValue::Switch(on) => cad_tools::Value::Switch(*on),
                OptValue::Choice(c) => cad_tools::Value::Choice(c.clone()),
            },
        );
    }
    options
}

/// Whether a tool's `key` is given as its switch, where a value has that
/// name too.
fn is_switch(tool: &Tool, key: &str, v: &Value) -> bool {
    v.is_boolean() && tool.options.iter().any(|o| o.id == key)
}

fn option_value(opt: &cad_tools::Opt, v: &Value) -> Result<OptValue, String> {
    match (&opt.kind, v) {
        (OptKind::Switch { .. }, Value::Bool(on)) => opt.switch_set(*on).map(OptValue::Switch),
        (OptKind::Switch { .. }, v) => Err(format!("{}: {v} is not true or false", opt.id)),
        // name=value reads 1.25 as a number: a choice called 1.25 is it
        (OptKind::OneOf { .. }, Value::String(s)) => {
            opt.choice_named(s).map(|c| OptValue::Choice(c.to_owned()))
        }
        (OptKind::OneOf { .. }, Value::Number(n)) => opt
            .choice_named(&n.to_string())
            .map(|c| OptValue::Choice(c.to_owned())),
        (OptKind::Text, Value::String(s)) => Ok(OptValue::Choice(s.clone())),
        (_, v) => Err(format!("{}: {v} is not one of its choices", opt.id)),
    }
}

/// What each pick of an input of `tool` chooses for itself under `key`.
fn each_of(tool: &Tool, key: &str) -> Option<&'static cad_tools::Each> {
    tool.inputs
        .iter()
        .filter(|i| i.built)
        .filter_map(|i| i.each.as_ref())
        .find(|e| e.id == key)
}

fn each_choice(each: &cad_tools::Each, v: &Value) -> Result<&'static str, super::Refusal> {
    let choices = || each.choices.iter().filter(|c| c.built);
    v.as_str()
        .and_then(|s| choices().find(|c| c.id == s || c.label.english().eq_ignore_ascii_case(s)))
        .map(|c| c.id)
        .ok_or_else(|| {
            format!(
                "{}: {v} is not one of {}",
                each.id,
                choices().map(|c| c.id).collect::<Vec<_>>().join(", ")
            )
            .into()
        })
}

/// The tools a script is offered, by their short ids: what the app makes new
/// (a Bridge Curve is retired for the 3D sketch's, and is only edited).
pub(super) fn offered() -> impl Iterator<Item = (&'static str, &'static Tool)> {
    cad_tools::ALL
        .iter()
        .copied()
        .filter(|t| t.id != cad_tools::BRIDGE_CURVE.id)
        .filter_map(|t| Some((t.id.strip_prefix("feature.")?, t)))
}

/// The tool a script makes a feature with, as [`tool_named`] finds it.
pub(super) fn tool_to_make(said: &str) -> Result<&'static Tool, String> {
    let tool = tool_named(said)?;
    match offered().any(|(_, t)| t.id == tool.id) {
        true => Ok(tool),
        false => Err(format!("{} makes no new ones", tool.title)),
    }
}

/// What `feature.make` is given, a tool named by what it starts as (a
/// chamfer, a lofted surface) being that tool with that chosen
/// (`cad_script::tools::ALIASES`), as the app's own command for it is.
fn unaliased(args: &Value) -> std::borrow::Cow<'_, Value> {
    use std::borrow::Cow;
    let Some((tool, option, choice)) = text(args, "tool").and_then(cad_script::tools::alias) else {
        return Cow::Borrowed(args);
    };
    let mut args = args.clone();
    if let Some(o) = args.as_object_mut() {
        o.insert("tool".into(), json!(tool));
        o.entry(option).or_insert(json!(choice));
    }
    Cow::Owned(args)
}

/// The tool a script names: its id, with or without its area, its title, or
/// a name it starts under.
pub(super) fn tool_named(said: &str) -> Result<&'static Tool, String> {
    let said = said.trim();
    let said = cad_script::tools::alias(said).map_or(said, |(tool, ..)| tool);
    cad_tools::ALL
        .iter()
        .copied()
        .filter(|t| t.id.starts_with("feature."))
        .find(|t| {
            t.id == said
                || t.id.strip_prefix("feature.") == Some(said)
                || t.title.english().eq_ignore_ascii_case(said)
        })
        .ok_or_else(|| {
            if let Some(how) = kind_made_by(said) {
                return format!("There is no tool called {said}: {how}");
            }
            format!(
                "There is no tool called {said}: {}",
                cad_script::search::instead_of_tool(said)
            )
        })
}

/// How a feature doc.tree lists as `kind` is made, where that is no tool's
/// name: a cut or a surface made by the tool with its operation or result
/// set so.
fn kind_made_by(kind: &str) -> Option<String> {
    let (tool, want) = match kind {
        "velar_fill" => ("velar", None),
        k => match (k.strip_prefix("cut_"), k.strip_prefix("surface_")) {
            (Some(t), _) => (t, Some("cut")),
            (_, Some(t)) => (t, Some("surface")),
            _ => return None,
        },
    };
    let (id, t) = offered().find(|(id, _)| *id == tool)?;
    let Some(want) = want else {
        return Some(format!(
            "that is doc.tree's word for what the tool {id} makes"
        ));
    };
    let option = t.options.iter().find(|o| match &o.kind {
        cad_tools::OptKind::OneOf { choices, .. } => choices.iter().any(|c| c.id == want),
        _ => false,
    })?;
    Some(format!(
        "that is doc.tree's word for what the tool {id} makes with {} {want}",
        option.id
    ))
}

/// What a feature's build said of itself failing; `None`, it built.
fn failure_of(result: &[RecomputeFailure], feature: &ObjectName) -> Option<Refused> {
    result
        .iter()
        .find(|f| &f.object == feature)
        .map(|f| Refused {
            why: f.message.english(),
            detail: Some(f.raw.clone()).filter(|r| !r.trim().is_empty()),
        })
}

/// Whether what was made fails with one of these messages of the catalogue,
/// by id: what a script is told besides must not depend on the wording.
fn failed_with(made: &pfeature::FeatureResult, ids: &[&str]) -> bool {
    made.recompute
        .failures
        .iter()
        .filter(|f| f.object == made.feature)
        .any(|f| f.message.id().is_some_and(|id| ids.contains(&id)))
}

/// The features that fail now, each with why.
pub(super) fn failing(tree: &DocumentState) -> Vec<Value> {
    use cad_core::document::ObjectStatus;
    tree.part
        .iter()
        .flat_map(|p| &p.features)
        .filter_map(|f| match &f.status {
            ObjectStatus::Error { message, .. } => {
                Some(json!({ "feature": f.label, "why": message }))
            }
            _ => None,
        })
        .collect()
}

/// A feature as it stands, answered for one made or changed.
fn feature_said(tree: &DocumentState, feature: &ObjectName) -> Map<String, Value> {
    let mut o = Map::new();
    let row = tree
        .part
        .iter()
        .flat_map(|p| &p.features)
        .find(|f| &f.name == feature);
    o.insert(
        "feature".into(),
        json!(row.map_or(feature.as_str(), |f| f.label.as_str())),
    );
    o.insert("id".into(), json!(feature));
    if let Some(p) = &tree.part {
        o.insert(
            "bodies".into(),
            json!(p.bodies.iter().map(|b| &b.label).collect::<Vec<_>>()),
        );
    }
    let failed = failing(tree);
    if !failed.is_empty() {
        o.insert("failing".into(), Value::Array(failed));
    }
    o
}

/// What became of the part's bodies between two trees, by their lasting ids:
/// those made, those changed, those gone (merged into another, or cut away),
/// and what the rest are called now where a name moved to another, so the
/// next call finds them. Nothing where nothing did.
pub(super) fn bodies_became(
    before: &DocumentState,
    after: &DocumentState,
    o: &mut Map<String, Value>,
) {
    let of = |t: &'_ DocumentState| t.part.as_ref().map_or(vec![], |p| p.bodies.clone());
    let (was, now) = (of(before), of(after));
    let find = |list: &[cad_core::document::Body], id: &ObjectName| {
        list.iter().find(|b| &b.id == id).cloned()
    };
    let mut put = |key: &str, labels: Vec<String>| {
        if !labels.is_empty() {
            o.insert(key.into(), json!(labels));
        }
    };
    put(
        "made",
        now.iter()
            .filter(|b| find(&was, &b.id).is_none())
            .map(|b| b.label.clone())
            .collect(),
    );
    // the engine's name for a body's state is the feature that last changed
    // it, with the body's id beside it while that feature changed others too:
    // the id comes and goes as they are changed later, and says nothing of
    // this one
    let state = |b: &cad_core::document::Body| {
        let n = b.name.as_str();
        n.split_once(':')
            .map_or(n, |(feature, _)| feature)
            .to_owned()
    };
    put(
        "changed",
        now.iter()
            .filter(|b| find(&was, &b.id).is_some_and(|w| state(&w) != state(b)))
            .map(|b| b.label.clone())
            .collect(),
    );
    put(
        "gone",
        was.iter()
            .filter(|b| find(&now, &b.id).is_none())
            .map(|b| b.label.clone())
            .collect(),
    );
    let renamed: Map<String, Value> = now
        .iter()
        .filter_map(|b| {
            let w = find(&was, &b.id)?;
            (w.label != b.label).then(|| (w.label, json!(b.label)))
        })
        .collect();
    if !renamed.is_empty() {
        o.insert("renamed".into(), Value::Object(renamed));
    }
}

/// `why` a tool was not given what it takes, with what it does take.
/// Why `key` is not taken under the options given: the options it is taken
/// under, where it says (`only`).
fn not_asked(tool: &Tool, key: &str, only: Option<&[cad_tools::When]>) -> String {
    match only.map(|w| cad_tools::script::only_with(tool, w, cad_tools::script::Spelling::Command))
    {
        Some(with) if !with.is_empty() => format!("{key} applies only with {with}"),
        _ => format!("{key} is not asked for with those options"),
    }
}

fn taught(tool: &'static Tool, why: impl Into<String>) -> Refused {
    Refused {
        why: why.into(),
        detail: Some(cad_script::lay::tool_brief(&super::app::tool_said(tool))),
    }
}

/// What is wrong with what was asked, as far as it shows without the engine
/// and the model: said before anything the user has open is finished for it.
pub(crate) fn check(action: &str, args: &Value, tree: &DocumentState) -> Done<()> {
    let values = |text: &str, angle: bool| value_in(tree, text, angle);
    match action {
        "feature.make" => {
            let args = &*unaliased(args);
            let tool = tool_to_make(need(args, "tool")?)?;
            for (key, v) in given(args)? {
                check_key(tool, &key, &v, &values).map_err(|e| taught(tool, e.english()))?;
            }
            Ok(())
        }
        "sketch.make" => {
            // a 3D sketch's in space (on=space, or no on in Freeform), its
            // shapes [x, y, z]; on a plane of one (in Freeform) as on a plane
            let free = tree
                .part
                .as_ref()
                .is_some_and(|p| p.mode == cad_core::document::PartMode::Free);
            let on = args.get("on").filter(|v| !v.is_null());
            let space = on
                .and_then(Value::as_str)
                .is_some_and(|t| t.trim().eq_ignore_ascii_case("space"));
            let blank = SketchState::default();
            let mut d = if space || free && on.is_none() {
                Drawing::of_space(&blank, None)
            } else if free {
                Drawing::of_space(&blank, Some([[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]))
            } else {
                Drawing::default()
            };
            let list = |key: &str| args.get(key).filter(|v| !v.is_null());
            if let Some(v) = list("shapes") {
                d.shapes(v)?;
            }
            // what the model brings in has names only once it is in
            if list("project").is_none() {
                if let Some(v) = list("relations") {
                    // the model's elements named in them, as they will be
                    // once linked in (`link_model`)
                    for t in model_texts(&d, v) {
                        d.name_external(&t, GeoId(-3), false);
                    }
                    d.relations(v)?;
                }
                if let Some(v) = list("dimensions") {
                    d.dimensions_of(v, &values)?;
                }
            }
            Ok(())
        }
        "sketch.change" => {
            // the tree does not say whether the sketch is a 3D one: shapes
            // that are a flat sketch's or a 3D sketch's in space pass here
            if let Some(v) = args.get("shapes").filter(|v| !v.is_null())
                && let Err(flat) = Drawing::default().shapes(v)
                && Drawing::of_space(&SketchState::default(), None)
                    .shapes(v)
                    .is_err()
            {
                return Err(flat.into());
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Before an input's id that is a word of the action's own.
const INPUTS: &str = "inputs.";

/// How a script says the input `id`.
pub(super) fn input_said(id: &str) -> String {
    match id {
        "tool" | "name" | "feature" => format!("{INPUTS}{id}"),
        id => id.to_owned(),
    }
}

/// What a tool is given, its inputs, params and options said together or
/// apart.
fn given(args: &Value) -> Result<Map<String, Value>, String> {
    let mut given: Map<String, Value> = Map::new();
    for (key, v) in args.as_object().into_iter().flatten() {
        match key.as_str() {
            "tool" | "name" | "feature" => {}
            "inputs" | "params" | "options" => match v {
                Value::Object(o) => given.extend(o.clone()),
                Value::Null => {}
                v => return Err(format!("{key}: {v} is not an object")),
            },
            // an input whose id is one of those words (a cut's tool)
            key => {
                let key = key.strip_prefix(INPUTS).unwrap_or(key);
                given.insert(key.to_owned(), v.clone());
            }
        }
    }
    Ok(given)
}

/// Whether `tool` takes `key`, and a value or a choice of it is one.
fn check_key(
    tool: &Tool,
    key: &str,
    v: &Value,
    values: cad_script::sketch::Values,
) -> Result<(), super::Refusal> {
    if tool.inputs.iter().any(|i| i.built && i.id == key) {
        return Ok(());
    }
    if let Some(p) = tool.params.iter().find(|p| p.id == key)
        && !is_switch(tool, key, v)
    {
        return value(v, p.kind == ParamKind::Angle, values)
            .map(|_| ())
            .map_err(|e| format!("{key}: {e}").into());
    }
    if let Some(o) = tool.options.iter().find(|o| o.id == key) {
        return option_value(o, v).map(|_| ()).map_err(Into::into);
    }
    if let Some(each) = each_of(tool, key) {
        return each_choice(each, v).map(|_| ());
    }
    if key == REVERSE && has_reverse(tool) {
        return v
            .as_bool()
            .map(|_| ())
            .ok_or_else(|| "reverse is true or false".into());
    }
    // what it picks, named, where a word was not one of them: a knit's
    // `bodies` was refused without saying it picks `surfaces`
    let mut picks: Vec<String> = tool
        .inputs
        .iter()
        .filter(|i| i.built)
        .map(|i| input_said(i.id).to_owned())
        .collect();
    picks.dedup();
    let title = tool.title.english();
    // Cut is what splits bodies: a sketch's shape is cut out by an extrude
    if tool.id == "feature.cut_bodies" && matches!(key, "profile" | "distance" | "depth" | "end") {
        return Err(format!(
            "{title} splits bodies and has no {key}: to cut a sketch's shape out, tool=extrude operation=cut"
        )
        .into());
    }
    match picks.as_slice() {
        [] => Err(format!("{title} has no {key}").into()),
        [one] => Err(format!("{title} has no {key}: it picks {one}").into()),
        many => Err(format!("{title} has no {key}: it picks {}", many.join(", ")).into()),
    }
}

/// What a text comes to among a document's variables: a number with its
/// unit, or an expression.
fn value_in(tree: &DocumentState, text: &str, angle: bool) -> Result<f64, String> {
    let kind = if angle {
        expr::Kind::Angle
    } else {
        expr::Kind::Length
    };
    expr::value_of(text, kind, &|n| tree.variable_value(n)).map_err(|e| format!("{text}: {e}"))
}

/// The actions `model.change` runs, each with the name of its step of Undo
/// and what it says while it runs.
pub(crate) fn steps(action: &str, args: &Value) -> Option<(String, &'static str)> {
    let of = |key: &str| text(args, key).unwrap_or_default().to_owned();
    Some(match action {
        "sketch.make" => ("New Sketch".into(), "Building the sketch"),
        "sketch.change" => (
            curves_step(args).unwrap_or_else(|| format!("Edit {}", of("sketch"))),
            "Rebuilding",
        ),
        "feature.make" => (
            tool_named(&of("tool"))
                .map_or_else(|_| "Feature".into(), |t| t.title.english().to_owned()),
            "Building",
        ),
        "feature.change" => (format!("Edit {}", of("feature")), "Rebuilding"),
        "feature.delete" => ("Delete".into(), "Deleting"),
        "feature.move" => (format!("Move {}", of("feature")), "Rebuilding"),
        "feature.suppress" => (
            if args.get("suppress").and_then(Value::as_bool) == Some(false) {
                "Unsuppress".into()
            } else {
                "Suppress".into()
            },
            "Rebuilding",
        ),
        "feature.rename" => ("Rename".into(), "Renaming"),
        "feature.roll" => ("Move Rollback Bar".into(), "Rebuilding"),
        "variable.set" => ("Edit Variable".into(), "Rebuilding"),
        "variable.delete" => ("Delete Variable".into(), "Rebuilding"),
        "configuration.make" => ("Add Configuration".into(), "Rebuilding"),
        "configuration.change" => ("Edit Configuration".into(), "Rebuilding"),
        "configuration.delete" => ("Delete Configuration".into(), "Rebuilding"),
        // what shows, not a change
        "configuration.show" => (
            crate::app_state::configurations::SHOW_STEP.english().into(),
            "Rebuilding",
        ),
        "property.set" => ("Edit Property".into(), "Saving the property"),
        "property.make" => ("Add Property".into(), "Saving the property"),
        "property.delete" => ("Delete Property".into(), "Saving the property"),
        "body.rename" => ("Rename".into(), "Renaming"),
        "component.insert" => ("Insert Components".into(), "Inserting components"),
        "component.move" => ("Move Component".into(), "Moving"),
        "component.fix" => (
            if args.get("fixed").and_then(Value::as_bool) == Some(false) {
                "Float".into()
            } else {
                "Fix".into()
            },
            "Fixing",
        ),
        // what shows, not a change
        "component.show" => (
            if args.get("show").and_then(Value::as_bool) == Some(false) {
                cad_core::assembly::HIDE_STEP.into()
            } else {
                cad_core::assembly::SHOW_STEP.into()
            },
            "Showing",
        ),
        "component.mesh" => (cad_core::assembly::MESH_STEP.into(), "Meshing"),
        "component.pattern" => ("Component Pattern".into(), "Patterning"),
        "component.copy" => ("Copy Components".into(), "Copying"),
        "component.delete" => ("Delete".into(), "Deleting"),
        "component.replace" => ("Replace Components".into(), "Replacing"),
        "component.configuration" => ("Use Configuration".into(), "Rebuilding"),
        "component.arguments" => ("Set Arguments".into(), "Rebuilding"),
        "component.rename" => ("Rename".into(), "Renaming"),
        "mate.make" => (
            super::assembly::kind_of(&of("kind"))
                .map_or_else(|_| "Mate".into(), |k| k.display_name().to_owned()),
            "Solving",
        ),
        "mate.change" => (format!("Edit {}", of("mate")), "Solving"),
        "mate.delete" => ("Delete".into(), "Solving"),
        "mate.suppress" => (
            if args.get("suppress").and_then(Value::as_bool) == Some(false) {
                "Unsuppress".into()
            } else {
                "Suppress".into()
            },
            "Solving",
        ),
        _ => return None,
    })
}

/// Whether the engine makes an action's step of Undo itself, whole or not at
/// all, and takes none of it inside another.
pub(crate) fn own_step(action: &str) -> bool {
    matches!(
        action,
        "feature.delete" | "feature.move" | "feature.suppress"
    )
}

/// Runs a change in the transaction open round it; what it answers.
pub(crate) async fn run(k: &KernelClient, ctx: &Ctx, action: &str, args: &Value) -> Done<Value> {
    if let Some(done) = super::model::run(k, ctx, action, args).await {
        return done;
    }
    if action.starts_with("component.") || action.starts_with("mate.") {
        return super::assembly::run(k, ctx, action, args).await;
    }
    match action {
        "sketch.make" => sketch_make(k, ctx, args).await,
        "sketch.change" => sketch_change(k, ctx, args).await,
        "feature.make" => feature_make(k, ctx, args).await,
        "feature.change" => feature_change(k, ctx, args).await,
        "feature.delete" => feature_delete(k, ctx, args).await,
        "feature.move" => feature_move(k, ctx, args).await,
        "feature.suppress" => feature_suppress(k, ctx, args).await,
        "feature.rename" => feature_rename(k, ctx, args).await,
        "feature.roll" => feature_roll(k, ctx, args).await,
        _ => Err(format!("{action} is no change to a part").into()),
    }
}

async fn feature_make(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let args = &*unaliased(args);
    let tool = tool_to_make(need(args, "tool")?)?;
    if let Some(name) = text(args, "name") {
        ctx.name_free(name, None)?;
    }
    let mut expressions = BTreeMap::new();
    let call = ctx
        .call(k, tool, args, ToolCall::of(tool), &mut expressions)
        .await?;
    let params = call.params.clone();
    let asked = call.clone();
    // the edges a fillet or chamfer takes with those picked, as it runs on
    // round a smooth run, found before it is built
    let ran_on = ran_on(k, ctx, tool, &call).await;
    let made = k
        .feature_create(pfeature::CreateParams {
            doc: ctx.doc,
            call,
            label: text(args, "name").map(str::to_owned),
            scope: Default::default(),
            expressions,
            progress: None,
        })
        .await?;
    if let Some(mut e) = failure_of(&made.recompute.failures, &made.feature) {
        // the way it goes is its value's sign
        if tool.id == "feature.extrude"
            && failed_with(
                &made,
                &[
                    "features-bodies-the-cut-does-not-touch-the",
                    "features-bodies-the-cut-does-not-touch-the-2",
                ],
            )
            && let Some(d) = params.get("distance")
        {
            e.why = format!("{}. It goes the other way with distance {}", e.why, -d);
        }
        if let Some(which) = not_fitting(&made, &asked.inputs) {
            e.why = format!("{} {which}", e.why);
        }
        // a script's Reverse
        if has_reverse(tool)
            && failed_with(
                &made,
                &[
                    "features-extrude-that-point-is-how-the-profile",
                    "features-extrude-the-body-is-behind-the-profile",
                    "features-extrude-that-face-is-behind-the-profile",
                ],
            )
        {
            e.why = format!("{} (reverse=true)", e.why.trim_end_matches('.'));
        }
        // how a script picks them
        if failed_with(
            &made,
            &[
                "features-profile-its-curves-meet-three-or-more",
                "features-profile-a-region-picked-is-no-longer",
                "features-resolve-a-region-picked-is-no-longer",
            ],
        ) {
            e.why = format!(
                "{} Give each as {{object, inside: [x, y]}}. sketch.get lists them with a point inside each.",
                e.why
            );
        }
        return Err(e);
    }
    let refused = refused_picks(&made);
    if !refused.is_empty() {
        return Err(format!("{}: {}", tool.title, refused.join("; ")).into());
    }
    let tree = k.doc_tree(ctx.doc).await?;
    let mut o = feature_said(&tree, &made.feature);
    if !params.is_empty() {
        o.insert("params".into(), json!(params));
    }
    if let Some(op) = made.operation {
        o.insert("operation".into(), json!(op));
    }
    bodies_became(&ctx.tree, &tree, &mut o);
    super::came_to::say(k, ctx, &tree, &made, &asked, &mut o).await;
    if !ran_on.is_empty() {
        let more = format!(
            "It went on round {} more {}, which meet those picked smoothly: a round follows a \
             smooth run of edges to its ends",
            ran_on.len(),
            if ran_on.len() == 1 { "edge" } else { "edges" }
        );
        let note = match o.get("note").and_then(Value::as_str) {
            Some(n) => format!("{n}. {more}"),
            None => more,
        };
        o.insert("note".into(), json!(note));
        o.insert("ran_on".into(), json!(ran_on));
    }
    Ok(Value::Object(o))
}

/// The edges a fillet or chamfer of `call` rounds that were not picked: the
/// rest of each picked edge's smooth (tangent) run, which the build follows
/// to its ends. Named as the part names them now, before it is built. Empty
/// for any other tool, or where the engine cannot say.
async fn ran_on(k: &KernelClient, ctx: &Ctx, tool: &Tool, call: &ToolCall) -> Vec<String> {
    if tool.id != cad_tools::FILLET.id {
        return vec![];
    }
    let picked: Vec<&PickRef> = call
        .input("edges")
        .iter()
        .filter(|p| Kind::of(p.element.as_str()) == Some(Kind::Edge))
        .collect();
    let mut more: Vec<String> = vec![];
    for p in &picked {
        let Ok(run) = k
            .shape_edge_run(cad_protocol::methods::shape::EdgeRunParams {
                doc: ctx.doc,
                object: p.object.clone(),
                element: p.element.clone(),
                mode: cad_protocol::methods::shape::RunMode::Tangent,
            })
            .await
        else {
            return vec![];
        };
        for e in run.edges {
            let name = e.as_str().to_owned();
            if !picked.iter().any(|q| q.element == e) && !more.contains(&name) {
                more.push(name);
            }
        }
    }
    more
}

/// Which edges of a fillet or chamfer that does not fit do not fit, by name,
/// as the engine found them one by one: it stops after a second, so the rest
/// are not said to fit. Edges whose faces meet smoothly, with no corner to
/// round, are said apart.
fn not_fitting(
    made: &pfeature::FeatureResult,
    inputs: &BTreeMap<String, Vec<PickRef>>,
) -> Option<String> {
    use cad_tools::Verdict;
    const NAMED: usize = 12;
    let all: usize = inputs.values().map(Vec::len).sum();
    let found = |word: &str| -> Vec<&str> {
        made.verdicts
            .iter()
            .filter_map(|(input, list)| Some((inputs.get(input)?, list)))
            .flat_map(|(picks, list)| picks.iter().zip(list))
            .filter(|(_, v)| matches!(v, Verdict::Refused { reason } if reason == word))
            .map(|(p, _)| p.element.as_str())
            .collect()
    };
    let listed = |found: Vec<&str>| {
        let mut which = found[..found.len().min(NAMED)].join(", ");
        if found.len() > NAMED {
            which = format!("{which} and {} more", found.len() - NAMED);
        }
        which
    };
    let (unfit, smooth) = (found("does not fit"), found("no corner to round"));
    if all < 2 || (unfit.is_empty() && smooth.is_empty()) {
        return None;
    }
    let mut said = vec![];
    if !unfit.is_empty() {
        said.push(format!(
            "At least these do not fit on their own: {}.",
            listed(unfit)
        ));
    }
    if !smooth.is_empty() {
        said.push(format!(
            "These have no corner to round: {}.",
            listed(smooth)
        ));
    }
    Some(said.join(" "))
}

/// What the engine would not take of a call's picks, each by its input and
/// place, counted from 1. What several say alike after their own numbers
/// (`; it must run within 0.01 mm`) is said once, on the first.
fn refused_picks(made: &pfeature::FeatureResult) -> Vec<String> {
    use cad_tools::Verdict;
    let mut said_tails: Vec<String> = vec![];
    let mut out = vec![];
    for (input, list) in &made.verdicts {
        for (i, v) in list.iter().enumerate() {
            let (Verdict::Refused { reason } | Verdict::Lost { reason }) = v else {
                continue;
            };
            // the Terminal's answer: English
            let reason = reason.english();
            let reason = match reason.rsplit_once("; ") {
                Some((head, tail)) if said_tails.iter().any(|t| t == tail) => head.to_owned(),
                Some((_, tail)) => {
                    said_tails.push(tail.to_owned());
                    reason.clone()
                }
                None => reason.clone(),
            };
            out.push(format!("{input} {}: {reason}", i + 1));
        }
    }
    out
}

/// In Freeform, the body `said` names whose note holds: what feature.get and
/// feature.change reach the tool that made it by (`part.remake`). None
/// outside Freeform, or for what is not a body.
/// A Freeform answer's bodies as the part holds them once the tool folded
/// into the Base at the commit: a body a tool changed keeps its name there
/// (a Knit's of its first surface: `name` named nothing), where the answer,
/// read before the fold, called it after the tool. `before` is the part as
/// the request found it, `after` once it was committed.
pub(super) fn free_answer(before: &DocumentState, after: &DocumentState, v: &mut Value) {
    use cad_core::document::PartMode;
    let (Some(was), Some(now)) = (before.part.as_ref(), after.part.as_ref()) else {
        return;
    };
    let Some(o) = v.as_object_mut() else {
        return;
    };
    if now.mode != PartMode::Free || !o.contains_key("bodies") {
        return;
    }
    let id = |b: &cad_core::document::Body| {
        if b.id.as_str().is_empty() {
            b.name.clone()
        } else {
            b.id.clone()
        }
    };
    let had: Vec<(ObjectName, &cad_core::document::Body)> =
        was.bodies.iter().map(|b| (id(b), b)).collect();
    let list = |names: Vec<&str>| Value::Array(names.into_iter().map(|n| json!(n)).collect());
    o.insert(
        "bodies".into(),
        list(now.bodies.iter().map(|b| b.label.as_str()).collect()),
    );
    let made: Vec<&str> = now
        .bodies
        .iter()
        .filter(|b| !had.iter().any(|(i, _)| *i == id(b)))
        .map(|b| b.label.as_str())
        .collect();
    // what the answer before the fold said the tool changed, took or renamed
    // and is still there: what it changed (a body keeps its name in the Base)
    let said: Vec<String> = ["changed", "gone"]
        .iter()
        .filter_map(|k| o.get(*k).and_then(Value::as_array))
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .chain(
            o.get("renamed")
                .and_then(Value::as_object)
                .into_iter()
                .flat_map(|m| m.keys().cloned()),
        )
        .collect();
    let changed: Vec<&str> = now
        .bodies
        .iter()
        .filter(|b| {
            had.iter().any(|(i, w)| {
                *i == id(b) && (w.name != b.name || said.iter().any(|n| *n == w.label))
            })
        })
        .map(|b| b.label.as_str())
        .collect();
    let gone: Vec<&str> = had
        .iter()
        .filter(|(i, _)| !now.bodies.iter().any(|b| id(b) == *i))
        .map(|(_, w)| w.label.as_str())
        .collect();
    for (key, names) in [("made", made), ("changed", changed), ("gone", gone)] {
        if names.is_empty() {
            o.remove(key);
        } else {
            o.insert(key.into(), list(names));
        }
    }
    // no body is renamed after a tool in Freeform
    o.remove("renamed");
}

pub(super) fn noted_body(ctx: &Ctx, said: &str) -> Done<Option<cad_core::document::Body>> {
    let free = ctx
        .tree
        .part
        .as_ref()
        .is_some_and(|p| p.mode == cad_core::document::PartMode::Free);
    if !free {
        return Ok(None);
    }
    let Ok(b) = ctx.body(said) else {
        return Ok(None);
    };
    match &b.made {
        Some(_) => Ok(Some(b)),
        None => Err(format!(
            "{} keeps no note of how it was made: a tool changed it since, or it took another \
             body away (help freeform)",
            b.label
        )
        .into()),
    }
}

async fn feature_change(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    if let Some(body) = noted_body(ctx, need(args, "feature")?)? {
        // the tool that made it back after the Base, inside this request's
        // step, which folds it in again with the body's name and looks
        let remade = k.part_remake(ctx.doc, body.id.clone()).await?;
        let tree = k.doc_tree(ctx.doc).await?;
        let remade_ctx = Ctx::new(ctx.doc, tree, ctx.mesh);
        let mut out = feature_changed(k, &remade_ctx, args, remade.feature).await?;
        out["feature"] = json!(body.label);
        return Ok(out);
    }
    let feature = ctx.feature(need(args, "feature")?)?;
    // past the rollback bar it is not built, nor what it picks: a refusal
    // then says why it may be
    let past = ctx.part().ok().and_then(|p| {
        let at = |n: &ObjectName| {
            p.features
                .iter()
                .position(|f| &f.name == n || f.children.contains(n))
        };
        let bar = at(p.tip.as_ref()?)?;
        (at(&feature)? > bar).then(|| ctx.called(&feature))
    });
    let said = |mut e: Refused| {
        if let Some(f) = &past {
            e.why = format!(
                "{}. {f} is after the rollback bar, where nothing is built: feature.roll \
                 after={f} first",
                e.why.trim_end_matches('.')
            );
        }
        e
    };
    feature_changed(k, ctx, args, feature).await.map_err(said)
}

async fn feature_changed(
    k: &KernelClient,
    ctx: &Ctx,
    args: &Value,
    feature: ObjectName,
) -> Done<Value> {
    if let Some(name) = text(args, "name") {
        ctx.name_free(name, Some(&feature))?;
    }
    let got = k
        .feature_get(pfeature::GetParams {
            doc: ctx.doc,
            feature: feature.clone(),
        })
        .await?;
    let was = got
        .call
        .ok_or_else(|| format!("{} cannot be changed by a script", got.label))?;
    let tool = tool_named(&was.tool)?;
    let mut expressions = got.expressions;
    // what it picks is on the part before it: looked for there; an Import's
    // are the bodies it brings, which are not there before it.
    // In Freeform the part before a noted body's tool, remade after the Base,
    // is the part as it is: there is no rollback bar to move, and asking for
    // it refused every change of what the tool picks
    let import = tool.id == cad_tools::IMPORT.id;
    let free = ctx
        .tree
        .part
        .as_ref()
        .is_some_and(|p| p.mode == cad_core::document::PartMode::Free);
    let finds = !import
        && !free
        && args.as_object().is_some_and(|o| {
            o.iter().any(|(key, v)| {
                key == "inputs" || tool.inputs.iter().any(|i| i.id == key) && !v.is_string()
            })
        });
    let tip = ctx.part()?.tip.clone();
    let before = if finds {
        let tree = k
            .feature_set_tip(pfeature::SetTipParams {
                doc: ctx.doc,
                feature: Some(feature.clone()),
                before: true,
            })
            .await?;
        Some(Ctx::new(ctx.doc, tree, ctx.mesh))
    } else {
        None
    };
    // the bodies an Import brings now, by their lasting names
    let brought: Vec<ObjectName> = was
        .input("bodies")
        .iter()
        .map(|p| p.object.clone())
        .collect();
    let mut call = ctx_call(
        before.as_ref().unwrap_or(ctx),
        k,
        tool,
        args,
        was,
        &mut expressions,
    )
    .await?;
    if import {
        kept_by_lasting_name(ctx, &mut call, &brought, &got.label)?;
    }
    if before.is_some() {
        k.feature_set_tip(pfeature::SetTipParams {
            doc: ctx.doc,
            feature: tip,
            before: false,
        })
        .await?;
    }
    let params = call.params.clone();
    let asked = call.clone();
    let made = k
        .feature_update(pfeature::UpdateParams {
            doc: ctx.doc,
            feature: feature.clone(),
            call,
            scope: Default::default(),
            expressions,
            progress: None,
        })
        .await?;
    if let Some(e) = failure_of(&made.recompute.failures, &made.feature) {
        return Err(e);
    }
    let refused = refused_picks(&made);
    if !refused.is_empty() {
        return Err(format!("{}: {}", tool.title, refused.join("; ")).into());
    }
    if let Some(name) = text(args, "name") {
        k.object_set_label(ctx.doc, &made.feature, name).await?;
    }
    let tree = k.doc_tree(ctx.doc).await?;
    let mut o = feature_said(&tree, &made.feature);
    if !params.is_empty() {
        o.insert("params".into(), json!(params));
    }
    if let Some(op) = made.operation {
        o.insert("operation".into(), json!(op));
    }
    bodies_became(&ctx.tree, &tree, &mut o);
    super::came_to::say(k, ctx, &tree, &made, &asked, &mut o).await;
    Ok(Value::Object(o))
}

/// An Import's bodies, named as they are at the bar, by the lasting names
/// it keeps them by (`Body::id`): those it brings now that are not among them
/// it leaves out. Refused for a body it does not bring, which would leave
/// out every one it does.
fn kept_by_lasting_name(
    ctx: &Ctx,
    call: &mut ToolCall,
    brought: &[ObjectName],
    import: &str,
) -> Done<()> {
    let bodies: Vec<&cad_core::document::Body> =
        ctx.tree.part.iter().flat_map(|p| &p.bodies).collect();
    let Some(picks) = call.inputs.get_mut("bodies") else {
        return Ok(());
    };
    for p in picks {
        let b = bodies
            .iter()
            .find(|b| b.name == p.object && !b.id.as_str().is_empty());
        if let Some(b) = b {
            p.object = b.id.clone();
        }
        if !brought.contains(&p.object) {
            return Err(format!(
                "{} is not one of the bodies {import} brings: name those it is to keep",
                b.map_or_else(|| ctx.called(&p.object), |b| b.label.clone())
            )
            .into());
        }
    }
    Ok(())
}

async fn ctx_call(
    ctx: &Ctx,
    k: &KernelClient,
    tool: &'static Tool,
    args: &Value,
    was: ToolCall,
    expressions: &mut BTreeMap<String, String>,
) -> Done<ToolCall> {
    ctx.call(k, tool, args, was, expressions).await
}

async fn feature_delete(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let objects = names(args.get("features"))?
        .iter()
        .map(|n| ctx.feature(n))
        .collect::<Done<Vec<_>>>()?;
    if objects.is_empty() {
        return Err("No features were given".into());
    }
    let anyway = args.get("break").and_then(Value::as_bool) == Some(true);
    let r = k
        .part_delete_features(cad_protocol::methods::part::DeleteFeaturesParams {
            doc: ctx.doc,
            objects,
            ask: !anyway,
            name: None,
        })
        .await?;
    let breaks: Vec<String> = r.breaks.iter().map(|b| b.label.clone()).collect();
    match r.tree {
        None => Err(format!(
            "That would break {}: pass break=true to delete it all the same",
            breaks.join(", ")
        )
        .into()),
        Some(tree) => {
            let mut o = Map::new();
            o.insert("broke".into(), json!(breaks));
            o.insert(
                "bodies".into(),
                json!(
                    tree.part
                        .iter()
                        .flat_map(|p| &p.bodies)
                        .map(|b| &b.label)
                        .collect::<Vec<_>>()
                ),
            );
            Ok(Value::Object(o))
        }
    }
}

async fn feature_move(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let feature = ctx.feature(need(args, "feature")?)?;
    let after = match text(args, "after") {
        Some(a) => Some(ctx.feature(a)?),
        None => None,
    };
    let tree = k
        .feature_move(pfeature::MoveParams {
            doc: ctx.doc,
            feature: feature.clone(),
            after,
            library_step: None,
            through: None,
        })
        .await?;
    Ok(Value::Object(feature_said(&tree, &feature)))
}

async fn feature_suppress(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let features = names(args.get("features"))?
        .iter()
        .map(|n| ctx.feature(n))
        .collect::<Done<Vec<_>>>()?;
    let Some(first) = features.first().cloned() else {
        return Err("No features were given".into());
    };
    let suppressed = args.get("suppress").and_then(Value::as_bool) != Some(false);
    let tree = k
        .feature_suppress(pfeature::SuppressParams {
            doc: ctx.doc,
            features,
            suppressed,
        })
        .await?;
    let mut o = feature_said(&tree, &first);
    o.remove("id");
    o.remove("feature");
    o.insert(
        "suppressed".into(),
        json!(
            tree.part
                .iter()
                .flat_map(|p| &p.features)
                .filter(|f| f.suppressed)
                .map(|f| &f.label)
                .collect::<Vec<_>>()
        ),
    );
    Ok(Value::Object(o))
}

async fn feature_rename(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let feature = ctx.feature(need(args, "feature")?)?;
    ctx.name_free(need(args, "name")?, Some(&feature))?;
    k.object_set_label(ctx.doc, &feature, need(args, "name")?)
        .await?;
    Ok(Value::Null)
}

async fn feature_roll(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let tip = match text(args, "after") {
        Some("end") => ctx.part()?.features.last().map(|f| f.name.clone()),
        Some("start") => None,
        Some(a) => Some(ctx.feature(a)?),
        None => return Err("after is a feature, start or end".into()),
    };
    let tree = k
        .feature_set_tip(pfeature::SetTipParams {
            doc: ctx.doc,
            feature: tip,
            before: false,
        })
        .await?;
    Ok(json!({
        "after": tree.part.as_ref().and_then(|p| p.tip.as_ref()).map(|t| ctx.called(t)),
        "failing": failing(&tree),
    }))
}

/// The plane or flat face a sketch goes on.
async fn support(k: &KernelClient, ctx: &Ctx, v: &Value) -> Done<psketch::SketchSupport> {
    let mut on = ctx.picks(k, v, Some(Kind::Face), false).await?;
    if on.len() != 1 {
        return Err(format!("on is one plane or flat face, and {} were found", on.len()).into());
    }
    let on = on.remove(0);
    Ok(psketch::SketchSupport::Face {
        object: on.object,
        element: on.element,
    })
}

/// How what a request draws reaches its sketch: as it is (a sketch on a
/// plane), on a plane of a 3D sketch, lifted into space on it, or given in
/// space.
enum Lift {
    Flat,
    Plane(Lens),
    Space,
}

impl Lift {
    /// A 3D sketch's (the Curves'), drawn on the plane `on`, else in space.
    fn of_space(on: Option<SpacePlane>) -> Lift {
        match on {
            Some(p) => Lift::Plane(Lens::square_on(&p)),
            None => Lift::Space,
        }
    }

    /// A batch as the sketch takes it. On a plane of a 3D sketch, which has
    /// no ellipse, an ellipse is the exact rational B-spline it is.
    fn ops(&self, ops: Vec<SketchOp>) -> Vec<SketchOp> {
        match self {
            Lift::Flat => ops,
            Lift::Plane(lens) => {
                let ops = ops
                    .into_iter()
                    .map(|op| match op {
                        SketchOp::AddGeometry {
                            geometry,
                            construction,
                        } => SketchOp::AddGeometry {
                            geometry: cad_script::sketch::ellipse_spline(&geometry)
                                .unwrap_or(geometry),
                            construction,
                        },
                        op => op,
                    })
                    .collect();
                lens.lifted(ops, &[], None)
            }
            Lift::Space => {
                let mut out = vec![SketchOp::OnPlane { plane: None }];
                out.extend(ops);
                out
            }
        }
    }

    /// The sketch as what is drawn on sees it: a 3D sketch's from square on
    /// to its plane.
    fn seen(&self, state: &SketchState) -> SketchState {
        match self {
            Lift::Plane(lens) => lens.seen(state),
            _ => state.clone(),
        }
    }

    /// The Drawing of `state`, its names and its curves' ends.
    fn drawing(&self, state: &SketchState) -> Drawing {
        match self {
            Lift::Flat => Drawing::of(state),
            Lift::Plane(lens) => {
                let [o, x, y, _] = lens.frame;
                Drawing::of_space(state, Some([o, x, y]))
            }
            Lift::Space => Drawing::of_space(state, None),
        }
    }
}

async fn apply(
    k: &KernelClient,
    ctx: &Ctx,
    sketch: &ObjectName,
    lift: &Lift,
    ops: Vec<SketchOp>,
) -> Done<psketch::ApplyResult> {
    Ok(k.sketch_apply(psketch::ApplyParams {
        doc: ctx.doc,
        sketch: sketch.clone(),
        name: cad_words::StepName::plain("Edit Sketch"),
        ops: lift.ops(ops),
        scope: Default::default(),
    })
    .await?)
}

/// The plane a 3D sketch's shapes are drawn on, `on`: a reference plane by
/// its name, or `{origin, normal, x}`; none for `"space"`.
fn space_plane(ctx: &Ctx, on: Option<&Value>) -> Done<Option<SpacePlane>> {
    let Some(on) = on.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    if on
        .as_str()
        .is_some_and(|t| t.trim().eq_ignore_ascii_case("space"))
    {
        return Ok(None);
    }
    if let Some(o) = on
        .as_object()
        .filter(|o| o.contains_key("normal") || o.contains_key("origin"))
    {
        let three = |key: &str| -> Done<Option<[f64; 3]>> {
            match o.get(key) {
                None => Ok(None),
                Some(v) => match v.as_array().map(Vec::as_slice) {
                    Some([a, b, c]) => match (a.as_f64(), b.as_f64(), c.as_f64()) {
                        (Some(a), Some(b), Some(c)) => Ok(Some([a, b, c])),
                        _ => Err(format!("on: {key} is [x, y, z]").into()),
                    },
                    _ => Err(format!("on: {key} is [x, y, z]").into()),
                },
            }
        };
        if let Some(k) = o
            .keys()
            .find(|k| !matches!(k.as_str(), "origin" | "normal" | "x"))
        {
            return Err(format!("on takes origin, normal and x, not {k}").into());
        }
        let origin = three("origin")?.unwrap_or([0.0; 3]);
        let n = three("normal")?.ok_or("on needs normal, which way its plane faces")?;
        let n = unit3(n).ok_or("on: normal has no length")?;
        let x = match three("x")? {
            Some(x) => x,
            None if n[2].abs() > 0.9 => [1.0, 0.0, 0.0],
            None => [0.0, 0.0, 1.0],
        };
        // x square to the normal, along the plane
        let along = dot3(x, n);
        let x = unit3([
            x[0] - n[0] * along,
            x[1] - n[1] * along,
            x[2] - n[2] * along,
        ])
        .ok_or("on: x lies along normal")?;
        let y = cross3(n, x);
        return Ok(Some(SpacePlane {
            object: None,
            label: "the plane given".into(),
            frame: [origin, x, y, n],
        }));
    }
    let said = on
        .as_str()
        .or_else(|| on.get("plane").and_then(Value::as_str))
        .ok_or("on is a plane by name, {origin, normal, x}, or \"space\"")?;
    let planes = ctx.tree.part.as_ref().map_or(&[][..], |p| &p.planes[..]);
    let p = planes
        .iter()
        .find(|p| p.kept_label.eq_ignore_ascii_case(said.trim()) || p.name.as_str() == said.trim())
        .ok_or_else(|| {
            format!(
                "on: no plane is called {said}: a 3D sketch draws on {}, on {{origin, normal, x}}, or in space",
                planes
                    .iter()
                    .map(|p| p.kept_label.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })?;
    Ok(Some(SpacePlane {
        object: Some(p.name.clone()),
        label: p.kept_label.clone(),
        frame: p.frame,
    }))
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit3(a: [f64; 3]) -> Option<[f64; 3]> {
    let l = dot3(a, a).sqrt();
    (l > 1e-12).then(|| [a[0] / l, a[1] / l, a[2] / l])
}

/// The Curves, in Freeform: where a sketch's shapes go there.
fn free_curves(ctx: &Ctx) -> Option<ObjectName> {
    let p = ctx.tree.part.as_ref()?;
    (p.mode == cad_core::document::PartMode::Free)
        .then(|| p.free_curves.clone())
        .flatten()
}

async fn sketch_make(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    if let Some(curves) = free_curves(ctx) {
        // Freeform has no sketches: what is drawn goes into the Curves
        if text(args, "name").is_some() {
            return Err(
                "In Freeform curves are drawn into the Curves, which keep their name: \
                 leave out name (help freeform)"
                    .into(),
            );
        }
        let got = k.sketch_get(ctx.doc, &curves).await?;
        let lift = Lift::of_space(space_plane(ctx, args.get("on"))?);
        return draw(k, ctx, args, &curves, &got.state, &lift).await;
    }
    let on = args
        .get("on")
        .ok_or("on is a plane or a flat face, or \"space\"")?;
    if let Some(name) = text(args, "name") {
        ctx.name_free(name, None)?;
    }
    if on
        .as_str()
        .is_some_and(|t| t.trim().eq_ignore_ascii_case("space"))
    {
        let made = k
            .sketch_create(psketch::CreateParams {
                doc: ctx.doc,
                support: psketch::SketchSupport::Space,
                label: text(args, "name").map(str::to_owned),
            })
            .await?;
        return draw(k, ctx, args, &made.sketch, &made.state, &Lift::Space).await;
    }
    let support = support(k, ctx, on).await?;
    let made = k
        .sketch_create(psketch::CreateParams {
            doc: ctx.doc,
            support,
            label: text(args, "name").map(str::to_owned),
        })
        .await?;
    draw(k, ctx, args, &made.sketch, &made.state, &Lift::Flat).await
}

async fn sketch_change(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let sketch = ctx.sketch(need(args, "sketch")?)?;
    if let Some(name) = text(args, "name") {
        ctx.name_free(name, Some(&sketch))?;
    }
    let got = k.sketch_get(ctx.doc, &sketch).await?;
    if got.state.space.is_some() {
        // a 3D sketch stays in space: on is the plane it is drawn on
        let lift = Lift::of_space(space_plane(ctx, args.get("on"))?);
        let out = draw(k, ctx, args, &sketch, &got.state, &lift).await?;
        if let Some(name) = text(args, "name") {
            k.object_set_label(ctx.doc, &sketch, name).await?;
        }
        return Ok(out);
    }
    if let Some(on) = args.get("on").filter(|v| !v.is_null()) {
        let support = support(k, ctx, on).await?;
        k.sketch_set_support(psketch::SetSupportParams {
            doc: ctx.doc,
            sketch: sketch.clone(),
            support,
        })
        .await?;
    }
    let out = draw(k, ctx, args, &sketch, &got.state, &Lift::Flat).await?;
    if let Some(name) = text(args, "name") {
        k.object_set_label(ctx.doc, &sketch, name).await?;
    }
    Ok(out)
}

/// Draws what the arguments say in a sketch: what goes, what its dimensions
/// become, what the model gives it, then shapes, relations and dimensions.
async fn draw(
    k: &KernelClient,
    ctx: &Ctx,
    args: &Value,
    sketch: &ObjectName,
    state: &SketchState,
    lift: &Lift,
) -> Done<Value> {
    if let Some(done) = curves_operation(k, ctx, args, sketch, state, lift).await? {
        return Ok(done);
    }
    let empty = json!([]);
    let list = |key: &str| args.get(key).filter(|v| !v.is_null()).unwrap_or(&empty);
    // what `remove` takes out holds nothing for what the same request adds:
    // a coincidence asked where a removed tangent joined two ends was taken
    // as held already and left out, and the ends came apart
    let removed: Vec<u64> = list("remove")
        .as_array()
        .map_or(vec![], |l| l.iter().filter_map(Value::as_u64).collect());
    let mut drawing = match removed.is_empty() {
        true => lift.drawing(state),
        false => {
            let mut kept = state.clone();
            kept.constraints
                .retain(|c| !removed.contains(&u64::from(c.id.0)));
            lift.drawing(&kept)
        }
    };
    let mut last: Option<psketch::ApplyResult> = None;

    // dimensions changed, by their numbers
    if let Some(set) = args.get("set").filter(|v| !v.is_null()) {
        let o = set.as_object().ok_or("set is {\"<dimension>\": value}")?;
        let mut ops = vec![];
        for (id, v) in o {
            let id: u32 = id
                .trim()
                .parse()
                .map_err(|_| format!("{id} is not a dimension's number"))?;
            let c = state
                .constraints
                .iter()
                .find(|c| c.id.0 == id && c.is_dimension())
                .ok_or_else(|| format!("There is no dimension {id}"))?;
            let angle = c.kind == ConstraintKind::Angle;
            let (n, e) =
                value(v, angle, &|t, a| ctx.values(t, a)).map_err(|e| format!("set {id}: {e}"))?;
            if c.expression.is_some() || e.is_some() {
                ops.push(SketchOp::SetExpression {
                    constraint: c.id,
                    expression: e.clone(),
                });
            }
            if e.is_none() {
                // it keeps the side it holds, unless the value says one
                let value = match n < 0.0 {
                    true => n,
                    false => cad_sketch::dimension::datum_for(c, n),
                };
                ops.push(SketchOp::SetDatum {
                    constraint: c.id,
                    value,
                });
            }
        }
        if !ops.is_empty() {
            last = Some(apply(k, ctx, sketch, lift, ops).await?);
        }
    }

    // what the model gives it: in a 3D sketch, copies of its edges, the
    // sketch's own and free of it (Duplicate's)
    let mut copied: Vec<(String, GeoId)> = vec![];
    if !matches!(lift, Lift::Flat) && !list("project").as_array().is_none_or(Vec::is_empty) {
        let (r, names) = duplicate_edges(k, ctx, sketch, &mut drawing, list("project")).await?;
        copied = names;
        last = Some(r);
    }
    // a sketch on a plane's: construction geometry held to it
    let flat_project = match lift {
        Lift::Flat => list("project"),
        _ => &empty,
    };
    for (i, v) in flat_project.as_array().into_iter().flatten().enumerate() {
        let (what, name) = match v {
            Value::Object(o) if o.contains_key("pick") => (
                &o["pick"],
                o.get("name")
                    .and_then(Value::as_str)
                    .map_or_else(|| format!("project{}", i + 1), str::to_owned),
            ),
            v => (v, format!("project{}", i + 1)),
        };
        let solid = v.get("construction").and_then(Value::as_bool) == Some(false);
        let picks = ctx.picks(k, what, None, false).await?;
        let mut n = 0;
        for p in picks {
            let r = apply(
                k,
                ctx,
                sketch,
                lift,
                vec![SketchOp::Project {
                    object: p.object,
                    element: p.element,
                }],
            )
            .await?;
            for geo in &r.new_geometry {
                n += 1;
                let called = if n == 1 {
                    name.clone()
                } else {
                    format!("{name}.{n}")
                };
                if let Some(g) = r.state.geometry.iter().find(|g| g.id == *geo) {
                    drawing.name(&called, g);
                }
            }
            if solid {
                let ops = r
                    .new_geometry
                    .iter()
                    .map(|g| SketchOp::SetConstruction {
                        geo: *g,
                        construction: false,
                    })
                    .collect();
                last = Some(apply(k, ctx, sketch, lift, ops).await?);
            } else {
                last = Some(r);
            }
        }
    }

    drawing.shapes(list("shapes"))?;
    // the model's faces, edges and vertices the relations name, linked in
    // the batch that holds to them, as a click on one links it: a link
    // nothing holds to is dropped at the batch's end
    let mut links = link_model(
        k,
        ctx,
        &mut drawing,
        list("relations"),
        last.as_ref().map_or(state, |r| &r.state),
    )
    .await?;
    drawing.relations(list("relations"))?;
    if args.get("join").and_then(Value::as_bool) != Some(false) {
        drawing.join();
    }
    let mut dims = std::mem::take(&mut drawing.dimensions);
    drawing.dimensions_of(list("dimensions"), &|t, a| ctx.values(t, a))?;
    dims.append(&mut drawing.dimensions);

    // a join another relation holds now goes first, the last of them first,
    // so those before keep their numbers
    let mut dropped = std::mem::take(&mut drawing.gone);
    dropped.sort();
    dropped.dedup();
    let mut first: Vec<SketchOp> = dropped
        .iter()
        .rev()
        .map(|c| SketchOp::DeleteConstraint { constraint: *c })
        .collect();
    first.append(&mut drawing.ops);
    drawing.ops = first;
    // one batch, as each is a build of what uses the sketch, but where a
    // relation is of a control point the batch is yet to make
    let controls = drawing.controls.len();
    let pending = |r: &GeoRef| (0..controls).any(|i| r.geo == pending_control(i));
    let later = drawing.related.iter().any(|op| {
        matches!(op, SketchOp::AddConstraint { first, second, third, .. }
            if [Some(first), second.as_ref(), third.as_ref()].into_iter().flatten().any(pending))
    });
    if !later {
        drawing.ops.append(&mut drawing.related);
        links.append(&mut drawing.ops);
        drawing.ops = std::mem::take(&mut links);
    } else {
        links.append(&mut drawing.related);
        drawing.related = std::mem::take(&mut links);
    }

    let mut made: Vec<(String, GeoId)> = copied;
    // the batch's own numbers are the sketch's once it is in
    let mut ids: BTreeMap<i32, GeoId> = BTreeMap::new();
    if !drawing.ops.is_empty() {
        let r = apply(k, ctx, sketch, lift, std::mem::take(&mut drawing.ops)).await?;
        for (i, geo) in r.new_geometry.iter().enumerate() {
            ids.insert(cad_protocol::sketch::pending_geo(i).0, *geo);
            if let Some(name) = drawing.made.get(i) {
                made.push((name.clone(), *geo));
            }
        }
        // the splines' control points, which the sketch made
        for (i, (spline, at)) in drawing.controls.iter().enumerate() {
            let pole = ids
                .get(&spline.0)
                .and_then(|g| poles_of(&r.state, *g).get(*at).copied());
            if let Some(g) = pole {
                ids.insert(pending_control(i).0, g);
            }
        }
        last = Some(r);
    }
    let own = |r: &mut GeoRef| {
        if let Some(g) = ids.get(&r.geo.0) {
            r.geo = *g;
        }
    };
    if !drawing.related.is_empty() {
        let mut ops = std::mem::take(&mut drawing.related);
        for op in &mut ops {
            if let SketchOp::AddConstraint {
                first,
                second,
                third,
                ..
            } = op
            {
                own(first);
                [second, third].into_iter().flatten().for_each(own);
            }
        }
        last = Some(apply(k, ctx, sketch, lift, ops).await?);
    }
    if !dims.is_empty() {
        let mut ops = vec![];
        let mut follow = vec![];
        // as it is drawn by now, its relations solved; a 3D sketch's as its
        // plane sees it, and in space as given
        let drawn = cad_sketch::model::SketchModel::new(
            lift.seen(last.as_ref().map_or(state, |r| &r.state)),
        );
        for (mut op, e) in dims {
            if let SketchOp::AddConstraint {
                kind,
                first,
                second,
                value,
                ..
            } = &mut op
            {
                own(first);
                if let Some(s) = second {
                    own(s);
                }
                if let Some(value) = *value
                    && !matches!(lift, Lift::Space)
                {
                    let said: Vec<GeoRef> = [Some(*first), *second].into_iter().flatten().collect();
                    let refs = cad_sketch::dimension::as_drawn(&drawn, *kind, &said, value);
                    *first = refs[0];
                    *second = refs.get(1).copied();
                }
            }
            ops.push(op);
            follow.push(e);
        }
        let r = apply(k, ctx, sketch, lift, ops).await?;
        let bind: Vec<SketchOp> = r
            .new_constraints
            .iter()
            .zip(follow)
            .filter_map(|(c, e)| {
                e.map(|e| SketchOp::SetExpression {
                    constraint: *c,
                    expression: Some(e),
                })
            })
            .collect();
        last = Some(if bind.is_empty() {
            r
        } else {
            apply(k, ctx, sketch, lift, bind).await?
        });
    }

    // curves joined into one, and parted (a 3D sketch's, Freeform's Join)
    let joins = joins_of(args, &drawing, &ids)?;
    if !joins.is_empty() {
        if matches!(lift, Lift::Flat) {
            return Err("join_curves and unjoin_curves are a 3D sketch's and the Curves'".into());
        }
        last = Some(apply(k, ctx, sketch, &Lift::Flat, joins).await?);
    }

    // what goes, last: what is left renumbers
    let gone = names(args.get("delete"))?;
    let unrelated = args
        .get("remove")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut ops: Vec<SketchOp> = vec![];
    for id in unrelated {
        let id = id
            .as_u64()
            .ok_or_else(|| format!("remove: {id} is not a relation's number"))?;
        let id = cad_protocol::sketch::ConstraintId(id as u32);
        // its number as it is by now
        let before = dropped.iter().filter(|c| **c < id).count() as u32;
        if !dropped.contains(&id) {
            ops.push(SketchOp::DeleteConstraint {
                constraint: cad_protocol::sketch::ConstraintId(id.0 - before),
            });
        }
    }
    // the highest first, so those before keep their numbers
    let number = |op: &SketchOp| match op {
        SketchOp::DeleteConstraint { constraint } => constraint.0,
        _ => 0,
    };
    ops.sort_by_key(|o| std::cmp::Reverse(number(o)));
    let mut geos = gone
        .iter()
        .map(|n| drawing.curve(n))
        .collect::<Result<Vec<_>, _>>()?;
    // the legs along a curve's control points go with it, as the app's
    // Delete takes them: the engine takes the control points, not lines
    // held to them, and left them free in the sketch
    let now = last.as_ref().map_or(state, |r| &r.state);
    geos.extend(
        cad_sketch::control_points::legs(now)
            .into_iter()
            .filter(|(_, (curve, _))| geos.contains(curve))
            .map(|(leg, _)| leg)
            .collect::<Vec<_>>(),
    );
    geos.sort();
    geos.dedup();
    ops.extend(
        geos.into_iter()
            .rev()
            .map(|geo| SketchOp::DeleteGeometry { geo }),
    );
    if !ops.is_empty() {
        last = Some(apply(k, ctx, sketch, lift, ops).await?);
    }

    let state = match last {
        Some(r) => r.state,
        None => state.clone(),
    };
    let how = defined(&state);
    if matches!(how["state"].as_str(), Some("conflicting" | "unsolved")) {
        return Err(format!(
            "Its relations and dimensions cannot all hold{}",
            state
                .solve
                .message
                .as_ref()
                .map(|m| format!(": {}", m.english()))
                .unwrap_or_default()
        )
        .into());
    }
    // what uses it was built again as it was drawn (`sketch.apply`)
    let tree = k.doc_tree(ctx.doc).await?;
    let place = k.sketch_get(ctx.doc, sketch).await?.placement;
    let mut o = Map::new();
    o.insert(
        "sketch".into(),
        json!(
            tree.objects
                .get(sketch)
                .map_or(sketch.as_str(), |x| x.label.as_str())
        ),
    );
    o.insert("id".into(), json!(sketch));
    if !made.is_empty() {
        o.insert(
            "shapes".into(),
            Value::Object(
                made.into_iter()
                    .map(|(n, g)| (n, json!(format!("Geo{}", g.0))))
                    .collect(),
            ),
        );
    }
    o.insert("defined".into(), how);
    match lift {
        Lift::Flat => {
            o.insert("plane".into(), plane_said(&place));
        }
        Lift::Plane(lens) => {
            o.insert("space".into(), json!(true));
            let on = lens.plane.as_ref().map(|p| p.label.as_str());
            o.insert("on".into(), json!(on));
        }
        Lift::Space => {
            o.insert("space".into(), json!(true));
        }
    }
    let failed = failing(&tree);
    if !failed.is_empty() {
        o.insert("failing".into(), Value::Array(failed));
    }
    Ok(Value::Object(o))
}

/// `join_curves` and `unjoin_curves`: each list of curves joined into one
/// curve, end to end, and the joins of those parted; a curve the request drew
/// by its name, as it is once drawn.
fn joins_of(args: &Value, drawing: &Drawing, ids: &BTreeMap<i32, GeoId>) -> Done<Vec<SketchOp>> {
    let geo_of = |n: &str| -> Done<GeoId> {
        let g = drawing.curve(n)?;
        Ok(ids.get(&g.0).copied().unwrap_or(g))
    };
    let mut ops = vec![];
    if let Some(list) = args.get("join_curves").filter(|v| !v.is_null()) {
        let list = list
            .as_array()
            .ok_or("join_curves is a list of lists of curves: [[\"Geo1\", \"Geo2\"]]")?;
        for (i, one) in list.iter().enumerate() {
            let geos = names(Some(one))?
                .iter()
                .map(|n| geo_of(n))
                .collect::<Done<Vec<_>>>()?;
            if geos.len() < 2 {
                return Err(format!("join_curves {}: join two curves or more", i + 1).into());
            }
            ops.push(SketchOp::Join { geos });
        }
    }
    if let Some(list) = args.get("unjoin_curves").filter(|v| !v.is_null()) {
        let geos = names(Some(list))?
            .iter()
            .map(|n| geo_of(n))
            .collect::<Done<Vec<_>>>()?;
        ops.push(SketchOp::Unjoin { geos });
    }
    Ok(ops)
}

/// A point `[x, y, z]` of an argument.
fn point3_of(v: &Value, what: &str) -> Done<[f64; 3]> {
    match v.as_array().map(Vec::as_slice) {
        Some([a, b, c]) => match (a.as_f64(), b.as_f64(), c.as_f64()) {
            (Some(a), Some(b), Some(c)) => Ok([a, b, c]),
            _ => Err(format!("{what} is [x, y, z]").into()),
        },
        _ => Err(format!("{what} is [x, y, z]").into()),
    }
}

/// What a 3D sketch (the Curves) is seen on for a trim: square on to the
/// plane the request names, else the Top Plane's way.
fn trim_lens(lift: &Lift) -> Lens {
    match lift {
        Lift::Plane(lens) => lens.clone(),
        _ => Lens {
            frame: [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            eye: None,
            plane: None,
        },
    }
}

/// The texts in `relations` that name an element of the model (`Block:Face3`,
/// `Edge12`): an element's kind, and no name `drawing` knows. Each once.
fn model_texts(drawing: &Drawing, relations: &Value) -> Vec<String> {
    let mut said: Vec<String> = vec![];
    for r in relations.as_array().into_iter().flatten() {
        for v in r.as_object().into_iter().flat_map(|o| o.values()) {
            for t in v.as_array().into_iter().flatten().filter_map(Value::as_str) {
                let t = t.trim();
                let element = t.rsplit_once(':').map_or(t, |(_, e)| e).trim();
                if Kind::of(element).is_some()
                    && drawing.reference(t).is_err()
                    && !said.iter().any(|s| s == t)
                {
                    said.push(t.to_owned());
                }
            }
        }
    }
    said
}

/// The model's elements that `relations` name and the sketch has no name
/// for (`Block:Face3`, `Edge12`, `Vertex4`), named in `drawing` by the text
/// that names each: one the sketch links already by its id, any other by its
/// place among the links returned, which go first in the batch that holds
/// to them, as a click on a face links it in the app.
async fn link_model(
    k: &KernelClient,
    ctx: &Ctx,
    drawing: &mut Drawing,
    relations: &Value,
    state: &SketchState,
) -> Done<Vec<SketchOp>> {
    let wanted = model_texts(drawing, relations);
    let mut ops: Vec<SketchOp> = vec![];
    for t in &wanted {
        let p = ctx.picks(k, &json!(t), None, false).await?;
        let [p] = &p[..] else {
            return Err(format!("{t} is not one element of the model").into());
        };
        let point = Kind::of(p.element.as_str()) == Some(Kind::Vertex);
        let had = state
            .external_links
            .iter()
            .position(|l| l.object == p.object && l.element == p.element);
        let geo = match had {
            Some(at) => GeoId(-3 - i32::try_from(at).unwrap_or(i32::MAX - 3)),
            None => {
                ops.push(SketchOp::AddExternal {
                    object: p.object.clone(),
                    element: p.element.clone(),
                });
                cad_protocol::sketch::pending_external(ops.len() - 1)
            }
        };
        drawing.name_external(t, geo, point);
    }
    Ok(ops)
}

/// The Undo step a Curves operation is, named as the app names it (Move,
/// Duplicate, Trim, Fit Curve): a script's were each "Edit Curves". None for any other change of a sketch.
fn curves_step(args: &Value) -> Option<String> {
    let given = |key: &str| args.get(key).filter(|v| !v.is_null());
    if let Some(t) = given("transform") {
        let copy = t.get("copy").and_then(Value::as_bool) == Some(true);
        return Some(if copy { "Duplicate" } else { "Move" }.into());
    }
    if given("trim").is_some() {
        return Some("Trim".into());
    }
    given("fit").map(|_| "Fit Curve".into())
}

/// The Curves' own operations on a 3D sketch (the Curves in Freeform), each
/// a request of its own as each moves or renumbers its curves: `transform`
/// (Move, Rotate, Scale, Duplicate), `trim` (Power Trim) and `fit` (Fit
/// Curve). None where the request asks none of them.
async fn curves_operation(
    k: &KernelClient,
    ctx: &Ctx,
    args: &Value,
    sketch: &ObjectName,
    state: &SketchState,
    lift: &Lift,
) -> Done<Option<Value>> {
    use cad_sketch::model::SketchModel;
    use cad_sketch::space_transform::{self as space, SpaceTransform};
    let given = |key: &str| args.get(key).filter(|v| !v.is_null());
    let asked: Vec<&str> = ["transform", "trim", "fit"]
        .into_iter()
        .filter(|key| given(key).is_some())
        .collect();
    let Some(&what) = asked.first() else {
        return Ok(None);
    };
    if matches!(lift, Lift::Flat) {
        return Err(
            format!("{what} is a 3D sketch's and the Curves': on a plane, draw again").into(),
        );
    }
    let others = [
        "shapes",
        "relations",
        "dimensions",
        "project",
        "set",
        "delete",
        "remove",
        "join_curves",
        "unjoin_curves",
    ];
    if let Some(more) = asked
        .get(1)
        .copied()
        .or_else(|| others.into_iter().find(|key| given(key).is_some()))
    {
        return Err(format!(
            "{what} moves or renumbers the curves: give it in a request of its own, not with {more}"
        )
        .into());
    }
    let drawing = Drawing::of_space(state, None);
    let refs = |v: &Value| -> Done<Vec<GeoRef>> {
        names(Some(v))?
            .iter()
            .map(|n| Ok(drawing.reference(n)?))
            .collect()
    };
    let model = SketchModel::new(state.clone());
    let v = given(what).unwrap_or(&Value::Null);
    let mut extra = None;
    let (ops, title) = match what {
        "transform" => {
            let o = v
                .as_object()
                .ok_or("transform is {curves, move, rotate, scale, about, copy}")?;
            if let Some(k) = o.keys().find(|k| {
                !matches!(
                    k.as_str(),
                    "curves" | "move" | "rotate" | "scale" | "about" | "copy"
                )
            }) {
                return Err(format!(
                    "transform takes curves, move, rotate, scale, about and copy, not {k}"
                )
                .into());
            }
            // a control point's circle named alone, as sketch.get lists it,
            // is its control point (as `Geo3.2` is): taken whole it carried
            // its curve's whole family along (`control_points::family`), and
            // the curve moved instead of its point
            let picked: Vec<GeoRef> = refs(o.get("curves").ok_or("transform needs curves")?)?
                .into_iter()
                .map(|r| match r.pos {
                    cad_protocol::sketch::PointPos::None
                        if cad_sketch::control_points::pole_of(state, r.geo).is_some() =>
                    {
                        GeoRef {
                            geo: r.geo,
                            pos: cad_protocol::sketch::PointPos::Mid,
                        }
                    }
                    _ => r,
                })
                .collect();
            let whole: Vec<GeoId> = picked
                .iter()
                .filter(|r| r.pos == cad_protocol::sketch::PointPos::None)
                .map(|r| r.geo)
                .collect();
            let points: Vec<GeoRef> = picked
                .iter()
                .filter(|r| r.pos != cad_protocol::sketch::PointPos::None)
                .copied()
                .collect();
            let mut t = SpaceTransform::default();
            t.about = match o.get("about") {
                Some(a) => point3_of(a, "about")?,
                None => space::middle(&model, &whole, &points)
                    .ok_or("transform: those curves have no middle")?,
            };
            if let Some(m) = o.get("move") {
                t.shift = point3_of(m, "move")?;
            }
            if let Some(r) = o.get("rotate") {
                let axis = point3_of(
                    r.get("axis").ok_or("rotate is {axis, angle}")?,
                    "rotate: axis",
                )?;
                t.axis = unit3(axis).ok_or("rotate: axis has no length")?;
                t.angle = r
                    .get("angle")
                    .and_then(Value::as_f64)
                    .ok_or("rotate: angle is in degrees")?
                    .to_radians();
            }
            if let Some(f) = o.get("scale") {
                t.factor = f
                    .as_f64()
                    .filter(|f| *f != 0.0)
                    .ok_or("scale is a factor, not 0")?;
            }
            if o.get("copy").and_then(Value::as_bool) == Some(true) {
                if !points.is_empty() {
                    return Err("transform: copy takes whole curves, not their points".into());
                }
                let (_, ops) = space::copy_ops(&model, &whole, &t)
                    .ok_or("transform: nothing of those is the sketch's own to copy")?;
                (ops, "Duplicate")
            } else {
                if t.still() {
                    return Err("transform: give move, rotate or scale".into());
                }
                (space::change_ops(&model, &whole, &points, &t), "Move")
            }
        }
        "trim" => {
            let list = v.as_array().ok_or("trim is [{curve, near: [x, y, z]}]")?;
            let lens = trim_lens(lift);
            let mut trims = vec![];
            for (i, one) in list.iter().enumerate() {
                let curve = one.get("curve").and_then(Value::as_str).ok_or_else(|| {
                    format!("trim {}: curve is the curve to cut a piece off", i + 1)
                })?;
                let near = point3_of(
                    one.get("near")
                        .ok_or_else(|| format!("trim {}: near is the piece's place", i + 1))?,
                    "near",
                )?;
                trims.push((drawing.curve(curve)?, lens.to_sketch(near)));
            }
            let seen = SketchModel::new(lens.seen(state));
            let ops = cad_sketch::space_trim::trim_ops(state, &seen, &lens, &trims);
            if ops.len() <= 1 {
                return Err("trim: no curve crosses those pieces to cut them off: crossings are found as on sees them (the Top Plane's way)".into());
            }
            (ops, "Trim")
        }
        _ => {
            let o = v.as_object().ok_or("fit is {curves, tolerance, degree}")?;
            let items: Vec<cad_sketch::items::SketchItem> =
                refs(o.get("curves").ok_or("fit needs curves")?)?
                    .into_iter()
                    .map(|r| cad_sketch::items::SketchItem::Edge { geo: r.geo })
                    .collect();
            let tolerance = o
                .get("tolerance")
                .map(|t| {
                    t.as_f64()
                        .filter(|t| *t > 0.0)
                        .ok_or("fit: tolerance is a length more than 0")
                })
                .transpose()?
                .unwrap_or(crate::curves_fit::TOLERANCE);
            let degree = match o.get("degree").and_then(Value::as_u64) {
                None => crate::curves_fit::DEGREES[0],
                Some(d) if crate::curves_fit::DEGREES.contains(&(d as usize)) => d as usize,
                Some(_) => return Err("fit: degree is 3 or 5".into()),
            };
            let f = crate::curves_fit::CurvesFit::begin(state, &items, tolerance, degree).en()?;
            let ops = f.ops();
            let Some(fit) = f.fit.as_ref().filter(|_| !ops.is_empty()) else {
                return Err("fit: those curves make no curve".into());
            };
            extra = Some(json!({
                "control_points": fit.poles,
                "deviation": fit.deviation,
                "within": fit.within,
            }));
            (ops, "Fit Curve")
        }
    };
    let r = apply(k, ctx, sketch, &Lift::Flat, ops).await?;
    let mut o = Map::new();
    o.insert("sketch".into(), json!(ctx.called(sketch)));
    o.insert("done".into(), json!(title));
    let made: Vec<String> = r
        .new_geometry
        .iter()
        .filter(|g| {
            usize::try_from(g.0).ok().is_some_and(|i| {
                r.state
                    .space
                    .as_deref()
                    .and_then(|s| s.geometry.get(i))
                    .is_some_and(|s| !matches!(s, SpaceShape::Circle { .. }))
            })
        })
        .map(|g| format!("Geo{}", g.0))
        .collect();
    if !made.is_empty() {
        o.insert("made".into(), json!(made));
    }
    if let Some(extra) = extra {
        o.insert("fit".into(), extra);
    }
    o.insert("defined".into(), defined(&r.state));
    Ok(Some(Value::Object(o)))
}

/// Copies of the model's edges `list` names into a 3D sketch, each where it
/// is and free of the model, ends that meet held together (the Curves'
/// Duplicate): named as Project names what it brings, `project1`, or by
/// the name given.
async fn duplicate_edges(
    k: &KernelClient,
    ctx: &Ctx,
    sketch: &ObjectName,
    drawing: &mut Drawing,
    list: &Value,
) -> Done<(psketch::ApplyResult, Vec<(String, GeoId)>)> {
    let items = k
        .sketch_underlay(psketch::UnderlayParams {
            doc: ctx.doc,
            sketch: sketch.clone(),
            sketches: None,
            hidden: vec![],
            offered: vec![],
        })
        .await?
        .items;
    let sketches: Vec<&ObjectName> = ctx
        .tree
        .objects
        .iter()
        .filter(|(_, o)| o.kind.is_sketch())
        .map(|(n, _)| n)
        .collect();
    let mut shapes: Vec<(String, SpaceShape)> = vec![];
    for (i, v) in list.as_array().into_iter().flatten().enumerate() {
        let (what, name) = match v {
            Value::Object(o) if o.contains_key("pick") => (
                &o["pick"],
                o.get("name")
                    .and_then(Value::as_str)
                    .map_or_else(|| format!("project{}", i + 1), str::to_owned),
            ),
            v => (v, format!("project{}", i + 1)),
        };
        let picks = ctx.picks(k, what, None, false).await?;
        let first = shapes.len();
        for p in picks {
            // the view names an element by the body, the underlay by the
            // feature that last changed it: the same number
            let shape = items
                .iter()
                .find(|u| u.source.object == p.object && u.source.element == p.element)
                .or_else(|| {
                    items.iter().find(|u| {
                        u.source.element == p.element && !sketches.contains(&&u.source.object)
                    })
                })
                .and_then(|u| u.space.clone())
                .filter(|s| !matches!(s, SpaceShape::Face))
                .ok_or_else(|| format!("project: {} has no curve to copy", p.element.as_str()))?;
            let n = shapes.len() - first + 1;
            let called = if n == 1 {
                name.clone()
            } else {
                format!("{name}.{n}")
            };
            shapes.push((called, shape));
        }
    }
    let only: Vec<SpaceShape> = shapes.iter().map(|(_, s)| s.clone()).collect();
    let ops = cad_sketch::space::copied_edges_ops(&only, 0);
    let r = apply(k, ctx, sketch, &Lift::Space, ops).await?;
    let space = r.state.space.as_deref();
    let mut named = vec![];
    for ((name, _), geo) in shapes.iter().zip(&r.new_geometry) {
        let shape = usize::try_from(geo.0)
            .ok()
            .and_then(|i| space.and_then(|s| s.geometry.get(i)));
        if let Some(shape) = shape {
            drawing.name_space(name, *geo, shape);
            named.push((name.clone(), *geo));
        }
    }
    Ok((r, named))
}

fn plane_said(p: &psketch::SketchPlacement) -> Value {
    json!({ "origin": p.origin, "x": p.x_axis, "y": p.y_axis, "normal": p.normal })
}

/// The region of a sketch a point is in, as the app names it: the smallest
/// holding it, so a ring's inner disc is the disc.
fn region_at(state: &psketch::SketchState, at: [f64; 2]) -> Option<ElementName> {
    Regions::find(state)
        .at(at)
        .map(crate::app_state::region_element)
}

/// A sketch, whole, as a script reads it.
pub(crate) async fn sketch_get(k: &KernelClient, ctx: &Ctx, args: &Value) -> Done<Value> {
    let sketch = ctx.sketch(need(args, "sketch")?)?;
    let got = k.sketch_get(ctx.doc, &sketch).await?;
    let mut out = describe(&got.state);
    out["sketch"] = json!(ctx.called(&sketch));
    // a 3D sketch has no plane, and what Regions would read is only what
    // the Top Plane sees of it
    if got.state.space.is_some() {
        return Ok(out);
    }
    out["plane"] = plane_said(&got.placement);
    let regions = Regions::find(&got.state);
    out["regions"] = json!(
        (0..regions.len())
            .map(|i| json!({ "inside": regions.inside(i), "area": regions.area(i) }))
            .collect::<Vec<_>>()
    );
    Ok(out)
}
