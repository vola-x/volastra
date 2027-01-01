//! A branch of a drawing merged into another: by sheet and by view, a view's
//! dimensions and notes going with it. What only one branch changed is taken;
//! what both added is kept; a view is a question where both changed how it is
//! set, or the same thing placed in it, and where one deleted what the other
//! changed or built on. A drawing is the app's, so this is no engine's: the
//! rows it answers with are the engine's merge's (`cad_protocol::merge`),
//! which one view shows for every kind. Pure.
//!
//! Both branches number what they add from the same number on, so what is new
//! in the other is numbered again as it comes in. [`Note`] keeps those numbers
//! with the drawing: the next merge of the same branch finds what this one
//! brought.

use crate::geom::{self, P2};
use crate::model::{
    AnnId, AnnKind, Annotation, Drawing, ModelId, ModelLink, Placement, Sheet, SheetId, View,
    ViewId, ViewKind,
};
use crate::outline::Item;
use crate::style::StyleKind;
use cad_core::ids::ConfigurationId;
use cad_protocol::merge::{
    Answer, Change, Configured, Conflict, DrawingField as F, DrawnView, Row, Side, Unit, UnitIs,
    Values, What,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// `path` with no "..": the same file is the same text.
fn plain_path(path: &str) -> String {
    use std::path::{Component, Path, PathBuf};
    let mut out = PathBuf::new();
    for c in Path::new(path).components() {
        if c != Component::ParentDir || !out.pop() {
            out.push(c);
        }
    }
    out.display().to_string()
}

/// The setting of what a branch placed that was not there before.
const ADDED: &str = "added";

/// A version, and where the middle of each of its views is on its sheet.
type At<'a> = (&'a Drawing, &'a BTreeMap<ViewId, P2>);

/// A version merged into the drawing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub version: String,
    pub branch: String,
    /// What it had that was numbered again: its number there, and here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<(u32, u32)>,
}

/// Three versions of a drawing in one set of numbers, the branch's merged
/// into, and what each branch did.
pub struct Merge {
    pub base: Drawing,
    pub ours: Drawing,
    pub theirs: Drawing,
    note: Note,
    /// The common version's numbers that are others here, there and here.
    base_ids: Vec<(u32, u32)>,
    /// [`Merge::seen_at`].
    middles: [BTreeMap<ViewId, P2>; 3],
    next_id: u32,
    /// What differs of each sheet and view the common version has.
    did: BTreeMap<Item, Vec<Unit>>,
}

/// The merge as answered so far.
pub struct Made {
    pub drawing: Drawing,
    /// Each sheet followed by its views, what was deleted where it was.
    pub rows: Vec<Row>,
    /// What is on no sheet: only what differs.
    pub others: Vec<Row>,
    /// The merge's sheets, and which of the three have each.
    pub sheets: Vec<Configured>,
}

/// A view's settings, and the fields of its data each is.
const VIEW: [(F, &[&str]); 17] = [
    (F::Name, &["name"]),
    (F::Sheet, &["sheet"]),
    (F::Model, &["model"]),
    (F::Direction, &["kind"]),
    (F::Position, &["at", "label_at", "aligned"]),
    (F::Rotation, &["turn"]),
    (F::Scale, &["scale"]),
    (F::HiddenLines, &["hidden_lines"]),
    (F::TangentEdges, &["tangent"]),
    (F::Label, &["letter", "show_label"]),
    (F::Components, &["hidden_parts", "ghosts", "uncut_parts"]),
    (F::Styles, &["hatch", "part_hatches", "line", "edge_lines"]),
    (F::Sketch, &["sketch"]),
    (F::DisplayState, &["display_state"]),
    (F::ExplodedView, &["exploded", "explode_lines"]),
    (F::Hidden, &["hidden"]),
    (F::Locked, &["locked"]),
];

/// A sheet's, but for its title block's fields. Where it lies on the canvas is
/// no change of the drawing.
const SHEET: [(F, &[&str]); 7] = [
    (F::Name, &["name"]),
    (F::Paper, &["paper", "orientation", "custom"]),
    (F::Scale, &["scale"]),
    (F::Template, &["template", "own", "role"]),
    (F::Sketch, &["sketch"]),
    (F::Hidden, &["hidden"]),
    (F::Locked, &["locked"]),
];

const SETTINGS: [(F, &[&str]); 7] = [
    (F::Standard, &["standard"]),
    (F::Projection, &["projection"]),
    (F::Units, &["units"]),
    (F::MassUnits, &["mass"]),
    (F::Precision, &["precision"]),
    (F::AnglePrecision, &["angle_precision"]),
    (
        F::DimensionText,
        &["linear_text", "angle_text", "radius_text", "diameter_text"],
    ),
];

/// A model's, but for what it last saw of its part, which is no change of the
/// user's.
const MODEL: [(F, &[&str]); 3] = [
    (F::Version, &["path", "rel"]),
    (F::Configuration, &["configuration"]),
    (F::Properties, &["properties"]),
];

/// Where a sheet or a view of the merge is from.
#[derive(Clone, Debug, PartialEq)]
enum Takes {
    Gone,
    Whole(Side),
    /// The branch merged into's, but for the settings said to be the other's.
    Units(BTreeMap<String, Side>),
}

#[derive(Clone, Debug)]
struct Decided {
    from: Option<Side>,
    change: Option<Change>,
    conflict: Option<Conflict>,
    units: Vec<Unit>,
    gone_in: Option<Side>,
    dropped: bool,
    takes: Takes,
}

impl Decided {
    fn new(from: Option<Side>, change: Option<Change>, takes: Takes) -> Decided {
        Decided {
            from,
            change,
            conflict: None,
            units: vec![],
            gone_in: None,
            dropped: false,
            takes,
        }
    }
}

/// `x`'s data without what the drawing only remembers of the model (an
/// anchor's last geometry): that moves with the part, not with the user.
fn data(x: &impl Serialize) -> Value {
    fn strip(v: &mut Value) {
        match v {
            Value::Object(m) => {
                if m.contains_key("reference") && m.contains_key("element") {
                    m.remove("last");
                    m.remove("hole");
                }
                m.values_mut().for_each(strip);
            }
            Value::Array(a) => a.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let mut v = serde_json::to_value(x).unwrap_or_default();
    strip(&mut v);
    v
}

/// A name the drawing gives its sheets by their place, which changes with it.
fn numbered(name: &str) -> bool {
    name.strip_prefix("Sheet")
        .is_some_and(|n| n.parse::<usize>().is_ok())
}

/// `ours` in order, each of `theirs` it has not after what it follows there,
/// then each of `base` neither has.
fn spliced<T: Ord + Clone>(ours: &[T], theirs: &[T], base: &[T]) -> Vec<T> {
    let mut out = ours.to_vec();
    for more in [theirs, base] {
        let mut after: Option<usize> = None;
        for x in more {
            match out.iter().position(|y| y == x) {
                Some(i) => after = Some(i),
                None => {
                    let i = after.map_or(0, |i| i + 1);
                    out.insert(i, x.clone());
                    after = Some(i);
                }
            }
        }
    }
    out
}

/// The order both have changed nothing of, or the one that changed it has.
fn in_order<T: Ord + Clone>(base: &[T], ours: &[T], theirs: &[T]) -> Vec<T> {
    let common = |of: &[T], a: &[T], b: &[T]| -> Vec<T> {
        of.iter()
            .filter(|x| a.contains(x) && b.contains(x))
            .cloned()
            .collect()
    };
    let was = common(base, ours, theirs);
    if common(ours, base, theirs) == was && common(theirs, base, ours) != was {
        spliced(theirs, ours, base)
    } else {
        spliced(ours, theirs, base)
    }
}

/// Every number in `d` as `to` has it.
fn number_again(d: &mut Drawing, to: &dyn Fn(u32) -> u32) {
    for s in &mut d.sheets {
        s.id.0 = to(s.id.0);
    }
    for m in &mut d.models {
        m.id.0 = to(m.id.0);
    }
    for v in &mut d.views {
        v.id.0 = to(v.id.0);
        v.sheet.0 = to(v.sheet.0);
        v.model.0 = to(v.model.0);
        match &mut v.kind {
            ViewKind::Model { .. } | ViewKind::Flat { .. } => {}
            ViewKind::Projected { parent, .. }
            | ViewKind::Section { parent, .. }
            | ViewKind::Detail { parent, .. } => parent.0 = to(parent.0),
        }
    }
    for a in &mut d.annotations {
        a.id.0 = to(a.id.0);
        match &mut a.placement {
            Placement::View(v) => v.0 = to(v.0),
            Placement::Sheet(s) => s.0 = to(s.0),
        }
        match &mut a.kind {
            AnnKind::Bom(b) => b.model.0 = to(b.model.0),
            AnnKind::BendTable(b) => b.view.0 = to(b.view.0),
            AnnKind::Symbol(s) => {
                if let crate::symbols::On::Annotation(on) = &mut s.on {
                    on.0 = to(on.0);
                }
            }
            _ => {}
        }
    }
}

fn numbers(d: &Drawing) -> BTreeSet<u32> {
    (d.sheets.iter().map(|x| x.id.0))
        .chain(d.models.iter().map(|x| x.id.0))
        .chain(d.views.iter().map(|x| x.id.0))
        .chain(d.annotations.iter().map(|x| x.id.0))
        .collect()
}

/// What number `id` of a version became by the merges `through` on the way
/// from it to `at`.
fn along(at: &Drawing, through: &[String], id: u32) -> u32 {
    through.iter().fold(id, |id, version| {
        (at.merged.iter())
            .find(|n| n.version == *version)
            .and_then(|n| n.ids.iter().find(|(there, _)| *there == id))
            .map_or(id, |(_, here)| *here)
    })
}

/// What differs between the three, setting by setting.
fn settings(
    table: &[(F, &[&str])],
    [b, o, t]: [&Value; 3],
    text: &dyn Fn(F) -> [Option<String>; 3],
) -> Vec<Unit> {
    let of = |v: &Value, keys: &[&str]| -> Vec<Value> {
        keys.iter()
            .map(|k| v.get(*k).cloned().unwrap_or_default())
            .collect()
    };
    table
        .iter()
        .filter_map(|(field, keys)| {
            let [b, o, t] = [b, o, t].map(|v| of(v, keys));
            // changed alike in both is no difference
            if o == t || (o == b && t == b) {
                return None;
            }
            let [base, ours, theirs] = text(*field);
            Some(Unit {
                key: word(*field),
                ours: o != b,
                theirs: t != b,
                is: UnitIs::Drawing {
                    field: *field,
                    name: None,
                    values: Values { base, ours, theirs },
                },
            })
        })
        .collect()
}

fn word(field: F) -> String {
    match serde_json::to_value(field) {
        Ok(Value::String(s)) => s,
        _ => String::new(),
    }
}

/// `into` with each setting `picks` gives the other branch as `theirs` has it.
fn mixed<T: Serialize + serde::de::DeserializeOwned + Clone>(
    table: &[(F, &[&str])],
    into: &T,
    theirs: &T,
    picks: &BTreeMap<String, Side>,
) -> T {
    let (Ok(mut out), Ok(from)) = (serde_json::to_value(into), serde_json::to_value(theirs)) else {
        return into.clone();
    };
    let mut any = false;
    for (field, keys) in table {
        if picks.get(&word(*field)) != Some(&Side::Theirs) {
            continue;
        }
        for k in *keys {
            let Some(m) = out.as_object_mut() else {
                continue;
            };
            match from.get(*k) {
                Some(v) => m.insert((*k).to_owned(), v.clone()),
                None => m.remove(*k),
            };
            any = true;
        }
    }
    if !any {
        return into.clone();
    }
    serde_json::from_value(out).unwrap_or_else(|_| into.clone())
}

fn is(u: &Unit, is: F) -> bool {
    matches!(&u.is, UnitIs::Drawing { field, .. } if *field == is)
}

/// Asks nothing though both did it: what each added is kept, and where both
/// moved a view it is where the branch merged into has it.
fn settled(u: &Unit) -> bool {
    is(u, F::Added) || is(u, F::Position)
}

/// Two branches' settings of one thing: a question where both changed some and
/// `asks`, and which branch each is from.
fn decide(units: Vec<Unit>, asks: bool, answer: Option<&Answer>) -> Decided {
    let by = |s: Side| {
        units
            .iter()
            .any(|u| if s == Side::Ours { u.ours } else { u.theirs })
    };
    let (ours, theirs) = (by(Side::Ours), by(Side::Theirs));
    let picks: BTreeMap<String, Side> = units
        .iter()
        .filter_map(|u| {
            let side = match answer.filter(|_| asks) {
                Some(Answer::One(s)) => Some(*s),
                Some(Answer::Both(p)) => p.get(&u.key).copied().or_else(|| u.changed_by()),
                None if asks => Some(Side::Ours),
                None => u.changed_by(),
            };
            // what each added is kept beside the other's
            let both = side.is_none() && is(u, F::Added);
            (!both).then(|| (u.key.clone(), side.unwrap_or(Side::Ours)))
        })
        .collect();
    let mut d = Decided::new(None, None, Takes::Units(picks));
    if asks {
        let answered = match answer {
            None => false,
            Some(Answer::One(_)) => true,
            Some(Answer::Both(p)) => units
                .iter()
                .all(|u| p.contains_key(&u.key) || u.changed_by().is_some() || settled(u)),
        };
        let units = units.into_iter().filter(|u| !is(u, F::Position)).collect();
        d.conflict = Some(Conflict {
            ours: Change::Changed,
            theirs: Change::Changed,
            both: true,
            units,
            values: None,
            answer: answer.cloned(),
            answered,
        });
        return d;
    }
    if ours || theirs {
        d.change = Some(Change::Changed);
        d.from = match (ours, theirs) {
            (true, false) => Some(Side::Ours),
            (false, true) => Some(Side::Theirs),
            _ => None,
        };
    }
    d.units = units;
    d
}

/// One thing that is one value, a variable or a style: which branch's it is.
fn whole<T: Clone>(
    [b, o, t]: [Option<&T>; 3],
    same: &dyn Fn(&T, &T) -> bool,
    values: Option<Values>,
    answer: Option<&Answer>,
) -> (Option<Decided>, Option<T>) {
    let eq = |x: Option<&T>, y: Option<&T>| match (x, y) {
        (Some(x), Some(y)) => same(x, y),
        (None, None) => true,
        _ => false,
    };
    let change = |now: Option<&T>| match (b, now) {
        (None, _) => Change::Added,
        (_, None) => Change::Deleted,
        _ => Change::Changed,
    };
    match (eq(o, b), eq(t, b)) {
        (true, true) => (None, o.cloned()),
        _ if eq(o, t) => (None, o.cloned()),
        (false, true) => (
            Some(Decided::new(
                Some(Side::Ours),
                Some(change(o)),
                Takes::Whole(Side::Ours),
            )),
            o.cloned(),
        ),
        (true, false) => (
            Some(Decided::new(
                Some(Side::Theirs),
                Some(change(t)),
                Takes::Whole(Side::Theirs),
            )),
            t.cloned(),
        ),
        (false, false) => {
            let side = match answer {
                Some(Answer::One(s)) => Some(*s),
                _ => None,
            };
            let mut d = Decided::new(None, None, Takes::Whole(side.unwrap_or(Side::Ours)));
            d.conflict = Some(Conflict {
                ours: change(o),
                theirs: change(t),
                both: false,
                units: vec![],
                values: values.filter(|_| o.is_some() && t.is_some()),
                answer: side.map(Answer::One),
                answered: side.is_some(),
            });
            let now = if side == Some(Side::Theirs) { t } else { o };
            (Some(d), now.cloned())
        }
    }
}

fn row(key: String, what: What, label: String, d: Decided, values: Option<Values>) -> Row {
    Row {
        key,
        what,
        label,
        from: d.from,
        change: d.change,
        values: values.filter(|_| d.conflict.is_none()),
        conflict: d.conflict,
        units: d.units,
        follows: vec![],
        suppressed: None,
        called: None,
        gone_in: d.gone_in,
        dropped: d.dropped,
        same: None,
        fails: None,
    }
}

/// `called`, where one of them is not `now`.
fn called(now: &str, called: [Option<String>; 3]) -> Option<Values> {
    let other = called.iter().flatten().any(|c| c != now);
    let [base, ours, theirs] = called;
    other.then_some(Values { base, ours, theirs })
}

impl Merge {
    /// `theirs`, version `note` of another branch, into `ours`; `base`, the
    /// version both come from; `through`, the versions merged on the way from
    /// it to each.
    pub fn open(
        ours: Drawing,
        mut base: Drawing,
        mut theirs: Drawing,
        (version, branch): (String, String),
        through: [&[String]; 2],
    ) -> Merge {
        let here = |id| along(&ours, through[0], id);
        let there: BTreeMap<u32, u32> = numbers(&base)
            .into_iter()
            .map(|id| (along(&theirs, through[1], id), here(id)))
            .collect();
        let mut next_id = ours.next_id.max(base.next_id);
        // a part both added is one model
        let known = numbers(&base);
        let mut given: BTreeMap<u32, u32> = theirs
            .models
            .iter()
            .filter(|m| !there.contains_key(&m.id.0))
            .filter_map(|m| {
                let same = |x: &&ModelLink| {
                    !known.contains(&x.id.0)
                        && x.same_part(m)
                        && x.id != m.id
                        && x.configuration == m.configuration
                        || x.id == m.id && x.uid.is_some() && x.same_part(m)
                };
                let one = ours.models.iter().find(same)?;
                Some((m.id.0, one.id.0))
            })
            .collect();
        for id in numbers(&theirs) {
            if !there.contains_key(&id) && !given.contains_key(&id) {
                given.insert(id, next_id);
                next_id += 1;
            }
        }
        number_again(&mut theirs, &|id| {
            there
                .get(&id)
                .or_else(|| given.get(&id))
                .copied()
                .unwrap_or(id)
        });
        let numbers_before = numbers(&base);
        number_again(&mut base, &here);
        let base_ids = (numbers_before.into_iter())
            .map(|id| (id, here(id)))
            .filter(|(a, b)| a != b)
            .collect();
        let ids = there
            .into_iter()
            .chain(given)
            .filter(|(a, b)| a != b)
            .collect();
        let mut out = Merge {
            base,
            ours,
            theirs,
            note: Note {
                version,
                branch,
                ids,
            },
            base_ids,
            middles: Default::default(),
            next_id,
            did: BTreeMap::new(),
        };
        out.did = out.compared();
        out
    }

    /// What number `id` of the common version's file is here, and of the merged
    /// branch's.
    pub fn of_base(&self, id: u32) -> u32 {
        let is = self.base_ids.iter().find(|(there, _)| *there == id);
        is.map_or(id, |(_, here)| *here)
    }

    pub fn of_theirs(&self, id: u32) -> u32 {
        let is = self.note.ids.iter().find(|(there, _)| *there == id);
        is.map_or(id, |(_, here)| *here)
    }

    fn of(&self, side: Side) -> &Drawing {
        match side {
            Side::Ours => &self.ours,
            Side::Theirs => &self.theirs,
        }
    }

    /// What differs of each sheet and view of the common version; where a
    /// branch deleted it, that branch counts as having changed nothing.
    fn compared(&self) -> BTreeMap<Item, Vec<Unit>> {
        let mut out: BTreeMap<Item, Vec<Unit>> = BTreeMap::new();
        let [b, o, t] = [&self.base, &self.ours, &self.theirs];
        for s in &b.sheets {
            let three = [Some(s), o.sheet(s.id), t.sheet(s.id)].map(|x| x.unwrap_or(s));
            let of = [
                b,
                if o.sheet(s.id).is_some() { o } else { b },
                if t.sheet(s.id).is_some() { t } else { b },
            ];
            let said = three.map(|x| {
                let mut v = data(x);
                if numbered(&x.name)
                    && let Some(m) = v.as_object_mut()
                {
                    m.remove("name");
                }
                v
            });
            let mut units = settings(&SHEET, said.each_ref(), &|f| {
                [0, 1, 2].map(|i| sheet_text(of[i], three[i], f))
            });
            let names: BTreeSet<&String> = three.iter().flat_map(|x| x.fields.keys()).collect();
            for name in names {
                let [b, o, t] = three.map(|x| x.fields.get(name).cloned().unwrap_or_default());
                if o == t || (o == b && t == b) {
                    continue;
                }
                units.push(Unit {
                    key: format!("title/{name}"),
                    ours: o != b,
                    theirs: t != b,
                    is: UnitIs::Drawing {
                        field: F::TitleBlock,
                        name: Some(name.clone()),
                        values: Values {
                            base: Some(b),
                            ours: Some(o),
                            theirs: Some(t),
                        },
                    },
                });
            }
            out.insert(Item::Sheet(s.id), units);
        }
        for v in &b.views {
            let three = [Some(v), o.view(v.id), t.view(v.id)].map(|x| x.unwrap_or(v));
            let of = [
                b,
                if o.view(v.id).is_some() { o } else { b },
                if t.view(v.id).is_some() { t } else { b },
            ];
            let said = three.map(data);
            let mut units = settings(&VIEW, said.each_ref(), &|f| {
                [0, 1, 2].map(|i| view_text(of[i], three[i], f))
            });
            for u in &mut units {
                if let UnitIs::Drawing { field, .. } = &mut u.is
                    && *field == F::Direction
                {
                    *field = match v.kind {
                        ViewKind::Section { .. } => F::CutLine,
                        ViewKind::Detail { .. } => F::DetailCircle,
                        _ => F::Direction,
                    };
                }
            }
            out.insert(Item::View(v.id), units);
        }
        self.placed(&mut out);
        out
    }

    /// What differs of what is placed on each: the same dimension or note, one
    /// by one, and how many each branch added.
    fn placed(&self, out: &mut BTreeMap<Item, Vec<Unit>>) {
        fn by_id(d: &Drawing) -> BTreeMap<AnnId, &Annotation> {
            d.annotations.iter().map(|a| (a.id, a)).collect()
        }
        let [b, o, t] = [&self.base, &self.ours, &self.theirs].map(by_id);
        let had = |d: &Drawing, on: Item| match on {
            Item::Sheet(s) => d.sheet(s).is_some(),
            Item::View(v) => d.view(v).is_some(),
            Item::Ann(_) => false,
        };
        for (id, was) in &b {
            let on = item_of(was.placement);
            let was_data = data(was);
            let did = |now: Option<&&Annotation>, d: &Drawing| match now {
                Some(now) => (data(now) != was_data).then(|| Some(data(now))),
                None => had(d, on).then_some(None),
            };
            let (x, y) = (did(o.get(id), &self.ours), did(t.get(id), &self.theirs));
            if x == y {
                continue;
            }
            if let Some(units) = out.get_mut(&on) {
                units.push(Unit {
                    key: format!("placed/{}", id.0),
                    ours: x.is_some(),
                    theirs: y.is_some(),
                    is: UnitIs::Drawing {
                        field: F::Placed,
                        name: None,
                        values: Values::default(),
                    },
                });
            }
        }
        let added = |now: &BTreeMap<AnnId, &Annotation>| {
            let mut on: BTreeMap<Item, Vec<String>> = BTreeMap::new();
            for (id, a) in now {
                if !b.contains_key(id) {
                    let l = on.entry(item_of(a.placement)).or_default();
                    l.push(id.0.to_string());
                }
            }
            on
        };
        let (ours, theirs) = (added(&o), added(&t));
        for (on, units) in out {
            // by their numbers: whoever shows them has what they say
            let [x, y] = [&ours, &theirs].map(|l| l.get(on).map(|ids| ids.join(" ")));
            if x.is_none() && y.is_none() {
                continue;
            }
            units.push(Unit {
                key: ADDED.to_owned(),
                ours: x.is_some(),
                theirs: y.is_some(),
                is: UnitIs::Drawing {
                    field: F::Added,
                    name: None,
                    values: Values {
                        base: None,
                        ours: x,
                        theirs: y,
                    },
                },
            });
        }
    }

    fn has(&self, d: &Drawing, x: Item) -> bool {
        match x {
            Item::Sheet(s) => d.sheet(s).is_some(),
            Item::View(v) => d.view(v).is_some(),
            Item::Ann(_) => false,
        }
    }

    /// What a view stands on: its sheet, and the view it is made from.
    fn under(d: &Drawing, x: Item) -> Vec<Item> {
        let Item::View(v) = x else { return vec![] };
        let Some(v) = d.view(v) else { return vec![] };
        [Item::Sheet(v.sheet)]
            .into_iter()
            .chain(v.kind.parent().map(Item::View))
            .collect()
    }

    /// `side` deleted something `x` stood on, and `x` with it.
    fn gone_with(&self, x: Item, side: Side) -> bool {
        Self::under(&self.base, x)
            .into_iter()
            .any(|u| !self.has(self.of(side), u) || self.gone_with(u, side))
    }

    /// What `side` did to `x`, which the other deleted: changed it, or what
    /// stands on it.
    fn touched(&self, x: Item, side: Side) -> Option<Change> {
        let changed = |x: Item| {
            let by = |u: &Unit| if side == Side::Ours { u.ours } else { u.theirs };
            self.did.get(&x).is_some_and(|l| l.iter().any(by))
        };
        if changed(x) {
            return Some(Change::Changed);
        }
        let d = self.of(side);
        let mut on = vec![x];
        let mut i = 0;
        while i < on.len() {
            for v in &d.views {
                let v = Item::View(v.id);
                if !on.contains(&v) && Self::under(d, v).contains(&on[i]) {
                    if !self.has(&self.base, v) || changed(v) {
                        return Some(Change::Used);
                    }
                    on.push(v);
                }
            }
            i += 1;
        }
        None
    }

    fn decided(&self, x: Item, answer: Option<&Answer>) -> Option<Decided> {
        let [b, o, t] = [&self.base, &self.ours, &self.theirs].map(|d| self.has(d, x));
        let one = |side, change| Decided::new(Some(side), Some(change), Takes::Whole(side));
        Some(match (b, o, t) {
            (_, false, false) => return None,
            (false, true, false) => one(Side::Ours, Change::Added),
            (false, false, true) => one(Side::Theirs, Change::Added),
            (false, true, true) => Decided::new(None, None, Takes::Whole(Side::Ours)),
            (true, true, true) => {
                let units = self.did.get(&x).cloned().unwrap_or_default();
                let mine = |u: &Unit| !settled(u) && !is(u, F::Placed);
                let set = |s: Side| {
                    units
                        .iter()
                        .any(|u| mine(u) && if s == Side::Ours { u.ours } else { u.theirs })
                };
                let asks = (set(Side::Ours) && set(Side::Theirs))
                    || units.iter().any(|u| u.ours && u.theirs && !settled(u));
                decide(units, asks, answer)
            }
            (true, _, _) => {
                let by = if o { Side::Ours } else { Side::Theirs };
                let gone = by.other();
                let units: Vec<Unit> = self.did.get(&x).cloned().unwrap_or_default();
                if self.gone_with(x, gone) {
                    let mut d = if units.is_empty() {
                        Decided::new(None, None, Takes::Whole(by))
                    } else {
                        one(by, Change::Changed)
                    };
                    d.units = units;
                    d.gone_in = Some(gone);
                    return Some(d);
                }
                let Some(change) = self.touched(x, by) else {
                    return Some(Decided::new(Some(gone), Some(Change::Deleted), Takes::Gone));
                };
                let side = match answer {
                    Some(Answer::One(s)) => Some(*s),
                    _ => None,
                };
                // until it is answered: as the branch merged into has it, but
                // kept where something new stands on it
                let keeps = match side {
                    Some(s) => s == by,
                    None => by == Side::Ours || change == Change::Used,
                };
                let takes = if keeps { Takes::Whole(by) } else { Takes::Gone };
                let mut d = Decided::new(None, None, takes);
                let (ours, theirs) = match by {
                    Side::Ours => (change, Change::Deleted),
                    Side::Theirs => (Change::Deleted, change),
                };
                d.conflict = Some(Conflict {
                    ours,
                    theirs,
                    both: false,
                    units: vec![],
                    values: None,
                    answer: side.map(Answer::One),
                    answered: side.is_some(),
                });
                d.units = units;
                d
            }
        })
    }

    /// The drawing the answers so far come to.
    pub fn answered(&self, answers: &BTreeMap<String, Answer>) -> Made {
        let [b, o, t] = [&self.base, &self.ours, &self.theirs];
        let mut out = o.clone();
        out.next_id = self.next_id;
        let mut decided: BTreeMap<Item, Decided> = BTreeMap::new();

        // the sheets
        let ids = |d: &Drawing| -> Vec<SheetId> { d.sheets.iter().map(|s| s.id).collect() };
        let sheet_order = in_order(&ids(b), &ids(o), &ids(t));
        out.sheets.clear();
        for id in &sheet_order {
            let x = Item::Sheet(*id);
            let Some(d) = self.decided(x, answers.get(&key_of(x))) else {
                continue;
            };
            if let Some(s) = self.sheet(*id, &d.takes) {
                out.sheets.push(s);
            }
            decided.insert(x, d);
        }
        for (i, s) in out.sheets.iter_mut().enumerate() {
            if numbered(&s.name) {
                s.name = format!("Sheet{}", i + 1);
            }
        }

        // the views, each after what it is made from
        let ids = |d: &Drawing| -> Vec<ViewId> { d.views.iter().map(|v| v.id).collect() };
        let view_order = in_order(&ids(b), &ids(o), &ids(t));
        let mut views: BTreeMap<ViewId, View> = BTreeMap::new();
        let mut waiting = view_order.clone();
        while !waiting.is_empty() {
            let before = waiting.len();
            waiting.retain(|id| {
                let on = [t, o]
                    .iter()
                    .filter_map(|d| d.view(*id)?.kind.parent())
                    .any(|p| view_order.contains(&p) && !decided.contains_key(&Item::View(p)));
                if on {
                    return true;
                }
                let x = Item::View(*id);
                let Some(mut d) = self.decided(x, answers.get(&key_of(x))) else {
                    return false;
                };
                if let Some(v) = self.view(*id, &d.takes) {
                    let sheet = out.sheet(v.sheet).is_some();
                    let parent = v.kind.parent().is_none_or(|p| views.contains_key(&p));
                    if sheet && parent {
                        views.insert(*id, v);
                    } else {
                        d.dropped = true;
                    }
                }
                decided.insert(x, d);
                false
            });
            if waiting.len() == before {
                break;
            }
        }
        out.views.clear();
        for id in &view_order {
            let Some(mut v) = views.remove(id) else {
                continue;
            };
            // two sections made apart may both be A-A
            if b.view(*id).is_none() && o.view(*id).is_none() {
                if !v.letter.is_empty()
                    && out
                        .views
                        .iter()
                        .chain(views.values())
                        .any(|x| x.letter == v.letter)
                {
                    let was = std::mem::take(&mut v.letter);
                    let mut all = out.clone();
                    all.views.extend(views.values().cloned());
                    v.letter = all.next_letter();
                    let named = |l: &str| match v.kind {
                        ViewKind::Section { .. } => format!("Section View {l}-{l}"),
                        _ => format!("Detail View {l}"),
                    };
                    if v.name == named(&was) {
                        v.name = named(&v.letter);
                    }
                } else if out
                    .views
                    .iter()
                    .chain(views.values())
                    .any(|x| x.name == v.name)
                    && v.name.starts_with("Drawing View")
                {
                    let mut all = out.clone();
                    all.views.extend(views.values().cloned());
                    v.name = all.next_view_name();
                }
            }
            out.views.push(v);
        }
        self.put(&mut out, &decided);
        self.place(&mut out, &decided);

        let mut others = vec![];
        self.settings(&mut out, answers, &mut others);
        self.models(&mut out, answers, &mut others);
        self.variables(&mut out, answers, &mut others);
        self.styles(&mut out, answers, &mut others);
        self.revisions(&mut out, answers, &mut others);
        self.templates(&mut out);
        for n in &t.merged {
            if !out.merged.iter().any(|x| x.version == n.version) {
                out.merged.push(n.clone());
            }
        }
        out.merged.push(self.note.clone());

        // a row each: a sheet, then its views
        let mut rows = vec![];
        let mut sheets = vec![];
        for id in &sheet_order {
            let Some(d) = decided.remove(&Item::Sheet(*id)) else {
                continue;
            };
            let there = out.sheet(*id).is_some();
            let label = [&out, o, t, b]
                .iter()
                .find_map(|x| x.sheet(*id))
                .map_or_else(String::new, |s| s.name.clone());
            let name = |x: &Drawing| x.sheet(*id).map(|s| s.name.clone());
            let what = What::Sheet {
                sheet: id.0,
                whole: !(there
                    && self.has(b, Item::Sheet(*id))
                    && d.conflict.as_ref().is_none_or(|c| c.both)),
            };
            let mut r = row(key_of(Item::Sheet(*id)), what, label.clone(), d, None);
            r.called = called(&label, [name(b), name(o), name(t)]);
            rows.push(r);
            if there {
                let has = |x: &Drawing| x.sheet(*id).map(|_| ConfigurationId(id.0.into()));
                sheets.push(Configured {
                    id: ConfigurationId(id.0.into()),
                    name: label,
                    ours: o.sheet(*id).is_some(),
                    base: has(b),
                    theirs: has(t),
                    fails: false,
                });
            }
            for v in view_order.iter() {
                let of = [&out, o, t, b].iter().find_map(|x| x.view(*v));
                let Some(of) = of.filter(|x| x.sheet == *id) else {
                    continue;
                };
                let Some(d) = decided.remove(&Item::View(*v)) else {
                    continue;
                };
                // with its sheet, it is the sheet's row that says it
                if !there && d.conflict.is_none() {
                    continue;
                }
                let name = |x: &Drawing| x.view(*v).map(|v| v.name.clone());
                let what = What::View {
                    view: v.0,
                    sheet: id.0,
                    kind: match of.kind {
                        ViewKind::Model { .. } => DrawnView::Model,
                        ViewKind::Projected { .. } => DrawnView::Projected,
                        ViewKind::Section { .. } => DrawnView::Section,
                        ViewKind::Detail { .. } => DrawnView::Detail,
                        ViewKind::Flat { .. } => DrawnView::Flat,
                    },
                };
                let mut r = row(key_of(Item::View(*v)), what, of.name.clone(), d, None);
                r.called = called(&of.name, [name(b), name(o), name(t)]);
                rows.push(r);
            }
        }
        Made {
            drawing: out,
            rows,
            others,
            sheets,
        }
    }

    fn sheet(&self, id: SheetId, takes: &Takes) -> Option<Sheet> {
        let (o, t) = (self.ours.sheet(id), self.theirs.sheet(id));
        match takes {
            Takes::Gone => None,
            Takes::Whole(Side::Ours) => o.cloned(),
            Takes::Whole(Side::Theirs) => t.cloned().map(|mut s| {
                // where it lay on the other's canvas something of ours may
                s.at = None;
                s
            }),
            Takes::Units(picks) => {
                let (o, t) = (o?, t?);
                let mut s = mixed(&SHEET, o, t, picks);
                for (k, side) in picks {
                    let Some(name) = k.strip_prefix("title/") else {
                        continue;
                    };
                    if *side == Side::Theirs {
                        match t.fields.get(name) {
                            Some(v) => s.fields.insert(name.to_owned(), v.clone()),
                            None => s.fields.remove(name),
                        };
                    }
                }
                Some(s)
            }
        }
    }

    fn view(&self, id: ViewId, takes: &Takes) -> Option<View> {
        let (o, t) = (self.ours.view(id), self.theirs.view(id));
        match takes {
            Takes::Gone => None,
            Takes::Whole(Side::Ours) => o.cloned(),
            Takes::Whole(Side::Theirs) => t.cloned(),
            Takes::Units(picks) => Some(mixed(&VIEW, o?, t?, picks)),
        }
    }

    /// Where `side`'s view `id` would be at `scale`: centred where it is, as a
    /// new scale leaves it in the drawing.
    fn at(&self, (d, middles): At<'_>, id: ViewId, scale: f64) -> Option<P2> {
        let v = d.view(id)?;
        let was = d.view_scale(id).value();
        let same = (was - scale).abs() < 1e-12 || matches!(v.kind, ViewKind::Detail { .. });
        let Some(mid) = middles.get(&id).filter(|_| !same) else {
            return Some(v.at);
        };
        let from = geom::sub(v.at, *mid);
        Some(geom::add(*mid, geom::mul(from, scale / was)))
    }

    /// Puts each view of the merge where the branch its place is from has it,
    /// whatever scale its sheet came to have; one made from another as far from
    /// it as there.
    fn put(&self, out: &mut Drawing, decided: &BTreeMap<Item, Decided>) {
        let mut put: BTreeMap<ViewId, P2> = BTreeMap::new();
        let mut waiting: Vec<ViewId> = out.views.iter().map(|v| v.id).collect();
        while !waiting.is_empty() {
            let before = waiting.len();
            waiting.retain(|id| {
                let Some(v) = out.view(*id) else { return false };
                let parent = v.kind.parent();
                if parent.is_some_and(|p| out.view(p).is_some() && !put.contains_key(&p)) {
                    return true;
                }
                let side = match decided.get(&Item::View(*id)).map(|d| &d.takes) {
                    Some(Takes::Whole(s)) => *s,
                    Some(Takes::Units(p)) => {
                        p.get(&word(F::Position)).copied().unwrap_or(Side::Ours)
                    }
                    Some(Takes::Gone) | None => return false,
                };
                let there = (
                    self.of(side),
                    &self.middles[1 + usize::from(side == Side::Theirs)],
                );
                let scale = |v| out.view_scale(v).value();
                let mut at = self.at(there, *id, scale(*id)).unwrap_or(v.at);
                let parent = parent
                    .filter(|_| !matches!(v.kind, ViewKind::Detail { .. }))
                    .and_then(|p| Some((put.get(&p)?, there.0.view(p)?, out.view(p)?)))
                    .filter(|(_, was, now)| was.sheet == now.sheet && now.sheet == v.sheet);
                if let Some((now, was, _)) = parent
                    && let Some(was) = self.at(there, was.id, scale(was.id))
                {
                    at = geom::add(at, geom::sub(*now, was));
                }
                put.insert(*id, at);
                false
            });
            if waiting.len() == before {
                break;
            }
        }
        for v in &mut out.views {
            if let Some(at) = put.get(&v.id) {
                v.at = *at;
            }
        }
    }

    /// Where the middle of each view is drawn on its sheet, in the common
    /// version, here and there. A view is moved where its middle is: a new scale
    /// changes the place of its origin, and one made from another goes where
    /// that goes, and neither is anyone moving it.
    pub fn seen_at(&mut self, middles: [BTreeMap<ViewId, P2>; 3]) {
        self.middles = middles;
        let drawings = [&self.base, &self.ours, &self.theirs];
        let moved = |i: usize, id: ViewId| -> Option<bool> {
            let (b, x) = (self.base.view(id)?, drawings[i].view(id)?);
            if b.label_at != x.label_at || b.aligned != x.aligned {
                return Some(true);
            }
            let by = |id: ViewId| -> Option<P2> {
                let scale = self.base.view_scale(id).value();
                let now = self.at((drawings[i], &self.middles[i]), id, scale)?;
                Some(geom::sub(now, self.base.view(id)?.at))
            };
            let by_itself = by(id)?;
            let with = b.kind.parent().and_then(by).unwrap_or_default();
            let far = |d: P2| geom::dist(d, [0., 0.]) > 0.01;
            Some(far(by_itself) && far(geom::sub(by_itself, with)))
        };
        let mut did = self.did.clone();
        for (x, units) in &mut did {
            let Item::View(id) = x else { continue };
            for u in units.iter_mut().filter(|u| is(u, F::Position)) {
                u.ours &= moved(1, *id).unwrap_or(true);
                u.theirs &= moved(2, *id).unwrap_or(true);
            }
            units.retain(|u| u.ours || u.theirs);
        }
        self.did = did;
    }

    /// The dimensions, notes and tables: each from the branch its view or sheet
    /// has it from.
    fn place(&self, out: &mut Drawing, decided: &BTreeMap<Item, Decided>) {
        let ids = |d: &Drawing| -> Vec<AnnId> { d.annotations.iter().map(|a| a.id).collect() };
        let [b, o, t] =
            [&self.base, &self.ours, &self.theirs].map(|d| -> BTreeMap<AnnId, &Annotation> {
                d.annotations.iter().map(|a| (a.id, a)).collect()
            });
        let mut all: Vec<Annotation> = vec![];
        let order = ids(&self.ours).into_iter().chain(
            ids(&self.theirs)
                .into_iter()
                .filter(|id| !o.contains_key(id)),
        );
        for id in order {
            let Some(any) = o.get(&id).or(t.get(&id)) else {
                continue;
            };
            let on = item_of(any.placement);
            if !self.has(out, on) {
                continue;
            }
            let side = match decided.get(&on).map(|d| &d.takes) {
                None | Some(Takes::Gone) => continue,
                Some(Takes::Whole(s)) => *s,
                Some(Takes::Units(picks)) => {
                    let of = match o.contains_key(&id) {
                        true => Side::Ours,
                        false => Side::Theirs,
                    };
                    match b.contains_key(&id) {
                        true => {
                            let key = format!("placed/{}", id.0);
                            picks.get(&key).copied().unwrap_or(Side::Ours)
                        }
                        false => picks.get(ADDED).copied().unwrap_or(of),
                    }
                }
            };
            let from = if side == Side::Ours { &o } else { &t };
            let kept = from.get(&id).filter(|a| match &a.kind {
                AnnKind::BendTable(x) => out.view(x.view).is_some(),
                _ => true,
            });
            all.extend(kept.map(|a| (*a).clone()));
        }
        // a symbol goes with the dimension it is on
        loop {
            let here: BTreeSet<AnnId> = all.iter().map(|a| a.id).collect();
            let before = all.len();
            all.retain(|a| a.on_annotation().is_none_or(|on| here.contains(&on)));
            if all.len() == before {
                break;
            }
        }
        out.annotations = all;
    }

    fn settings(&self, out: &mut Drawing, answers: &BTreeMap<String, Answer>, rows: &mut Vec<Row>) {
        let three = [&self.base, &self.ours, &self.theirs].map(|d| &d.settings);
        let said = three.map(data);
        let units = settings(&SETTINGS, said.each_ref(), &|f| {
            three.map(|s| settings_text(s, f))
        });
        if units.is_empty() {
            return;
        }
        let by = |s: Side| {
            units
                .iter()
                .any(|u| if s == Side::Ours { u.ours } else { u.theirs })
        };
        let asks = by(Side::Ours) && by(Side::Theirs);
        let d = decide(units, asks, answers.get("settings"));
        if let Takes::Units(p) = &d.takes {
            out.settings = mixed(&SETTINGS, three[1], three[2], p);
        }
        let what = What::DrawingSettings;
        rows.push(row("settings".into(), what, String::new(), d, None));
    }

    fn models(&self, out: &mut Drawing, answers: &BTreeMap<String, Answer>, rows: &mut Vec<Row>) {
        let [b, o, t] = [&self.base, &self.ours, &self.theirs];
        let ids = |d: &Drawing| -> Vec<ModelId> { d.models.iter().map(|m| m.id).collect() };
        let used: BTreeSet<ModelId> = (out.views.iter().map(|v| v.model))
            .chain(out.annotations.iter().filter_map(|a| match &a.kind {
                AnnKind::Bom(b) => Some(b.model),
                _ => None,
            }))
            .collect();
        let mut models = vec![];
        for id in spliced(&ids(o), &ids(t), &[]) {
            let (was, mine, other) = (b.model(id), o.model(id), t.model(id));
            let (Some(x), Some(y)) = (mine, other) else {
                // deleted in one and no longer shown, it goes
                if was.is_none() || used.contains(&id) {
                    models.extend(mine.or(other).cloned());
                }
                continue;
            };
            let three = [was.unwrap_or(x), x, y];
            // where its file is, however each says it
            let said = three.map(|m| {
                let mut v = data(m);
                if let (Some(p), Some(o)) = (&m.path, v.as_object_mut()) {
                    o.insert("path".into(), Value::String(plain_path(p)));
                    o.remove("rel");
                }
                v
            });
            let units = settings(&MODEL, said.each_ref(), &|f| {
                three.map(|m| match f {
                    F::Version => m.path.clone(),
                    F::Configuration => Some(
                        m.configuration
                            .and(m.configuration_name.clone())
                            .unwrap_or_default(),
                    ),
                    _ => None,
                })
            });
            let mut m = x.clone();
            if !units.is_empty() {
                let by = |s: Side| {
                    units
                        .iter()
                        .any(|u| if s == Side::Ours { u.ours } else { u.theirs })
                };
                let key = format!("model/{}", id.0);
                let asks = by(Side::Ours) && by(Side::Theirs);
                let d = decide(units, asks, answers.get(&key));
                if let Takes::Units(p) = &d.takes {
                    let theirs = |f: F| p.get(&word(f)) == Some(&Side::Theirs);
                    if theirs(F::Version) {
                        (m.path, m.rel, m.uid) = (y.path.clone(), y.rel.clone(), y.uid.clone());
                        (m.states, m.exploded) = (y.states.clone(), y.exploded.clone());
                    }
                    if theirs(F::Configuration) {
                        m.configuration = y.configuration;
                        m.configuration_name = y.configuration_name.clone();
                    }
                    if theirs(F::Properties) {
                        m.properties = y.properties.clone();
                    }
                }
                rows.push(row(key, What::DrawnModel, m.label.clone(), d, None));
            }
            models.push(m);
        }
        out.models = models;
    }

    fn variables(
        &self,
        out: &mut Drawing,
        answers: &BTreeMap<String, Answer>,
        rows: &mut Vec<Row>,
    ) {
        let [b, o, t] = [&self.base, &self.ours, &self.theirs].map(|d| &d.variables);
        let names = |l: &[crate::model::Variable]| -> Vec<String> {
            l.iter().map(|v| v.name.clone()).collect()
        };
        out.variables.clear();
        for name in spliced(&names(o), &names(t), &names(b)) {
            let three = [b, o, t].map(|l| l.iter().find(|v| v.name == name));
            let [base, ours, theirs] = three.map(|v| v.map(|v| v.value.clone()));
            let values = Values { base, ours, theirs };
            let key = format!("var/{name}");
            let (d, now) = whole(
                three,
                &|x, y| x == y,
                Some(values.clone()),
                answers.get(&key),
            );
            out.variables.extend(now);
            if let Some(d) = d {
                rows.push(row(key, What::Variable, name, d, Some(values)));
            }
        }
    }

    fn styles(&self, out: &mut Drawing, answers: &BTreeMap<String, Answer>, rows: &mut Vec<Row>) {
        macro_rules! each {
            ($kind:expr, $list:ident) => {{
                let lists = [&self.base, &self.ours, &self.theirs].map(|d| &d.styles.$list);
                let names = lists.map(|l| l.iter().map(|s| s.name.clone()).collect::<Vec<_>>());
                out.styles.$list.clear();
                for name in spliced(&names[1], &names[2], &names[0]) {
                    let key = format!("style/{}/{name}", $kind.arg());
                    let three = lists.map(|l| l.iter().find(|s| s.name == name));
                    let (mut d, mut now) = whole(three, &|x, y| x == y, None, answers.get(&key));
                    // one still used stays, whoever deleted it
                    if now.is_none() && names_style(out, $kind, &name) {
                        now = three[1].or(three[2]).cloned();
                        d = d.filter(|d| d.conflict.is_some());
                    }
                    out.styles.$list.extend(now);
                    if let Some(d) = d {
                        rows.push(row(key, What::DrawingStyle, name, d, None));
                    }
                }
            }};
        }
        each!(StyleKind::Line, lines);
        each!(StyleKind::Hatch, hatches);
        each!(StyleKind::Font, fonts);
        each!(StyleKind::Dimension, dims);
        let [b, o, t] = [&self.base, &self.ours, &self.theirs].map(|d| &d.styles);
        for f in &t.folders {
            if !b.folders.contains(f) && !o.folders.contains(f) {
                out.styles.folders.push(f.clone());
            }
        }
        if o.dim_default == b.dim_default && out.styles.dims.iter().any(|s| s.name == t.dim_default)
        {
            out.styles.dim_default = t.dim_default.clone();
        }
    }

    /// Its revisions as typed, what the next one says and which clouds show:
    /// one thing. What Imbrex says of its releases is no branch's.
    fn revisions(
        &self,
        out: &mut Drawing,
        answers: &BTreeMap<String, Answer>,
        rows: &mut Vec<Row>,
    ) {
        let three = [&self.base, &self.ours, &self.theirs].map(|d| Some(&d.revisions));
        let same = |x: &crate::revisions::Revisions, y: &crate::revisions::Revisions| {
            (&x.typed, &x.next, x.marked) == (&y.typed, &y.next, y.marked)
        };
        let (d, now) = whole(three, &same, None, answers.get("revisions"));
        if let Some(now) = now {
            out.revisions = now;
            out.revisions.released = self.ours.revisions.released.clone();
        }
        if let Some(d) = d {
            let what = What::DrawingRevisions;
            rows.push(row("revisions".into(), what, String::new(), d, None));
        }
    }

    /// The copies of the sheet templates its sheets use, whichever branch they
    /// came with; one both took anew, the branch merged into's.
    fn templates(&self, out: &mut Drawing) {
        let [b, o, t] = [&self.base, &self.ours, &self.theirs];
        for (k, copy) in &t.templates {
            if o.templates.get(k) == b.templates.get(k) {
                out.templates.insert(k.clone(), copy.clone());
            }
        }
        for (k, edits) in &t.format_edits {
            if o.format_edits.get(k) == b.format_edits.get(k) {
                out.format_edits.insert(k.clone(), edits.clone());
            }
        }
    }
}

/// Whether something in `d` is drawn in style `name`.
fn names_style(d: &Drawing, kind: StyleKind, name: &str) -> bool {
    let is = |n: &Option<String>| n.as_deref() == Some(name);
    d.annotations.iter().any(|a| match (kind, &a.kind) {
        (StyleKind::Dimension, AnnKind::Dimension(x)) => is(&x.style),
        (StyleKind::Font, AnnKind::Note(n)) => is(&n.style),
        (StyleKind::Line, _) => is(&a.line),
        _ => false,
    }) || d.views.iter().any(|v| match kind {
        StyleKind::Hatch => is(&v.hatch) || v.part_hatches.values().any(|s| s == name),
        StyleKind::Line => is(&v.line) || v.edge_lines.values().any(|s| s == name),
        _ => false,
    })
}

fn item_of(p: Placement) -> Item {
    match p {
        Placement::View(v) => Item::View(v),
        Placement::Sheet(s) => Item::Sheet(s),
    }
}

fn key_of(x: Item) -> String {
    match x {
        Item::Sheet(s) => format!("sheet/{}", s.0),
        Item::View(v) => format!("view/{}", v.0),
        Item::Ann(a) => format!("placed/{}", a.0),
    }
}

fn sheet_text(d: &Drawing, s: &Sheet, f: F) -> Option<String> {
    Some(match f {
        F::Name => s.name.clone(),
        F::Paper => cad_words::app::clauses(s.paper.name(), s.orientation.word()).to_string(),
        F::Scale => s.scale.to_string(),
        F::Template => {
            s.template.as_ref()?;
            d.template_title(s.id).to_string()
        }
        F::Hidden => s.hidden.to_string(),
        F::Locked => s.locked.to_string(),
        _ => return None,
    })
}

fn view_text(d: &Drawing, v: &View, f: F) -> Option<String> {
    Some(match f {
        F::Name => v.name.clone(),
        F::Sheet => d.sheet(v.sheet)?.name.clone(),
        F::Model => d.model(v.model)?.label.clone(),
        F::Direction => match v.kind {
            ViewKind::Model { orient } => orient.name().to_owned(),
            _ => return None,
        },
        F::Rotation => format!("{}°", (v.turn * 100.).round() / 100.),
        F::Scale => d.view_scale(v.id).to_string(),
        F::HiddenLines => v.hidden_lines.label().to_owned(),
        F::TangentEdges => v.tangent.label().to_owned(),
        F::Label => v.letter.clone(),
        F::DisplayState => d.model(v.model)?.state(v.display_state)?.name.clone(),
        F::ExplodedView => {
            let of = &d.model(v.model)?.exploded;
            of.iter().find(|x| Some(x.id) == v.exploded)?.name.clone()
        }
        F::Hidden => v.hidden.to_string(),
        F::Locked => v.locked.to_string(),
        _ => return None,
    })
}

fn settings_text(s: &crate::model::Settings, f: F) -> Option<String> {
    Some(match f {
        F::Standard => s.standard.label().to_owned(),
        F::Projection => s.projection.label().to_owned(),
        F::Units => s.units.label().to_owned(),
        F::MassUnits => s.mass?.label().to_owned(),
        F::Precision => s.precision.to_string(),
        F::AnglePrecision => s.angle_precision.to_string(),
        _ => return None,
    })
}
