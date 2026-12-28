//! What the user gives a body (`part.set_bodies`): its own name, its material and finish (by
//! the entry's id in the app's library; a name from before ids or a script's, which the
//! engine never reads) and a mass typed over what the material gives, kept by the body's
//! lasting id, so every later state of the body has them (a fillet after the material keeps
//! it). A part's own material deleted, or one put in another's place, follows on every body
//! naming it (`part.library_step`'s renames), in the library edit's own step.
//!
//! Each body's record is a document attribute of its own (`body:<id>`): a
//! step records only the bodies it changed, an undo puts them back, a save
//! writes them in `document.json` and the journal has them; nothing
//! rebuilds for them (attributes are no feature's input).

use crate::doc::Doc;
use crate::part::Upto;
use crate::{Answer, Engine, plain, refuse};
use cad_core::ids::ObjectName;
use cad_core::mass::MassOverride;
use cad_core::materials::LookKind;
use cad_features::{Body, Built, Feature, import_body, maker_of};
use cad_model::{Document, Model, ObjectId};
use cad_protocol::RpcError;
use cad_protocol::envelope::ErrorCode;
use cad_protocol::methods::part as pp;
use cad_words::engine::bodies as words;
use serde::{Deserialize, Serialize};

/// Where a body's record is kept among the document's attributes.
pub(crate) const PREFIX: &str = "body:";

/// Where the part's own material is kept.
pub(crate) const PART_MATERIAL: &str = "part:material";

/// The part itself where a configuration says each body's material: no object has id 0, so the part's material varies by
/// configuration as a body's does, under this key.
pub(crate) const PART_KEY: ObjectId = ObjectId(0);

/// Whether body `id` can be in the part no more: the feature that made it is
/// deleted and the Base keeps no row of it. One whose feature
/// is left out of a configuration, or that a later feature took or a pattern
/// of fewer copies left out, is not: it may be there again.
pub(crate) fn maker_gone(doc: &Document<Feature>, id: ObjectId) -> bool {
    id != PART_KEY && doc.get(maker_of(id)).is_none() && crate::base::row_of(doc, id).is_none()
}

/// The material `id` is given itself: a body's own, or for [`PART_KEY`] the
/// part's.
pub(crate) fn own_material(doc: &Document<Feature>, id: ObjectId) -> Option<String> {
    if id == PART_KEY {
        return part_material(doc);
    }
    record(doc, id).material
}

/// The part's own material: what every body without one of its own is
/// made of.
pub(crate) fn part_material(doc: &Document<Feature>) -> Option<String> {
    doc.attr(PART_MATERIAL)
        .and_then(|v| v.as_str().map(str::to_owned))
}

/// Sets the part's own material in the open step (none: no material).
fn put_part_material(m: &mut Model<Feature>, material: Option<String>) {
    m.set_attr(PART_MATERIAL, material.map(serde_json::Value::String));
}

fn key(id: ObjectId) -> String {
    format!("{PREFIX}{}", id.0)
}

/// What the user gave one body; nothing set is no record.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Record {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass: Option<MassOverride>,
    /// A surface other parts may use.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub interface: bool,
}

/// The surface bodies the user offers to other parts, there or not.
pub(crate) fn offered(doc: &Document<Feature>) -> std::collections::BTreeSet<ObjectId> {
    doc.attrs()
        .range(PREFIX.to_owned()..)
        .take_while(|(k, _)| k.starts_with(PREFIX))
        .filter(|(_, v)| v.get("interface").and_then(serde_json::Value::as_bool) == Some(true))
        .filter_map(|(k, _)| Some(ObjectId(k[PREFIX.len()..].parse().ok()?)))
        .collect()
}

impl Record {
    fn is_empty(&self) -> bool {
        *self == Record::default()
    }

    fn slot(&mut self, kind: LookKind) -> &mut Option<String> {
        match kind {
            LookKind::Material => &mut self.material,
            LookKind::Finish => &mut self.finish,
        }
    }

    fn look(&self, kind: LookKind) -> Option<&str> {
        match kind {
            LookKind::Material => self.material.as_deref(),
            LookKind::Finish => self.finish.as_deref(),
        }
    }
}

/// A body's record (none set: the default one). One the engine cannot read
/// (a damaged file) is no record.
pub(crate) fn record(doc: &Document<Feature>, id: ObjectId) -> Record {
    doc.attr(&key(id))
        .and_then(|v| Record::deserialize(v).ok())
        .unwrap_or_default()
}

/// A body's material and finish as it shows them: its own, else, each
/// apart, the body's it was made from (`from_of`: a piece taken off it, a
/// copy of it, its Mirror image), followed while it has none of its own: so what is made of
/// a red body is red until given a look of its own, as a split
/// body keeps its appearance.
pub(crate) fn looks(
    doc: &Document<Feature>,
    built: &BuiltMap,
    id: ObjectId,
) -> (Option<String>, Option<String>) {
    let (material, finish) = chain_looks(doc, built, id);
    // with none of its own, a body is made of the part's
    (material.or_else(|| part_material(doc)), finish)
}

/// The material body `id` is made of in a configuration whose materials
/// are `materials` (a configuration built apart from the one showing): its
/// own there, else what it and those it was made from were given, else the
/// part's there.
pub(crate) fn material_as(
    doc: &Document<Feature>,
    built: &BuiltMap,
    id: ObjectId,
    materials: &std::collections::BTreeMap<ObjectId, Option<String>>,
) -> Option<String> {
    if let Some(m) = materials.get(&id) {
        return m.clone();
    }
    chain_looks(doc, built, id)
        .0
        .or_else(|| match materials.get(&PART_KEY) {
            Some(m) => m.clone(),
            None => part_material(doc),
        })
}

/// [`looks`] without the part's material: what the body and those it was
/// made from were given (a collapse carries these over as the body's own,
/// never the part's, which stays the part's).
pub(crate) fn chain_looks(
    doc: &Document<Feature>,
    built: &BuiltMap,
    id: ObjectId,
) -> (Option<String>, Option<String>) {
    let (mut material, mut finish) = (None, None);
    let mut at = Some(id);
    // a copy of a piece of a copy of ...: a few deep at most, never round
    for _ in 0..16 {
        let Some(body) = at else { break };
        let r = record(doc, body);
        material = material.or(r.material);
        finish = finish.or(r.finish);
        if material.is_some() && finish.is_some() {
            break;
        }
        at = from_of(doc, built, body);
    }
    (material, finish)
}

/// What a part's features built, by feature (`Results::built`, a save's
/// snapshot's, a configuration's).
pub(crate) type BuiltMap = std::collections::BTreeMap<ObjectId, cad_model::Built<Built>>;

/// The body `id` was made from (`Body::from`), as the feature that made it
/// built it: in its maker's result (a body under the feature's own id or
/// one it made beside it); else in the Base's, a body Free mode keeps; else, a Base row of an older
/// file, from its note (`noted_from`). None for a body made from none.
pub(crate) fn from_of(doc: &Document<Feature>, built: &BuiltMap, id: ObjectId) -> Option<ObjectId> {
    let in_result = |feature: ObjectId| -> Option<Option<ObjectId>> {
        let b = built
            .get(&feature)?
            .result
            .as_ref()
            .ok()?
            .bodies()?
            .get(id)?;
        Some(b.from)
    };
    // its maker's, a made body's or one under the feature's own id (a knit,
    // a surface thickened): later features carry it on as they found it
    if let Some(from) = in_result(maker_of(id)) {
        return from;
    }
    let (base, _) = crate::base::base_of(doc)?;
    in_result(base).flatten().or_else(|| noted_from(doc, id))
}

/// What `b` was made from (`Body::from`, else as its maker built it,
/// `from_of`), as the protocol names it: what the tree, a file and an
/// assembly say of it.
pub(crate) fn from_name(doc: &Document<Feature>, built: &BuiltMap, b: &Body) -> Option<ObjectName> {
    b.from
        .or_else(|| from_of(doc, built, b.id))
        .map(|from| crate::part::body_id_name(doc, from))
}

/// What a Base row kept before rows said what their body was made from
/// (`BaseRow::from`) was made from: worked out from its id (`made_body`:
/// the feature, its source, which copy) and the feature its note keeps,
/// while that holds: a Move/Copy Bodies' copy, a Mirror's image. None for
/// any other body.
pub(crate) fn noted_from(doc: &Document<Feature>, id: ObjectId) -> Option<ObjectId> {
    if id.0 & cad_features::MADE == 0 {
        return None;
    }
    let maker = maker_of(id);
    let note = crate::base::row_of(doc, id)?.note()?;
    if note.feature.id != maker {
        return None;
    }
    let source = |p: &cad_features::Pick| match p {
        cad_features::Pick::Body { body } => Some(*body),
        cad_features::Pick::Element { target } => Some(target.body),
        _ => None,
    };
    let made_of = |k: u32, body: &ObjectId| cad_features::made_body(maker.0, *body, k) == id;
    match &note.feature.data {
        Feature::MoveBodies(m) if m.copy => m
            .bodies
            .iter()
            .filter_map(source)
            .find(|b| (1..=m.count.max(1)).any(|k| made_of(k, b))),
        // an image apart is numbered 0 (`mirror.rs`)
        Feature::Mirror(m) => match &m.of {
            cad_features::MirrorOf::Bodies { bodies } => {
                bodies.iter().filter_map(source).find(|b| made_of(0, b))
            }
            _ => None,
        },
        _ => None,
    }
}

/// Gives body `id` the material and finish it shows as its own where it has
/// none of its own (a collapse: what it showed was a copy's original's or a
/// piece's body's, which are going), in the open step.
pub(crate) fn take_looks(
    m: &mut Model<Feature>,
    id: ObjectId,
    material: Option<String>,
    finish: Option<String>,
) {
    let mut r = record(&m.doc, id);
    let was = r.clone();
    r.material = r.material.or(material);
    r.finish = r.finish.or(finish);
    if r != was {
        put(m, id, &r);
    }
}

/// Changes body `id`'s record in the open step: what a script's `body` says
/// of it.
pub(crate) fn change(m: &mut Model<Feature>, id: ObjectId, f: impl FnOnce(&mut Record)) {
    let mut r = record(&m.doc, id);
    let was = r.clone();
    f(&mut r);
    if r != was {
        put(m, id, &r);
    }
}

/// Sets a body's record in the open step (an empty one taken away).
fn put(m: &mut Model<Feature>, id: ObjectId, r: &Record) {
    let value = (!r.is_empty()).then(|| serde_json::to_value(r).expect("a record is JSON"));
    m.set_attr(&key(id), value);
}

/// What an imported body was in the part it came from:
/// the material it is made of there, the mass typed over its material's,
/// and its finish there.
#[derive(Clone, Debug, Default)]
pub(crate) struct BroughtIn {
    pub material: Option<String>,
    pub mass: Option<MassOverride>,
    pub finish: Option<String>,
}

/// The finish each body of a part's file shows in its default display
/// state, Raw as none, by the body's lasting id, as an
/// assembly using the part shows it: a finish applied in a part goes into
/// the state showing, the body's own staying as it was, and the Import's
/// kept copy leaves the states out, so they are read as it first reads the
/// file. Empty where the file keeps no states (each body's own then).
pub(crate) fn finishes_in_file(bytes: &[u8]) -> std::collections::BTreeMap<u64, Option<String>> {
    use cad_core::display_states::DisplayStates;
    use cad_core::ids::ObjectName;
    let Some((bodies, Some(states))) = cad_files::bodies_and_section(bytes, "display_states")
    else {
        return Default::default();
    };
    let Ok(states) = serde_json::from_value::<DisplayStates>(states) else {
        return Default::default();
    };
    let made_from: std::collections::BTreeMap<ObjectName, ObjectName> = bodies
        .iter()
        .filter_map(|b| Some((ObjectName(b.name.clone()), ObjectName(b.from.clone()?))))
        .collect();
    let shown = states.default_state();
    bodies
        .iter()
        .map(|b| {
            let id = ObjectName(b.name.clone());
            let finish = shown
                .finish_following(&id, b.finish.as_deref(), |x| made_from.get(x))
                .map(str::to_owned);
            (b.id, finish)
        })
        .collect()
}

/// [`masses_in_file`] by the bodies' names, as an assembly knows them.
pub(crate) fn named_masses_in_file(
    bytes: &[u8],
) -> std::collections::BTreeMap<cad_core::ids::ObjectName, MassOverride> {
    let typed = masses_in_file(bytes);
    if typed.is_empty() {
        return Default::default();
    }
    // no section is asked for: its manifest's list of bodies
    let (bodies, _) = cad_files::bodies_and_section(bytes, "").unwrap_or_default();
    bodies
        .into_iter()
        .filter_map(|b| Some((cad_core::ids::ObjectName(b.name), *typed.get(&b.id)?)))
        .collect()
}

/// The masses typed in a part's file, by its bodies' lasting ids: read out
/// of its model as an Import first reads the file (its kept copy holds no
/// model). Empty for what is not a CAD part or a model not read.
pub(crate) fn masses_in_file(bytes: &[u8]) -> std::collections::BTreeMap<u64, MassOverride> {
    // the model's attributes alone: its objects are passed over unread
    #[derive(Deserialize)]
    struct File {
        model: Option<Attrs>,
    }
    #[derive(Deserialize)]
    struct Attrs {
        #[serde(default)]
        attrs: std::collections::BTreeMap<String, serde_json::Value>,
    }
    let Ok(Some(document)) = cad_files::document_of(bytes) else {
        return Default::default();
    };
    let Ok(File { model: Some(m) }) = serde_json::from_slice::<File>(&document) else {
        return Default::default();
    };
    m.attrs
        .into_iter()
        .filter_map(|(k, v)| {
            let id = k.strip_prefix(PREFIX)?.parse::<u64>().ok()?;
            Some((id, Record::deserialize(v).ok()?.mass?))
        })
        .collect()
}

/// Gives imported body `id` what it was in the part it came from, in the
/// open step, each where it has none of its own: so an Import keeps a
/// body's material, typed mass and finish, and Update from File leaves what the
/// user gave it here. They are the body's own from here on,
/// changed and cleared as any.
pub(crate) fn bring_in(m: &mut Model<Feature>, id: ObjectId, brought: &BroughtIn) {
    let mut r = record(&m.doc, id);
    let was = r.clone();
    if r.material.is_none() {
        r.material = brought.material.clone();
    }
    if r.mass.is_none() {
        r.mass = brought.mass;
    }
    if r.finish.is_none() {
        r.finish = brought.finish.clone();
    }
    if r != was {
        put(m, id, &r);
    }
}

/// Gives body `id` a material (none: no material) in the open step: what
/// a configuration showing sets where the body's material varies.
pub(crate) fn set_material(m: &mut Model<Feature>, id: ObjectId, material: Option<String>) {
    if id == PART_KEY {
        if part_material(&m.doc) != material {
            put_part_material(m, material);
        }
        return;
    }
    let mut r = record(&m.doc, id);
    if r.material != material {
        r.material = material;
        put(m, id, &r);
    }
}

/// What the file names an imported body: the Import's table's name for it.
fn imported_name(d: &Doc, id: ObjectId) -> Option<String> {
    let maker = maker_of(id);
    match d.model.doc.get(maker).map(|o| &o.data) {
        Some(Feature::Import(x)) => x.body_of(maker, id).map(|b| b.key.clone()),
        _ => None,
    }
}

/// A body's name (`Body::label`): the user's, else the file's name for an
/// imported body (the kernel keeps it as the body's own), else the feature
/// that last changed it, numbered where that feature left
/// several (`Cut1[2]`, [`Namer::number`]).
pub(crate) fn label(d: &Doc, body: &Body) -> String {
    Namer::new(d).label(body)
}

/// A body's name where only the document is at hand (a save's snapshot, a
/// configuration's copy): the user's, else as the Base keeps it, else the
/// feature that last changed it.
pub(crate) fn plain_label(doc: &Document<Feature>, b: &Body) -> String {
    record(doc, b.id)
        .label
        .or_else(|| crate::base::row_of(doc, b.id).map(|r| r.label.clone()))
        .unwrap_or_else(|| {
            doc.get(b.changed_by)
                .map_or_else(String::new, |o| o.label.clone())
        })
}

/// Names bodies as [`label`] does, many of them: which number a body has
/// among those its feature left is worked out once for all of that feature's,
/// so naming a part's bodies takes one pass over them. Asked of each body
/// apart it took a pass over all of them for every body, and a search of the
/// part for each it passed (over a second for a hull's 1,289 plates). It reads the document as it is made, and is not kept past
/// a change to it.
pub(crate) struct Namer<'a> {
    d: &'a Doc,
    /// The feature that last changed each body, as the part at the bar has it.
    now: std::cell::OnceCell<std::collections::HashMap<ObjectId, ObjectId>>,
    /// Each feature asked about so far, with its bodies' numbers.
    numbers: std::cell::RefCell<
        std::collections::HashMap<ObjectId, std::collections::HashMap<ObjectId, usize>>,
    >,
}

impl<'a> Namer<'a> {
    pub(crate) fn new(d: &'a Doc) -> Self {
        Self {
            d,
            now: Default::default(),
            numbers: Default::default(),
        }
    }

    /// [`label`].
    pub(crate) fn label(&self, body: &Body) -> String {
        self.label_given(body, &record(&self.d.model.doc, body.id))
    }

    /// The same with the body's record already read.
    pub(crate) fn label_given(&self, body: &Body, own: &Record) -> String {
        let d = self.d;
        own.label
            .clone()
            .or_else(|| imported_name(d, body.id))
            // a body the Base keeps: its name as it showed when it went in, as
            // an imported body keeps the file's
            .or_else(|| crate::base::row_of(&d.model.doc, body.id).map(|r| r.label.clone()))
            .unwrap_or_else(|| {
                let name = d.label_of(body.changed_by);
                match self.number(body) {
                    Some(n) => format!("{name}[{n}]"),
                    None => name,
                }
            })
    }

    /// Which of the bodies its feature left this one is, from 1, where the
    /// feature left several called by its name (a cut that split a body,
    /// regions revolved apart, a mirror's images:
    /// `Cut-Extrude1[2]`); none where it left one. Counted in
    /// what the feature's build left, not in the part now, so a piece deleted
    /// later leaves the others their numbers; a body called by a name of its
    /// own (the user's, an imported body's, or a later feature's that changed
    /// it since, as the part at the bar has it) is not counted, so none is left
    /// a lone `[1]`.
    fn number(&self, body: &Body) -> Option<usize> {
        let by = body.changed_by;
        let mut all = self.numbers.borrow_mut();
        let of = all.entry(by).or_insert_with(|| self.counted(by));
        // one its feature left under a name of its own by now is numbered
        // among the others still, where it is asked about as it was before
        match of.get(&body.id) {
            Some(n) if of.len() > 1 => Some(*n),
            Some(_) => None,
            None => self.number_as_was(body),
        }
    }

    /// The bodies `by` left that go by its name, each with its number.
    fn counted(&self, by: ObjectId) -> std::collections::HashMap<ObjectId, usize> {
        let mut out = std::collections::HashMap::new();
        for b in self.left(by) {
            if !self.named_apart(b, by) {
                let n = out.len() + 1;
                out.insert(b.id, n);
            }
        }
        out
    }

    /// The number of a body asked about as it was before it was given a name
    /// of its own, or before a later feature changed it.
    fn number_as_was(&self, body: &Body) -> Option<usize> {
        let by = body.changed_by;
        let (mut n, mut mine) = (0, None);
        for b in self.left(by) {
            if b.id == body.id {
                n += 1;
                mine = Some(n);
            } else if !self.named_apart(b, by) {
                n += 1;
            }
        }
        if n > 1 { mine } else { None }
    }

    /// What `by`'s build left that it made or changed.
    fn left(&self, by: ObjectId) -> impl Iterator<Item = &'a Body> {
        let d = self.d;
        d.results
            .built
            .get(&by)
            .and_then(|b| b.result.as_ref().ok())
            .and_then(|b| b.bodies())
            .into_iter()
            .flat_map(|b| b.iter())
            .filter(move |b| b.changed_by == by)
    }

    /// Whether a body `by` left goes by a name of its own by now.
    fn named_apart(&self, b: &Body, by: ObjectId) -> bool {
        let d = self.d;
        record(&d.model.doc, b.id).label.is_some()
            || imported_name(d, b.id).is_some()
            || self
                .now
                .get_or_init(|| {
                    d.bodies(Upto::Bar)
                        .iter()
                        .map(|b| (b.id, b.changed_by))
                        .collect()
                })
                .get(&b.id)
                .is_some_and(|n| *n != by)
    }
}

/// What a body is called by its id alone (one no longer in the part): the
/// user's name, else the file's for an imported body, else its maker's.
pub(crate) fn label_of(d: &Doc, id: ObjectId) -> String {
    record(&d.model.doc, id)
        .label
        .or_else(|| imported_name(d, id))
        .or_else(|| crate::base::row_of(&d.model.doc, id).map(|r| r.label.clone()))
        .unwrap_or_else(|| d.label_of(maker_of(id)))
}

/// An Import's body's name in its row: the user's, else the file's.
pub(crate) fn import_row_label(d: &Doc, import: ObjectId, serial: u32, key: &str) -> String {
    record(&d.model.doc, import_body(import.0, serial))
        .label
        .unwrap_or_else(|| key.to_owned())
}

/// A name as the protocol gives it: trimmed, and none for an empty one
/// (the kernel's `_name_or_none`).
fn name_or_none(v: &Option<String>) -> Option<String> {
    v.as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// A mass override as kept: what is typed only, none when nothing is (the
/// kernel's `mass_override`).
fn mass_or_none(v: &Option<MassOverride>) -> Result<Option<MassOverride>, RpcError> {
    let Some(m) = v else { return Ok(None) };
    if m.mass.is_some_and(|kg| !(kg.is_finite() && kg > 0.0)) {
        return Err(refuse(words::A_MASS_IS_A_NUMBER_OF));
    }
    if m.centre.iter().flatten().any(|c| !c.is_finite()) {
        return Err(refuse(words::A_CENTRE_IS_X_Y_Z));
    }
    Ok(m.some())
}

/// One field a change sets, and its value as kept.
enum Set {
    Label(Option<String>),
    Look(LookKind, Option<String>),
    Mass(Option<MassOverride>),
}

/// The fields a change sets: one, or a look's material and finish at once.
fn sets(change: &pp::BodyChange) -> Result<Vec<Set>, RpcError> {
    Ok(match change {
        pp::BodyChange::Label(v) => vec![Set::Label(name_or_none(v))],
        pp::BodyChange::Material(v) => vec![Set::Look(LookKind::Material, name_or_none(v))],
        pp::BodyChange::Finish(v) => vec![Set::Look(LookKind::Finish, name_or_none(v))],
        pp::BodyChange::Look { material, finish } => vec![
            Set::Look(LookKind::Material, name_or_none(material)),
            Set::Look(LookKind::Finish, name_or_none(finish)),
        ],
        pp::BodyChange::Mass(v) => vec![Set::Mass(mass_or_none(v)?)],
    })
}

/// The undo step's name, as the kernel names it by the first field set
/// (`handlers/part.py`'s `_step_name`).
fn step_name(first: &Set) -> String {
    match first {
        Set::Label(_) => "Rename Body".into(),
        Set::Mass(Some(_)) => "Override Mass".into(),
        Set::Mass(None) => "Remove Mass Override".into(),
        Set::Look(_, Some(name)) => format!("Apply {name}"),
        Set::Look(LookKind::Material, None) => "Remove Material".into(),
        Set::Look(LookKind::Finish, None) => "Apply Raw".into(),
    }
}

/// `part.set_bodies`: bodies at the bar, by `Body::name`, renamed, given a
/// material or finish or a mass, one undo step (none when nothing
/// changed, as FreeCAD keeps no empty transaction); null gives back the
/// default.
pub fn set_bodies(e: &mut Engine, p: pp::SetBodiesParams) -> Answer {
    let sets = sets(&p.change)?;
    let d = e.doc_mut(p.doc)?;
    // the part's own material
    if p.part {
        let [Set::Look(LookKind::Material, material)] = &sets[..] else {
            return Err(refuse(words::ONLY_A_MATERIAL_GOES_ON_THE));
        };
        if part_material(&d.model.doc) == *material {
            return plain(crate::tree::tree(d));
        }
        let name = p
            .step
            .clone()
            .map_or_else(|| step_name(&sets[0]), String::from);
        let material = material.clone();
        d.step(&name, |m| {
            // one that varies: this is its material in the configuration
            // showing
            if m.configurations().material_varies(PART_KEY) {
                let showing = m.configurations().showing;
                let now = part_material(&m.doc);
                m.set_configuration_material(
                    showing,
                    PART_KEY,
                    material.as_deref(),
                    now.as_deref(),
                )
                .map_err(|e| refuse(e.0))?;
            }
            put_part_material(m, material);
            Ok(())
        })?;
        return plain(crate::tree::tree(d));
    }
    let wanted: Vec<ObjectId> = {
        let at_bar = d.bodies(Upto::Bar);
        let names = crate::part::body_names(&d.model.doc, &at_bar);
        let by_name: std::collections::HashMap<&ObjectName, ObjectId> = names
            .iter()
            .zip(at_bar.iter())
            .map(|(n, b)| (n, b.id))
            .collect();
        let mut wanted = vec![];
        for name in &p.bodies {
            let id = *by_name.get(name).ok_or_else(|| RpcError {
                data: Some(serde_json::json!({ "object": name.as_str() })),
                ..RpcError::new(ErrorCode::ObjectNotFound, words::THAT_BODY_IS_NO_LONGER_IN)
            })?;
            if !wanted.contains(&id) {
                wanted.push(id);
            }
        }
        wanted
    };
    let name = p
        .step
        .clone()
        .map_or_else(|| step_name(&sets[0]), String::from);
    d.step(&name, |m| {
        for id in &wanted {
            let mut r = record(&m.doc, *id);
            for s in &sets {
                match s {
                    Set::Label(v) => r.label = v.clone(),
                    Set::Look(kind, v) => {
                        // one that varies: this is its material in the
                        // configuration showing
                        if *kind == LookKind::Material && m.configurations().material_varies(*id) {
                            let showing = m.configurations().showing;
                            m.set_configuration_material(
                                showing,
                                *id,
                                v.as_deref(),
                                r.material.as_deref(),
                            )
                            .map_err(|e| refuse(e.0))?;
                        }
                        *r.slot(*kind) = v.clone()
                    }
                    Set::Mass(v) => r.mass = *v,
                }
            }
            put(m, *id, &r);
        }
        Ok(())
    })?;
    plain(crate::tree::tree(d))
}

/// Every body naming an entry as `from` naming `to` instead, or none, in the
/// open step (an entry put in another's place, or deleted),
/// the part's own material and every configuration's too:
/// what `part.library_step`'s renames say,
/// each in turn (the kernel's `library_step`). Bodies not at the bar keep
/// theirs too: a body rolled back or merged comes back with its record.
pub(crate) fn rename_in_step(m: &mut Model<Feature>, renames: &[pp::LibraryRename]) {
    for r in renames {
        let to = name_or_none(&r.to);
        let named: Vec<(ObjectId, Record)> = m
            .doc
            .attrs()
            .range(PREFIX.to_owned()..)
            .take_while(|(k, _)| k.starts_with(PREFIX))
            .filter_map(|(k, v)| {
                let id = ObjectId(k[PREFIX.len()..].parse().ok()?);
                let rec = Record::deserialize(v).ok()?;
                (rec.look(r.kind) == Some(r.from.as_str())).then_some((id, rec))
            })
            .collect();
        for (id, mut rec) in named {
            *rec.slot(r.kind) = to.clone();
            put(m, id, &rec);
        }
        // the part's own material follows too
        if r.kind == LookKind::Material && part_material(&m.doc).as_deref() == Some(r.from.as_str())
        {
            put_part_material(m, to.clone());
        }
        // and each configuration's, showing or not
        if r.kind == LookKind::Material {
            m.rename_configuration_material(&r.from, to.as_deref());
        }
    }
}
