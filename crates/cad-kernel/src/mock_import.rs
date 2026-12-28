//! The mock kernel's Import: a STEP file's parts as boxes,
//! named as the file names them, so the Import tool, its panel, the tree's
//! rows under it, ticking a body by a pick in the view, rolling back,
//! deleting and undoing all run without FreeCAD (`--mock-kernel`, the
//! visual tests).
//!
//! It reads no geometry: the file's parts are its products that hold no
//! others (STEP's NEXT_ASSEMBLY_USAGE_OCCURRENCE tree), each a body named
//! after its product, or after its placement where the product's name says
//! nothing (HOOPS Exchange's "0") or the product is placed several times
//! under names of their own (as FreeCAD's adapter names them). Each body is
//! a 20 mm box, eight to a row, in the file's order. The build reports as
//! FreeCAD's adapter does (`feature.progress`: the read, then each body
//! with its box), all at once: there is nothing to stop.

use super::{Attachment, MockDoc, meta};
use cad_core::document::{
    Body, BodyKind, Feature, FeatureBody, FeatureKind, ObjectStatus, ObjectSummary, Part,
};
use cad_core::ids::{ElementKind, ElementName, ObjectName};
use cad_protocol::envelope::{AttachmentMeta, DType, Envelope, ErrorCode};
use cad_protocol::methods::{events, feature, shape};
use cad_tools::{EdgeKind, FaceKind};
use cad_words::kernel::mock_import as words;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

type Failed = (ErrorCode, cad_words::Text);

/// What an Import's call asks, as the mock keeps it:
/// its file, how it reads it, the bodies it leaves out by the file's names
/// for them, Update from File.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Asked {
    pub path: std::path::PathBuf,
    pub make: Make,
    pub hidden: bool,
    pub sew: bool,
    pub skip: Vec<String>,
    pub update_from_file: bool,
}

/// One Import as the mock keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct MockImport {
    /// As last built (`skip` the bodies unticked).
    pub asked: Asked,
    /// Every body its file holds, in the file's order.
    pub found: Vec<Found>,
    pub file: feature::ImportFile,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Found {
    pub name: String,
    pub object: ObjectName,
}

/// How big a body's box is, and how far apart they stand (mm).
const SIZE: f32 = 20.0;
const PITCH: f32 = 30.0;
const ROW: usize = 8;

// -------------------------------------------------------------- the file

/// The file's parts' names, in its order; refused when it is not there or
/// not STEP.
pub(super) fn read(path: &Path) -> Result<Vec<String>, Failed> {
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    // the file by its name, as the kernel's `errors.not_there`
    let bytes = std::fs::read(path).map_err(|_| {
        (
            ErrorCode::InvalidParams,
            words::name_is_not_there_any_more(&name),
        )
    })?;
    // a part the mock saved (standing in for a `.vola`): a box a body
    // of it, named as the part names them
    if let Some(f) = super::mock_files::from_bytes(&bytes) {
        return part_bodies(&f.tree, &name);
    }
    if !bytes.starts_with(b"ISO-10303-21") {
        return Err((
            ErrorCode::InvalidParams,
            words::name_could_not_be_read_as(&name),
        ));
    }
    let text = String::from_utf8_lossy(&bytes);
    let names = part_names(&text);
    if names.is_empty() {
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Imported".into());
        return Ok(vec![stem]);
    }
    Ok(names)
}

/// A saved part's bodies' names, each unique in it, as the app's engine
/// names them (`cad_features::import::read_part`); an assembly is
/// refused, as is a part with no bodies.
fn part_bodies(
    tree: &cad_core::document::DocumentState,
    name: &str,
) -> Result<Vec<String>, Failed> {
    if tree.assembly.is_some() {
        return Err((
            ErrorCode::InvalidParams,
            words::name_is_an_assembly_import_takes(name),
        ));
    }
    let mut taken = BTreeSet::new();
    let mut out = Vec::new();
    for b in tree.part.iter().flat_map(|p| p.bodies.iter()) {
        let base = if b.label.trim().is_empty() {
            b.name.to_string()
        } else {
            b.label.clone()
        };
        let mut n = 2;
        let mut each = base.clone();
        while !taken.insert(each.clone()) {
            each = format!("{base} {n}");
            n += 1;
        }
        out.push(each);
    }
    if out.is_empty() {
        return Err((
            ErrorCode::InvalidParams,
            words::name_holds_no_bodies_there_is(name),
        ));
    }
    Ok(out)
}

/// `#id = TYPE(args)` of the file's DATA section, in order.
fn entities(text: &str) -> Vec<(u64, String, Vec<String>)> {
    let data = text.split_once("DATA;").map_or(text, |(_, d)| d);
    let mut out = vec![];
    for statement in data.split(';') {
        let s = statement.trim();
        let Some(rest) = s.strip_prefix('#') else {
            continue;
        };
        let Some((id, rest)) = rest.split_once('=') else {
            continue;
        };
        let Ok(id) = id.trim().parse::<u64>() else {
            continue;
        };
        let rest = rest.trim();
        let Some(open) = rest.find('(') else {
            continue;
        };
        let kind = rest[..open].trim().to_owned();
        let inner = rest[open + 1..]
            .strip_suffix(')')
            .unwrap_or(&rest[open + 1..]);
        out.push((id, kind, args(inner)));
    }
    out
}

/// Top-level arguments, as text.
fn args(raw: &str) -> Vec<String> {
    let (mut out, mut cur, mut depth, mut quoted) = (vec![], String::new(), 0i32, false);
    for c in raw.chars() {
        match c {
            '\'' => {
                quoted = !quoted;
                cur.push(c);
            }
            '(' if !quoted => {
                depth += 1;
                cur.push(c);
            }
            ')' if !quoted => {
                depth -= 1;
                cur.push(c);
            }
            ',' if !quoted && depth == 0 => out.push(std::mem::take(&mut cur).trim().to_owned()),
            _ => cur.push(c),
        }
    }
    out.push(cur.trim().to_owned());
    out
}

fn string(arg: &str) -> String {
    arg.strip_prefix('\'')
        .and_then(|a| a.strip_suffix('\''))
        .map(|a| a.replace("''", "'"))
        .unwrap_or_default()
}

fn reference(arg: &str) -> Option<u64> {
    arg.trim().strip_prefix('#')?.parse().ok()
}

fn says_nothing(name: &str) -> bool {
    let n = name.trim();
    n.is_empty() || n.chars().all(|c| c.is_ascii_digit())
}

/// The file's parts: the products no other is made of, each where it is
/// placed, named as FreeCAD's adapter names their bodies.
pub(super) fn part_names(text: &str) -> Vec<String> {
    let ents = entities(text);
    let mut products = BTreeMap::new();
    let mut formation = BTreeMap::new();
    let mut definition = BTreeMap::new();
    let mut usages = vec![];
    for (id, kind, a) in &ents {
        match kind.as_str() {
            "PRODUCT" if !a.is_empty() => {
                products.insert(*id, string(&a[0]));
            }
            k if k.starts_with("PRODUCT_DEFINITION_FORMATION") && a.len() > 2 => {
                if let Some(p) = reference(&a[2]) {
                    formation.insert(*id, p);
                }
            }
            "PRODUCT_DEFINITION" if a.len() > 2 => {
                if let Some(f) = reference(&a[2]) {
                    definition.insert(*id, f);
                }
            }
            "NEXT_ASSEMBLY_USAGE_OCCURRENCE" if a.len() > 4 => {
                if let (Some(up), Some(down)) = (reference(&a[3]), reference(&a[4])) {
                    usages.push((up, down, string(&a[1])));
                }
            }
            _ => {}
        }
    }
    let product_of = |pd: u64| {
        definition
            .get(&pd)
            .and_then(|f| formation.get(f))
            .and_then(|p| products.get(p))
            .cloned()
            .unwrap_or_default()
    };
    let assemblies: BTreeSet<u64> = usages.iter().map(|(up, _, _)| *up).collect();
    let leaves: Vec<(String, String)> = if usages.is_empty() {
        products
            .values()
            .map(|p| (p.clone(), String::new()))
            .collect()
    } else {
        usages
            .iter()
            .filter(|(_, down, _)| !assemblies.contains(down))
            .map(|(_, down, instance)| (product_of(*down), instance.clone()))
            .collect()
    };
    // a product placed several times is named by its instances when they
    // name it apart
    let mut names: Vec<String> = leaves
        .iter()
        .map(|(product, instance)| {
            if says_nothing(product) {
                instance.clone()
            } else {
                product.clone()
            }
        })
        .collect();
    for product in leaves
        .iter()
        .map(|(p, _)| p.clone())
        .collect::<BTreeSet<_>>()
    {
        let at: Vec<usize> = (0..leaves.len())
            .filter(|&i| leaves[i].0 == product)
            .collect();
        let own: BTreeSet<&str> = at.iter().map(|&i| leaves[i].1.as_str()).collect();
        if at.len() > 1 && own.len() == at.len() && !own.contains("") {
            for i in at {
                names[i] = leaves[i].1.clone();
            }
        }
    }
    // the last word on clashes, as the adapter's
    let mut taken = BTreeSet::new();
    names
        .into_iter()
        .filter(|n| !n.trim().is_empty())
        .map(|n| {
            let (mut name, mut k) = (n.clone(), 1);
            while taken.contains(&name) {
                k += 1;
                name = format!("{n} ({k})");
            }
            taken.insert(name.clone());
            name
        })
        .collect()
}

/// What an Import makes a body of, as its `make` choice says: each solid of
/// the file, or each part.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Make {
    Solid,
    Part,
}

// ------------------------------------------------------------- the feature

fn options(a: &Asked) -> (Make, bool, bool) {
    (a.make, a.hidden, a.sew)
}

fn skip_of(a: &Asked) -> BTreeSet<String> {
    a.skip.iter().cloned().collect()
}

/// A name for a new object, free in the document: `base`, `base001`, ...
fn free_name(d: &MockDoc, base: &str, more: &BTreeSet<ObjectName>) -> ObjectName {
    let mut n = 0;
    loop {
        let name = if n == 0 {
            ObjectName::from(base)
        } else {
            ObjectName(format!("{base}{n:03}"))
        };
        if !d.tree.objects.contains_key(&name) && !more.contains(&name) {
            return name;
        }
        n += 1;
    }
}

/// The next free label of the kind: Import1, Import2, ...
fn free_label(d: &MockDoc) -> String {
    let taken: BTreeSet<&str> = d.tree.objects.values().map(|o| o.label.as_str()).collect();
    (1..)
        .map(|n| format!("Import{n}"))
        .find(|l| !taken.contains(l.as_str()))
        .unwrap_or_default()
}

/// Makes an Import (`feature.create`) at the bar: its feature, a body
/// object a part of the file, reported as they come into `events`.
pub(super) fn create(
    d: &mut MockDoc,
    p: &feature::CreateParams,
    asked: Asked,
    events: &mut Vec<(Envelope, Vec<Vec<u8>>)>,
) -> Result<ObjectName, Failed> {
    let names = read(&asked.path)?;
    if d.tree.part.is_none() {
        return Err((
            ErrorCode::InvalidParams,
            cad_words::Text::from(words::THE_DOCUMENT_HAS_NO_PART),
        ));
    }
    let lead = free_name(d, "Import", &BTreeSet::new());
    let label = p.label.clone().unwrap_or_else(|| free_label(d));
    d.tree.objects.insert(
        lead.clone(),
        ObjectSummary {
            name: lead.clone(),
            label: label.clone(),
            kind: FeatureKind::Import,
            visible: true,
            status: ObjectStatus::Ok,
            feature: Some(lead.clone()),
            shape: false,
        },
    );
    let found = make_bodies(d, &lead, &names, &asked, p.doc, p.progress, events, &[]);
    let file = file_of(&asked.path);
    d.imports
        .insert(lead.clone(), MockImport { asked, found, file });
    if let Some(part) = d.tree.part.as_mut() {
        let at = part.rollback_index();
        part.features.insert(
            at,
            Feature {
                uses: vec![],
                name: lead.clone(),
                label,
                kind: FeatureKind::Import,
                status: ObjectStatus::Ok,
                suppressed: false,
                visible: true,
                children: vec![],
                bodies: vec![],
            },
        );
        part.tip = Some(lead.clone());
    }
    refresh(d);
    Ok(lead)
}

/// Changes an Import (`feature.update`): ticks; an option read again;
/// Update from File: the file at the call's path read
/// anew, as FreeCAD's adapter does it, and what happened.
pub(super) fn update(
    d: &mut MockDoc,
    p: &feature::UpdateParams,
    events: &mut Vec<(Envelope, Vec<Vec<u8>>)>,
) -> Result<Option<feature::ImportUpdate>, Failed> {
    let Some(old) = d.imports.get(&p.feature).cloned() else {
        return Err((
            ErrorCode::NotImplemented,
            cad_words::Text::from(words::SOLID_FEATURES_NEED_A_REAL_ENGINE),
        ));
    };
    let Some(mut asked) = asked_of(&p.call, Some(&old)) else {
        return Err((
            ErrorCode::InvalidParams,
            cad_words::Text::from(words::AN_IMPORT_CANNOT_BECOME_ANOTHER_FEATURE),
        ));
    };
    if asked.update_from_file {
        return update_from_file(d, p, asked, &old, events).map(Some);
    }
    // the path stays: the part's copy is what is read again
    asked.path = old.asked.path.clone();
    let found = if options(&asked) != options(&old.asked) {
        let names = read(&asked.path)?;
        make_bodies(
            d, &p.feature, &names, &asked, p.doc, p.progress, events, &old.found,
        )
    } else {
        old.found.clone()
    };
    d.imports.insert(
        p.feature.clone(),
        MockImport {
            asked,
            found,
            file: old.file,
        },
    );
    refresh(d);
    Ok(None)
}

/// Update from File in the mock: the file at the call's path read, its
/// bodies found again by their names (the mock has no shapes to find a
/// renamed one by), keeping their objects and ticks; a new one ticked; a
/// gone one goes, and a Delete Body that named it fails (`Deletes::settle`).
/// The mock has no faces, edges or vertices to reference: none are found
/// or lost.
fn update_from_file(
    d: &mut MockDoc,
    p: &feature::UpdateParams,
    mut asked: Asked,
    old: &MockImport,
    events: &mut Vec<(Envelope, Vec<Vec<u8>>)>,
) -> Result<feature::ImportUpdate, Failed> {
    let path = asked.path.clone();
    if !path.is_file() {
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let dir = path
            .parent()
            .map(|s| s.display().to_string())
            .unwrap_or_default();
        return Err((
            ErrorCode::InvalidParams,
            words::name_is_not_in_dir_any(&dir, &name),
        ));
    }
    let names = read(&path)?;
    asked.update_from_file = false;
    asked.skip.retain(|s| names.contains(s));
    let found = make_bodies(
        d, &p.feature, &names, &asked, p.doc, p.progress, events, &old.found,
    );
    // a gone body is no more: what a Delete Body took of it is not put
    // back (`Deletes::settle`), so that Delete Body fails
    let gone: BTreeSet<&ObjectName> = old
        .found
        .iter()
        .filter(|f| !names.contains(&f.name))
        .map(|f| &f.object)
        .collect();
    d.deletes.taken.retain(|(_, _, b)| !gone.contains(&b.id));
    if let Some(part) = d.tree.part.as_mut() {
        part.bodies.retain(|b| !gone.contains(&b.id));
    }
    let was: BTreeSet<&str> = old.found.iter().map(|f| f.name.as_str()).collect();
    let report = feature::ImportUpdate {
        bodies: names.len() as u32,
        new: names
            .iter()
            .filter(|n| !was.contains(n.as_str()))
            .cloned()
            .collect(),
        gone: old
            .found
            .iter()
            .filter(|f| !names.contains(&f.name))
            .map(|f| f.name.clone())
            .collect(),
        renamed: vec![],
        found: 0,
        lost: vec![],
    };
    d.imports.insert(
        p.feature.clone(),
        MockImport {
            asked,
            found,
            file: file_of(&path),
        },
    );
    refresh(d);
    Ok(report)
}

fn file_of(path: &Path) -> feature::ImportFile {
    feature::ImportFile {
        name: path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
        size: std::fs::metadata(path).map_or(0, |m| m.len()),
        skipped: vec![],
        algo: None,
        fixed: None,
    }
}

/// A body object for each name, keeping the objects of bodies the file
/// still gives (`was`), reported as it goes.
#[allow(clippy::too_many_arguments)]
fn make_bodies(
    d: &mut MockDoc,
    lead: &ObjectName,
    names: &[String],
    asked: &Asked,
    doc: cad_core::ids::DocId,
    progress: Option<feature::ProgressParams>,
    events: &mut Vec<(Envelope, Vec<Vec<u8>>)>,
    was: &[Found],
) -> Vec<Found> {
    let skip = skip_of(asked);
    let emit = |events: &mut Vec<(Envelope, Vec<Vec<u8>>)>,
                p: events::FeatureProgress,
                att: Vec<Attachment>| {
        if progress.is_some() {
            events.push(event(p, att));
        }
    };
    let blank = |phase| events::FeatureProgress {
        doc,
        phase,
        fraction: None,
        done: None,
        total: None,
        body: None,
        mesh: None,
    };
    emit(events, blank(events::ProgressPhase::Reading), vec![]);
    emit(
        events,
        events::FeatureProgress {
            fraction: Some(1.0),
            ..blank(events::ProgressPhase::Reading)
        },
        vec![],
    );
    emit(
        events,
        events::FeatureProgress {
            done: Some(0),
            total: Some(names.len() as u32),
            ..blank(events::ProgressPhase::Bodies)
        },
        vec![],
    );
    // the bodies the file no longer gives go
    for gone in was.iter().filter(|f| !names.contains(&f.name)) {
        d.tree.objects.remove(&gone.object);
    }
    let mut out: Vec<Found> = vec![];
    // a new body never takes a gone one's name: what named that (a Delete
    // Body) must not find it in another
    let mut made: BTreeSet<ObjectName> = was.iter().map(|f| f.object.clone()).collect();
    for (i, name) in names.iter().enumerate() {
        let object = match was.iter().find(|f| &f.name == name) {
            Some(f) => f.object.clone(),
            None => free_name(d, "Imported", &made),
        };
        made.insert(object.clone());
        d.tree.objects.insert(
            object.clone(),
            ObjectSummary {
                name: object.clone(),
                label: name.clone(),
                kind: FeatureKind::Other("body".into()),
                visible: !skip.contains(name),
                status: ObjectStatus::Ok,
                feature: Some(lead.clone()),
                shape: true,
            },
        );
        let found = Found {
            name: name.clone(),
            object: object.clone(),
        };
        let (mesh, att) = boxes(&[(place(i), Some(object.clone()))]);
        let mut mesh: shape::TessellateResult = serde_json::from_value(mesh).unwrap_or_default();
        mesh.attachments = att.iter().map(|(m, _)| m.clone()).collect();
        emit(
            events,
            events::FeatureProgress {
                done: Some(i as u32 + 1),
                total: Some(names.len() as u32),
                body: Some(feature::FoundBody {
                    name: name.clone(),
                    kind: BodyKind::Solid,
                    object: object.clone(),
                    ticked: !skip.contains(name),
                }),
                mesh: Some(mesh),
                ..blank(events::ProgressPhase::Bodies)
            },
            att,
        );
        out.push(found);
    }
    out
}

fn event(p: events::FeatureProgress, att: Vec<Attachment>) -> (Envelope, Vec<Vec<u8>>) {
    let metas: Vec<AttachmentMeta> = att.iter().map(|(m, _)| m.clone()).collect();
    (
        Envelope::Event {
            event: events::FEATURE_PROGRESS.into(),
            params: json!(p),
            attachments: metas,
        },
        att.into_iter().map(|(_, b)| b).collect(),
    )
}

/// Where the `i`th body's box stands (its centre).
fn place(i: usize) -> [f32; 3] {
    [
        (i % ROW) as f32 * PITCH,
        (i / ROW) as f32 * PITCH,
        SIZE / 2.0,
    ]
}

/// The part's bodies and each Import's row as the Imports and the bar
/// leave them: an Import's ticked bodies are bodies of the part while it
/// is above the bar; a body keeps what it was given (a name, a material).
pub(super) fn refresh(d: &mut MockDoc) {
    let Some(part) = d.tree.part.as_mut() else {
        return;
    };
    let built: BTreeSet<ObjectName> = part.features[..part.rollback_index()]
        .iter()
        .map(|f| f.name.clone())
        .collect();
    let ours: BTreeSet<&ObjectName> = d
        .imports
        .values()
        .flat_map(|i| i.found.iter().map(|f| &f.object))
        .collect();
    // what a Delete Body took out stays out until it settles again
    // (`mock_delete_body::Deletes::settle`, which puts it back first)
    let taken: BTreeSet<&ObjectName> = d.deletes.taken.iter().map(|(_, _, b)| &b.id).collect();
    let mut bodies: Vec<Body> = part
        .bodies
        .iter()
        .filter(|b| !ours.contains(&b.id))
        .cloned()
        .collect();
    let kept: BTreeMap<ObjectName, Body> = part
        .bodies
        .iter()
        .filter(|b| ours.contains(&b.id))
        .map(|b| (b.id.clone(), b.clone()))
        .collect();
    let order: Vec<ObjectName> = part.features.iter().map(|f| f.name.clone()).collect();
    for name in &order {
        let Some(imp) = d.imports.get(name) else {
            continue;
        };
        let skip = skip_of(&imp.asked);
        let rows: Vec<FeatureBody> = imp
            .found
            .iter()
            .map(|f| FeatureBody {
                id: f.object.clone(),
                label: kept
                    .get(&f.object)
                    .map_or(f.name.clone(), |b| b.label.clone()),
                kind: BodyKind::Solid,
                ticked: !skip.contains(&f.name),
                shape: None,
            })
            .collect();
        if let Some(feature) = part.features.iter_mut().find(|f| &f.name == name) {
            feature.bodies = rows;
        }
        if !built.contains(name) {
            continue;
        }
        for f in imp
            .found
            .iter()
            .filter(|f| !skip.contains(&f.name) && !taken.contains(&f.object))
        {
            bodies.push(kept.get(&f.object).cloned().unwrap_or_else(|| Body {
                role: Default::default(),
                sheet: None,
                from: None,
                made: None,
                name: f.object.clone(),
                id: f.object.clone(),
                label: f.name.clone(),
                kind: BodyKind::Solid,
                visible: true,
                material: None,
                finish: None,
                mass: None,
            }));
        }
    }
    part.bodies = bodies;
}

/// A deleted Import's bodies go with it.
pub(super) fn deleted(d: &mut MockDoc, lead: &ObjectName) {
    if let Some(imp) = d.imports.remove(lead) {
        for f in &imp.found {
            d.tree.objects.remove(&f.object);
        }
    }
    refresh(d);
}

/// `feature.get` of an Import.
pub(super) fn get(d: &MockDoc, lead: &ObjectName) -> Option<feature::GetResult> {
    let imp = d.imports.get(lead)?;
    let part = d.tree.part.as_ref()?;
    let index = part.features.iter().position(|f| &f.name == lead)?;
    Some(feature::GetResult {
        feature: lead.clone(),
        label: part.features[index].label.clone(),
        base: part.features[..index]
            .iter()
            .rev()
            .find(|f| !f.kind.is_sketch())
            .map(|f| f.name.clone()),
        refs: vec![],
        missing: vec![],
        lost: vec![],
        expressions: Default::default(),
        anchor: [
            f64::from(PITCH) * 3.5,
            f64::from(PITCH),
            f64::from(SIZE) / 2.0,
        ],
        axis: [0.0, 0.0, 1.0],
        pivot: None,
        found: found_of(imp),
        file: Some(imp.file.clone()),
        pieces: vec![],
        reach: vec![],
        only: vec![],
        verdicts: Default::default(),
        call: Some(call_of(imp)),
        named_before: None,
    })
}

/// What an Import's call asks: its file, how it
/// reads it, the bodies of the Import it replaces (`was`) its call does not
/// keep left out by their names; a new one keeps every body. None for
/// another tool's call, or one with no file.
pub(super) fn asked_of(call: &feature::ToolCall, was: Option<&MockImport>) -> Option<Asked> {
    let tool = &cad_tools::IMPORT;
    if call.tool != tool.id {
        return None;
    }
    let kept: BTreeSet<&str> = call
        .input("bodies")
        .iter()
        .map(|p| p.object.as_str())
        .collect();
    Some(Asked {
        path: call.text("file")?.into(),
        make: if call.chosen(tool, "make") == Some("part") {
            Make::Part
        } else {
            Make::Solid
        },
        hidden: call.is_on(tool, "hidden"),
        sew: call.is_on(tool, "sew"),
        skip: was.map_or_else(Vec::new, |w| {
            w.found
                .iter()
                .filter(|f| !kept.contains(f.object.as_str()))
                .map(|f| f.name.clone())
                .collect()
        }),
        update_from_file: call.is_on(tool, "update_from_file"),
    })
}

/// An Import as its call (`feature.get`'s): the bodies ticked by their
/// objects.
fn call_of(imp: &MockImport) -> feature::ToolCall {
    let a = &imp.asked;
    let skip = skip_of(a);
    feature::ToolCall::of(&cad_tools::IMPORT)
        .with_text("file", &a.path.to_string_lossy())
        .with_choice(
            "make",
            if a.make == Make::Part {
                "part"
            } else {
                "solid"
            },
        )
        .with_switch("hidden", a.hidden)
        .with_switch("sew", a.sew)
        .with_picks(
            "bodies",
            imp.found
                .iter()
                .filter(|f| !skip.contains(&f.name))
                .map(|f| feature::PickRef::whole(f.object.clone())),
        )
}

pub(super) fn found_of(imp: &MockImport) -> Vec<feature::FoundBody> {
    let skip = skip_of(&imp.asked);
    imp.found
        .iter()
        .map(|f| feature::FoundBody {
            name: f.name.clone(),
            kind: BodyKind::Solid,
            object: f.object.clone(),
            ticked: !skip.contains(&f.name),
        })
        .collect()
}

// ------------------------------------------------------------------ meshes

/// What `shape.tessellate` shows of a document with Imports in it, or
/// None (no Import: the mock's cube). The part: every body at the bar; an
/// Import: the part as built through it (`result`), before it, or the
/// bodies it reads and leaves out (`tool`); a Delete Body's bodies
/// (`removed`); a body object: its box.
pub(super) fn tessellate(
    d: &MockDoc,
    object: &ObjectName,
    which: shape::ShapePart,
) -> Option<(Value, Vec<Attachment>)> {
    if d.imports.is_empty() {
        return None;
    }
    let part = d.tree.part.as_ref()?;
    let placed = placed(d);
    let at = |o: &ObjectName| placed.get(o).copied();
    let of = |names: Vec<ObjectName>| {
        let list: Vec<([f32; 3], Option<ObjectName>)> = names
            .into_iter()
            .filter_map(|n| at(&n).map(|c| (c, Some(n))))
            .collect();
        boxes(&list)
    };
    if *object == part.name {
        return Some(of(part.bodies.iter().map(|b| b.id.clone()).collect()));
    }
    // what a Delete Body takes out, each box its body's
    if which == shape::ShapePart::Removed
        && let Some(bodies) = d.deletes.specs.get(object)
    {
        return Some(of(bodies.iter().map(|(id, _)| id.clone()).collect()));
    }
    if let Some(imp) = d.imports.get(object) {
        let index = part.features.iter().position(|f| &f.name == object)?;
        let skip = skip_of(&imp.asked);
        let before = ticked_through(d, part, &part.features[..index]);
        return Some(match which {
            shape::ShapePart::Before => of(before),
            shape::ShapePart::Tool => of(imp
                .found
                .iter()
                .filter(|f| skip.contains(&f.name))
                .map(|f| f.object.clone())
                .collect()),
            shape::ShapePart::Result => of(ticked_through(d, part, &part.features[..=index])),
            // an Import takes nothing away (refused before it gets here)
            shape::ShapePart::Removed | shape::ShapePart::Flat => of(vec![]),
        });
    }
    at(object).map(|c| boxes(&[(c, Some(object.clone()))]))
}

fn ticked_through(d: &MockDoc, _part: &Part, features: &[Feature]) -> Vec<ObjectName> {
    let mut out = vec![];
    for f in features {
        if let Some(imp) = d.imports.get(&f.name) {
            let skip = skip_of(&imp.asked);
            out.extend(
                imp.found
                    .iter()
                    .filter(|b| !skip.contains(&b.name))
                    .map(|b| b.object.clone()),
            );
        }
    }
    out
}

/// Each Import body object's box centre.
fn placed(d: &MockDoc) -> BTreeMap<ObjectName, [f32; 3]> {
    let mut out = BTreeMap::new();
    let order: Vec<ObjectName> = d
        .tree
        .part
        .iter()
        .flat_map(|p| p.features.iter().map(|f| f.name.clone()))
        .collect();
    let mut i = 0;
    for name in order {
        if let Some(imp) = d.imports.get(&name) {
            for f in &imp.found {
                out.insert(f.object.clone(), place(i));
                i += 1;
            }
        }
    }
    out
}

/// Boxes of `SIZE` at the centres given, each a body's (its faces' `body`),
/// as `shape.tessellate` answers: faces, edges and vertices numbered on
/// through the boxes in order.
pub(super) fn boxes(list: &[([f32; 3], Option<ObjectName>)]) -> (Value, Vec<Attachment>) {
    let h = SIZE / 2.0;
    let mut positions: Vec<f32> = vec![];
    let mut normals: Vec<f32> = vec![];
    let mut indices: Vec<u32> = vec![];
    let mut faces = vec![];
    let mut edge_positions: Vec<f32> = vec![];
    let mut edges = vec![];
    let mut vertex_positions: Vec<f32> = vec![];
    let mut bodies = vec![];
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for (c, body) in list {
        let p = |x: f32, y: f32, z: f32| [c[0] + x, c[1] + y, c[2] + z];
        let quads: [([f32; 3], [[f32; 3]; 4]); 6] = [
            (
                [-1.0, 0.0, 0.0],
                [p(-h, -h, -h), p(-h, -h, h), p(-h, h, h), p(-h, h, -h)],
            ),
            (
                [1.0, 0.0, 0.0],
                [p(h, -h, -h), p(h, h, -h), p(h, h, h), p(h, -h, h)],
            ),
            (
                [0.0, -1.0, 0.0],
                [p(-h, -h, -h), p(h, -h, -h), p(h, -h, h), p(-h, -h, h)],
            ),
            (
                [0.0, 1.0, 0.0],
                [p(-h, h, -h), p(-h, h, h), p(h, h, h), p(h, h, -h)],
            ),
            (
                [0.0, 0.0, -1.0],
                [p(-h, -h, -h), p(-h, h, -h), p(h, h, -h), p(h, -h, -h)],
            ),
            (
                [0.0, 0.0, 1.0],
                [p(-h, -h, h), p(h, -h, h), p(h, h, h), p(-h, h, h)],
            ),
        ];
        for (normal, quad) in quads {
            let base = (positions.len() / 3) as u32;
            for q in quad {
                positions.extend_from_slice(&q);
                normals.extend_from_slice(&normal);
            }
            let start = indices.len() as u32;
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            faces.push(shape::FaceRange {
                element: ElementName::new(ElementKind::Face, faces.len() as u32 + 1),
                start,
                count: 6,
                made_by: None,
                opens: None,
                body: body.clone(),
                kind: Some(FaceKind::Flat),
            });
        }
        let corners = [
            p(-h, -h, -h),
            p(h, -h, -h),
            p(h, h, -h),
            p(-h, h, -h),
            p(-h, -h, h),
            p(h, -h, h),
            p(h, h, h),
            p(-h, h, h),
        ];
        for (a, b) in [
            (0, 1),
            (1, 2),
            (2, 3),
            (3, 0),
            (4, 5),
            (5, 6),
            (6, 7),
            (7, 4),
            (0, 4),
            (1, 5),
            (2, 6),
            (3, 7),
        ] {
            let start = (edge_positions.len() / 3) as u32;
            edge_positions.extend_from_slice(&corners[a]);
            edge_positions.extend_from_slice(&corners[b]);
            edges.push(shape::EdgeRange {
                element: ElementName::new(ElementKind::Edge, edges.len() as u32 + 1),
                start,
                count: 2,
                made_by: None,
                kind: Some(EdgeKind::Straight),
            });
        }
        for k in corners {
            vertex_positions.extend_from_slice(&k);
            for i in 0..3 {
                lo[i] = lo[i].min(k[i]);
                hi[i] = hi[i].max(k[i]);
            }
        }
        bodies.push(shape::BodyElements {
            body: body.clone(),
            faces: 6,
            edges: 12,
            vertices: 8,
        });
    }
    if list.is_empty() {
        lo = [0.0; 3];
        hi = [0.0; 3];
    }
    let n = (positions.len() / 3) as u64;
    let k = (edge_positions.len() / 3) as u64;
    let v = (vertex_positions.len() / 3) as u64;
    let m = indices.len() as u64;
    let pb = bytemuck::cast_slice::<f32, u8>(&positions).to_vec();
    let nb = bytemuck::cast_slice::<f32, u8>(&normals).to_vec();
    let ib = bytemuck::cast_slice::<u32, u8>(&indices).to_vec();
    let eb = bytemuck::cast_slice::<f32, u8>(&edge_positions).to_vec();
    let vb = bytemuck::cast_slice::<f32, u8>(&vertex_positions).to_vec();
    let attachments = vec![
        (meta("positions", DType::F32, vec![n, 3], &pb), pb.clone()),
        (meta("normals", DType::F32, vec![n, 3], &nb), nb.clone()),
        (meta("indices", DType::U32, vec![m], &ib), ib.clone()),
        (
            meta("edge_positions", DType::F32, vec![k, 3], &eb),
            eb.clone(),
        ),
        (
            meta("vertex_positions", DType::F32, vec![v, 3], &vb),
            vb.clone(),
        ),
    ];
    let result = shape::TessellateResult {
        faces,
        edges,
        vertex_count: v as u32,
        bbox: [lo.map(f64::from), hi.map(f64::from)],
        shape_hash: Some(format!("mock-boxes-{}", list.len())),
        bodies,
        attachments: vec![],
        pieces: vec![],
    };
    (json!(result), attachments)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GLIDER: &str = "ISO-10303-21;\nDATA;\n\
        #1 = PRODUCT('Glider','Glider','',(#9));\n\
        #2 = PRODUCT_DEFINITION_FORMATION('','',#1);\n\
        #3 = PRODUCT_DEFINITION('design','',#2,#8);\n\
        #4 = PRODUCT('Wing Panel','Wing Panel','',(#9));\n\
        #5 = PRODUCT_DEFINITION_FORMATION('','',#4);\n\
        #6 = PRODUCT_DEFINITION('design','',#5,#8);\n\
        #10 = PRODUCT('0','0','',(#9));\n\
        #11 = PRODUCT_DEFINITION_FORMATION('','',#10);\n\
        #12 = PRODUCT_DEFINITION('design','',#11,#8);\n\
        #20 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','Right Wing','',#3,#6,$);\n\
        #21 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('2','Left Wing','',#3,#6,$);\n\
        #22 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('3','Fin','',#3,#12,$);\nENDSEC;\n";

    /// The parts of a file as FreeCAD's adapter names their bodies: a
    /// product placed twice by its instances, one named "0" by its own.
    #[test]
    fn a_files_parts_by_their_names() {
        assert_eq!(part_names(GLIDER), ["Right Wing", "Left Wing", "Fin"]);
        let one = "ISO-10303-21;\nDATA;\n#1 = PRODUCT('Bracket','Bracket','',(#2));\nENDSEC;";
        assert_eq!(part_names(one), ["Bracket"]);
    }

    #[test]
    fn boxes_name_their_bodies_and_number_on() {
        let (v, att) = boxes(&[
            ([0.0; 3], Some("A".into())),
            ([30.0, 0.0, 0.0], Some("B".into())),
        ]);
        let r: shape::TessellateResult = serde_json::from_value(v).unwrap();
        assert_eq!(r.faces.len(), 12);
        assert_eq!(r.faces[6].element.to_string(), "Face7");
        assert_eq!(r.faces[6].body, Some("B".into()));
        assert_eq!(r.bodies.len(), 2);
        assert_eq!(r.bbox, [[-10.0, -10.0, -10.0], [40.0, 10.0, 10.0]]);
        assert_eq!(att.len(), 5);
    }
}
