//! The checklist's parts and its table: what every face of a part opens, read
//! as the app reads it (`shape.tessellate`, `feature.get`), against what a row
//! says it must.

use super::common::flows::*;
use super::common::*;
use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_protocol::methods::shape as psh;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// What a double-click on a face opens, in words: the feature, the features
/// that copied it before it, the sketches it uses after it, as in
/// `Mirror1 › LPattern1 › Cut-Extrude1 (Sketch2)`.
pub fn words(opens: &str, copied_by: &[String], sketches: &[String]) -> String {
    let mut s = String::new();
    for c in copied_by {
        s.push_str(c);
        s.push_str(" › ");
    }
    s.push_str(opens);
    if !sketches.is_empty() {
        s.push_str(&format!(" ({})", sketches.join(", ")));
    }
    s
}

/// A part a row builds.
pub struct Part {
    pub e: Engine,
    pub doc: DocId,
}

impl Part {
    pub fn new() -> Part {
        let mut e = Engine::new(0);
        let doc = part(&mut e, "Part");
        Part { e, doc }
    }

    /// A feature made by its call, which must build.
    pub fn make(&mut self, call: Value) -> String {
        create(&mut self.e, self.doc, call)
    }

    pub fn call(&mut self, method: &str, mut params: Value) -> Value {
        params["doc"] = json!(self.doc);
        call(&mut self.e, method, params)
    }

    pub fn tree(&mut self) -> Value {
        tree(&mut self.e, self.doc)
    }

    /// An object's label, as the Features panel shows it.
    pub fn label(&mut self, name: &str) -> String {
        self.tree()["objects"][name]["label"]
            .as_str()
            .unwrap_or_else(|| panic!("{name} is nothing in the tree"))
            .to_owned()
    }

    /// The labels of the sketches a feature uses: those its call's picks are
    /// of, which is what the app shows while it is edited
    /// (`tool_model::uses`).
    pub fn sketches_of(&mut self, feature: &str) -> Vec<String> {
        let got = match self
            .e
            .handle("feature.get", json!({"doc": self.doc, "feature": feature}))
        {
            Ok((v, _)) => v,
            Err(_) => return vec![],
        };
        let tree = self.tree();
        let mut out = BTreeSet::new();
        if let Some(inputs) = got["call"]["inputs"].as_object() {
            for pick in inputs.values().filter_map(Value::as_array).flatten() {
                let name = pick["object"].as_str().unwrap_or_default();
                let object = &tree["objects"][name];
                if object["kind"]["kind"] == "sketch" {
                    out.insert(object["label"].as_str().unwrap_or_default().to_owned());
                }
            }
        }
        out.into_iter().collect()
    }

    /// Each face of the part as the view has it: its number and what it
    /// opens, in words, none where nothing would.
    pub fn faces(&mut self) -> Vec<(String, Option<String>)> {
        self.faces_of("Part", "result")
    }

    pub fn faces_of(&mut self, object: &str, part: &str) -> Vec<(String, Option<String>)> {
        let mesh: psh::TessellateResult =
            serde_json::from_value(shape(&mut self.e, self.doc, object, part)).expect("a mesh");
        let mut known: BTreeMap<(String, Vec<String>), String> = BTreeMap::new();
        mesh.faces
            .iter()
            .map(|f| {
                let (feature, by) = match (&f.opens, &f.made_by) {
                    (Some(o), _) => (
                        o.feature.as_str().to_owned(),
                        o.copied_by.iter().map(|c| c.as_str().to_owned()).collect(),
                    ),
                    (None, Some(m)) => (m.as_str().to_owned(), vec![]),
                    (None, None) => return (f.element.as_str().to_owned(), None),
                };
                let said = match known.get(&(feature.clone(), by.clone())) {
                    Some(s) => s.clone(),
                    None => {
                        let labels: Vec<String> = by.iter().map(|c| self.label(c)).collect();
                        let sketches = self.sketches_of(&feature);
                        let s = words(&self.label(&feature), &labels, &sketches);
                        known.insert((feature, by), s.clone());
                        s
                    }
                };
                (f.element.as_str().to_owned(), Some(said))
            })
            .collect()
    }

    /// What the face at a point opens.
    pub fn opens_at(&mut self, at: [f64; 3]) -> String {
        let face = face_at(&self.e, self.doc, at);
        self.faces()
            .into_iter()
            .find(|(f, _)| *f == face)
            .and_then(|(_, s)| s)
            .unwrap_or_else(|| "nothing".into())
    }

    /// What its faces open, each with how many do.
    pub fn counted(&mut self) -> Vec<String> {
        counted(self.faces())
    }
}

pub fn counted(faces: Vec<(String, Option<String>)>) -> Vec<String> {
    let mut n: BTreeMap<String, usize> = BTreeMap::new();
    for (_, s) in faces {
        *n.entry(s.unwrap_or_else(|| "nothing".into())).or_default() += 1;
    }
    n.into_iter().map(|(s, n)| format!("{s} × {n}")).collect()
}

/// One row as it runs.
pub struct Table {
    name: &'static str,
    kind: bool,
    /// The kinds of feature its parts were built of.
    kinds: BTreeSet<&'static str>,
    cases: Vec<(String, Vec<String>)>,
    checks: usize,
    faces: usize,
    failed: Vec<String>,
}

impl Table {
    pub fn new(name: &'static str, kind: bool) -> Table {
        Table {
            name,
            kind,
            kinds: BTreeSet::new(),
            cases: vec![],
            checks: 0,
            faces: 0,
            failed: vec![],
        }
    }

    pub fn failed(&mut self, why: String) {
        self.failed.push(why);
    }

    /// Every face of the part, against what they must open: each in words
    /// with how many faces do ("Boss-Extrude1 (Sketch1) × 6").
    pub fn all(&mut self, p: &mut Part, what: &str, want: &[&str]) {
        let got = p.counted();
        self.said(p, what, got, want);
    }

    /// The same of a shape other than the part at the bar.
    pub fn all_of(&mut self, p: &mut Part, object: &str, part: &str, what: &str, want: &[&str]) {
        let got = counted(p.faces_of(object, part));
        self.said(p, what, got, want);
    }

    fn said(&mut self, p: &mut Part, what: &str, got: Vec<String>, want: &[&str]) {
        for o in p.e.docs[&p.doc].model.doc.objects() {
            self.kinds.insert(super::rows::kind_of(&o.data));
        }
        self.checks += 1;
        self.faces += got
            .iter()
            .filter_map(|s| s.rsplit(" × ").next()?.parse::<usize>().ok())
            .sum::<usize>();
        let mut want: Vec<String> = want.iter().map(|w| (*w).to_owned()).collect();
        want.sort();
        if got != want {
            self.failed.push(format!(
                "{what}:\n      got  {got:#?}\n      want {want:#?}"
            ));
        }
        self.cases.push((what.to_owned(), got));
    }

    /// The face at a point, against what it must open.
    pub fn at(&mut self, p: &mut Part, what: &str, at: [f64; 3], want: &str) {
        self.checks += 1;
        let got = p.opens_at(at);
        if got != want {
            self.failed.push(format!(
                "{what} at {at:?}:\n      got  {got}\n      want {want}"
            ));
        }
    }

    /// Something else the row holds.
    pub fn holds(&mut self, what: &str, is: bool) {
        self.checks += 1;
        if !is {
            self.failed.push(what.to_owned());
        }
    }

    pub fn done(mut self) -> Done {
        if self.kind && !self.kinds.contains(self.name) {
            self.failed
                .push(format!("no part it built has a {}", self.name));
        }
        Done {
            name: self.name,
            kind: self.kind,
            cases: self.cases,
            checks: self.checks,
            faces: self.faces,
            failed: self.failed,
        }
    }
}

/// A row run.
pub struct Done {
    pub name: &'static str,
    pub kind: bool,
    cases: Vec<(String, Vec<String>)>,
    checks: usize,
    faces: usize,
    failed: Vec<String>,
}

impl Done {
    pub fn passed(&self) -> bool {
        self.failed.is_empty()
    }

    /// The row in a run's output.
    pub fn told(&self) -> String {
        let mut s = format!("{}: {} checks", self.name, self.checks);
        for (what, got) in &self.cases {
            s.push_str(&format!("\n  {what}"));
            for g in got {
                s.push_str(&format!("\n      {g}"));
            }
        }
        for f in &self.failed {
            s.push_str(&format!("\n  FAILS {f}"));
        }
        s
    }
}

/// The rows as the document that is kept.
pub fn document(done: &[Done]) -> String {
    let (kinds, situations): (Vec<&Done>, Vec<&Done>) = done.iter().partition(|d| d.kind);
    let faces: usize = done.iter().map(|d| d.faces).sum();
    let checks: usize = done.iter().map(|d| d.checks).sum();
    let failed = done.iter().filter(|d| !d.passed()).count();
    let mut s = String::from(
        "# What a double-click on a face opens\n\n\
         Written by `make opens` (`crates/cad-engine/tests/opens`), never by hand: every\n\
         face of every part below compared with what the rule says it opens. `Mirror1 › LPattern1 › Cut-Extrude1 (Sketch2)` is a face\n\
         that opens Cut-Extrude1 with Sketch2's dimensions, copied by LPattern1 and then by\n\
         Mirror1. A kind of feature without a row does not compile.\n\n",
    );
    s.push_str(&format!(
        "{} rows, {} passed, {} failed: {checks} checks, {faces} faces.\n",
        done.len(),
        done.len() - failed,
        failed
    ));
    for (title, rows) in [
        ("Every kind of feature", kinds),
        ("Every situation", situations),
    ] {
        s.push_str(&format!(
            "\n## {title}\n\n| | | What was built | What its faces open |\n|---|---|---|---|\n"
        ));
        for d in rows {
            let mark = if d.passed() { "✓" } else { "✗" };
            for (i, (what, got)) in d.cases.iter().enumerate() {
                let (m, name) = if i == 0 { (mark, d.name) } else { ("", "") };
                s.push_str(&format!(
                    "| {m} | {name} | {what} | {} |\n",
                    if got.is_empty() {
                        "no face".to_owned()
                    } else {
                        got.join("<br>")
                    }
                ));
            }
            if d.cases.is_empty() {
                s.push_str(&format!("| {mark} | {} | | |\n", d.name));
            }
        }
    }
    s
}
