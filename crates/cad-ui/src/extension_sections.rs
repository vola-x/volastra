//! `part.sections` for extensions: the bodies cut
//! across a span, a wing's sections for Flow's flight engines. The host
//! asks the engine (`part.sections` in the kernel's queue, as `part.mass`
//! asks for mass properties) and answers when it is back; the app goes on
//! meanwhile and the extension waits. Body ids are the part's
//! (`BodyInfo::id`, `Body::name`), so the engine's answer goes back as it
//! is, with the shape's revision.

use crate::app_state::{AppState, KernelReply, block};
use cad_extension::connection::Connection;
use cad_extension::protocol::{self, SectionsParams, Session};
use cad_protocol::envelope::ErrorCode;
use cad_protocol::evaluate::{self, SectionsResult};
use cad_words::ui::extension_sections as words;
use serde_json::Value;

/// A `part.sections` waiting for the engine: who asked.
#[derive(Clone, Debug)]
pub struct SectionsAsked {
    pub extension: String,
    /// The extension's request id, to answer.
    pub request: u64,
    pub session: Session,
}

impl AppState {
    /// `part.sections` from extension `id`: checked, then cut by the
    /// engine in the kernel's queue ([`Self::answer_ext_sections`]).
    pub(crate) fn ask_ext_sections(&mut self, id: &str, c: &Connection, rid: u64, params: Value) {
        let p: SectionsParams = match serde_json::from_value(params) {
            Ok(p) => p,
            Err(e) => {
                let _ = c.respond_error(
                    rid,
                    ErrorCode::InvalidParams,
                    cad_words::Text::verbatim(e.to_string()),
                );
                return;
            }
        };
        let Some(t) = self.extensions.tab(p.session).filter(|t| t.extension == id) else {
            let _ = c.respond_error(rid, ErrorCode::InvalidParams, words::NO_SUCH_TAB);
            return;
        };
        let doc = t.part;
        if self.doc(doc).is_none() {
            let _ = c.respond_error(rid, ErrorCode::DocumentNotFound, words::THE_PART_IS_CLOSED);
            return;
        }
        if crate::recovery::reopening(doc) {
            // the kernel stopped: the part is not in the new one yet
            let why = words::engine_name_stopped_and_is_opening(self.engine_name());
            let _ = c.respond_error(rid, ErrorCode::KernelError, why);
            return;
        }
        let asked = SectionsAsked {
            extension: id.to_owned(),
            request: rid,
            session: p.session,
        };
        let params = evaluate::SectionsParams {
            doc,
            bodies: p
                .bodies
                .map(|b| b.iter().map(|x| x.as_str().into()).collect()),
            span: p.span,
            stations: p.stations,
        };
        // the extension's question: it shows its own progress
        self.worker
            .submit_as(crate::busy::Task::Background, move |k| {
                let result =
                    block(k.part_sections(params)).map_err(|e| crate::app_state::human_text(&e));
                KernelReply::ExtSections { asked, result }
            });
    }

    /// The engine's cut for a `part.sections` came back: answered with
    /// the shape's revision, or the engine's refusal in words.
    pub(crate) fn answer_ext_sections(
        &mut self,
        asked: SectionsAsked,
        result: Result<SectionsResult, cad_words::Text>,
    ) {
        let Some(c) = self.extensions.host.connection(&asked.extension).cloned() else {
            return;
        };
        let rid = asked.request;
        let Some(t) = self
            .extensions
            .tab(asked.session)
            .filter(|t| t.extension == asked.extension)
        else {
            let _ = c.respond_error(rid, ErrorCode::InvalidParams, words::THE_TAB_IS_CLOSED);
            return;
        };
        let revision = t.revision;
        match result {
            Ok(cut) => {
                let _ = c.respond(rid, protocol::SectionsResult { revision, cut }, &[]);
            }
            Err(e) => {
                let _ = c.respond_error(rid, ErrorCode::KernelError, e);
            }
        }
    }
}
