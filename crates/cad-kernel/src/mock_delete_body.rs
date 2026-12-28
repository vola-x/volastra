//! The mock kernel's Delete Body, as FreeCAD's adapter answers it: a
//! feature that takes bodies out of the part from where it stands on. The
//! mock's bodies are records, not shapes, so it keeps what each Delete
//! Body removes and what the ones before the bar took out (`Deletes`), and
//! [`Deletes::settle`]s the part after anything that changes the timeline
//! or the bar: every body taken is put back, then each Delete Body before
//! the bar takes its own out again, or fails, naming a body it no longer
//! finds, and takes nothing. Undo and files keep `Deletes` with the tree.

use crate::mock::refuse;
use cad_core::document::{
    Body, DocumentState, Feature, FeatureKind, ObjectStatus, ObjectSummary, Part, RemovedBody,
};
use cad_core::ids::{DocId, ElementName, ObjectName};
use cad_protocol::envelope::ErrorCode;
use cad_protocol::methods::doc::RecomputeResult;
use cad_protocol::methods::feature::{self, ElementRef, FeatureResult, GetResult, PlacedRef};
use cad_words::kernel::mock_delete_body as words;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub type Refusal = cad_words::Text;

/// Whether a `feature.create`, `update` or `get` is a Delete Body's: by
/// its call, or by the feature asked about (`tree_of` a
/// document's tree).
pub fn asks<'a>(
    method: &str,
    params: &Value,
    tree_of: impl Fn(DocId) -> Option<&'a DocumentState>,
) -> bool {
    if method == feature::GET {
        let p: Option<feature::GetParams> = serde_json::from_value(params.clone()).ok();
        return p.is_some_and(|p| {
            tree_of(p.doc).is_some_and(|t| {
                t.objects
                    .get(&p.feature)
                    .is_some_and(|o| o.kind == FeatureKind::DeleteBody)
            })
        });
    }
    params["call"]["tool"] == cad_tools::DELETE_BODY.id
}

/// The bodies a Delete Body's call names, by their objects.
fn call_bodies(call: &feature::ToolCall) -> Vec<ObjectName> {
    call.input("bodies")
        .iter()
        .map(|p| p.object.clone())
        .collect()
}

/// What the mock keeps of its Delete Body features.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Deletes {
    /// Each one's bodies, by lasting id, with what each was called.
    pub specs: BTreeMap<ObjectName, Vec<(ObjectName, String)>>,
    /// What the ones before the bar took out of `Part.bodies`, in the order
    /// taken: the feature, where the body stood, the body.
    pub taken: Vec<(ObjectName, usize, Body)>,
}

const SUMMARY: cad_words::Msg = words::A_BODY_IT_DELETES_IS_GONE;

impl Deletes {
    /// Answers a Delete Body's `feature.create`, `update` or `get` (see
    /// [`asks`]) on `tree`: the reply, and whether it changed anything
    /// (an undo step).
    pub fn answer(
        &mut self,
        method: &str,
        params: Value,
        tree: &mut DocumentState,
    ) -> Result<(Value, bool), (ErrorCode, cad_words::Text)> {
        let bad = |e: serde_json::Error| {
            (
                ErrorCode::InvalidParams,
                cad_words::Text::verbatim(e.to_string()),
            )
        };
        match method {
            feature::GET => {
                let p: feature::GetParams = serde_json::from_value(params).map_err(bad)?;
                let got = self.get(tree, &p.feature).ok_or((
                    ErrorCode::ObjectNotFound,
                    cad_words::Text::verbatim(p.feature.to_string()),
                ))?;
                Ok((json!(got), false))
            }
            feature::CREATE => {
                let p: feature::CreateParams = serde_json::from_value(params).map_err(bad)?;
                let r = self
                    .create(tree, &call_bodies(&p.call), p.label)
                    .map_err(refuse)?;
                Ok((json!(r), true))
            }
            _ => {
                let p: feature::UpdateParams = serde_json::from_value(params).map_err(bad)?;
                let r = self
                    .update(tree, &p.feature, &call_bodies(&p.call))
                    .map_err(refuse)?;
                Ok((json!(r), true))
            }
        }
    }

    /// `feature.create` of a Delete Body: at the bar, the bar below it.
    pub fn create(
        &mut self,
        tree: &mut DocumentState,
        bodies: &[ObjectName],
        label: Option<String>,
    ) -> Result<FeatureResult, Refusal> {
        let part = tree.part.as_ref().ok_or(words::THE_DOCUMENT_HAS_NO_PART)?;
        let at = part.rollback_index();
        let picked = self.resolve(part, at, None, bodies)?;
        let name = free_name(tree);
        let label = label.unwrap_or_else(|| free_label(tree));
        tree.objects.insert(
            name.clone(),
            ObjectSummary {
                name: name.clone(),
                label: label.clone(),
                kind: FeatureKind::DeleteBody,
                visible: false,
                status: ObjectStatus::Ok,
                feature: Some(name.clone()),
                shape: false,
            },
        );
        let part = tree.part.as_mut().ok_or(words::THE_DOCUMENT_HAS_NO_PART)?;
        part.features.insert(
            at,
            Feature {
                uses: vec![],
                name: name.clone(),
                label,
                kind: FeatureKind::DeleteBody,
                status: ObjectStatus::Ok,
                suppressed: false,
                visible: false,
                children: vec![],
                bodies: vec![],
            },
        );
        part.tip = Some(name.clone());
        self.specs.insert(name.clone(), picked);
        self.settle(tree);
        Ok(self.result(tree, &name))
    }

    /// `feature.update`: other bodies; refused as the kernel refuses
    /// (none, or one the part before it does not have).
    pub fn update(
        &mut self,
        tree: &mut DocumentState,
        feature: &ObjectName,
        bodies: &[ObjectName],
    ) -> Result<FeatureResult, Refusal> {
        let part = tree.part.as_ref().ok_or(words::THE_DOCUMENT_HAS_NO_PART)?;
        let at = part
            .features
            .iter()
            .position(|f| &f.name == feature && f.kind == FeatureKind::DeleteBody)
            .ok_or_else(|| words::feature_is_not_a_delete_body(feature))?;
        let picked = self.resolve(part, at, Some(feature), bodies)?;
        self.specs.insert(feature.clone(), picked);
        self.settle(tree);
        Ok(self.result(tree, feature))
    }

    /// `feature.get`: its bodies as the part before it has them, each
    /// named, one gone by its id.
    pub fn get(&self, tree: &DocumentState, feature: &ObjectName) -> Option<GetResult> {
        let part = tree.part.as_ref()?;
        let at = part.features.iter().position(|f| &f.name == feature)?;
        let f = &part.features[at];
        if f.kind != FeatureKind::DeleteBody {
            return None;
        }
        let refs = self.placed(part, feature);
        // a body gone upstream is lost too, as named
        let lost = refs
            .iter()
            .filter(|r| r.problem.is_some())
            .map(|r| PlacedRef {
                problem: Some(cad_words::Text::verbatim(feature::LOST_MISSING)),
                ..r.clone()
            })
            .collect();
        Some(GetResult {
            feature: feature.clone(),
            label: f.label.clone(),
            base: part.features[..at]
                .iter()
                .rev()
                .find(|f| !f.kind.is_sketch())
                .map(|f| f.name.clone()),
            // its call, as the app's engine answers it
            call: Some({
                let mut c = feature::ToolCall::of(&cad_tools::DELETE_BODY);
                c.inputs.insert(
                    "bodies".into(),
                    refs.iter()
                        .map(|r| feature::PickRef {
                            object: r.element.object.clone(),
                            ..Default::default()
                        })
                        .collect(),
                );
                c
            }),
            refs,
            missing: vec![],
            lost,
            expressions: Default::default(),
            anchor: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            pivot: None,
            found: vec![],
            file: None,
            pieces: vec![],
            reach: vec![],
            only: vec![],
            verdicts: Default::default(),
            named_before: None,
        })
    }

    /// Puts the part right after the timeline or the bar changed: every
    /// body taken back, then taken again by each Delete Body before the
    /// bar that finds all of its own, in timeline order.
    pub fn settle(&mut self, tree: &mut DocumentState) {
        let Some(part) = tree.part.as_mut() else {
            return;
        };
        for (_, at, body) in self.taken.drain(..).rev() {
            let at = at.min(part.bodies.len());
            part.bodies.insert(at, body);
        }
        self.specs
            .retain(|f, _| part.features.iter().any(|x| &x.name == f));
        part.removed.clear();
        let built = part.rollback_index();
        let mut statuses = vec![];
        for i in 0..part.features.len() {
            let f = &part.features[i];
            if f.kind != FeatureKind::DeleteBody {
                continue;
            }
            let name = f.name.clone();
            let spec = self.specs.get(&name).cloned().unwrap_or_default();
            let status = if i >= built {
                // rolled back: not built, nothing said
                ObjectStatus::Ok
            } else {
                let gone: Vec<&str> = spec
                    .iter()
                    .filter(|(id, _)| part.body_by_id(id).is_none())
                    .map(|(_, label)| label.as_str())
                    .collect();
                if gone.is_empty() {
                    for (id, _) in &spec {
                        let Some(at) = part.bodies.iter().position(|b| &b.id == id) else {
                            continue;
                        };
                        let body = part.bodies.remove(at);
                        part.removed.push(RemovedBody {
                            id: body.id.clone(),
                            label: body.label.clone(),
                            kind: body.kind,
                            by: name.clone(),
                        });
                        self.taken.push((name.clone(), at, body));
                    }
                    ObjectStatus::Ok
                } else {
                    ObjectStatus::Error {
                        // the engine's sentence, by its id (engine/import.ftl)
                        message: cad_words::engine::import::listed_are_gone(
                            gone.len(),
                            cad_words::and_list_text(&gone),
                        ),
                        summary: Some(cad_words::Text::from(SUMMARY)),
                        fix: None,
                        detail: String::new(),
                        blame: vec![],
                    }
                }
            };
            part.features[i].status = status.clone();
            statuses.push((name, status));
        }
        for (name, status) in statuses {
            if let Some(o) = tree.objects.get_mut(&name) {
                o.status = status;
            }
        }
    }

    /// The bodies the part has just before the feature at `at` (the one
    /// being edited, `editing`, left out), by any name of them: each by
    /// its lasting id, with its name.
    fn resolve(
        &self,
        part: &Part,
        at: usize,
        editing: Option<&ObjectName>,
        names: &[ObjectName],
    ) -> Result<Vec<(ObjectName, String)>, Refusal> {
        let before = self.bodies_before(part, at, editing);
        let mut out: Vec<(ObjectName, String)> = vec![];
        for name in names {
            let Some(b) = before.iter().find(|b| &b.name == name || &b.id == name) else {
                let gone = editing
                    .and_then(|f| self.specs.get(f))
                    .and_then(|s| s.iter().find(|(id, _)| id == name))
                    .map(|(_, l)| l.clone())
                    .unwrap_or_else(|| name.to_string());
                return Err(words::gone_is_not_a_body_here(&gone));
            };
            if !out.iter().any(|(id, _)| id == &b.id) {
                out.push((b.id.clone(), b.label.clone()));
            }
        }
        if out.is_empty() {
            return Err(words::PICK_THE_BODIES_TO_DELETE.into());
        }
        Ok(out)
    }

    /// Every body the timeline makes, less what the Delete Bodies built
    /// before the feature at `at` take out.
    fn bodies_before(&self, part: &Part, at: usize, editing: Option<&ObjectName>) -> Vec<Body> {
        let mut all = part.bodies.clone();
        for (_, i, body) in self.taken.iter().rev() {
            all.insert((*i).min(all.len()), body.clone());
        }
        let built = part.rollback_index();
        for f in part.features.iter().take(at.min(built)) {
            if f.kind != FeatureKind::DeleteBody || Some(&f.name) == editing {
                continue;
            }
            if matches!(f.status, ObjectStatus::Error { .. }) {
                continue;
            }
            if let Some(spec) = self.specs.get(&f.name) {
                all.retain(|b| !spec.iter().any(|(id, _)| id == &b.id));
            }
        }
        all
    }

    fn placed(&self, part: &Part, feature: &ObjectName) -> Vec<PlacedRef> {
        let at = part
            .features
            .iter()
            .position(|f| &f.name == feature)
            .unwrap_or(0);
        let before = self.bodies_before(part, at, Some(feature));
        self.specs
            .get(feature)
            .map(|spec| {
                spec.iter()
                    .map(|(id, label)| {
                        let here = before.iter().find(|b| &b.id == id);
                        PlacedRef {
                            element: ElementRef {
                                object: here.map_or_else(|| id.clone(), |b| b.name.clone()),
                                element: ElementName(String::new()),
                            },
                            points: vec![],
                            problem: here.is_none().then(|| cad_words::Text::verbatim("gone")),
                            label: Some(here.map_or_else(|| label.clone(), |b| b.label.clone())),
                            body: None,
                            met: None,
                            joined: false,
                            section: None,
                            tension: None,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn result(&self, tree: &DocumentState, feature: &ObjectName) -> FeatureResult {
        let failures = match tree.objects.get(feature).map(|o| &o.status) {
            Some(ObjectStatus::Error { message, .. }) => {
                vec![cad_protocol::methods::doc::RecomputeFailure {
                    object: feature.clone(),
                    message: message.clone(),
                    raw: String::new(),
                    elements: vec![],
                }]
            }
            _ => vec![],
        };
        let refs = tree
            .part
            .as_ref()
            .map(|p| self.placed(p, feature))
            .unwrap_or_default();
        FeatureResult {
            feature: feature.clone(),
            recompute: RecomputeResult {
                ok: failures.is_empty(),
                failures,
                changed: vec![],
                tree: tree.clone(),
            },
            operation: None,
            follows: vec![],
            refs,
            anchor: None,
            axis: None,
            pivot: None,
            found: vec![],
            file: None,
            updated: None,
            pieces: vec![],
            reach: vec![],
            only: vec![],
            verdicts: Default::default(),
            named_before: None,
        }
    }
}

/// The engine's name for a new one: `DeleteBody`, `DeleteBody001`, ...
fn free_name(tree: &DocumentState) -> ObjectName {
    (0..)
        .map(|n: u32| match n {
            0 => "DeleteBody".to_owned(),
            n => format!("DeleteBody{n:03}"),
        })
        .map(ObjectName::new)
        .find(|n| !tree.objects.contains_key(n))
        .unwrap_or_else(|| "DeleteBody".into())
}

/// The name for a new one: Delete Body1, Delete Body2, ...
fn free_label(tree: &DocumentState) -> String {
    (1..)
        .map(|n: u32| format!("Delete Body{n}"))
        .find(|l| !tree.objects.values().any(|o| &o.label == l))
        .unwrap_or_else(|| "Delete Body1".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_core::document::BodyKind;

    fn body(id: &str, label: &str) -> Body {
        Body {
            role: Default::default(),
            name: id.into(),
            id: id.into(),
            label: label.into(),
            kind: BodyKind::Solid,
            visible: true,
            material: None,
            finish: None,
            mass: None,
            sheet: None,
            from: None,
            made: None,
        }
    }

    /// A part with an Import of three bodies, the bar below it.
    fn tree() -> DocumentState {
        let import = Feature {
            uses: vec![],
            name: "Import".into(),
            label: "Import1".into(),
            kind: FeatureKind::Imported,
            status: ObjectStatus::Ok,
            suppressed: false,
            visible: true,
            children: vec![],
            bodies: vec![],
        };
        let mut tree = DocumentState {
            part: Some(Part {
                name: "Part".into(),
                label: "Sailplane".into(),
                features: vec![import],
                tip: Some("Import".into()),
                bodies: vec![
                    body("Fuselage", "Fuselage"),
                    body("FlapL", "Flap L"),
                    body("FlapR", "Flap R"),
                ],
                ..Default::default()
            }),
            ..Default::default()
        };
        tree.objects.insert(
            "Import".into(),
            ObjectSummary {
                name: "Import".into(),
                label: "Import1".into(),
                kind: FeatureKind::Imported,
                visible: true,
                status: ObjectStatus::Ok,
                feature: Some("Import".into()),
                shape: true,
            },
        );
        tree
    }

    fn ids(tree: &DocumentState) -> Vec<String> {
        tree.part
            .as_ref()
            .unwrap()
            .bodies
            .iter()
            .map(|b| b.id.to_string())
            .collect()
    }

    #[test]
    fn takes_bodies_out_and_the_bar_brings_them_back() {
        let mut t = tree();
        let mut d = Deletes::default();
        let r = d
            .create(&mut t, &["FlapL".into(), "FlapR".into()], None)
            .unwrap();
        assert!(r.recompute.ok);
        assert_eq!(r.feature, ObjectName::from("DeleteBody"));
        assert_eq!(ids(&t), ["Fuselage"]);
        let part = t.part.as_ref().unwrap();
        assert_eq!(part.features[1].label, "Delete Body1");
        assert_eq!(part.tip, Some("DeleteBody".into()));
        assert_eq!(
            part.removed_by(&"FlapR".into()),
            Some(&ObjectName::from("DeleteBody"))
        );
        assert_eq!(
            r.refs
                .iter()
                .map(|r| r.label.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["Flap L", "Flap R"]
        );
        // the bar above it: all three, in their order
        t.part.as_mut().unwrap().tip = Some("Import".into());
        d.settle(&mut t);
        assert_eq!(ids(&t), ["Fuselage", "FlapL", "FlapR"]);
        assert!(t.part.as_ref().unwrap().removed.is_empty());
        // a second one at the bar, above the first: Delete Body2
        let r2 = d.create(&mut t, &["FlapL".into()], None).unwrap();
        assert_eq!(r2.feature, ObjectName::from("DeleteBody001"));
        assert_eq!(t.objects[&r2.feature].label, "Delete Body2");
        assert_eq!(ids(&t), ["Fuselage", "FlapR"]);
        // the bar at the end: the first finds Flap L gone, fails, takes
        // nothing
        t.part.as_mut().unwrap().tip = Some("DeleteBody".into());
        d.settle(&mut t);
        assert_eq!(ids(&t), ["Fuselage", "FlapR"]);
        let status = &t.objects[&ObjectName::from("DeleteBody")].status;
        assert!(
            matches!(status, ObjectStatus::Error { message, summary, .. }
                if message == "Flap L no longer exists. No earlier feature makes it."
                    && summary.as_ref().is_some_and(|s| *s == SUMMARY)),
            "{status:?}"
        );
        let got = d.get(&t, &"DeleteBody".into()).unwrap();
        assert_eq!(
            got.refs
                .iter()
                .map(|r| (
                    r.element.object.as_str(),
                    r.problem.as_ref().map(|m| m.english())
                ))
                .collect::<Vec<_>>(),
            [("FlapL", Some("gone".to_owned())), ("FlapR", None)]
        );
        assert!(
            d.update(&mut t, &"DeleteBody".into(), &["FlapL".into()])
                .is_err()
        );
        // edited to what is there, it builds again
        d.update(&mut t, &"DeleteBody".into(), &["FlapR".into()])
            .unwrap();
        assert_eq!(ids(&t), ["Fuselage"]);
        assert!(matches!(
            t.objects[&ObjectName::from("DeleteBody")].status,
            ObjectStatus::Ok
        ));
    }

    #[test]
    fn a_feature_deleted_gives_its_bodies_back() {
        let mut t = tree();
        let mut d = Deletes::default();
        d.create(&mut t, &["FlapL".into()], Some("Mine".into()))
            .unwrap();
        assert_eq!(t.objects[&ObjectName::from("DeleteBody")].label, "Mine");
        let part = t.part.as_mut().unwrap();
        part.features.retain(|f| f.name.as_str() != "DeleteBody");
        part.tip = Some("Import".into());
        t.objects.remove(&ObjectName::from("DeleteBody"));
        d.settle(&mut t);
        assert_eq!(ids(&t), ["Fuselage", "FlapL", "FlapR"]);
        assert!(d.specs.is_empty());
    }

    #[test]
    fn refuses_nothing_and_what_is_not_a_body() {
        let mut t = tree();
        let mut d = Deletes::default();
        assert!(d.create(&mut t, &[], None).is_err());
        assert!(d.create(&mut t, &["Import".into()], None).is_err());
        assert_eq!(t.part.as_ref().unwrap().features.len(), 1);
    }
}
