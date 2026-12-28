//! An algorithmic part's document: a part whose
//! features its script makes (`script`), every one through a tool's call.
//!
//! - **What it holds** is the model's, as document attributes, so a change
//!   is a step of its Undo and the journal writes it: the script
//!   ([`SCRIPT`]), the arguments showing ([`ARGUMENTS`]), what the last run
//!   declared ([`DECLARED`]) and how it went ([`RUN`]), and what the part's
//!   features were made from ([`STAMP`]). The file keeps the script as
//!   `script.rb`, plain text, and the rest in its document.
//! - **A run that fails** keeps the script and the bodies of the last run
//!   that built, and says where and why ([`RUN`]).
//! - **Kept results are made again when their stamp is behind**: a part
//!   whose features were made by older functions (`cad_algo::API`) runs
//!   its script again as it opens, outside the undo history ([`settle`]); the
//!   geometry engine's rules are the part's own (`cad_features`).
//! - **What a part takes and this one refuses**, by name ([`refused`]): its
//!   features, sketches, variables and configurations are the script's.

use crate::doc::{Doc, FINISH_FIRST};
use crate::script::{self, Report};
use crate::{Answer, Engine, plain, refuse};
use cad_core::algo::{AlgoState, Declaration, Run, SetBuilt};
use cad_core::ids::DocId;
use cad_features::Feature;
use cad_model::Document;
use cad_occt::Cancel;
use cad_protocol::RpcError;
use cad_protocol::methods::{
    algo as pa, configuration as pc, feature as pf, object, part as pp, sketch as ps,
};
use cad_words::engine::algo as words;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The script's text.
pub const SCRIPT: &str = "algo.script";
/// The arguments showing, by name.
pub const ARGUMENTS: &str = "algo.arguments";
/// What the last run's head declared ([`Declaration`]).
pub const DECLARED: &str = "algo.declared";
/// How the last run failed; none: it built.
pub const RUN: &str = "algo.run";
/// What the part's features were made from: the functions' version, the
/// script's and the arguments' hashes.
pub const STAMP: &str = "algo.stamp";
/// The script's line that made each object, by its name (`AlgoState::lines`).
pub const LINES: &str = "algo.lines";

/// The step `algo.set_script` makes.
pub const EDIT_SCRIPT: &str = "Edit Script";

/// The script `doc` holds.
pub fn script_in(doc: &Document<Feature>) -> String {
    doc.attr(SCRIPT)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// The arguments showing.
pub fn values_of(d: &Doc) -> BTreeMap<String, Value> {
    d.model
        .doc
        .attr(ARGUMENTS)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}

/// What the part's features are made from when `script` runs with the set
/// keyed `key` (`cad_core::algo::key`: 20 and 20.0 alike).
fn stamp_of(script: &str, key: &str) -> Value {
    let hash = |b: &[u8]| format!("{:016x}", xxhash_rust::xxh3::xxh3_64(b));
    json!({
        "api": cad_algo::API,
        "script": hash(script.as_bytes()),
        "arguments": key,
    })
}

/// What the last run's head declared.
pub fn declaration_of(d: &Doc) -> Declaration {
    d.model
        .doc
        .attr(DECLARED)
        .and_then(|v| serde_json::from_value::<Declaration>(v.clone()).ok())
        .unwrap_or_default()
}

/// The state the app reads (`DocumentState.algo`).
pub fn state(d: &Doc) -> AlgoState {
    let doc = &d.model.doc;
    let declaration = declaration_of(d);
    let keyed = declaration.refused.is_none() && !declaration.key.is_empty();
    let run = doc
        .attr(RUN)
        .and_then(|v| serde_json::from_value::<Run>(v.clone()).ok())
        .unwrap_or_default();
    // built to a line: the bar short of the last object the script made,
    // where the run built (a run that failed keeps its bar where it failed)
    let made = made_in_order(d);
    let here = match (&run, made.last()) {
        (Run::Built, Some(&(last, _))) if doc.tip() != Some(last) => Some(
            made.iter()
                .find(|(id, _)| Some(*id) == doc.tip())
                .map_or(0, |(_, line)| *line),
        ),
        _ => None,
    };
    AlgoState {
        script: script_in(doc),
        declared: declaration.declared,
        values: values_of(d),
        run,
        base_number: declaration.base_number,
        base_description: declaration.base_description,
        part_number: declaration.part_number,
        description: declaration.description,
        key: keyed.then_some(declaration.key),
        lines: lines_of(d),
        here,
    }
}

/// The line that made each object, by its name.
pub(crate) fn lines_of(d: &Doc) -> BTreeMap<cad_core::ids::ObjectName, u32> {
    d.model
        .doc
        .attr(LINES)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}

/// The objects the script made, in the order they build, each with its line.
fn made_in_order(d: &Doc) -> Vec<(cad_model::ObjectId, u32)> {
    let lines = lines_of(d);
    d.model
        .doc
        .order()
        .iter()
        .filter_map(|&id| lines.get(&d.name_of(id)).map(|l| (id, *l)))
        .collect()
}

/// `algo.build_to`: Build to Here, the part as the script made it up to a
/// line, or whole again. One step the app counts as what shows.
pub fn build_to(e: &mut Engine, p: pa::BuildToParams) -> Answer {
    let cancel = e.cancel.clone();
    let d = algo_doc(e, p.doc)?;
    let run = d
        .model
        .doc
        .attr(RUN)
        .and_then(|v| serde_json::from_value::<Run>(v.clone()).ok())
        .unwrap_or_default();
    if run != Run::Built {
        return Err(refuse(words::THE_SCRIPT_DOES_NOT_BUILD_RUN));
    }
    let made = made_in_order(d);
    let Some(&(last, _)) = made.last() else {
        return Err(refuse(words::THE_SCRIPT_MAKES_NOTHING_YET));
    };
    let tip = match p.line {
        None => Some(last),
        // in the order they were made: in a loop, a line's object up to the
        // first that a later line made
        Some(line) => match made.iter().take_while(|(_, l)| *l <= line).last() {
            Some(&(id, _)) => Some(id),
            None => {
                let order = d.model.doc.order();
                let first = order.iter().position(|&id| id == made[0].0).unwrap_or(0);
                first.checked_sub(1).map(|i| order[i])
            }
        },
    };
    if d.model.doc.tip() != tip {
        d.step(pa::BUILD_TO_STEP, |m| {
            m.set_tip(tip);
            Ok(())
        })?;
        d.rebuild(&cancel);
    }
    // what shows, not a change
    d.modified = unsaved(d);
    plain(crate::tree::tree(d))
}

/// The variable the script holds `maker`'s feature in: the name its line
/// gives it (`knob = extrude ...`), where that line made it alone, so not
/// in a loop.
fn variable_of(d: &Doc, maker: &str) -> Option<String> {
    let lines = lines_of(d);
    let line = *lines.get(&cad_core::ids::ObjectName::from(maker))?;
    if lines.values().filter(|l| **l == line).count() != 1 {
        return None;
    }
    let script = script_in(&d.model.doc);
    let text = script.lines().nth(line.checked_sub(1)? as usize)?;
    let (name, rest) = text.trim_start().split_once('=')?;
    let name = name.trim();
    let starts = name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c == '_');
    let word = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    let assigned = !rest.starts_with(['=', '~']);
    (starts && word && assigned).then(|| name.to_owned())
}

/// `algo.query_of`: the query a script writes for the elements clicked,
/// the fewest words that find them alone, on the variable of the feature
/// that made them where the script holds one.
pub fn query_of(e: &mut Engine, p: pa::QueryOfParams) -> Answer {
    use cad_script::elements::Kind;
    use cad_script::query::{self, Names};
    let d = algo_doc(e, p.doc)?;
    let d: &Doc = d;
    let targets: std::collections::BTreeSet<String> =
        p.elements.iter().map(|e| e.0.clone()).collect();
    let kind = p
        .elements
        .first()
        .and_then(|e| Kind::of(e.as_str()))
        .ok_or_else(|| refuse(words::CLICK_A_FACE_AN_EDGE_OR))?;
    if p.elements
        .iter()
        .any(|e| Kind::of(e.as_str()) != Some(kind))
    {
        return Err(refuse(words::A_QUERY_FINDS_ONE_KIND_CLICK));
    }
    let (all, _) = script::measured(d, None, &|c| c.kind == kind);
    if all
        .iter()
        .filter(|f| targets.contains(f.candidate.element.as_str()))
        .count()
        != targets.len()
    {
        return Err(refuse(words::THAT_IS_NOT_ON_THE_PART));
    }
    // the length arguments, by name: a size equal to one is written as it
    let declared = declaration_of(d).declared;
    let values = values_of(d);
    let lengths: Vec<(String, f64)> = declared
        .iter()
        .filter(|a| a.kind == cad_core::algo::ArgKind::Length)
        .filter_map(|a| {
            let v = values.get(&a.name).unwrap_or(&a.default).as_f64()?;
            Some((a.name.clone(), v))
        })
        .collect();
    // all in one query where one fits, else each in its own
    if let Some(q) = written_for(d, &all, kind, &targets, &lengths) {
        return plain(pa::QueryOfResult { query: q });
    }
    let names = Names {
        maker: None,
        lengths: lengths.clone(),
    };
    // each by where it is
    // in the order clicked
    let mut clicked: Vec<&String> = vec![];
    for e in &p.elements {
        if !clicked.contains(&&e.0) {
            clicked.push(&e.0);
        }
    }
    let each: Option<Vec<String>> = clicked
        .into_iter()
        .map(|t| {
            let one = std::collections::BTreeSet::from([t.clone()]);
            written_for(d, &all, kind, &one, &lengths).or_else(|| {
                query::near_words(&all, t).map(|w| query::write(kind, None, &w, &names))
            })
        })
        .collect();
    let each = each.ok_or_else(|| refuse(words::NO_QUERY_FINDS_THOSE_ALONE))?;
    plain(pa::QueryOfResult {
        query: each.join(" + "),
    })
}

/// The one query that finds `targets` alone, in the fewest words: on the
/// variable of the feature that made them all where the script holds one,
/// looking in its bodies alone as `plate.edges` does, else on the whole
/// part.
fn written_for(
    d: &Doc,
    all: &[cad_script::elements::Found],
    kind: cad_script::elements::Kind,
    targets: &std::collections::BTreeSet<String>,
    lengths: &[(String, f64)],
) -> Option<String> {
    use cad_script::query::{self, Names};
    let makers: std::collections::BTreeSet<String> = all
        .iter()
        .filter(|f| targets.contains(f.candidate.element.as_str()))
        .filter_map(|f| f.info.made_by.as_ref().map(|m| m.0.clone()))
        .collect();
    let maker = (makers.len() == 1)
        .then(|| makers.into_iter().next())
        .flatten()
        .and_then(|m| variable_of(d, &m).map(|v| (m, v)));
    let names = Names {
        maker: maker.clone(),
        lengths: lengths.to_vec(),
    };
    if let Some((m, var)) = &maker
        && let Ok(id) = d.object_id(&cad_core::ids::ObjectName::from(m.as_str()))
    {
        let doc = &d.model.doc;
        let bodies: Vec<String> = d
            .bodies(crate::part::Upto::Bar)
            .iter()
            .filter(|b| b.changed_by == id || cad_features::maker_of(b.id) == id)
            .map(|b| crate::part::body_id_name(doc, b.id).0)
            .collect();
        let (mine, _) = script::measured(d, Some(&bodies), &|c| c.kind == kind);
        let found = mine
            .iter()
            .filter(|f| targets.contains(f.candidate.element.as_str()))
            .count();
        if found == targets.len()
            && let Some(words) = query::words_for(&mine, targets, &names)
        {
            return Some(query::write(kind, Some(var), &words, &names));
        }
    }
    query::words_for(all, targets, &names).map(|words| query::write(kind, None, &words, &names))
}

/// Writes what a run said into the document, in the step it ran in: what
/// its head declared, kept from the last run where this one's head declared
/// nothing because it failed.
fn note(d: &mut Doc, script: &str, report: &Report) {
    let nothing = report.declaration.declared.is_empty() && report.declaration.key.is_empty();
    if !(nothing && report.outcome.is_err()) {
        d.model.set_attr(
            DECLARED,
            Some(serde_json::to_value(&report.declaration).unwrap_or_default()),
        );
    }
    match &report.outcome {
        Ok(()) => {
            d.model.set_attr(RUN, None);
            d.model
                .set_attr(STAMP, Some(stamp_of(script, &report.declaration.key)));
        }
        Err(err) => {
            let failed = match err {
                cad_algo::ScriptError::Stopped { line } => Run::Stopped {
                    line: *line,
                    built_to: report.built_to,
                },
                _ => Run::Failed {
                    line: err.line(),
                    message: err.said(),
                    built_to: report.built_to,
                },
            };
            d.model
                .set_attr(RUN, Some(serde_json::to_value(failed).unwrap_or_default()));
        }
    }
    // each object's line: a run that built made every object there is, one
    // that failed only those up to its failing call, the rest kept past the
    // bar with the lines they had
    let mut lines: serde_json::Map<String, Value> = match &report.outcome {
        Ok(()) => serde_json::Map::new(),
        Err(_) => d
            .model
            .doc
            .attr(LINES)
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default(),
    };
    for (key, line) in report.made.values() {
        lines.insert(key.clone(), json!(line));
    }
    let lines = (!lines.is_empty()).then_some(Value::Object(lines));
    if d.model.doc.attr(LINES) != lines.as_ref() {
        d.model.set_attr(LINES, lines);
    }
}

/// The algorithmic part `doc`, or why not.
fn algo_doc(e: &mut Engine, doc: DocId) -> Result<&mut Doc, RpcError> {
    let d = e.doc_mut(doc)?;
    if !d.algo {
        return Err(refuse(words::THIS_IS_NOT_AN_ALGORITHMIC_PART));
    }
    if d.app_open || d.model.is_open() {
        return Err(refuse(FINISH_FIRST));
    }
    Ok(d)
}

/// The part `d` made what `script` makes, in the step or outside the undo
/// history as its caller has it: with those of `values` the script takes, any
/// other its default (a merge's).
pub(crate) fn run_as(d: &mut Doc, cancel: &Cancel, script: &str, values: &BTreeMap<String, Value>) {
    let takes = script::declaration(script, &BTreeMap::new(), cancel).unwrap_or_default();
    let values: BTreeMap<String, Value> = (values.iter())
        .filter_map(|(k, v)| {
            let arg = takes.declared.iter().find(|a| a.name == *k)?;
            Some((k.clone(), arg.regular(v).ok()?))
        })
        .collect();
    d.model
        .set_attr(SCRIPT, (!script.is_empty()).then(|| json!(script)));
    if values != values_of(d) {
        let kept = (!values.is_empty()).then(|| json!(values));
        d.model.set_attr(ARGUMENTS, kept);
    }
    let report = script::run_in(d, cancel, script, &values, script::Partial::Keep);
    note(d, script, &report);
}

/// `step` with `set` done in it, the script run with what it leaves, the
/// run's outcome noted: one step, kept whether the run built or not.
fn run_step(
    e: &mut Engine,
    doc: DocId,
    step: &str,
    set: impl FnOnce(&mut Doc),
) -> Result<(), RpcError> {
    let cancel = e.cancel.clone();
    let d = algo_doc(e, doc)?;
    d.model.begin(step).map_err(|_| refuse(FINISH_FIRST))?;
    set(d);
    let script = script_in(&d.model.doc);
    let values = values_of(d);
    let report = script::run_in(d, &cancel, &script, &values, script::Partial::Keep);
    note(d, &script, &report);
    d.model.commit().map_err(|e| refuse(e.text()))?;
    // unsaved is the script unlike its file's: showing
    // other arguments is not a change
    d.modified = unsaved(d);
    Ok(())
}

/// `algo.set_script`: the script set and run, one step, a change.
pub fn set_script(e: &mut Engine, p: pa::SetScriptParams) -> Answer {
    if p.script.len() > cad_algo::SCRIPT_MAX {
        return Err(refuse(words::THE_SCRIPT_IS_LONGER_THAN_256));
    }
    let text = p.script;
    run_step(e, p.doc, EDIT_SCRIPT, |d| {
        d.model
            .set_attr(SCRIPT, (!text.is_empty()).then(|| json!(text)));
    })?;
    plain(crate::tree::tree(e.doc(p.doc)?))
}

/// `algo.set_arguments`: the part as the arguments make it, one step the
/// app counts as what shows. A value the part has no argument for, or one
/// its argument does not take, is refused before anything changes, saying
/// what it takes (the field keeps its last value).
pub fn set_arguments(e: &mut Engine, p: pa::SetArgumentsParams) -> Answer {
    // checked against the script as it is: its head run with the values,
    // so a value an edit of the script no longer takes can be changed
    let cancel = e.cancel.clone();
    let d = algo_doc(e, p.doc)?;
    let script = script_in(&d.model.doc);
    let declared = script::declaration(&script, &BTreeMap::new(), &cancel)
        .map(|h| h.declared)
        .unwrap_or_else(|_| declaration_of(d).declared);
    let mut values = BTreeMap::new();
    for (name, v) in p.values {
        let Some(arg) = declared.iter().find(|a| a.name == name) else {
            return Err(refuse(words::this_part_has_no_argument_name(&name)));
        };
        values.insert(name, arg.regular(&v).map_err(refuse)?);
    }
    let kept = values.clone();
    run_step(e, p.doc, pa::SHOW_ARGUMENTS, |d| {
        d.model.set_attr(
            ARGUMENTS,
            (!values.is_empty()).then(|| serde_json::to_value(&values).unwrap_or_default()),
        );
    })?;
    // the set showing is this computer's, by the file's place, never the
    // file's
    let cache = e.options.results_cache.clone();
    let d = e.doc(p.doc)?;
    if d.path.is_some() {
        remember(cache.as_deref(), &d.uid, &kept);
    }
    plain(crate::tree::tree(d))
}

/// `algo.declared`: what an algorithmic part's script declares, from an open
/// document or from a file (its script alone read), nothing built: its
/// arguments, and for the values given (the rest their defaults; none
/// given, the document's showing) the set, its key, its part number and
/// description, and why the script is refused for it before building.
/// `algo.functions`: every function a script has.
pub fn functions(_: &mut Engine) -> Answer {
    plain(pa::FunctionsResult {
        functions: script::function_list(),
    })
}

pub fn declared(e: &mut Engine, p: pa::DeclaredParams) -> Answer {
    let (script, showing) = match (p.doc, &p.path) {
        (Some(doc), None) => {
            let d = e.doc(doc)?;
            if !d.algo {
                return Err(refuse(words::THIS_IS_NOT_AN_ALGORITHMIC_PART));
            }
            (script_in(&d.model.doc), values_of(d))
        }
        (None, Some(path)) => (script_at(std::path::Path::new(path))?.text, BTreeMap::new()),
        _ => return Err(refuse(words::GIVE_THE_DOCUMENT_OR_THE_FILE)),
    };
    let values = p.values.unwrap_or(showing);
    let declaration = script::declaration(&script, &values, &e.cancel.clone())
        .map_err(|err| refuse(err.said()))?;
    plain(declaration)
}

/// Refused: a set of arguments the script fails for, with its line.
fn set_failed(line: Option<u32>, message: cad_words::Text) -> RpcError {
    let mut err = refuse(match line {
        Some(l) => words::line_l_message(l, message.clone()),
        None => message.clone(),
    });
    err.data = Some(json!({ "line": line, "message": message }));
    err
}

/// A copy of the part `d` to build a set in: its model and every result it
/// has, so what the set does not change is not built again. The part does
/// not change.
fn scratch_of(d: &Doc) -> Doc {
    let mut s = Doc::new(d.id, &d.label);
    s.model = cad_model::Model::of((*d.model.snapshot()).clone());
    s.results = d.results.clone();
    s.imports = d.imports.clone();
    s.algo = true;
    s.uid = d.uid.clone();
    s.path = d.path.clone();
    s.data = d.data.clone();
    s.pool = d.pool.clone();
    s
}

/// The part `script` makes with the set `declaration` says, for whatever uses
/// it: from this computer's cache where the same set of the
/// same script was built before, nothing built; else built in `scratch` (a
/// copy of the part, or its file's), outside any undo history, and kept. A
/// set that fails is refused with its line and sentence, nothing kept.
fn built_as(
    cache: Option<&std::path::Path>,
    budget: u64,
    script: &str,
    declaration: &Declaration,
    cancel: &Cancel,
    scratch: impl FnOnce() -> Result<Doc, RpcError>,
) -> Result<(crate::published::Published, SetBuilt), RpcError> {
    if let Some(r) = &declaration.refused {
        // in English by design (`Refused::message`)
        return Err(set_failed(
            r.line,
            cad_words::Text::verbatim(r.message.clone()),
        ));
    }
    let mut set = SetBuilt {
        key: declaration.key.clone(),
        base_number: declaration.base_number.clone(),
        part_number: declaration.part_number.clone(),
        description: declaration.description.clone(),
        values: declaration.values.clone(),
        cached: false,
        baked: false,
        built: 0,
        declared: declaration.declared.clone(),
    };
    let entry = cache.map(|dir| crate::results_cache::set_entry(dir, script, &declaration.key));
    if let Some(path) = entry.as_ref().filter(|p| p.is_file()) {
        match crate::published::of_file(path, None) {
            Ok(published) => {
                crate::results_cache::touch(path);
                set.cached = true;
                return Ok((published, set));
            }
            Err(_) => {
                let _ = std::fs::remove_file(path);
            }
        }
    }
    let mut d = scratch()?;
    let mark = d.model.begin_outside();
    let report = script::run_in(
        &mut d,
        cancel,
        script,
        &declaration.values,
        script::Partial::RollBack,
    );
    d.model.end_outside(mark);
    if let Err(err) = &report.outcome {
        return Err(set_failed(err.line(), err.said()));
    }
    set.built = report.built.len();
    let published = crate::published::of_doc(&d);
    if let (Some(dir), Some(path)) = (cache, &entry) {
        crate::results_cache::keep_set(dir, budget, &d, &declaration.key, path);
    }
    Ok((published, set))
}

/// What a set of arguments is built with for whatever uses the part: the engine's results cache, and its Stop, which
/// reaches a script run for an assembly as it does the tab's own.
#[derive(Clone, Default)]
pub struct Reads {
    pub cache: Option<std::path::PathBuf>,
    pub budget: u64,
    pub cancel: Cancel,
    /// Where documents whose files moved are now, by uid
    /// (`assembly.found_parts`).
    pub found: std::sync::Arc<BTreeMap<String, std::path::PathBuf>>,
}

impl Reads {
    pub fn of(e: &Engine) -> Reads {
        Reads {
            cache: e.options.results_cache.clone(),
            budget: e.options.results_cache_budget,
            cancel: e.cancel.clone(),
            found: e.found.clone(),
        }
    }
}

/// The open algorithmic part `doc` as the set `values` makes it (any other
/// argument its default), for whatever uses it: the tab's
/// own result where that is the set it shows and built; else from the cache,
/// or built apart in a copy. The tab does not change.
pub fn published_as(
    e: &mut Engine,
    doc: DocId,
    values: &BTreeMap<String, Value>,
) -> Result<(crate::published::Published, SetBuilt), RpcError> {
    let reads = Reads::of(e);
    published_of(e.doc(doc)?, values, &reads)
}

/// [`published_as`] of the open part `d`, its result saying the set it is
/// (`Published::algo`).
pub(crate) fn published_of(
    d: &Doc,
    values: &BTreeMap<String, Value>,
    reads: &Reads,
) -> Result<(crate::published::Published, SetBuilt), RpcError> {
    let script = script_in(&d.model.doc);
    let stamp = text_stamp(&script);
    let declaration = script::declaration(&script, values, &reads.cancel)
        .map_err(|err| set_failed(err.line(), err.said()))?;
    let showing = declaration_of(d);
    let built = d.model.doc.attr(RUN).is_none();
    // built to its end: Build to Here's part is not the set's
    let whole = made_in_order(d)
        .last()
        .is_none_or(|&(last, _)| d.model.doc.tip() == Some(last));
    if built && whole && declaration.refused.is_none() && showing.key == declaration.key {
        let set = SetBuilt {
            key: declaration.key,
            base_number: declaration.base_number,
            part_number: declaration.part_number,
            description: declaration.description,
            values: declaration.values,
            cached: false,
            baked: false,
            built: 0,
            declared: declaration.declared,
        };
        let published = crate::published::of_doc(d)
            .with_set(crate::published::PublishedSet::of_built(stamp, &set));
        return Ok((published, set));
    }
    // baked beside its file by a release, where the tab's script is the
    // very script baked
    let baked = d
        .path
        .as_deref()
        .and_then(|path| baked_set(path, &stamp, &declaration));
    let (mut published, set) = match baked {
        Some(baked) => baked,
        None => built_as(
            reads.cache.as_deref(),
            reads.budget,
            &script,
            &declaration,
            &reads.cancel,
            || Ok(scratch_of(d)),
        )?,
    };
    published.label = crate::published::part_label(d);
    published.path = d.path.clone();
    published.uid = Some(d.uid.clone());
    published.stamp = None;
    let published = published.with_set(crate::published::PublishedSet::of_built(stamp, &set));
    Ok((published, set))
}

/// What a use of the script `script` with `values` says where its set
/// failed with `err`: the arguments as far as the script
/// declares them, so they can be changed back, and its line and sentence.
pub(crate) fn failed_use(
    script: &str,
    values: &BTreeMap<String, Value>,
    reads: &Reads,
    err: &RpcError,
) -> cad_core::algo::SetUse {
    let data = err.data.as_ref();
    let failed = cad_core::algo::Refused {
        line: data
            .and_then(|d| d.get("line"))
            .and_then(Value::as_u64)
            .map(|l| l as u32),
        message: data
            .and_then(|d| d.get("message"))
            .and_then(Value::as_str)
            .map_or_else(|| err.message.clone(), str::to_owned),
    };
    let declaration = script::declaration(script, values, &reads.cancel).ok();
    cad_core::algo::SetUse {
        declared: declaration
            .as_ref()
            .map(|d| d.declared.clone())
            .unwrap_or_default(),
        values: declaration
            .as_ref()
            .map(|d| d.values.clone())
            .unwrap_or_default(),
        base_number: declaration.as_ref().and_then(|d| d.base_number.clone()),
        part_number: declaration.as_ref().and_then(|d| d.part_number.clone()),
        description: declaration.and_then(|d| d.description),
        failed: Some(failed),
    }
}

/// `algo.result`: an algorithmic part's file as a set of arguments makes it,
/// with no tab open: its script read, its set's result from
/// the cache, else the file read and the script run in it.
pub fn file_result(e: &mut Engine, p: pa::ResultParams) -> Answer {
    let reads = Reads::of(e);
    let file = script_at(&p.path)?;
    let (published, set) = published_of_file(&p.path, &file, &p.arguments, &reads)?;
    crate::published::answer(&published, &p.have, None, Some(set))
}

/// [`file_result`]'s result of the algorithmic part's file at `path`, whose
/// script `file` is, as the set `values` makes it, saying the set it is.
pub(crate) fn published_of_file(
    path: &std::path::Path,
    file: &ScriptFile,
    values: &BTreeMap<String, Value>,
    reads: &Reads,
) -> Result<(crate::published::Published, SetBuilt), RpcError> {
    let script = file.text.clone();
    let declaration = script::declaration(&script, values, &reads.cancel)
        .map_err(|err| set_failed(err.line(), err.said()))?;
    let path = path.to_owned();
    // baked beside it by a release: read whole, the
    // script not run
    let (mut published, set) = match baked_set(&path, &file.stamp, &declaration) {
        Some(baked) => baked,
        None => built_as(
            reads.cache.as_deref(),
            reads.budget,
            &script,
            &declaration,
            &reads.cancel,
            || scratch_of_file(&path, &script),
        )?,
    };
    published.label = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    published.path = Some(path.clone());
    published.uid = Some(file.uid.clone());
    published.stamp = Some(file.stamp.clone());
    let published = published.with_set(crate::published::PublishedSet::of_built(
        file.stamp.clone(),
        &set,
    ));
    Ok((published, set))
}

/// The part a set of the algorithmic part's file at `path`, whose script is
/// `script`, is built in: a script file, a part of no features with its
/// script set; an older package, its document.
fn scratch_of_file(path: &std::path::Path, script: &str) -> Result<Doc, RpcError> {
    if cad_files::script_text(path)
        .map_err(|err| refuse(err.text()))?
        .is_some()
    {
        return Ok(script_doc(Some(path), script));
    }
    let file = cad_files::read(path).map_err(|err| refuse(err.text()))?;
    crate::files::from_file(DocId(0), file, path).map_err(refuse)
}

/// What a release baked of the set keyed `key` beside the algorithmic part's
/// file at `path`, where it is of this very script
/// (`stamp`); none where there is no such file, or it is of another.
fn baked_beside(
    path: &std::path::Path,
    stamp: &str,
    key: &str,
) -> Option<crate::published::Published> {
    let beside = path.with_file_name(cad_files::baked_set_name(key));
    if !beside.is_file() {
        return None;
    }
    let published = crate::published::of_file(&beside, None).ok()?;
    (published.stamp.as_deref() == Some(stamp)).then_some(published)
}

/// The set `declaration` says of the script stamped `stamp`, as a release
/// baked it beside the algorithmic part's file at `path`:
/// read whole, the script not run. None where it is not baked, or refused.
fn baked_set(
    path: &std::path::Path,
    stamp: &str,
    declaration: &Declaration,
) -> Option<(crate::published::Published, SetBuilt)> {
    if declaration.refused.is_some() {
        return None;
    }
    let published = baked_beside(path, stamp, &declaration.key)?;
    // the engine's log is its stderr (`cad_kernel::launcher`)
    eprintln!(
        "kernel INFO the set {} of {} read from what a release baked, its script not run",
        declaration.key,
        path.display()
    );
    let set = SetBuilt {
        key: declaration.key.clone(),
        base_number: declaration.base_number.clone(),
        part_number: declaration.part_number.clone(),
        description: declaration.description.clone(),
        values: declaration.values.clone(),
        cached: false,
        baked: true,
        built: 0,
        declared: declaration.declared.clone(),
    };
    Some((published, set))
}

/// `text` with its first letter small, to follow a colon.
fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The refusal a set's build answered, as a line and a sentence.
fn refused_of(err: &RpcError) -> cad_core::algo::Refused {
    let data = err.data.as_ref();
    cad_core::algo::Refused {
        line: data
            .and_then(|d| d.get("line"))
            .and_then(Value::as_u64)
            .map(|l| l as u32),
        message: data
            .and_then(|d| d.get("message"))
            .and_then(Value::as_str)
            .map_or_else(|| err.message.clone(), str::to_owned),
    }
}

/// `algo.bake`: one set of the algorithmic part's file
/// built, never from the cache, and its bodies written whole to a part file
/// of the script's stamp, for whatever uses that set to read beside the
/// script (`baked_beside`). A set that fails is not written: the answer says
/// its line and why.
pub fn bake(e: &mut Engine, p: pa::BakeParams) -> Answer {
    let cancel = e.cancel.clone();
    let file = script_at(&p.path)?;
    let failed = |key: String, r: cad_core::algo::Refused| {
        plain(pa::BakeResult {
            key,
            bodies: 0,
            failed: Some(r),
        })
    };
    let declaration = match script::declaration(&file.text, &p.arguments, &cancel) {
        Ok(d) => d,
        Err(err) => {
            return failed(
                String::new(),
                cad_core::algo::Refused {
                    line: err.line(),
                    message: err.said().english(),
                },
            );
        }
    };
    if let Some(r) = &declaration.refused {
        return failed(declaration.key.clone(), r.clone());
    }
    let mut d = scratch_of_file(&p.path, &file.text)?;
    let mark = d.model.begin_outside();
    let report = script::run_in(
        &mut d,
        &cancel,
        &file.text,
        &declaration.values,
        script::Partial::RollBack,
    );
    d.model.end_outside(mark);
    if cancel.is_cancelled() {
        return Err(crate::fail(
            cad_protocol::envelope::ErrorCode::Stopped,
            cad_words::engine::lib::STOPPED,
        ));
    }
    if let Err(err) = &report.outcome {
        return failed(
            declaration.key.clone(),
            cad_core::algo::Refused {
                line: err.line(),
                message: err.said().english(),
            },
        );
    }
    let mut snapshot = crate::files::Snapshot::of(&d, file.stamp.clone(), false);
    snapshot.kind = "part";
    let bodies = d.bodies(crate::part::Upto::Bar).len() as u32;
    crate::files::to_file(&snapshot)
        .and_then(|f| cad_files::write(&p.out, &f).map_err(|e| e.text()))
        .map_err(|why| RpcError {
            data: Some(json!({ "raw": why.english() })),
            ..RpcError::new(
                cad_protocol::envelope::ErrorCode::KernelError,
                words::THE_SET_COULD_NOT_BE_WRITTEN,
            )
        })?;
    plain(pa::BakeResult {
        key: declaration.key,
        bodies,
        failed: None,
    })
}

/// `algo.check`: whether the open algorithmic part may be
/// released: its defaults built as whatever uses it builds a set, and its
/// part number checked against every argument. The tab does not change.
pub fn check(e: &mut Engine, p: cad_protocol::methods::doc::DocParams) -> Answer {
    let cancel = e.cancel.clone();
    let script = {
        let d = e.doc(p.doc)?;
        if !d.algo {
            return Err(refuse(words::THIS_IS_NOT_AN_ALGORITHMIC_PART));
        }
        script_in(&d.model.doc)
    };
    let mut out = pa::CheckResult {
        script: text_stamp(&script),
        api: cad_algo::API,
        declared: vec![],
        refused: None,
    };
    // refused before building (no part number, or one that leaves out an
    // argument), as the engine says it; else built with its defaults
    let declaration = script::declaration(&script, &BTreeMap::new(), &cancel).ok();
    if let Some(r) = declaration.as_ref().and_then(|d| d.refused.clone()) {
        out.declared = declaration.map(|d| d.declared).unwrap_or_default();
        out.refused = Some(r);
        return plain(out);
    }
    match published_as(e, p.doc, &BTreeMap::new()) {
        Ok((_, set)) => out.declared = set.declared,
        Err(err) => {
            if cancel.is_cancelled() {
                return Err(err);
            }
            let r = refused_of(&err);
            out.refused = Some(cad_core::algo::Refused {
                line: r.line,
                // in English: Imbrex keeps it
                message: words::with_its_defaults_it_fails_trim(lower_first(
                    r.message.trim_end_matches('.'),
                ))
                .english(),
            });
            out.declared = declaration.map(|d| d.declared).unwrap_or_default();
        }
    }
    plain(out)
}

/// A part of no features that runs `script`: what a script file is opened
/// as, to build a set in.
pub(crate) fn script_doc(path: Option<&std::path::Path>, script: &str) -> Doc {
    let mut d = Doc::new(DocId(0), "Part");
    d.algo = true;
    d.path = path.map(std::path::Path::to_owned);
    d.model
        .outside(|m| m.set_attr(SCRIPT, Some(json!(script.to_owned()))));
    d
}

/// An Import's read of an algorithmic part: the
/// bodies the set `values` of `script` makes, from this computer's cache or
/// built apart, each named as the part names it and with its elements as the
/// script's part named them, so that what a later feature names on them holds
/// by id from one set to the next. A set that fails says its line.
pub(crate) fn script_found(
    script: &str,
    values: &BTreeMap<String, Value>,
    reads: &Reads,
) -> Result<cad_features::step::Found, cad_features::step::ReadError> {
    use cad_features::step::{Found, FoundShape, ReadError};
    let said = |line: Option<u32>, message: &str| match line {
        Some(l) => words::its_script_fails_at_line_l(l, message.trim_end_matches('.')),
        None => words::its_script_fails_trim_end_matches(message.trim_end_matches('.')),
    };
    let declaration = script::declaration(script, values, &reads.cancel)
        .map_err(|err| ReadError::Empty(said(err.line(), &err.said().english())))?;
    let built = built_as(
        reads.cache.as_deref(),
        reads.budget,
        script,
        &declaration,
        &reads.cancel,
        || Ok(script_doc(None, script)),
    );
    if reads.cancel.is_cancelled() {
        return Err(ReadError::Stopped);
    }
    let (published, _) = built.map_err(|err| {
        let data = err.data.as_ref();
        let line = data
            .and_then(|d| d.get("line"))
            .and_then(Value::as_u64)
            .map(|l| l as u32);
        let message = data
            .and_then(|d| d.get("message"))
            .and_then(Value::as_str)
            .map_or_else(|| err.message.clone(), str::to_owned);
        ReadError::Empty(said(line, &message))
    })?;
    let mut taken = std::collections::HashSet::new();
    let mut bodies = vec![];
    for b in &published.bodies {
        let base = if b.label.trim().is_empty() {
            b.name.0.clone()
        } else {
            b.label.clone()
        };
        let mut name = base.clone();
        let mut n = 2;
        while !taken.insert(name.clone()) {
            name = format!("{base} {n}");
            n += 1;
        }
        bodies.push(FoundShape {
            name,
            kind: if b.kind == "surface" {
                cad_core::document::BodyKind::Surface
            } else {
                cad_core::document::BodyKind::Solid
            },
            shape: b.shape.shape.clone(),
            named: Some(b.shape.clone()),
            material: None,
            finish: None,
            source: None,
        });
    }
    if bodies.is_empty() {
        return Err(ReadError::Empty(
            words::ITS_SCRIPT_MAKES_NO_BODIES_THERE.into(),
        ));
    }
    Ok(Found {
        bodies,
        skipped: vec![],
    })
}

/// What an Import's set of the script `script` is and comes to, for its
/// panel: its arguments as the script declares them, their
/// values, its part number and description, or why it fails.
pub(crate) fn import_set(
    script: &str,
    values: &BTreeMap<String, Value>,
    cancel: &Cancel,
) -> cad_core::algo::SetUse {
    match script::declaration(script, values, cancel) {
        Ok(d) => cad_core::algo::SetUse {
            declared: d.declared,
            values: d.values,
            base_number: d.base_number,
            part_number: d.part_number,
            description: d.description,
            failed: d.refused,
        },
        Err(err) => cad_core::algo::SetUse {
            failed: Some(cad_core::algo::Refused {
                line: err.line(),
                message: err.said().english(),
            }),
            ..Default::default()
        },
    }
}

/// An algorithmic part opened whose features older functions made: its
/// script run again outside the undo history, so opening changes nothing
/// the user did. Where it fails, the part is as its file kept it and says
/// why.
pub fn settle(d: &mut Doc, cancel: &Cancel) {
    let behind = d
        .model
        .doc
        .attr(STAMP)
        .and_then(|s| s["api"].as_u64())
        .is_some_and(|api| api < u64::from(cad_algo::API));
    if !behind {
        return;
    }
    let mark = d.model.begin_outside();
    let script = script_in(&d.model.doc);
    let values = values_of(d);
    let report = script::run_in(d, cancel, &script, &values, script::Partial::Keep);
    note(d, &script, &report);
    d.model.end_outside(mark);
}

/// Why an algorithmic part refuses `method`, before it is answered: each by
/// name, nothing changed. None where the document is not one, or the
/// request is one it takes.
pub(crate) fn refused(e: &Engine, method: &str, p: &Value) -> Option<RpcError> {
    let doc: DocId = serde_json::from_value(p.get("doc")?.clone()).ok()?;
    let d = e.docs.get(&doc)?;
    if !d.algo {
        return None;
    }
    let why = match method {
        pf::CREATE | pf::UPDATE | pf::SET_TIP | pf::MOVE | pf::SUPPRESS => {
            words::ITS_SCRIPT_MAKES_THIS_PARTS_FEATURES
        }
        object::DELETE | pp::DELETE_FEATURES => words::ITS_SCRIPT_MAKES_THIS_PARTS_FEATURES_2,
        ps::CREATE | ps::SET_SUPPORT | ps::APPLY | ps::MOVE_POINT | ps::SOLVE => {
            words::ITS_SCRIPT_DRAWS_THIS_PARTS_SKETCHES
        }
        cad_protocol::methods::variable::SET
        | cad_protocol::methods::variable::RENAME
        | cad_protocol::methods::variable::DELETE => words::AN_ALGORITHMIC_PART_HAS_ARGUMENTS_NOT,
        pc::ADD
        | pc::RENAME
        | pc::DELETE
        | pc::SET_DEFAULT
        | pc::MOVE
        | pc::SHOW
        | pc::VARY
        | pc::SET_VALUE
        | pc::LEAVE_OUT
        | pc::VARY_MATERIAL
        | pc::SET_MATERIAL
        | pc::SET_USE
        | pc::SET_PROPERTY
        | pc::SET_BODY => words::AN_ALGORITHMIC_PART_HAS_ARGUMENTS_NOT_2,
        cad_protocol::methods::property::SET
            if matches!(
                p.get("key").and_then(Value::as_str).map(str::trim),
                Some("part_number" | "description")
            ) =>
        {
            words::ITS_SCRIPT_GIVES_THIS_PARTS_PART
        }
        // nothing of them has anywhere to be saved: the file is the script
        pp::SET_BODIES => words::ITS_SCRIPT_NAMES_THIS_PARTS_BODIES,
        pp::COLLAPSE | pp::SET_MODE | pp::REMAKE => words::AN_ALGORITHMIC_PART_HAS_NO_FREEFORM,
        _ => return None,
    };
    Some(refuse(why))
}

// --- The file is the script ---------------
//
// An algorithmic part's file holds its script alone, plain text, so any code
// editor edits it and the app watches it. Nothing else it holds is saved:
// the arguments showing are this computer's (`remember`), what it built is
// kept in the results cache for the next open (`open_script`), and the
// journal's base is a snapshot beside the journal, since the file cannot be
// one (`base_of`).

/// What the file of `text` is known by as a save: its hash. Open, save,
/// recovery, reload and `algo.result` all compare it.
pub fn text_stamp(text: &str) -> String {
    format!("{:016x}", xxhash_rust::xxh3::xxh3_64(text.as_bytes()))
}

/// The uid of the algorithmic part whose file is at `path`: the one on its
/// first line (`cad_files::SCRIPT_UID`), else, a file
/// saved before it had one, where it is, the same for every open of it on
/// this computer (an assembly finds the part open here by it) and written
/// into it at its next save.
pub fn uid_of(path: &std::path::Path) -> String {
    if let Ok(Some((_, Some(uid)))) = cad_files::script_and_uid(path) {
        return uid;
    }
    let at = std::fs::canonicalize(path)
        .ok()
        .or_else(|| {
            let parent = path.parent().filter(|p| !p.as_os_str().is_empty())?;
            Some(std::fs::canonicalize(parent).ok()?.join(path.file_name()?))
        })
        .unwrap_or_else(|| path.to_owned());
    format!(
        "script-{:016x}",
        xxhash_rust::xxh3::xxh3_64(at.to_string_lossy().as_bytes())
    )
}

/// Whether the part's script is not what its file holds: a part with no file
/// yet is unsaved once it has a script.
pub fn unsaved(d: &Doc) -> bool {
    let script = script_in(&d.model.doc);
    match &d.stamp {
        Some(stamp) => *stamp != text_stamp(&script),
        None => !script.is_empty(),
    }
}

/// An algorithmic part's file read for its script: a script file's text, or
/// an older package's script; with what it is known by.
pub struct ScriptFile {
    pub text: String,
    pub uid: String,
    pub stamp: String,
}

/// The script the file at `path` holds, or why not.
pub fn script_at(path: &std::path::Path) -> Result<ScriptFile, RpcError> {
    if let Some((text, uid)) = cad_files::script_and_uid(path).map_err(|err| refuse(err.text()))? {
        return Ok(ScriptFile {
            stamp: text_stamp(&text),
            uid: uid.unwrap_or_else(|| uid_of(path)),
            text,
        });
    }
    let (meta, script) = cad_files::read_script(path).map_err(|err| refuse(err.text()))?;
    if meta.kind != crate::files::ALGO_KIND {
        return Err(refuse(words::THIS_FILE_IS_NOT_AN_ALGORITHMIC));
    }
    Ok(ScriptFile {
        text: script.unwrap_or_default(),
        uid: meta.uid,
        stamp: meta.stamp,
    })
}

/// Where the arguments showing are kept for the part `uid`: this
/// computer's, beside the kept results, never in the file.
fn remembered_at(cache: &std::path::Path, uid: &str) -> std::path::PathBuf {
    cache.join("arguments").join(format!("{uid}.json"))
}

/// The arguments this computer showed last for the part `uid`; none known,
/// none (their defaults).
pub fn remembered(cache: Option<&std::path::Path>, uid: &str) -> BTreeMap<String, Value> {
    cache
        .and_then(|dir| std::fs::read(remembered_at(dir, uid)).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Keeps the arguments showing for the part `uid`, for its next open here.
fn remember(cache: Option<&std::path::Path>, uid: &str, values: &BTreeMap<String, Value>) {
    let Some(dir) = cache else { return };
    let path = remembered_at(dir, uid);
    let written = (|| -> std::io::Result<()> {
        if values.is_empty() {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        std::fs::create_dir_all(path.parent().unwrap_or(dir))?;
        let bytes = serde_json::to_vec(values).unwrap_or_default();
        cad_files::stage(&path, &bytes)
            .and_then(|s| s.place())
            .map_err(std::io::Error::other)
    })();
    if let Err(why) = written {
        log::warn!("the arguments showing could not be kept: {why}");
    }
}

/// Where the versions merged into the part whose file is at `path` are kept: its
/// file has nowhere to say them, and a commit made after it was closed and
/// opened again says what it merged. By the file's place,
/// for a part's branches all have its uid.
fn merges_at(cache: &std::path::Path, path: &std::path::Path) -> std::path::PathBuf {
    let place = xxhash_rust::xxh3::xxh3_64(path.as_os_str().as_encoded_bytes());
    cache.join("merges").join(format!("{place:016x}.json"))
}

/// Keeps `merges` for the next open of the file at `path`; none, forgets them.
fn keep_merges(cache: Option<&std::path::Path>, path: &std::path::Path, merges: Option<&Value>) {
    let Some(at) = cache.map(|dir| merges_at(dir, path)) else {
        return;
    };
    let written = (|| -> std::io::Result<()> {
        let Some(merges) = merges else {
            return match std::fs::remove_file(&at) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        };
        if let Some(dir) = at.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let bytes = serde_json::to_vec(merges).unwrap_or_default();
        cad_files::stage(&at, &bytes)
            .and_then(|s| s.place())
            .map_err(std::io::Error::other)
    })();
    if let Err(why) = written {
        log::warn!("what was merged into the part could not be kept: {why}");
    }
}

/// The part the script `text` makes, as an open shows it: with the arguments
/// this computer showed last for its file (any it no longer takes dropped,
/// the rest their defaults), from the cache where an open of the same script
/// with the same set kept it, nothing built; else run outside the undo
/// history and kept there for the next open. A script that fails opens as a
/// part with no features that says where and why.
fn open_script(
    e: &Engine,
    id: DocId,
    text: &str,
    path: Option<&std::path::Path>,
    label: &str,
) -> Doc {
    let cancel = e.cancel.clone();
    let cache = e.options.results_cache.clone();
    let uid = path.map(uid_of);
    let asked = uid
        .as_deref()
        .map(|u| remembered(cache.as_deref(), u))
        .unwrap_or_default();
    // the values chosen here, only those the script takes: the rest are its
    // defaults, so a default changed in the file shows
    let chosen = script::declaration(text, &asked, &cancel)
        .ok()
        .filter(|d| d.refused.is_none())
        .map(|d| {
            let names: std::collections::BTreeSet<&str> =
                d.declared.iter().map(|a| a.name.as_str()).collect();
            let values: BTreeMap<String, Value> = asked
                .iter()
                .filter(|(k, _)| names.contains(k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            (values, d.key)
        });
    let (values, key) = chosen.unwrap_or_else(|| {
        let key = script::declaration(text, &BTreeMap::new(), &cancel)
            .map(|d| d.key)
            .unwrap_or_default();
        (BTreeMap::new(), key)
    });
    let entry = cache
        .as_deref()
        .filter(|_| !key.is_empty())
        .map(|dir| crate::results_cache::open_entry(dir, text, &key));
    let kept = entry.as_ref().filter(|p| p.is_file()).and_then(|p| {
        let read = cad_files::read(p)
            .map_err(|e| e.text())
            .and_then(|file| crate::files::from_file(id, file, p));
        match read {
            Ok(d) if d.algo && script_in(&d.model.doc) == text => {
                crate::results_cache::touch(p);
                Some(d)
            }
            _ => {
                let _ = std::fs::remove_file(p);
                None
            }
        }
    });
    let mut d = match kept {
        Some(d) => d,
        None => {
            let mut d = Doc::new(id, label);
            d.algo = true;
            let mark = d.model.begin_outside();
            d.model
                .set_attr(SCRIPT, (!text.is_empty()).then(|| json!(text)));
            d.model.set_attr(
                ARGUMENTS,
                (!values.is_empty()).then(|| serde_json::to_value(&values).unwrap_or_default()),
            );
            let report = script::run_in(&mut d, &cancel, text, &values, script::Partial::Keep);
            note(&mut d, text, &report);
            d.model.end_outside(mark);
            if let (Some(dir), Some(entry), Ok(())) = (&cache, &entry, &report.outcome) {
                crate::results_cache::keep_open(
                    dir.clone(),
                    e.options.results_cache_budget,
                    &d,
                    &key,
                    entry.clone(),
                );
            }
            d
        }
    };
    // the cache knows a part by its script alone: what was merged is its file's
    let merges = (cache.as_deref().zip(path))
        .and_then(|(dir, path)| std::fs::read(merges_at(dir, path)).ok())
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
    if d.model.doc.attr(crate::merge::MERGES) != merges.as_ref() {
        let mark = d.model.begin_outside();
        d.model.set_attr(crate::merge::MERGES, merges);
        d.model.end_outside(mark);
    }
    d.uid = uid.unwrap_or_else(|| uuid::Uuid::now_v7().to_string());
    d.path = path.map(std::path::Path::to_owned);
    d.label = label.to_owned();
    d.stamp = path.map(|_| text_stamp(text));
    d.built_by = Some(cad_features::GEOMETRY_ENGINE);
    d.data.clear();
    d.modified = false;
    d
}

/// A new algorithmic part's starting script (`doc.new`'s `script`): set and run outside the undo history, as an open's
/// fresh run is. The journal's base is a snapshot of it, as an opened
/// part's is (`base_of`), so recovery starts from the script.
pub(crate) fn start(
    e: &Engine,
    d: &mut Doc,
    text: &str,
) -> Result<cad_model::journal::Base, RpcError> {
    if text.len() > cad_algo::SCRIPT_MAX {
        return Err(refuse(words::THE_SCRIPT_IS_LONGER_THAN_256));
    }
    let cancel = e.cancel.clone();
    let mark = d.model.begin_outside();
    d.model
        .set_attr(SCRIPT, (!text.is_empty()).then(|| json!(text)));
    let report = script::run_in(d, &cancel, text, &BTreeMap::new(), script::Partial::Keep);
    note(d, text, &report);
    d.model.end_outside(mark);
    d.modified = false;
    Ok(base_of(e, d))
}

/// The journal's base for the part `d` just opened: a snapshot of it beside
/// its journal, since its file holds the script alone and the part a run of
/// it makes is not the same twice (where its objects are numbered). So too for
/// a part or an assembly made of another program's file. None where the engine keeps no
/// journals.
pub(crate) fn base_of(e: &Engine, d: &Doc) -> cad_model::journal::Base {
    let new = cad_model::journal::Base::New {
        kind: match (d.algo, d.assembly.is_some()) {
            (true, _) => crate::files::ALGO_KIND.into(),
            (_, true) => "assembly".into(),
            _ => "part".into(),
        },
        label: d.label.clone(),
        content: None,
    };
    let Some(dir) = &e.options.journal_dir else {
        return new;
    };
    let base = crate::files::journal_path(dir, &d.uid, e.nonce, d.id).with_extension("base");
    let stamp = uuid::Uuid::now_v7().to_string();
    let written = crate::files::to_file(&crate::files::Snapshot::of(d, stamp.clone(), true))
        .and_then(|file| cad_files::write(&base, &file).map_err(|e| e.text()));
    match written {
        Ok(()) => cad_model::journal::Base::Saved { file: base, stamp },
        Err(why) => {
            log::warn!("{}'s journal has no base: {why}", d.label);
            new
        }
    }
}

/// `doc.open` of an algorithmic part: a script file's
/// `text`, or an older package's script (`old`), which opens with no file so
/// that its next save writes it as a script, never on opening. An autosave
/// opened (`recovered`) is the document it was a copy of, unsaved where its
/// script is not its file's.
pub fn open(
    e: &mut Engine,
    p: cad_protocol::methods::doc::OpenParams,
    text: String,
    old: bool,
) -> Answer {
    let stem = p
        .path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Part".into());
    let (path, label) = match &p.recovered {
        Some(r) => (r.file.clone(), r.label.clone()),
        None if old => (None, stem),
        None => (Some(p.path.clone()), stem),
    };
    let id = e.new_id();
    let mut d = open_script(e, id, &text, path.as_deref(), &label);
    if p.recovered.is_some() || old {
        d.stamp = path
            .as_deref()
            .and_then(|f| cad_files::script_text(f).ok().flatten())
            .map(|t| text_stamp(&t));
        d.modified = unsaved(&d);
    }
    let base = base_of(e, &d);
    e.adopt(&mut d, base);
    if let Some(path) = &d.path {
        d.notes.push(json!({ "file": path }));
    }
    let cancel = e.cancel.clone();
    d.rebuild(&cancel);
    crate::files::describe_bar(&d);
    let info = d.info();
    e.docs.insert(id, d);
    plain(info)
}

/// After recovery from a journal: the part known by its file again, and
/// unsaved where its script is not what the file holds now.
pub(crate) fn recovered(d: &mut Doc) {
    d.stamp = d
        .path
        .as_deref()
        .and_then(|f| cad_files::script_text(f).ok().flatten())
        .map(|t| text_stamp(&t));
    if let Some(path) = &d.path {
        d.uid = uid_of(path);
    }
    d.modified = unsaved(d);
}

/// `doc.save` of an algorithmic part: its script alone written to `target`,
/// on a worker, nothing else of it (the sections the app sends are not kept:
/// a part's display states and looks are refused on it). The journal goes
/// on from the base it opened with, saying the file it now has.
pub(crate) fn save(
    d: &mut Doc,
    target: std::path::PathBuf,
    p: cad_protocol::methods::doc::SaveParams,
) -> crate::Reply {
    let text = script_in(&d.model.doc);
    // its uid on the first line: a new one for Save As
    let uid = p.uid.clone().unwrap_or_else(|| d.uid.clone());
    let written = cad_files::script_with_uid(&text, &uid);
    let job: crate::Later = Box::new(move || {
        let staged = (|| {
            if let Some(folder) = target.parent().filter(|f| !f.as_os_str().is_empty()) {
                std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
            }
            cad_files::stage(&target, written.as_bytes())
        })()
        .map_err(|why| cad_files::written_not(&target, cad_words::Text::verbatim(why)).text());
        Box::new(move |e: &mut Engine| finish_save(e, p, target, (text, uid), staged))
    });
    crate::Reply::Later(job)
}

/// Back on the engine's thread, the script written beside its place: put in
/// place, and the part is that file now.
fn finish_save(
    e: &mut Engine,
    p: cad_protocol::methods::doc::SaveParams,
    target: std::path::PathBuf,
    (text, uid): (String, String),
    staged: Result<cad_files::Staged, cad_words::Text>,
) -> Answer {
    staged.map_err(refuse)?.place().map_err(|why| {
        refuse(cad_files::written_not(&target, cad_words::Text::verbatim(why)).text())
    })?;
    let cache = e.options.results_cache.clone();
    let budget = e.options.results_cache_budget;
    let Some(d) = e.docs.get_mut(&p.doc) else {
        // closed meanwhile: the file is written all the same
        return plain(json!({"id": p.doc, "path": target, "modified": false}));
    };
    if p.copy {
        return plain(d.info());
    }
    let label = if p.path.is_some() && !p.keep_name {
        target
            .file_stem()
            .map(|x| x.to_string_lossy().into_owned())
            .unwrap_or_else(|| d.label.clone())
    } else {
        d.label.clone()
    };
    if d.path.as_ref() != Some(&target) {
        d.notes.push(json!({ "file": target }));
    }
    if label != d.label {
        d.notes.push(json!({ "label": label }));
    }
    d.label = label;
    d.uid = uid;
    d.path = Some(target);
    d.stamp = Some(text_stamp(&text));
    d.modified = unsaved(d);
    let values = values_of(d);
    remember(cache.as_deref(), &d.uid, &values);
    if let Some(path) = &d.path {
        let merges = d.model.doc.attr(crate::merge::MERGES);
        keep_merges(cache.as_deref(), path, merges);
    }
    // the next open of this script with this set builds nothing
    let key = declaration_of(d).key;
    if let Some(dir) = cache.filter(|_| !key.is_empty() && !d.modified)
        && d.model.doc.attr(RUN).is_none()
    {
        let entry = crate::results_cache::open_entry(&dir, &text, &key);
        crate::results_cache::keep_open(dir, budget, d, &key, entry);
    }
    plain(d.info())
}

/// `algo.reload`: the script as its file has it now, where another program
/// saved it (the app watches the file).
pub fn reload(e: &mut Engine, p: pa::ReloadParams) -> Answer {
    let d = algo_doc(e, p.doc)?;
    let path = d
        .path
        .clone()
        .ok_or_else(|| refuse(words::THIS_PART_HAS_NO_FILE_YET))?;
    let text = cad_files::script_text(&path)
        .map_err(|err| refuse(err.text()))?
        .ok_or_else(|| refuse(words::ITS_FILE_NO_LONGER_HOLDS_A))?;
    if text.len() > cad_algo::SCRIPT_MAX {
        return Err(refuse(words::THE_SCRIPT_IS_LONGER_THAN_256));
    }
    let stamp = text_stamp(&text);
    if script_in(&d.model.doc) != text {
        if d.modified && !p.force {
            let mut err = refuse(words::THE_SCRIPT_WAS_CHANGED_BY_ANOTHER);
            err.data = Some(json!({ "unsaved": true }));
            return Err(err);
        }
        run_step(e, p.doc, EDIT_SCRIPT, |d| {
            d.model
                .set_attr(SCRIPT, (!text.is_empty()).then(|| json!(text)));
        })?;
    }
    let d = e.doc_mut(p.doc)?;
    d.stamp = Some(stamp);
    d.modified = unsaved(d);
    plain(crate::tree::tree(e.doc(p.doc)?))
}
