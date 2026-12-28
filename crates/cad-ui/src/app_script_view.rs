//! The view and the script together:
//! - **F1**: while the editor has the focus, a click on a face, an edge or
//!   a vertex writes its query where the cursor is (`algo.query_of`), and
//!   each next click writes one query for all those clicked over it.
//! - **F2**: a double-click on a face puts the cursor on the line that made
//!   it, through a pattern's or a mirror's copies (`face_opens`).
//! - **F3**: the cursor's line lights what it made, as a hover does; a face
//!   pointed at lights its line in the editor.
//! - **F4**: Build to Here, the part as the script made it up to the
//!   cursor's line (`algo.build_to`), the lines after it faint; Build All
//!   puts it back.

use cad_words::ui::app_script_view as words;
use std::ops::Range;

use cad_core::document::DocumentState;
use cad_core::ids::{DocId, ElementName, ObjectName};
use cad_protocol::methods::algo as pa;
use serde_json::Value;

use crate::app_script_run::Asked;
use crate::app_state::{AppState, KernelReply, OpenDocument, block};
use crate::busy::Task;

/// Where an editor's cursor is: its line from 0 and its byte in the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptCursor {
    pub line: u32,
    pub offset: usize,
}

/// A query a click wrote: the elements it finds, the bytes it took, the
/// script as it stood once written and the part as it was built then
/// (`ScriptDoc::trees`), so the next click replaces it while nothing else
/// changed. What it went over and the query before it, for a double-click
/// to take it back.
#[derive(Clone, Debug, PartialEq)]
pub struct Written {
    pub elements: Vec<ElementName>,
    pub range: Range<usize>,
    pub text: String,
    pub trees: u64,
    /// The element the click that wrote it added; none: it took one out.
    pub added: Option<ElementName>,
    pub was: String,
    pub prev: Option<Box<Written>>,
}

/// A query asked of the engine and not yet answered: the reply is put in
/// only while it is still the latest asked and nothing changed since.
#[derive(Clone, Debug, PartialEq)]
pub struct Asking {
    pub serial: u64,
    pub elements: Vec<ElementName>,
    pub range: Range<usize>,
    pub text: String,
    pub trees: u64,
    pub added: Option<ElementName>,
    pub was: String,
    pub prev: Option<Box<Written>>,
}

/// The feature a face, an edge or a vertex the view shows came from: the
/// one a double-click opens for a face, its maker for an edge.
fn maker<'a>(
    d: &'a OpenDocument,
    object: &ObjectName,
    element: &ElementName,
) -> Option<&'a ObjectName> {
    d.face_opens(object, element)
        .map(|(f, _)| f)
        .or_else(|| d.maker_of(object, element))
}

/// The line (from 1) that made what the pointer is over in the view.
pub fn pointed_line(d: &OpenDocument) -> Option<u32> {
    let (object, element) = d.hover_element.as_ref()?;
    line_of(d, object, Some(element))
}

/// The line (from 1) of the script that made a face, an edge or a vertex,
/// or with no element a feature or a sketch (its tree row).
pub fn line_of(
    d: &OpenDocument,
    object: &ObjectName,
    element: Option<&ElementName>,
) -> Option<u32> {
    let algo = d.state.algo.as_ref()?;
    let feature = match element {
        Some(e) => maker(d, object, e)?,
        None => object,
    };
    algo.lines.get(feature).copied()
}

/// The bytes of the query a click last wrote, while the script is as it
/// left it.
pub fn written_range(d: &OpenDocument, text: &str) -> Option<Range<usize>> {
    written_now(d, text).map(|w| w.range.clone())
}

/// The query a click last wrote, while the script and the part are as it
/// left them.
pub fn written_now<'a>(d: &'a OpenDocument, text: &str) -> Option<&'a Written> {
    d.script
        .written
        .as_ref()
        .filter(|w| w.text == text && w.trees == d.script.trees)
}

/// The features the cursor's line made, while the editor has the focus:
/// lit in the view as a hover is.
pub fn cursor_made(d: &OpenDocument) -> Vec<&ObjectName> {
    let (Some(algo), Some(cursor)) = (&d.state.algo, d.script.cursor) else {
        return vec![];
    };
    if !d.script.in_editor || d.script.typed.is_some() {
        return vec![];
    }
    let line = cursor.line + 1;
    algo.lines
        .iter()
        .filter(|(_, l)| **l == line)
        .map(|(name, _)| name)
        .collect()
}

impl AppState {
    /// The algorithmic part showing, or why not.
    fn algo_showing(&self) -> Result<DocId, cad_words::Text> {
        self.active()
            .filter(|d| d.state.algo.is_some())
            .map(|d| d.id)
            .ok_or_else(|| words::OPEN_AN_ALGORITHMIC_PART_FIRST.into())
    }

    /// `algo.go_to_line` `{object, element}`: a double-click on a face, or
    /// Go to Line on what a right-click is on, the cursor on the line that
    /// made it, the Script panel showing. With no element, the object is a
    /// feature or a sketch: its tree row's.
    pub(crate) fn go_to_line(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let doc = self.algo_showing()?;
        let object = ObjectName::from(args["object"].as_str().unwrap_or_default());
        let element = args["element"]
            .as_str()
            .filter(|e| !e.is_empty())
            .map(|e| ElementName(e.to_owned()));
        let d = self
            .doc(doc)
            .ok_or(cad_words::Text::from(words::OPEN_AN_ALGORITHMIC_PART_FIRST))?;
        if element
            .as_ref()
            .is_some_and(|e| maker(d, &object, e).is_none())
        {
            return Err(words::THE_SCRIPT_MADE_NOTHING_HERE.into());
        }
        let line = line_of(d, &object, element.as_ref())
            .ok_or(cad_words::Text::from(words::NO_LINE_OF_THE_SCRIPT_MADE))?;
        let text = d.script.text_now(&d.state);
        // on the line's first word, as the editor's Home puts it
        let column = text
            .lines()
            .nth(line.saturating_sub(1) as usize)
            .map(|l| l.chars().take_while(|c| c.is_whitespace()).count() as u32)
            .unwrap_or(0);
        self.dock_show(crate::docks::PanelId::Script);
        let d = self
            .doc_mut(doc)
            .ok_or(cad_words::Text::from(words::OPEN_AN_ALGORITHMIC_PART_FIRST))?;
        // a query a double-click's first click asked for is not put in
        d.script.asking = None;
        d.script.pending.next();
        d.script.pending.cursor = Some((line - 1, column));
        d.script.pending.focus = true;
        Ok(())
    }

    /// Whether a click in the view on a face, an edge or a vertex writes
    /// its query: an algorithmic part's editor has the focus, its script
    /// can be changed and nothing runs.
    pub fn writes_query(&self) -> bool {
        self.active().is_some_and(|d| {
            d.state.algo.is_some()
                && d.script.in_editor
                && d.script.cursor.is_some()
                && d.script.running.is_none()
                && !self.script_read_only(d.id)
        })
    }

    /// `algo.write_query` `{element}`: a click on a face, an edge or a
    /// vertex while the editor has the focus. Its query goes where the
    /// cursor is; a click after one, nothing typed between, writes one
    /// query for both over it, and a click on one already in it takes it
    /// out.
    pub(crate) fn write_query(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let doc = self.algo_showing()?;
        let element = ElementName(args["element"].as_str().unwrap_or_default().to_owned());
        let d = self
            .doc(doc)
            .ok_or(cad_words::Text::from(words::OPEN_AN_ALGORITHMIC_PART_FIRST))?;
        if d.script.running.is_some() {
            return Err(crate::app_algo_args::BUSY.into());
        }
        let text = d.script.text_now(&d.state);
        let trees = d.script.trees;
        // on the query asked and not yet answered, else the one written,
        // else a new one at the cursor
        let asking = d
            .script
            .asking
            .as_ref()
            .filter(|a| a.text == text && a.trees == trees);
        let (mut elements, range, was, prev) = match (asking, written_now(d, &text)) {
            (Some(a), _) => (
                a.elements.clone(),
                a.range.clone(),
                a.was.clone(),
                a.prev.clone(),
            ),
            (None, Some(w)) => (
                w.elements.clone(),
                w.range.clone(),
                text[w.range.clone()].to_owned(),
                Some(Box::new(w.clone())),
            ),
            (None, None) => {
                let at = d
                    .script
                    .cursor
                    .ok_or(cad_words::Text::from(words::PUT_THE_CURSOR_IN_THE_SCRIPT))?
                    .offset
                    .min(text.len());
                (vec![], at..at, String::new(), None)
            }
        };
        let added = match elements.iter().position(|e| *e == element) {
            Some(i) => {
                elements.remove(i);
                None
            }
            None => {
                elements.push(element.clone());
                Some(element)
            }
        };
        let d = self
            .doc_mut(doc)
            .ok_or(cad_words::Text::from(words::OPEN_AN_ALGORITHMIC_PART_FIRST))?;
        let serial = d.script.asking.as_ref().map_or(0, |a| a.serial) + 1;
        d.script.asking = Some(Asking {
            serial,
            elements: elements.clone(),
            range,
            text,
            trees,
            added,
            was,
            prev,
        });
        if elements.is_empty() {
            // the last one clicked again: its query taken out
            self.query_written(doc, serial, Ok(String::new()));
            return Ok(());
        }
        let was = self.worker.lane;
        self.worker.lane = crate::engines::engine_of(doc);
        self.worker.submit_as(Task::Background, move |k| {
            let query = block(k.call_typed::<pa::QueryOfResult>(
                pa::QUERY_OF,
                pa::QueryOfParams { doc, elements },
            ))
            .map(|r| r.query)
            .map_err(|e| crate::app_state::human_text(&e));
            KernelReply::QueryWritten { doc, serial, query }
        });
        self.worker.lane = was;
        Ok(())
    }

    /// The query asked as `serial`: it goes over its range in the editor,
    /// one step of its Undo, and is what the part holds typed. Dropped
    /// where another was asked since, or the script or the part changed.
    pub(crate) fn query_written(
        &mut self,
        doc: DocId,
        serial: u64,
        query: Result<String, cad_words::Text>,
    ) {
        let Some(d) = self.doc_mut(doc) else { return };
        if d.script.asking.as_ref().map(|a| a.serial) != Some(serial) {
            return;
        }
        let Some(a) = d.script.asking.take() else {
            return;
        };
        let text = d.script.text_now(&d.state);
        if a.text != text || a.trees != d.script.trees {
            return;
        }
        let query = match query {
            Ok(q) => q,
            Err(why) => {
                self.say(why, true);
                return;
            }
        };
        let range = a.range.clone();
        if range.end > text.len()
            || !text.is_char_boundary(range.start)
            || !text.is_char_boundary(range.end)
        {
            return;
        }
        let now = format!("{}{}{}", &text[..range.start], query, &text[range.end..]);
        let wrote = range.start..range.start + query.len();
        let trees = a.trees;
        self.script_typed(doc, now.clone());
        let Some(d) = self.doc_mut(doc) else { return };
        d.script.written = (!a.elements.is_empty()).then(|| Written {
            elements: a.elements,
            range: wrote,
            text: now,
            trees,
            added: a.added,
            was: a.was,
            prev: a.prev,
        });
        d.script.pending.next();
        d.script.pending.insert = Some((range, query));
        d.script.pending.focus = true;
    }

    /// `algo.take_back_query` `{element}`: a double-click on a face whose
    /// first click wrote its query, which goes again, the query before it
    /// back in its place.
    pub(crate) fn take_back_query(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let doc = self.algo_showing()?;
        let element = args["element"].as_str().unwrap_or_default();
        let d = self
            .doc_mut(doc)
            .ok_or(cad_words::Text::from(words::OPEN_AN_ALGORITHMIC_PART_FIRST))?;
        d.script.asking = None;
        let text = d.script.text_now(&d.state);
        let Some(w) = written_now(d, &text)
            .filter(|w| w.added.as_ref().is_some_and(|e| e.as_str() == element))
            .cloned()
        else {
            return Ok(());
        };
        let now = format!(
            "{}{}{}",
            &text[..w.range.start],
            w.was,
            &text[w.range.end..]
        );
        self.script_typed(doc, now.clone());
        let Some(d) = self.doc_mut(doc) else {
            return Ok(());
        };
        d.script.written = w.prev.map(|p| *p).filter(|p| p.text == now);
        d.script.pending.next();
        d.script.pending.insert = Some((w.range, w.was));
        d.script.pending.focus = true;
        Ok(())
    }

    /// `algo.build_to_here`: Build to Here, the part as the script
    /// made it up to the cursor's line.
    pub(crate) fn build_to_here(&mut self) -> Result<(), cad_words::Text> {
        let doc = self.algo_showing()?;
        let d = self
            .doc(doc)
            .ok_or(cad_words::Text::from(words::OPEN_AN_ALGORITHMIC_PART_FIRST))?;
        let line = d
            .script
            .cursor
            .map(|c| c.line + 1)
            .ok_or(cad_words::Text::from(words::PUT_THE_CURSOR_ON_THE_LINE))?;
        self.build_to(doc, Some(line))
    }

    /// `algo.build_all`: Build All, the part built whole again.
    pub(crate) fn build_all(&mut self) -> Result<(), cad_words::Text> {
        let doc = self.algo_showing()?;
        if self
            .doc(doc)
            .and_then(|d| d.state.algo.as_ref())
            .and_then(|a| a.here)
            .is_none()
        {
            return Ok(());
        }
        self.build_to(doc, None)
    }

    fn build_to(&mut self, doc: DocId, line: Option<u32>) -> Result<(), cad_words::Text> {
        let d = self
            .doc(doc)
            .ok_or(cad_words::Text::from(words::OPEN_AN_ALGORITHMIC_PART_FIRST))?;
        if d.script.running.is_some() {
            return Err(crate::app_algo_args::BUSY.into());
        }
        // the lines are the script's as it last ran
        if d.script.typed.is_some() {
            return Err(words::RUN_SCRIPT_FIRST_THE_SCRIPT_HAS.into());
        }
        self.start_run(doc, Asked::BuildTo, move |k| {
            block(k.call_typed::<DocumentState>(pa::BUILD_TO, pa::BuildToParams { doc, line }))
                .map_err(|e| crate::app_state::human_text(&e))
        });
        Ok(())
    }
}
