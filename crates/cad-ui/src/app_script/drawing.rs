//! What a script asks of a drawing, as of a part: a
//! request names it, the user's tab, tool and selection stay theirs, and a
//! change is one step of its Undo, made through `drawing.change` (the gate
//! of what Imbrex holds is every command's). Drawings are the app's own, so
//! a change is made at once; its answer waits for the engine, until the
//! views it drew are drawn and what it placed is held.

use super::app::{flag, may_write, path_arg};
use super::change::text;
use super::*;
use crate::drawing_edit::{DrawingEditor, DrawingId};
use crate::pdm_docs::{as_drawing, drawing_doc};
use cad_drawing::library::TemplateEntry;
use cad_drawing::model::{AnnId, ModelId, SheetId, ViewId};
use cad_script::actions::{Action, Of};

/// The drawing `id`, open or not.
pub(super) fn drawing_of(s: &AppState, id: DrawingId) -> Option<&DrawingEditor> {
    s.drawings.iter().find(|e| e.id == id)
}

/// Some things named, as a refusal lists them.
pub(super) fn listed(names: impl IntoIterator<Item = String>) -> String {
    const MOST: usize = 24;
    let names: Vec<String> = names.into_iter().collect();
    let more = names.len().saturating_sub(MOST);
    let mut out = names[..names.len() - more].join(", ");
    if more > 0 {
        out.push_str(&format!(" and {more} more"));
    }
    if out.is_empty() {
        out.push_str("there are none");
    }
    out
}

/// A name, or the number something has.
pub(super) enum Said {
    Name(String),
    Id(u32),
}

pub(super) fn said_of(v: &Value, key: &str) -> Result<Said, String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Ok(match s.trim().parse() {
            Ok(n) => Said::Id(n),
            Err(_) => Said::Name(s.trim().to_owned()),
        }),
        Value::Number(n) => n
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .map(Said::Id)
            .ok_or_else(|| format!("{key} is a name, or the id an answer gave")),
        _ => Err(format!("{key} is a name, or the id an answer gave")),
    }
}

/// The one of `all` (id, name) that `said` is.
fn one_of(
    said: &Said,
    what: &str,
    all: &[(u32, String)],
    where_listed: &str,
) -> Result<u32, String> {
    let (name, found): (String, Vec<u32>) = match said {
        Said::Id(n) => (
            n.to_string(),
            all.iter()
                .filter(|(i, _)| i == n)
                .map(|(i, _)| *i)
                .collect(),
        ),
        Said::Name(s) => {
            let exact: Vec<u32> = all
                .iter()
                .filter(|(_, n)| n == s)
                .map(|(i, _)| *i)
                .collect();
            let found = match exact.is_empty() {
                true => all
                    .iter()
                    .filter(|(_, n)| n.eq_ignore_ascii_case(s))
                    .map(|(i, _)| *i)
                    .collect(),
                false => exact,
            };
            (s.clone(), found)
        }
    };
    match found.as_slice() {
        [one] => Ok(*one),
        [] => Err(format!(
            "No {what} is called {name}: {}{where_listed}",
            listed(all.iter().map(|(_, n)| n.clone()))
        )),
        many => Err(format!(
            "{} {what}s are called {name}: name it by its id, {}",
            many.len(),
            listed(many.iter().map(u32::to_string))
        )),
    }
}

/// The sheet `args` names by `key`; without, the first.
pub(super) fn sheet_arg(e: &DrawingEditor, args: &Value, key: &str) -> Result<SheetId, String> {
    let Some(v) = args.get(key).filter(|v| !v.is_null()) else {
        return e
            .drawing
            .sheets
            .first()
            .map(|s| s.id)
            .ok_or_else(|| "The drawing has no sheet: sheet.make makes one".into());
    };
    sheet_named(e, v, key)
}

pub(super) fn sheet_named(e: &DrawingEditor, v: &Value, key: &str) -> Result<SheetId, String> {
    let said = said_of(v, key)?;
    // a number alone may be meant as which of them in order
    if let Said::Id(n) = said {
        let by_id = e.drawing.sheet(SheetId(n));
        let nth = (n as usize)
            .checked_sub(1)
            .and_then(|i| e.drawing.sheets.get(i));
        return match (by_id, nth) {
            (Some(a), Some(b)) if a.id != b.id => Err(format!(
                "{n} is {}'s id, and {} is the sheet in that place: say the name of the one you mean",
                a.name, b.name
            )),
            (Some(s), _) | (None, Some(s)) => Ok(s.id),
            (None, None) => Err(format!(
                "There is no sheet {n}: {}",
                listed(e.drawing.sheets.iter().map(|s| s.name.clone()))
            )),
        };
    }
    let all: Vec<(u32, String)> = e
        .drawing
        .sheets
        .iter()
        .map(|s| (s.id.0, s.name.clone()))
        .collect();
    one_of(&said, "sheet", &all, "").map(SheetId)
}

/// The view `args` names by `key`.
pub(super) fn view_arg(e: &DrawingEditor, args: &Value, key: &str) -> Result<ViewId, String> {
    let v = args
        .get(key)
        .filter(|v| !v.is_null())
        .ok_or_else(|| format!("{key} is a view's name or id"))?;
    view_named(e, v, key)
}

pub(super) fn view_named(e: &DrawingEditor, v: &Value, key: &str) -> Result<ViewId, String> {
    let all: Vec<(u32, String)> = e
        .drawing
        .views
        .iter()
        .map(|v| (v.id.0, v.name.clone()))
        .collect();
    one_of(&said_of(v, key)?, "view", &all, " (doc.tree)").map(ViewId)
}

/// The views `args` names by `key`: one, or a list.
pub(super) fn views_arg(e: &DrawingEditor, args: &Value, key: &str) -> Result<Vec<ViewId>, String> {
    match args.get(key).filter(|v| !v.is_null()) {
        None => Err(format!("{key} is the name of a view, or several")),
        Some(Value::Array(list)) if !list.is_empty() => {
            list.iter().map(|v| view_named(e, v, key)).collect()
        }
        Some(v) => Ok(vec![view_named(e, v, key)?]),
    }
}

/// The annotation `v` is, by its id, or the name it was given.
pub(super) fn ann_named(e: &DrawingEditor, v: &Value, key: &str) -> Result<AnnId, String> {
    let all: Vec<(u32, String)> = e
        .drawing
        .annotations
        .iter()
        .map(|a| {
            let name = a.name.clone();
            (a.id.0, name.unwrap_or_else(|| a.id.0.to_string()))
        })
        .collect();
    let said = said_of(v, key)?;
    if let Said::Id(n) = said
        && !all.iter().any(|(i, _)| *i == n)
    {
        return Err(format!(
            "Nothing on the drawing has the id {n}: annotation.list says what there is"
        ));
    }
    one_of(&said, "annotation", &all, " (annotation.list)").map(AnnId)
}

/// The model `args` names by `key`; without, the only one, or the first.
pub(super) fn model_arg(e: &DrawingEditor, args: &Value, key: &str) -> Result<ModelId, String> {
    let Some(v) = args.get(key).filter(|v| !v.is_null()) else {
        return match e.drawing.models.as_slice() {
            [one] => Ok(one.id),
            [] => Err(
                "The drawing draws nothing yet: model.add of=… adds a part or an assembly".into(),
            ),
            many => Err(format!(
                "It draws several: say which by {key}: {}",
                listed(many.iter().map(|m| m.label.clone()))
            )),
        };
    };
    let all: Vec<(u32, String)> = e
        .drawing
        .models
        .iter()
        .map(|m| (m.id.0, m.label.clone()))
        .collect();
    let said = said_of(v, key)?;
    match one_of(
        &said,
        "model",
        &all,
        " (model.add adds an open part or assembly)",
    ) {
        // one part shown as several configurations is several of one name:
        // the first is the part
        Err(_) if matches!(said, Said::Name(_)) => e
            .drawing
            .models
            .iter()
            .find(|m| matches!(&said, Said::Name(n) if *n == m.label))
            .map(|m| m.id)
            .ok_or_else(|| {
                one_of(
                    &said,
                    "model",
                    &all,
                    " (model.add adds an open part or assembly)",
                )
                .unwrap_err()
            }),
        r => r.map(ModelId),
    }
}

/// Two numbers.
pub(super) fn point_of(v: &Value, key: &str) -> Result<[f64; 2], String> {
    let n = |i: usize| v.get(i).and_then(Value::as_f64).filter(|n| n.is_finite());
    match (v.as_array().map(Vec::len), n(0), n(1)) {
        (Some(2), Some(x), Some(y)) => Ok([x, y]),
        _ => Err(format!("{key} is [x, y], two numbers of mm")),
    }
}

pub(super) fn point_arg(args: &Value, key: &str) -> Result<Option<[f64; 2]>, String> {
    args.get(key)
        .filter(|v| !v.is_null())
        .map(|v| point_of(v, key))
        .transpose()
}

pub(super) fn number_arg(args: &Value, key: &str) -> Result<Option<f64>, String> {
    match args.get(key).filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(v) => v
            .as_f64()
            .filter(|n| n.is_finite())
            .map(Some)
            .ok_or_else(|| format!("{key} is a number")),
    }
}

/// True or false, where it is given.
pub(super) fn switch_arg(args: &Value, key: &str) -> Result<Option<bool>, String> {
    match args.get(key).filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(v) => v
            .as_bool()
            .map(Some)
            .ok_or_else(|| format!("{key} is true or false")),
    }
}

/// One of `choices`, where it is given.
pub(super) fn choice_arg<'a>(
    args: &'a Value,
    key: &str,
    choices: &[&'static str],
) -> Result<Option<&'static str>, String> {
    let Some(v) = args.get(key).filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let said: &'a str = v.as_str().unwrap_or_default();
    choices
        .iter()
        .find(|c| c.eq_ignore_ascii_case(said))
        .copied()
        .map(Some)
        .ok_or_else(|| {
            let given = match v {
                Value::String(s) => s.clone(),
                v => v.to_string(),
            };
            format!("{key} is {}, not {given}", or_list(choices))
        })
}

/// "a, b or c".
pub(super) fn or_list(words: &[&str]) -> String {
    match words {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// Where a part's action would go that a drawing has its own of.
fn instead(action: &str) -> &'static str {
    match action {
        "picture" => ": sheet.picture is of a drawing",
        "element.list" | "measure" => ": view.elements is of a drawing",
        "variable.set" | "variable.delete" => ": drawing.set is of a drawing",
        "property.set" => ": model.change sets what a drawing says of a model",
        "doc.export" => ": drawing.export writes a drawing's sheets as PDF, SVG or DXF",
        _ => "",
    }
}

impl AppState {
    /// The drawing a document number is, if it is one open.
    fn script_drawing(&self, doc: DocId) -> Option<&DrawingEditor> {
        let id = as_drawing(doc)?;
        drawing_of(self, id).filter(|e| e.template.is_none())
    }

    pub(super) fn script_is_open(&self, doc: DocId) -> bool {
        self.doc(doc).is_some() || self.script_drawing(doc).is_some()
    }

    pub(super) fn script_label(&self, doc: DocId) -> Option<String> {
        match self.doc(doc) {
            Some(d) => Some(d.state.label.clone()),
            None => self.script_drawing(doc).map(|e| e.label().to_owned()),
        }
    }

    /// The document a request of `action` is of. One of a part or an
    /// assembly is found as it always was; where no document is named, a
    /// drawing's own action goes to the drawing the terminal is of or that
    /// shows, and one of any document to that drawing too.
    pub(super) fn script_document_for(
        &self,
        request: &Request,
        action: &Action,
    ) -> Result<DocId, String> {
        let drawing = match &request.doc {
            Some(Which::Id(n)) => u32::try_from(*n)
                .ok()
                .map(DocId)
                .filter(|d| self.script_drawing(*d).is_some()),
            Some(Which::Name(name)) => {
                let found: Vec<DocId> = self
                    .drawings
                    .iter()
                    .filter(|e| e.template.is_none())
                    .filter(|e| {
                        e.label() == name
                            || e.path
                                .as_ref()
                                .is_some_and(|p| p.as_os_str() == name.as_str())
                    })
                    .map(|e| drawing_doc(e.id))
                    .collect();
                let model = self.script_document(request).is_ok();
                match found.as_slice() {
                    [] => None,
                    _ if model && !matches!(action.of, Of::Drawing | Of::Any) => None,
                    [one] if !model || action.of == Of::Drawing => Some(*one),
                    _ => {
                        return Err(format!(
                            "{} open documents are called {name}: name it by its number (doc.list)",
                            found.len() + usize::from(model)
                        ));
                    }
                }
            }
            None => {
                let own = match request.terminal.and_then(|t| self.terminals.get(t)) {
                    Some(t) => Some(t.doc).filter(|d| self.script_drawing(*d).is_some()),
                    None => self
                        .drawing()
                        .filter(|e| e.template.is_none())
                        .map(|e| drawing_doc(e.id)),
                };
                own.filter(|_| matches!(action.of, Of::Drawing | Of::Any))
            }
        };
        if let Some(d) = drawing {
            return match action.of {
                Of::Drawing | Of::Any | Of::App => Ok(d),
                _ => Err(format!(
                    "{} is a drawing, and {} is asked of {}{}",
                    self.script_label(d).unwrap_or_default(),
                    action.id,
                    match action.of {
                        Of::Part => "a part",
                        Of::Assembly => "an assembly",
                        _ => "a part or an assembly",
                    },
                    instead(action.id),
                )),
            };
        }
        let found = self.script_document(request);
        if action.of != Of::Drawing {
            return found;
        }
        // a drawing's action, and no drawing named
        let open: Vec<String> = self
            .drawings
            .iter()
            .filter(|e| e.template.is_none())
            .map(|e| e.label().to_owned())
            .collect();
        let said = match &open[..] {
            [] => "doc.new kind=drawing of=… makes one".to_owned(),
            names => format!(
                "name a drawing with --doc: {}",
                listed(names.iter().cloned())
            ),
        };
        Err(match (found, &request.doc) {
            (Ok(doc), _) => {
                let d = self.doc(doc);
                let kind = match d.is_some_and(|d| d.state.assembly.is_some()) {
                    true => "an assembly",
                    false => "a part",
                };
                format!(
                    "{} is {kind}, and {} is asked of a drawing: {said}",
                    self.script_label(doc).unwrap_or_default(),
                    action.id
                )
            }
            (Err(why), Some(_)) => why,
            (Err(_), None) => format!("No drawing shows: {said}"),
        })
    }

    /// The engine refused drawing `id` something while a script's change
    /// that puts an annotation on the model waits for its answer: that
    /// change's refusal if what it is on is not held, not a toast. Any
    /// other request leaves it to the toast: a failure that comes again
    /// (a model the engine cannot check) must not refuse what follows.
    pub(crate) fn script_drawing_failed(
        &mut self,
        id: DrawingId,
        message: &cad_words::Text,
    ) -> bool {
        const TAKES: [&str; 5] = [
            "dimension.make",
            "note.make",
            "note.change",
            "mark.make",
            "annotation.attach",
        ];
        let doc = drawing_doc(id);
        let waits = self.script.asked.iter().any(|a| {
            a.doc == Some(doc)
                && a.stage == Stage::Working
                && a.then.is_some()
                && TAKES.contains(&a.request.action.as_str())
        });
        if waits {
            self.script.drawing_failed = Some((id, message.clone()));
        }
        waits
    }

    /// What the user has open in a drawing; `None` for any other document.
    pub(super) fn script_drawing_open(&self, doc: DocId) -> Option<Open> {
        let e = self.script_drawing(doc)?;
        Some(
            if e.drag.is_some()
                || e.sketch
                    .as_ref()
                    .is_some_and(|h| h.editor.busy() || h.editor.dragging())
            {
                Open::Busy
            } else if e.tool.is_some() || e.editing.is_some() || e.sketching() {
                Open::Something
            } else {
                Open::Nothing
            },
        )
    }

    /// What is open in the drawing showing apart finishes, as another tool
    /// chosen finishes it.
    pub(super) fn script_drawing_finish(&mut self) -> Result<(), super::Refusal> {
        if let Some(e) = self.drawing_mut() {
            e.commit_editing();
            e.make_way();
        }
        self.flush_drawings();
        Ok(())
    }

    /// What a drawing draws is still opening.
    pub(super) fn script_drawing_loading(&self, doc: DocId) -> bool {
        self.script_drawing(doc).is_some_and(|e| {
            e.models.values().any(|m| match m.missing {
                true => !self.files.opening.is_empty(),
                false => self.doc(m.doc).is_some_and(|d| d.loading),
            })
        })
    }

    /// Whether request `i`'s answer waits for its drawing: its views being
    /// drawn, what it placed being held. What the drawing has still to ask
    /// is asked, whichever tab shows.
    pub(super) fn script_drawing_waits(&mut self, i: usize) -> bool {
        let asked = &self.script.asked[i];
        let (id, doc) = (asked.id, asked.doc);
        let waits = asked.stage == Stage::Working
            && matches!(asked.outcome, Some(Ok(_)))
            && (asked.then.is_some()
                || actions::find(&asked.request.action).is_some_and(|a| a.changes))
            && !matches!(
                self.kernel_status,
                KernelStatus::Lost(_) | KernelStatus::Down(_)
            );
        let Some(doc) = doc.filter(|_| waits) else {
            return false;
        };
        let Some(e) = self.script_drawing(doc) else {
            return false;
        };
        if e.sends(true) {
            self.script_apart(id, Some(doc), Self::flush_drawings);
        }
        // its own part still opening
        if self.script_drawing_loading(doc) {
            return true;
        }
        self.script_drawing(doc).is_some_and(|e| !e.settled()) && self.worker.in_flight > 0
    }

    pub(super) fn script_show_drawing(&mut self, doc: DocId) -> bool {
        let found = as_drawing(doc).and_then(|id| self.drawings.iter().position(|e| e.id == id));
        if let Some(i) = found {
            self.show_drawing(i);
        }
        found.is_some()
    }

    /// The drawings open, as a list says them.
    pub(super) fn script_drawings(&self) -> Vec<Value> {
        self.drawings
            .iter()
            .filter(|e| e.template.is_none())
            .map(|e| drawing_said(self, e))
            .collect()
    }

    /// A drawing opened or made since the one numbered `before`, as its
    /// request answers.
    pub(super) fn script_drawing_made(&mut self, before: u32, show: Option<bool>) -> Option<Value> {
        // (not a tab whose file is still being read)
        let e = self
            .drawings
            .iter()
            .find(|e| e.id.0 > before && e.opening.is_none())?;
        let doc = drawing_doc(e.id);
        let mut said = drawing_said(self, e);
        if show == Some(true) {
            self.script.show = Some(doc);
            said["showing"] = json!(true);
        }
        Some(said)
    }

    /// [`Self::script_do`] of a drawing, and of the app where it is about
    /// drawings; `None`: not one of these.
    pub(super) fn script_drawing_do(
        &mut self,
        id: u64,
        action: &str,
        args: &Value,
    ) -> Option<Result<Did, super::Refusal>> {
        match action {
            "template.list" => return Some(Ok(Did::Done(self.script_templates()))),
            "doc.new" if text(args, "kind") == Some("drawing") => {
                if args.get("name").is_some_and(|v| !v.is_null()) {
                    return Some(Err(
                        "A new drawing takes its name from its file: pass path to doc.save".into(),
                    ));
                }
                return Some(self.script_new_drawing(args));
            }
            "doc.new" => {
                let stray = ["of", "template", "paper", "orientation", "custom", "views"]
                    .into_iter()
                    .find(|k| args.get(k).is_some_and(|v| !v.is_null()));
                return stray.map(|k| Err(format!("{k} is a drawing's: pass kind=drawing").into()));
            }
            "doc.open" => {
                let path = path_arg(args).ok()??;
                let e = self.drawings.iter().find(|e| {
                    e.path
                        .as_deref()
                        .is_some_and(|p| crate::files::same_path(p, &path))
                })?;
                let (doc, said) = (drawing_doc(e.id), drawing_said(self, e));
                if flag(args, "show") == Some(true) {
                    self.script.show = Some(doc);
                }
                return Some(Ok(Did::Done(said)));
            }
            _ => {}
        }
        let e = self.drawing()?;
        let drawing = e.id;
        let read = |read: fn(&AppState, &DrawingEditor, &Value) -> Result<Value, String>| {
            let args = args.clone();
            Some(Ok(Did::Then(Box::new(move |s, _| {
                let e =
                    drawing_of(s, drawing).ok_or(("The drawing was closed".to_owned(), None))?;
                read(s, e, &args).map_err(|why| (why, None))
            }))))
        };
        let found = actions::find(action)?;
        if found.changes && found.of == Of::Drawing {
            self.script.drew = None;
            let given = json!({ "do": action, "args": args });
            return Some(match self.script_run("drawing.change", given) {
                Ok(()) => Ok(self.script.drew.take().unwrap_or(Did::Done(Value::Null))),
                Err(why) => Err(why),
            });
        }
        match action {
            "doc.tree" => Some(Ok(Did::Done(super::drawing_read::tree(self, e)))),
            "doc.show" => {
                self.script.show = Some(drawing_doc(drawing));
                Some(Ok(Did::Done(Value::Null)))
            }
            "doc.save" => Some(self.script_save_drawing(args)),
            "doc.close" => Some(self.script_close_drawing(args)),
            "edit.undo" | "edit.redo" => {
                let undo = action == "edit.undo";
                let label = match undo {
                    true => e.undo_label(),
                    false => e.redo_label(),
                };
                let (Some(step), of) = (label.map(str::to_owned), e.label().to_owned()) else {
                    return Some(Err(format!(
                        "There is nothing to {} in {}",
                        if undo { "undo" } else { "redo" },
                        e.label()
                    )
                    .into()));
                };
                if let Err(why) = self.script_run(action, Value::Null) {
                    return Some(Err(why));
                }
                Some(Ok(Did::Done(json!({ "step": step, "of": of }))))
            }
            "sheet.get" => read(|_, e, args| super::drawing_read::sheet(e, args)),
            "drawing.names" => read(|_, e, args| super::drawing_sheets::names(e, args)),
            "view.get" => read(|_, e, args| super::drawing_read::view(e, args)),
            "table.get" => read(|_, e, args| super::drawing_tables::table(e, args)),
            "style.list" => read(|_, e, args| super::drawing_styles::list(e, args)),
            "annotation.list" => read(|_, e, args| super::drawing_annotations::list(e, args)),
            "annotation.get" => read(|_, e, args| super::drawing_annotations::get(e, args)),
            "view.components" => read(|_, e, args| super::drawing_elements::components(e, args)),
            "view.elements" => read(|_, e, args| super::drawing_elements::elements(e, args)),
            "drawing.check" => read(|_, e, args| super::drawing_export::check(e, args)),
            "drawing.export" => {
                let args = args.clone();
                Some(Ok(Did::Then(Box::new(move |s, _| {
                    s.script_drawing_export(drawing, id, &args)
                }))))
            }
            "sheet.picture" => {
                let args = args.clone();
                Some(Ok(Did::Then(Box::new(move |s, _| {
                    s.script_sheet_picture(drawing, id, &args)
                }))))
            }
            _ => None,
        }
    }

    /// `drawing.change {"do", "args"}`: what a script changes in the drawing
    /// showing, as one step of its Undo.
    pub(crate) fn drawing_change(&mut self, args: &Value) -> Result<(), super::Refusal> {
        let action = super::change::need(args, "do")?.to_owned();
        let args = args.get("args").cloned().unwrap_or(Value::Null);
        // what the engine refused a change before is that change's
        self.script.drawing_failed = None;
        let did = self.drawing_changed(&action, &args)?;
        self.script.drew = Some(did);
        self.flush_drawings();
        Ok(())
    }

    fn drawing_changed(&mut self, action: &str, args: &Value) -> Result<Did, super::Refusal> {
        match action.split_once('.').map_or(action, |(area, _)| area) {
            "drawing" | "sheet" | "model" => self.drawing_sheets(action, args),
            "view" => self.drawing_views(action, args),
            "dimension" => self.drawing_dims(action, args),
            "note" | "mark" => self.drawing_notes(action, args),
            "annotation" => self.drawing_annotations(action, args),
            "table" | "balloon" => self.drawing_tables(action, args),
            "style" => self.drawing_styles(action, args),
            _ => Err(format!("{action} is not built yet").into()),
        }
    }

    /// Runs `f` on the drawing showing apart, as one step of its Undo called
    /// `label`, with what the user has selected and looks at in it left as
    /// it is. What the drawing's own tools say as an error is why it was
    /// not done, and nothing of it is kept.
    pub(super) fn drawing_step<R>(
        &mut self,
        label: &str,
        f: impl FnOnce(&mut DrawingEditor) -> Result<R, String>,
    ) -> Result<(DrawingId, R), String> {
        let e = self.drawing_mut().ok_or("Open a drawing first")?;
        let id = e.id;
        let selection = std::mem::take(&mut e.selection);
        let (camera, fit) = (e.camera, e.fit_pending);
        let (tab, style) = (e.left_tab, e.style_selected.clone());
        let (model, view_model) = (e.model_selected, e.view_model);
        let said = std::mem::take(&mut e.messages);
        let done = e.one_step(label, |e| {
            let r = f(e)?;
            match e.messages.iter().position(|(_, error)| *error) {
                Some(i) => Err(e.messages.remove(i).0.to_string()),
                None => Ok(r),
            }
        });
        e.messages.splice(0..0, said);
        e.selection = selection;
        e.prune_selection();
        e.camera = camera;
        e.fit_pending = fit;
        e.left_tab = tab;
        e.style_selected = style;
        e.model_selected = model;
        e.view_model = view_model;
        done.map(|r| (id, r))
    }

    // --------------------------------------------------------- documents

    /// The open part or assembly a script names.
    pub(super) fn script_model_named(&self, v: &Value, key: &str) -> Result<usize, String> {
        let open = || listed(self.documents.iter().map(|d| d.state.label.clone()));
        let found: Vec<usize> = match v {
            Value::Number(n) => {
                let n = n.as_u64().unwrap_or(u64::MAX);
                self.documents
                    .iter()
                    .position(|d| u64::from(d.id.0) == n)
                    .into_iter()
                    .collect()
            }
            Value::String(s) => (0..self.documents.len())
                .filter(|i| {
                    let d = &self.documents[*i];
                    d.state.label == *s
                        || d.state.path.as_deref().is_some_and(|p| {
                            crate::files::same_path(
                                p,
                                &crate::files::absolute(std::path::PathBuf::from(s)),
                            )
                        })
                })
                .collect(),
            _ => {
                return Err(format!(
                    "{key} is an open part's or assembly's name or number"
                ));
            }
        };
        let name = match v {
            Value::String(s) => s.clone(),
            v => v.to_string(),
        };
        match found.as_slice() {
            [one] => Ok(*one),
            [] => Err(format!(
                "{key}: no part or assembly open is called {name}: {} (doc.open opens a file)",
                open()
            )),
            many => Err(format!(
                "{key}: {} open are called {name}: name it by its number (doc.list)",
                many.len()
            )),
        }
    }

    fn script_new_drawing(&mut self, args: &Value) -> Result<Did, super::Refusal> {
        let of = match args.get("of").filter(|v| !v.is_null()) {
            Some(v) => Some(self.script_model_named(v, "of")?),
            None => None,
        };
        let views = choice_arg(args, "views", &["standard3", "none"])?;
        let orientation = choice_arg(args, "orientation", &["landscape", "portrait"])?;
        if of.is_none() && views == Some("standard3") {
            return Err(super::Refusal::from(
                "views needs of: what the drawing draws",
            ));
        }
        let custom = point_arg(args, "custom")?;
        let paper = match text(args, "paper") {
            Some(p) => Some(paper_arg(p)?),
            None => None,
        };
        if custom.is_some() && paper.is_some_and(|p| p != cad_drawing::standard::Paper::Custom) {
            return Err(super::Refusal::from(
                "custom is the size of custom paper: pass paper=custom",
            ));
        }
        let template = match text(args, "template") {
            Some(t) => Some(self.script_template(t)?.key.clone()),
            None => None,
        };
        let mut given = serde_json::Map::new();
        let empty = of.is_none() || views == Some("none");
        let first = if empty { "empty" } else { "standard3" };
        given.insert("views".into(), json!(first));
        if let Some(p) = paper {
            given.insert("paper".into(), json!(p.label()));
        }
        if let Some(c) = custom {
            let c = [c[0].max(c[1]), c[0].min(c[1])];
            given.insert("custom".into(), json!(c));
        }
        if let Some(o) = orientation {
            given.insert("orientation".into(), json!(o));
        }
        if let Some(t) = template {
            given.insert("template".into(), json!(t));
        }
        // as it is made from the part's tab, or the Start page
        let part = of.map(|i| (self.documents[i].id, json!({ "part": i })));
        let (made, _) = self.apart(part.as_ref().map(|p| p.0), |s| {
            match part {
                Some((_, p)) => s.script_run("drawing.new_from_part", p)?,
                None => s.script_run("drawing.new", Value::Null)?,
            }
            // on what it says, and never what the user chose last
            if let Some(nd) = &mut s.new_drawing {
                nd.picker.paper = s.drawing_defaults.paper;
                nd.picker.orientation = cad_drawing::standard::Orientation::Landscape;
                nd.picker.custom = None;
                nd.picker.chosen =
                    cad_drawing::format::default_for(s.drawing_defaults.standard).into();
            }
            s.script_run("drawing.new_dialog", Value::Object(given))?;
            s.script_run("drawing.create", json!({ "remember": false }))
        });
        made?;
        let drawing = DrawingId(self.next_drawing);
        let show = flag(args, "show") == Some(true);
        Ok(Did::Then(Box::new(move |s, _| {
            let Some(e) = drawing_of(s, drawing) else {
                return Err(("Nothing was made".into(), None));
            };
            let mut said = drawing_said(s, e);
            if let Some(sheet) = e.drawing.sheets.first() {
                said["sheet"] = super::drawing_read::sheet_row(e, sheet);
            }
            said["views"] = e
                .drawing
                .views
                .iter()
                .map(|v| super::drawing_read::view_row(e, v))
                .collect();
            if show {
                s.script.show = Some(drawing_doc(drawing));
                said["showing"] = json!(true);
            }
            Ok(said)
        })))
    }

    fn script_save_drawing(&mut self, args: &Value) -> Result<Did, super::Refusal> {
        // a copy is a part's or an assembly's: never a Save
        // As that renames the drawing
        if flag(args, "copy") == Some(true) {
            return Err(super::Refusal::from(
                "A drawing cannot be saved as a copy yet: save it, then copy its file",
            ));
        }
        let e = self
            .drawing()
            .ok_or(super::Refusal::from("Which drawing?"))?;
        let (drawing, label, own) = (e.id, e.label().to_owned(), e.path.clone());
        // its parts first: it finds them by their files
        let unsaved: Vec<String> = e
            .models
            .values()
            .filter(|m| !m.missing)
            .filter_map(|m| self.doc(m.doc))
            .filter(|d| d.state.path.is_none())
            .map(|d| d.state.label.clone())
            .collect();
        if !unsaved.is_empty() {
            return Err(format!(
                "{} has no file, and a drawing finds what it draws by its file: doc.save it first",
                listed(unsaved)
            )
            .into());
        }
        let mut given = serde_json::Map::new();
        let command = match (path_arg(args)?, &own) {
            (None, None) => {
                return Err(format!(
                    "{label} has no file yet: pass path, ending .{}",
                    cad_brand::DRAWING_EXT
                )
                .into());
            }
            (Some(p), own)
                if own.as_deref().is_none_or(|o| {
                    !crate::files::same_path(
                        o,
                        &crate::files::with_extension(&p, crate::files::KIND_DRAWING),
                    )
                }) =>
            {
                let p = crate::files::with_extension(&p, crate::files::KIND_DRAWING);
                may_write(&p, args)?;
                if let Some(dir) = p.parent().filter(|d| !d.is_dir()) {
                    return Err(format!("There is no folder {}", dir.display()).into());
                }
                given.insert("path".into(), json!(p));
                "file.save_as"
            }
            _ => "file.save",
        };
        self.script_run(command, Value::Object(given))?;
        if self.files.replace.take().is_some() {
            return Err(format!(
                "{label}, or what it draws, changed on disk since it was opened: save it in the app"
            )
            .into());
        }
        Ok(Did::Then(Box::new(move |s, _| {
            Ok(drawing_of(s, drawing).map_or(Value::Null, |e| drawing_said(s, e)))
        })))
    }

    fn script_close_drawing(&mut self, args: &Value) -> Result<Did, super::Refusal> {
        let e = self
            .drawing()
            .ok_or(super::Refusal::from("Which drawing?"))?;
        let (drawing, label) = (e.id, e.label().to_owned());
        if e.modified && flag(args, "discard") != Some(true) {
            return Err(format!(
                "{label} has unsaved changes: doc.save first, or pass discard=true to lose them"
            )
            .into());
        }
        if let Some(what) = self.terminal_running(drawing_doc(drawing)) {
            return Err(format!(
                "{} in {label}'s terminal, which would close with it: close it in the app",
                what.said
            )
            .into());
        }
        let index = self.drawings.iter().position(|e| e.id == drawing);
        self.script_run("file.close", json!({ "drawing": index, "force": true }))?;
        Ok(Did::Done(Value::Null))
    }

    // --------------------------------------------------------- templates

    fn script_templates(&self) -> Value {
        let shown = crate::sheet_templates::builtins_shown(&self.settings);
        Value::Array(
            self.templates
                .library
                .templates
                .iter()
                .map(|t| {
                    let own = shown
                        .iter()
                        .find(|b| t.is_builtin() && b.standard == t.standard);
                    let mut o = json!({
                        "template": own.map_or(t.title.as_str(), |b| b.name),
                        "what": own.map_or(t.description.as_str(), |b| b.description.as_str()),
                        "standard": standard_word(t.standard),
                        "papers": t.papers_said(),
                    });
                    if t.key != t.title.to_lowercase() {
                        o["id"] = json!(t.key);
                    }
                    if !t.problems.is_empty() {
                        o["problems"] = json!(t.problems);
                    }
                    o
                })
                .collect(),
        )
    }

    /// The sheet template a name or id is.
    pub(super) fn script_template(&self, said: &str) -> Result<TemplateEntry, String> {
        let said = said.trim();
        let shown = crate::sheet_templates::builtins_shown(&self.settings);
        let name = |t: &TemplateEntry| -> String {
            shown
                .iter()
                .find(|b| t.is_builtin() && b.standard == t.standard)
                .map_or_else(|| t.title.clone(), |b| b.name.to_owned())
        };
        let all = &self.templates.library.templates;
        all.iter()
            .find(|t| t.key == said)
            .or_else(|| all.iter().find(|t| name(t).eq_ignore_ascii_case(said)))
            .or_else(|| all.iter().find(|t| t.title.eq_ignore_ascii_case(said)))
            .cloned()
            .ok_or_else(|| {
                format!(
                    "No sheet template is called {said}: {} (template.list)",
                    listed(all.iter().map(name))
                )
            })
    }
}

pub(super) fn standard_word(s: cad_drawing::standard::Standard) -> &'static str {
    match s {
        cad_drawing::standard::Standard::Iso => "iso",
        cad_drawing::standard::Standard::Ansi => "ansi",
    }
}

/// A paper by its name.
pub(super) fn paper_arg(said: &str) -> Result<cad_drawing::standard::Paper, String> {
    crate::sheet_templates::paper_named(said.trim()).ok_or_else(|| {
        let all: Vec<String> = cad_drawing::standard::Paper::ALL
            .iter()
            .map(|p| p.short().to_lowercase())
            .collect();
        let all: Vec<&str> = all.iter().map(String::as_str).collect();
        format!("paper is {}, not {said}", or_list(&all))
    })
}

/// What a model is called: as its part is now, or as it was when last open.
pub(super) fn model_name(
    s: &AppState,
    e: &DrawingEditor,
    m: &cad_drawing::model::ModelLink,
) -> String {
    e.models
        .get(&m.id)
        .filter(|at| !at.missing)
        .and_then(|at| s.doc(at.doc))
        .map_or_else(|| m.label.clone(), |d| d.state.label.clone())
}

/// A drawing, as a list says it.
pub(super) fn drawing_said(s: &AppState, e: &DrawingEditor) -> Value {
    let mut v = json!({
        "doc": drawing_doc(e.id).0,
        "name": e.label(),
        "kind": "drawing",
        "path": e.path,
        "changed": e.modified,
        "showing": s.script.drawing == Some(e.id),
        "of": e.drawing.models.iter().map(|m| model_name(s, e, m)).collect::<Vec<_>>(),
    });
    let open = match &e.tool {
        Some(t) => s
            .commands
            .get(t.command())
            .map(|c| c.english_title().to_owned())
            .or_else(|| Some("a tool".into())),
        None if e.sketching() => Some("a sketch".into()),
        None if e.editing.is_some() => Some("a value being typed".into()),
        None => None,
    };
    if let Some(open) = open {
        v["open"] = json!(open);
    }
    v
}
